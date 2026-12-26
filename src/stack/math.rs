use super::op::*;
use std::fmt::Write;

pub(super) fn round_f32(out: &mut String) {
    out.push_str("    fstp dword [ebx]\n    fld dword [ebx]\n");
}

// EBX points at vm_tmp. ST0 is the right operand. Both operands have already been cast by the IR.
pub(super) fn emit(out: &mut String, op: u8, int: bool, depth: usize, index: usize) {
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
                round_f32(out);
            } else if op == DIV {
                // Truncate toward zero. Masked conversion of infinity or NaN
                // gives the indefinite qword, whose low dword is zero.
                out.push_str(
                    "    fldcw [vm_trunc]\n    fistp qword [ebx]\n    fldcw [vm_nearest]\n    fild dword [ebx]\n",
                );
            } else {
                wrap(out);
            }
        }
        MIN | MAX => {
            // Keep the numeric operand if just one operand is NaN.
            let keep_right = if op == MIN { "jb" } else { "ja" };
            writeln!(
                out,
                "    fucomi st0, st0
    jp .left{index}
    fucomi st0, st1
    jp .right{index}
    {keep_right} .right{index}
.left{index}:
    fstp st0
    jmp .extreme{index}
.right{index}:
    fstp st1
.extreme{index}:"
            )
            .unwrap();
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
        SIN | EXP2 => {
            let name = if op == SIN { "sin" } else { "exp2" };
            let suffix = if depth == 8 { "_full" } else { "" };
            writeln!(out, "    call vm_{name}{suffix}").unwrap();
        }
        FLOOR => out.push_str("    call vm_floor\n"),
        FRACT => out.push_str("    call vm_fract\n"),
        AFRACT => out.push_str("    call vm_afract\n"),
        TO_INT => out.push_str("    call vm_to_int\n"),
        TO_FLOAT => round_f32(out),
        LT | LE | GT | GE | EQ | NE => {
            // Unordered sets ZF, PF and CF. Only != should then be true.
            out.push_str("    fucomip st0, st1\n    fstp st0\n");
            let condition = match op {
                LT => "a",
                LE => "ae",
                GT => "b",
                GE => "be",
                EQ => "e",
                _ => "ne",
            };
            writeln!(out, "    set{condition} al").unwrap();
            if !int {
                match op {
                    GT | GE | EQ => out.push_str("    setnp ah\n    and al, ah\n"),
                    NE => out.push_str("    setp ah\n    or al, ah\n"),
                    _ => {}
                }
            }
            boolean(out);
        }
        NOT | AND | OR => {
            truth(out, "cl");
            if op == NOT {
                out.push_str("    xor cl, 1\n");
            } else {
                truth(out, "ch");
                out.push_str(if op == AND {
                    "    and cl, ch\n"
                } else {
                    "    or cl, ch\n"
                });
            }
            out.push_str("    mov al, cl\n");
            boolean(out);
        }
        _ => unreachable!("not a math opcode: {op}"),
    }
}

// Fuse comparison and JZ. ST0 is the right operand, so conditions are
// reversed. Unordered sets CF, PF and ZF and is true only for !=.
pub(super) fn branch(out: &mut String, op: u8, index: usize, target: usize) {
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
    match op {
        GT | GE | EQ => writeln!(out, "    jp .at{target}").unwrap(),
        NE => writeln!(out, "    jp .unordered{index}").unwrap(),
        _ => {}
    }
    writeln!(out, "    {jump} .at{target}").unwrap();
    if op == NE {
        writeln!(out, ".unordered{index}:").unwrap();
    }
}

// Extended precision represents the product of two signed dwords exactly.
// Reload only its low dword to wrap, including for unary -INT_MIN.
fn wrap(out: &mut String) {
    out.push_str("    fistp qword [ebx]\n    fild dword [ebx]\n");
}

// FTST needs no spare stack slot. NaN is true because it differs from zero.
fn truth(out: &mut String, reg: &str) {
    writeln!(
        out,
        "    ftst
    fnstsw ax
    sahf
    fstp st0
    setne {reg}
    setp al
    or {reg}, al"
    )
    .unwrap();
}

fn boolean(out: &mut String) {
    out.push_str("    movzx eax, al\n    mov [ebx], eax\n    fild dword [ebx]\n");
}
