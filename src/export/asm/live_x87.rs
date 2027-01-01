//! Reuse an Extended result without consuming another signal register.
use super::{AsmBlock, AsmNode, Operand, Policy};

fn dword<'a>(node: &'a AsmNode, op: &str) -> Option<&'a str> {
    let AsmNode::Instruction { mnemonic, operands } = node else {
        return None;
    };
    let [Operand::Memory(mem)] = operands.as_slice() else {
        return None;
    };
    (mnemonic == op && mem.starts_with("dword [")).then_some(mem)
}

// ST0 holds the right operand. For a noncommutative operation use
// memory - ST0 or memory / ST0, never ST0 - memory or ST0 / memory.
fn reverse(op: &str) -> Option<&'static str> {
    Some(match op {
        "fadd" => "fadd",
        "fmul" => "fmul",
        "fsub" => "fsubr",
        "fdiv" => "fdivr",
        "fsubr" => "fsub",
        "fdivr" => "fdiv",
        _ => return None,
    })
}

fn exchanged(nodes: &[AsmNode]) -> Option<AsmNode> {
    let [load, swap, AsmNode::Instruction { mnemonic, operands }, ..] = nodes else {
        return None;
    };
    let mem = dword(load, "fld")?;
    if swap != &AsmNode::inst("fxch", ["st1".into()])
        || !matches!(operands.as_slice(), [Operand::Register(a), Operand::Register(b)] if a=="st1" && b=="st0")
    {
        return None;
    }
    let op = reverse(mnemonic.strip_suffix('p')?)?;
    Some(AsmNode::inst(op, [mem.into()]))
}

fn step(n: &AsmNode) -> bool {
    let AsmNode::Instruction { mnemonic, operands } = n else {
        return false;
    };
    match (mnemonic.as_str(), operands.as_slice()) {
        ("fabs" | "fchs", []) => true,
        ("fmul" | "fadd", [Operand::Register(a), Operand::Register(b)]) => a == "st0" && b == "st0",
        (op, [Operand::Memory(mem)]) => reverse(op).is_some() && mem.starts_with("dword ["),
        _ => false,
    }
}

// Recognize the stepped array address emitted by array_from_eax. EBP
// indexes the separate array area after the scalar slots (stride::Plan).
// Only floating arithmetic can intervene. With word offsets the repeated
// ADD would set the same flags. With a byte pointer, EAX is the unchanged
// element index and the memory operand must use EBP directly.
fn array_result(nodes: &[AsmNode]) -> Option<(usize, usize, usize, usize)> {
    let [index, base, ..] = nodes else {
        return None;
    };
    let AsmNode::Instruction { mnemonic, operands } = index else {
        return None;
    };
    if mnemonic != "mov"
        || !matches!(operands.as_slice(), [Operand::Register(r), Operand::Memory(m)]
            if r=="eax" && super::registers::slot(m))
    {
        return None;
    }
    let (width, prefix) = if base == &AsmNode::inst("add", ["eax".into(), "ebp".into()]) {
        (2, "dword [edi+eax*4+")
    } else {
        (1, "dword [ebp+eax*4+")
    };
    let mut store = width;
    while let Some(n) = nodes.get(store) {
        if step(n)
            || dword(n, "fld").is_some()
            || matches!(n, AsmNode::Instruction { mnemonic, operands }
                if matches!(mnemonic.as_str(), "faddp" | "fmulp" | "fsubp" | "fdivp")
                && matches!(operands.as_slice(), [Operand::Register(a),Operand::Register(b)] if a=="st1" && b=="st0"))
        {
            store += 1;
        } else {
            break;
        }
    }
    let mem = dword(nodes.get(store)?, "fstp")?;
    mem.strip_prefix(prefix)?
        .strip_suffix(']')?
        .parse::<u32>()
        .ok()?;
    // Both independent expressions use exactly one register each. Doing
    // the second one first never exceeds their original peak of two.
    dword(nodes.get(store + 1)?, "fld")?;
    let mut reload = store + 2;
    while step(nodes.get(reload)?) {
        reload += 1;
    }
    if nodes.get(reload..reload + width)? != &nodes[..width]
        || dword(nodes.get(reload + width)?, "fld")? != mem
    {
        return None;
    }
    let removed = width + 1;
    let mut merge = reload + removed;
    while step(nodes.get(merge)?) {
        merge += 1;
    }
    let AsmNode::Instruction { mnemonic, operands } = nodes.get(merge)? else {
        return None;
    };
    if !matches!(mnemonic.as_str(), "faddp" | "fmulp")
        || !matches!(operands.as_slice(), [Operand::Register(a),Operand::Register(b)] if a=="st1" && b=="st0")
    {
        return None;
    }
    Some((store, reload, merge, removed))
}

