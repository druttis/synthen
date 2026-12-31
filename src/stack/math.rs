use super::op::*;
use crate::export::Precision;

pub(super) fn round_f32(out: &mut impl crate::export::templates::Sink, precision: Precision) {
    if precision == Precision::Extended {
        return;
    }
    out.push_str("    fstp dword [ebx]\n    fld dword [ebx]\n");
}

// Explicit round and 32.32 phase conversions use ties-to-even regardless
// of the renderer's default mode. No extra x87 stack slot is needed.
pub(super) fn nearest(
    out: &mut impl crate::export::templates::Sink,
    precision: Precision,
    conversion: &str,
) {
    if precision == Precision::Extended {
        out.push_str("    fldcw [vm_nearest]\n");
    }
    out.push_str(conversion);
    if precision == Precision::Extended {
        out.push_str("    fldcw [vm_down]\n");
    }
}

// EBX points at vm_tmp. ST0 is the right operand. Both operands have already been cast by the IR.
pub(super) fn emit(
    out: &mut impl crate::export::templates::Sink,
    op: u8,
    int: bool,
    depth: usize,
    index: usize,
    precision: Precision,
) {
    match op {
        ADD | SUB | MUL | DIV => {
            let ins = match op {
                ADD => "faddp",
                SUB => "fsubp",
                MUL => "fmulp",
                _ => "fdivp",
            };
            writeln!(out, "    {ins} st1, st0").unwrap();
            if !int {
                round_f32(out, precision);
            } else if op == DIV {
                // Truncate toward zero. Masked conversion of infinity or NaN
                // gives the indefinite qword, whose low dword is zero.
                out.push_str("    fldcw [vm_trunc]\n    fistp qword [ebx]\n");
                out.push_str(if precision == Precision::Extended {
                    "    fldcw [vm_down]\n"
                } else {
                    "    fldcw [vm_nearest]\n"
                });
                out.push_str("    fild dword [ebx]\n");
            } else {
                wrap(out);
            }
        }
        MIN | MAX if precision == Precision::Extended => {
            // Compare right to left. Both predicates copy the left on ties.
            // Unordered sets CF and ZF, selecting right for MIN, left for MAX.
            let select_left = if op == MIN { "fcmovnb" } else { "fcmovbe" };
            writeln!(
                out,
                "    fucomi st0, st1\n    {select_left} st0, st1\n    fstp st1"
            )
            .unwrap();
        }
        MIN | MAX => {
            // Choose the left operand on ties (including signed zero).
            // An unordered comparison with a numeric right operand means
            // the left is NaN. JB already covers this case for MIN.
            let keep_right = if op == MIN { "jb" } else { "ja" };
            if !int {
                writeln!(out, "    fucomi st0, st0\n    jp .left{index}").unwrap();
            }
            out.push_str("    fucomi st0, st1\n");
            if !int && op == MAX {
                writeln!(out, "    jp .right{index}").unwrap();
            }
            writeln!(out, "    {keep_right} .right{index}\n.left{index}:\n    fxch st1\n.right{index}:\n    fstp st1").unwrap();
        }
        NEG | ABS => {
            out.push_str(if op == NEG {
                "    fchs\n"
            } else {
                "    fabs\n"
            });
            if int {
                wrap(out);
            }
        }
        SIN | EXP2 | FRACT => {
            let name = match op {
                SIN => "sin",
                EXP2 => "exp2",
                _ => "fract",
            };
            let suffix = if depth == 8 { "_full" } else { "" };
            writeln!(out, "    call vm_{name}{suffix}").unwrap();
        }
        FLOOR => out.push_str("    call vm_floor\n"),
        CEIL => out.push_str("    fchs\n    call vm_floor\n    fchs\n"),
        ROUND => {
            nearest(out, precision, "    fistp dword [ebx]\n");
            out.push_str("    fild dword [ebx]\n");
        }
        AFRACT => out.push_str("    call vm_afract\n"),
        TO_INT => out.push_str("    call vm_to_int\n"),
        TO_FLOAT => round_f32(out, precision),
        LT | LE | GT | GE | EQ | NE => {
            // Unordered sets ZF, PF and CF. Only != should then be true.
            // Reversing the comparison is cheaper than testing PF separately.
            if !int && matches!(op, GT | GE) {
                out.push_str("    fxch st1\n");
            }
            out.push_str("    fucomip st0, st1\n    fstp st0\n");
            let condition = match op {
                GT if int => "b",
                GE if int => "be",
                LT | GT => "a",
                LE | GE => "ae",
                EQ => "e",
                _ => "ne",
            };
            writeln!(out, "    set{condition} al").unwrap();
            if !int {
                match op {
                    EQ => out.push_str("    setnp ah\n    and al, ah\n"),
                    NE => out.push_str("    setp ah\n    or al, ah\n"),
                    _ => {}
                }
            }
            boolean(out);
        }
        NOT | AND | OR => {
            logical_flags(out, op);
            match op {
                NOT => out.push_str("    setz al\n"),
                OR => out.push_str("    setnz al\n"),
                _ => {} // AND already leaves a normalized result in AL.
            }
            boolean(out);
        }
        _ => unreachable!("not a math opcode: {op}"),
    }
}

