//! Promote private words inside one closed, counted script loop.
use super::{AsmBlock, AsmNode, AsmProgram, Operand, Policy};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Temps {
    dead: bool,
    value: bool,
    floating: bool,
    counter: Option<&'static str>,
    direct: bool,
    tail: bool,
}

impl Temps {
    pub const BASE: Self = Self {
        dead: false,
        value: false,
        floating: false,
        counter: None,
        direct: false,
        tail: false,
    };
    pub const DEAD: Self = Self {
        dead: true,
        ..Self::BASE
    };
    pub const COUNTER: Self = Self {
        counter: Some("ebx"),
        ..Self::BASE
    };
    pub const VALUE: Self = Self {
        value: true,
        ..Self::BASE
    };
    pub const FLOAT: Self = Self {
        floating: true,
        ..Self::BASE
    };
    pub const INTEGER: Self = Self {
        dead: true,
        value: true,
        ..Self::COUNTER
    };
    pub const INDEX: Self = Self {
        direct: true,
        ..Self::INTEGER
    };
    pub const TAIL: Self = Self {
        tail: true,
        ..Self::INDEX
    };
    // EDI holds the counter instead of a second word. EBX remains
    // available for literal and scratch addressing throughout the loop.
    pub const EDI: Self = Self {
        counter: Some("edi"),
        value: false,
        dead: false,
        ..Self::TAIL
    };
    pub const EDI_CLEAN: Self = Self {
        dead: true,
        ..Self::EDI
    };
    pub const PACKED: Self = Self::EDI_CLEAN.with_float();

    pub const fn with_float(self) -> Self {
        Self {
            floating: true,
            ..self
        }
    }
}

impl AsmProgram {
    pub(crate) fn loop_temporaries(
        &mut self,
        names: &[String],
        private: &BTreeMap<usize, BTreeSet<i32>>,
        mode: Temps,
    ) {
        let slots: BTreeMap<_, _> = private
            .iter()
            .filter_map(|(&id, offsets)| Some((format!("{}_node", names.get(id + 1)?), offsets)))
            .collect();
        for b in &mut self.blocks {
            if let Some(AsmNode::Label(name)) = b.nodes.first()
                && name.starts_with("CODE_")
                && let Some(words) = slots.get(name)
                && let Some(nodes) = promote(b, words, mode)
            {
                b.nodes = nodes;
            }
        }
    }
}

