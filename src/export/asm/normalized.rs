//! A script's ESI points at the same parameter record until its final advance.
use super::{AsmBlock, AsmNode, Operand, Policy};

#[cfg(test)]
mod tests;

fn offset(node: &AsmNode) -> Option<i32> {
    if let AsmNode::Instruction { mnemonic, operands } = node
        && matches!(
            mnemonic.as_str(),
            "syn_normalized" | "syn_history_load" | "syn_history_store"
        )
        && let [Operand::Immediate(index)] = operands.as_slice()
    {
        return i32::try_from(*index)
            .ok()?
            .checked_mul(4)
            .filter(|x| *x >= 0);
    }
    None
}

// A proven integer array write borrows ECX locally. Require the complete
// straight-line sequence, including the restore, with no alternate entry.
fn saved_ecx_store(mut tail: &[AsmNode]) -> Option<&[AsmNode]> {
    fn load(node: &AsmNode, dst: &str) -> bool {
        matches!(node, AsmNode::Instruction { mnemonic, operands }
            if mnemonic == "mov"
            && matches!(operands.as_slice(), [Operand::Register(r), Operand::Memory(m)]
                if r == dst && ["[edx", "[edi"].iter().any(|base| m.strip_prefix(base)
                    .and_then(|s| s.strip_suffix(']')).is_some_and(|s| s.parse::<i32>().is_ok()))))
    }
    let (index, rest) = tail.split_first()?;
    if !load(index, "eax") {
        return None;
    }
    tail = rest
        .strip_prefix(&[AsmNode::inst("add", ["eax".into(), "ebp".into()])])
        .unwrap_or(rest);
    let [
        source,
        inc,
        AsmNode::Instruction { mnemonic, operands },
        pop,
        rest @ ..,
    ] = tail
    else {
        return None;
    };
    (load(source, "ecx")
        && inc == &AsmNode::inst("inc", ["ecx".into()])
        && mnemonic == "mov"
        && matches!(operands.as_slice(), [Operand::Memory(m), Operand::Register(r)]
            if r == "ecx" && m.strip_prefix("[edi+eax*4+").or_else(|| m.strip_prefix("[ebp+eax*4+")).and_then(|s| s.strip_suffix(']'))
                .is_some_and(|s| s.parse::<u32>().is_ok()))
        && pop == &AsmNode::inst("pop", ["ecx".into()]))
        .then_some(rest)
}

