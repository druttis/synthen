//! Delete a constant store hidden by a subsequent store in a straight-line block.
use super::{Inst, SKIP};
use crate::stack::op::*;

pub(super) fn overwrites(code: &mut Vec<Inst>) {
    // At this point STORE always targets a private voice slot. Project,
    // array and audio writes use distinct opcodes. Only drop pure producers.
    let mut pending: [Option<usize>; 256] = [None; 256];
    // Preserve the first store's position when the later constant can be
    // hoisted. This keeps equivalent straight-line blocks in the same order.
    let mut targets = vec![false; code.len() + 1];
    for i in code.iter().filter(|i| matches!(i.op, JZ | JMP | NEXT)) {
        targets[i.target] = true;
    }
    let mut replacements = Vec::new();
    let mut remove = vec![false; code.len()];
    for (pc, i) in code.iter().enumerate() {
        if targets[pc] {
            pending.fill(None);
        }
        match i.op {
            LOAD => pending[i.arg as usize] = None,
            STORE => {
                let slot = i.arg as usize;
                let constant = pc > 0
                    && matches!(code[pc - 1].op, INTEGER | CONST)
                    && code[pc - 1].depth == 0
                    && !targets[pc];
                if let Some(first) = pending[slot].take() {
                    if constant && code[first].op == code[pc - 1].op {
                        replacements.push((first, code[pc - 1].arg));
                        remove[pc - 1] = true;
                        remove[pc] = true;
                        pending[slot] = Some(first);
                        continue;
                    }
                    remove[first] = true;
                    remove[first + 1] = true;
                }
                if constant {
                    pending[slot] = Some(pc - 1);
                }
            }
            JZ | JMP | NEXT | RANDOM | SKIP => pending.fill(None),
            _ => {}
        }
    }
    if !remove.contains(&true) {
        return;
    }
    for (pc, arg) in replacements {
        code[pc].arg = arg;
    }
    let mut remap = Vec::with_capacity(code.len() + 1);
    let mut pos = 0;
    for &deleted in &remove {
        remap.push(pos);
        pos += usize::from(!deleted);
    }
    remap.push(pos);
    let mut pc = 0;
    code.retain_mut(|i| {
        if matches!(i.op, JZ | JMP | NEXT) {
            i.target = remap[i.target];
        }
        pc += 1;
        !remove[pc - 1]
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(ops: &[u8]) -> Vec<Inst> {
        ops.iter()
            .map(|&op| Inst {
                op,
                ..Default::default()
            })
            .collect()
    }

    // SPEC.md §51.3 – Delade loopar och heltal
    #[test]
    fn overwrites_relocate_branch_and_loop_targets() {
        let mut code = node(&[JZ, INTEGER, STORE, INTEGER, STORE, NEXT]);
        code[0].target = code.len();
        code[5].target = 1;
        code[1].arg = 123;
        code[3].arg = 456;
        overwrites(&mut code);
        assert_eq!(code.len(), 4);
        assert_eq!(code[0].target, 4);
        assert_eq!(code[3].target, 1);
        assert_eq!(code[1].arg, 456);
    }

    // SPEC.md §51.3 – Delade loopar och heltal
    #[test]
    fn never_drop_an_observable_value() {
        for barrier in [LOAD, JZ, NEXT, JMP, RANDOM] {
            let mut code = node(&[CONST, STORE, barrier, CONST, STORE]);
            let old = code.clone();
            overwrites(&mut code);
            assert_eq!(code, old);
        }
        let mut code = node(&[RANDOM, STORE, CONST, STORE, CONST, PROJECT_STORE]);
        overwrites(&mut code);
        assert_eq!(code.len(), 6);
    }
}
