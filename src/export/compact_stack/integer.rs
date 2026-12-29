//! Replace complete, stack-neutral expressions emitted by the node compiler.
//! Labels, calls and unrelated instructions always interrupt a match.

pub(super) fn optimize(source: &str) -> String {
    let lines: Vec<_> = source.split_inclusive('\n').collect();
    let code: Vec<_> = lines.iter().map(|line| line.trim()).collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < lines.len() {
        if let Some((count, lowered)) = lower(&code[i..]) {
            out.push_str(&lowered);
            i += count;
        } else {
            out.push_str(lines[i]);
            i += 1;
        }
    }
    out
}

// We save EAX on the CPU stack. Only accept independent addresses and
// exclude the scratch qword at EBX, whose pre-wrap high half is discarded.
fn memory<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let addr = line.strip_prefix(prefix)?;
    let inner = addr.strip_prefix('[')?.strip_suffix(']')?;
    let base = inner.split(['+', '-']).next()?;
    match base {
        "edi" | "esi" | "edx" | "frame_note" | "frame_gate" | "frame_trigger" | "project_data"
            if inner[base.len()..]
                .bytes()
                .all(|c| matches!(c, b'+' | b'-' | b'0'..=b'9')) =>
        {
            Some(addr)
        }
        "ebx"
            if inner
                .strip_prefix("ebx+literal_")?
                .strip_suffix("-vm_tmp")?
                .parse::<usize>()
                .is_ok() =>
        {
            Some(addr)
        }
        _ => None,
    }
}

fn lower(lines: &[&str]) -> Option<(usize, String)> {
    let left = memory(lines.first()?, "fild dword ")?;
    let tail = &lines[1..];
    if tail.starts_with(&["fistp dword [ebx]", "mov eax, [ebx]"]) {
        // The array index still passes through the original bounds check.
        return Some((3, format!("    mov eax, {left}\n")));
    }
    if let [
        right,
        op,
        "fistp qword [ebx]",
        "fild dword [ebx]",
        store,
        ..,
    ] = tail
        && let Some(right) = memory(right, "fild dword ")
    {
        // Even a signed 32x32 product fits in the x87 significand. The
        // existing reload of the low dword gives exactly x86 wrapping.
        let op = match *op {
            "faddp st1, st0" => "add",
            "fsubp st1, st0" => "sub",
            "fmulp st1, st0" => "imul",
            _ => return None,
        };
        let calc = format!("    mov eax, {left}\n    {op} eax, {right}\n");
        if *store == "fistp dword [ebx]" && lines.get(6) == Some(&"mov eax, [ebx]") {
            return Some((7, calc));
        }
        let dst = memory(store, "fistp dword ")?;
        return Some((
            6,
            format!("    push eax\n{calc}    mov {dst}, eax\n    pop eax\n"),
        ));
    }
    branch(left, tail)
}

