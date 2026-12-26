//! Facts used only by the compact exporter. The publisher still runs in
//! full, including its state changes and random draws.
use super::{Patch, op};
use std::collections::BTreeMap;

impl Patch {
    /// Audio input, gate and velocity. The implicit gate-to-active fallback
    /// is unobservable for Global lanes, which run even when inactive.
    pub(crate) fn global_frame_reads(&self) -> (bool, bool, bool) {
        let mut audio = false;
        let mut gate = false;
        let mut velocity = false;
        for (opcode, _) in self.opcodes() {
            match opcode {
                op::LEFT | op::RIGHT => audio = true,
                op::GATE => gate = true,
                op::VELOCITY => velocity = true,
                _ => {}
            }
        }
        (audio, gate, velocity)
    }

    /// Map original output slots to exact f32 bits. No facts cross a sample
    /// boundary, so reading a feedback wire can never pick up a later store.
    pub(crate) fn signal_constants(&self) -> BTreeMap<usize, u32> {
        let mut known = vec![None; self.slots()];
        let mut start = 0;
        for &(end, _) in &self.bodies {
            let mut code = &self.code[start..end];
            start = end;
            // The compiler inlines functions and keeps all control flow
            // inside a node. Invalidate every write in a branched node,
            // including loop-carried values and skipped assignments.
            let mut written = Vec::new();
            let mut branched = false;
            let mut literal = None;
            while let Some((&opcode, rest)) = code.split_first() {
                let (args, next) = rest.split_at(op::describe(opcode).1);
                code = next;
                literal = match opcode {
                    op::PUSH => Some((f32::from(args[0]) / 128.).to_bits()),
                    op::CONST => Some(u32::from_le_bytes(args.try_into().unwrap())),
                    op::LOAD => known[args[0] as usize],
                    op::STORE => {
                        let slot = args[0] as usize;
                        written.push(slot);
                        known[slot] = literal;
                        None
                    }
                    op::JZ | op::JMP | op::NEXT => {
                        branched = true;
                        None
                    }
                    _ => None,
                };
            }
            if branched {
                for slot in written {
                    known[slot] = None;
                }
            }
        }
        self.signal_outputs()
            .iter()
            .filter_map(|&(_, slot)| known[slot].map(|bits| (slot, bits)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §12 – Exportoptimering
    #[test]
    fn constants_keep_exact_bits_and_do_not_elide_draws() {
        let patch = Patch::compile(
            &["globalout a; globalout b; globalout c; a=0.25; b=-0.0; c=random();"],
            48000,
        )
        .unwrap();
        let known = patch.signal_constants();
        let ports = patch.signal_outputs();
        assert_eq!(known.len(), 2);
        assert_eq!(known[&ports[0].1], 0.25f32.to_bits());
        assert_eq!(known[&ports[1].1], (-0.0f32).to_bits());
        assert_eq!(patch.random_streams(), 1);
    }

    // SPEC.md §12 – Exportoptimering
    #[test]
    fn conditional_and_feedback_writes_are_not_constants() {
        for source in [
            "globalout a; gtin g,t; if g { a=0.25; }",
            "globalout a; gtin g,t; a=1; if t { a=0.25; }",
            "globalout a; a=a+0.125;",
            "globalout a; state n; for i in 0..3 { n+=0.1; a=n; }",
        ] {
            let patch = Patch::compile_node(source, 48000).unwrap();
            assert!(patch.signal_constants().is_empty(), "{source}");
        }
    }

    // SPEC.md §12 – Exportoptimering, §11 – Globala signaler
    #[test]
    fn frame_reads_follow_live_instructions_including_branches() {
        for (source, reads) in [
            ("globalout a; a=0.25;", (false, false, false)),
            ("globalout a; audioin l,r; a=r;", (true, false, false)),
            ("globalout a; gtin g,t; a=g;", (false, true, false)),
            ("globalout a; vin v; a=v;", (false, false, true)),
            (
                "globalout a; audioin l,r; vin v; gtin g,t; if g { a=l*v; }",
                (true, true, true),
            ),
        ] {
            let patch = Patch::compile(&[source], 48000).unwrap();
            assert_eq!(patch.global_frame_reads(), reads, "{source}");
        }
    }
}
