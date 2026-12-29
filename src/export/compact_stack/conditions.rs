//! Recognize complete, adjacent condition sequences from stack::math.
//! EAX and the qword at EBX are scratch across DSP branches. No rewrite
//! changes the stack depth at the branch or at the next DSP instruction.

pub(super) fn boolean(body: &str) -> String {
    rewrite(body, logical_or)
}

pub(super) fn zero(body: &str) -> String {
    rewrite(body, zero_test)
}

fn rewrite(body: &str, rule: fn(&[&str]) -> Option<(usize, String)>) -> String {
    let lines: Vec<_> = body.split_inclusive('\n').collect();
    let code: Vec<_> = lines.iter().map(|line| line.trim()).collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < lines.len() {
        if let Some((count, lowered)) = rule(&code[i..]) {
            out.push_str(&lowered);
            i += count;
        } else {
            out.push_str(lines[i]);
            i += 1;
        }
    }
    out
}

fn frame(line: &str) -> Option<&str> {
    match line.strip_prefix("fild dword ")? {
        addr @ ("[frame_gate]" | "[frame_trigger]") => Some(addr),
        _ => None,
    }
}

fn parameter(line: &str, prefix: &str) -> Option<usize> {
    line.strip_prefix(prefix)?.strip_suffix(']')?.parse().ok()
}

fn target<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let label = line.strip_prefix(prefix)?;
    label.strip_prefix(".at")?.parse::<usize>().ok()?;
    Some(label)
}

const AND_VALUE: &[&str] = &[
    "fstp dword [ebx]",
    "shl dword [ebx], 1",
    "setnz cl",
    "fstp dword [ebx]",
    "shl dword [ebx], 1",
    "setnz al",
    "and al, cl",
    "movzx eax, al",
    "mov [ebx], eax",
    "fild dword [ebx]",
];
const OR_FLAGS: &[&str] = &[
    "fstp dword [ebx]",
    "mov eax, [ebx]",
    "fstp dword [ebx]",
    "or eax, [ebx]",
    "add eax, eax",
];

fn logical_or(code: &[&str]) -> Option<(usize, String)> {
    let (result, tail) = match code {
        // A signed byte is true iff any bit is set. Only the sequencer's
        // canonical 0/1 inputs permit bitwise AND in place of logical AND.
        [
            byte,
            "push eax",
            "fild dword [esp]",
            "pop eax",
            left,
            right,
            rest @ ..,
        ] => {
            let offset = parameter(byte, "movsx eax, byte [esi+")?;
            let (left, right) = (frame(left)?, frame(right)?);
            let tail = rest.strip_prefix(AND_VALUE)?;
            (
                format!(
                    "    mov al, [esi+{offset}]\n    mov cl, {left}\n    and cl, {right}\n    or al, cl\n"
                ),
                tail,
            )
        }
        // OR before discarding the sign bit. The frame bit is always in
        // bit 0, so it survives the shift, including when the float is -0.
        [input, index, "fld dword [edi+ecx*4]", tail @ ..] => {
            let addr = frame(input)?;
            parameter(index, "movzx ecx, byte [esi+")?;
            (
                format!(
                    "    mov eax, {addr}\n    {index}\n    or eax, [edi+ecx*4]\n    add eax, eax\n"
                ),
                tail,
            )
        }
        _ => return None,
    };
    let rest = tail.strip_prefix(OR_FLAGS)?;
    // Only ZF is equivalent. The value form canonicalizes AL immediately.
    if !matches!(rest, ["setnz al", "movzx eax, al", ..]) {
        target(rest.first()?, "jz ")?;
    }
    Some((code.len() - rest.len(), result))
}