fn branch(left: &str, tail: &[&str]) -> Option<(usize, String)> {
    let (cmp, rest) = match tail {
        ["fldz", rest @ ..] => (format!("    cmp dword {left}, 0\n"), rest),
        [load, "push eax", "fild dword [esp]", "pop eax", rest @ ..]
            if memory(load, "movsx eax, byte ").is_some() =>
        {
            (format!("    {load}\n    cmp {left}, eax\n"), rest)
        }
        [right, rest @ ..] => {
            let right = memory(right, "fild dword ")?;
            // POP preserves the comparison flags.
            (
                format!("    push eax\n    mov eax, {left}\n    cmp eax, {right}\n    pop eax\n"),
                rest,
            )
        }
        _ => return None,
    };
    let ["fucomip st0, st1", "fstp st0", jumps @ ..] = rest else {
        return None;
    };
    // Both operands are exact integers, so the unordered arm is unreachable.
    let jumps = match jumps {
        [jp, rest @ ..] if jp.starts_with("jp .") => rest,
        _ => jumps,
    };
    let (jump, target) = jumps.first()?.split_once(' ')?;
    // FUCOMIP compares right against left. CMP above uses source order.
    let signed = match jump {
        "ja" => "jl",
        "jae" => "jle",
        "jb" => "jg",
        "jbe" => "jge",
        "je" | "jne" => jump,
        _ => return None,
    };
    Some((
        tail.len() - jumps.len() + 2,
        format!("{cmp}    {signed} {target}\n"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expression(op: &str, dst: &str) -> String {
        format!(
            "    fild dword [edx-8]\n    fild dword [ebx+literal_1-vm_tmp]\n    {op} st1, st0\n    fistp qword [ebx]\n    fild dword [ebx]\n    fistp dword {dst}\n"
        )
    }

    // SPEC.md §61.2 – Heltalskod
    #[test]
    fn wrap_in_source_order_before_overwriting_the_first_operand() {
        for (src, op) in [("faddp", "add"), ("fsubp", "sub"), ("fmulp", "imul")] {
            assert_eq!(
                optimize(&expression(src, "[edx-8]")),
                format!(
                    "    push eax\n    mov eax, [edx-8]\n    {op} eax, [ebx+literal_1-vm_tmp]\n    mov [edx-8], eax\n    pop eax\n"
                )
            );
        }
    }

    // SPEC.md §61.2 – Heltalskod
    #[test]
    fn checked_index_retains_unsigned_limit_and_miss_path() {
        let check = "    cmp eax, 8\n    jae .miss\n    add eax, ebp\n";
        let index = "    fistp dword [ebx]\n    mov eax, [ebx]\n";
        let src = format!("    fild dword [edi+4]\n{index}{check}");
        assert_eq!(optimize(&src), format!("    mov eax, [edi+4]\n{check}"));
        let sum = expression("faddp", "[ebx]") + "    mov eax, [ebx]\n" + check;
        assert_eq!(
            optimize(&sum),
            format!("    mov eax, [edx-8]\n    add eax, [ebx+literal_1-vm_tmp]\n{check}")
        );
    }

    // SPEC.md §61.3 – Jämförelser och villkor
    #[test]
    fn compare_signed_values_in_source_order() {
        for (jcc, signed) in [
            ("ja", "jl"),
            ("jae", "jle"),
            ("jb", "jg"),
            ("jbe", "jge"),
            ("je", "je"),
            ("jne", "jne"),
        ] {
            let src = format!(
                "    fild dword [edx-8]\n    fild dword [edx+4]\n    fucomip st0, st1\n    fstp st0\n    {jcc} .at5\n.at5:\n"
            );
            let dst = format!(
                "    push eax\n    mov eax, [edx-8]\n    cmp eax, [edx+4]\n    pop eax\n    {signed} .at5\n.at5:\n"
            );
            assert_eq!(optimize(&src), dst);
        }
    }

    // SPEC.md §61.3 – Jämförelser och villkor
    #[test]
    fn signed_byte_and_exact_zero_are_ordered() {
        let src = "    fild dword [edx+0]\n    movsx eax, byte [esi+5]\n    push eax\n    fild dword [esp]\n    pop eax\n    fucomip st0, st1\n    fstp st0\n    jbe .done\n";
        assert_eq!(
            optimize(src),
            "    movsx eax, byte [esi+5]\n    cmp [edx+0], eax\n    jge .done\n"
        );
        let src = "    fild dword [frame_gate]\n    fldz\n    fucomip st0, st1\n    fstp st0\n    jp .off\n    jne .off\n";
        assert_eq!(
            optimize(src),
            "    cmp dword [frame_gate], 0\n    jne .off\n"
        );
        let float = src.replace("fild", "fld");
        assert_eq!(optimize(&float), float);
    }

    // SPEC.md §61.2 – Heltalskod, §61.3 – Jämförelser och villkor
    #[test]
    fn preserve_uncertain_sources_and_interrupted_expressions() {
        let add = expression("faddp", "[edx-4]");
        for src in [
            expression("fdivp", "[edx-4]"),
            expression("fsubp", "[edi+eax*4]"),
            add.replace("edx-8", "esp"),
            add.replace("edx-8", "ebx"),
            add.replace("fild dword [edx", "fld dword [edx"),
            add.replace("    faddp", ".other:\n    faddp"),
            add.replace("    faddp", "    call helper\n    faddp"),
        ] {
            assert_eq!(optimize(&src), src);
        }
    }
}
