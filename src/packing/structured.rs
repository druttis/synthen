//! Only typed instructions from dynamic code blocks participate in size trials.
use super::{Options, check};
use crate::export::asm::{AsmNode, AsmPass, AsmProgram, Operand, Policy};
use std::{path::Path, sync::atomic::AtomicBool};

#[derive(Clone, Copy)]
enum Rewrite {
    Fallthrough,
    InlineReturn,
    ShareTail,
    ShortImmediate,
}

fn jump(node: &AsmNode) -> Option<&str> {
    if let AsmNode::Instruction { mnemonic, operands } = node
        && mnemonic == "jmp"
        && let [Operand::Reference(target)] = operands.as_slice()
    {
        Some(target)
    } else {
        None
    }
}

fn returns(node: &AsmNode) -> bool {
    matches!(node, AsmNode::Instruction { mnemonic, operands } if mnemonic == "ret" && operands.is_empty())
}

impl AsmPass for Rewrite {
    fn transform(&mut self, policy: Policy, nodes: &mut Vec<AsmNode>) {
        if policy != Policy::Full {
            return;
        }
        match self {
            Self::Fallthrough => {
                for i in (0..nodes.len().saturating_sub(1)).rev() {
                    if let AsmNode::Label(label) = &nodes[i + 1]
                        && jump(&nodes[i]) == Some(label.as_str())
                    {
                        nodes.remove(i);
                    }
                }
            }
            Self::InlineReturn => {
                let targets: Vec<_> = nodes
                    .windows(2)
                    .filter_map(|pair| {
                        if let AsmNode::Label(label) = &pair[0]
                            && returns(&pair[1])
                        {
                            Some(label.clone())
                        } else {
                            None
                        }
                    })
                    .collect();
                for node in nodes {
                    if jump(node).is_some_and(|target| targets.iter().any(|label| label == target))
                    {
                        *node = AsmNode::inst("ret", []);
                    }
                }
            }
            Self::ShareTail => {
                // Use an existing entry in this routine. Never introduce a
                // symbol or join two regions separated by a runtime block.
                let mut tails = Vec::new();
                for (i, node) in nodes.iter().enumerate() {
                    if let AsmNode::Label(label) = node
                        && label.starts_with('.')
                    {
                        let body = &nodes[i + 1..];
                        let len = body
                            .iter()
                            .take_while(|n| {
                                matches!(n, AsmNode::Instruction { .. })
                                    && !returns(n)
                                    && jump(n).is_none()
                            })
                            .count();
                        if len >= 2
                            && body
                                .get(len)
                                .is_some_and(|node| returns(node) || jump(node).is_some())
                        {
                            tails.push((i + 1, label.clone(), body[..=len].to_vec()));
                        }
                    }
                }
                for (i, label, body) in tails.iter().rev() {
                    if let Some(pos) = nodes[i + body.len()..]
                        .windows(body.len())
                        .position(|w| w == body)
                    {
                        let start = i + body.len() + pos;
                        // Retain the block's exit contract when the matched
                        // suffix reaches its physical end.
                        let end = start + body.len();
                        let keep = end == nodes.len() && returns(&nodes[end - 1]);
                        nodes.splice(
                            start..end - usize::from(keep),
                            [AsmNode::inst("jmp", [Operand::Reference(label.clone())])],
                        );
                        break;
                    }
                }
            }
            Self::ShortImmediate => {
                // MOV and PUSH/POP both leave flags unchanged. Avoid stack
                // pointer and byte/word destinations.
                for i in (0..nodes.len()).rev() {
                    if let AsmNode::Instruction { mnemonic, operands } = &nodes[i]
                        && mnemonic == "mov"
                        && let [
                            Operand::Register(reg),
                            Operand::Immediate(value @ -128..=127),
                        ] = operands.as_slice()
                        && matches!(
                            reg.as_str(),
                            "eax" | "ebx" | "ecx" | "edx" | "esi" | "edi" | "ebp"
                        )
                    {
                        let pair = [
                            AsmNode::inst("push", [Operand::Immediate(*value)]),
                            AsmNode::inst("pop", [Operand::Register(reg.clone())]),
                        ];
                        nodes.splice(i..=i, pair);
                    }
                }
            }
        }
    }
}

