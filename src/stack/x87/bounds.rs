//! Prove local index ranges on the typed rows before operand packing.
use super::{BTreeSet, Inst};
use crate::stack::{links, op::*};
mod buffers;
mod tables;
pub(in crate::stack) use tables::fold_table_guards;

#[derive(Clone, Copy)]
pub(super) struct Range(pub(super) i32, pub(super) i32);

impl Range {
    fn combine(self, op: u8, rhs: Self) -> Option<Self> {
        match op {
            ADD => Some(Self(self.0.checked_add(rhs.0)?, self.1.checked_add(rhs.1)?)),
            SUB => Some(Self(self.0.checked_sub(rhs.1)?, self.1.checked_sub(rhs.0)?)),
            _ => None,
        }
    }
}

pub(super) fn counter(row: &[Inst], end: usize) -> Option<(usize, usize, u32, Range)> {
    let next = &row[end];
    let h = next.target;
    if next.op != NEXT || h < 2 || h >= end || !(1..=i32::MAX as u32).contains(&next.limit) {
        return None;
    }
    let init = &row[h - 2];
    let store = &row[h - 1];
    if init.op != INTEGER
        || init.arg != 0
        || store.op != STORE
        || !store.int
        || store.arg != next.arg
    {
        return None;
    }
    for (pc, i) in row.iter().enumerate() {
        let inside = (h..end).contains(&pc);
        if inside && matches!(i.op, STORE | NEXT) && i.arg == next.arg {
            return None;
        }
        if matches!(i.op, JZ | JMP | NEXT) {
            // No edge may enter at STORE with a different value, or
            // bypass initialization (including a jump straight to NEXT).
            if i.target == h - 1 || (!inside && pc != end && (h..=end).contains(&i.target)) {
                return None;
            }
        }
    }
    // A leading "i < n" that skips to NEXT or exits the loop dominates
    // the entire body. Never narrow the range of the test itself.
    let mut limit = next.limit;
    let mut start = h;
    if let [load, bound, lt, jump, ..] = &row[h..end]
        && load.op == LOAD
        && load.int
        && load.arg == next.arg
        && bound.op == INTEGER
        && (bound.arg as i32) > 0
        && lt.op == LT
        && lt.int
        && jump.op == JZ
        && (jump.target == end || jump.target == end + 1)
        && !row
            .iter()
            .any(|i| matches!(i.op, JZ | JMP | NEXT) && (h + 1..h + 4).contains(&i.target))
    {
        start += 4;
        limit = limit.min(bound.arg);
    }
    Some((start, end, next.arg, Range(0, limit as i32 - 1)))
}

fn row_proofs(row: &[Inst]) -> BTreeSet<usize> {
    let loops: Vec<_> = (0..row.len()).filter_map(|n| counter(row, n)).collect();
    let targets: BTreeSet<_> = row
        .iter()
        .filter(|i| matches!(i.op, NEXT | JMP | JZ))
        .map(|i| i.target)
        .collect();
    let mut proven: BTreeSet<_> = row
        .iter()
        .enumerate()
        .filter(|(_, i)| i.op == SET_INDEX && i.bound == super::IndexBound::Proven)
        .map(|(pc, _)| pc)
        .collect();
    // Only track a known suffix. A join, unknown instruction or missing
    // input discards information, never assuming a zero initial stack.
    let mut stack: Vec<Option<Range>> = Vec::new();
    for (pc, i) in row.iter().enumerate() {
        if targets.contains(&pc) || matches!(i.op, JMP | NEXT | JZ) {
            stack.clear();
        }
        let Some((inputs, outputs)) = links::stack_effect(i) else {
            stack.clear();
            continue;
        };
        let Some(base) = stack.len().checked_sub(inputs) else {
            stack.clear();
            continue;
        };
        let mut result = None;
        match i.op {
            INTEGER => result = Some(Range(i.arg as i32, i.arg as i32)),
            LOAD if i.int => {
                result = loops
                    .iter()
                    .find(|&&(h, n, s, _)| h <= pc && pc < n && s == i.arg)
                    .map(|x| x.3)
            }
            ADD | SUB if i.int => {
                if let (Some(a), Some(b)) = (stack[base], stack[base + 1]) {
                    result = a.combine(i.op, b);
                }
            }
            INDEX | SET_INDEX | PROJECT_INDEX | PROJECT_SET_INDEX => {
                let len = if matches!(i.op, INDEX | SET_INDEX) {
                    i.array.map_or(0, |a| a.1)
                } else {
                    i.limit as usize
                };
                if stack[base].is_some_and(|Range(lo, hi)| lo >= 0 && (hi as usize) < len) {
                    proven.insert(pc);
                }
            }
            _ => {}
        }
        stack.truncate(base);
        stack.resize(base + outputs, result);
    }
    proven
}