fn ins(n: &AsmNode) -> Option<(&str, &[Operand])> {
    match n {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

fn mentions(op: &Operand, names: &[&str]) -> bool {
    let (Operand::Register(s) | Operand::Memory(s)) = op else {
        return false;
    };
    s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|w| names.contains(&w))
}

fn parameter(mem: &str) -> bool {
    mem == "[esi]"
        || mem
            .strip_prefix("[esi+")
            .and_then(|m| m.strip_suffix(']'))
            .is_some_and(|s| s.parse::<u32>().is_ok())
}

fn scaled(mem: &str) -> bool {
    mem.strip_prefix("[ebp+eax*4+")
        .and_then(|s| s.strip_suffix(']'))
        .is_some_and(|s| s.parse::<u32>().is_ok())
}

fn slot(mem: &str) -> Option<i32> {
    let addr = mem.strip_prefix("dword ").unwrap_or(mem);
    let offset = addr
        .strip_prefix("[edx")?
        .strip_suffix(']')?
        .parse::<i32>()
        .ok()?;
    (offset % 4 == 0 && addr == format!("[edx{offset:+}]")).then_some(offset)
}

// Only the prologue may derive a scalar address. All other accesses are
// direct aligned words or the final counter byte. EBP is the independent
// stepped array pointer. No other entry or exit may cross the saved registers.
struct Region {
    head: usize,
    back: usize,
    uses: BTreeMap<i32, Vec<usize>>,
}

fn region(nodes: &[AsmNode], private: &BTreeSet<i32>) -> Option<Region> {
    let [AsmNode::Label(_), base, lea, .., end] = nodes else {
        return None;
    };
    if !matches!(ins(base)?, ("movzx",[Operand::Register(r),Operand::Memory(s)]) if r=="edx" && s.strip_prefix("byte ").is_some_and(parameter))
        || *lea != AsmNode::inst("lea", ["edx".into(), "[edi+edx*4]".into()])
        || *end != AsmNode::inst("ret", [])
    {
        return None;
    }
    let edges = super::join::incoming(nodes)?;
    let mut labels = BTreeMap::new();
    let mut uses = BTreeMap::<i32, Vec<usize>>::new();
    let mut loop_edge = None;
    let mut saved_ecx = false;
    for (pc, node) in nodes.iter().enumerate().take(nodes.len() - 1).skip(3) {
        if let AsmNode::Label(label) = node {
            if saved_ecx || labels.insert(label, pc).is_some() {
                return None;
            }
            continue;
        }
        let (op, args) = ins(node)?;
        match (op, args) {
            (
                "jb" | "jl" | "jge" | "je" | "jne" | "js" | "jae" | "jmp",
                [Operand::Reference(label)],
            ) if !saved_ecx && label.starts_with('.') => {
                if let Some(&head) = labels.get(label) {
                    if op != "jb" || loop_edge.is_some() {
                        return None;
                    }
                    loop_edge = Some((head, pc));
                }
            }
            ("push", [Operand::Register(reg)]) if reg == "ecx" && !saved_ecx => saved_ecx = true,
            ("pop", [Operand::Register(reg)]) if reg == "ecx" && saved_ecx => saved_ecx = false,
            (
                "mov" | "movsx" | "movzx" | "cmp" | "add" | "sub" | "inc" | "xor" | "test" | "imul"
                | "fld" | "fld1" | "fldz" | "fst" | "fstp" | "fild" | "fistp" | "fldcw" | "fabs"
                | "fmul" | "fmulp" | "fadd" | "faddp" | "fsub" | "fsubp" | "fsin" | "frndint"
                | "fchs" | "fxch",
                _,
            ) => {}
            _ => return None,
        }
        if op == "imul" && args.len() != 3 {
            return None;
        }
        for arg in args {
            if mentions(arg, &["edi", "di", "esp", "sp"]) {
                return None;
            }
            if mentions(arg, &["edx", "dx", "dl", "dh"]) {
                let Operand::Memory(mem) = arg else {
                    return None;
                };
                let offset = slot(mem)?;
                if private.contains(&offset) {
                    uses.entry(offset).or_default().push(pc);
                }
            }
        }
    }
    if saved_ecx {
        return None;
    }
    let (head, back) = loop_edge?;
    for (label, from) in edges {
        let &dst = labels.get(&label)?;
        if !(head..=back).contains(&dst)
            || from
                .iter()
                .any(|&p| !(head..=back).contains(&p) || (dst == head && p != back))
        {
            return None;
        }
    }
    Some(Region { head, back, uses })
}

fn store(n: &AsmNode, addr: &str) -> bool {
    *n == AsmNode::inst("mov", [addr.into(), "eax".into()])
}

fn kills_eax(n: &AsmNode) -> bool {
    matches!(ins(n), Some(("mov"|"movsx"|"movzx"|"imul",[Operand::Register(r),rest @ ..]))
        if r=="eax" && rest.iter().all(|a|!mentions(a,&["eax","ax","ah","al"])))
}

// Retire a private floating copy by duplicating ST0 and later consuming
// the duplicate. The next FLD in the original code already required the
// same two live registers. No labels may enter this interval.
fn floating(nodes: &mut [AsmNode], at: usize, end: usize, addr: &str) -> Option<()> {
    let span = nodes.get(at..=end)?;
    let [save, sum, pop, load, unary @ .., mul] = span else {
        return None;
    };
    let mem = format!("dword {addr}");
    if *save != AsmNode::inst("fst", [mem.clone().into()])
        || !matches!(ins(sum)?,("fadd"|"fsub"|"fmul",[Operand::Memory(m)]) if m.starts_with("dword "))
        || !matches!(ins(pop)?,("fstp",[Operand::Memory(m)]) if m.starts_with("dword "))
        || !matches!(ins(load)?,("fld",[Operand::Memory(m)]) if m.starts_with("dword "))
        || !unary
            .iter()
            .all(|n| matches!(ins(n), Some(("fabs" | "fchs", []))))
        || *mul != AsmNode::inst("fmul", [mem.into()])
    {
        return None;
    }
    let mut tail = nodes.get(end + 1..)?.iter();
    let next = tail.find(|n| !matches!(ins(n), Some(("mov", _))))?;
    if !matches!(
        ins(next)?,
        ("fld", [Operand::Memory(_)]) | ("fldz" | "fld1", [])
    ) {
        return None;
    }
    nodes[at] = AsmNode::inst("fld", ["st0".into()]);
    nodes[end] = AsmNode::inst("fmulp", ["st1".into(), "st0".into()]);
    Some(())
}

fn promote(b: &AsmBlock, private: &BTreeSet<i32>, mode: Temps) -> Option<Vec<AsmNode>> {
    if b.policy != Policy::Full || private.is_empty() || mode == Temps::BASE {
        return None;
    }
    let Region { head, back, uses } = region(&b.nodes, private)?;
    let mut nodes = b.nodes.clone();
    let mut remove = BTreeSet::new();
    let mut saved = Vec::new();
    let mut begin = head;
    // The single backedge and no external entry make an unconditional
    // store before the first branch dominate every later use each trip.
    let first_branch =
        (head + 1..=back).find(|&pc| ins(&nodes[pc]).is_some_and(|(op, _)| op.starts_with('j')))?;
    let mut candidates = Vec::new();
    for (&offset, pcs) in &uses {
        let addr = format!("[edx{offset:+}]");
        let at = pcs[0];
        let last = *pcs.last()?;
        if at <= head || last >= back {
            continue;
        }
        if mode.dead && pcs.len() == 1 && store(&nodes[at], &addr) {
            remove.insert(at);
        }
        if mode.floating && pcs.len() == 2 {
            floating(&mut nodes, at, last, &addr);
        }
        if mode.value
            && pcs.len() >= 3
            && at < first_branch
            && store(&nodes[at], &addr)
            && pcs[1..]
                .iter()
                .all(|&pc| reads_word(&nodes[pc], &addr, false))
        {
            candidates.push(pcs);
        }
    }
    if let Some(pcs) = candidates.into_iter().max_by_key(|v| v.len()) {
        saved.push("edi");
        nodes[pcs[0]] = AsmNode::inst("mov", ["edi".into(), "eax".into()]);
        for &pc in &pcs[1..] {
            if let AsmNode::Instruction { operands, .. } = &mut nodes[pc] {
                operands[1] = "edi".into()
            }
        }
    }
    if let Some(reg) = mode.counter
        && head >= 5
        && back > head + 3
        && let Some(("mov", [Operand::Memory(dst), Operand::Register(r)])) = ins(&nodes[head - 1])
        && r == "eax"
        && let Some(offset) = slot(dst)
        && let Some(pcs) = uses.get(&offset)
        && counter(&nodes, head, back, pcs, dst)
        && (reg != "ebx" || nodes[head..back].iter().all(available_ebx))
    {
        saved.push(reg);
        begin = head - 2;
        if reg == "ebx" {
            for n in &mut nodes[head..back] {
                if let AsmNode::Instruction { operands, .. } = n {
                    for arg in operands {
                        if let Some(id) = literal(arg) {
                            *arg = Operand::Memory(format!("dword [literal_{id}]"));
                        }
                    }
                }
            }
        }
        nodes[begin] = AsmNode::inst("xor", [reg.into(), reg.into()]);
        remove.insert(head - 1);
        for &pc in &pcs[1..pcs.len() - 2] {
            if let AsmNode::Instruction { operands, .. } = &mut nodes[pc] {
                operands[1] = reg.into()
            }
        }
        nodes[back - 3] = AsmNode::inst("inc", [reg.into()]);
        if reg == "ebx" {
            remove.insert(back - 2);
            if let AsmNode::Instruction { operands, .. } = &mut nodes[back - 1] {
                operands[0] = "bl".into()
            }
        } else {
            nodes[back - 2] = AsmNode::inst("mov", ["eax".into(), reg.into()]);
        }
        if mode.direct {
            direct(&mut nodes[head..back], head, &mut remove, reg);
            if mode.tail {
                last_write(&mut nodes, head, back, reg, &mut remove);
            }
        }
    }
    let mut result = Vec::new();
    for (pc, n) in nodes.into_iter().enumerate() {
        if pc == begin {
            for &r in &saved {
                result.push(AsmNode::inst("push", [r.into()]))
            }
        }
        if !remove.contains(&pc) {
            result.push(n)
        }
        if pc == back {
            for &r in saved.iter().rev() {
                result.push(AsmNode::inst("pop", [r.into()]))
            }
        }
    }
    Some(result)
}

// VM_RUN sets EBX to vm_tmp. A literal can use its own address when
// the loop borrows EBX. Never redirect scratch or other global accesses.
fn literal(arg: &Operand) -> Option<u32> {
    let Operand::Memory(mem) = arg else {
        return None;
    };
    mem.strip_prefix("dword [ebx+literal_")?
        .strip_suffix("-vm_tmp]")?
        .parse()
        .ok()
}

fn reads_word(n: &AsmNode, addr: &str, product: bool) -> bool {
    let Some((op, args)) = ins(n) else {
        return false;
    };
    let [Operand::Register(r), Operand::Memory(m), rest @ ..] = args else {
        return false;
    };
    if r != "eax" || m != addr {
        return false;
    }
    match (op, rest) {
        ("mov" | "add" | "sub" | "cmp", []) => true,
        ("imul", [Operand::Immediate(_)]) => product,
        _ => false,
    }
}

fn available_ebx(n: &AsmNode) -> bool {
    ins(n).is_none_or(|(_, args)| {
        args.iter().all(|a| {
            if let Operand::Memory(m) = a
                && (m.contains("vm_one") || m.contains("vm_tmp"))
            {
                return literal(a).is_some();
            }
            !mentions(a, &["ebx", "bx", "bl", "bh"])
        })
    })
}

fn counter(nodes: &[AsmNode], head: usize, back: usize, pcs: &[usize], addr: &str) -> bool {
    // EAX is scratch at return, and is fully redefined at the top of
    // every iteration before it can observe either removed counter load.
    let exit_clean = nodes[back + 1..].iter().all(|n| {
        ins(n).is_none_or(|(_, args)| {
            args.iter()
                .all(|a| !mentions(a, &["eax", "ax", "al", "ah"]))
        })
    });
    let cmp = matches!(ins(&nodes[back-1]),Some(("cmp",[Operand::Register(r),Operand::Memory(v)])) if r=="al" && parameter(v));
    pcs.len() >= 4
        && pcs[0] == head - 1
        && pcs.ends_with(&[back - 3, back - 2])
        && nodes[head - 2] == AsmNode::inst("xor", ["eax".into(), "eax".into()])
        && kills_eax(&nodes[head + 1])
        && nodes[back - 3] == AsmNode::inst("inc", [format!("dword {addr}").into()])
        && nodes[back - 2] == AsmNode::inst("mov", ["al".into(), addr.into()])
        && cmp
        && exit_clean
        && pcs[1..pcs.len() - 2]
            .iter()
            .all(|&pc| reads_word(&nodes[pc], addr, true))
}

// Substitute the counter in scaled array addresses, only up to the
// next full definition of EAX and without crossing a branch or label.
fn direct(body: &mut [AsmNode], head: usize, remove: &mut BTreeSet<usize>, reg: &str) {
    for i in 0..body.len() {
        if body[i] != AsmNode::inst("mov", ["eax".into(), reg.into()]) {
            continue;
        }
        let mut edits = vec![];
        for j in i + 1..body.len() {
            let Some((op, args)) = ins(&body[j]) else {
                break;
            };
            let load = matches!((op,args),("mov",[Operand::Register(r),Operand::Memory(m)]) if r=="eax" && scaled(m));
            if load
                || matches!((op,args),("fld"|"fmul"|"fst"|"fstp"|"fadd"|"fsub",[Operand::Memory(m)]) if m.strip_prefix("dword ").is_some_and(scaled))
            {
                edits.push(j);
            } else if !kills_eax(&body[j])
                && (!op.starts_with('f')
                    || args.iter().any(|a| mentions(a, &["eax", "ax", "ah", "al"])))
            {
                break;
            }
            if load || kills_eax(&body[j]) {
                for k in edits {
                    if let AsmNode::Instruction { operands, .. } = &mut body[k] {
                        for arg in operands {
                            if let Operand::Memory(m) = arg {
                                *m = m.replace("+eax*4+", &format!("+{reg}*4+"))
                            }
                        }
                    }
                }
                remove.insert(head + i);
                break;
            }
        }
    }
}

// At the latch EAX is dead. Use it instead of saving the mirror register
// when storing an integer successor at the loop index.
fn last_write(
    nodes: &mut [AsmNode],
    head: usize,
    back: usize,
    reg: &str,
    remove: &mut BTreeSet<usize>,
) -> Option<()> {
    let mut end = back - 3;
    while end > head && matches!(nodes[end - 1], AsmNode::Label(_)) {
        end -= 1;
    }
    let at = end.checked_sub(6)?;
    if at <= head {
        return None;
    }
    let [save, index, load, inc, write, restore] = &nodes[at..end] else {
        return None;
    };
    let ("mov", [Operand::Register(a), Operand::Memory(slot)]) = ins(load)? else {
        return None;
    };
    let ("mov", [Operand::Memory(dest), Operand::Register(b)]) = ins(write)? else {
        return None;
    };
    if *save != AsmNode::inst("push", ["ecx".into()])
        || *restore != AsmNode::inst("pop", ["ecx".into()])
        || *index != AsmNode::inst("mov", ["eax".into(), reg.into()])
        || *inc != AsmNode::inst("inc", ["ecx".into()])
        || a != "ecx"
        || b != "ecx"
        || !super::registers::slot(slot)
        || !scaled(dest)
    {
        return None;
    }
    let addr = dest.replace("+eax*4+", &format!("+{reg}*4+"));
    nodes[at + 2] = AsmNode::inst("mov", ["eax".into(), slot.as_str().into()]);
    nodes[at + 3] = AsmNode::inst("inc", ["eax".into()]);
    nodes[at + 4] = AsmNode::inst("mov", [addr.into(), "eax".into()]);
    remove.extend([at, at + 1, at + 5]);
    Some(())
}

// SPEC.md §129 – Temporära värden i DSP-loopar
#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::templates::emit;

    const BODY: &str = "CODE_SWEEP_node:
    movzx edx, byte [esi+1]
    lea edx, [edi+edx*4]
    xor eax, eax
    mov [edx+0], eax
.loop:
    mov eax, [edx+0]
    mov eax, [ebp+eax*4+32]
    mov [edx-4], eax
    mov [edx-8], eax
    cmp eax, [edx-4]
    jl .done
    sub eax, [edx-4]
.done:
    push ecx
    mov eax, [edx+0]
    mov ecx, [edx-12]
    inc ecx
    mov [ebp+eax*4+32], ecx
    pop ecx
.next:
    inc dword [edx+0]
    mov al, [edx+0]
    cmp al, [esi+2]
    jb .loop
    ret";

    fn run(s: &str, private: &[i32], mode: Temps) -> Vec<AsmNode> {
        let mut b = AsmBlock::new(Policy::Full);
        emit(&mut b, s);
        promote(&b, &private.iter().copied().collect(), mode).unwrap_or(b.nodes)
    }

    #[test]
    fn only_private_words_change_and_the_last_write_stays_visible() {
        let baseline = run(BODY, &[], Temps::BASE);
        assert_eq!(baseline, run(BODY, &[-12], Temps::PACKED));
        let result = run(BODY, &[0, -8], Temps::PACKED);
        assert!(result.contains(&AsmNode::inst("mov", ["[edx-4]".into(), "eax".into()])));
        assert!(!result.contains(&AsmNode::inst("mov", ["[edx-8]".into(), "eax".into()])));
        assert!(result.contains(&AsmNode::inst(
            "mov",
            ["[ebp+edi*4+32]".into(), "eax".into()]
        )));
        assert!(!result.contains(&AsmNode::inst("push", ["ecx".into()])));
        assert!(result.contains(&AsmNode::inst("pop", ["edi".into()])));
        let indexed = run(BODY, &[0, -4], Temps::TAIL);
        assert!(indexed.contains(&AsmNode::inst("cmp", ["eax".into(), "edi".into()])));
        assert!(indexed.contains(&AsmNode::inst(
            "mov",
            ["[ebp+ebx*4+32]".into(), "eax".into()]
        )));
        let changed = BODY.replace("mov ecx, [edx-12]", "mov ecx, [ecx+12]");
        assert!(
            run(&changed, &[0], Temps::PACKED).contains(&AsmNode::inst("push", ["ecx".into()]))
        );
    }

    #[test]
    fn alternate_entries_aliases_and_live_registers_prevent_promotion() {
        for changed in [
            BODY.replace("    xor eax", "    je .done\n    xor eax"),
            BODY.replace("    xor eax", "    push ecx\n    xor eax")
                .replace(".loop:", ".loop:\n    pop ecx"),
            BODY.replace("    ret", "    add esi, eax\n    ret"),
            BODY.replace("    ret", "    mov al, [edx+0]\n    ret"),
            BODY.replace("[esi+2]", "[esi+eax]"),
            BODY.replace("[edx-12]", "[edi+32]"),
            BODY.replace("[edx-12]", "[edx+eax*4]"),
            BODY.replace("[edx-12]", "[edx-2]"),
            BODY.replace("    jl .done", "    call helper\n    jl .done"),
            BODY.replace("    jl .done", "    mov di, ax\n    jl .done"),
            BODY.replace(".loop:", ".loop:\n    mov ah, al"),
        ] {
            assert_eq!(
                run(&changed, &[0], Temps::PACKED),
                run(&changed, &[], Temps::BASE),
                "{changed}"
            );
        }
        let literal = BODY.replace(
            "    cmp eax",
            "    fadd dword [ebx+literal_1-vm_tmp]\n    cmp eax",
        );
        assert!(
            run(&literal, &[0], Temps::COUNTER)
                .contains(&AsmNode::inst("fadd", ["dword [literal_1]".into()]))
        );
        for source in ["ebx", "vm_one", "ebx+8"] {
            let changed = literal.replace("ebx+literal_1-vm_tmp", source);
            assert_eq!(
                run(&changed, &[0], Temps::COUNTER),
                run(&changed, &[], Temps::BASE)
            );
        }
    }

    #[test]
    fn duplicate_needs_a_proven_second_register_and_no_other_observer() {
        // Up to six incoming signals. The original code already reaches
        // eight registers at FLD1, before the final two pops.
        let s = BODY.replace(
            "    mov [edx-8], eax",
            "    fldz
    fst dword [edx-8]
    fadd dword [edx-16]
    fstp dword [edx-16]
    fld dword [ecx+4]
    fabs
    fmul dword [edx-8]
    fld1
    faddp st1, st0
    fstp dword [edx-20]",
        );
        let updated = run(&s, &[-8], Temps::FLOAT);
        assert!(updated.contains(&AsmNode::inst("fld", ["st0".into()])));
        assert!(updated.contains(&AsmNode::inst("fmulp", ["st1".into(), "st0".into()])));
        for changed in [
            s.replace("    fld1\n    faddp st1, st0\n", ""),
            s.replace("    fabs", ".alt:\n    fabs"),
            s.replace("    fabs", "    fxch st1"),
            s.replace("    ret", "    fld dword [edx-8]\n    ret"),
            s.replace("    fmul dword", "    fdiv dword"),
        ] {
            assert_eq!(
                run(&changed, &[-8], Temps::FLOAT),
                run(&changed, &[], Temps::BASE)
            );
        }
    }

    #[test]
    fn frozen_and_size_only_blocks_are_untouched() {
        for policy in [Policy::Frozen, Policy::SizeOnly] {
            let mut b = AsmBlock::new(policy);
            emit(&mut b, BODY);
            assert!(promote(&b, &BTreeSet::from([0, -4, -8]), Temps::PACKED).is_none());
        }
    }
}
