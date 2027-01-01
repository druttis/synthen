use super::{AsmBlock, AsmNode, Operand, Policy};

impl super::AsmProgram {
    pub(crate) fn lower_math(&mut self, inline: (bool, bool), full: (bool, bool)) {
        self.lower_with_copies(inline, full, true);
    }

    pub(crate) fn lower_with_copies(
        &mut self,
        inline: (bool, bool),
        full: (bool, bool),
        native_copies: bool,
    ) {
        let mut flags = AsmBlock::new(Policy::Frozen);
        for (key, enabled) in [
            ("SCALARS", true),
            ("FRACT", inline.0 && !full.0),
            ("EXP2", inline.1 && !full.1),
        ] {
            if enabled {
                flags.push(AsmNode::Directive(format!("%define INLINE_{key} 1")));
            }
        }
        for block in &mut self.blocks {
            block.inline_math(inline.0, inline.1);
            block.reuse_registers(native_copies);
            block.return_choices();
            // Direct returns win over introducing a shared exit.
            if matches!(block.nodes.first(), Some(AsmNode::Label(l)) if l.starts_with("CODE_")) {
                block.share_script_stores();
                block.reuse_integer_values();
                block.fold_loads(false);
                block.forward_x87();
                block.forward_array_results();
            }
        }
        self.blocks.insert(0, flags);
    }
}

impl AsmBlock {
    // The Extended player sets round-down once before executing scripts.
    pub(crate) fn inline_math(&mut self, fract: bool, exp2: bool) {
        if self.policy != Policy::Full {
            return;
        }
        let nodes = std::mem::take(&mut self.nodes);
        self.nodes.reserve(nodes.len());
        for node in nodes {
            let target = match &node {
                AsmNode::Instruction { mnemonic, operands } if mnemonic == "call" => {
                    match operands.as_slice() {
                        [Operand::Reference(name)] => name.as_str(),
                        _ => "",
                    }
                }
                _ => "",
            };
            match target {
                // FSIN operates in place, even with eight live registers.
                "vm_sin" | "vm_sin_full" => self.inst("fsin", []),
                "vm_floor" => self.inst("frndint", []),
                // Keep _full calls for operations requiring a spare register.
                "vm_fract" if fract => {
                    self.inst("fld", ["st0".into()]);
                    self.inst("frndint", []);
                    self.inst("fsubp", ["st1".into(), "st0".into()]);
                }
                "vm_exp2" if exp2 => {
                    self.inst("fld", ["st0".into()]);
                    self.inst("frndint", []);
                    self.inst("fxch", ["st1".into()]);
                    self.inst("fsub", ["st0".into(), "st1".into()]);
                    self.inst("f2xm1", []);
                    // FLD1 would need a ninth slot at input depth seven.
                    self.inst("fadd", ["dword [vm_one]".into()]);
                    self.inst("fscale", []);
                    self.inst("fstp", ["st1".into()]);
                }
                _ => self.push(node),
            }
        }
    }
}

// SPEC.md §100 – Round down och kompakta matematikfunktioner
#[test]
fn math_calls_inline_independently_and_preserve_full_stack_helpers() {
    use crate::export::templates::emit;

    for (fract, exp2) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut block = AsmBlock::new(Policy::Full);
        emit(
            &mut block,
            "    call vm_sin\n    call vm_sin_full\n    call vm_floor\n.at1:\n    call vm_fract\n    call vm_exp2\n    call vm_fract_full\n    call vm_exp2_full\n",
        );
        block.inline_math(fract, exp2);

        let mut expected = AsmBlock::new(Policy::Full);
        emit(&mut expected, "    fsin\n    fsin\n    frndint\n.at1:\n");
        if fract {
            emit(
                &mut expected,
                "    fld st0\n    frndint\n    fsubp st1, st0\n",
            );
        } else {
            expected.inst("call", ["vm_fract".into()]);
        }
        if exp2 {
            emit(
                &mut expected,
                "    fld st0\n    frndint\n    fxch st1\n    fsub st0, st1\n    f2xm1\n    fadd dword [vm_one]\n    fscale\n    fstp st1\n",
            );
        } else {
            expected.inst("call", ["vm_exp2".into()]);
        }
        emit(
            &mut expected,
            "    call vm_fract_full\n    call vm_exp2_full\n",
        );
        assert_eq!(block, expected);
    }
}

// SPEC.md §100 – Round down och kompakta matematikfunktioner
#[test]
fn math_inlining_only_replaces_direct_calls_in_script_blocks() {
    for policy in [Policy::Full, Policy::Frozen, Policy::SizeOnly] {
        let mut block = AsmBlock::new(policy);
        for name in ["vm_sin", "vm_sin_full", "vm_floor", "vm_fract", "vm_exp2"] {
            if policy != Policy::Full {
                block.inst("call", [name.into()]);
            }
            block.inst("jmp", [name.into()]);
            block.inst("call", [format!("[{name}]").into()]);
        }
        block.inst("call", ["vm_to_int".into()]);
        let original = block.clone();
        block.inline_math(true, true);
        assert_eq!(block, original);
    }
}
