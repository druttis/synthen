//! A static predicate is a column of truth values in instance order.
//! Pack only the branch uses. The same literal in arithmetic still needs
//! its complete value, including its sign and all 32 integer bits.
use super::{BTreeMap, BTreeSet, Inst, Write};
use crate::stack::op::*;

#[derive(Clone, Copy)]
enum Check {
    Fixed(bool),
    Bit(usize, u8),
    Clear(usize, u8),
    Choice(usize, u8),
    Arm,
}

pub(super) struct Tests {
    checks: BTreeMap<usize, Check>,
    pub(super) passes: BTreeMap<usize, (usize, u8)>,
    tables: BTreeMap<usize, String>,
}

impl Tests {
    pub fn plan(rows: &[Vec<Inst>], labels: &BTreeSet<usize>, args: &mut [Vec<u8>]) -> Self {
        let mut tests = BTreeMap::new();
        let mut columns = BTreeMap::new();
        let mut values = Vec::new();
        let mut sites = Vec::new();
        for (pc, pair) in rows[0].windows(2).enumerate() {
            if !matches!(pair[0].op, INTEGER | CONST)
                || pair[1].op != JZ
                || labels.contains(&(pc + 1))
            {
                continue;
            }
            let truth: Vec<_> = rows
                .iter()
                .map(|row| {
                    let i = &row[pc];
                    if i.op == INTEGER {
                        i.arg != 0
                    } else {
                        f32::from_bits(i.arg) != 0.
                    }
                })
                .collect();
            if truth.iter().all(|&v| v == truth[0]) {
                tests.insert(pc, Check::Fixed(truth[0]));
            } else {
                let id = *columns.entry(truth.clone()).or_insert_with(|| {
                    values.push(truth);
                    values.len() - 1
                });
                sites.push((pc, id));
            }
        }
        let mut checks = vec![Check::Fixed(false); values.len()];
        let mut pending: Vec<_> = (0..values.len()).collect();
        // Sparse columns first: unrelated flags between case tests should
        // not break a disjoint group. Ties retain source order.
        if pending.len() > 8 {
            pending.sort_by_key(|&id| values[id].iter().filter(|&&b| b).count());
        }
        let mut flags = Vec::new();
        while pending.len() > 8 {
            let mut selected = vec![0u8; rows.len()];
            let mut group = Vec::new();
            for &id in &pending {
                let column = &values[id];
                if column
                    .iter()
                    .zip(&selected)
                    .any(|(&set, &tag)| set && tag != 0)
                {
                    continue;
                }
                // Code zero normally means no match. A fully covering
                // 256th alternative can occupy it instead.
                if group.len() == 255
                    && column
                        .iter()
                        .zip(&selected)
                        .any(|(&set, &tag)| !set && tag == 0)
                {
                    continue;
                }
                group.push(id);
                for (&set, tag) in column.iter().zip(&mut selected) {
                    if set {
                        *tag = group.len() as u8;
                    }
                }
                if group.len() == 256 {
                    break;
                }
            }
            if group.len() <= 8 {
                flags.push(pending.remove(0));
                continue;
            }
            let offset = args[0].len();
            for (index, id) in group.into_iter().enumerate() {
                checks[id] = Check::Choice(offset, (index + 1) as u8);
            }
            pending.retain(|&id| !matches!(checks[id], Check::Choice(..)));
            for (row, byte) in args.iter_mut().zip(selected) {
                row.push(byte);
            }
        }
        flags.extend(pending);
        for chunk in flags.chunks(8) {
            let offset = args[0].len();
            for (bit, &id) in chunk.iter().enumerate() {
                checks[id] = Check::Bit(offset, 1 << bit);
            }
            for (i, row) in args.iter_mut().enumerate() {
                let byte = chunk.iter().enumerate().fold(0, |bits, (bit, &id)| {
                    bits | (u8::from(values[id][i]) << bit)
                });
                row.push(byte);
            }
        }
        // Use spare bits only in a genuine bit field. A dense selector
        // is a jump-table index and must never carry extra information.
        let mut passes = BTreeMap::new();
        let mut bit = flags.len() % 8;
        if bit != 0 {
            use crate::stack::nodes::FORWARD;
            let offset = args[0].len() - 1;
            for (pc, inst) in rows[0].iter().enumerate() {
                if matches!(inst.op, STORE | FORWARD)
                    && rows.iter().any(|r| r[pc].op == FORWARD)
                    && rows.iter().any(|r| r[pc].op == STORE)
                {
                    for (r, bytes) in rows.iter().zip(args.iter_mut()) {
                        if r[pc].op == FORWARD {
                            bytes[offset] |= 1 << bit;
                        }
                    }
                    passes.insert(pc, (offset, 1 << bit));
                    bit += 1;
                    if bit == 8 {
                        break;
                    }
                }
            }
        }
        for (pc, id) in sites {
            tests.insert(pc, checks[id]);
        }
        let tables = tables(&rows[0], &mut tests);
        Self {
            passes,
            checks: tests,
            tables,
        }
    }

