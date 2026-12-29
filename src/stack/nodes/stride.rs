//! Prove that one cursor can replace every voice-array descriptor. Units
//! are words, including the offset of the first group in each voice.
use super::{INDEX, Inst, SET_INDEX};
use crate::{dsp::Program, stack::export::Layout};

#[derive(Default)]
pub(super) struct Plan {
    pub starts: Vec<usize>,
    pub stride: usize,
    group: Vec<(usize, bool)>,
}

impl Plan {
    // Discard the whole plan on failure. Global and voice programs can
    // start independently, so a single cursor cannot span that boundary.
    pub fn record<'a>(
        &mut self,
        nodes: &[Vec<Inst>],
        layout: &Layout,
        prefix: usize,
        owners: impl ExactSizeIterator<Item = Option<&'a Program>>,
    ) -> bool {
        if prefix != 0 || layout.words != layout.stride || owners.len() != nodes.len() {
            return false;
        }
        let start = layout.arrays.first().map_or(0, |a| a.0);
        self.starts.push(start);
        let mut next = 0;
        let mut base = start;
        for (body, owner) in nodes.iter().zip(owners) {
            let mut used = [false; 256];
            let mut end = next;
            for i in body.iter().filter(|i| matches!(i.op, INDEX | SET_INDEX)) {
                let id = i.arg as usize;
                let Some(&(offset, len, int)) = layout.arrays.get(id) else {
                    return false;
                };
                if id < next || id >= used.len() || i.int != int || i.array != Some((offset, len)) {
                    return false;
                }
                used[id] = true;
                end = end.max(id + 1);
            }
            if end == next {
                continue;
            }
            let Some(owner) = owner else {
                return false;
            };
            // The pre-specialization declaration must still describe the
            // entire group, including declarations pruned by folding.
            let declared = owner
                .bindings
                .iter()
                .filter(|b| b.project_offset().is_none() && b.table.is_none())
                .filter_map(|b| b.length.map(|len| (len, b.integer.is_some())));
            let arrays = &layout.arrays[next..end];
            let signature = arrays.iter().map(|&(_, len, int)| (len, int));
            if used[next..end].contains(&false) || !declared.eq(signature.clone()) {
                return false;
            }
            let mut cursor = base;
            for &(offset, len, _) in arrays {
                if offset != cursor || len == 0 || len > layout.words.saturating_sub(cursor) {
                    return false;
                }
                cursor += len;
            }
            if self.group.is_empty() {
                self.group.extend(signature);
                self.stride = cursor - base;
            } else if !signature.eq(self.group.iter().copied()) {
                return false;
            }
            next = end;
            base = cursor;
        }
        next == layout.arrays.len() && (next == 0 || base == layout.words)
    }

    pub fn apply(&self, body: &mut [Inst]) {
        let Some(base) = body.iter().filter_map(|i| i.array.map(|a| a.0)).min() else {
            return;
        };
        for i in body.iter_mut() {
            if let Some((offset, _)) = &mut i.array {
                *offset -= base;
                i.arg = 0;
                i.stepped = true;
            }
        }
        // This survives prefix and continuation splitting because shape()
        // preserves stride and only one emitted segment contains this op.
        body.last_mut().unwrap().stride = self.stride;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dsp,
        export::Strategy,
        stack::{Patch, nodes},
    };

    const SOURCE: &str = "float ring[17]; int pos[3]; out y;
        y = ring[pos[0]]; ring[pos[0]] = y + 1; pos[0] = pos[0] + 1;";

    fn build(patches: &[&Patch], operands: bool) -> nodes::Program {
        nodes::build_with_operands(
            patches,
            Strategy::Shared,
            Default::default(),
            true,
            Default::default(),
            operands,
        )
        .unwrap()
    }

    // SPEC.md §51.4 – Stegad arraybas
    #[test]
    fn shared_continuation_advances_the_cursor_exactly_once() {
        use crate::stack::{
            op::{CONST, DROP},
            x87,
        };
        let patch = Patch::compile_node(SOURCE, 44100).unwrap();
        let layout = patch.layout(&(0..patch.slots()).map(|i| i as u8).collect::<Vec<_>>());
        let mut body = nodes::decode(&patch, &patch.code[..patch.bodies[0].0]);
        for i in &mut body {
            if matches!(i.op, INDEX | SET_INDEX) {
                let (offset, len, _) = layout.arrays[i.arg as usize];
                i.array = Some((offset, len));
            }
        }
        let mut plan = Plan::default();
        assert!(plan.record(
            std::slice::from_ref(&body),
            &layout,
            0,
            patch.identities.iter().map(Some)
        ));
        plan.apply(&mut body);
        // Two different definitions share a prefix and a suffix, with
        // a short extra expression between them in the longer one.
        let expression = [
            Inst {
                op: CONST,
                ..Default::default()
            },
            Inst {
                op: DROP,
                depth: 1,
                ..Default::default()
            },
        ];
        let mut shorter = expression.to_vec();
        shorter.extend_from_slice(&expression);
        let mut longer = shorter.clone();
        longer.extend_from_slice(&expression);
        shorter.extend_from_slice(&body);
        longer.extend_from_slice(&body);
        let variants = [vec![shorter], vec![longer]];
        let shared = nodes::sharing::Plan::new(&variants, &[false; 2], Strategy::Shared);
        let mut asm = String::new();
        shared.emit(&mut asm, &variants, &mut x87::Pool::default());
        assert_eq!(asm.matches("call resume_0").count(), 2);
        assert_eq!(asm.matches("add ebp, 20\n").count(), 1);
        assert!(
            asm.split_once("resume_0:")
                .unwrap()
                .1
                .contains("add ebp, 20\n")
        );
    }

    // SPEC.md §51.4 – Stegad arraybas
    #[test]
    fn cursor_follows_execution_order_and_restarts_at_each_patch() {
        let pair = Patch::compile(&[SOURCE, "out y; y = 1;", SOURCE], 44100).unwrap();
        let single = Patch::compile_node(SOURCE, 44100).unwrap();
        let empty = Patch::compile_node("out y; y = 1;", 44100).unwrap();
        let patches = [&pair, &empty, &single];
        let program = build(&patches, true);
        let starts = program.array_starts.unwrap();
        assert_eq!(
            starts,
            [
                program.layouts[0].words - 40,
                0,
                program.layouts[2].words - 20
            ]
        );
        assert!(program.layouts.iter().all(|l| l.arrays.is_empty()));
        assert!(program.asm.contains("add ebp, 20\n"));
        assert!(program.asm.contains("cmp eax, 17\n"));
        assert!(program.asm.contains("cmp eax, 3\n"));
        assert!(program.asm.contains("add eax, ebp\n"));
        let ordinary = build(&patches, false);
        assert!(ordinary.array_starts.is_none());
        assert!(!ordinary.asm.contains("add ebp, 20\n"));
    }

    // SPEC.md §51.4 – Stegad arraybas
    #[test]
    fn a_mismatch_in_the_last_patch_keeps_all_descriptors() {
        let pair = Patch::compile(&[SOURCE, SOURCE], 44100).unwrap();
        let wrong_len = Patch::compile_node(&SOURCE.replace("[17]", "[18]"), 44100).unwrap();
        let wrong_type = Patch::compile_node(
            "float ring[17]; float pos[3]; out y; y=ring[0]+pos[0];",
            44100,
        )
        .unwrap();
        let partial =
            Patch::compile_node("float ring[17]; int pos[3]; out y; y=ring[0];", 44100).unwrap();
        for last in [&wrong_len, &wrong_type, &partial] {
            let program = build(&[&pair, last], true);
            assert!(program.array_starts.is_none());
            assert!(!program.asm.contains("add ebp, 20\n"));
        }
    }

    // SPEC.md §51.4 – Stegad arraybas
    #[test]
    fn require_unambiguous_ownership_contiguous_storage_and_no_prefix() {
        let owner = dsp::node_identity(SOURCE).unwrap();
        let mut layout = Layout {
            arrays: vec![(5, 17, false), (22, 3, true)],
            words: 25,
            stride: 25,
            ..Default::default()
        };
        let mut body = vec![
            Inst {
                op: INDEX,
                int: true,
                arg: 1,
                array: Some((22, 3)),
                ..Default::default()
            },
            Inst {
                op: SET_INDEX,
                array: Some((5, 17)),
                ..Default::default()
            },
        ];
        let nodes = [body.clone()];
        assert!(!Plan::default().record(&nodes, &layout, 1, [Some(&owner)].into_iter()));
        assert!(!Plan::default().record(&nodes, &layout, 0, [None].into_iter()));
        assert!(!Plan::default().record(
            &[body.clone(), body.clone()],
            &layout,
            0,
            [Some(&owner); 2].into_iter()
        ));
        let mut plan = Plan::default();
        assert!(plan.record(&nodes, &layout, 0, [Some(&owner)].into_iter()));
        plan.apply(&mut body);
        assert_eq!(body[0].array, Some((17, 3)));
        assert_eq!(body[1].array, Some((0, 17)));
        assert!(body.iter().all(|i| i.stepped && i.arg == 0));
        assert_eq!(body[0].stride, 0);
        assert_eq!(body[1].stride, 20);
        assert_ne!(nodes::shape(&body), nodes::shape(&nodes[0]));
        layout.arrays[1].0 -= 1;
        let mut overlap = nodes;
        overlap[0][0].array = Some((21, 3));
        assert!(!Plan::default().record(&overlap, &layout, 0, [Some(&owner)].into_iter()));
    }
}
