//! Select memory forms while constructing CODE_ bodies, before dispatch layout.
use super::{AsmBlock, AsmNode, Operand, Policy};

fn memory_form(node: &AsmNode) -> Option<&'static str> {
    let AsmNode::Instruction { mnemonic, operands } = node else {
        return None;
    };
    let [Operand::Register(dst), Operand::Register(src)] = operands.as_slice() else {
        return None;
    };
    if dst != "st1" || src != "st0" {
        return None;
    }
    // Before the load ST0 is the left operand. The popped value would be
    // the right operand, so subtraction and division use the normal forms.
    match mnemonic.as_str() {
        "faddp" => Some("fadd"),
        "fsubp" => Some("fsub"),
        "fmulp" => Some("fmul"),
        "fdivp" => Some("fdiv"),
        _ => None,
    }
}

impl AsmBlock {
    pub(crate) fn select_x87_memory_operands(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        let mut input = std::mem::take(&mut self.nodes).into_iter().peekable();
        self.nodes.reserve(input.len());
        while let Some(mut node) = input.next() {
            if let AsmNode::Instruction { mnemonic, operands } = &mut node
                && mnemonic == "fld"
                && let [Operand::Memory(address)] = operands.as_slice()
                && address.starts_with("dword [")
                && let Some(op) = input.peek().and_then(memory_form)
            {
                *mnemonic = op.into();
                input.next();
            }
            self.push(node);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair(op: &str) -> AsmNode {
        AsmNode::inst(op, ["st1".into(), "st0".into()])
    }

    // SPEC.md §88.1 – Instruktionsval
    #[test]
    fn memory_rhs_preserves_address_and_rounding_store() {
        let address = Operand::from("dword [ebx+literal_1-vm_tmp]");
        for op in ["fadd", "fsub", "fmul", "fdiv"] {
            let mut block = AsmBlock::new(Policy::Full);
            block.inst("fstp", [address.clone()]);
            block.inst("fld", [address.clone()]);
            block.push(pair(&format!("{op}p")));
            block.select_x87_memory_operands();
            assert_eq!(
                block.nodes(),
                &[
                    AsmNode::inst("fstp", [address.clone()]),
                    AsmNode::inst(op, [address.clone()])
                ]
            );
        }
    }

    // SPEC.md §88.1 – Instruktionsval
    #[test]
    fn only_adjacent_float_rhs_in_script_code_is_eligible() {
        let load = AsmNode::inst("fld", ["dword [edx+4]".into()]);
        let add = pair("faddp");
        for policy in [Policy::Frozen, Policy::SizeOnly] {
            let mut block = AsmBlock::new(policy);
            block.extend([load.clone(), add.clone()]);
            let original = block.clone();
            block.select_x87_memory_operands();
            assert_eq!(block, original);
        }
        for nodes in [
            vec![load.clone(), AsmNode::Label(".join".into()), add.clone()],
            vec![load.clone(), pair("fdivrp")],
            vec![
                load.clone(),
                AsmNode::inst("fsubp", ["st2".into(), "st0".into()]),
            ],
            vec![AsmNode::inst("fld", ["qword [edx]".into()]), add.clone()],
            vec![AsmNode::inst("fild", ["dword [edx]".into()]), add.clone()],
            vec![AsmNode::inst("fld", ["st1".into()]), add],
        ] {
            let mut block = AsmBlock::new(Policy::Full);
            block.extend(nodes.clone());
            block.select_x87_memory_operands();
            assert_eq!(block.nodes(), nodes);
        }
    }
}