// Fuse comparison and JZ. ST0 is the right operand, so conditions are
// reversed. Unordered sets CF, PF and ZF and is true only for !=.
pub(super) fn branch(
    out: &mut impl crate::export::templates::Sink,
    op: u8,
    int: bool,
    index: usize,
    target: usize,
) {
    if matches!(op, NOT | AND | OR) {
        logical_flags(out, op);
        let jump = if op == NOT { "jnz" } else { "jz" };
        writeln!(out, "    {jump} .at{target}").unwrap();
        return;
    }
    out.push_str("    fucomip st0, st1\n    fstp st0\n");
    let jump = match op {
        LT => "jbe",
        LE => "jb",
        GT => "jae",
        GE => "ja",
        EQ => "jne",
        NE => "je",
        _ => unreachable!("not a comparison: {op}"),
    };
    if !int {
        match op {
            GT | GE | EQ => writeln!(out, "    jp .at{target}").unwrap(),
            NE => writeln!(out, "    jp .unordered{index}").unwrap(),
            _ => {}
        }
    }
    writeln!(out, "    {jump} .at{target}").unwrap();
    if !int && op == NE {
        writeln!(out, ".unordered{index}:").unwrap();
    }
}

// Extended precision represents the product of two signed dwords exactly.
// Reload only its low dword to wrap, including for unary -INT_MIN.
fn wrap(out: &mut impl crate::export::templates::Sink) {
    out.push_str("    fistp qword [ebx]\n    fild dword [ebx]\n");
}

// Test the register itself, including values too small for a dword.
fn truth(out: &mut impl crate::export::templates::Sink) {
    out.push_str("    call vm_truth\n");
}

pub(super) fn jump_zero(out: &mut impl crate::export::templates::Sink, target: usize) {
    truth(out);
    writeln!(out, "    jz .at{target}").unwrap();
}

// Set ZF for a false result (inverted for NOT). Neither path needs
// an extra x87 slot or short circuits evaluation of the operands.
fn logical_flags(out: &mut impl crate::export::templates::Sink, op: u8) {
    match op {
        NOT => truth(out),
        AND | OR => {
            truth(out);
            out.push_str("    setnz cl\n");
            truth(out);
            out.push_str("    setnz al\n");
            out.push_str(if op == AND {
                "    and al, cl\n"
            } else {
                "    or al, cl\n"
            });
        }
        _ => unreachable!(),
    }
}

fn boolean(out: &mut impl crate::export::templates::Sink) {
    out.push_str("    movzx eax, al\n    mov [ebx], eax\n    fild dword [ebx]\n");
}

