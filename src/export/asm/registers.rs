//! Local EAX allocation after register bases and actual x87 operands are known.
use super::{AsmBlock, AsmNode, Operand, Policy};

fn ins(n: &AsmNode) -> Option<(&str, &[Operand])> {
    match n {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

pub(super) fn slot(mem: &str) -> bool {
    ["[edx", "[edi"].into_iter().any(|base| {
        mem.strip_prefix(base)
            .and_then(|s| s.strip_suffix(']'))
            .is_some_and(|s| {
                s.is_empty() || (s.starts_with(['+', '-']) && s.parse::<i32>().is_ok())
            })
    })
}

fn local<'a>(n: &'a AsmNode, op: &str) -> Option<&'a str> {
    let (name, [Operand::Memory(mem)]) = ins(n)? else {
        return None;
    };
    let address = mem.strip_prefix("dword ")?;
    (name == op && slot(address)).then_some(address)
}

fn array(mem: &str) -> bool {
    mem.strip_prefix("dword [edi+eax*4+")
        .or_else(|| mem.strip_prefix("dword [ebp+eax*4+"))
        .and_then(|s| s.strip_suffix(']'))
        .is_some_and(|n| n.parse::<u32>().is_ok())
}

fn eax_load(n: &AsmNode) -> Option<&str> {
    let ("mov", [Operand::Register(r), Operand::Memory(mem)]) = ins(n)? else {
        return None;
    };
    (r == "eax" && slot(mem)).then_some(mem)
}

// Count only values above the saved index. Any unrecognised stack access,
// register write, join, branch or side effect terminates the live range.
fn index(nodes: &[AsmNode]) -> Option<(usize, usize, usize, Vec<AsmNode>)> {
    let lhs = local(nodes.first()?, "fild")?;
    let sum = if let [_, b, c, d, e, ..] = nodes
        && let Some(rhs) = local(b, "fild")
        && *c == AsmNode::inst("faddp", ["st1".into(), "st0".into()])
        && *d == AsmNode::inst("fistp", ["qword [ebx]".into()])
        && *e == AsmNode::inst("fild", ["dword [ebx]".into()])
    {
        Some(rhs)
    } else {
        None
    };
    let prefix = if sum.is_some() { 5 } else { 1 };
    let mut depth = 0usize;
    let mut held = None;
    let mut stepped = false;
    for (i, n) in nodes.iter().enumerate().skip(prefix) {
        match ins(n)? {
            ("fxch", [Operand::Register(r)]) if r == "st1" && depth == 1 => {
                let [_, save, load, after, ..] = &nodes[i..] else {
                    return None;
                };
                if *save != AsmNode::inst("fistp", ["dword [ebx]".into()])
                    || *load != AsmNode::inst("mov", ["eax".into(), "[ebx]".into()])
                {
                    return None;
                }
                if let Some(rhs) = sum {
                    // Delay the two pure reads until the value is complete.
                    // A pointer store no longer adds the word cursor. Check
                    // that nothing can observe the flags set by the index sum.
                    let direct = matches!(ins(after)?, ("fstp" | "fistp", [Operand::Memory(m)])
                        if m.starts_with("dword [ebp+") && array(m))
                        && super::integer::flags_dead(&nodes[i + 4..], true);
                    if !matches!(ins(after)?,("cmp",[Operand::Register(r),Operand::Immediate(_)]) if r=="eax")
                        && *after != AsmNode::inst("add", ["eax".into(), "ebp".into()])
                        && !direct
                    {
                        return None;
                    }
                    return Some((
                        prefix,
                        i,
                        3,
                        vec![
                            AsmNode::inst("mov", ["eax".into(), lhs.into()]),
                            AsmNode::inst("add", ["eax".into(), rhs.into()]),
                        ],
                    ));
                }
                if held != Some(lhs) {
                    return None;
                }
                let tail = if stepped { 4 } else { 3 };
                if stepped && *after != AsmNode::inst("add", ["eax".into(), "ebp".into()]) {
                    return None;
                }
                if !matches!(ins(nodes.get(i+tail)?)?,("fstp"|"fistp",[Operand::Memory(m)]) if array(m))
                {
                    return None;
                }
                return Some((prefix, i, tail, vec![]));
            }
            ("mov", _) => {
                held = Some(eax_load(n)?);
                stepped = false;
            }
            ("add", [Operand::Register(a), Operand::Register(b)])
                if a == "eax" && b == "ebp" && held.is_some() && !stepped =>
            {
                stepped = true
            }
            ("fld1" | "fldz", []) => depth += 1,
            ("fld" | "fild", [Operand::Memory(m)]) if !m.ends_with("[ebx]") => depth += 1,
            ("fabs" | "fchs" | "fsin" | "frndint", []) if depth > 0 => {}
            ("fmul" | "fadd" | "fsub" | "fdiv", [Operand::Memory(m)])
                if depth > 0 && !m.ends_with("[ebx]") => {}
            ("fmul" | "fadd", [Operand::Register(a), Operand::Register(b)])
                if depth > 0 && a == "st0" && b == "st0" => {}
            (
                "fmulp" | "faddp" | "fsubp" | "fdivp",
                [Operand::Register(a), Operand::Register(b)],
            ) if depth >= 2 && a == "st1" && b == "st0" => depth -= 1,
            _ => return None,
        }
    }
    None
}

