use super::op::*;
use crate::export::Precision;

pub(super) fn round_f32(out: &mut impl crate::export::templates::Sink, precision: Precision) {
    if precision == Precision::Extended {
        return;
    }
    out.push_str("    fstp dword [ebx]\n    fld dword [ebx]\n");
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
                out.push_str(
                    "    fldcw [vm_trunc]\n    fistp qword [ebx]\n    fldcw [vm_nearest]\n    fild dword [ebx]\n",
                );
            } else {
                wrap(out);
            }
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
        SIN | EXP2 => {
            let name = if op == SIN { "sin" } else { "exp2" };
            let suffix = if depth == 8 { "_full" } else { "" };
            writeln!(out, "    call vm_{name}{suffix}").unwrap();
        }
        FLOOR => out.push_str("    call vm_floor\n"),
        CEIL => out.push_str("    fchs\n    call vm_floor\n    fchs\n"),
        ROUND => out.push_str("    fistp dword [ebx]\n    fild dword [ebx]\n"),
        FRACT => out.push_str("    call vm_fract\n"),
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

// The only f32 values with zero magnitude bits are +/-0. Every nonzero
// i32 remains nonzero after conversion to f32, and NaN remains true.
fn truth(out: &mut impl crate::export::templates::Sink) {
    out.push_str("    fstp dword [ebx]\n    shl dword [ebx], 1\n");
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
        AND => {
            truth(out);
            out.push_str("    setnz cl\n");
            truth(out);
            out.push_str("    setnz al\n    and al, cl\n");
        }
        OR => out.push_str(
            "    fstp dword [ebx]\n    mov eax, [ebx]\n    fstp dword [ebx]\n    or eax, [ebx]\n    add eax, eax\n",
        ),
        _ => unreachable!(),
    }
}

fn boolean(out: &mut impl crate::export::templates::Sink) {
    out.push_str("    movzx eax, al\n    mov [ebx], eax\n    fild dword [ebx]\n");
}
