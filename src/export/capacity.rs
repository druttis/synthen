//! One pass through the arrangement, including FX sharing the song RNG.
use crate::{live::Pool, project::Project, random::PlayerState as Random, stack::Patch, vm::Frame};

use std::sync::atomic::{AtomicBool, Ordering};

pub(super) enum Pass<'a> {
    Analyze(Option<&'a AtomicBool>),
    Reference(&'a mut dyn FnMut([f32; 2])),
}

const LIMIT: usize = 16;
const MAX_ANALYSIS_BYTES: usize = 512 * 1024 * 1024;

pub(super) fn analyze(
    p: &Project,
    tracks: &[(usize, &Patch)],
    lanes: &[&Patch],
    order: &[usize],
    delayed: &[bool],
    cancel: Option<&AtomicBool>,
) -> Result<(usize, bool), String> {
    // Per-patch checks alone cannot bound the many independent copies a
    // large arrangement may allocate. Only one trial is resident at a time.
    let mut bytes = 0usize;
    let copies_per_track = if p.voice_management() { LIMIT } else { 1 };
    for (patch, copies) in tracks
        .iter()
        .map(|(i, patch)| (patch, if p.is_value(*i) { 1 } else { copies_per_track }))
        .chain(lanes.iter().map(|p| (p, 1)))
    {
        patch.budget.check_capacity(copies)?;
        let cells = patch.pool_cells(copies);
        bytes = bytes.saturating_add(cells.saturating_mul(size_of::<crate::vm::number::Number>()));
        if bytes > MAX_ANALYSIS_BYTES {
            return Err("Song exceeds 512 MiB of analysis voice data".into());
        }
    }
    if tracks.iter().all(|(i, _)| p.is_value(*i)) || !p.voice_management() {
        return Ok((1, false));
    }
    let render = |capacity| {
        simulate(
            p,
            tracks,
            lanes,
            order,
            delayed,
            capacity,
            Pass::Analyze(cancel),
        )
    };
    let needed = render(LIMIT)?;
    // Reusing a slot retains its state, so a voice may live longer in a
    // smaller pool. A failed trial rules out that capacity, not larger ones.
    for capacity in needed..LIMIT {
        if render(capacity)? <= capacity {
            return Ok((capacity, false));
        }
    }
    Ok((LIMIT, needed > LIMIT))
}

pub(super) fn simulate(
    p: &Project,
    tracks: &[(usize, &Patch)],
    lanes: &[&Patch],
    order: &[usize],
    delayed: &[bool],
    capacity: usize,
    mut pass: Pass<'_>,
) -> Result<usize, String> {
    let mut random = Random::new(1);
    let mut pools = tracks
        .iter()
        .map(|(i, patch)| {
            let frame = p.is_value(*i).then(Frame::default);
            let voices = if frame.is_some() { 1 } else { capacity };
            Pool::from_stack_with_seed(patch, voices, 1)
                .map(|pool| (pool, frame))
                .ok_or("Instrument exceeds analysis voice budget")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut effects = lanes
        .iter()
        .map(|patch| patch.pooled_voice())
        .collect::<Vec<_>>();
    // The optional pre_sample section follows the real FX in storage.
    let (effects, extra) = effects.split_at_mut(p.lanes().len());
    let mut pre = extra.first_mut();
    let mut sums = vec![[0.; 2]; effects.len()];
    let routes: Vec<_> = tracks.iter().map(|&(i, _)| p.fx_route(i)).collect();
    let named = !p.fx_inputs().is_empty();
    if named {
        random.set_fx_words(&vec![0.; p.fx_words()]);
    }
    let destination = |lane: usize| p.lanes()[lane].destination.unwrap().index();
    let feedback = delayed
        .iter()
        .enumerate()
        .filter_map(|(i, &delayed)| delayed.then_some(i))
        .map(|i| (i, destination(i)))
        .collect::<Vec<_>>();
    let mut previous = vec![[0.; 2]; effects.len()];
    let mut returns = crate::routing::Returns::new(p);
    let mut needed = 1;
    let transport = tracks.iter().any(|(_, p)| p.transport_mask() != 0)
        || lanes.iter().any(|p| p.transport_mask() != 0)
        || pre.is_some();
    let sample_len = p
        .sample_at_row((p.sequence().len() * p.rows()) as u64)
        .ok_or("Song too long")?;
    let mut absolute = 0u64;
    let mut start = 0;
    for &id in p.sequence() {
        let pattern = p.pattern(id).unwrap();
        for row in 0..p.rows() {
            if let Pass::Analyze(Some(cancel)) = &pass
                && cancel.load(Ordering::Relaxed)
            {
                return Err("Avbruten".into());
            }
            for (&(i, _), (pool, value)) in tracks.iter().zip(&mut pools) {
                let cell = pattern.column(i).unwrap()[row];
                if let Some(frame) = value {
                    match cell.code() {
                        0 => {}
                        crate::cell::Cell::OFF_CODE => *frame = Frame::default(),
                        code @ 1..=129 => {
                            frame.velocity = f32::from(code - 1) / 128.;
                            frame.gate = true;
                            frame.trigger = true;
                        }
                        _ => return Err("Invalid Value cell".into()),
                    }
                    continue;
                }
                if matches!(pass, Pass::Analyze(_)) && matches!(cell.code(), 1..=120) {
                    needed = needed.max(pool.capacity_for_next_note());
                    if needed > capacity {
                        return Ok(needed);
                    }
                }
                pool.row(cell);
            }
            absolute += 1;
            let end = p.sample_at_row(absolute).ok_or("Song too long")?;
            if end <= start {
                return Err("Song has fewer samples than rows".into());
            }
            if transport {
                random.set_transport_row(
                    p.rows_per_beat(),
                    p.sequence().len(),
                    p.rows(),
                    sample_len,
                    absolute as usize - 1,
                    id.index(),
                    start,
                    end,
                );
            }
            for sample in start..end {
                if transport {
                    random.set_transport_sample(sample, p.sample_rate());
                }
                random.begin_sample();
                sums.fill([0.; 2]);
                if let Some(hook) = &mut pre {
                    hook.process_with_random(&mut Frame::default(), &mut random);
                }
                random.fx_mix().fill(0.);
                for ((&(i, _), (pool, value)), &route) in tracks.iter().zip(&mut pools).zip(&routes)
                {
                    pool.set_last_fx(returns.track(i));
                    if let Some(frame) = value {
                        pool.sample_value(frame, &mut random);
                        continue;
                    }
                    let audio = pool.sample_with_random(&mut random);
                    if named {
                        crate::project::add_fx_pair(random.fx_mix(), route, audio);
                    } else {
                        let sum = &mut sums[p.tracks()[i].destination.index()];
                        for (dst, x) in sum.iter_mut().zip(audio) {
                            if x.is_finite() {
                                *dst += x;
                            }
                        }
                    }
                }
                if named {
                    sums[0].copy_from_slice(&random.fx_mix()[..2]);
                }
                for &(from, to) in &feedback {
                    sums[to][0] += previous[from][0];
                    sums[to][1] += previous[from][1];
                }
                for &i in order {
                    let mut frame = Frame {
                        gate: true,
                        trigger: false,
                        note: 0,
                        velocity: 1.,
                        audio: sums[i],
                    };
                    effects[i].set_last_fx(returns.lane(i));
                    let out = effects[i].process_with_random(&mut frame, &mut random);
                    returns.record(i, out);
                    if delayed[i] {
                        previous[i] = out;
                    } else if i != 0 {
                        let to = destination(i);
                        sums[to][0] += out[0];
                        sums[to][1] += out[1];
                    } else if let Pass::Reference(emit) = &mut pass {
                        emit(out);
                    }
                }
                returns.publish();
            }
            start = end;
        }
    }
    Ok(needed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cell::Cell,
        project::{Label, MASTER, Track},
    };

    fn capacity(source: &str, notes: &[u8]) -> (usize, bool) {
        capacity_with_management(source, notes, true)
    }

    fn capacity_with_management(source: &str, notes: &[u8], enabled: bool) -> (usize, bool) {
        let mut p = Project::new(1, 60, 1, notes.len().next_power_of_two()).unwrap();
        p.set_voice_management(enabled);
        let patch = p.add_patch("Test");
        for _ in 0..2 {
            p.add_track(Track {
                label: Label::default(),
                patch,
                destination: MASTER,
            })
            .unwrap();
        }
        let pattern = p.add_pattern(Label::default());
        p.append(pattern).unwrap();
        for (row, &note) in notes.iter().enumerate() {
            *p.cell_mut(pattern, 1, row).unwrap() = match note {
                255 => Cell::OFF,
                _ => Cell::note(note, 128).unwrap(),
            };
        }
        let instrument = Patch::compile(&[source], 1).unwrap();
        let master = Patch::compile(&["audioin a,b; audioout l,r; l=a; r=b;"], 1).unwrap();
        analyze(
            &p,
            &[(0, &instrument), (1, &instrument)],
            &[&master],
            &[0],
            &[false],
            None,
        )
        .unwrap()
    }

    // SPEC.md §12 – Rösthantering per låt
    #[test]
    fn voice_management_off_reuses_one_slot_without_stealing() {
        let source = "nin note; aout active; active=note==49;";
        assert_eq!(
            capacity_with_management(source, &[49; 17], false),
            (1, false)
        );
    }

    // SPEC.md §3 – Gemensam kapacitet och round-robin
    #[test]
    fn old_release_counts_even_when_younger_slots_are_idle() {
        let source = "nin note; aout active; active=note==49;";
        assert_eq!(capacity(source, &[49, 50, 255, 51, 52]), (4, false));
        assert_eq!(capacity(source, &[49; 16]), (16, false));
        assert_eq!(capacity(source, &[49; 17]), (16, true));
    }

    // SPEC.md §7 – NASM-data för en låt, §3 – Gemensam kapacitet och round-robin
    #[test]
    fn smaller_capacity_is_verified_with_retained_state() {
        // With fresh voices the first note always ends immediately. Reusing
        // the first slot on row two keeps it alive until the third note.
        let source = "gtin g,t; int hits; aout active; if g && t { hits+=1; } active=hits>1;";
        assert_eq!(capacity(source, &[49, 50, 51]), (2, false));
    }
}
