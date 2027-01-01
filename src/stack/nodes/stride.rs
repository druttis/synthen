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

    // Called after record has proved complete groups in execution order.
    // Keep descriptors indexed by logical ID until apply makes offsets relative.
    pub(super) fn short_first(&self, layout: &mut Layout, nodes: &mut [Vec<Inst>]) -> Option<()> {
        let arrays = &layout.arrays;
        if layout.words != layout.stride || layout.words > u32::MAX as usize / 4 {
            return None;
        }
        let Some(&(first, _, _)) = arrays.first() else {
            return Some(());
        };
        let count = self.group.len();
        if count == 0 || !arrays.len().is_multiple_of(count) {
            return None;
        }
        let mut order: Vec<_> = (0..count).collect();
        order.sort_by_key(|&id| self.group[id].0);
        let mut moved = arrays.clone();
        let mut base = first;
        for group in moved.chunks_exact_mut(count) {
            let mut end = base;
            for (&(offset, len, int), &expected) in group.iter().zip(&self.group) {
                if offset != end || len == 0 || (len, int) != expected {
                    return None;
                }
                end = end.checked_add(len)?;
            }
            if end > layout.words || end - base != self.stride {
                return None;
            }
            for &id in &order {
                group[id].0 = base;
                base += group[id].1;
            }
        }
        if base != layout.words {
            return None;
        }

        // A fill belongs to the scalar prefix or to exactly one array.
        // Preserve the displacement inside that array and all initializer bits.
        let mut fills = layout.fills.clone();
        let mut end = 0;
        for (start, len, _) in &mut fills {
            if *len == 0 || *start < end {
                return None;
            }
            end = start.checked_add(*len)?;
            if end <= first {
                continue;
            }
            let id = arrays.partition_point(|a| a.0 <= *start).checked_sub(1)?;
            if end > arrays[id].0 + arrays[id].1 {
                return None;
            }
            *start = moved[id].0 + (*start - arrays[id].0);
        }
        fills.sort_unstable_by_key(|f| f.0);
        for i in nodes
            .iter_mut()
            .flatten()
            .filter(|i| matches!(i.op, INDEX | SET_INDEX))
        {
            let id = i.arg as usize;
            let &(offset, len, int) = arrays.get(id)?;
            if i.stepped || i.int != int || i.array != Some((offset, len)) {
                return None;
            }
            i.array = Some((moved[id].0, len));
        }
        layout.arrays = moved;
        layout.fills = fills;
        Some(())
    }

    pub fn apply(&self, body: &mut [Inst], pointer: bool) {
        let Some(base) = body.iter().filter_map(|i| i.array.map(|a| a.0)).min() else {
            return;
        };
        for i in body.iter_mut() {
            if let Some((offset, _)) = &mut i.array {
                *offset -= base;
                i.arg = 0;
                i.stepped = true;
                i.byte_pointer = pointer;
            }
        }
        // This survives prefix and continuation splitting because shape()
        // preserves stride and only one emitted segment contains this op.
        let last = body.last_mut().unwrap();
        last.stride = self.stride;
        last.byte_pointer = pointer;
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

    // SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
    #[test]
    fn short_arrays_move_stably_with_initial_values_in_each_group() {
        let owner = dsp::node_identity(
            "float ring[40]; int pos[2]; float mix[2]; out y; y=ring[pos[0]]+mix[0];",
        )
        .unwrap();
        let mut layout = Layout {
            words: 91,
            stride: 91,
            arrays: vec![
                (3, 40, false),
                (43, 2, true),
                (45, 2, false),
                (47, 40, false),
                (87, 2, true),
                (89, 2, false),
            ],
            fills: vec![
                (2, 1, 1),
                (3, 40, 0x80000000),
                (43, 2, u32::MAX),
                (46, 1, 7),
                (47, 40, 9),
                (89, 2, 11),
            ],
        };
        let body = |base: usize| {
            [(2, INDEX), (0, SET_INDEX), (1, INDEX), (0, INDEX)]
                .map(|(id, op)| {
                    let (offset, len, int) = layout.arrays[base + id];
                    Inst {
                        op,
                        int,
                        arg: (base + id) as u32,
                        array: Some((offset, len)),
                        ..Default::default()
                    }
                })
                .to_vec()
        };
        let mut nodes = [body(0), body(3)];
        let mut plan = Plan::default();
        assert!(plan.record(&nodes, &layout, 0, [Some(&owner); 2].into_iter()));
        plan.short_first(&mut layout, &mut nodes).unwrap();
        assert_eq!(plan.starts, [3]);
        assert_eq!(
            layout.arrays,
            [
                (7, 40, false),
                (3, 2, true),
                (5, 2, false),
                (51, 40, false),
                (47, 2, true),
                (49, 2, false)
            ]
        );
        assert_eq!(
            layout.fills,
            [
                (2, 1, 1),
                (3, 2, u32::MAX),
                (6, 1, 7),
                (7, 40, 0x80000000),
                (49, 2, 11),
                (51, 40, 9)
            ]
        );
        for body in &mut nodes {
            for i in body.iter() {
                let (offset, len, int) = layout.arrays[i.arg as usize];
                assert_eq!((i.array, i.int), (Some((offset, len)), int));
            }
            plan.apply(body, false);
            assert_eq!(
                body.iter().map(|i| i.array.unwrap()).collect::<Vec<_>>(),
                [(2, 2), (4, 40), (0, 2), (4, 40)]
            );
            assert_eq!(body.last().unwrap().stride, 44);
        }
        let mut empty = Layout {
            words: 2,
            stride: 2,
            fills: vec![(0, 1, 7)],
            ..Default::default()
        };
        plan.short_first(&mut empty, &mut []).unwrap();
        assert_eq!(empty.fills, [(0, 1, 7)]);
    }

    // SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
    #[test]
    fn short_first_rejects_crossing_and_overflowing_ranges() {
        let plan = Plan {
            starts: vec![1],
            stride: 20,
            group: vec![(17, false), (3, true)],
        };
        let mut layout = Layout {
            words: 21,
            stride: 21,
            arrays: vec![(1, 17, false), (18, 3, true)],
            ..Default::default()
        };
        for fills in [
            vec![(0, 2, 1)],
            vec![(17, 2, 1)],
            vec![(20, 2, 1)],
            vec![(1, 0, 1)],
            vec![(1, 4, 1), (4, 2, 1)],
            vec![(1, usize::MAX, 1)],
        ] {
            layout.fills = fills;
            assert!(plan.short_first(&mut layout, &mut []).is_none());
        }
        layout.fills.clear();
        let invalid = Inst {
            op: SET_INDEX,
            arg: 1,
            int: true,
            array: Some((17, 3)),
            ..Default::default()
        };
        assert!(
            plan.short_first(&mut layout, &mut [vec![invalid]])
                .is_none()
        );
        layout.stride = 18;
        assert!(plan.short_first(&mut layout, &mut []).is_none());
        layout.stride = 21;
        layout.arrays[1].0 = 17;
        assert!(plan.short_first(&mut layout, &mut []).is_none());
        let base = u32::MAX as usize / 4 - 19;
        layout.arrays = vec![(base, 17, false), (base + 17, 3, true)];
        layout.words = base + 20;
        layout.stride = layout.words;
        assert!(plan.short_first(&mut layout, &mut []).is_none());
    }

    // SPEC.md §51.4 – Stegad arraybas
    // SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
    #[test]
    fn shared_continuation_advances_the_cursor_exactly_once() {
        for pointer in [false, true] {
            check_continuation(pointer);
        }
    }

    fn check_continuation(pointer: bool) {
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
        plan.apply(&mut body, pointer);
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
        let step = if pointer {
            "add ebp, 80\n"
        } else {
            "add ebp, 20\n"
        };
        assert_eq!(asm.matches("add ebp, ").count(), 1);
        assert!(asm.split_once("resume_0:").unwrap().1.contains(step));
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
        plan.apply(&mut body, false);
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