    // Raw flags and the scaled mirror are separate. Make the raw byte
    // zero at every invocation that needs initial state. Invert exactly
    // those bit tests whose polarity changes under this XOR.
    pub(super) fn reserve_history(
        &mut self,
        rows: &[Vec<Inst>],
        pair: crate::stack::nodes::cursor::Pair,
        args: &mut [Vec<u8>],
    ) -> Option<usize> {
        if !self.passes.is_empty() {
            return None;
        }
        let active = rows
            .iter()
            .map(|row| {
                let live = crate::stack::nodes::reachable(row);
                live[pair.load] || live[pair.store]
            })
            .collect::<Vec<_>>();
        let first = active.iter().position(|&x| x)?;
        let offset = self.checks.values().find_map(|check| {
            let Check::Bit(n, _) = *check else {
                return None;
            };
            args.iter()
                .zip(&active)
                .all(|(r, &used)| !used || r[n] == args[first][n])
                .then_some(n)
        })?;
        let bits = args[first][offset];
        for row in args {
            row[offset] ^= bits;
        }
        for check in self.checks.values_mut() {
            if let Check::Bit(n, mask) = *check
                && n == offset
                && mask & bits != 0
            {
                *check = Check::Clear(n, mask);
            }
        }
        Some(offset)
    }

    pub fn emit(
        &self,
        out: &mut impl crate::export::templates::Sink,
        pc: usize,
        code: &[Inst],
    ) -> bool {
        let Some(&check) = self.checks.get(&pc) else {
            return false;
        };
        let target = code[pc + 1].target;
        match check {
            Check::Arm => {
                if let Some(table) = self.tables.get(&pc) {
                    out.push_str(table);
                }
                writeln!(out, ".arm{pc}:").unwrap();
            }
            Check::Fixed(true) => (),
            Check::Fixed(false) => writeln!(out, "    jmp .at{target}").unwrap(),
            Check::Bit(n, mask) => {
                writeln!(out, "    test byte [esi+{n}], {mask}\n    jz .at{target}").unwrap()
            }
            Check::Clear(n, mask) => {
                writeln!(out, "    test byte [esi+{n}], {mask}\n    jnz .at{target}").unwrap()
            }
            Check::Choice(n, id) => {
                writeln!(out, "    cmp byte [esi+{n}], {id}\n    jne .at{target}").unwrap()
            }
        }
        true
    }
}

