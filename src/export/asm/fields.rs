//! Reorder only fully accounted-for byte records, before encoding choices.
use super::{AsmBlock, AsmNode, Operand, Policy};

impl AsmBlock {
    pub(crate) fn sort_byte_fields(&mut self, args: &mut [Vec<u8>]) {
        if self.policy != Policy::Full || args.len() < 4 {
            return;
        }
        let width = args[0].len();
        if width < 3 || args.iter().any(|row| row.len() != width) {
            return;
        }
        let mut order: Vec<_> = (0..width).collect();
        order.sort_by_cached_key(|&i| args.iter().map(|row| row[i]).max());
        if order.is_sorted() {
            return;
        }
        let mut positions = vec![0; width];
        for (new, &old) in order.iter().enumerate() {
            positions[old] = new;
        }
        let mut nodes = self.nodes.clone();
        if rewrite(&mut nodes, &positions).is_none() {
            return;
        }
        self.nodes = nodes;
        let mut scratch = vec![0; width];
        for row in args {
            for (new, &old) in order.iter().enumerate() {
                scratch[new] = row[old];
            }
            row.copy_from_slice(&scratch);
        }
    }
}

fn uses_base(op: &Operand) -> bool {
    match op {
        Operand::Immediate(_) => false,
        Operand::Memory(s)
        | Operand::Register(s)
        | Operand::Expression(s)
        | Operand::Reference(s) => s
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|token| token.eq_ignore_ascii_case("esi") || token.eq_ignore_ascii_case("si")),
    }
}

fn rewrite(nodes: &mut [AsmNode], positions: &[usize]) -> Option<()> {
    use Operand::*;
    let (end, body) = nodes.split_last_mut()?;
    if *end != AsmNode::inst("add", ["esi".into(), Immediate(positions.len() as i64)]) {
        return None;
    }
    let mut seen = vec![false; positions.len()];
    let mut remap = |old: usize| {
        *seen.get_mut(old)? = true;
        Some(positions[old])
    };
    for node in body {
        let AsmNode::Instruction { mnemonic, operands } = node else {
            if matches!(node, AsmNode::Label(l) if l.starts_with('.')) {
                continue;
            }
            return None;
        };
        let op = mnemonic.as_str();
        if matches!(
            op,
            "syn_normalized" | "syn_history_load" | "syn_history_store"
        ) {
            let [Immediate(n)] = operands.as_mut_slice() else {
                return None;
            };
            *n = remap(usize::try_from(*n).ok()?)? as i64;
            continue;
        }
        if operands.iter().any(uses_base) {
            let (mem, prefix) = match (op, operands.as_mut_slice()) {
                ("movzx" | "movsx", [Register(r), Memory(m)])
                    if matches!(r.as_str(), "eax" | "edx" | "ecx" | "ebp" | "edi" | "ebx") =>
                {
                    (m, "byte ")
                }
                ("mov" | "or" | "cmp", [Register(r), Memory(m)]) if r == "al" => (m, ""),
                ("test" | "cmp", [Memory(m), Immediate(_)]) => (m, "byte "),
                _ => return None,
            };
            let addr = mem.strip_prefix(prefix)?;
            let old = if addr == "[esi]" {
                0
            } else {
                addr.strip_prefix("[esi+")?
                    .strip_suffix(']')?
                    .parse()
                    .ok()?
            };
            *mem = format!("{prefix}[esi+{}]", remap(old)?);
            continue;
        }
        match op {
            "call"
                if matches!(operands.as_slice(), [Reference(name)] if matches!(name.as_str(),
                "vm_to_int" | "vm_floor" | "vm_fract" | "vm_fract_full" | "vm_truth" | "vm_sin"
                | "vm_sin_full" | "vm_exp2" | "vm_exp2_full" | "random_float")) => {}
            "jmp" | "jz" | "jnz" | "je" | "jne" | "ja" | "jae" | "jb" | "jbe" | "jg" | "jge"
            | "jl" | "jle" | "jp" | "jnp" | "js"
                if matches!(operands.as_slice(),[Reference(l)] if l.starts_with('.')) => {}
            op if op.starts_with('f') => {}
            "mov" | "movsx" | "movzx" | "lea" | "test" | "cmp" | "add" | "sub" | "inc" | "dec"
            | "and" | "or" | "xor" | "shl" | "shr" | "sar" | "imul" | "neg" | "setnz" | "setz"
            | "push" | "pop" => {}
            _ => return None,
        }
    }
    seen.into_iter().all(|v| v).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(policy: Policy, extra: &str) -> AsmBlock {
        let mut b = AsmBlock::new(policy);
        crate::export::templates::emit(
            &mut b,
            &format!(
                "    movzx edx, byte [esi]\n    syn_normalized 1\n    test byte [esi+2], 1\n{extra}    add esi, 3\n"
            ),
        );
        b
    }

    // SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
    #[test]
    fn stable_maxima_remap_raw_and_normalized_reads() {
        let mut b = block(Policy::Full, "    mov al, [esi+1]\n    or al, [esi+2]\n");
        let mut rows = vec![vec![0, 3, 1], vec![8, 1, 3], vec![2, 0, 1], vec![1, 2, 2]];
        b.sort_byte_fields(&mut rows);
        assert_eq!(
            rows,
            [vec![3, 1, 0], vec![1, 3, 8], vec![0, 1, 2], vec![2, 2, 1]]
        );
        let mut expected = AsmBlock::new(Policy::Full);
        crate::export::templates::emit(
            &mut expected,
            "    movzx edx, byte [esi+2]\n    syn_normalized 0\n    test byte [esi+1], 1\n    mov al, [esi+0]\n    or al, [esi+1]\n    add esi, 3\n",
        );
        assert_eq!(b, expected);
    }

    // SPEC.md §121 – Kortare loopar och säkra buffertindex
    #[test]
    fn signed_miss_and_byte_limit_keep_the_shared_parameter_base() {
        let mut b = block(
            Policy::Full,
            "    add eax, [edx+4]\n    js .miss\n    cmp al, [esi+2]\n.miss:\n",
        );
        let mut rows = vec![vec![9, 5, 1]; 4];
        b.sort_byte_fields(&mut rows);
        assert_eq!(rows, vec![vec![1, 5, 9]; 4]);
        assert!(
            b.nodes
                .contains(&AsmNode::inst("cmp", ["al".into(), "[esi+0]".into()]))
        );
        assert!(b.accepts_shared_base());
    }

    // SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
    #[test]
    fn uncertain_or_protected_records_are_untouched() {
        let check = |mut b: AsmBlock, mut rows: Vec<Vec<u8>>| {
            let before = (b.clone(), rows.clone());
            b.sort_byte_fields(&mut rows);
            assert_eq!((b, rows), before);
        };
        let rows = vec![vec![9, 1, 2]; 4];
        for policy in [Policy::Frozen, Policy::SizeOnly] {
            check(block(policy, ""), rows.clone());
        }
        for op in [
            "movzx eax, word [esi]",
            "lodsb",
            "mov eax, esi",
            "inc esi",
            "syn_normalized 3",
            "mov al, [esi+ecx]",
            "call unknown",
        ] {
            check(block(Policy::Full, &format!("    {op}\n")), rows.clone());
        }
        check(block(Policy::Full, ""), rows[..3].to_vec());
        let mut mixed = rows.clone();
        mixed[3].pop();
        check(block(Policy::Full, ""), mixed);
        let mut incomplete = block(Policy::Full, "");
        incomplete.nodes.remove(1);
        check(incomplete, rows);
    }
}
