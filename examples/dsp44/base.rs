//! Bind a shared kernel's first displacement once. Only accept the closed
//! instruction language emitted by export/outline/kernels.rs.
use std::fmt::Write;

fn access(lines: &[&str]) -> Option<(&'static str, String)> {
    let ["push eax", "mov eax, [esp+8]", op, "pop eax", ..] = lines else {
        return None;
    };
    let (kind, addr) = op.strip_suffix(']')?.split_once(" dword [")?;
    if !matches!(kind, "fld" | "fild" | "fstp" | "fst" | "fistp" | "inc") {
        return None;
    }
    for reg in ["edi", "edx"] {
        if let Some(delta) = addr.strip_prefix(reg).and_then(|a| a.strip_prefix("+eax"))
            && delta.starts_with(['+', '-'])
            && delta.parse::<i32>().is_ok()
        {
            return Some((reg, format!("{kind} dword [ebp{delta}]")));
        }
    }
    None
}

fn displacement<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let d = line.strip_prefix(prefix)?.strip_suffix(']')?;
    (d.starts_with(['+', '-']) && d.parse::<i32>().is_ok()).then_some(d)
}

fn secondary(line: &str, prefix: &str, size: usize) -> Option<usize> {
    let slot = line
        .strip_prefix(prefix)?
        .strip_suffix(']')?
        .parse::<usize>()
        .ok()?;
    (slot >= 12 && slot <= size + 4 && slot.is_multiple_of(4)).then(|| slot + 4)
}

fn kernel(lines: &[&str]) -> Option<String> {
    let (ret, body) = lines.split_last()?;
    let size = ret.strip_prefix("ret ")?.parse::<usize>().ok()?;
    if !(4..=24).contains(&size) || !size.is_multiple_of(4) {
        return None;
    }
    let mut reg = None;
    let mut count = 0;
    let mut out = String::new();
    let mut rest = body;
    while let Some((&line, tail)) = rest.split_first() {
        if let Some((base, instruction)) = access(rest) {
            if reg.replace(base).is_some_and(|old| old != base) {
                return None;
            }
            writeln!(out, "    {instruction}").unwrap();
            count += 1;
            rest = &rest[4..];
            continue;
        }
        // A secondary argument is addressed past a temporary save and the
        // return address. The new EBP save adds one more word.
        if let ["push eax", load, op, "pop eax", ..] = rest
            && let Some(slot) = secondary(load, "mov eax, [esp+", size)
        {
            if let Some(delta) = displacement(op, "lea ecx, [ebp+eax") {
                let delta = if delta == "+0" { "" } else { delta };
                writeln!(out,"    mov ecx, [esp]\n    push eax\n    mov eax, [esp+{slot}]\n    lea ecx, [ecx+eax{delta}]\n    pop eax").unwrap();
            } else if [
                "movzx ecx, byte [esi+eax",
                "fld dword [esi+eax",
                "fld dword [edx+eax",
                "fld dword [edi+eax",
            ]
            .iter()
            .any(|prefix| displacement(op, prefix).is_some())
            {
                writeln!(
                    out,
                    "    push eax\n    mov eax, [esp+{slot}]\n    {op}\n    pop eax"
                )
                .unwrap();
            } else {
                return None;
            }
            rest = &rest[4..];
            continue;
        }
        if let ["push ecx", load, "lea ecx, [edi+ecx]", op, "pop ecx", ..] = rest
            && let Some(slot) = secondary(load, "mov ecx, [esp+", size)
            && ["fld dword [ecx+eax*4", "fst dword [ecx+eax*4"]
                .iter()
                .any(|prefix| displacement(op, prefix).is_some())
        {
            writeln!(out,"    push ecx\n    mov ecx, [esp+{slot}]\n    lea ecx, [edi+ecx]\n    {op}\n    pop ecx").unwrap();
            rest = &rest[5..];
            continue;
        }
        rest = tail;
        if line.starts_with('.') && line.ends_with(':') {
            writeln!(out, "{line}").unwrap();
            continue;
        }
        if let Some((op, target)) = line.split_once(' ')
            && matches!(
                op,
                "ja" | "jae" | "jb" | "jbe" | "je" | "jne" | "jmp" | "jp" | "jz" | "jnz"
            )
        {
            if !target.starts_with('.')
                || !body
                    .iter()
                    .any(|label| label.strip_suffix(':') == Some(target))
            {
                return None;
            }
        } else if line == "add ecx, ebp" {
            out.push_str("    add ecx, [esp]\n");
            continue;
        } else if let Some((op, offset)) =
            line.strip_suffix(']').and_then(|s| s.split_once("[esp+"))
        {
            let offset = offset.parse::<usize>().ok()?;
            if !matches!(op, "fild dword " | "fld dword " | "cmp eax, ")
                || offset > size
                || offset == 0
                || !offset.is_multiple_of(4)
            {
                return None;
            }
            writeln!(out, "    {op}[esp+{}]", offset + 4).unwrap();
            continue;
        } else if line.contains("esp")
            || line.contains("ebp")
            || !(matches!(
                line,
                "mov eax, [ebx]"
                    | "add eax, [ecx]"
                    | "cmp eax, [ecx+4]"
                    | "imul ecx, 9"
                    | "fabs"
                    | "fld1"
                    | "fldz"
                    | "faddp st1, st0"
                    | "fsubp st1, st0"
                    | "fmulp st1, st0"
                    | "fdivp st1, st0"
                    | "fucomip st0, st1"
                    | "fxch st1"
                    | "fstp st0"
                    | "fistp qword [ebx]"
            ) || line
                .strip_prefix("syn_normalized ")
                .is_some_and(|s| s.parse::<u32>().is_ok())
                || line.split_once('[').is_some_and(|(op, addr)| {
                    matches!(
                        op,
                        "fld dword "
                            | "fild dword "
                            | "fstp dword "
                            | "fst dword "
                            | "fistp dword "
                            | "inc dword "
                            | "movzx ecx, byte "
                    ) && addr.ends_with(']')
                        && !addr.contains([';', ':', ' '])
                }))
        {
            return None;
        }
        writeln!(out, "    {line}").unwrap();
    }
    if count < 3 {
        return None;
    }
    let base = reg?;
    Some(format!(
        "    push ebp\n    mov ebp, [esp+8]\n    lea ebp, [{base}+ebp]\n{out}    pop ebp\n    {ret}\n"
    ))
}

