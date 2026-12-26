//! Allocate a stereo pair per observed source, independently of code sharing.
use super::{Analysis, Project, emit, width};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct History {
    tables: Vec<(&'static str, Vec<usize>)>,
    lanes: Vec<usize>,
    slots: usize,
}

impl History {
    pub fn new(p: &Project, analysis: &Analysis) -> Self {
        let tracks = &analysis.track_ids;
        let order = &analysis.order;
        let sections = tracks
            .iter()
            .map(|&i| {
                (
                    analysis.pool[&Some(p.tracks()[i].patch.index())].reads,
                    p.track_return(i),
                )
            })
            .chain(order.iter().map(|&i| {
                (
                    analysis.pool[&p.lanes()[i].patch.map(|id| id.index())].reads,
                    p.lane_return(i),
                )
            }))
            .chain(
                p.globals()
                    .iter()
                    .enumerate()
                    .map(|(i, id)| (analysis.pool[&Some(id.index())].reads, p.global_return(i))),
            )
            .collect::<Vec<_>>();
        let mut h = Self::default();
        let mut slots = vec![0; order.len()];
        // Pack observed lanes first so the end-of-sample copy only needs a
        // list of source indices in player execution order.
        for (i, &(r, source)) in sections.iter().enumerate() {
            if r.fx
                && let Some(lane) = source
            {
                slots[lane] = 1;
            }
            if r.voice && i >= tracks.len() && i < tracks.len() + order.len() {
                slots[order[i - tracks.len()]] = 1;
            }
        }
        for (index, &lane) in order.iter().enumerate() {
            if slots[lane] != 0 {
                h.lanes.push(index);
                slots[lane] = h.lanes.len();
            }
        }
        h.slots = h.lanes.len() + 1;
        if sections.iter().any(|(r, _)| r.fx) {
            h.tables.push((
                "fx",
                sections
                    .iter()
                    .map(|(r, source)| {
                        if r.fx {
                            source.map_or(0, |lane| slots[lane])
                        } else {
                            0
                        }
                    })
                    .collect(),
            ));
        }
        if sections.iter().any(|(r, _)| r.track) {
            let mut table = vec![0; sections.len()];
            for i in 0..tracks.len() {
                if sections[i].0.track {
                    table[i] = h.slots;
                    h.slots += 1;
                }
            }
            h.tables.push(("track", table));
        }
        if sections.iter().any(|(r, _)| r.voice) {
            let mut table = vec![0; sections.len()];
            for (i, (r, _)) in sections.iter().enumerate() {
                if !r.voice {
                    continue;
                }
                if i < tracks.len() {
                    table[i] = h.slots;
                    h.slots += analysis.voices;
                } else if i >= tracks.len() + order.len() {
                    table[i] = h.slots;
                    h.slots += 1;
                } else {
                    table[i] = slots[order[i - tracks.len()]];
                }
            }
            h.tables.push(("voice", table));
        }
        h
    }

    pub fn words(&self) -> usize {
        if self.tables.is_empty() {
            0
        } else {
            2 * self.slots + self.tables.len()
        }
    }

    pub fn sequencer(&self, out: &mut String, lane_bytes: usize, pre: &str) {
        let seq = include_str!("sequencer.asm")
            .split_inclusive('\n')
            .map(|line| {
                if line.trim() == "; GLOBAL_LANES" {
                    pre
                } else {
                    line
                }
            });
        if self.tables.is_empty() {
            // Leave both source and machine code unchanged in ordinary songs.
            for line in seq.flat_map(|part| part.split_inclusive('\n')) {
                if !line.trim_start().starts_with("hist_") {
                    out.push_str(line);
                }
            }
            return;
        }
        let bytes = width(self.slots - 1);
        writeln!(out, "%define SLOT_BYTES {bytes}\n%define HISTORY_SLOTS {}\n%define HISTORY_LANES {}\nsection .data",self.slots,self.lanes.len()).unwrap();
        if !self.lanes.is_empty() {
            out.push_str("history_lanes:\n");
            emit(out, lane_bytes, &self.lanes);
        }
        for (name, slots) in &self.tables {
            writeln!(
                out,
                "%define LAST_{} 1\n{name}_slots:",
                name.to_ascii_uppercase()
            )
            .unwrap();
            emit(out, bytes, slots);
        }
        // The trigger byte must be cleared after the first sample even when
        // the program only reads history and has no explicit trigger input.
        out.push_str("%ifdef LAST_VOICE\n%define USE_TRIGGER 1\n%endif\n");
        out.push_str(include_str!("history.asm"));
        out.push('\n');
        out.extend(seq);
    }
}
