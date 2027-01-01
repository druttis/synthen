//! Replace empty trailing iterations with a shorter NEXT limit.
use super::{Inst, bounds};
use crate::stack::op::*;

#[derive(Clone, Copy)]
pub(super) enum Limit {
    Fixed(u32),
    Column(usize),
}

type Calls = (Vec<(usize, usize)>, usize, Vec<u8>);

pub(in crate::stack) fn mark(
    variants: &mut [Vec<Vec<Inst>>],
    calls: &[Calls],
    globals: &[(usize, Vec<u8>)],
) {
    if !variants
        .iter()
        .any(|rows| rows[0].iter().any(|i| i.op == NEXT))
    {
        return;
    }
    for ((order, _, active), (_, global)) in calls.iter().zip(globals) {
        // A shorter loop changes the final value of its counter. Require
        // that every use, including implicit readers, belongs to the loop.
        let mut uses = [0usize; 256];
        for &slot in active.iter().chain(global) {
            uses[slot as usize] += 1;
        }
        for &(id, index) in order {
            for i in &variants[id][index] {
                if matches!(i.op, LOAD | STORE | NEXT) {
                    uses[i.arg as usize] += 1;
                }
            }
        }
        for &(id, index) in order {
            let row = &mut variants[id][index];
            for end in 0..row.len() {
                let Some((start, _, slot, _)) = bounds::counter(row, end) else {
                    continue;
                };
                let head = row[end].target;
                if start != head + 4 || !(1..=row[end].limit.min(255)).contains(&row[head + 1].arg)
                {
                    continue;
                }
                // counter() proves initialization and the identical
                // backedge, and excludes entries into the test itself.
                let body = &row[head - 1..=end];
                if body[..body.len() - 1]
                    .iter()
                    .any(|i| matches!(i.op, JZ | JMP | NEXT) && i.target == head)
                {
                    continue;
                }
                let local = body
                    .iter()
                    .filter(|i| matches!(i.op, LOAD | STORE | NEXT) && i.arg == slot)
                    .count();
                if local == uses[slot as usize] {
                    row[head].short_loop_end = Some(end);
                }
            }
        }
    }
}

// SPEC.md §121 – Kortare loopar och säkra buffertindex
#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Vec<Inst> {
        let mut row: Vec<_> = [INTEGER, STORE, LOAD, INTEGER, LT, JZ, LOAD, DROP, NEXT]
            .into_iter()
            .map(|op| Inst {
                op,
                int: true,
                ..Default::default()
            })
            .collect();
        row[3].arg = 3;
        row[5].target = 8;
        row[8].target = 2;
        row[8].limit = 4;
        row
    }

    fn short(row: Vec<Inst>, active: Vec<u8>, global: Vec<u8>) -> bool {
        let mut variants = vec![vec![row]];
        mark(&mut variants, &[(vec![(0, 0)], 0, active)], &[(0, global)]);
        variants[0][0][2].short_loop_end.is_some()
    }

    #[test]
    fn final_count_must_not_escape() {
        assert!(short(row(), vec![], vec![]));
        assert!(!short(row(), vec![0], vec![]));
        assert!(!short(row(), vec![], vec![0]));
        let mut observed = row();
        observed.push(observed[2].clone());
        assert!(!short(observed, vec![], vec![]));
    }

    #[test]
    fn reject_other_entries_and_guards_that_skip_work() {
        for target in 2..6 {
            let mut r = row();
            r[7].op = JMP;
            r[7].target = target;
            assert!(!short(r, vec![], vec![]));
        }
        let mut r = row();
        r[5].target = 7;
        assert!(!short(r, vec![], vec![]));
    }
}
