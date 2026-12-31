use super::*;
use std::{fs, path::Path, process::Command};

// SPEC.md §83.4 – Verifiering
fn shared() -> AsmProgram {
    let mut body = AsmBlock::new(Policy::Frozen);
    body.label("VMOP_MADD_node");
    body.inst("stc", []);
    body.db(0xb0);
    body.label("VMOP_MSTO_node");
    body.inst("clc", []);
    body.inst("movzx", ["eax".into(), "byte [ecx]".into()]);
    body.inst("fmul", ["dword [edx+4]".into()]);
    body.inst("jnc", [".store".into()]);
    body.inst("fadd", ["dword [ebx+eax*4+32]".into()]);
    body.label(".store");
    body.inst("fstp", ["dword [ebx+eax*4+32]".into()]);
    body.inst("add", ["ecx".into(), Operand::Immediate(2)]);
    body.inst("ret", []);
    let mut program = AsmProgram::default();
    program.push(body);
    program
}

// SPEC.md §83.4 – Verifiering
#[test]
#[ignore = "requires NASM"]
fn shared_entries_are_two_bytes_apart() {
    let dir = tempfile::tempdir().unwrap();
    let asm = format!(
        "bits 32\n{}dd VMOP_MSTO_node-VMOP_MADD_node\n",
        shared().render()
    );
    fs::write(dir.path().join("shared.asm"), asm).unwrap();
    assert!(
        Command::new("nasm")
            .current_dir(dir.path())
            .args(["-f", "bin", "shared.asm", "-o", "shared.bin"])
            .status()
            .unwrap()
            .success()
    );
    let bytes = fs::read(dir.path().join("shared.bin")).unwrap();
    assert_eq!(bytes[..6], [0xf9, 0xb0, 0xf8, 0x0f, 0xb6, 0x01]);
    assert_eq!(bytes[bytes.len() - 4..], 2_u32.to_le_bytes());
}

// SPEC.md §83.4 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
fn both_entries_multiply_then_store_or_add() {
    let source = format!(
        r#"
bits 32
%define SONG_SAMPLES 1
section .data
slots: db 0, 0, 1, 0
factor: dd 0, 2.0
section .text
{}
_synthen_render:
    push ebx
    mov ebx, [esp+8]
    mov dword [ebx], __float32__(3.0)
    mov dword [ebx+4], __float32__(3.0)
    sub ebx, 32
    mov ecx, slots
    mov edx, factor
    fld1
    call VMOP_MADD_node
    fld1
    call VMOP_MSTO_node
    pop ebx
    ret
"#,
        shared().render()
    );
    assert_eq!(crate::export::win32::render(&source), [[5.0, 2.0]]);
}

struct Replace(Vec<AsmNode>);

// SPEC.md §21.6 – Progress, avbrott och säker publicering
#[test]
fn cancelled_pass_leaves_the_program_intact_without_assembling() {
    let cancel = std::sync::atomic::AtomicBool::new(true);
    let mut program = shared();
    let mut code = AsmBlock::new(Policy::Full);
    code.inst("nop", []);
    program.push(code);
    let original = program.clone();
    let absent = Path::new("not-a-real-assembler");
    let expected = crate::packing::check(&cancel).unwrap_err();
    assert_eq!(
        program.apply_cancellable(&mut Replace(vec![]), absent, &cancel),
        Err(expected.clone())
    );
    assert_eq!(program, original);
    assert_eq!(
        original.verify_win32_cancellable(&program, absent, &cancel),
        Err(expected)
    );
}

impl AsmPass for Replace {
    fn transform(&mut self, policy: Policy, nodes: &mut Vec<AsmNode>) {
        assert_ne!(policy, Policy::Frozen);
        *nodes = self.0.clone();
    }
}

