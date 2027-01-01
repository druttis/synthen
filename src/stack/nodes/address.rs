//! Give whole blocks a common position in the scalar layout. This is a
//! preference only. The x87 emitter proves each address on the final rows.
use super::{LOAD, NEXT, Patch, STORE, reachable, sharing::Bodies};
use std::collections::{BTreeMap, BTreeSet};

/// One column per definition and instruction. A column with two different
/// addresses in one patch cannot anchor a block at a single position.
pub(super) fn priorities(patches: &[&Patch], batches: &[Bodies<'_>]) -> Vec<Vec<Option<u8>>> {
    let mut columns = BTreeMap::<(usize, usize), BTreeMap<usize, u8>>::new();
    let mut conflicts = BTreeSet::new();
    for (p, batch) in batches.iter().enumerate() {
        for (body, &(_, id)) in batch.nodes.iter().zip(&batch.names) {
            let Some(id) = id else { continue };
            let live = reachable(body);
            for (pc, inst) in body.iter().enumerate() {
                if !matches!(inst.op, LOAD | STORE | NEXT) || (inst.op == LOAD && !live[pc]) {
                    continue;
                }
                let slot = inst.arg as u8;
                if columns
                    .entry((id, pc))
                    .or_default()
                    .insert(p, slot)
                    .is_some_and(|s| s != slot)
                {
                    conflicts.insert((id, pc));
                }
            }
        }
    }
    // Maximize coverage first, preserving definition and instruction order on ties.
    let mut sorted = columns
        .into_iter()
        .filter(|(key, col)| !conflicts.contains(key) && col.len() > 1)
        .collect::<Vec<_>>();
    sorted.sort_by_key(|(_, col)| std::cmp::Reverse(col.len()));
    let mut ranks: Vec<Vec<Option<u8>>> = patches.iter().map(|p| vec![None; p.slots()]).collect();
    let mut assigned = vec![BTreeSet::new(); patches.len()];
    for (_, col) in sorted {
        if col.iter().any(|(&p, &slot)| assigned[p].contains(&slot)) {
            continue;
        }
        // Disjoint sets of patches may reuse a rank.
        let Some(pos) = (0..256).find(|&pos| col.keys().all(|&p| ranks[p].get(pos) == Some(&None)))
        else {
            continue;
        };
        for (p, slot) in col {
            ranks[p][pos] = Some(slot);
            assigned[p].insert(slot);
        }
    }
    ranks
}

pub(super) fn reorder(order: &mut [u8], ranks: &[Option<u8>], blocks: &[Vec<u8>]) {
    // Preserve all internal displacements, including modulation inputs
    // moved by destinations::place. Unranked slots keep their old order.
    let mut keys = [usize::MAX; 256];
    for (rank, item) in ranks.iter().enumerate() {
        let Some(slot) = *item else { continue };
        if let Some(block) = blocks.iter().find(|b| b.contains(&slot)) {
            for &s in block {
                keys[s as usize] = keys[s as usize].min(rank);
            }
        } else {
            keys[slot as usize] = rank;
        }
    }
    order.sort_by_key(|s| keys[*s as usize]);
}

// SPEC.md §118 – Implicita adresser i patchströmmen
#[cfg(test)]
mod tests {
    use super::*;
    use crate::stack::{Number, nodes::Inst};

    #[test]
    fn conflicting_calls_do_not_pin_different_slots_together() {
        let mut patch = Patch::empty(44100).unwrap();
        patch.initial = vec![Number::Int(0); 4];
        let calls = |a, b, c| Bodies {
            nodes: [a, b, c]
                .into_iter()
                .map(|arg| {
                    vec![Inst {
                        op: LOAD,
                        arg,
                        ..Default::default()
                    }]
                })
                .collect(),
            names: vec![(None, Some(0)), (None, Some(0)), (None, Some(1))],
            ..Default::default()
        };
        let ranks = priorities(&[&patch, &patch], &[calls(0, 1, 3), calls(2, 2, 1)]);
        assert_eq!(ranks[0], [Some(3), None, None, None]);
        assert_eq!(ranks[1], [Some(1), None, None, None]);
    }

    #[test]
    fn a_rank_moves_the_whole_block_without_allocating_dead_slots() {
        let mut order = [2, 4, 0, 255, 1];
        reorder(
            &mut order,
            &[Some(255), Some(1), Some(0)],
            &[vec![2, 4], vec![0, 3, 255]],
        );
        assert_eq!(order, [0, 255, 1, 2, 4]);
    }
}
