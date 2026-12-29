use super::Inst;
use crate::stack::op::*;

/// One invocation of a shared routine. A literal immediately before JZ
/// determines its outcome only if no other edge can enter at the jump.
pub(in crate::stack) fn reachable(code: &[Inst]) -> Vec<bool> {
    analyze(code).0
}

/// Only a single forward path may be linearized for stack planning.
pub(super) fn path(code: &[Inst]) -> Vec<bool> {
    let (live, linear) = analyze(code);
    if linear { live } else { vec![true; code.len()] }
}

pub(super) fn analyze(code: &[Inst]) -> (Vec<bool>, bool) {
    let mut linear = true;
    let mut entry = vec![false; code.len() + 1];
    for i in code {
        if matches!(i.op, JZ | JMP | NEXT) {
            entry[i.target] = true;
        }
    }
    let mut live = vec![false; code.len()];
    let mut work = vec![0];
    while let Some(pc) = work.pop() {
        if pc == code.len() || std::mem::replace(&mut live[pc], true) {
            continue;
        }
        let i = &code[pc];
        if matches!(i.op, JZ | JMP | NEXT) {
            let taken = if i.op == JMP {
                Some(true)
            } else if i.op == JZ && pc > 0 && !entry[pc] {
                let prev = &code[pc - 1];
                match prev.op {
                    INTEGER => Some(prev.arg == 0),
                    CONST => Some(f32::from_bits(prev.arg) == 0.),
                    _ => None,
                }
            } else {
                None
            };
            linear &= taken.is_some() && i.target > pc;
            if taken != Some(false) {
                work.push(i.target);
            }
            if taken == Some(true) {
                continue;
            }
        }
        work.push(pc + 1);
    }
    (live, linear)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §56.1 – Nåbarhet per instans
    #[test]
    fn alternate_entry_and_loop_keep_both_edges() {
        let mut code: Vec<_> = [
            (LOAD, 0),
            (JZ, 3),
            (CONST, 0),
            (JZ, 5),
            (LOAD, 0),
            (NEXT, 0),
        ]
        .into_iter()
        .map(|(op, target)| Inst {
            op,
            target,
            ..Inst::default()
        })
        .collect();
        code[2].arg = (-0f32).to_bits();
        assert_eq!(reachable(&code), [true; 6]);
        code[1].target = 2;
        assert_eq!(reachable(&code), [true, true, true, true, false, true]);
        code[2].op = INTEGER;
        assert_eq!(reachable(&code), [true; 6]);
    }
}
