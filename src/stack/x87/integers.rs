//! Fuse complete integer expressions without changing the incoming x87 stack.
//! The array index and its signed addend wrap modulo 2^32, like DSP int.
use super::{BTreeSet, Encoding, Inst};
use crate::stack::op::*;

pub(super) struct Window<'a> {
    pub instances: &'a [Vec<Inst>],
    pub base: Option<usize>,
    pub omit: &'a [bool],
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
            .all(|body| body[pc].op == op && body[pc].int && body[pc].phase_store.is_none())
        {
            return None;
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