impl AsmBlock {
    pub(super) fn forward_array_results(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        for i in (0..self.nodes.len()).rev() {
            if let Some((store, reload, merge, removed)) = array_result(&self.nodes[i..]) {
                let AsmNode::Instruction { mnemonic, .. } = &mut self.nodes[i + store] else {
                    unreachable!()
                };
                *mnemonic = "fst".into();
                self.nodes.drain(i + reload..i + reload + removed);
                self.nodes[i + store + 1..i + merge - removed]
                    .rotate_right(merge - reload - removed);
            }
        }
    }

    pub(super) fn forward_x87(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        let mut i = 0;
        while i + 2 < self.nodes.len() {
            if let Some(op) = exchanged(&self.nodes[i..]) {
                self.nodes.splice(i..i + 3, [op]);
                i = i.saturating_sub(2);
                continue;
            }
            // Store the visible f32 as before. Use the live result for
            // the following expression instead of reading it back. The
            // other memory read still follows the store, even on alias.
            if let [save, load, use_value, ..] = &self.nodes[i..]
                && let Some(dst) = dword(save, "fstp")
                && let Some(src) = dword(load, "fld")
                && let AsmNode::Instruction { mnemonic, .. } = use_value
                && dword(use_value, mnemonic) == Some(dst)
                && let Some(op) = reverse(mnemonic)
            {
                let replace = [
                    AsmNode::inst("fst", [dst.into()]),
                    AsmNode::inst(op, [src.into()]),
                ];
                self.nodes.splice(i..i + 3, replace);
            }
            i += 1;
        }
    }
}

// SPEC.md §124 – Längre registerlivslängder i skriptad DSP
#[cfg(test)]
mod tests {
    use super::*;

    fn block(s: &str) -> AsmBlock {
        let mut b = AsmBlock::new(Policy::Full);
        for line in s.lines() {
            if let Some(label) = line.strip_suffix(':') {
                b.label(label);
            } else {
                crate::export::templates::emit(&mut b, &format!("    {line}\n"));
            }
        }
        b
    }

    #[test]
    fn memory_operands_preserve_order_and_visible_stores() {
        for (op, direct) in [
            ("fadd", "fadd"),
            ("fmul", "fmul"),
            ("fsub", "fsubr"),
            ("fdiv", "fdivr"),
        ] {
            let mut pure = block(&format!(
                "fld dword [edi+8]\nfld dword [ecx+4]\nfabs\n{op}p st1, st0"
            ));
            pure.fold_loads(false);
            assert_eq!(
                pure,
                block(&format!("fld dword [ecx+4]\nfabs\n{direct} dword [edi+8]"))
            );

            let mut swap = block(&format!("fld dword [edi+8]\nfxch st1\n{op}p st1, st0"));
            swap.forward_x87();
            assert_eq!(swap, block(&format!("{direct} dword [edi+8]")));

            let mut store = block(&format!(
                "fstp dword [edx+4]\nfld dword [edi+8]\n{op} dword [edx+4]"
            ));
            store.forward_x87();
            assert_eq!(
                store,
                block(&format!("fst dword [edx+4]\n{direct} dword [edi+8]"))
            );
        }
    }

