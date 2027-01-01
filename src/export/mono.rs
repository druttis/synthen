//! Eligibility checks for the compact single-voice player.

pub(super) const SLOTS: &str = concat!(include_str!("mono_slots.asm"), "\n");

/// Return the row length as whole samples and a 32-bit fractional increment.
pub(super) fn increment(
    sample_rate: u32,
    bpm: u32,
    rows_per_beat: u32,
    rows: usize,
) -> Option<(u32, u32)> {
    const UNIT: u128 = 1 << 32;
    let numerator = u128::from(sample_rate) * 60;
    let den = u128::from(bpm) * u128::from(rows_per_beat);
    let whole = u32::try_from(numerator.checked_div(den)?).ok()?;
    let scaled = (numerator % den) * UNIT;
    let inc = scaled.div_ceil(den);
    // At row k the exact boundary is either integral or at least 1/den
    // below the next integer. Rounding up never moves a boundary earlier.
    // Keep k * error / (den * UNIT) strictly below 1/den for the whole song.
    let error = inc * den - scaled;
    if (rows as u128).checked_mul(error)? >= UNIT {
        return None;
    }
    // The sample loop counts down to zero and adds carry to a dword.
    if whole == 0 || (whole == u32::MAX && inc != 0) {
        return None;
    }
    Some((whole, u32::try_from(inc).ok()?))
}

const MAX_PADDING_WORDS: usize = 4 << 20;

/// Both the original allocation and the candidate stride are in dwords.
pub(super) fn stride(largest_words: usize, sections: usize, words: usize) -> Option<usize> {
    const MIB: usize = 1 << 20;
    let total = largest_words.checked_mul(sections)?;
    let padding = total.checked_sub(words)?;
    (words != 0 && total < 512 * MIB && padding <= MAX_PADDING_WORDS).then_some(largest_words)
}

#[derive(Clone, Copy, Default)]
pub(super) struct Loops {
    pub section: bool,
    pub rows: bool,
    pub sample: bool,
    pub near: bool,
    pub clear: bool,
}

impl Loops {
    pub const PACKED: Self = Self {
        section: true,
        rows: true,
        sample: true,
        near: true,
        clear: true,
    };

    pub fn accepts(self, tracks: usize, notes: &[Vec<u8>], padding: usize) -> bool {
        (!(self.rows || self.sample) || (1..=255).contains(&tracks))
            && (!self.sample || padding < MAX_PADDING_WORDS)
            && (!self.rows || notes.iter().flatten().all(|&b| matches!(b, 0..=120 | 255)))
    }

    // Choose the section template before parsing any instructions. The
    // normal prologue and the call into the VM are shared by both paths.
    pub fn player(self, template: &'static str) -> [&'static str; 3] {
        if !self.section && !self.sample && !self.clear {
            return [template, "", ""];
        }
        let (entry, rest) = template.split_once("%ifdef MONO_STRIDE").unwrap();
        let start = rest.find("    call vm_run").unwrap();
        [entry, include_str!("mono_section.asm"), &rest[start..]]
    }