impl AsmBlock {
    pub(super) fn reuse_registers(&mut self, native_copies: bool) {
        if self.policy != Policy::Full {
            return;
        }
        let mut i = 0;
        while i < self.nodes.len() {
            let tail = &self.nodes[i..];
            if let [a, b, ..] = tail
                && let Some(("mov", [Operand::Memory(dst), Operand::Register(r)])) = ins(a)
                && r == "eax"
                && eax_load(b) == Some(dst.as_str())
            {
                self.nodes.remove(i + 1);
                continue;
            }
            if native_copies
                && let [a, b, c, ..] = tail
                && let Some(("fild", [Operand::Memory(src)])) = ins(a)
                && array(src)
                && let Some(address) = src.strip_prefix("dword ")
                && let Some(dst) = local(b, "fistp")
                && eax_load(c) == Some(dst)
            {
                let replacement = [
                    AsmNode::inst("mov", ["eax".into(), address.into()]),
                    AsmNode::inst("mov", [dst.into(), "eax".into()]),
                ];
                self.nodes.splice(i..i + 3, replacement);
            } else if let Some((prefix, at, len, replacement)) = index(tail) {
                self.nodes.splice(i + at..i + at + len, replacement);
                self.nodes.drain(i..i + prefix);
                continue;
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn update(policy: Policy) -> AsmBlock {
        let mut b = AsmBlock::new(policy);
        b.inst("fild", ["dword [edx+0]".into()]);
        b.inst("mov", ["eax".into(), "[edx+0]".into()]);
        b.inst("add", ["eax".into(), "ebp".into()]);
        b.inst("fld", ["dword [edi+eax*4+16]".into()]);
        b.inst("fxch", ["st1".into()]);
        b.inst("fistp", ["dword [ebx]".into()]);
        b.inst("mov", ["eax".into(), "[ebx]".into()]);
        b.inst("add", ["eax".into(), "ebp".into()]);
        b.inst("fstp", ["dword [edi+eax*4+16]".into()]);
        b
    }
    fn unchanged(mut block: AsmBlock) {
        let old = block.clone();
        block.reuse_registers(true);
        assert_eq!(block, old);
    }

    // SPEC.md §105 – Registeråteranvändning för heltal och index
    #[test]
    fn array_integer_copy_keeps_the_write_and_respects_the_probe() {
        let mut b = AsmBlock::new(Policy::Full);
        b.inst("fild", ["dword [edi+eax*4+32]".into()]);
        b.inst("fistp", ["dword [edx-4]".into()]);
        b.inst("mov", ["eax".into(), "[edx-4]".into()]);
        let mut probe = b.clone();
        probe.reuse_registers(false);
        assert_eq!(b, probe);
        let mut different = b.clone();
        different.nodes[2] = AsmNode::inst("mov", ["eax".into(), "[edx+4]".into()]);
        unchanged(different);
        b.reuse_registers(true);
        assert_eq!(
            b.nodes,
            [
                AsmNode::inst("mov", ["eax".into(), "[edi+eax*4+32]".into()]),
                AsmNode::inst("mov", ["[edx-4]".into(), "eax".into()]),
            ]
        );
    }

    // SPEC.md §105 – Registeråteranvändning för heltal och index
    #[test]
    fn stepped_index_needs_an_uninterrupted_live_range() {
        let mut b = update(Policy::Full);
        let expected = [1, 2, 3, 8].map(|i| b.nodes[i].clone());
        b.reuse_registers(true);
        assert_eq!(b.nodes, expected);
        unchanged(update(Policy::Frozen));
        unchanged(update(Policy::SizeOnly));
        for barrier in [
            AsmNode::inst("mov", ["al".into(), "1".into()]),
            AsmNode::inst("mov", ["ah".into(), "0".into()]),
            AsmNode::inst("mov", ["ax".into(), "bx".into()]),
            AsmNode::inst("mov", ["eax".into(), "[edx+4]".into()]),
            AsmNode::inst("mov", ["[edi+4]".into(), "ecx".into()]),
            AsmNode::inst("call", ["helper".into()]),
            AsmNode::inst("fld", ["st1".into()]),
            AsmNode::Label(".join".into()),
        ] {
            let mut b = update(Policy::Full);
            b.nodes.insert(4, barrier);
            unchanged(b);
        }
        let mut b = update(Policy::Full);
        b.nodes.remove(7);
        unchanged(b);
    }

    // SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
    #[test]
    fn direct_sum_needs_dead_flags_even_after_an_increment() {
        let mut b = AsmBlock::new(Policy::Full);
        crate::export::templates::emit(
            &mut b,
            "    fild dword [edx-8]
    fild dword [edx+4]
    faddp st1, st0
    fistp qword [ebx]
    fild dword [ebx]
    fld1
    fxch st1
    fistp dword [ebx]
    mov eax, [ebx]
    fstp dword [ebp+eax*4+128]
    inc ecx",
        );
        let mut live = b.clone();
        live.inst("jb", [".carry".into()]);
        live.inst("cmp", ["eax".into(), "1".into()]);
        unchanged(live);
        b.inst("cmp", ["eax".into(), "1".into()]);
        b.reuse_registers(true);
        assert_eq!(b.nodes.len(), 6);
        assert_eq!(
            b.nodes[2],
            AsmNode::inst("add", ["eax".into(), "[edx+4]".into()])
        );
    }

    // SPEC.md §105 – Registeråteranvändning för heltal och index
    #[test]
    fn summed_index_retains_compare_and_branch() {
        let mut b = AsmBlock::new(Policy::Full);
        b.inst("fild", ["dword [edx-8]".into()]);
        b.inst("fild", ["dword [edx+4]".into()]);
        b.inst("faddp", ["st1".into(), "st0".into()]);
        b.inst("fistp", ["qword [ebx]".into()]);
        b.inst("fild", ["dword [ebx]".into()]);
        b.inst("fld1", []);
        b.inst("fxch", ["st1".into()]);
        b.inst("fistp", ["dword [ebx]".into()]);
        b.inst("mov", ["eax".into(), "[ebx]".into()]);
        b.inst("cmp", ["eax".into(), "8".into()]);
        b.inst("jae", [".miss".into()]);
        let mut flags = b.clone();
        flags.nodes.remove(9);
        unchanged(flags);
        let mut alias = b.clone();
        alias
            .nodes
            .insert(6, AsmNode::inst("fst", ["dword [edx-8]".into()]));
        unchanged(alias);
        let mut expected = AsmBlock::new(Policy::Full);
        expected.inst("fld1", []);
        expected.inst("mov", ["eax".into(), "[edx-8]".into()]);
        expected.inst("add", ["eax".into(), "[edx+4]".into()]);
        expected.extend(b.nodes[9..].iter().cloned());
        b.reuse_registers(true);
        assert_eq!(b, expected);
    }
}
