//! Fuse complete integer expressions without changing the incoming x87 stack.
//! The array index and its signed addend wrap modulo 2^32, like DSP int.
use super::{BTreeSet, Encoding, IndexBound, Inst};
use crate::stack::op::*;

pub(super) struct Window<'a> {
    pub instances: &'a [Vec<Inst>],
    pub base: Option<usize>,
    pub omit: &'a [bool],
    pub safe: &'a BTreeSet<usize>,
    pub labels: &'a BTreeSet<usize>,
}

impl Window<'_> {
    // All subsequent operands must be intrinsic to the generated code. No
    // extra column can be consumed when bypassing normal operand emission.
    fn address(&self, pc: usize) -> Option<String> {
        let first = &self.instances[0];
        let op = first[pc].op;
        if !self
            .instances
            .iter()
            .all(|body| body[pc].op == op && body[pc].int)
        {
            return None;
        }
        if matches!(op, PROJECT_LOAD | PROJECT_STORE) {
            // Project offsets are absolute, even with a relative voice base.
            let slot = first[pc].arg;
            return self
                .instances
                .iter()
                .all(|body| {
                    let i = &body[pc];
                    i.arg == slot && !i.table && i.limit == 1
                })
                .then(|| format!("[project_data+{}]", slot * 4));
        }
        if let Some(b) = self.base {
            let delta = |body: &[Inst]| body[pc].arg as i32 - body[b].arg as i32;
            let d = delta(first);
            if self.instances.iter().all(|body| delta(body) == d) {
                return Some(format!("[edx{:+}]", d * 4));
            }
        }
        let slot = first[pc].arg;
        self.instances
            .iter()
            .all(|body| body[pc].arg == slot)
            .then(|| format!("[edi+{}]", slot * 4))
    }

    fn matches(&self, pc: usize, ops: &[u8]) -> bool {
        let end = pc + ops.len();
        end <= self.omit.len()
            && self.labels.range(pc + 1..end).next().is_none()
            && !self.omit[pc..end].contains(&true)
            && self.instances[0][pc..end]
                .iter()
                .map(|i| i.op)
                .eq(ops.iter().copied())
    }

    // Consume a complete expression. EAX is scratch at a DSP operation
    // boundary. No flags or x87 temporaries escape the expression.
    pub(super) fn scalar(
        &self,
        out: &mut impl crate::export::templates::Sink,
        pc: usize,
        columns: &mut super::BTreeMap<(Encoding, Vec<u32>), usize>,
        args: &mut [Vec<u8>],
    ) -> Option<usize> {
        let code = &self.instances[0];
        let first = code[pc].op;
        if self.matches(pc, &[LOAD, LOAD, INTEGER, ADD, SET_INDEX]) && self.safe.contains(&(pc + 4))
        {
            let store = &code[pc + 4];
            let (start, _) = store.array?;
            if !self.instances.iter().all(|row| {
                let [one, add, write] = &row[pc + 2..pc + 5] else {
                    return false;
                };
                one.op == INTEGER
                    && one.int
                    && one.arg == 1
                    && add.op == ADD
                    && add.int
                    && write.op == SET_INDEX
                    && write.int
                    && write.array == store.array
                    && write.stepped == store.stepped
                    && write.byte_pointer == store.byte_pointer
            }) {
                return None;
            }
            let index = self.address(pc)?;
            let source = self.address(pc + 1)?;
            // ECX may still point to the normalized operands. Read both
            // locals before the store and let INC wrap in the low dword.
            writeln!(out, "    push ecx\n    mov eax, {index}").unwrap();
            let base = super::indexed_base(out, store);
            writeln!(
                out,
                "    mov ecx, {source}\n    inc ecx\n    mov [{base}+eax*4+{}], ecx\n    pop ecx",
                start * 4
            )
            .unwrap();
            return Some(5);
        }
        // A fixed array needs no operand column. Use the same checked
        // access as the ordinary path, with the index already in EAX.
        if self.matches(pc, &[LOAD, INDEX]) || self.matches(pc, &[LOAD, LOAD, ADD, INDEX]) {
            let at = if code[pc + 1].op == INDEX {
                pc + 1
            } else {
                pc + 3
            };
            let read = &code[at];
            let fixed = read.array?;
            if !self.instances.iter().all(|row| {
                let r = &row[at];
                r.op == INDEX
                    && r.array == Some(fixed)
                    && r.stepped == read.stepped
                    && r.byte_pointer == read.byte_pointer
                    && r.int == read.int
                    && (at == pc + 1 || (row[pc + 2].op == ADD && row[pc + 2].int))
            }) {
                return None;
            }
            let lhs = self.address(pc)?;
            let rhs = if at == pc + 3 {
                Some(self.address(pc + 1)?)
            } else {
                None
            };
            writeln!(out, "    mov eax, {lhs}").unwrap();
            if let Some(ref rhs) = rhs {
                writeln!(out, "    add eax, {rhs}").unwrap();
            }
            super::array_from_eax(
                out,
                read,
                at,
                Some(fixed),
                if self.safe.contains(&at) {
                    IndexBound::Proven
                } else if rhs.is_some()
                    && self
                        .instances
                        .iter()
                        .all(|row| row[at].bound == IndexBound::UpperOnly)
                {
                    IndexBound::UpperOnly
                } else {
                    IndexBound::Checked
                },
            );
            return Some(at - pc + 1);
        }
        if matches!(first, LOAD | PROJECT_LOAD | INTEGER)
            && (self.matches(pc, &[first, STORE]) || self.matches(pc, &[first, PROJECT_STORE]))
        {
            let dst = self.address(pc + 1)?;
            if first != INTEGER {
                let src = self.address(pc)?;
                writeln!(out, "    mov eax, {src}\n    mov {dst}, eax").unwrap();
            } else {
                let value = code[pc].arg as i32;
                if !self
                    .instances
                    .iter()
                    .all(|row| row[pc].op == INTEGER && row[pc].int && row[pc].arg as i32 == value)
                {
                    return None;
                }
                if value == 0 {
                    writeln!(out, "    xor eax, eax\n    mov {dst}, eax").unwrap();
                } else {
                    writeln!(out, "    mov dword {dst}, {value}").unwrap();
                }
            }
            return Some(2);
        }
        let [left, right, op, end, ..] = &code[pc..] else {
            return None;
        };
        if !matches!(left.op, LOAD | PROJECT_LOAD)
            || !matches!(right.op, LOAD | PROJECT_LOAD | INTEGER)
            || !self.matches(pc, &[left.op, right.op, op.op, end.op])
            || !self.instances.iter().all(|row| {
                row[pc + 1].op == right.op
                    && row[pc + 1].int
                    && row[pc + 2].op == op.op
                    && row[pc + 2].int
                    && row[pc + 3].op == end.op
                    && row[pc + 3].target == end.target
            })
        {
            return None;
        }
        let lhs = self.address(pc)?;
        let ins = match (op.op, end.op) {
            (ADD, STORE | PROJECT_STORE) => "add",
            (SUB, STORE | PROJECT_STORE) => "sub",
            (MUL, STORE | PROJECT_STORE) => "imul",
            (EQ, JZ) => "jne",
            (NE, JZ) => "je",
            (LT, JZ) => "jge",
            (LE, JZ) => "jg",
            (GT, JZ) => "jle",
            (GE, JZ) => "jl",
            _ => return None,
        };
        let dst = if matches!(end.op, STORE | PROJECT_STORE) {
            Some(self.address(pc + 3)?)
        } else {
            None
        };
        let rhs = if right.op != INTEGER {
            self.address(pc + 1)?
        } else if self
            .instances
            .iter()
            .all(|row| row[pc + 1].arg == right.arg)
        {
            let imm = right.arg as i32;
            if end.op == JZ {
                writeln!(
                    out,
                    "    cmp dword {lhs}, {imm}\n    {ins} .at{}",
                    end.target
                )
                .unwrap();
                return Some(4);
            }
            if dst.as_ref() == Some(&lhs) && op.op != MUL {
                if imm == 1 && end.op == STORE {
                    return None;
                } // Existing INC/DEC rule.
                writeln!(out, "    {ins} dword {lhs}, {imm}").unwrap();
                return Some(4);
            }
            if op.op == MUL {
                let dst = dst?;
                writeln!(out, "    imul eax, {lhs}, {imm}\n    mov {dst}, eax").unwrap();
                return Some(4);
            }
            imm.to_string()
        } else {
            // Allocate a varying column only after every guard has passed.
            if end.op != JZ {
                return None;
            }
            let values = self
                .instances
                .iter()
                .map(|row| row[pc + 1].arg)
                .collect::<Vec<_>>();
            let kind = super::encoding(INTEGER, &values);
            let load = match kind {
                Encoding::Byte => "movzx eax, byte",
                Encoding::Signed => "movsx eax, byte",
                _ => return None,
            };
            let n = super::column(self.instances, pc + 1, kind, values, columns, args);
            writeln!(
                out,
                "    {load} [esi+{n}]\n    cmp {lhs}, eax\n    {ins} .at{}",
                end.target
            )
            .unwrap();
            return Some(4);
        };
        if dst.as_ref() == Some(&lhs) && matches!(op.op, ADD | SUB) && right.op != INTEGER {
            writeln!(out, "    mov eax, {rhs}\n    {ins} {lhs}, eax").unwrap();
        } else if let Some(dst) = dst {
            writeln!(
                out,
                "    mov eax, {lhs}\n    {ins} eax, {rhs}\n    mov {dst}, eax"
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "    mov eax, {lhs}\n    cmp eax, {rhs}\n    {ins} .at{}",
                end.target
            )
            .unwrap();
        }
        Some(4)
    }

    pub(super) fn emit(
        &self,
        out: &mut impl crate::export::templates::Sink,
        pc: usize,
        operand: Option<(usize, Encoding)>,
    ) -> Option<usize> {
        let code = &self.instances[0];
        if self.matches(pc, &[INTEGER, LOAD, ADD, PROJECT_INDEX, STORE])
            && code[pc + 3].table
            && code[pc + 2].int
        {
            let index = self.address(pc + 1)?;
            let dest = self.address(pc + 4)?;
            let table = &code[pc + 3];
            match operand {
                Some((n, Encoding::Signed)) => {
                    writeln!(out, "    movsx eax, byte [esi+{n}]").unwrap()
                }
                Some((n, Encoding::Byte)) => {
                    writeln!(out, "    movzx eax, byte [esi+{n}]").unwrap()
                }
                Some((n, Encoding::Word32)) => writeln!(out, "    mov eax, [esi+{n}]").unwrap(),
                None => writeln!(out, "    mov eax, {}", code[pc].arg as i32).unwrap(),
                _ => return None,
            }
            if self.safe.contains(&(pc + 3)) {
                writeln!(out,"    add eax, {index}\n    movzx eax, word [project_u16_{}+eax*2]\n    mov {dest}, eax",table.arg).unwrap();
                return Some(5);
            }
            writeln!(out,"    add eax, {index}\n    cmp eax, {}\n    jae .miss{pc}\n    movzx eax, word [project_u16_{}+eax*2]\n    jmp .read{pc}\n.miss{pc}:\n    xor eax, eax\n.read{pc}:\n    mov {dest}, eax",table.limit,table.arg).unwrap();
            return Some(5);
        }
        if self.matches(pc, &[LOAD, INTEGER, GT, LOAD, LOAD, LE, AND, JZ])
            && code[pc + 2].int
            && code[pc + 5].int
            && self.instances.iter().all(|body| body[pc + 1].arg == 0)
        {
            let first = self.address(pc)?;
            let second = self.address(pc + 3)?;
            let bound = self.address(pc + 4)?;
            if first != second {
                return None;
            }
            let end = code[pc + 7].target;
            writeln!(out,"    mov eax, {first}\n    test eax, eax\n    jle .at{end}\n    cmp eax, {bound}\n    jg .at{end}").unwrap();
            return Some(8);
        }
        None
    }
}

