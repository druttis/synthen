//! Bounds for a bank of buffers with a table-selected length.
//! Prove the write head by induction. A modulated read can still be negative.
use super::{Inst, Range, counter};
use crate::stack::{links, nodes::IndexBound, op::*};

fn ints(code: &[Inst], ops: &[u8]) -> bool {
    code.len() >= ops.len() && code.iter().zip(ops).all(|(i, &op)| i.int && i.op == op)
}

pub(super) fn mark(row: &mut [Inst], end: usize, select: usize, cap: i32, private: bool) {
    let Some((start, _, k, Range(_, last))) = counter(row, end) else {
        return;
    };
    // Exactly one independent base = k * stride between the two limit stores.
    let scale = &row[start + 7..select];
    if scale.len() != 4 || !ints(scale, &[LOAD, INTEGER, MUL, STORE]) || scale[0].arg != k {
        return;
    }
    let length = row[start + 4].arg;
    let base = scale[3].arg;
    let stride = scale[1].arg as i32;
    if stride < 0 || cap <= 0 {
        return;
    }
    let Some(max_end) = last.checked_mul(stride).and_then(|b| b.checked_add(cap)) else {
        return;
    };
    let begin = select + 12;
    let body = &row[begin..end];
    // The guard proof already closes the prefix. From here onwards only
    // forward branches within this iteration may carry the length and base.
    if body.iter().enumerate().any(|(n, i)| match i.op {
        STORE => i.arg == length || i.arg == base,
        NEXT => true,
        JMP | JZ => i.target <= begin + n || i.target > end,
        _ => false,
    }) {
        return;
    }
    let targets: super::BTreeSet<_> = body
        .iter()
        .filter(|i| matches!(i.op, JZ | JMP))
        .map(|i| i.target - begin)
        .collect();
    let write = (private && body.get(6).is_some_and(|i| i.target == begin + 9))
        .then(|| write_head(body, k, length, &targets))
        .flatten();
    let mut proofs = Vec::new();
    for (p, suffix) in (0..body.len()).map(|p| (p, &body[p..])) {
        if !ints(suffix, &[LOAD, LOAD, ADD]) || suffix[0].arg != base {
            continue;
        }
        let offset = suffix[1].arg;
        // if offset >= length { ... } else { ... buffer[base+offset] ... }
        // The signed comparison only proves the upper bound. Even INT_MIN
        // plus the nonnegative base cannot underflow. Check the sum's sign.
        if p >= 7
            && suffix.get(3).is_some_and(|i| i.op == INDEX)
            && ints(&body[p - 7..], &[LOAD, LOAD, GE, JZ])
            && body[p - 7].arg == offset
            && body[p - 6].arg == length
            && body[p - 4].target == begin + p
            && body[p - 1].op == JMP
            && targets.range(p - 6..p).next().is_none()
            && targets.range(p + 1..=p + 3).next().is_none()
            && body
                .iter()
                .filter(|i| matches!(i.op, JZ | JMP) && i.target == begin + p)
                .count()
                == 1
        {
            proofs.push((p + 3, IndexBound::UpperOnly));
        }
        if p >= 9
            && write == Some(offset)
            && let Some(n) = store_after_value(&suffix[3..])
            && targets.range(p + 1..=p + 3 + n).next().is_none()
        {
            proofs.push((p + 3 + n, IndexBound::Proven));
        }
    }
    for (p, bound) in proofs {
        let inst = &mut row[begin + p];
        if inst.array.is_some_and(|(_, len)| len >= max_end as usize) {
            inst.bound = bound;
        }
    }
}

// pos = heads[k]; if pos >= length { pos = 0; }
// ...; heads[k] = pos + 1
// Initial heads are nonnegative. Every iteration either preserves them or
// writes 1..=length (length is a positive u16). No second writer is allowed.
fn write_head(body: &[Inst], k: u32, length: u32, targets: &super::BTreeSet<usize>) -> Option<u32> {
    if body.len() < 14
        || !ints(
            body,
            &[LOAD, INDEX, STORE, LOAD, LOAD, GE, JZ, INTEGER, STORE],
        )
    {
        return None;
    }
    let pos = body[2].arg;
    let tail = &body[body.len() - 5..];
    if body[0].arg != k
        || body[3].arg != pos
        || body[4].arg != length
        || body[7].arg != 0
        || body[8].arg != pos
        || !ints(tail, &[LOAD, LOAD, INTEGER, ADD, SET_INDEX])
        || tail[0].arg != k
        || tail[1].arg != pos
        || tail[2].arg != 1
        || body[1].array != tail[4].array
        || targets.range(body.len() - 4..body.len()).next().is_some()
        || body[9..].iter().any(|i| i.op == STORE && i.arg == pos)
    {
        return None;
    }
    Some(pos)
}

// The RHS must consume only its own operands and leave one result above
// the index. Avoid spilling, control flow and all nested stores.
fn store_after_value(rhs: &[Inst]) -> Option<usize> {
    let mut live = 0usize;
    for (n, i) in rhs.iter().enumerate() {
        match i.op {
            SET_INDEX => return (live == 1).then_some(n),
            JMP
            | JZ
            | NEXT
            | STORE
            | PROJECT_STORE
            | PROJECT_SET_INDEX
            | crate::stack::nodes::RESTORE
            | crate::stack::nodes::SPILL => return None,
            _ => {}
        }
        let (pop, push) = links::stack_effect(i)?;
        live = live.checked_sub(pop)? + push;
    }
    None
}