pub fn transform(src: &str) -> String {
    let lines: Vec<_> = src.lines().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        writeln!(out, "{line}").unwrap();
        i += 1;
        if let Some(label) = line.strip_suffix(':')
            && label
                .strip_prefix("kernel_")
                .is_some_and(|s| s.parse::<usize>().is_ok())
            && !src.contains(&format!("{label}."))
            && let Some(n) = lines[i..]
                .iter()
                .take(512)
                .position(|s| s.trim().starts_with("ret "))
            && let Some(replacement) = kernel(
                &lines[i..=i + n]
                    .iter()
                    .map(|s| s.trim())
                    .collect::<Vec<_>>(),
            )
        {
            out.push_str(&replacement);
            i += n + 1;
        }
    }
    if !src.ends_with('\n') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> String {
        let mut src = String::from("kernel_3:\n    ja .end\n");
        for op in [
            "fld dword [edx+eax-8]",
            "fstp dword [edx+eax+4]",
            "inc dword [edx+eax+0]",
        ] {
            writeln!(
                src,
                "    push eax\n    mov eax, [esp+8]\n    {op}\n    pop eax"
            )
            .unwrap()
        }
        src + "    fild dword [esp+8]\n    add ecx, ebp\n.end:\n    ret 12\n"
    }

    // SPEC.md §44.1 – Implicit arbetsbas
    #[test]
    fn one_base_preserves_relative_offsets_arguments_and_array_table() {
        let result = transform(&fixture());
        assert_eq!(result.matches("mov ebp, [esp+8]").count(), 1);
        assert!(result.contains("lea ebp, [edx+ebp]\n    ja .end"));
        assert!(
            result.contains("fld dword [ebp-8]\n    fstp dword [ebp+4]\n    inc dword [ebp+0]")
        );
        assert!(result.ends_with(
            "fild dword [esp+12]\n    add ecx, [esp]\n.end:\n    pop ebp\n    ret 12\n"
        ));
        assert_eq!(transform(&result), result);
    }

    // SPEC.md §44.1 – Implicit arbetsbas
    #[test]
    fn unknown_dependencies_keep_original() {
        let s = fixture();
        for unsafe_case in [
            s.replacen("edx", "edi", 1),
            s.replace("ja .end", "ja .outside"),
            s.replace("add ecx, ebp", "mov edx, eax"),
            s.replace("add ecx, ebp", "call external"),
            s.replace("ret 12", "ret 4"),
            format!("jmp kernel_3.end\n{s}"),
        ] {
            assert_eq!(transform(&unsafe_case), unsafe_case);
        }
    }

    // SPEC.md §44.1 – Implicit arbetsbas
    #[test]
    fn secondary_address_uses_saved_array_base_and_shifted_argument() {
        let src = fixture().replace(
            "add ecx, ebp",
            "push eax\n    mov eax, [esp+16]\n    lea ecx, [ebp+eax-12]\n    pop eax",
        );
        assert!(transform(&src).contains("mov ecx, [esp]\n    push eax\n    mov eax, [esp+20]\n    lea ecx, [ecx+eax-12]\n    pop eax"));
        let invalid = src.replace("[esp+16]", "[esp+20]");
        assert_eq!(transform(&invalid), invalid);
        assert_eq!(transform("node_0:\n    ret"), "node_0:\n    ret");
    }
}
