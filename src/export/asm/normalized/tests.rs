use crate::export::asm::{AsmBlock, AsmNode, Operand, Policy};

fn read(index: i64) -> AsmNode {
    AsmNode::inst("syn_normalized", [Operand::Immediate(index)])
}

fn routine(policy: Policy, nodes: impl IntoIterator<Item = AsmNode>) -> AsmBlock {
    let mut block = AsmBlock::new(policy);
    block.extend(nodes);
    block.inst("add", ["esi".into(), Operand::Immediate(40)]);
    block
}

fn unchanged(mut block: AsmBlock) {
    let before = block.clone();
    block.select_normalized_base();
    assert_eq!(block, before);
}

// SPEC.md §90.1 – Register och adresser
#[test]
fn one_mirror_base_spans_short_and_wide_displacements() {
    let raw = AsmNode::inst("movzx", ["eax".into(), "byte [esi+3]".into()]);
    let mut block = routine(Policy::Full, [read(31), raw.clone(), read(32)]);
    block.select_normalized_base();
    let nodes = block.nodes();
    assert_eq!(
        nodes
            .iter()
            .filter(|n| matches!(n, AsmNode::Instruction { mnemonic, .. } if mnemonic == "lea"))
            .count(),
        1
    );
    assert!(nodes.windows(3).any(|window| window
        == [
            AsmNode::inst("fld", ["dword [ecx+124]".into()]),
            raw.clone(),
            AsmNode::inst("fld", ["dword [ecx+128]".into()]),
        ]));
    assert_eq!(
        nodes.last(),
        Some(&AsmNode::inst(
            "add",
            ["esi".into(), Operand::Immediate(40)]
        ))
    );
}

// SPEC.md §90.1 – Register och adresser, §90.2 – Verifiering
#[test]
fn local_branches_and_helper_calls_share_one_balanced_save() {
    let branch = AsmNode::inst("jz", [".done".into()]);
    let call = AsmNode::inst("call", ["vm_exp2".into()]);
    let label = AsmNode::Label(".done".into());
    let mut block = routine(
        Policy::Full,
        [
            read(1),
            AsmNode::inst("test", ["ecx".into(), "ecx".into()]),
            branch.clone(),
            call.clone(),
            read(2),
            AsmNode::inst("faddp", ["st1".into(), "st0".into()]),
            label.clone(),
        ],
    );
    block.select_normalized_base();
    let nodes = block.nodes();
    let position = |node: AsmNode| nodes.iter().position(|n| *n == node).unwrap();
    let save = position(AsmNode::inst("push", ["ebp".into()]));
    let restore = position(AsmNode::inst("pop", ["ebp".into()]));
    let a = position(AsmNode::inst("fld", ["dword [ebp+4]".into()]));
    let b = position(AsmNode::inst("fld", ["dword [ebp+8]".into()]));
    assert!(save < a && a < position(branch) && position(call) < b);
    assert!(b < position(label.clone()) && position(label) < restore);
    assert_eq!(nodes.iter().filter(|n| matches!(n, AsmNode::Instruction { mnemonic, .. } if mnemonic == "push" || mnemonic == "pop")).count(), 2);
}

// SPEC.md §90.1 – Register och adresser, §90.2 – Verifiering
#[test]
fn avoid_unprofitable_unsafe_and_protected_bodies() {
    unchanged(routine(Policy::Full, [read(1)]));
    // Two wide displacements cannot pay for saving and restoring the array base.
    unchanged(routine(
        Policy::Full,
        [
            read(32),
            AsmNode::inst("test", ["cl".into(), "cl".into()]),
            read(33),
        ],
    ));
    for policy in [Policy::Frozen, Policy::SizeOnly] {
        unchanged(routine(policy, [read(1), read(2), read(3)]));
    }
    for hazard in [
        AsmNode::inst("add", ["ecx".into(), "ebp".into()]),
        AsmNode::inst("mov", ["eax".into(), "[ebp+ecx*4]".into()]),
        AsmNode::inst("call", ["unknown_helper".into()]),
        AsmNode::inst("jmp", ["external_exit".into()]),
        AsmNode::inst("inc", ["esi".into()]),
        AsmNode::inst("push", ["eax".into()]),
    ] {
        unchanged(routine(Policy::Full, [read(1), hazard, read(2), read(3)]));
    }
    unchanged(routine(
        Policy::Full,
        [
            read(1),
            AsmNode::inst("call", ["vm_to_int".into()]),
            AsmNode::inst("add", ["eax".into(), "ebp".into()]),
            read(2),
            read(3),
        ],
    ));
}

// SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
#[test]
fn mirror_survives_only_a_balanced_integer_array_store() {
    let mut body = vec![
        read(1),
        AsmNode::inst("push", ["ecx".into()]),
        AsmNode::inst("mov", ["eax".into(), "[edx+0]".into()]),
        AsmNode::inst("add", ["eax".into(), "ebp".into()]),
        AsmNode::inst("mov", ["ecx".into(), "[edx-4]".into()]),
        AsmNode::inst("inc", ["ecx".into()]),
        AsmNode::inst("mov", ["[edi+eax*4+16]".into(), "ecx".into()]),
        AsmNode::inst("pop", ["ecx".into()]),
        read(2),
    ];
    for (i, replacement) in [
        (2, AsmNode::inst("mov", ["eax".into(), "[ecx+0]".into()])),
        (4, AsmNode::inst("mov", ["ecx".into(), "[esp+0]".into()])),
        (5, AsmNode::Label(".inside".into())),
        (7, AsmNode::inst("pop", ["eax".into()])),
    ] {
        let mut bad = body.clone();
        bad[i] = replacement;
        unchanged(routine(Policy::Full, bad));
    }
    for _ in 0..2 {
        let mut block = routine(Policy::Full, body.clone());
        block.select_normalized_base();
        assert!(
            block
                .nodes()
                .contains(&AsmNode::inst("fld", ["dword [ecx+8]".into()]))
        );
        body.remove(3);
    }
}