fn register(nodes: &[AsmNode], shared: bool) -> Option<&'static str> {
    if !nodes.iter().any(|n| offset(n).is_some()) {
        return None;
    }
    let (mut ecx, mut ebp) = (true, true);
    let mut savings = 0usize;
    let mut tail = nodes;
    while let Some((node, rest)) = tail.split_first() {
        tail = rest;
        if let Some(displacement) = offset(node) {
            // 14 bytes for the macro, at most 3 or 6 for a base-relative FLD.
            savings += if displacement <= 127 { 11 } else { 8 };
            continue;
        }
        let AsmNode::Instruction { mnemonic, operands } = node else {
            if matches!(node, AsmNode::Label(l) if l.starts_with('.')) {
                continue;
            }
            return None;
        };
        match mnemonic.as_str() {
            "call" => {
                let [Operand::Reference(name)] = operands.as_slice() else {
                    return None;
                };
                match name.as_str() {
                    "vm_to_int" => ecx = false,
                    "vm_floor" | "vm_fract" | "vm_fract_full" | "vm_truth" | "vm_sin"
                    | "vm_sin_full" | "vm_exp2" | "vm_exp2_full" | "random_float" => {}
                    _ => return None,
                }
            }
            "push" if operands.as_slice() == [Operand::from("ecx")] => {
                tail = saved_ecx_store(rest)?;
                ebp = false; // May supply the array base.
                continue;
            }
            // This balanced conversion reads only its own push. A label
            // inside it, or any other explicit use of ESP, blocks borrowing.
            "push"
                if operands.as_slice() == [Operand::from("eax")]
                    && rest.starts_with(&[
                        AsmNode::inst("fild", ["dword [esp]".into()]),
                        AsmNode::inst("pop", ["eax".into()]),
                    ]) =>
            {
                tail = &rest[2..];
                continue;
            }
            "jmp" | "jz" | "jnz" | "je" | "jne" | "ja" | "jae" | "jb" | "jbe" | "jg" | "jge"
            | "jl" | "jle" | "jp" | "jnp" | "js" => {
                let [Operand::Reference(label)] = operands.as_slice() else {
                    return None;
                };
                if !label.starts_with('.')
                    || !nodes
                        .iter()
                        .any(|n| matches!(n, AsmNode::Label(l) if l==label))
                {
                    return None;
                }
            }
            op if op.starts_with('f') => {}
            "mov" | "movsx" | "movzx" | "lea" | "test" | "cmp" | "add" | "sub" | "inc" | "dec"
            | "and" | "or" | "xor" | "shl" | "shr" | "sar" | "imul" | "neg" | "setnz" | "setz" => {}
            _ => return None,
        }
        for operand in operands {
            match operand {
                Operand::Register(r) => match r.as_str() {
                    "ecx" | "cx" | "cl" | "ch" => ecx = false,
                    "ebp" | "bp" => ebp = false,
                    "esp" | "sp" | "si" => return None,
                    "esi" => {
                        if !rest.is_empty()
                            || mnemonic != "add"
                            || !matches!(
                                operands.as_slice(),
                                [Operand::Register(_), Operand::Immediate(_)]
                            )
                        {
                            return None;
                        }
                    }
                    _ => {}
                },
                Operand::Memory(m) => {
                    ecx &= !m.contains("ecx");
                    ebp &= !m.contains("ebp");
                    if m.contains("esp") {
                        return None;
                    }
                }
                Operand::Expression(_) => return None,
                _ => {}
            }
        }
    }
    // MOV + SUB imm32 + LEA with scaled index, plus PUSH/POP for EBP.
    if ecx && (shared || savings > 15) {
        Some("ecx")
    } else if ebp && (shared || savings > 17) {
        Some("ebp")
    } else {
        None
    }
}

impl AsmBlock {
    pub(crate) fn select_normalized_base(&mut self) {
        self.lower_normalized(false);
    }

    fn entry(&self) -> usize {
        usize::from(matches!(self.nodes.first(), Some(AsmNode::Label(l)) if !l.starts_with('.')))
    }

    pub(crate) fn accepts_shared_base(&self) -> bool {
        self.policy == Policy::Full && register(&self.nodes[self.entry()..], true).is_some()
    }

    pub(crate) fn setup_normalized(&mut self, reg: &str) {
        self.inst("mov", [reg.into(), "esi".into()]);
        self.inst("sub", [reg.into(), "patches_data".into()]);
        self.inst("lea", [reg.into(), format!("[normalized+{reg}*4]").into()]);
    }

    pub(crate) fn lower_normalized(&mut self, shared: bool) {
        if self.policy != Policy::Full {
            return;
        }
        // The global entry label must precede the pointer setup. Local
        // back edges must not run it a second time.
        let entry = self.entry();
        let Some(reg) = register(&self.nodes[entry..], shared) else {
            return;
        };
        let original = self.nodes.split_off(entry);
        if reg == "ebp" {
            self.inst("push", [reg.into()]);
        }
        if !shared {
            self.setup_normalized(reg);
        } else if reg == "ebp" {
            self.inst("mov", ["ebp".into(), "ecx".into()]);
        }
        for node in original {
            if let Some(d) = offset(&node) {
                let store = matches!(
                    &node, AsmNode::Instruction { mnemonic, .. } if mnemonic == "syn_history_store"
                );
                self.inst(
                    if store { "fstp" } else { "fld" },
                    [format!("dword [{reg}+{d}]").into()],
                );
            } else {
                self.push(node);
            }
        }
        if reg == "ebp" {
            self.inst("pop", [reg.into()]);
        }
    }
}