    pub fn trials() -> [(&'static str, Self); 12] {
        let base = Self::default();
        let section = Self {
            section: true,
            ..base
        };
        let rows = Self { rows: true, ..base };
        let sample = Self {
            sample: true,
            ..base
        };
        let near = Self { near: true, ..base };
        let clear = Self {
            clear: true,
            ..base
        };
        let combined = Self {
            near: false,
            clear: false,
            ..Self::PACKED
        };
        let compact_clear = Self {
            near: false,
            ..Self::PACKED
        };
        let compact_near = Self {
            clear: false,
            ..Self::PACKED
        };
        [
            ("base", base),
            ("section", section),
            ("rows", rows),
            ("sample", sample),
            ("near", near),
            ("clear", clear),
            (
                "rows-sample",
                Self {
                    rows: true,
                    ..sample
                },
            ),
            (
                "section-rows",
                Self {
                    rows: true,
                    ..section
                },
            ),
            ("combined", combined),
            ("combined-clear", compact_clear),
            ("combined-near", compact_near),
            ("combined-both", Self::PACKED),
        ]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Plan {
    pub loops: Loops,
    pub stride: usize,
    pub whole: u32,
    pub inc: u32,
}

impl Plan {
    pub fn new(
        p: &super::Project,
        a: &super::Analysis,
        streams: &crate::stack::nodes::Program,
    ) -> Option<Self> {
        if a.voices != 1
            || a.track_ids.is_empty()
            || p.lanes().len() != 1
            || !p.fx_inputs().is_empty()
            || a.delayed.iter().any(|&v| v)
            || !a.blocks.full.is_empty()
            || a.blocks.notes.is_empty()
            || a.pool.contains_key(&super::PRE_SAMPLE)
            || streams.globals.iter().any(|(len, _)| *len != 0)
            || super::history::History::new(p, a).words() != 0
            || a.pool.values().any(|patch| {
                patch.transport_mask() != 0
                    || patch.project_slots.iter().any(|slot| slot.accum)
                    || patch.opcodes().iter().any(|&(_, name)| name == "FX_READ")
            })
        {
            return None;
        }
        let (whole, inc) = increment(p.sample_rate(), p.bpm(), p.rows_per_beat(), a.rows)?;
        // The layout is per patch, while allocation is per section. A shared
        // patch needs independent state for each occurrence, including master.
        let sizes = a
            .pool
            .keys()
            .zip(&streams.layouts)
            .map(|(&id, layout)| (id, layout.words))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut words = 0usize;
        let mut largest = 0;
        for &i in &a.track_ids {
            let id = Some(p.tracks()[i].patch.index());
            if p.is_value(i)
                || a.pool[&id]
                    .opcodes()
                    .iter()
                    .any(|&(_, name)| matches!(name, "LEFT" | "RIGHT"))
            {
                return None;
            }
            words = words.checked_add(sizes[&id])?;
            largest = largest.max(sizes[&id]);
        }
        let master = sizes[&p.lanes()[0].patch.map(|id| id.index())];
        let stride = stride(
            largest.max(master),
            a.track_ids.len() + 1,
            words.checked_add(master)?,
        )?;
        Some(Self {
            stride,
            whole,
            inc,
            loops: Loops::default(),
        })
    }
}

// Every executing section needs its own physical patch record. Distinct
// patch IDs alone are insufficient after interning identical byte streams.
pub(super) fn unique_streams(
    p: &super::Project,
    a: &super::Analysis,
    streams: &crate::stack::nodes::Program,
) -> bool {
    let ids = a
        .pool
        .keys()
        .zip(&streams.ids)
        .map(|(&id, &stream)| (id, stream))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut seen = std::collections::BTreeSet::new();
    a.track_ids
        .iter()
        .map(|&i| Some(p.tracks()[i].patch.index()))
        .chain([p.lanes()[0].patch.map(|id| id.index())])
        .all(|id| ids.get(&id).is_some_and(|&stream| seen.insert(stream)))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §127 – Kompakt sektions- och samplingsslinga för en röst
    #[test]
    fn short_controls_require_valid_notes_and_space_for_the_master() {
        let plan = Loops::PACKED;
        assert!(plan.accepts(255, &[vec![0, 1, 120, 255]], MAX_PADDING_WORDS - 1));
        assert!(!plan.accepts(1, &[vec![1]], MAX_PADDING_WORDS));
        for byte in 121..255 {
            assert!(!plan.accepts(1, &[vec![1, byte]], 0));
        }
    }

    // SPEC.md §116 – Kompakt spelare och implicit sektionsminne
    #[test]
    fn carry_matches_every_rational_row_boundary() {
        for (rate, bpm, rpb, rows) in [
            (44100, 133, 4, 1200),
            (48000, 125, 4, 1024),
            (31, 60, 4, 256),
            (1, 45, 1, 8192),
        ] {
            let (whole, inc) = increment(rate, bpm, rpb, rows).unwrap();
            let den = u128::from(bpm) * u128::from(rpb);
            assert_eq!(inc == 0, (u128::from(rate) * 60) % den == 0);
            let mut fraction = 0u32;
            let mut sample = 0u128;
            for k in 1..=rows {
                let (next, carry) = fraction.overflowing_add(inc);
                fraction = next;
                sample += u128::from(whole) + u128::from(carry);
                assert_eq!(sample, k as u128 * u128::from(rate) * 60 / den);
            }
        }
    }

    // SPEC.md §116 – Kompakt spelare och implicit sektionsminne
    #[test]
    fn uncertain_timing_and_unrepresentable_counters_fall_back() {
        // 60/45 = 1 + 1/3. The ceiling adds 30 units per row in the proof.
        let last = (u32::MAX / 30) as usize;
        assert!(increment(1, 45, 1, last).is_some());
        assert_eq!(increment(1, 45, 1, last + 1), None);
        assert_eq!(increment(48000, 0, 4, 1), None);
        assert_eq!(increment(48000, 120, 0, 1), None);
        assert_eq!(increment(1, 120, 4, 1), None);
        assert_eq!(increment(u32::MAX, 1, 1, 1), None);
    }

    // SPEC.md §116 – Kompakt spelare och implicit sektionsminne
    #[test]
    fn common_stride_checks_padding_total_and_overflow() {
        let limit = 1 << 22;
        assert_eq!(stride(limit, 2, limit), Some(limit));
        assert_eq!(stride(limit + 1, 2, limit + 1), None);
        assert_eq!(stride(1 << 28, 2, 1 << 29), None);
        assert_eq!(stride(usize::MAX, 2, 1), None);
        assert_eq!(stride(3, 2, 7), None);
        assert_eq!(stride(0, 3, 0), None);
        assert_eq!(stride(3, 0, 0), None);
    }
}
