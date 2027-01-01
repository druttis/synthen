//! Remove a range test on a read-only table when the selected upper
//! bound covers the entire slice read by each invocation.
use super::{BTreeSet, Inst, Range, counter};
use crate::stack::{Patch, nodes::SKIP, op::*};

type Calls = (Vec<(usize, usize)>, usize, Vec<u8>);

pub(in crate::stack) fn fold_table_guards(
    variants: &mut [Vec<Vec<Inst>>],
    calls: &[Calls],
    globals: &[(usize, Vec<u8>)],
    patches: &[&Patch],
) {
    if !variants
        .iter()
        .any(|rows| rows[0].iter().any(|i| i.op == PROJECT_INDEX && i.table))
    {
        return;
    }
    let mut common: Vec<Option<BTreeSet<(usize, usize)>>> = vec![None; variants.len()];
    for (((order, _, active), (_, global)), patch) in calls.iter().zip(globals).zip(patches) {
        // A dead local must have exactly the two assignments and one
        // test below. Include all calls, even unreachable references.
        let mut uses = [0usize; 256];
        let mut writers = 0;
        let initialized = patch.global_arrays == 0
            && patch
                .arrays
                .iter()
                .all(|&(_, v)| !matches!(v,crate::stack::Number::Int(x) if x<0));
        for &slot in active.iter().chain(global) {
            uses[slot as usize] += 1;
        }
        for &(id, index) in order {
            for i in &variants[id][index] {
                if i.op == SET_INDEX && i.int {
                    writers += 1;
                }
                if matches!(i.op, LOAD | STORE | NEXT) {
                    uses[i.arg as usize] += 1;
                }
            }
        }
        for &(id, index) in order {
            let row = &mut variants[id][index];
            // Stepped groups are disjoint by stride::Plan::record. Without
            // that proof require a single integer-array writer in the patch.
            let private = initialized
                && row.iter().filter(|i| i.op == SET_INDEX && i.int).count() == 1
                && (writers == 1
                    || row
                        .iter()
                        .all(|i| !matches!(i.op, INDEX | SET_INDEX) || i.stepped));
            let mut proven = BTreeSet::new();
            for end in 0..row.len() {
                if row[end].op == NEXT
                    && let Some((init, select, cap)) = guard(row, end, &uses, patches)
                {
                    super::buffers::mark(row, end, select, cap, private);
                    proven.insert((init, select));
                }
            }
            if let Some(prior) = &mut common[id] {
                prior.retain(|p| proven.contains(p));
            } else {
                common[id] = Some(proven);
            }
        }
    }
    for (rows, proven) in variants.iter_mut().zip(common) {
        for (init, select) in proven.into_iter().flatten() {
            // Preserve all PCs. Suppress the unused selector before
            // columns, addresses and static predicate bits are assigned.
            for row in &mut *rows {
                for pc in (init..init + 2).chain(select..select + 12) {
                    row[pc].op = SKIP;
                }
            }
        }
    }
}

fn guard(
    row: &[Inst],
    end: usize,
    uses: &[usize; 256],
    patches: &[&Patch],
) -> Option<(usize, usize, i32)> {
    let (start, _, slot, Range(_, last)) = counter(row, end)?;
    let body = &row[start..end];
    let matches = |code: &[Inst], ops: &[u8]| {
        code.iter().take(ops.len()).all(|i| i.int)
            && code
                .iter()
                .take(ops.len())
                .map(|i| i.op)
                .eq(ops.iter().copied())
    };
    // value = table[base + i]; bound = default;
    if !matches(
        body,
        &[INTEGER, LOAD, ADD, PROJECT_INDEX, STORE, INTEGER, STORE],
    ) || body[1].arg != slot
        || !body[3].table
    {
        return None;
    }
    let value = body[4].arg;
    let bound = body[6].arg;
    if value == bound || uses[bound as usize] != 3 {
        return None;
    }
    // Independent address calculations can stay between the assignments.
    let mut select = start + 7;
    while matches(&row[select..end], &[LOAD, INTEGER, MUL, STORE]) && row[select + 3].arg != value {
        select += 4;
    }
    // if fixed { bound = alternate; }
    // if value > 0 && value <= bound { ... }
    let tail = &row[select..end];
    if !matches(
        tail,
        &[
            INTEGER, JZ, INTEGER, STORE, LOAD, INTEGER, GT, LOAD, LOAD, LE, AND, JZ,
        ],
    ) || tail[1].target != select + 4
        || tail[3].arg != bound
        || tail[4].arg != value
        || tail[5].arg != 0
        || tail[7].arg != value
        || tail[8].arg != bound
        || tail[11].target != end
        || row.iter().enumerate().any(|(pc, i)| {
            pc != select + 1
                && matches!(i.op, JMP | JZ | NEXT)
                && (start + 1..select + 12).contains(&i.target)
        })
    {
        return None;
    }
    let cap = if tail[0].arg == 0 {
        body[5].arg
    } else {
        tail[2].arg
    } as i32;
    let lookup = &body[3];
    let mut tables = patches
        .iter()
        .flat_map(|p| &p.project_slots)
        .filter(|s| s.offset == lookup.arg as usize)
        .filter_map(|s| s.table.as_deref());
    let table = tables.next()?;
    if tables.any(|other| other != table) || lookup.limit as usize != table.len() {
        return None;
    }
    let base = body[0].arg as i32;
    let slice =
        table.get(usize::try_from(base).ok()?..=usize::try_from(base.checked_add(last)?).ok()?)?;
    slice
        .iter()
        .all(|&x| (1..=cap).contains(&i32::from(x)))
        .then_some((start + 5, select, cap))
}
