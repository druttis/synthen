//! Intersect dead literal stores across the callers of each definition.
use super::{Inst, Patch, reach, sharing::Bodies};
use crate::stack::op::*;
use std::collections::BTreeMap;

pub(super) fn eliminate(
    patches: &[&Patch],
    decoded: &[Bodies<'_>],
    original: &mut [Vec<Vec<Inst>>],
) {
    let mut removable = BTreeMap::<usize, Vec<bool>>::new();
    for ((patch, batch), nodes) in patches.iter().zip(decoded).zip(original.iter()) {
        let paths: Vec<_> = nodes.iter().map(|body| reach::analyze(body)).collect();
        let mut protected = [false; 256];
        for &slot in patch.active_slots.iter().chain(&patch.global_slots) {
            protected[slot as usize] = true;
        }
        // Global runs on a separate schedule from individual voices.
        for op in nodes[..batch.prefix].iter().flatten() {
            if matches!(op.op, LOAD | STORE | NEXT) {
                protected[op.arg as usize] = true;
            }
        }
        // First find reads of the previous sample. Start the second walk
        // with that demand so the final write feeding a back edge survives.
        let mut needed = [false; 256];
        for record in [false, true] {
            for n in (0..nodes.len()).rev() {
                let body = &nodes[n];
                let (live, linear) = &paths[n];
                let mut candidates = batch.names[n].1.filter(|_| record).map(|id| {
                    let flags = removable
                        .entry(id)
                        .or_insert_with(|| vec![true; body.len()]);
                    if flags.len() != body.len() {
                        flags.clear();
                    }
                    flags
                });
                for (pc, op) in body.iter().enumerate().rev() {
                    if let Some(flags) = &mut candidates
                        && !flags.is_empty()
                        && flags[pc]
                    {
                        flags[pc] = op.op == STORE
                            && pc > 0
                            && op.depth == 1
                            && matches!(body[pc - 1].op, CONST | INTEGER)
                            && body[pc - 1].depth == 0
                            && !protected[op.arg as usize]
                            && (!live[pc] || (*linear && !needed[op.arg as usize]));
                    }
                    if live[pc] {
                        match op.op {
                            LOAD | NEXT => needed[op.arg as usize] = true,
                            // Conditional stores and loops cannot prove a kill.
                            STORE if *linear => needed[op.arg as usize] = false,
                            _ => {}
                        }
                    }
                }
                if let Some(flags) = candidates
                    && !flags.is_empty()
                {
                    // A jump may target the literal, but not enter at its store.
                    for op in body.iter().filter(|i| matches!(i.op, JZ | JMP | NEXT)) {
                        if let Some(flag) = flags.get_mut(op.target) {
                            *flag = false;
                        }
                    }
                }
            }
        }
    }
    for (batch, nodes) in decoded.iter().zip(original) {
        for (&(_, owner), body) in batch.names.iter().zip(nodes) {
            if let Some(flags) = owner.and_then(|id| removable.get(&id))
                && flags.contains(&true)
            {
                erase(body, flags);
            }
        }
    }
}

fn erase(body: &mut Vec<Inst>, stores: &[bool]) {
    let remove = |pc: usize| stores[pc] || stores.get(pc + 1) == Some(&true);
    let mut positions = Vec::with_capacity(body.len() + 1);
    positions.push(0);
    for pc in 0..body.len() {
        positions.push(positions[pc] + usize::from(!remove(pc)));
    }
    let mut pc = 0;
    body.retain_mut(|i| {
        if matches!(i.op, JZ | JMP | NEXT) {
            i.target = positions[i.target];
        }
        pc += 1;
        !remove(pc - 1)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(op: u8, arg: u32, depth: usize) -> Inst {
        Inst {
            op,
            arg,
            depth,
            ..Inst::default()
        }
    }

    fn caller(slot: u32, overwrite: bool, read: bool) -> Bodies<'static> {
        let body = vec![
            ins(CONST, 0, 0),
            ins(STORE, slot, 1),
            ins(INTEGER, u32::from(overwrite), 0),
            Inst {
                target: 6,
                ..ins(JZ, 0, 1)
            },
            ins(VELOCITY, 0, 0),
            ins(STORE, slot, 1),
        ];
        let mut batch = Bodies {
            nodes: vec![body],
            names: vec![(None, Some(0))],
            ..Bodies::default()
        };
        if read {
            batch.nodes.push(vec![ins(LOAD, slot, 0), ins(OUT, 0, 1)]);
            batch.names.push((None, None));
        }
        batch
    }

    fn run(patch: &Patch, callers: &[Bodies<'_>]) -> Vec<Vec<Vec<Inst>>> {
        let mut code: Vec<_> = callers.iter().map(|b| b.nodes.clone()).collect();
        eliminate(&vec![patch; callers.len()], callers, &mut code);
        code
    }

    // SPEC.md §57.2 – Olästa skrivningar
    #[test]
    fn overwritten_or_unread_in_all_callers_relocates_the_shared_jump() {
        let patch = Patch::compile_node("audioout l,r; l=0; r=0;", 48000).unwrap();
        let code = run(&patch, &[caller(3, true, true), caller(7, false, false)]);
        for nodes in code {
            let body = &nodes[0];
            assert_eq!(body.len(), 4);
            assert_eq!(body[0].op, INTEGER);
            assert_eq!(body[1].target, body.len());
        }
        let live = run(&patch, &[caller(3, true, true), caller(7, false, true)]);
        assert!(live.iter().all(|nodes| nodes[0][0].op == CONST));
    }

    // SPEC.md §57.2 – Olästa skrivningar
    #[test]
    fn feedback_dynamic_branches_loops_and_draws_are_preserved() {
        let patch = Patch::compile_node("audioout l,r; l=0; r=0;", 48000).unwrap();
        let mut feedback = caller(0, false, true);
        feedback.nodes.reverse();
        feedback.names.reverse();
        let mut dynamic = caller(0, true, true);
        dynamic.nodes[0][2] = ins(GATE, 0, 0);
        let mut looping = caller(0, true, true);
        looping.nodes[0].push(Inst {
            target: 0,
            limit: 2,
            ..ins(NEXT, 1, 0)
        });
        let mut rng = caller(0, true, true);
        rng.nodes[0][0].op = RANDOM;
        for batch in [feedback, dynamic, looping, rng] {
            assert_eq!(run(&patch, std::slice::from_ref(&batch))[0], batch.nodes);
        }
    }

    // SPEC.md §57.2 – Olästa skrivningar
    #[test]
    fn global_and_active_slots_are_not_local_scratch() {
        let mut patch = Patch::compile_node("audioout l,r; l=0; r=0;", 48000).unwrap();
        patch.active_slots.push(1);
        patch.global_slots.push(2);
        let global = Bodies {
            prefix: 1,
            ..caller(0, true, true)
        };
        for batch in [global, caller(1, false, false), caller(2, false, false)] {
            assert_eq!(run(&patch, std::slice::from_ref(&batch))[0], batch.nodes);
        }
    }
}
