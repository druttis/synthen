//! Share x87 stores across direct branches in one generated script handler.
use super::{AsmBlock, AsmNode, Operand, Policy};
use std::collections::BTreeMap;

fn ins(node: &AsmNode) -> Option<(&str, &[Operand])> {
    match node {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

// Each local entry must be visible. Don't interpret indirect jumps, opaque
// NASM, or a second nonlocal scope. The handler itself is entered at the top.
pub(super) fn incoming(nodes: &[AsmNode]) -> Option<BTreeMap<String, Vec<usize>>> {
    let mut edges = BTreeMap::<String, Vec<usize>>::new();
    for (pc, node) in nodes.iter().enumerate() {
        if matches!(node, AsmNode::Label(l) if pc == 0 || l.starts_with('.')) {
            continue;
        }
        let (op, args) = ins(node)?;
        if op.starts_with('j') && !matches!(args, [Operand::Reference(_)]) {
            return None;
        }
        for arg in args {
            match arg {
                Operand::Reference(l) if l.starts_with('.') => {
                    edges.entry(l.clone()).or_default().push(pc);
                }
                Operand::Expression(_) => return None,
                Operand::Memory(m) if m.contains('.') => return None,
                _ => {}
            }
        }
    }
    Some(edges)
}

// A signed limit check and an invalid array index both yield FLDZ.
// Keep the signed comparison separate from the sign of the final sum.
fn shared_zero(
    nodes: &[AsmNode],
    i: usize,
    edges: &BTreeMap<String, Vec<usize>>,
) -> Option<[AsmNode; 2]> {
    let [
        load,
        cmp,
        branch,
        zero,
        jump,
        entry,
        base,
        add,
        sign,
        tail @ ..,
    ] = nodes.get(i..)?
    else {
        return None;
    };
    let AsmNode::Label(label) = entry else {
        return None;
    };
    let ("jmp", [Operand::Reference(exit)]) = ins(jump)? else {
        return None;
    };
    let ("js", [Operand::Reference(miss)]) = ins(sign)? else {
        return None;
    };
    let ("mov", [Operand::Register(a), Operand::Memory(lhs)]) = ins(load)? else {
        return None;
    };
    let ("mov", [Operand::Register(b), Operand::Memory(rhs)]) = ins(base)? else {
        return None;
    };
    if a != "eax"
        || b != "eax"
        || !super::registers::slot(lhs)
        || !super::registers::slot(rhs)
        || !matches!(ins(cmp)?,("cmp",[Operand::Register(r),_]) if r=="eax")
        || branch != &AsmNode::inst("jl", [label.as_str().into()])
        || edges.get(label)?.as_slice() != [i + 2]
        || zero != &AsmNode::inst("fldz", [])
        || add != &AsmNode::inst("add", ["eax".into(), lhs.as_str().into()])
    {
        return None;
    }
    let tail = tail
        .strip_prefix(&[AsmNode::inst("add", ["eax".into(), "ebp".into()])])
        .unwrap_or(tail);
    let [
        read,
        done,
        AsmNode::Label(invalid),
        fallback,
        AsmNode::Label(after),
        AsmNode::Label(end),
        ..,
    ] = tail
    else {
        return None;
    };
    if !matches!(ins(read)?, ("fld", [Operand::Memory(_)]))
        || done != &AsmNode::inst("jmp", [after.as_str().into()])
        || invalid != miss
        || fallback != zero
        || end != exit
    {
        return None;
    }
    Some([
        AsmNode::inst("jge", [miss.as_str().into()]),
        AsmNode::inst("add", ["eax".into(), rhs.as_str().into()]),
    ])
}

fn store(node: &AsmNode) -> Option<&str> {
    match ins(node)? {
        ("fstp", [Operand::Memory(mem)]) if mem.starts_with("dword [") => Some(mem),
        _ => None,
    }
}

impl AsmBlock {
    pub(crate) fn share_script_stores(&mut self) {
        if self.policy != Policy::Full {
            return;
        }
        let Some(edges) = incoming(&self.nodes) else {
            return;
        };
        let nodes = &mut self.nodes;
        let mut remove = vec![false; nodes.len()];
        // Move the fallthrough store across the label. Jump positions stay
        // fixed so a nested join can feed a later join in the same pass.
        for i in 1..nodes.len() {
            let AsmNode::Label(label) = &nodes[i] else {
                continue;
            };
            let Some(entries) = edges.get(label) else {
                continue;
            };
            if !label.starts_with(".at") {
                continue;
            }
            if entries.as_slice() == [i.saturating_sub(3)] && repeated_frame_test(nodes, i) {
                remove[i + 1..=i + 2].fill(true);
            }
            if store(&nodes[i - 1]).is_none() || !entries.iter().all(|&pc| {
                pc > 0
                    && pc < i
                    && nodes[pc - 1] == nodes[i - 1]
                    && matches!(ins(&nodes[pc]), Some(("jmp", [Operand::Reference(l)])) if l==label)
            }) {
                continue;
            }
            for &pc in entries {
                remove[pc - 1] = true;
            }
            nodes.swap(i - 1, i);
        }
        let mut drop = remove.into_iter();
        nodes.retain(|_| !drop.next().unwrap());
        // Recompute edges after moving stores across local labels.
        if nodes.iter().any(|n| matches!(ins(n), Some(("js", _))))
            && let Some(entries) = incoming(nodes)
        {
            for i in (0..nodes.len()).rev() {
                if let Some(pair) = shared_zero(nodes, i, &entries) {
                    nodes.splice(i + 2..i + 8, pair);
                }
            }
        }
        self.forward_clamp_input();
    }

    // After a join the first store can disappear altogether when a clamp
    // overwrites the same slot. Reverse the independent loads and exchange
    // ST0 with ST2 to recover [value, upper, lower] at the original depth.
    fn forward_clamp_input(&mut self) {
        let mut i = 0;
        while i + 12 <= self.nodes.len() {
            let part = &self.nodes[i..i + 11];
            if matches!(&part[0], AsmNode::Label(l) if l.starts_with(".at"))
                && let Some(dest) = store(&part[1])
                && (dest.starts_with("dword [edx") || dest.starts_with("dword [edi"))
                && matches!(ins(&part[2]),Some(("fld", [Operand::Memory(m)]))
                    if m.starts_with("dword [ebx+literal_") && m.ends_with("-vm_tmp]"))
                && part[3] == AsmNode::inst("fld1", [])
                && part[4] == AsmNode::inst("fld", [dest.into()])
                && clamp_step(&part[5..8], "fcmovnb")
                && clamp_step(&part[8..11], "fcmovbe")
                && matches!(ins(&self.nodes[i+11]),Some(("fst" | "fstp",[Operand::Memory(addr)])) if addr==dest)
            {
                self.nodes[i + 1] = AsmNode::inst("fld1", []);
                self.nodes[i + 3] = AsmNode::inst("fxch", ["st2".into()]);
                self.nodes.remove(i + 4);
            }
            i += 1;
        }
    }
}

fn clamp_step(nodes: &[AsmNode], op: &str) -> bool {
    nodes
        == [
            AsmNode::inst("fucomi", ["st0".into(), "st1".into()]),
            AsmNode::inst(op, ["st0".into(), "st1".into()]),
            AsmNode::inst("fstp", ["st1".into()]),
        ]
}

// AL survives the optional phase reset. OR overwrites the flags which the
// redundant byte-sized AND would have produced.
fn repeated_frame_test(nodes: &[AsmNode], i: usize) -> bool {
    let Some(part) = i.checked_sub(5).and_then(|start| nodes.get(start..=i + 3)) else {
        return false;
    };
    let (gate, trigger) = match ins(&part[0]) {
        Some(("mov", [_, Operand::Memory(m)])) if m == "[ebx+frame_gate-vm_tmp]" => {
            ("[ebx+frame_gate-vm_tmp]", "[ebx+frame_trigger-vm_tmp]")
        }
        _ => ("[frame_gate]", "[frame_trigger]"),
    };
    part[0] == AsmNode::inst("mov", ["eax".into(), gate.into()])
        && part[1] == AsmNode::inst("and", ["eax".into(), trigger.into()])
        && matches!(ins(&part[2]), Some(("jz", _)))
        && part[3] == AsmNode::inst("fldz", [])
        && store(&part[4]).is_some_and(|m| m.starts_with("dword [edx"))
        && part[6] == AsmNode::inst("mov", ["al".into(), gate.into()])
        && part[7] == AsmNode::inst("and", ["al".into(), trigger.into()])
        && matches!(ins(&part[8]),Some(("or",[Operand::Register(r),_])) if r=="al")
}

// SPEC.md §120 – Kompakt kod för loopar och vågformer
#[cfg(test)]
mod tests {
    use super::*;
    fn branches(policy: Policy) -> AsmBlock {
        let mut b = AsmBlock::new(policy);
        b.inst("test", ["eax".into(), "eax".into()]);
        b.inst("jz", [".left".into()]);
        b.inst("fld1", []);
        b.inst("fstp", ["dword [edx+0]".into()]);
        b.inst("jmp", [".at2".into()]);
        b.label(".left");
        b.inst("fldz", []);
        b.inst("fstp", ["dword [edx+0]".into()]);
        b.label(".at2");
        b.inst("jmp", [".at3".into()]);
        b.label(".other");
        b.inst("fld1", []);
        b.inst("fchs", []);
        b.inst("fstp", ["dword [edx+0]".into()]);
        b.label(".at3");
        b
    }
    fn count(b: &AsmBlock) -> usize {
        b.nodes.iter().filter(|n| store(n).is_some()).count()
    }

    #[test]
    fn nested_jumps_require_identical_stores_and_closed_entries() {
        for policy in [Policy::Full, Policy::Frozen, Policy::SizeOnly] {
            let mut b = branches(policy);
            b.share_script_stores();
            assert_eq!(count(&b), if policy == Policy::Full { 1 } else { 3 });
        }
        for (i, node) in [
            (3, AsmNode::inst("fstp", ["dword [edx+4]".into()])),
            (4, AsmNode::inst("jne", [".at2".into()])),
            (7, AsmNode::inst("fstp", ["st0".into()])),
            (1, AsmNode::inst("jz", [".at2".into()])),
            (1, AsmNode::inst("jmp", ["eax".into()])),
            (1, AsmNode::Template("jmp .at2".into())),
        ] {
            let mut b = branches(Policy::Full);
            b.nodes[i] = node;
            let old = b.clone();
            b.share_script_stores();
            assert_eq!(b, old);
        }
    }

    fn clamp(b: &mut AsmBlock) {
        b.inst("fld", ["dword [ebx+literal_0-vm_tmp]".into()]);
        b.inst("fld1", []);
        b.inst("fld", ["dword [edx+0]".into()]);
        for op in ["fcmovnb", "fcmovbe"] {
            b.inst("fucomi", ["st0".into(), "st1".into()]);
            b.inst(op, ["st0".into(), "st1".into()]);
            b.inst("fstp", ["st1".into()]);
        }
        b.inst("fstp", ["dword [edx+0]".into()]);
    }

    #[test]
    fn clamp_must_overwrite_the_temporary() {
        let mut b = branches(Policy::Full);
        clamp(&mut b);
        *b.nodes.last_mut().unwrap() = AsmNode::inst("fstp", ["dword [edx+4]".into()]);
        b.share_script_stores();
        assert_eq!(count(&b), 2);
    }

    #[test]
    fn frame_bits_require_a_single_branch_and_unchanged_al() {
        let mut b = AsmBlock::new(Policy::Full);
        b.inst("mov", ["eax".into(), "[frame_gate]".into()]);
        b.inst("and", ["eax".into(), "[frame_trigger]".into()]);
        b.inst("jz", [".at2".into()]);
        b.inst("fldz", []);
        b.inst("fstp", ["dword [edx-16]".into()]);
        b.label(".at2");
        b.inst("mov", ["al".into(), "[frame_gate]".into()]);
        b.inst("and", ["al".into(), "[frame_trigger]".into()]);
        b.inst("or", ["al".into(), "[esi]".into()]);
        for node in [
            AsmNode::inst("inc", ["eax".into()]),
            AsmNode::inst("jmp", [".at2".into()]),
        ] {
            let mut bad = b.clone();
            bad.nodes.insert(4, node);
            let old = bad.clone();
            bad.share_script_stores();
            assert_eq!(bad, old);
        }
        let mut other = b.clone();
        other.inst("jmp", [".at2".into()]);
        other.share_script_stores();
        assert_eq!(other.nodes.len(), 10);
        b.share_script_stores();
        assert_eq!(b.nodes.len(), 7);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn joined_clamp_runs_on_every_path() {
        use crate::export::asm::AsmProgram;
        let mut b = branches(Policy::Full);
        b.nodes.splice(
            0..0,
            [
                AsmNode::inst("cmp", ["eax".into(), "1".into()]),
                AsmNode::inst("ja", [".other".into()]),
            ],
        );
        clamp(&mut b);
        b.share_script_stores();
        assert_eq!(count(&b), 1);
        assert!(b.nodes.contains(&AsmNode::inst("fxch", ["st2".into()])));
        let mut program = AsmProgram::default();
        program.push(b);
        let mut source = String::from(
            "bits 32\n%define SONG_SAMPLES 3\nsection .data\nvm_tmp:\nliteral_0: dd -0.5\nsection .text\n_synthen_render:\n    mov edx,[esp+4]\n    push ebx\n    mov ebx,vm_tmp\n    sub esp,108\n    fnsave [esp]\n",
        );
        for i in 0..3 {
            source.push_str(&format!("case_{i}:\n    mov eax,{i}\n    fld1\n"));
            source.push_str(&program.render());
            source.push_str("    fstp dword [edx+4]\n    add edx,8\n");
        }
        source.push_str("    frstor [esp]\n    add esp,108\n    pop ebx\n    ret\n");
        assert_eq!(
            crate::export::win32::render(&source),
            [[0., 1.], [1., 1.], [-0.5, 1.]]
        );
    }
}
