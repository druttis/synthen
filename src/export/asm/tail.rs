use super::{AsmBlock, AsmNode, Operand, Policy};

fn ins(node: &AsmNode) -> Option<(&str, &[Operand])> {
    match node {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

// Only enter a choice through its selector. In particular a branch to
// the common exit from before MOVZX would miss the relocated ESI step.
fn closed_prefix(prefix: &[AsmNode]) -> bool {
    prefix.iter().all(|node| match node {
        AsmNode::Label(_) => true,
        AsmNode::Instruction { operands, .. } => operands.iter().all(|op| match op {
            Operand::Reference(label) if label.starts_with('.') => prefix
                .iter()
                .any(|n| matches!(n, AsmNode::Label(l) if l == label)),
            Operand::Expression(_) => false,
            _ => true,
        }),
        _ => false,
    })
}

// Allow internal forward branches inside an arm. No path may bypass
// the selector, cross to a different arm or return to an earlier one.
fn exits(mut body: &[AsmNode], end: &str) -> Option<Vec<usize>> {
    let len = body.len();
    let mut jumps = Vec::new();
    let mut next = None;
    while let Some((node, rest)) = body.split_first() {
        body = rest;
        if matches!(node,AsmNode::Label(l) if l.starts_with(".at")) {
            continue;
        }
        match ins(node)? {
            (
                "jb" | "jbe" | "ja" | "jae" | "je" | "jne" | "jz" | "jnz" | "jmp",
                [Operand::Reference(target)],
            ) if target.starts_with(".at")
                && body
                    .iter()
                    .take_while(|n| !matches!(n,AsmNode::Label(l) if l.starts_with(".choice_")))
                    .any(|n| matches!(n,AsmNode::Label(l) if l==target)) => {}
            ("dec", [Operand::Register(r)]) if r == "eax" && next.is_none() => {
                let (test, tail) = body.split_first()?;
                let ("jnz", [Operand::Reference(label)]) = ins(test)? else {
                    return None;
                };
                if !label.starts_with(".choice_") {
                    return None;
                }
                next = Some(label);
                body = tail;
            }
            ("jmp", [Operand::Reference(label)]) if label == end => {
                jumps.push(len - body.len() - 1);
                if let Some((AsmNode::Label(entry), tail)) = body.split_first()
                    && entry.starts_with(".choice_")
                {
                    if next.take()? != entry {
                        return None;
                    }
                    body = tail;
                }
            }
            (op, args)
                if op.starts_with('f')
                    && !op.starts_with("fcmov")
                    && args.iter().all(|arg| match arg {
                        Operand::Register(r) => r.starts_with("st"),
                        Operand::Memory(m) => !m.contains("esi") && !m.contains("esp"),
                        _ => false,
                    }) => {}
            _ => return None,
        }
    }
    (next.is_none() && !jumps.is_empty()).then_some(jumps)
}

impl AsmBlock {
    pub(crate) fn return_choices(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        // Never bypass a register restore or a shared continuation.
        let [before @ .., AsmNode::Label(end), step, ret] = self.nodes.as_slice() else {
            return;
        };
        let Some(("add", [Operand::Register(r), Operand::Immediate(n)])) = ins(step) else {
            return;
        };
        if !end.starts_with('.') || r != "esi" || *n <= 0 || !matches!(ins(ret), Some(("ret", [])))
        {
            return;
        }
        let Some(i) = before.iter().rposition(|node| {
            matches!(ins(node),
            Some(("movzx", [Operand::Register(dst), Operand::Memory(src)]))
            if dst == "eax" && src.starts_with("byte [esi"))
        }) else {
            return;
        };
        let tail = &before[i + 1..];
        if !matches!(tail.first().and_then(ins), Some(("dec", _))) || !closed_prefix(&before[..i]) {
            return;
        }
        let Some(jumps) = exits(tail, end) else {
            return;
        };
        let advance = if *n == 1 {
            AsmNode::inst("inc", ["esi".into()])
        } else {
            step.clone()
        };
        self.nodes.remove(self.nodes.len() - 2);
        for offset in jumps {
            self.nodes[i + 1 + offset] = AsmNode::inst("ret", []);
        }
        self.nodes.insert(i + 1, advance);
    }
}

// SPEC.md §102 – Frekvensordnade val i skriptnoder
#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::templates::emit;

    const ARMS: &str = "    movzx eax, byte [esi+0]\n    dec eax\n    jnz .choice_a\n    fld1\n    jmp .at33\n.choice_a:\n    dec eax\n    jnz .choice_b\n    fldz\n    jmp .at33\n.choice_b:\n    fld dword [edi+4]\n.at33:\n    add esi, 1\n    ret\n";

    #[test]
    fn advance_once_before_each_direct_return() {
        for (size, advance) in [(1, "inc esi"), (3, "add esi, 3")] {
            let mut b = AsmBlock::new(Policy::Full);
            emit(
                &mut b,
                &ARMS.replace("add esi, 1", &format!("add esi, {size}")),
            );
            b.return_choices();
            let mut expected = AsmBlock::new(Policy::Full);
            emit(
                &mut expected,
                &ARMS
                    .replace("    add esi, 1\n", "")
                    .replace("jmp .at33", "ret")
                    .replacen("    dec eax", &format!("    {advance}\n    dec eax"), 1),
            );
            assert_eq!(b, expected);
        }
    }

    #[test]
    fn preserve_registers_entries_and_shared_work() {
        for src in [
            format!("    jz .at33\n{ARMS}"),
            format!("    jmp .choice_a\n{ARMS}"),
            ARMS.replace("edi+4", "esi+4"),
            ARMS.replace("    ret", "    pop ebp\n    ret"),
            ARMS.replace(".at33:", ".at33:\n    fstp dword [edi]"),
            ARMS.replace(".choice_a", ".at15"),
            ARMS.replace("    fld1", "    push eax\n    fld1"),
        ] {
            let mut b = AsmBlock::new(Policy::Full);
            emit(&mut b, &src);
            let original = b.clone();
            b.return_choices();
            assert_eq!(b, original);
        }
        for policy in [Policy::Frozen, Policy::SizeOnly] {
            let mut b = AsmBlock::new(policy);
            emit(&mut b, ARMS);
            let original = b.clone();
            b.return_choices();
            assert_eq!(b, original);
        }
    }
}
