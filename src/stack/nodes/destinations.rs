//! An incoming modulation can occupy a word in the consumer's block.
//! Rehome the existing word, never copy a sample or introduce a second
//! writer. Producer, consumer and initializer use the same permutation.
use super::{LOAD, Patch, sharing::Bodies};
use std::collections::BTreeMap;

struct Input {
    slot: u8,
    node: usize,
    column: (usize, usize),
}

// A single invocation already uses direct addresses. Move a column only
// when every instance can put the same read at the same displacement.
pub(super) fn place(patches: &[&Patch], batches: &[Bodies<'_>], types: usize) -> Vec<Vec<Vec<u8>>> {
    let mut uses = vec![0; types];
    let mut counts = BTreeMap::new();
    let mut candidates = Vec::new();
    for (patch, batch) in patches.iter().zip(batches) {
        for id in batch.names.iter().filter_map(|&(_, id)| id) {
            uses[id] += 1;
        }
        let inputs = incoming(patch, batch);
        for input in &inputs {
            *counts.entry(input.column).or_insert(0usize) += 1;
        }
        candidates.push(inputs);
    }
    patches
        .iter()
        .zip(candidates)
        .map(|(patch, inputs)| {
            let mut blocks = vec![Vec::new(); patch.bodies.len()];
            let mut moved = vec![false; patch.slots()];
            for input in inputs {
                let count = uses[input.column.0];
                if count > 1 && counts[&input.column] == count {
                    blocks[input.node].push(input.slot);
                    moved[input.slot as usize] = true;
                }
            }
            // Keep the first read nearest the private block even when a
            // varying number of outputs survives stack forwarding.
            for (block, private) in blocks.iter_mut().zip(&patch.private_slots) {
                block.reverse();
                block.extend(private.iter().copied().filter(|&s| !moved[s as usize]));
            }
            blocks
        })
        .collect()
}

fn incoming(patch: &Patch, batch: &Bodies<'_>) -> Vec<Input> {
    let mut owner = vec![None; patch.slots()];
    let mut movable = vec![true; patch.slots()];
    for (node, slots) in patch.private_slots.iter().enumerate() {
        for &slot in slots {
            owner[slot as usize] = Some(node);
            movable[slot as usize] = false;
        }
    }
    for &(_, _, slot) in &patch.outputs {
        movable[slot as usize] = true;
    }
    for &slot in patch.global_slots.iter().chain(&patch.active_slots) {
        movable[slot as usize] = false;
    }

    // Only non-empty DSP bodies have a definition in the decoded batch.
    // Fan-in and feedback snapshots are separate operations.
    let mut dsp = patch
        .bodies
        .iter()
        .zip(&patch.routing_ends)
        .enumerate()
        .filter_map(|(id, ((end, _), route))| (end > route).then_some(id));
    let mut incoming = Vec::new();
    let mut reader = vec![None; patch.slots()];
    for (body, (_, definition)) in batch.nodes.iter().zip(&batch.names) {
        let node = definition.map(|_| dsp.next().unwrap());
        for (pc, i) in body.iter().enumerate().filter(|(_, i)| i.op == LOAD) {
            let slot = i.arg as usize;
            if !movable[slot] {
                continue;
            }
            if let (Some(id), Some(ty)) = (node, *definition)
                && owner[slot].is_none_or(|writer| {
                    writer < id && (writer < patch.global_nodes) == (id < patch.global_nodes)
                })
                && reader[slot].is_none_or(|r| r == id)
            {
                if reader[slot].is_none() {
                    incoming.push(Input {
                        slot: slot as u8,
                        node: id,
                        column: (ty, pc),
                    });
                    reader[slot] = Some(id);
                }
            } else {
                movable[slot] = false;
            }
        }
    }
    incoming.retain(|input| movable[input.slot as usize]);
    incoming
}

// SPEC.md §54.5 – Destinationsstyrd modulation
#[test]
fn shared_reader_in_one_patch_keeps_the_column_external_everywhere() {
    use super::{Inst, Number};
    let mut patch = Patch::empty(48000).unwrap();
    patch.initial = vec![Number::Float(0.); 3];
    patch.private_slots = vec![vec![0], vec![1], vec![2]];
    patch.outputs.push((0, "signal".into(), 0));
    patch.bodies = vec![(1, None), (2, None), (3, None)];
    patch.routing_ends = vec![0, 1, 2];
    let row = |fan_out: bool| {
        let read = Inst {
            op: LOAD,
            arg: 0,
            ..Default::default()
        };
        Bodies {
            nodes: vec![
                vec![],
                vec![read.clone()],
                if fan_out { vec![read] } else { vec![] },
            ],
            names: vec![(None, Some(0)), (None, Some(1)), (None, Some(2))],
            ..Default::default()
        }
    };
    let patches = [&patch, &patch];
    let shared = place(&patches, &[row(false), row(true)], 3);
    assert!(shared.iter().all(|blocks| blocks == &patch.private_slots));
    let single = place(&patches, &[row(false), row(false)], 3);
    assert!(
        single
            .iter()
            .all(|blocks| blocks[0].is_empty() && blocks[1] == [0, 1])
    );
}