// SPEC.md §94 – Naturlig x87-precision i exporten
#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §95 – Kompakta villkor och FCMOV
    #[test]
    fn extended_limits_preserve_flags_and_need_no_scratch_register() {
        for (op, predicate) in [(MIN, "fcmovnb"), (MAX, "fcmovbe")] {
            for int in [false, true] {
                let mut out = String::new();
                emit(&mut out, op, int, 8, 0, Precision::Extended);
                assert_eq!(
                    out,
                    format!("    fucomi st0, st1\n    {predicate} st0, st1\n    fstp st1\n")
                );
            }
        }
    }

    // SPEC.md §95 – Kompakta villkor och FCMOV
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn extended_limits_preserve_left_signed_zero_and_operand_order() {
        use std::fmt::Write;
        let cases = [
            (2f32, -3f32, [-3f32, 2f32]),
            (-3., 2., [-3., 2.]),
            (-0., 0., [-0., -0.]),
            (0., -0., [0., 0.]),
            (1., 1., [1., 1.]),
        ];
        let mut source = format!(
            "bits 32\n%define SONG_SAMPLES {}\nsection .text\n_synthen_render:\n    mov edx, [esp+4]\n    sub esp, 108\n    fnsave [esp]\n",
            cases.len()
        );
        for (left, right, _) in cases {
            for op in [MIN, MAX] {
                for x in [left, right] {
                    writeln!(
                        source,
                        "    push dword 0x{:08x}\n    fld dword [esp]\n    pop eax",
                        x.to_bits()
                    )
                    .unwrap();
                }
                emit(&mut source, op, false, 2, 0, Precision::Extended);
                source.push_str("    fstp dword [edx]\n    add edx, 4\n");
            }
        }
        source.push_str("    frstor [esp]\n    add esp, 108\n    ret\n");
        let frames = crate::export::win32::render(&source);
        assert_eq!(frames.len(), cases.len());
        for (frame, (_, _, expected)) in frames.into_iter().zip(cases) {
            assert_eq!(frame.map(f32::to_bits), expected.map(f32::to_bits));
        }
    }

    #[test]
    fn fract_selects_a_spill_only_at_full_depth() {
        for depth in 1..=8 {
            let mut out = String::new();
            emit(&mut out, FRACT, false, depth, 0, Precision::Extended);
            assert_eq!(out.contains("call vm_fract_full"), depth == 8);
            assert!(out.contains("call vm_fract"));
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    // SPEC.md §100 – Round down och kompakta matematikfunktioner
    fn extended_helpers_keep_sub_float32_differences_at_full_depth() {
        // 1 + 2^-25 and 1 - 2^-25 both round to 1 in Float32.
        // The helper must preserve the adjacent operand at full depth.
        let source = format!(
            r#"bits 32
%define SONG_SAMPLES 2
%define FULL_FRACT 1
%define USE_FRACT 1
%define USE_TO_INT 1
%define USE_TRUTH 1
%define EXTENDED_PRECISION 1
{}
epsilon: dd 0x33000000
_synthen_render:
    mov edx, [esp+4]
    push ebx
    sub esp, 112
    fnsave [esp]
    fldcw [vm_down]
    lea ebx, [esp+108]
%rep 7
    fld1
%endrep
    fld1
    fadd dword [epsilon]
    call vm_fract_full
    fstp dword [edx]
    fsub dword [epsilon]
    call vm_to_int
    fistp dword [ebx]
    fild dword [ebx]
    fstp dword [edx+4]
    fchs
    fsub dword [epsilon]
    call vm_fract
    fld1
    fsubrp st1, st0
    fstp dword [edx+8]
    mov ecx, 6
.small:
    fmul dword [epsilon]
    loop .small
    call vm_truth
    setnz al
    movzx eax, al
    mov [ebx], eax
    fild dword [ebx]
    fstp dword [edx+12]
    frstor [esp]
    add esp, 112
    pop ebx
    ret
"#,
            include_str!("../export/interpreter.asm")
        );
        let eps = f32::from_bits(0x33000000);
        assert_eq!(
            crate::export::win32::render(&source),
            [[eps, 0.], [eps, 1.]]
        );
    }
}