fn zero_test(code: &[&str]) -> Option<(usize, String)> {
    let addr = code.first()?.strip_prefix("fld dword ")?;
    let inner = addr.strip_prefix('[')?.strip_suffix(']')?;
    if inner.is_empty() || inner.contains(['[', ']', ',']) {
        return None;
    }
    // Drop exactly the Float32 sign bit. Both zeros vanish, whereas
    // subnormals, infinities and every NaN still have a bit set.
    let (count, jump, dest) = match &code[1..] {
        ["fstp dword [ebx]", "shl dword [ebx], 1", branch, ..] => {
            if let Some(dest) = target(branch, "jz ") {
                (4, "jz", dest)
            } else {
                (4, "jnz", target(branch, "jnz ")?)
            }
        }
        ["fldz", "fucomip st0, st1", "fstp st0", jp, jne, ..] => {
            let dest = target(jp, "jp ")?;
            if target(jne, "jne ")? != dest {
                return None;
            }
            (6, "jnz", dest)
        }
        _ => return None,
    };
    Some((
        count,
        format!("    mov eax, {addr}\n    add eax, eax\n    {jump} {dest}\n"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §64.2 – Villkor
    #[test]
    fn signed_zeros_are_false_and_nan_is_true() {
        let truth =
            "    fld dword [edx-8]\n    fstp dword [ebx]\n    shl dword [ebx], 1\n    jz .at2\n";
        let eq = "    fld dword [edx-8]\n    fldz\n    fucomip st0, st1\n    fstp st0\n    jp .at2\n    jne .at2\n";
        let test = "    mov eax, [edx-8]\n    add eax, eax\n";
        assert_eq!(zero(truth), format!("{test}    jz .at2\n"));
        assert_eq!(zero(eq), format!("{test}    jnz .at2\n"));
        for value in [0., -0., f32::from_bits(1), -1., f32::INFINITY, f32::NAN] {
            let bits = value.to_bits();
            assert_eq!(bits.wrapping_add(bits) != 0, value != 0.);
            for frame in [0, 1] {
                assert_eq!((bits | frame) << 1 != 0, value != 0. || frame != 0);
            }
        }
        for other in [
            truth.replace("fld dword", "fild dword"),
            truth.replace("    shl", ".at4:\n    shl"),
            truth.replace("    jz", "    call helper\n    jz"),
            eq.replace("jp .at2", "jp .at3"),
            eq.replace("jne", "je"),
        ] {
            assert_eq!(zero(&other), other);
        }
    }

    // SPEC.md §64.2 – Villkor
    #[test]
    fn boolean_operands_remain_in_order_and_require_proven_representations() {
        let or = OR_FLAGS.join("\n    ");
        let and = AND_VALUE.join("\n    ");
        let src = format!(
            "    movsx eax, byte [esi+9]\n    push eax\n    fild dword [esp]\n    pop eax\n    fild dword [frame_gate]\n    fild dword [frame_trigger]\n    {and}\n    {or}\n    jz .at17\n"
        );
        assert_eq!(
            boolean(&src),
            "    mov al, [esi+9]\n    mov cl, [frame_gate]\n    and cl, [frame_trigger]\n    or al, cl\n    jz .at17\n"
        );
        let input = format!(
            "    fild dword [frame_trigger]\n    movzx ecx, byte [esi+4]\n    fld dword [edi+ecx*4]\n    {or}\n    setnz al\n    movzx eax, al\n"
        );
        assert_eq!(
            boolean(&input),
            "    mov eax, [frame_trigger]\n    movzx ecx, byte [esi+4]\n    or eax, [edi+ecx*4]\n    add eax, eax\n    setnz al\n    movzx eax, al\n"
        );
        for other in [
            src.replace("frame_gate", "frame_note"),
            src.replace("    pop eax", ".at8:\n    pop eax"),
            src.replace("    and al", "    call helper\n    and al"),
            src.replace("jz", "jc"),
            input.replace("fld dword", "fild dword"),
            input.replace("setnz", "setc"),
        ] {
            assert_eq!(boolean(&other), other);
        }
    }
}
