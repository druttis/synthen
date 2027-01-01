//! Keep the selected dword in EAX across a single forward branch.
use super::{AsmBlock, AsmNode, Operand, Policy, join, registers};

fn ins(node: &AsmNode) -> Option<(&str, &[Operand])> {
    match node {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

fn slot(address: &str) -> Option<(&str, i32)> {
    if !registers::slot(address) {
        return None;
    }
    let offset = &address[4..address.len() - 1];
    Some((
        &address[..4],
        if offset.is_empty() {
            0
        } else {
            offset.parse().ok()?
        },
    ))
}

// Both paths originally store to dst and then reload it at the join.
// Sink the store only if the comparison and update cannot read it.
// The same cmp and xor/add/sub produce the original flags on either path.
fn update(nodes: &[AsmNode]) -> Option<AsmNode> {
    let [save, cmp, _, a, b, _, load] = nodes else {
        return None;
    };
    let ("mov", [Operand::Memory(dst), Operand::Register(r)]) = ins(save)? else {
        return None;
    };
    let ("cmp", [Operand::Register(lhs), Operand::Memory(rhs)]) = ins(cmp)? else {
        return None;
    };
    let (dbase, d) = slot(dst)?;
    let (sbase, s) = slot(rhs)?;
    if r != "eax"
        || lhs != "eax"
        || dbase != sbase
        || d.wrapping_sub(s).unsigned_abs() < 4
        || load != &AsmNode::inst("mov", ["eax".into(), dst.as_str().into()])
    {
        return None;
    }
    if a == &AsmNode::inst("xor", ["eax".into(), "eax".into()]) && b == save {
        return Some(a.clone());
    }
    let (op @ ("add" | "sub"), [Operand::Memory(dest), Operand::Register(reg)]) = ins(b)? else {
        return None;
    };
    (dest == dst && reg == "eax" && a == &AsmNode::inst("mov", ["eax".into(), rhs.as_str().into()]))
        .then(|| AsmNode::inst(op, ["eax".into(), rhs.as_str().into()]))
}

impl AsmBlock {
    pub(super) fn reuse_integer_values(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        let Some(edges) = join::incoming(&self.nodes) else {
            return;
        };
        // Reverse traversal keeps the offsets of pending branches stable.
        for i in (5..self.nodes.len().saturating_sub(1)).rev() {
            let AsmNode::Label(label) = &self.nodes[i] else {
                continue;
            };
            let Some((branch, [Operand::Reference(target)])) = ins(&self.nodes[i - 3]) else {
                continue;
            };
            if target != label
                || !matches!(edges.get(label), Some(entries) if entries.as_slice() == [i-3])
                || !matches!(
                    branch,
                    "jl" | "jle"
                        | "jg"
                        | "jge"
                        | "je"
                        | "jne"
                        | "jz"
                        | "jnz"
                        | "jb"
                        | "ja"
                        | "jbe"
                        | "jae"
                )
            {
                continue;
            }
            let start = i - 5;
            let part = &self.nodes[start..=i + 1];
            if let Some(op) = update(part) {
                let replacement = [
                    part[1].clone(),
                    part[2].clone(),
                    op,
                    part[5].clone(),
                    part[0].clone(),
                ];
                self.nodes.splice(start..=i + 1, replacement);
            }
        }
    }
}

// SPEC.md §124 – Längre registerlivslängder i skriptad DSP
#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str) -> AsmBlock {
        let mut b = AsmBlock::new(Policy::Full);
        for line in text.lines() {
            if let Some(label) = line.strip_suffix(':') {
                b.label(label);
            } else {
                crate::export::templates::emit(&mut b, &format!("    {line}\n"));
            }
        }
        b
    }

    const UPDATE: &str = "mov [edx-8], eax
cmp eax, [edx+4]
jl .done
mov eax, [edx+4]
sub [edx-8], eax
.done:
mov eax, [edx-8]";

    #[test]
    fn preserve_flags_and_commit_the_selected_dword_once() {
        for (pair, op) in [
            ("mov eax, [edx+4]\nsub [edx-8], eax", "sub eax, [edx+4]"),
            ("mov eax, [edx+4]\nadd [edx-8], eax", "add eax, [edx+4]"),
            ("xor eax, eax\nmov [edx-8], eax", "xor eax, eax"),
        ] {
            let mut b = block(&UPDATE.replace("mov eax, [edx+4]\nsub [edx-8], eax", pair));
            b.reuse_integer_values();
            assert_eq!(
                b,
                block(&format!(
                    "cmp eax, [edx+4]\njl .done\n{op}\n.done:\nmov [edx-8], eax"
                ))
            );
        }
    }

    #[test]
    fn reject_other_entries_aliases_partial_registers_and_uncertain_effects() {
        for source in [
            UPDATE.replace("[edx-8]", "[edx+4]"),
            UPDATE.replace("[edx-8]", "[edx+2]"),
            UPDATE.replace("[edx-8]", "[edi-8]"),
            UPDATE.replace("sub [edx-8], eax", "sub [edx-8], al"),
            UPDATE.replace("jl .done", "jl .done\ncall helper"),
            UPDATE.replace("mov eax", "mov ax"),
            UPDATE.replace("[edx-8]", "[edi+eax*4]"),
            UPDATE.replace("jl .done", "jl .done\nmov al, 1"),
            format!("jb .done\n{UPDATE}"),
            format!("{UPDATE}\njmp .done"),
        ] {
            let mut b = block(&source);
            let original = b.clone();
            b.reuse_integer_values();
            assert_eq!(b, original, "{source}");
        }
        for policy in [Policy::Frozen, Policy::SizeOnly] {
            let mut b = block(UPDATE);
            b.policy = policy;
            let original = b.clone();
            b.reuse_integer_values();
            assert_eq!(b, original);
        }
    }
}