// SPEC.md §83.3 – Skydd per ASM-block
#[test]
fn frozen_is_inaccessible_and_cross_block_changes_are_atomic() {
    let mut program = shared();
    let mut pass = Replace(vec![]);
    assert!(
        !program
            .apply_checked(&mut pass, |_, _| unreachable!())
            .unwrap()
    );
    let mut code = AsmBlock::new(Policy::Full);
    code.label("CODE_GAIN_node");
    code.inst("nop", []);
    code.inst("ret", []);
    program.push(code);
    let original = program.clone();
    let mut bad = original.clone();
    let stolen = bad.blocks[0].nodes.remove(1);
    bad.blocks[1].nodes.push(stolen);
    assert!(program.validate(&bad).is_err());
    assert!(
        program
            .apply_checked(&mut pass, |_, _| unreachable!())
            .is_err()
    );
    pass.0 = vec![
        AsmNode::Label("CODE_GAIN_node".into()),
        AsmNode::inst("ret", []),
    ];
    assert!(
        program
            .apply_checked(&mut pass, |_, _| Err("violates layout".into()))
            .is_err()
    );
    assert_eq!(original, program);
    assert!(program.apply_for_test(&mut pass).unwrap());
    assert_eq!(program.blocks()[0], original.blocks()[0]);
    assert_eq!(program.blocks()[1].nodes().len(), 2);
}

// SPEC.md §83.3 – Skydd per ASM-block
#[test]
fn code_cannot_fall_into_dispatch_or_redirect_to_an_external_entry() {
    let mut code = AsmBlock::new(Policy::Full);
    code.inst("ret", []);
    let mut program = AsmProgram::default();
    program.push(code);
    program.extend(shared().blocks().iter().cloned());
    let original = program.clone();
    for replacement in [
        vec![],
        vec![
            AsmNode::inst("jmp", ["VMOP_MADD_node".into()]),
            AsmNode::inst("ret", []),
        ],
        vec![AsmNode::inst("ret", [Operand::Immediate(4)])],
    ] {
        assert!(program.apply_for_test(&mut Replace(replacement)).is_err());
        assert_eq!(program, original);
    }
}

// SPEC.md §83.3 – Skydd per ASM-block
#[test]
fn patch_requires_strict_reduction_and_preserved_references() {
    let mut program = shared();
    let mut data = AsmBlock::new(Policy::SizeOnly);
    let reference = AsmNode::Data {
        directive: "dd".into(),
        values: vec!["patch".into()],
    };
    data.push(reference.clone());
    data.push(AsmNode::Bytes(vec![1, 2]));
    program.push(data);
    for candidate in [
        vec![reference.clone(), AsmNode::Bytes(vec![3, 4])],
        vec![reference.clone(), AsmNode::Bytes(vec![1, 2, 3])],
        vec![AsmNode::Bytes(vec![0])],
    ] {
        assert!(
            program
                .apply_checked(&mut Replace(candidate), |_, _| unreachable!())
                .is_err()
        );
    }
    assert!(
        program
            .apply_checked(
                &mut Replace(vec![reference, AsmNode::Bytes(vec![1])]),
                |_, _| Ok(())
            )
            .unwrap()
    );
}

// SPEC.md §83.3 – Skydd per ASM-block
#[test]
#[ignore = "requires NASM"]
fn reassembly_permits_displacements_but_rejects_branch_growth() {
    let mut program = AsmProgram::default();
    let mut dispatch = AsmBlock::new(Policy::Frozen);
    dispatch.push(AsmNode::Section(".text".into()));
    dispatch.inst("dec", ["eax".into()]);
    dispatch.inst("jnz", ["skip".into()]);
    let mut code = AsmBlock::new(Policy::Full);
    code.push(AsmNode::Bytes(vec![0x90; 32]));
    let mut tail = AsmBlock::new(Policy::Frozen);
    tail.label("skip");
    tail.inst("ret", []);
    program.extend([dispatch, code, tail]);
    let nasm = Path::new("nasm");
    let mut shrink = Replace(vec![AsmNode::Bytes(vec![0x90; 16])]);
    assert!(program.apply(&mut shrink, nasm).unwrap());
    let original = program.clone();
    let mut grow = Replace(vec![AsmNode::Bytes(vec![0x90; 128])]);
    assert!(program.apply(&mut grow, nasm).is_err());
    assert_eq!(program, original);
}