pub(super) fn prove(rows: &[Vec<Inst>]) -> BTreeSet<usize> {
    if !rows[0]
        .iter()
        .any(|i| matches!(i.op, INDEX | SET_INDEX | PROJECT_INDEX | PROJECT_SET_INDEX))
    {
        return BTreeSet::new();
    }
    let mut safe = row_proofs(&rows[0]);
    for row in &rows[1..] {
        if safe.is_empty() {
            break;
        }
        let other = row_proofs(row);
        safe.retain(|pc| other.contains(pc));
    }
    safe
}

#[cfg(test)]
mod tests {
    use super::super::SKIP;
    use super::*;

    fn counted() -> Vec<Inst> {
        let mut row: Vec<_> = [SKIP, INTEGER, STORE, LOAD, INTEGER, ADD, INDEX, DROP, NEXT]
            .into_iter()
            .map(|op| Inst {
                op,
                int: true,
                ..Default::default()
            })
            .collect();
        row[6].array = Some((0, 4));
        row[8].target = 3;
        row[8].limit = 4;
        row
    }

    // SPEC.md §104 – Intervallanalys för arrayindex
    #[test]
    fn loop_initialization_must_dominate_every_iteration() {
        let mut row = counted();
        assert!(row_proofs(&row).contains(&6));
        for target in 2..=8 {
            row[0].op = JMP;
            row[0].target = target;
            assert!(row_proofs(&row).is_empty());
        }
        let mut row = counted();
        row[7].op = STORE;
        assert!(row_proofs(&row).is_empty());
        row[7].arg = 1;
        assert!(row_proofs(&row).contains(&6));
        row[8].limit = 5;
        assert!(row_proofs(&row).is_empty());
    }

    // SPEC.md §104 – Intervallanalys för arrayindex
    #[test]
    fn reject_wrapping_offsets_and_unknown_stack_inputs() {
        let mut row = counted();
        row[6].array = Some((0, usize::MAX));
        row[4].arg = i32::MAX as u32;
        assert!(row_proofs(&row).is_empty());
        row[5].op = SUB;
        row[4].arg = i32::MIN as u32;
        assert!(row_proofs(&row).is_empty());
        row[4].arg = 0;
        row[3].op = SKIP;
        assert!(row_proofs(&row).is_empty());
    }

    // SPEC.md §104 – Intervallanalys för arrayindex
    #[test]
    fn constant_reads_require_room_in_the_shortest_instance() {
        let mut row = counted();
        row[3].op = INTEGER;
        row[3].arg = 3;
        let mut other = row.clone();
        assert!(prove(&[row.clone(), other.clone()]).contains(&6));
        other[6].array = Some((20, 3));
        assert!(prove(&[row, other]).is_empty());
    }

    // SPEC.md §120 – Kompakt kod för loopar och vågformer
    #[test]
    fn narrower_counter_requires_an_unavoidable_guard() {
        let mut row = counted();
        let mut guard = [LOAD, INTEGER, LT, JZ].map(|op| Inst {
            op,
            int: true,
            ..Default::default()
        });
        guard[1].arg = 2;
        guard[3].target = 12;
        row.splice(3..3, guard);
        row[8].arg = 2;
        assert!(row_proofs(&row).contains(&10));
        let mut other = row.clone();
        other[4].arg = 3;
        assert!(prove(&[row.clone(), other]).is_empty());
        for (pc, target) in [(0, 7), (11, 6), (6, 11)] {
            let mut bypass = row.clone();
            bypass[pc].op = if pc == 6 { JZ } else { JMP };
            bypass[pc].target = target;
            assert!(row_proofs(&bypass).is_empty());
        }
    }
}
