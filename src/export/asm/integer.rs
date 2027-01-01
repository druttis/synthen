//! Short forms for exact zero stores and guarded integer steps.
use super::{AsmBlock, AsmNode, Operand, Policy};

fn ins(node: &AsmNode) -> Option<(&str, &[Operand])> {
    match node {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

fn slot(mem: &str) -> Option<i32> {
    let offset = mem.strip_prefix("dword [edx")?.strip_suffix(']')?;
    if offset.is_empty() {
        Some(0)
    } else if offset.starts_with(['+', '-']) {
        offset.parse().ok()
    } else {
        None
    }
}

// Follow only fallthrough and forward local jumps. Never cross an
// instruction that might read flags before they are overwritten.
pub(super) fn flags_dead(mut tail: &[AsmNode], pointer_sum: bool) -> bool {
    while let Some((node, rest)) = tail.split_first() {
        tail = rest;
        if matches!(node, AsmNode::Label(_)) {
            continue;
        }
        match ins(node) {
            Some(("cmp" | "test" | "add" | "sub" | "and" | "or" | "xor" | "ret", _)) => {
                return true;
            }
            // INC and DEC preserve carry. Continue until a full overwrite
            // instead of treating either as the end of the live range.
            Some(("inc" | "dec" | "push", _)) if pointer_sum => {}
            Some(("jmp", [Operand::Reference(label)])) if label.starts_with('.') => {
                let Some(i) = rest
                    .iter()
                    .position(|n| matches!(n, AsmNode::Label(l) if l == label))
                else {
                    return false;
                };
                tail = &rest[i + 1..];
            }
            Some((
                "fld" | "fldz" | "fld1" | "fild" | "fst" | "fstp" | "fabs" | "fmul" | "fmulp"
                | "fadd" | "faddp" | "mov" | "pop",
                _,
            )) => {}
            _ => return false,
        }
    }
    false
}

fn step(before: &[AsmNode], tail: &[AsmNode]) -> Option<AsmNode> {
    let [load, store, rest @ ..] = tail else {
        return None;
    };
    let value = match ins(load)? {
        ("fldz", []) => 0i64,
        ("fld1", []) => 1,
        _ => return None,
    };
    let ("fistp", [Operand::Memory(mem)]) = ins(store)? else {
        return None;
    };
    let dst = slot(mem)?;
    // On the fallthrough of CMP/JNE the slot is known. Every intervening
    // label, unproved write or possible change of EDX invalidates the proof.
    for (i, node) in before.iter().enumerate().rev() {
        match ins(node)? {
            ("jne" | "jnz", [Operand::Reference(_)]) => {
                let ("cmp", [Operand::Memory(src), Operand::Immediate(old)]) =
                    ins(before.get(i.checked_sub(1)?)?)?
                else {
                    return None;
                };
                if slot(src)? != dst || !flags_dead(rest, false) {
                    return None;
                }
                let op = match value.checked_sub(*old)? {
                    1 => "inc",
                    -1 => "dec",
                    _ => return None,
                };
                return Some(AsmNode::inst(op, [mem.as_str().into()]));
            }
            ("fst" | "fstp", [Operand::Memory(other)])
                if slot(other)?.wrapping_sub(dst).unsigned_abs() >= 4 => {}
            ("fstp", [Operand::Register(_)]) => {}
            ("call", [Operand::Reference(name)]) if name == "vm_exp2" => {}
            (
                "fld" | "fld1" | "fldz" | "fild" | "fabs" | "fadd" | "faddp" | "fsub" | "fsubp"
                | "fmul" | "fmulp" | "fucomi" | "fcmovnb" | "fcmovbe" | "jb" | "ja",
                _,
            ) => {}
            _ => return None,
        }
    }
    None
}

impl AsmBlock {
    pub(crate) fn compact_integer(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        let mut i = 0;
        while i < self.nodes.len() {
            let (before, tail) = self.nodes.split_at(i);
            if let Some(replacement) = step(before, tail) {
                self.nodes.splice(i..i + 2, [replacement]);
            } else if let [a, b, c, d, ..] = tail
                && matches!(ins(a), Some(("fldz", [])))
                && a == c
                && let Some((op @ ("fstp" | "fistp"), [Operand::Memory(first)])) = ins(b)
                && first.starts_with("dword [")
                && let Some(("fstp" | "fistp", [Operand::Memory(second)])) = ins(d)
                && second.starts_with("dword [")
            {
                let store = AsmNode::inst(
                    if op == "fstp" { "fst" } else { "fist" },
                    [first.as_str().into()],
                );
                self.nodes.splice(i + 1..i + 3, [store]);
            }
            i += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §97 – Heltalsoperationer och booleska uttryck
    #[test]
    fn adjacent_zero_stores_pop_only_once() {
        for policy in [Policy::Full, Policy::Frozen, Policy::SizeOnly] {
            let mut b = AsmBlock::new(policy);
            b.inst("fldz", []);
            b.inst("fstp", ["dword [edx+0]".into()]);
            b.inst("fldz", []);
            b.inst("fistp", ["dword [edx+4]".into()]);
            let original = b.clone();
            b.compact_integer();
            if policy == Policy::Full {
                assert_eq!(b.nodes.len(), 3);
                assert_eq!(b.nodes[1], AsmNode::inst("fst", ["dword [edx+0]".into()]));
                assert_eq!(b.nodes[2], original.nodes[3]);
            } else {
                assert_eq!(b, original);
            }
        }
    }

    // SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
    #[test]
    fn only_pointer_sums_look_past_partial_flag_updates() {
        let tail = [
            AsmNode::inst("inc", ["edx".into()]),
            AsmNode::inst("cmp", ["eax".into(), "1".into()]),
        ];
        assert!(!flags_dead(&tail, false));
        assert!(flags_dead(&tail, true));
    }

    // SPEC.md §97 – Heltalsoperationer och booleska uttryck
    #[test]
    fn step_requires_known_value_and_dead_flags() {
        for (old, value, op) in [(0, "fld1", "inc"), (1, "fldz", "dec")] {
            let mem = "dword [edx+4]";
            let mut b = AsmBlock::new(Policy::Full);
            b.inst("cmp", [mem.into(), Operand::Immediate(old)]);
            b.inst("jne", [".end".into()]);
            b.inst("fstp", ["dword [edx+0]".into()]);
            b.inst("jb", [".end".into()]);
            b.inst(value, []);
            b.inst("fistp", [mem.into()]);
            b.label(".end");
            b.inst("add", ["esi".into(), Operand::Immediate(9)]);
            for (at, blocker) in [
                (3, AsmNode::Label(".entry".into())),
                (3, AsmNode::inst("fstp", ["dword [edx+2]".into()])),
                (3, AsmNode::inst("mov", ["edx".into(), "eax".into()])),
                (6, AsmNode::inst("jz", [".end".into()])),
            ] {
                let mut blocked = b.clone();
                blocked.nodes.insert(at, blocker);
                let original = blocked.clone();
                blocked.compact_integer();
                assert_eq!(blocked, original);
            }
            b.compact_integer();
            assert_eq!(b.nodes[4], AsmNode::inst(op, [mem.into()]));
            assert_eq!(b.nodes.len(), 7);
        }
    }
}
