use super::{AsmBlock, AsmNode, Operand, Policy};

fn instruction(node: &AsmNode) -> Option<(&str, &[Operand])> {
    match node {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

// Delay a load until a pure right subtree has been evaluated. No
// instruction in that subtree can write memory or change a base register.
// Depth counts only values above the load, never the incoming signals.
fn load_end(nodes: &[AsmNode], literals_only: bool) -> Option<(usize, AsmNode)> {
    let ("fld", [Operand::Memory(mem)]) = instruction(nodes.first()?)? else {
        return None;
    };
    if literals_only {
        mem.strip_prefix("dword [ebx+literal_")?
            .strip_suffix("-vm_tmp]")?
            .parse::<usize>()
            .ok()?;
    } else {
        mem.strip_prefix("dword [")?;
    }
    let mut depth = 0;
    for (i, node) in nodes.iter().enumerate().skip(1) {
        match instruction(node)? {
            ("fld" | "fild", [Operand::Memory(_)]) | ("fld1" | "fldz", []) => depth += 1,
            ("fabs" | "fchs", []) if depth > 0 => {}
            ("fsubr" | "fdivr", [Operand::Memory(_)]) if !literals_only && depth > 0 => {}
            ("fmul" | "fadd", [Operand::Register(a), Operand::Register(b)])
                if !literals_only && depth > 0 && a == "st0" && b == "st0" => {}
            ("fadd" | "fsub" | "fmul" | "fdiv", [Operand::Memory(_)]) if depth > 0 => {}
            (
                op @ ("faddp" | "fsubp" | "fmulp" | "fdivp"),
                [Operand::Register(a), Operand::Register(b)],
            ) if a == "st1" && b == "st0" && depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let direct = match op {
                        "faddp" => "fadd",
                        "fmulp" => "fmul",
                        "fsubp" if !literals_only => "fsubr",
                        "fdivp" if !literals_only => "fdivr",
                        _ => return None,
                    };
                    return Some((i, AsmNode::inst(direct, [Operand::Memory(mem.clone())])));
                }
            }
            _ => return None,
        }
    }
    None
}

impl AsmBlock {
    pub(crate) fn canonical_literals(&mut self) {
        self.fold_loads(true);
    }

    pub(super) fn fold_loads(&mut self, literals_only: bool) {
        if self.policy != Policy::Full {
            return;
        }
        for i in (0..self.nodes.len()).rev() {
            if let Some((end, op)) = load_end(&self.nodes[i..], literals_only) {
                self.nodes[i + end] = op;
                self.nodes.remove(i);
            }
        }
    }
}

// SPEC.md §98 – Kanoniska instruktioner och register
#[test]
fn literal_only_crosses_pure_operands() {
    let mem = "dword [ebx+literal_2-vm_tmp]";
    for policy in [Policy::Full, Policy::Frozen, Policy::SizeOnly] {
        for op in ["fmulp", "faddp", "fsubp", "fdivp"] {
            let mut b = AsmBlock::new(policy);
            b.inst("fld", [mem.into()]);
            b.inst("fld", ["dword [ebp+4]".into()]);
            b.inst("fadd", ["dword [edx+4]".into()]);
            b.inst(op, ["st1".into(), "st0".into()]);
            let initial = b.clone();
            b.canonical_literals();
            if policy == Policy::Full && matches!(op, "fmulp" | "faddp") {
                assert_eq!(&b.nodes[..2], &initial.nodes[1..3]);
                assert_eq!(b.nodes[2], AsmNode::inst(&op[..4], [mem.into()]));
            } else {
                assert_eq!(initial, b)
            }
            let mut split = initial;
            split.nodes.insert(2, AsmNode::Label(".join".into()));
            let saved = split.clone();
            split.canonical_literals();
            assert_eq!(split, saved);
        }
    }
}
