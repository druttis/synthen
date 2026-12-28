//! SPEC.md §45.3 – Separat prototyp och korrekthet
#![cfg(windows)]

#[path = "support/win32.rs"]
mod win32;

use std::fmt::Write;
use synthen::stack::operation_trials;

fn limit(src: &mut String, id: usize, maximum: bool) {
    writeln!(
        src,
        "    fucomi st0, st0\n    jp .left{id}\n    fucomi st0, st1"
    )
    .unwrap();
    if maximum {
        writeln!(src, "    jp .right{id}\n    ja .right{id}").unwrap();
    } else {
        writeln!(src, "    jb .right{id}").unwrap();
    }
    writeln!(src, ".left{id}:\n    fxch st1\n.right{id}:\n    fstp st1").unwrap();
}

fn fixture() -> String {
    let mut src = String::from(
        "bits 32
%define SONG_SAMPLES 5
section .data
below: dd 0x337fffff
half_ulp: dd 0x33800000
above: dd 0x33800001
quiet_nan: dd 0x7fc01234
two: dd 0x40000000
section .bss
scratch: resd 1
section .text
_synthen_render:
    pushad
    mov edi, [esp+36]
    mov ebx, scratch
    sub esp, 108
    fnsave [esp]
    call node_0
    frstor [esp]
    add esp, 108
    popad
    ret
node_0:
",
    );
    // SPEC.md §6 – DSP-språk. Keep an unshared subtraction after the
    // clamp so rounding only at final output would give the wrong answer.
    for (id, value) in ["below", "half_ulp", "above"].iter().enumerate() {
        writeln!(
            src,
            "    fld dword [two]\n    fld1\n    fld dword [{value}]"
        )
        .unwrap();
        src.push_str("    faddp st1, st0\n    fstp dword [ebx]\n    fld dword [ebx]\n");
        limit(&mut src, id, false);
        writeln!(
            src,
            "    fld1\n    fsubp st1, st0\n    fstp dword [edi+{}]",
            4 * id
        )
        .unwrap();
    }
    // A single multiply and clamp among repeated operations exercises
    // the boundary between shared routines and inline code in mixed mode.
    src.push_str("    fld1\n    fld1\n    fld dword [two]\n    fmulp st1, st0\n    fstp dword [ebx]\n    fld dword [ebx]\n");
    limit(&mut src, 3, true);
    src.push_str("    fstp dword [edi+12]\n");
    for (i, operands) in [
        "fldz\n    fchs\n    fldz",
        "fldz\n    fldz\n    fchs",
        "fld dword [quiet_nan]\n    fld1",
        "fld dword [quiet_nan]\n    fld1",
        "fld1\n    fld dword [quiet_nan]",
        "fld1\n    fld dword [quiet_nan]",
    ]
    .iter()
    .enumerate()
    {
        writeln!(src, "    {operands}").unwrap();
        limit(&mut src, i + 4, i % 2 == 1);
        writeln!(src, "    fstp dword [edi+{}]", 16 + 4 * i).unwrap();
    }
    src.push_str("    ret\n; The render entry point clears this state\n");
    src
}

// SPEC.md §45.3 – Separat prototyp och korrekthet
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_and_inline_operations_preserve_rounding_ties_and_unordered_inputs() {
    let source = fixture();
    let trials = operation_trials(&source);
    let bits = |asm: &str| {
        win32::render(asm)
            .into_iter()
            .map(|frame| frame.map(f32::to_bits))
            .collect::<Vec<_>>()
    };
    let expected = bits(&source);
    assert_eq!(expected.len(), 5);
    assert_eq!(expected[0], [0, 0]);
    assert_eq!(expected[1], [f32::EPSILON.to_bits(), 2.0_f32.to_bits()]);
    // Compare the signed-zero and NaN cases bitwise to the direct program.
    for mode in ["small", "fused", "mixed"] {
        let (_, asm) = trials
            .iter()
            .find(|(name, _)| *name == mode)
            .expect("missing layout");
        assert_eq!(bits(asm), expected, "{mode}");
    }
}
