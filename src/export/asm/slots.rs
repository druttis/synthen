//! Free ECX for the parameter mirror by using EAX for adjacent slot accesses.
use super::{AsmBlock, AsmNode, Operand, Policy};

fn slot_pair(nodes: &[AsmNode]) -> bool {
    let [
        AsmNode::Instruction { mnemonic, operands },
        AsmNode::Instruction {
            mnemonic: access,
            operands: address,
        },
        ..,
    ] = nodes
    else {
        return false;
    };
    let [Operand::Register(reg), Operand::Memory(src)] = operands.as_slice() else {
        return false;
    };
    mnemonic == "movzx"
        && reg == "ecx"
        && src
            .strip_prefix("byte [esi+")
            .and_then(|s| s.strip_suffix(']'))
            .is_some_and(|s| s.parse::<u32>().is_ok())
        && matches!(access.as_str(), "fld" | "fstp")
        && matches!(address.as_slice(), [Operand::Memory(dst)] if dst == "dword [edi+ecx*4]")
}

fn independent(operand: &Operand) -> bool {
    let text = match operand {
        Operand::Immediate(_) => return true,
        Operand::Expression(_) => return false,
        Operand::Memory(s) | Operand::Register(s) | Operand::Reference(s) => s,
    };
    !text
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "eax" | "ax" | "al" | "ah" | "ecx" | "cx" | "cl" | "ch"
            )
        })
}

impl AsmBlock {
    pub(crate) fn canonical_slots(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        let mut pairs = Vec::new();
        let mut reads = 0;
        let mut i = 0;
        while i < self.nodes.len() {
            if slot_pair(&self.nodes[i..]) {
                pairs.push(i);
                i += 2;
                continue;
            }
            let node = &self.nodes[i];
            i += 1;
            let AsmNode::Instruction { mnemonic, operands } = node else {
                if matches!(node, AsmNode::Label(name) if i == 1 || name.starts_with('.')) {
                    continue;
                }
                return;
            };
            // EAX is caller scratch. Each slot load defines it and the very
            // next instruction consumes it, with no possible interior entry.
            match (mnemonic.as_str(), operands.as_slice()) {
                ("syn_normalized", [Operand::Immediate(n)])
                    if (0..=i64::from(i32::MAX / 4)).contains(n) =>
                {
                    reads += 1
                }
                ("call", [Operand::Reference(name)])
                    if matches!(
                        name.as_str(),
                        "vm_exp2" | "vm_sin" | "vm_fract" | "vm_floor" | "vm_truth" | "vm_afract"
                    ) => {}
                (
                    "fld" | "fld1" | "fldz" | "fild" | "fst" | "fstp" | "fistp" | "fadd" | "faddp"
                    | "fsub" | "fsubr" | "fsubp" | "fmul" | "fmulp" | "fdiv" | "fdivp" | "fabs"
                    | "fchs" | "fxch" | "fucomi" | "fucomip" | "fcmovbe" | "fcmovnb" | "mov"
                    | "movzx" | "lea" | "test" | "cmp" | "add" | "sub",
                    args,
                ) if args.iter().all(independent) => {}
                _ => return,
            }
        }
        if reads < 2 {
            return;
        }
        for i in pairs {
            if let AsmNode::Instruction { operands, .. } = &mut self.nodes[i] {
                operands[0] = "eax".into();
            }
            if let AsmNode::Instruction { operands, .. } = &mut self.nodes[i + 1] {
                operands[0] = "dword [edi+eax*4]".into();
            }
        }
    }
}

// SPEC.md §98 – Kanoniska instruktioner och register
#[cfg(test)]
mod tests {
    use super::*;

    fn body(policy: Policy) -> AsmBlock {
        let mut b = AsmBlock::new(policy);
        b.label("CODE_test_node");
        for (n, op) in [(0, "fld"), (3, "fstp")] {
            b.inst("movzx", ["ecx".into(), format!("byte [esi+{n}]").into()]);
            b.inst(op, ["dword [edi+ecx*4]".into()]);
            b.inst("syn_normalized", [Operand::Immediate(1)]);
        }
        b
    }

    #[test]
    fn both_slot_accesses_release_ecx_for_normalization() {
        let mut b = body(Policy::Full);
        b.canonical_slots();
        assert_eq!(
            b.nodes[1],
            AsmNode::inst("movzx", ["eax".into(), "byte [esi+0]".into()])
        );
        assert_eq!(
            b.nodes[2],
            AsmNode::inst("fld", ["dword [edi+eax*4]".into()])
        );
        assert_eq!(
            b.nodes[5],
            AsmNode::inst("fstp", ["dword [edi+eax*4]".into()])
        );
        b.select_normalized_base();
        assert_eq!(
            b.nodes[1],
            AsmNode::inst("mov", ["ecx".into(), "esi".into()])
        );
    }

    #[test]
    fn reject_partial_pairs_register_conflicts_and_protected_code() {
        let mut cases = vec![body(Policy::Frozen), body(Policy::SizeOnly)];
        let mut once = body(Policy::Full);
        once.nodes.pop();
        cases.push(once);
        for (i, node) in [
            (2, AsmNode::Label(".inside".into())),
            (3, AsmNode::inst("add", ["al".into(), "dl".into()])),
            (3, AsmNode::inst("fld", ["dword [edi+eax*4]".into()])),
            (3, AsmNode::inst("test", ["cl".into(), "cl".into()])),
            (3, AsmNode::inst("mul", ["edx".into()])),
            (3, AsmNode::inst("call", ["unknown".into()])),
        ] {
            let mut b = body(Policy::Full);
            b.nodes.insert(i, node);
            cases.push(b);
        }
        for mut b in cases {
            let original = b.clone();
            b.canonical_slots();
            assert_eq!(b, original);
        }
    }
}