// Replace only a closed if/else chain. Independent ifs, interleaved work
// and secondary entries must retain their individual tests.
fn tables(code: &[Inst], tests: &mut BTreeMap<usize, Check>) -> BTreeMap<usize, String> {
    let mut groups = BTreeMap::<usize, Vec<(usize, u8)>>::new();
    for (&pc, &test) in tests.iter() {
        if let Check::Choice(offset, id) = test {
            groups.entry(offset).or_default().push((pc, id));
        }
    }
    let mut result = BTreeMap::new();
    for (offset, arms) in groups {
        let start = arms[0].0;
        let end = code[arms.last().unwrap().0 + 1].target;
        // Bound relative offsets conservatively to small, simple blocks.
        // Each allowed instruction emits far less than 256 bytes.
        if arms.len() > 255
            || end <= start
            || end - start > 240
            || code[start..end].iter().any(|i| {
                !matches!(
                    i.op,
                    INTEGER | CONST | LOAD | STORE | OUT | JMP | JZ | ADD | SUB | MUL | NEG
                )
            })
            || !arms.windows(2).all(|pair| {
                let (pc, next) = (pair[0].0, pair[1].0);
                code[pc + 1].target == next
                    && code[next - 1].op == JMP
                    && code
                        .iter()
                        .filter(|i| matches!(i.op, JZ | JMP | NEXT) && i.target == next)
                        .count()
                        == 1
            })
        {
            continue;
        }
        let mut order = arms;
        order.sort_by_key(|&(_, id)| id);
        if !order
            .iter()
            .enumerate()
            .all(|(i, &(_, id))| id as usize == i + 1)
        {
            continue;
        }
        // Only trusted, generated bytes index the table. Zero is default.
        let mut table = format!(
            "    movzx eax, byte [esi+{offset}]\n    movzx eax, word [eax*2+.choices{start}]\n    add eax, .choices{start}\n    jmp eax\n.choices{start}:\n    dw .at{end} - .choices{start}\n"
        );
        for (pc, _) in order {
            writeln!(table, "    dw .arm{pc} - .choices{start}").unwrap();
            tests.insert(pc, Check::Arm);
        }
        result.insert(start, table);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compile(values: impl IntoIterator<Item = Vec<u32>>) -> (Tests, Vec<Vec<u8>>) {
        let rows: Vec<Vec<Inst>> = values
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .flat_map(|arg| {
                        [
                            Inst {
                                op: INTEGER,
                                arg,
                                ..Default::default()
                            },
                            Inst {
                                op: JZ,
                                ..Default::default()
                            },
                        ]
                    })
                    .collect()
            })
            .collect();
        let mut args = vec![vec![37]; rows.len()];
        let tests = Tests::plan(&rows, &BTreeSet::new(), &mut args);
        (tests, args)
    }

    // SPEC.md §55.3 – Gemensam selektor
    #[test]
    fn one_byte_can_select_all_256_values_or_keep_a_default() {
        for n in [255, 256] {
            let (tests, args) =
                compile((0..256).map(|row| (0..n).map(|case| u32::from(row == case)).collect()));
            for (row, data) in args.iter().enumerate() {
                assert_eq!(data.len(), 2);
                for i in 0..n {
                    let Check::Choice(offset, id) = tests.checks[&(2 * i)] else {
                        panic!()
                    };
                    assert_eq!(data[offset] == id, row == i);
                }
            }
        }
    }

    // SPEC.md §55.5 – Bitpackning
    #[test]
    fn independent_flags_keep_full_width_truth_across_byte_boundaries() {
        let (tests, args) = compile((0..512).map(|row| {
            (0..9)
                .map(|bit| {
                    if row & (1 << bit) == 0 {
                        0
                    } else if bit % 2 == 0 {
                        256
                    } else {
                        i32::MIN as u32
                    }
                })
                .collect()
        }));
        for (row, data) in args.iter().enumerate() {
            assert_eq!(data.len(), 3);
            assert_eq!(data[0], 37);
            for bit in 0..9 {
                let Check::Bit(offset, mask) = tests.checks[&(2 * bit)] else {
                    panic!()
                };
                assert_eq!(data[offset] & mask != 0, row & (1 << bit) != 0);
            }
        }
    }

    // SPEC.md §55.2 – Befintliga villkor, §55.5 – Bitpackning
    #[test]
    fn branch_entry_and_negative_zero_remain_distinct_from_nonzero() {
        let rows: Vec<_> = [0f32, -0., -1., 1.]
            .into_iter()
            .map(|v| {
                vec![
                    Inst {
                        op: CONST,
                        arg: v.to_bits(),
                        ..Default::default()
                    },
                    Inst {
                        op: JZ,
                        ..Default::default()
                    },
                ]
            })
            .collect();
        let mut args = vec![vec![]; 4];
        assert!(
            Tests::plan(&rows, &BTreeSet::from([1]), &mut args)
                .checks
                .is_empty()
        );
        Tests::plan(&rows, &BTreeSet::new(), &mut args);
        assert_eq!(args, [vec![0], vec![0], vec![1], vec![1]]);
    }
}
