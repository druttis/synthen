//! Operand columns describe one address per invocation. An unreachable
//! reference puts no constraint on that invocation's byte.
use super::{BTreeMap, BTreeSet, Inst, base_column};
use crate::stack::{
    nodes::{FORWARD, reachable},
    op::*,
};

struct Column {
    sites: Vec<usize>,
    slots: Vec<Option<u32>>,
}

impl Column {
    fn merge(&mut self, other: &Self) -> bool {
        if self
            .slots
            .iter()
            .zip(&other.slots)
            .any(|(a, b)| a.is_some() && b.is_some() && a != b)
        {
            return false;
        }
        for (a, b) in self.slots.iter_mut().zip(&other.slots) {
            *a = a.or(*b);
        }
        self.sites.extend_from_slice(&other.sites);
        true
    }
}

// Account for the common EDX base before accepting a new assignment.
// Prefer fewer operand bytes, then fewer indexed memory operations.
fn cost(rows: &[Vec<Inst>], sites: &[usize]) -> (usize, usize) {
    let base = base_column(rows);
    let mut operands = BTreeSet::new();
    let mut indexed = 0;
    for &pc in sites {
        let slots: Vec<_> = rows.iter().map(|r| r[pc].arg).collect();
        if slots.iter().all(|s| *s == slots[0])
            || base.is_some_and(|b| {
                let delta = rows[0][pc].arg as i32 - rows[0][b].arg as i32;
                rows.iter()
                    .all(|r| r[pc].arg as i32 - r[b].arg as i32 == delta)
            })
        {
            continue;
        }
        indexed += 1;
        operands.insert(slots);
    }
    (operands.len() + usize::from(base.is_some()), indexed)
}

pub(super) fn pack(rows: &[Vec<Inst>], align_slots: bool) -> Option<Vec<Vec<Inst>>> {
    if rows.len() < 2 || !rows[0].iter().any(|i| i.op == JZ) {
        return None;
    }
    let live: Vec<_> = rows
        .iter()
        .map(|r| {
            let mut path = reachable(r);
            for (i, active) in r.iter().zip(&mut path) {
                *active &= i.op != FORWARD;
            }
            path
        })
        .collect();
    let mut groups = BTreeMap::<Vec<u32>, Vec<usize>>::new();
    let mut sites = vec![];
    let mut result = rows.to_vec();
    for (pc, i) in rows[0].iter().enumerate() {
        if matches!(i.op, LOAD | STORE | NEXT | FORWARD) && rows.iter().any(|r| r[pc].op != FORWARD)
        {
            sites.push(pc);
            // A single arm can have a fixed displacement even when other
            // arms referencing the same input still need an operand.
            let mut active = rows
                .iter()
                .zip(&live)
                .filter(|(_, path)| path[pc])
                .map(|(r, _)| r[pc].arg);
            let first = active.next().unwrap_or(0);
            if active.all(|slot| slot == first) {
                for row in &mut result {
                    row[pc].arg = first;
                }
                continue;
            }
            groups
                .entry(rows.iter().map(|r| r[pc].arg).collect())
                .or_default()
                .push(pc);
        }
    }
    let mut columns: Vec<Column> = Vec::new();
    for (values, pcs) in groups {
        let slots: Vec<_> = values
            .into_iter()
            .zip(&live)
            .map(|(v, path)| pcs.iter().any(|&pc| path[pc]).then_some(v))
            .collect();
        let column = Column { sites: pcs, slots };
        if !columns.iter_mut().any(|c| c.merge(&column)) {
            columns.push(column);
        }
    }
    for column in columns {
        // Unreachable addresses are invisible to this invocation. Reuse
        // the lowest live slot instead of encoding a different unused byte
        // for every caller. Never overwrite an address on a reachable path.
        let canonical = if align_slots {
            column.slots.iter().flatten().min().copied()
        } else {
            None
        };
        for (row, slot) in result.iter_mut().zip(column.slots) {
            let slot = slot.or(canonical).unwrap_or(row[column.sites[0]].arg);
            for &pc in &column.sites {
                row[pc].arg = slot;
            }
        }
    }
    let after = cost(&result, &sites);
    let before = cost(rows, &sites);
    if after < before || (align_slots && after == before) {
        Some(result)
    } else if align_slots {
        // A different filler can break an otherwise shared EDX displacement.
        pack(rows, false)
    } else {
        None
    }
}

// Two common small displacements can be cheaper than one address per
// call. The extra test, jump and store cost at most eight more bytes
// than the indexed store for a short selector displacement.
pub(super) fn pair(rows: &[Vec<Inst>], pc: usize, base: usize) -> Option<(i32, i32)> {
    // Distinct base bytes survive deduplication of entire patch streams.
    if rows.len() <= 8
        || rows.iter().all(|r| r[pc].arg == rows[0][pc].arg)
        || rows
            .iter()
            .map(|r| r[base].arg)
            .collect::<BTreeSet<_>>()
            .len()
            <= 8
    {
        return None;
    }
    // A shared operand would still have to be stored for its other uses.
    if rows[0].iter().enumerate().any(|(other, i)| {
        other != pc
            && matches!(i.op, LOAD | STORE | NEXT | FORWARD)
            && rows.iter().all(|r| r[pc].arg == r[other].arg)
    }) {
        return None;
    }
    let offsets: BTreeSet<_> = rows
        .iter()
        .filter(|r| r[pc].op == STORE)
        .map(|r| (r[pc].arg as i32 - r[base].arg as i32) * 4)
        .collect();
    if offsets.len() != 2 || offsets.iter().any(|&d| i8::try_from(d).is_err()) {
        return None;
    }
    Some((*offsets.first()?, *offsets.last()?))
}

// SPEC.md §118 – Implicita adresser i patchströmmen
#[cfg(test)]
mod tests {
    use super::*;

    fn branch(condition: u32, slot: u32) -> Vec<Inst> {
        vec![
            Inst {
                op: INTEGER,
                arg: condition,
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
                op: DROP,
                ..Default::default()
            },
        ]
    }

    #[test]
    fn unused_address_bytes_can_repeat_only_on_proven_dead_paths() {
        let mut rows = [branch(1, 11), branch(1, 7), branch(0, 13)];
        assert!(pack(&rows, false).is_none());
        let next = pack(&rows, true).unwrap();
        assert_eq!(
            next.iter().map(|r| r[2].arg).collect::<Vec<_>>(),
            [11, 7, 7]
        );
        // A runtime predicate can take either path.
        for row in &mut rows {
            row[0].op = GATE;
        }
        let next = pack(&rows, true).unwrap_or_else(|| rows.to_vec());
        assert_eq!(next, rows);
    }

    #[test]
    fn keep_a_shared_relative_displacement_if_filling_an_unused_byte_breaks_it() {
        let rows = [(1, 20), (1, 40), (0, 60)].map(|(condition, slot)| {
            let mut row = branch(condition, slot);
            row.push(Inst {
                op: LOAD,
                arg: slot + 1,
                ..Default::default()
            });
            row.push(Inst {
                op: DROP,
                ..Default::default()
            });
            row
        });
        let result = pack(&rows, true).unwrap_or_else(|| rows.to_vec());
        assert_eq!(result, rows);
    }
}
