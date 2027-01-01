//! SPEC.md §126 – Kompakt initiering av Win32-spelaren
use super::*;

fn vm() -> Countdown {
    let mut constants = AsmBlock::new(Policy::Frozen);
    emit(
        &mut constants,
        "section .data\nvm_literal_source:\n    dd 0x80000000\n    dd 0x3c000000\n",
    );
    let mut flags = AsmBlock::new(Policy::Frozen);
    emit(&mut flags, "%define USE_NORMALIZED 1\n");
    Countdown {
        rows: vec![vec![(0, vec![])]],
        names: vec!["VMOP_END".into()],
        handlers: vec![],
        fixed: 0,
        flags,
        constants,
        saved: 0,
        mirror: Some(2),
    }
}

#[test]
fn require_exact_pool_layout_and_nonempty_normalized_input() {
    let mut vm = vm();
    let mut wire = Wire::new(&vm, &[0], false).unwrap();
    let joined = |vm: &Countdown, wire: &Wire| Plan::new(vm, wire, Mirror::Joined, Standard, true);
    assert_eq!(joined(&vm, &wire).unwrap().scale, Some(4));
    assert!(joined(&vm, &Wire::new(&vm, &[0], true).unwrap()).is_none());
    wire.decoder = Some(AsmBlock::new(Policy::Frozen));
    assert!(joined(&vm, &wire).is_none());
    wire.decoder = None;
    for size in [0, u32::MAX as usize / 4 + 1] {
        wire.sizes[0].0 = size;
        wire.stored_bytes = size;
        assert!(joined(&vm, &wire).is_none());
    }
    wire.sizes[0].0 = 1;
    assert!(joined(&vm, &wire).is_none());
    wire.stored_bytes = 1;
    for size in [None, Some(0), Some(1), Some(33)] {
        vm.mirror = size;
        assert!(joined(&vm, &wire).is_none());
    }
    vm.mirror = Some(2);
    vm.constants.push(AsmNode::Directive("align 4".into()));
    assert!(joined(&vm, &wire).is_none());
    let mut vm = self::vm();
    vm.flags
        .push(AsmNode::Directive("%define EXPR_SPILLS 2".into()));
    assert!(Plan::packed(&vm, &wire).is_none());
    vm.flags = AsmBlock::new(Policy::Frozen);
    assert!(joined(&vm, &wire).is_none());
    assert!(!Plan::packed(&vm, &wire).unwrap().custom_mirror());
}

#[test]
fn only_exact_scale_bits_replace_the_raw_constant() {
    let mut vm = vm();
    let wire = Wire::new(&vm, &[0], false).unwrap();
    vm.constants = AsmBlock::new(Policy::Frozen);
    emit(
        &mut vm.constants,
        "section .data\nvm_literal_source:\n    dd 0x00000000\n    dd 0x3c000001\n",
    );
    let plan = Plan::packed(&vm, &wire).unwrap();
    assert!(plan.joined());
    assert_eq!(plan.scale, None);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn signed_mirror_overwrites_poison_and_preserves_every_literal_bit() {
    use crate::export::{asm::AsmProgram, win32};
    let vm = vm();
    let wire = Wire::new(&vm, &[0], false).unwrap();
    for mode in [
        Mirror::Reverse,
        Mirror::Forward,
        Mirror::Joined,
        Mirror::JoinedWide,
    ] {
        let plan = Plan::new(&vm, &wire, mode, Standard, true).unwrap();
        let mut b = AsmBlock::new(Policy::Frozen);
        emit(
            &mut b,
            "bits 32\n%define SONG_SAMPLES 130\nsection .data\npatches_data:\n",
        );
        for i in 0..=255 {
            b.db(i);
        }
        b.label("patches_end");
        if !plan.joined() {
            b.db(0xaa);
        }
        b.extend(adjacent_literals(&vm).unwrap().nodes().iter().cloned());
        emit(
            &mut b,
            "syn_scale equ vm_literal_source+4\nsection .bss\nnormalized: resd 256\nliteral_0: resd 2\nvm_tmp: resq 1\nsyn_bss_end:\nsection .text\n_synthen_render:\n    pushad\n    cld\n    mov edi, normalized\n    mov ecx, 260\n    mov eax, 0xdeadbeef\n    rep stosd\n",
        );
        plan.emit(&mut b, 2);
        if !plan.copies_literals() {
            emit(
                &mut b,
                "    mov edi, literal_0\n    mov esi, vm_literal_source\n    mov ecx, 2\n    rep movsd\n",
            );
        }
        emit(
            &mut b,
            "    mov esi, normalized\n    mov edi, [esp+36]\n    mov ecx, 260\n    rep movsd\n    popad\n    ret\n",
        );
        let mut p = AsmProgram::default();
        p.push(b);
        let audio = win32::render(&p.render());
        let words: Vec<_> = audio.into_iter().flatten().map(f32::to_bits).collect();
        for byte in 0..=255u8 {
            assert_eq!(
                words[byte as usize],
                (f32::from(byte as i8) / 128.).to_bits()
            );
        }
        assert_eq!(words[256..], [0x80000000, 0x3c000000, 0, 0]);
    }
}
