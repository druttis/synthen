//! Sequencer specialization independent of the node dispatch strategy.
use super::{SongAsm, patterns::Patterns};
use crate::{cell::Cell, stack::Patch};
use std::{collections::BTreeSet, fmt::Write};

const MARKER: &str = "; seq-options:";

/// Keep the facts with the sequencer when a packing pass replaces the DSP.
/// The comment itself has no effect on a normal export.
pub(super) fn metadata(
    out: &mut impl super::templates::Sink,
    sections: &[((usize, usize), usize)],
    tracks: usize,
    patches: &[&Patch],
    blocks: &Patterns,
) {
    // Track voices receive fresh inputs. Graph::set_global forbids voice
    // inputs in their Global prefixes. Include FX and pre_sample.
    let mut reads = BTreeSet::new();
    for &((_, id), _) in &sections[tracks..] {
        for (_, name) in patches[id].opcodes() {
            reads.insert(name);
        }
    }

    out.push_str(MARKER);
    for field in ["NOTE", "GATE", "TRIGGER", "VELOCITY"] {
        if !reads.contains(field) {
            write!(out, " SKIP_{field}").unwrap();
        }
    }
    let off = Cell::OFF.code();
    if tracks != 0
        && !blocks.notes.iter().any(|b| b.contains(&off))
        && !blocks
            .full
            .iter()
            .any(|b| b.iter().step_by(2).any(|&n| n == off))
    {
        out.push_str(" NO_OFF");
    }
    out.push_str("\n");
}

impl SongAsm {
    /// Activate optional sequencer paths without changing the reference.
    /// Older exports without a compiler-generated proof are left alone.
    pub fn specialized_player(&self) -> Option<Self> {
        let (prefix, options) = self.source.rsplit_once(MARKER)?;
        let (flags, end) = options.split_once('\n')?;
        let split = prefix.find("%ifdef SEQ_SPECIALIZED")?;
        let mut source = prefix[..split].to_owned();
        source.push_str("%define SEQ_SPECIALIZED 1\n");
        for flag in flags.split_ascii_whitespace() {
            match flag {
                "SKIP_NOTE" | "SKIP_GATE" | "SKIP_TRIGGER" | "SKIP_VELOCITY" | "NO_OFF" => {
                    writeln!(source, "%define SEQ_{flag} 1").unwrap()
                }
                _ => return None,
            }
        }
        source.push_str(&prefix[split..]);
        source.push_str(end);
        Some(Self {
            source,
            voices: self.voices,
            stolen: self.stolen,
            dsp: self.dsp.clone(),
            facts: self.facts.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export,
        project::{MASTER, Project, Track},
        vm::Graph,
    };

    fn fixture(off: bool) -> SongAsm {
        let mut p = Project::new(48000, 127, 4, 4).unwrap();
        let synth = p.add_patch("Synth");
        let clock = p.add_patch("Silent");
        let fx = p.add_patch("Tail");
        let lane = p.add_lane();
        p.configure_lane(lane, Some(fx), Some(lane)).unwrap();
        p.configure_lane(MASTER, Some(fx), None).unwrap();
        for patch in [synth, clock] {
            p.add_track(Track {
                patch,
                destination: MASTER,
                label: Default::default(),
            })
            .unwrap();
        }
        let id = p.add_pattern(Default::default());
        *p.cell_mut(id, 0, 0).unwrap() = Cell::note(58, 121).unwrap();
        if off {
            *p.cell_mut(id, 0, 1).unwrap() = Cell::OFF;
        }
        p.append(id).unwrap();
        export::compile_scoped(
            &p,
            |id, keep| {
                let mut graph = Graph::default();
                let node = graph.add(match id {
                    0 => "vin v; gtin g,t; audioout l,r; l=v*g; r=t;",
                    1 => "out y; y=random();",
                    _ => {
                        "audioin a,b; gtin g,t; nin n; float z; audioout l,r;
                          l=z*g; r=b+n; z=z*0.999+a*0.001+random()*0.0001;"
                    }
                })?;
                if id == clock.index() {
                    graph.set_global(node, true)?;
                }
                Patch::compile_song_graph(graph, 48000, &[], keep)
            },
            export::Precision::Float32,
            |id| id == clock.index(),
        )
        .unwrap()
    }

    // SPEC.md §20.2 – Låtspecifik spelare
    #[test]
    fn distinguish_velocity_from_off_and_keep_global_and_fx_inputs() {
        for off in [false, true] {
            let original = fixture(off);
            let small = original.specialized_player().unwrap();
            assert_ne!(small.source.contains("%define SEQ_NO_OFF "), off);
            assert!(!small.source.contains("%define SEQ_SKIP_GATE "));
            assert!(!small.source.contains("%define SEQ_SKIP_NOTE "));
            assert!(small.source.contains("%define SEQ_SKIP_VELOCITY "));
            assert!(small.specialized_player().is_none());
            assert!(!original.source.contains("%define SEQ_SPECIALIZED "));
        }
    }

    // SPEC.md §20.11 – Jämförelse, verifiering och urval
    #[cfg(windows)]
    #[test]
    fn compare_all_samples_with_reference() {
        let bits = |song: &SongAsm| {
            crate::export::win32::render(&song.source)
                .into_iter()
                .map(|pair| pair.map(f32::to_bits))
                .collect::<Vec<_>>()
        };
        for off in [true, false] {
            let original = fixture(off);
            let reference = bits(&original);
            assert!(bits(&original.specialized_player().unwrap()) == reference);
            let direct = original.direct().unwrap();
            assert!(bits(&direct.specialized_player().unwrap()) == reference);
        }
    }
}