// Only reuse a byte when its equality test partitions all rows exactly.
pub(super) fn select(
    out: &mut impl crate::export::templates::Sink,
    values: &[u32],
    columns: &super::BTreeMap<(Encoding, Vec<u32>), usize>,
    pc: usize,
) -> bool {
    let a = values[0];
    let Some(&b) = values.iter().find(|&&x| x != a) else {
        return false;
    };
    if !values.iter().all(|&x| x == a || x == b) {
        return false;
    }
    for ((kind, bytes), offset) in columns {
        if !matches!(kind, Encoding::Byte | Encoding::Signed) {
            continue;
        }
        let key = bytes[0] as u8;
        if bytes
            .iter()
            .zip(values)
            .all(|(&x, &v)| (x as u8 == key) == (v == a))
        {
            writeln!(out,"    mov eax, {}\n    cmp byte [esi+{offset}], {key}\n    je .selected{pc}\n    mov eax, {}\n.selected{pc}:\n    mov [ebx], eax\n    fild dword [ebx]",a as i32,b as i32).unwrap();
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn body(ops: &[u8]) -> Vec<Inst> {
        ops.iter()
            .map(|&op| Inst {
                op,
                int: true,
                ..Default::default()
            })
            .collect()
    }

    // SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
    #[test]
    fn integer_array_successor_requires_a_proven_index_and_shared_layout() {
        let row = |base, stepped| {
            let mut r = body(&[LOAD, LOAD, INTEGER, ADD, SET_INDEX]);
            r[0].arg = base;
            r[1].arg = base - 1;
            r[2].arg = 1;
            r[4].array = Some((11, 8));
            r[4].stepped = stepped;
            r
        };
        let emit = |stepped, second: Vec<Inst>, proven: bool, target| {
            let mut out = String::new();
            let mut args = [vec![], vec![]];
            let consumed = Window {
                instances: &[row(2, stepped), second],
                base: Some(0),
                omit: &[false; 5],
                safe: &proven.then_some(4).into_iter().collect(),
                labels: &BTreeSet::from([target]),
            }
            .scalar(&mut out, 0, &mut Default::default(), &mut args);
            assert!(args.iter().all(Vec::is_empty));
            if consumed.is_none() {
                assert!(out.is_empty());
            }
            consumed.map(|n| {
                assert_eq!(n, 5);
                out
            })
        };
        for stepped in [true, false] {
            let second = row(7, stepped);
            let adjust = if stepped { "    add eax, ebp\n" } else { "" };
            assert_eq!(
                emit(stepped, second.clone(), true, 0).unwrap(),
                format!(
                    "    push ecx\n    mov eax, [edx+0]\n{adjust}    mov ecx, [edx-4]\n    inc ecx\n    mov [edi+eax*4+44], ecx\n    pop ecx\n"
                )
            );
            assert!(emit(stepped, second.clone(), false, 0).is_none());
            assert!(emit(stepped, row(7, !stepped), true, 0).is_none());
            for pc in 0..5 {
                if pc != 0 {
                    assert!(emit(stepped, second.clone(), true, pc).is_none());
                }
                let mut mixed = second.clone();
                mixed[pc].int = false;
                assert!(emit(stepped, mixed, true, 0).is_none());
            }
            for pc in [1, 2, 4] {
                let mut mixed = second.clone();
                if pc == 4 {
                    mixed[pc].array = Some((12, 8));
                } else {
                    mixed[pc].arg += 1;
                }
                assert!(emit(stepped, mixed, true, 0).is_none());
            }
        }
    }

    // SPEC.md §114 – Storleksgranskning och onödig exportkod
    #[test]
    fn project_slots_require_common_integer_addresses_even_with_a_relative_base() {
        let mut code = body(&[PROJECT_LOAD, LOAD, SUB, PROJECT_STORE]);
        for pc in [0, 3] {
            code[pc].arg = 3;
            code[pc].limit = 1;
        }
        let emit = |other: Vec<Inst>, target| {
            let mut out = String::new();
            let mut args = [vec![], vec![]];
            let consumed = Window {
                safe: &BTreeSet::new(),
                instances: &[code.clone(), other],
                base: Some(1),
                omit: &[false; 4],
                labels: &BTreeSet::from([target]),
            }
            .scalar(&mut out, 0, &mut Default::default(), &mut args);
            assert!(args.iter().all(Vec::is_empty));
            if consumed.is_none() {
                assert!(out.is_empty());
            }
            consumed.map(|_| out)
        };
        let mut other = code.clone();
        other[1].arg = 2;
        assert_eq!(
            emit(other.clone(), 0).unwrap(),
            "    mov eax, [edx+0]\n    sub [project_data+12], eax\n"
        );
        for pc in [0, 3] {
            let mut shifted = other.clone();
            shifted[pc].arg += 2;
            assert!(emit(shifted, 0).is_none());
            let mut float = other.clone();
            float[pc].int = false;
            assert!(emit(float, 0).is_none());
        }
        assert!(emit(other, 2).is_none());
    }
    // SPEC.md §103 – Direkt heltalskod i skriptnoder
    #[test]
    fn native_indices_keep_unsigned_bounds_and_missing_value() {
        for ops in [&[LOAD, INDEX][..], &[LOAD, LOAD, ADD, INDEX]] {
            let mut row = body(ops);
            row.last_mut().unwrap().array = Some((5, 8));
            let mut out = String::new();
            let n = Window {
                safe: &BTreeSet::new(),
                instances: &[row],
                base: None,
                omit: &[false; 4][..ops.len()],
                labels: &BTreeSet::new(),
            }
            .scalar(&mut out, 0, &mut Default::default(), &mut [vec![]]);
            assert_eq!(n, Some(ops.len()));
            assert!(out.starts_with("    mov eax, [edi+0]"));
            assert_eq!(out.contains("add eax, [edi+0]"), ops.len() == 4);
            assert!(out.contains("cmp eax, 8\n    jae .miss"));
            assert!(out.contains("fild dword [edi+eax*4+20]"));
            assert!(out.contains("    fldz\n.read"));
        }
    }

    // SPEC.md §103 – Direkt heltalskod i skriptnoder
    #[test]
    fn scalar_rejects_partial_expressions_and_mixed_storage() {
        let mut code = body(&[LOAD, LOAD, SUB, STORE]);
        code[1].arg = 1;
        code[3].arg = 1;
        let emit = |second: Vec<Inst>, target, omit: [bool; 4]| {
            let rows = [code.clone(), second];
            let mut out = String::new();
            let consumed = Window {
                safe: &BTreeSet::new(),
                instances: &rows,
                base: None,
                omit: &omit,
                labels: &BTreeSet::from([target]),
            }
            .scalar(&mut out, 0, &mut Default::default(), &mut [vec![], vec![]]);
            if consumed.is_none() {
                assert!(out.is_empty());
            }
            consumed.map(|_| out)
        };
        let clear = [false; 4];
        assert_eq!(
            emit(code.clone(), 0, clear).unwrap(),
            "    mov eax, [edi+0]\n    sub eax, [edi+4]\n    mov [edi+4], eax\n"
        );
        for i in 1..4 {
            assert!(emit(code.clone(), i, clear).is_none());
            let mut mask = clear;
            mask[i] = true;
            assert!(emit(code.clone(), 0, mask).is_none());
        }
        let mut mixed = code.clone();
        mixed[3].op = super::super::FORWARD;
        assert!(emit(mixed, 0, clear).is_none());
        for i in 0..4 {
            let mut mixed = code.clone();
            mixed[i].int = false;
            assert!(emit(mixed, 0, clear).is_none());
        }
        let mut mixed = code.clone();
        mixed[1].arg = 2;
        assert!(emit(mixed, 0, clear).is_none());
    }

    // SPEC.md §103 – Direkt heltalskod i skriptnoder
    #[test]
    fn scalar_branches_invert_signed_tests_and_reuse_instance_bytes() {
        for (op, jump) in [
            (LT, "jge"),
            (LE, "jg"),
            (GT, "jle"),
            (GE, "jl"),
            (EQ, "jne"),
            (NE, "je"),
        ] {
            for (values, load) in [([-128, 127], "movsx"), ([0, 255], "movzx")] {
                let rows = values.map(|value| {
                    let mut row = body(&[LOAD, INTEGER, op, JZ]);
                    row[1].arg = value as u32;
                    row[3].target = 9;
                    row
                });
                let mut columns = Default::default();
                let mut args = [vec![], vec![]];
                for _ in 0..2 {
                    let mut out = String::new();
                    let n = Window {
                        safe: &BTreeSet::new(),
                        instances: &rows,
                        base: None,
                        omit: &[false; 4],
                        labels: &BTreeSet::new(),
                    }
                    .scalar(&mut out, 0, &mut columns, &mut args);
                    assert_eq!(n, Some(4));
                    assert_eq!(
                        out,
                        format!(
                            "    {load} eax, byte [esi+0]\n    cmp [edi+0], eax\n    {jump} .at9\n"
                        )
                    );
                    assert_eq!(args, values.map(|v| vec![v as u8]));
                }
            }
        }
    }

    // SPEC.md §51.3 – Delade loopar och heltal
    #[test]
    fn table_index_requires_a_whole_expression_and_a_fixed_destination() {
        let mut code = body(&[INTEGER, LOAD, ADD, PROJECT_INDEX, STORE]);
        code[3].table = true;
        code[3].limit = 13;
        let mut rows = [code.clone(), code];
        let emit = |rows: &[Vec<Inst>], labels: &BTreeSet<usize>| {
            let mut out = String::new();
            Window {
                safe: &BTreeSet::new(),
                instances: rows,
                base: None,
                omit: &[false; 5],
                labels,
            }
            .emit(&mut out, 0, Some((2, Encoding::Signed)))
            .map(|_| out)
        };
        // SPEC.md §70.4 – Osignerade byte
        let mut out = String::new();
        Window {
            safe: &BTreeSet::new(),
            instances: &rows,
            base: None,
            omit: &[false; 5],
            labels: &BTreeSet::new(),
        }
        .emit(&mut out, 0, Some((2, Encoding::Byte)))
        .unwrap();
        assert!(out.contains("movzx eax, byte [esi+2]"));
        let empty = BTreeSet::new();
        let asm = emit(&rows, &empty).unwrap();
        assert!(asm.contains("movsx eax, byte [esi+2]"));
        assert!(asm.contains("cmp eax, 13\n    jae .miss0"));
        assert!(asm.contains("movzx eax, word") && asm.contains("xor eax, eax"));
        assert!(emit(&rows, &BTreeSet::from([3])).is_none());
        rows[1][4].arg = 2;
        assert!(emit(&rows, &empty).is_none());
    }
    // SPEC.md §51.3 – Delade loopar och heltal
    #[test]
    fn signed_range_check_requires_the_same_variable() {
        let mut code = body(&[LOAD, INTEGER, GT, LOAD, LOAD, LE, AND, JZ]);
        code[4].arg = 2;
        code[7].target = 15;
        let emit = |row: &Vec<Inst>| {
            let mut out = String::new();
            Window {
                safe: &BTreeSet::new(),
                instances: std::slice::from_ref(row),
                base: None,
                omit: &[false; 8],
                labels: &BTreeSet::new(),
            }
            .emit(&mut out, 0, None)
            .map(|_| out)
        };
        let asm = emit(&code).unwrap();
        assert!(asm.contains("jle .at15") && asm.contains("jg .at15"));
        code[3].arg = 1;
        assert!(emit(&code).is_none());
    }
    // SPEC.md §51.2 – Kompakta kolumner
    #[test]
    fn selector_must_match_every_row() {
        let cols =
            super::super::BTreeMap::from([((Encoding::Signed, vec![u32::MAX, 0, 1, u32::MAX]), 3)]);
        let mut asm = String::new();
        assert!(!select(&mut asm, &[300, 500, 300, 300], &cols, 2));
        assert!(!select(&mut asm, &[300, 500, 400, 300], &cols, 2));
        assert!(asm.is_empty());
        assert!(select(&mut asm, &[300, 500, 500, 300], &cols, 2));
        assert!(asm.contains("cmp byte [esi+3], 255"));
    }
}