    const ARRAY: &str = "mov eax, [edx+4]
add eax, ebp
fld dword [ecx+12]
fstp dword [edi+eax*4+8]
fld dword [ecx+4]
fmul st0, st0
mov eax, [edx+4]
add eax, ebp
fld dword [edi+eax*4+8]
fmul dword [ecx+8]
fchs
faddp st1, st0";

    #[test]
    fn stepped_store_stays_live_with_six_incoming_signals() {
        let prefix = "fld1\n".repeat(6);
        let mut b = block(&(prefix.clone() + ARRAY));
        b.forward_array_results();
        assert_eq!(
            b,
            block(
                &(prefix
                    + "mov eax, [edx+4]
add eax, ebp
fld dword [ecx+12]
fst dword [edi+eax*4+8]
fmul dword [ecx+8]
fchs
fld dword [ecx+4]
fmul st0, st0
faddp st1, st0")
            )
        );
    }

    // SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
    #[test]
    fn direct_pointer_keeps_the_stored_value_only_with_the_same_address() {
        let direct = ARRAY
            .replace("add eax, ebp\n", "")
            .replace("edi+eax", "ebp+eax");
        let mut b = block(&direct);
        b.forward_array_results();
        assert_eq!(
            b,
            block(
                "mov eax, [edx+4]
fld dword [ecx+12]
fst dword [ebp+eax*4+8]
fmul dword [ecx+8]
fchs
fld dword [ecx+4]
fmul st0, st0
faddp st1, st0"
            )
        );
        for source in [
            direct.replacen("ebp+eax", "edi+eax", 1),
            direct.replacen("eax*4+8", "eax*4+4", 1),
            direct.replace("fmul st0, st0", "mov ebp, edi"),
            direct.replace("ebp+eax", "edi+eax"),
        ] {
            let mut b = block(&source);
            b.forward_array_results();
            assert_eq!(b, block(&source));
        }
    }

    #[test]
    fn address_stack_and_control_hazards_block_reuse() {
        for source in [
            ARRAY.replacen("[edx+4]", "[edx+8]", 1),
            ARRAY.replacen("eax*4+8", "eax*4+4", 1),
            ARRAY.replace("fmul st0, st0", "mov al, 1"),
            ARRAY.replace("fmul st0, st0", "mov ebp, edx"),
            ARRAY.replace("fmul st0, st0", "fst dword [edx+4]"),
            ARRAY.replace("fmul st0, st0", "call helper"),
            ARRAY.replace("fmul st0, st0", "fucomi st0, st1"),
            ARRAY.replace("fmul st0, st0", ".entry:"),
            ARRAY.replace("fmul st0, st0", "fld1"),
            ARRAY.replace("faddp", "fsubp"),
            ARRAY.replace("fchs", "fxch st1"),
        ] {
            let mut b = block(&source);
            let before = b.clone();
            b.forward_array_results();
            assert_eq!(b, before, "{source}");
        }
        for barrier in [
            "call helper",
            ".entry:",
            "fst dword [edi+4]",
            "mov edi, ebp",
            "fxch st1",
        ] {
            let mut b = block(&format!(
                "fld dword [edi+4]\nfld1\n{barrier}\nfaddp st1, st0"
            ));
            let before = b.clone();
            b.fold_loads(false);
            b.forward_x87();
            assert_eq!(b, before);
        }
        for policy in [Policy::Frozen, Policy::SizeOnly] {
            let mut b = block(&format!(
                "{ARRAY}\nfld dword [edx]\nfld1\nfmulp st1, st0\nfld dword [edi]\nfxch st1\nfaddp st1, st0"
            ));
            b.policy = policy;
            let before = b.clone();
            b.fold_loads(false);
            b.forward_x87();
            b.forward_array_results();
            assert_eq!(b, before);
        }
    }
}
