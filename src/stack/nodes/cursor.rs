//! Prove that a scalar belongs to one call before VM lowering loses the
//! original identities of reads, writes and routing operations.
use super::{Inst, JZ, LOAD, NEXT, STORE, reachable};
use crate::stack::export::Layout;
use std::collections::BTreeSet;

type Calls = (Vec<(usize, usize)>, usize, Vec<u8>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Pair {
    pub load: usize,
    pub store: usize,
}

pub(super) fn plan(
    variants: &[Vec<Vec<Inst>>],
    calls: &[Calls],
    layouts: &[Layout],
    globals: &[(usize, Vec<u8>)],
) -> Vec<Option<Pair>> {
    let mut candidates = vec![BTreeSet::new(); variants.len()];
    let mut access = Vec::new();
    for (((order, _, active), layout), (_, global)) in calls.iter().zip(layouts).zip(globals) {
        let mut count = [0usize; 256];
        // Mark external users and nonzero initializers, including -0.0.
        for &slot in active.iter().chain(global) {
            count[slot as usize] += 1;
        }
        for &(start, len, _) in &layout.fills {
            for n in &mut count[start.min(256)..(start + len).min(256)] {
                *n += 1;
            }
        }
        // Count all uses, including routing, counters and other calls.
        for &(id, index) in order {
            for i in &variants[id][index] {
                if matches!(i.op, LOAD | STORE | NEXT) {
                    count[i.arg as usize] += 1;
                }
            }
        }
        for &(id, index) in order {
            let code = &variants[id][index];
            if variants[id].len() < 2 || !code.iter().any(|i| i.op == JZ) {
                continue;
            }
            let mut reads = [None; 256];
            for (pc, i) in code.iter().enumerate() {
                if !matches!(i.op, LOAD | STORE) || i.int || count[i.arg as usize] != 2 {
                    continue;
                }
                let read = &mut reads[i.arg as usize];
                if i.op == LOAD {
                    *read = Some(pc);
                } else if let Some(load) = *read {
                    candidates[id].insert(Pair { load, store: pc });
                }
            }
        }
        access.push(count);
    }
    // A call may bypass both sites. On any other path, both must
    // reference the same private word with no third access.
    for ((order, _, _), count) in calls.iter().zip(access) {
        for &(id, index) in order {
            if candidates[id].is_empty() {
                continue;
            }
            let row = &variants[id][index];
            let live = reachable(row);
            candidates[id].retain(|p| {
                let read = &row[p.load];
                let write = &row[p.store];
                read.op == LOAD
                    && write.op == STORE
                    && !read.int
                    && !write.int
                    && ((!live[p.load] && !live[p.store])
                        || (read.arg == write.arg && count[read.arg as usize] == 2))
            });
        }
    }
    candidates
        .into_iter()
        .map(|options| options.into_iter().next())
        .collect()
}

/// Refuse a partial lowering (for example if an earlier fusion consumed
/// a site), or a record that also reads the same word as a parameter.
pub(super) fn validate(bodies: &[crate::export::asm::AsmBlock], normalized_reads: usize) -> bool {
    use crate::export::asm::{AsmNode, Operand};
    let mut changed = false;
    for body in bodies {
        let mut load = None;
        let mut store = None;
        let mut params = BTreeSet::new();
        for node in body.nodes() {
            let AsmNode::Instruction { mnemonic, operands } = node else {
                continue;
            };
            let [Operand::Immediate(index)] = operands.as_slice() else {
                continue;
            };
            match mnemonic.as_str() {
                "syn_history_load" if load.replace(*index).is_some() => return false,
                "syn_history_store" if store.replace(*index).is_some() => return false,
                "syn_normalized" => {
                    params.insert(*index);
                }
                _ => {}
            }
        }
        match (load, store) {
            (None, None) => {}
            (Some(i), Some(j)) if i == j && !params.contains(&i) && body.accepts_shared_base() => {
                changed = true
            }
            _ => return false,
        }
    }
    // Same requirements as USE_NORMALIZED and the common dispatch prolog.
    changed
        && normalized_reads >= 2
        && bodies
            .iter()
            .filter(|b| b.accepts_shared_base())
            .take(2)
            .count()
            == 2
}

// SPEC.md §119 – Löpande bas för privat skriptminne
#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack::op::{DROP, INTEGER};

    fn history(slot: u32) -> Vec<Inst> {
        vec![
            Inst {
                op: INTEGER,
                arg: 1,
                ..Default::default()
            },
            Inst {
                op: JZ,
                target: 4,
                ..Default::default()
            },
            Inst {
                op: LOAD,
                arg: slot,
                ..Default::default()
            },
            Inst {
                op: STORE,
                arg: slot,
                ..Default::default()
            },
        ]
    }
    #[test]
    fn all_calls_must_be_private_and_zero_initialized() {
        let mut layout = Layout {
            words: 256,
            stride: 256,
            ..Default::default()
        };
        let mut calls = [(vec![(0, 0), (0, 1)], 0, Vec::new())];
        let mut globals = [(0, Vec::new())];
        let variants = [vec![history(255), history(1)]];
        let check = |variants: &[Vec<Vec<Inst>>],
                     calls: &[Calls],
                     layout: &Layout,
                     globals: &[(usize, Vec<u8>)]| {
            plan(variants, calls, std::slice::from_ref(layout), globals)[0]
        };
        assert_eq!(
            check(&variants, &calls, &layout, &globals),
            Some(Pair { load: 2, store: 3 })
        );
        calls[0].2.push(255);
        assert!(check(&variants, &calls, &layout, &globals).is_none());
        calls[0].2.clear();
        globals[0].1.push(1);
        assert!(check(&variants, &calls, &layout, &globals).is_none());
        globals[0].1.clear();
        for value in [(-0.0f32).to_bits(), 1f32.to_bits()] {
            layout.fills = vec![(0, 2, value)];
            assert!(check(&variants, &calls, &layout, &globals).is_none());
        }
        layout.fills.clear();
        assert!(check(&[vec![history(1), history(1)]], &calls, &layout, &globals).is_none());
        calls[0].0.push((1, 0));
        for op in [LOAD, STORE, NEXT] {
            let mut rows = variants.to_vec();
            rows.push(vec![vec![
                Inst {
                    op,
                    arg: 1,
                    ..Default::default()
                },
                Inst {
                    op: DROP,
                    ..Default::default()
                },
            ]]);
            assert!(check(&rows, &calls, &layout, &globals).is_none());
        }
    }
}
