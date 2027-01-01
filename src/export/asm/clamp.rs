//! Reuse flags from a clamp when the following branch tests the same limit.
use super::{AsmBlock, AsmNode, Operand, Policy};

fn instruction(node: &AsmNode) -> Option<(&str, &[Operand])> {
    match node {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

// Walk back through the computation of the right operand. Stop at any
// possible entry point, store, or operation that can touch the left operand.
fn same_left(mut before: &[AsmNode], limit: &[AsmNode]) -> bool {
    let mut needed = 1;
    while let Some((node, rest)) = before.split_last() {
        let Some((op, args)) = instruction(node) else {
            return false;
        };
        match (op, args) {
            ("fld1" | "fldz", []) | ("fld" | "fild", [Operand::Memory(_)]) => needed -= 1,
            (
                "faddp" | "fsubp" | "fmulp" | "fdivp",
                [Operand::Register(a), Operand::Register(b)],
            ) if a == "st1" && b == "st0" => needed += 1,
            ("fabs" | "fchs", []) | ("fadd" | "fsub" | "fmul" | "fdiv", [Operand::Memory(_)]) => {}
            ("call", [Operand::Reference(name)]) if name == "vm_exp2" => {}
            _ => return false,
        }
        if needed == 0 {
            return rest.ends_with(limit);
        }
        before = rest;
    }
    false
}

fn folded(nodes: &[AsmNode], i: usize) -> Option<(usize, AsmNode, AsmNode)> {
    let (before, tail) = nodes.split_at(i);
    let [cmp, select, pop, store, load, rest @ ..] = tail else {
        return None;
    };
    if cmp != &AsmNode::inst("fucomi", ["st0".into(), "st1".into()])
        || pop != &AsmNode::inst("fstp", ["st1".into()])
    {
        return None;
    }
    let minimum = match instruction(select)? {
        (op, [Operand::Register(a), Operand::Register(b)])
            if a == "st0" && b == "st1" && matches!(op, "fcmovnb" | "fcmovbe") =>
        {
            op == "fcmovnb"
        }
        _ => return None,
    };
    let ("fst", [Operand::Memory(dest)]) = instruction(store)? else {
        return None;
    };
    if !dest.starts_with("dword [") {
        return None;
    }
    // Normalized parameters are read-only. Their base is preserved by
    // vm_exp2, and state stores cannot alias the parameter mirror.
    let width = match instruction(load)? {
        ("fldz" | "fld1", []) => 1,
        ("fld", [Operand::Memory(addr)])
            if ["dword [ebp+", "dword [ecx+"].iter().any(|prefix| {
                addr.strip_prefix(prefix)
                    .and_then(|s| s.strip_suffix(']'))
                    .is_some_and(|s| s.parse::<u32>().is_ok())
            }) =>
        {
            if !dest.starts_with("dword [edx") && !dest.starts_with("dword [edi") {
                return None;
            }
            1 + usize::from(rest.first() == Some(&AsmNode::inst("fabs", [])))
        }
        _ => return None,
    };
    if !same_left(before, &tail[4..4 + width]) {
        return None;
    }
    let [compare, discard, branch, ..] = &tail[4 + width..] else {
        return None;
    };
    if compare != &AsmNode::inst("fucomip", ["st0".into(), "st1".into()])
        || discard != &AsmNode::inst("fstp", ["st0".into()])
    {
        return None;
    }
    let (op, [Operand::Reference(label)]) = instruction(branch)? else {
        return None;
    };
    // ST0 was the unclamped value. min(limit,x) >= limit fails below
    // the limit (or unordered). max(limit,x) <= limit fails above it.
    let (jump, extra) = if minimum {
        if op != "jp" || tail.get(7 + width) != Some(&AsmNode::inst("ja", [label.as_str().into()]))
        {
            return None;
        }
        ("jb", 1)
    } else {
        if op != "jb" {
            return None;
        }
        ("ja", 0)
    };
    Some((
        7 + width + extra,
        AsmNode::inst("fstp", [dest.as_str().into()]),
        AsmNode::inst(jump, [label.as_str().into()]),
    ))
}

// Match after local forwarding and constant selection. A varying column
// cannot become FLDZ/FLD1, and any interior label breaks the pattern.
fn frame_test(tail: &[AsmNode]) -> Option<(AsmNode, AsmNode)> {
    let [a, b, compare, pop, parity, jump, ..] = tail else {
        return None;
    };
    let (flag, constant) = if matches!(instruction(a), Some(("fild", _))) {
        (a, b)
    } else {
        (b, a)
    };
    let ("fild", [Operand::Memory(addr)]) = instruction(flag)? else {
        return None;
    };
    let frame = match addr.as_str() {
        "dword [frame_gate]" => "byte [frame_gate]",
        "dword [frame_trigger]" => "byte [frame_trigger]",
        _ => return None,
    };
    let value = match instruction(constant)? {
        ("fldz", []) => 0,
        ("fld1", []) => 1,
        _ => return None,
    };
    if compare != &AsmNode::inst("fucomip", ["st0".into(), "st1".into()])
        || pop != &AsmNode::inst("fstp", ["st0".into()])
    {
        return None;
    }
    let ("jp", [Operand::Reference(unordered)]) = instruction(parity)? else {
        return None;
    };
    let (branch, [Operand::Reference(target)]) = instruction(jump)? else {
        return None;
    };
    // EQ branches to the false arm on parity. NE skips JE on parity.
    if !((branch == "jne" && unordered == target)
        || (branch == "je" && tail.get(6) == Some(&AsmNode::Label(unordered.clone()))))
    {
        return None;
    }
    Some((
        AsmNode::inst("cmp", [frame.into(), Operand::Immediate(value)]),
        jump.clone(),
    ))
}

impl AsmBlock {
    pub(crate) fn compact_conditions(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        for i in (0..self.nodes.len()).rev() {
            if matches!(
                instruction(&self.nodes[i]),
                Some(("fild" | "fldz" | "fld1", _))
            ) && let Some((cmp, jump)) = frame_test(&self.nodes[i..])
            {
                self.nodes.splice(i..i + 6, [cmp, jump]);
                continue;
            }
            if matches!(instruction(&self.nodes[i]), Some(("fucomi", _)))
                && let Some((end, store, jump)) = folded(&self.nodes, i)
            {
                self.nodes.splice(i + 3..i + end, [store, jump]);
            }
        }
    }
}

// SPEC.md §95 – Kompakta villkor och FCMOV
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_flags_use_direct_comparisons_only_for_uninterrupted_constants() {
        for (frame, literal, value) in [("frame_gate", "fldz", 0), ("frame_trigger", "fld1", 1)] {
            for eq in [true, false] {
                let mut b = AsmBlock::new(Policy::Full);
                b.inst("fild", [format!("dword [{frame}]").into()]);
                b.inst(literal, []);
                if !eq {
                    b.nodes.swap(0, 1);
                }
                b.inst("fucomip", ["st0".into(), "st1".into()]);
                b.inst("fstp", ["st0".into()]);
                b.inst("jp", [if eq { ".skip" } else { ".unordered" }.into()]);
                b.inst(if eq { "jne" } else { "je" }, [".skip".into()]);
                if !eq {
                    b.label(".unordered");
                }
                let mut indirect = b.clone();
                indirect.nodes[usize::from(eq)] = AsmNode::inst("fld", ["dword [esi]".into()]);
                let mut entry = b.clone();
                entry.nodes.insert(2, AsmNode::Label(".join".into()));
                let mut frozen = b.clone();
                frozen.policy = Policy::Frozen;
                for mut blocked in [indirect, entry, frozen] {
                    let old = blocked.clone();
                    blocked.compact_conditions();
                    assert_eq!(blocked, old);
                }
                b.compact_conditions();
                assert_eq!(
                    b.nodes[0],
                    AsmNode::inst(
                        "cmp",
                        [format!("byte [{frame}]").into(), Operand::Immediate(value)]
                    )
                );
                assert_eq!(
                    b.nodes[1],
                    AsmNode::inst(if eq { "jne" } else { "je" }, [".skip".into()])
                );
            }
        }
    }

    fn block(minimum: bool) -> AsmBlock {
        let mut b = AsmBlock::new(Policy::Full);
        let limit = if minimum { "fld1" } else { "fldz" };
        b.inst(limit, []);
        b.inst("fld", ["dword [edx]".into()]);
        b.inst("fld", ["dword [ebp+4]".into()]);
        b.inst("call", ["vm_exp2".into()]);
        b.inst("fsubp", ["st1".into(), "st0".into()]);
        b.inst("fucomi", ["st0".into(), "st1".into()]);
        b.inst(
            if minimum { "fcmovnb" } else { "fcmovbe" },
            ["st0".into(), "st1".into()],
        );
        b.inst("fstp", ["st1".into()]);
        b.inst("fst", ["dword [edx]".into()]);
        b.inst(limit, []);
        b.inst("fucomip", ["st0".into(), "st1".into()]);
        b.inst("fstp", ["st0".into()]);
        if minimum {
            b.inst("jp", [".skip".into()]);
        }
        b.inst(if minimum { "ja" } else { "jb" }, [".skip".into()]);
        b
    }
    #[test]
    fn clamp_branch_consumes_the_result_once() {
        for min in [false, true] {
            let mut b = block(min);
            b.compact_conditions();
            assert_eq!(b.nodes.len(), 10);
            assert_eq!(b.nodes[8], AsmNode::inst("fstp", ["dword [edx]".into()]));
            assert_eq!(
                b.nodes[9],
                AsmNode::inst(if min { "jb" } else { "ja" }, [".skip".into()])
            );
        }
    }
    // SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
    #[test]
    fn indexed_pointer_is_not_a_constant_parameter() {
        let mut b = block(false);
        for i in [9, 0] {
            b.nodes[i] = AsmNode::inst("fld", ["dword [ebp+eax*4+4]".into()]);
        }
        let original = b.clone();
        b.compact_conditions();
        assert_eq!(b, original);
    }

    #[test]
    fn normalized_limit_requires_the_same_mirror_offset() {
        let mut b = block(false);
        for i in [9, 0] {
            b.nodes.splice(
                i..i + 1,
                [
                    AsmNode::inst("fld", ["dword [ebp+20]".into()]),
                    AsmNode::inst("fabs", []),
                ],
            );
        }
        let mut other = b.clone();
        other.nodes[0] = AsmNode::inst("fld", ["dword [ebp+24]".into()]);
        let original = other.clone();
        other.compact_conditions();
        assert_eq!(other, original);
        b.compact_conditions();
        assert_eq!(b.nodes.last(), Some(&AsmNode::inst("ja", [".skip".into()])));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn crossing_or_reaching_a_limit_changes_stage() {
        use std::fmt::Write;
        let mut source = String::from(
            "bits 32\n%define SONG_SAMPLES 6\nsection .text\n_synthen_render:\n    mov edx, [esp+4]\n    sub esp, 108\n    fnsave [esp]\n",
        );
        let mut expected = Vec::new();
        for min in [false, true] {
            let mut b = block(min);
            b.nodes.drain(2..5); // The input sample itself is the right operand.
            b.compact_conditions();
            let mut program = crate::export::asm::AsmProgram::default();
            program.push(b);
            let limit = if min { 1f32 } else { 0. };
            for x in [limit - 0.25, limit, limit + 0.25] {
                writeln!(
                    source,
                    "case_{}:\n    mov dword [edx], 0x{:08x}\n    mov dword [edx+4], 0",
                    expected.len(),
                    x.to_bits()
                )
                .unwrap();
                source.push_str(&program.render());
                source.push_str("    mov dword [edx+4], 0x3f800000\n.skip:\n    add edx, 8\n");
                let hit = if min { x >= limit } else { x <= limit };
                expected.push([if hit { limit } else { x }, if hit { 1. } else { 0. }]);
            }
        }
        source.push_str("    frstor [esp]\n    add esp, 108\n    ret\n");
        assert_eq!(crate::export::win32::render(&source), expected);
    }

    #[test]
    fn changed_limit_or_control_flow_blocks_reuse() {
        for (i, node) in [
            (0, AsmNode::inst("fldz", [])),
            (2, AsmNode::Label(".join".into())),
            (12, AsmNode::inst("jp", [".other".into()])),
        ] {
            let mut b = block(true);
            b.nodes[i] = node;
            let old = b.clone();
            b.compact_conditions();
            assert_eq!(b, old);
        }
    }
}