pub(super) fn prepare(
    programs: Vec<(String, AsmProgram)>,
    options: &Options,
    nasm: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<(String, String)>, String> {
    let mut trials = Vec::new();

    for (name, program) in &programs {
        check(cancel)?;
        if let Some(layout) = name
            .strip_prefix("precision-extended-")
            .or_else(|| name.strip_prefix("vm-loads-"))
            .or_else(|| name.strip_prefix("vm-plain-loads-"))
            .or_else(|| name.strip_prefix("vm-plain-"))
        {
            let Some((_, strict)) = programs
                .iter()
                .find(|(key, _)| key.strip_prefix("vm-") == Some(layout))
            else {
                continue;
            };
            if strict == program
                || strict
                    .verify_win32_cancellable(program, nasm, cancel)
                    .is_err()
            {
                continue;
            }
        }
        trials.push((name.clone(), program.render()));
        if name.starts_with("vm-") {
            let data = program.render_data_sections();
            trials.push((
                format!("{name}+data"),
                super::link::annotate(&data, "data", "INSTANT 4 0"),
            ));
        }
        let mut passes = vec![("fallthrough", Rewrite::Fallthrough)];
        if options.inline {
            passes.push(("inline-ret", Rewrite::InlineReturn));
        }
        if options.outline {
            passes.push(("share-tail", Rewrite::ShareTail));
        }
        if options.budget > 0 {
            passes.push(("short-immediate", Rewrite::ShortImmediate));
        }
        for (suffix, mut pass) in passes {
            check(cancel)?;
            let mut candidate = program.clone();
            // The original is always available when a displacement grows
            // or NASM cannot prove the physical contract for this layout.
            if let Ok(true) = candidate.apply_cancellable(&mut pass, nasm, cancel) {
                let key = format!("{name}-{suffix}");
                trials.push((key.clone(), candidate.render()));
                if name.starts_with("vm-") && !matches!(pass, Rewrite::ShortImmediate) {
                    trials.push((
                        format!("{key}+data"),
                        super::link::annotate(
                            &candidate.render_data_sections(),
                            "data",
                            "INSTANT 4 0",
                        ),
                    ));
                }
            }
        }
    }
    check(cancel)?;
    Ok(trials)
}

// SPEC.md §83.4 – Verifiering
#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::asm::AsmBlock;

    #[test]
    fn share_local_tails_preserves_the_final_return() {
        for last in [
            AsmNode::inst("ret", []),
            AsmNode::inst("jmp", [".done".into()]),
        ] {
            let mut block = AsmBlock::new(Policy::Full);
            for label in [".a", ".b"] {
                block.label(label);
                block.inst("fld1", []);
                block.inst("faddp", []);
                block.push(last.clone());
            }
            if jump(&last).is_some() {
                block.label(".done");
                block.inst("ret", []);
            }
            let mut program = AsmProgram::default();
            program.push(block);
            assert!(program.apply_for_test(&mut Rewrite::ShareTail).unwrap());
            assert!(program.render().contains(".b:\n    jmp .a\n"));
            assert!(program.render().ends_with("    ret\n"));
        }
    }

    #[test]
    fn only_script_jumps_are_eliminated() {
        let mut program = AsmProgram::default();
        for policy in [Policy::Frozen, Policy::Full] {
            let mut block = AsmBlock::new(policy);
            block.inst("jmp", [Operand::Reference(".next".into())]);
            block.label(".next");
            block.inst("ret", []);
            program.push(block);
        }
        let before = program.clone();
        assert!(program.apply_for_test(&mut Rewrite::Fallthrough).unwrap());
        assert_eq!(program.blocks()[0], before.blocks()[0]);
        assert_eq!(
            program.blocks()[1].nodes(),
            &before.blocks()[1].nodes()[1..]
        );
    }
}
