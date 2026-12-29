//! Local analysis of counted loops and conditional integer updates.
//! Labels are local to the generated node. Never infer facts across nodes.

fn rewrite(body: &str, rule: fn(&[&str], usize) -> Option<(usize, String)>) -> String {
    let mut out = String::with_capacity(body.len());
    for node in body.split_inclusive("    jmp vm_next\n") {
        let raw: Vec<_> = node.split_inclusive('\n').collect();
        let code: Vec<_> = raw.iter().map(|line| line.trim()).collect();
        // A computed dispatch or jump table can introduce edges invisible
        // to the direct-branch checks in both analyses.
        if code.iter().any(|line| {
            line.split_whitespace()
                .any(|word| matches!(word, "db" | "dw" | "dd" | "dq"))
                || (line.starts_with('j')
                    && *line != "jmp vm_next"
                    && !line.split_once(' ').is_some_and(|(_, dst)| {
                        dst.starts_with('.')
                            && dst[1..]
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    }))
        }) {
            out.push_str(node);
            continue;
        }
        let mut i = 0;
        while i < raw.len() {
            if let Some((count, result)) = rule(&code, i) {
                out.push_str(&result);
                i += count;
            } else {
                out.push_str(raw[i]);
                i += 1;
            }
        }
    }
    out
}

fn slot<'a>(ins: &'a str, prefix: &str) -> Option<&'a str> {
    let addr = ins.strip_prefix(prefix)?;
    let offset = addr
        .strip_prefix("[edx")?
        .strip_suffix(']')?
        .parse::<i32>()
        .ok()?;
    (offset % 4 == 0 && addr == format!("[edx{offset:+}]")).then_some(addr)
}

fn private(code: &[&str], name: &str) -> bool {
    name.starts_with('.')
        && code
            .iter()
            .filter(|s| s.split_once(' ').is_some_and(|(_, dst)| dst == name))
            .count()
            == 1
}

pub(super) fn registers(body: &str) -> String {
    rewrite(body, update)
}

// Keep a single save around the whole diamond, so EAX and the final CMP
// flags survive both edges. Delay the store only past independent reads.
fn update(code: &[&str], i: usize) -> Option<(usize, String)> {
    let [
        "push eax",
        load,
        calc,
        store,
        "pop eax",
        "push eax",
        reload,
        cmp,
        "pop eax",
        jump,
        "push eax",
        again,
        adjust,
        write,
        "pop eax",
        label,
        "push eax",
        last,
        test,
        "pop eax",
        ..,
    ] = code[i..]
    else {
        return None;
    };
    slot(load, "mov eax, ")?;
    let operand = |ins| slot(ins, "add eax, ").or_else(|| slot(ins, "sub eax, "));
    operand(calc)?;
    let dst = slot(reload, "mov eax, ")?;
    let limit = slot(cmp, "cmp eax, ")?;
    let target = jump.strip_prefix("jl ")?;
    if limit == dst
        || operand(adjust)? == dst
        || slot(test, "cmp eax, ")? == dst
        || reload != again
        || reload != last
        || store != format!("mov {dst}, eax")
        || store != write
        || label.strip_suffix(':')? != target
        || !private(code, target)
    {
        return None;
    }
    Some((
        20,
        format!(
            "    push eax\n    {load}\n    {calc}\n    {cmp}\n    {jump}\n    {adjust}\n{label}\n    {store}\n    {test}\n    pop eax\n"
        ),
    ))
}

pub(super) fn loops(body: &str) -> String {
    rewrite(body, counted)
}

// Zero initialization, no second entry, no write to the counter and exactly
// one back edge after INC. The signed limit ensures that INC cannot wrap.
fn counted(code: &[&str], i: usize) -> Option<(usize, String)> {
    let ["fldz", init, label, ..] = code[i..] else {
        return None;
    };
    let index = slot(init, "fistp dword ")?;
    let head = label.strip_suffix(':')?;
    let increment = format!("inc dword {index}");
    let start = i + 3;
    let end = start + code[start..].iter().position(|&s| s == increment)?;
    let bound = code
        .get(end + 1)?
        .strip_prefix(&format!("cmp dword {index}, "))?
        .parse::<i32>()
        .ok()?;
    if bound <= 0 || code.get(end + 2)?.strip_prefix("jl ")? != head || !private(code, head) {
        return None;
    }
    // ECX is scratch at dispatch. Restrict this pass to nodes without
    // descriptor references or uses of the scratch register.
    if code
        .iter()
        .any(|s| s.contains("cx") || s.contains(" cl") || s.contains(" ch"))
    {
        return None;
    }
    let body = &code[start..end];
    for (n, &s) in code.iter().enumerate() {
        if s.starts_with('j') {
            let (_, target) = s.split_once(' ')?;
            let dest = body
                .iter()
                .position(|l| l.strip_suffix(':') == Some(target));
            if let Some(d) = dest {
                if !(start..end).contains(&n) || start + d <= n {
                    return None;
                }
            } else if (start..end).contains(&n) {
                return None;
            }
        }
    }
    // Array storage addressed via the stepped cursor is disjoint from
    // scalar slots. Reject other writes and unknown instructions.
    let mut saved = false;
    for &s in body {
        // A saved EAX must never obscure a cursor at [esp] or span a branch.
        if s == "push eax" && !saved {
            saved = true;
            continue;
        }
        if s == "pop eax" && saved {
            saved = false;
            continue;
        }
        if saved && (s.starts_with(['j', '.']) || s.contains("esp")) {
            return None;
        }
        match s.split_once(' ').map_or(s, |(op, _)| op) {
            "mov" if s.starts_with("mov [") => {
                if slot(s.strip_suffix(", eax")?, "mov ")? == index {
                    return None;
                }
            }
            "fstp" | "fistp" | "fst" | "fist" => {
                let (_, addr) = s.split_once(' ')?;
                if !matches!(addr, "st0" | "qword [ebx]" | "dword [ebx]")
                    && !addr.starts_with("dword [edi+eax*4+")
                    && slot(addr, "dword ")? == index
                {
                    return None;
                }
            }
            "mov" | "movsx" | "movzx" | "xor" | "add" | "imul" | "sub"
                if s.split_once(' ')?.1.split(',').next()? == "eax" => {}
            "cmp" | "test" | "fld" | "fild" | "fldz" | "fld1" | "fxch" | "fabs" | "fchs"
            | "fmul" | "fmulp" | "fadd" | "faddp" | "fsubp" | "fdivp" => {}
            op if op.starts_with('j') || (op.starts_with('.') && op.ends_with(':')) => {}
            _ => return None,
        }
    }
    if saved {
        return None;
    }
    let mut output = format!("    fldz\n    {init}\n{label}\n    mov ecx, {index}\n");
    let cursor = if body.contains(&"add eax, [esp]") {
        "[esp]"
    } else {
        "ebp"
    };
    output.push_str(&format!("    add ecx, {cursor}\n"));
    let mut pos = 0;
    let mut used = false;
    while pos < body.len() {
        if let Some((len, text)) = read(code, &body[pos..], index, bound, cursor)
            .or_else(|| write(code, &body[pos..], index, bound, cursor))
        {
            output.push_str(&text);
            used = true;
            pos += len;
        } else {
            if !body[pos].ends_with(':') {
                output.push_str("    ");
            }
            output.push_str(body[pos]);
            output.push('\n');
            pos += 1;
        }
    }
    used.then_some((end - i, output))
}

fn access(code: &[&str], lines: &[&str], bound: i32, cursor: &str) -> Option<String> {
    let [cmp, branch, add, op, ..] = lines else {
        return None;
    };
    let miss = branch.strip_prefix("jae ")?;
    if cmp.strip_prefix("cmp eax, ")?.parse::<i32>().ok()? < bound
        || *add != format!("add eax, {cursor}")
        || !private(code, miss)
    {
        return None;
    }
    let (_, offset) = op.split_once(" dword [edi+eax*4+")?;
    offset.strip_suffix(']')?.parse::<u32>().ok()?;
    Some(format!("[edi+ecx*4+{offset}"))
}

// EAX is scratch after a complete x87::array sequence. Its value originally
// depended on whether the array index was in range.
fn read(
    code: &[&str],
    lines: &[&str],
    index: &str,
    bound: i32,
    cursor: &str,
) -> Option<(usize, String)> {
    let [load, _, branch, _, op, jmp, miss, "fldz", done, ..] = lines else {
        return None;
    };
    let dest = jmp.strip_prefix("jmp ")?;
    if slot(load, "mov eax, ")? != index
        || miss.strip_suffix(':')? != branch.strip_prefix("jae ")?
        || done.strip_suffix(':')? != dest
        || !private(code, dest)
    {
        return None;
    }
    let addr = access(code, &lines[1..], bound, cursor)?;
    let (ins, _) = op.split_once(' ')?;
    if ins == "fild"
        && let Some(dst) = lines.get(9).and_then(|s| slot(s, "fistp dword "))
    {
        return Some((10, format!("    mov eax, {addr}\n    mov {dst}, eax\n")));
    }
    matches!(ins, "fld" | "fild").then(|| (9, format!("    {ins} dword {addr}\n")))
}

// Only remove the buried index when the expression above it is a
// self-contained one-result x87 expression. Only proven reads may branch.
fn write(
    code: &[&str],
    lines: &[&str],
    index: &str,
    bound: i32,
    cursor: &str,
) -> Option<(usize, String)> {
    if slot(lines.first()?, "fild dword ")? != index {
        return None;
    }
    let mut pos = 1;
    let mut depth = 0usize;
    let mut expr = String::new();
    loop {
        let line = *lines.get(pos)?;
        if let Some((count, text)) = read(code, &lines[pos..], index, bound, cursor) {
            if count != 9 {
                return None;
            }
            depth += 1;
            expr.push_str(&text);
            pos += count;
            continue;
        }
        match line {
            "fxch st1" if depth == 1 => break,
            "fld1" | "fldz" => depth += 1,
            s if s.starts_with("fld dword ") || s.starts_with("fild dword ") => depth += 1,
            "fabs" | "fchs" | "fmul st0, st0" if depth > 0 => {}
            s if depth > 0 && (s.starts_with("fadd dword ") || s.starts_with("fmul dword ")) => {}
            "fmulp st1, st0" | "faddp st1, st0" | "fsubp st1, st0" if depth >= 2 => depth -= 1,
            "fstp dword [ebx]" | "fistp qword [ebx]" if depth > 0 => depth -= 1,
            _ => return None,
        }
        expr.push_str(&format!("    {line}\n"));
        pos += 1;
    }
    let [
        _,
        "fistp dword [ebx]",
        "mov eax, [ebx]",
        _,
        branch,
        _,
        op,
        miss,
        "fstp st0",
        ..,
    ] = &lines[pos..]
    else {
        return None;
    };
    if miss.strip_suffix(':')? != branch.strip_prefix("jae ")? {
        return None;
    }
    let addr = access(code, &lines[pos + 3..], bound, cursor)?;
    let (ins, _) = op.split_once(' ')?;
    if ins == "fist"
        && let [
            src,
            "fld1",
            "faddp st1, st0",
            "fistp qword [ebx]",
            "fild dword [ebx]",
        ] = &lines[1..pos]
        && let Some(src) = slot(src, "fild dword ")
    {
        return Some((
            pos + 9,
            format!("    mov eax, {src}\n    inc eax\n    mov {addr}, eax\n"),
        ));
    }
    if !matches!(ins, "fst" | "fist") {
        return None;
    }
    Some((pos + 9, format!("{expr}    {ins}p dword {addr}\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §64.3 – Index och register
    const LOOP: &str = "    fldz
    fistp dword [edx+4]
.head:
    fild dword [edx+4]
    mov eax, [edx+4]
    cmp eax, 4
    jae .miss1
    add eax, ebp
    fld dword [edi+eax*4+32]
    jmp .read
.miss1:
    fldz
.read:
    fld1
    faddp st1, st0
    fxch st1
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, 3
    jae .miss2
    add eax, ebp
    fst dword [edi+eax*4+64]
.miss2:
    fstp st0
    inc dword [edx+4]
    cmp dword [edx+4], 3
    jl .head
";

    #[test]
    fn proves_bounds_per_access_and_checks_expression_depth() {
        let out = loops(LOOP);
        assert_eq!(out.matches("add ecx, ebp").count(), 1);
        assert!(out.contains(
            "fld dword [edi+ecx*4+32]\n    fld1\n    faddp st1, st0\n    fstp dword [edi+ecx*4+64]"
        ));
        assert!(!out.contains("jae"));
        let short = loops(&LOOP.replace("cmp eax, 3", "cmp eax, 2"));
        assert!(short.contains("jae .miss2"));
        assert!(!short.contains("jae .miss1"));
        let shallow = loops(&LOOP.replace("    fld1\n", ""));
        assert!(shallow.contains("jae .miss2"));
    }

    #[test]
    fn rejects_external_edges_clobbers_and_unproven_ranges() {
        for unsafe_loop in [
            format!("    jz .read\n{LOOP}"),
            format!("    jz .head\n{LOOP}"),
            format!("    jmp eax\n{LOOP}"),
            format!("    dw .head - .base\n{LOOP}"),
            LOOP.replace("add eax, ebp", "push eax\n    add eax, [esp]\n    pop eax"),
            LOOP.replace(".head:", ".head:\n    mov [edx+4], eax"),
            LOOP.replace(".head:", ".head:\n    call helper"),
            LOOP.replace(".head:", ".head:\n    mov ecx, eax"),
            LOOP.replace(".head:", ".head:\n    push eax"),
            LOOP.replace("], 3", "], 0"),
            LOOP.replace("], 3", "], 5"),
            LOOP.replace("jl .head", "jle .head"),
        ] {
            assert_eq!(loops(&unsafe_loop), unsafe_loop);
        }
    }

    // SPEC.md §64.3 – Index och register
    #[test]
    fn preserve_eax_across_both_paths_and_reject_aliases() {
        let cmp = "    push eax\n    mov eax, [edx-4]\n    cmp eax, [edx+8]\n    pop eax\n";
        let code = format!(
            "    push eax\n    mov eax, [edx+0]\n    add eax, [edx+4]\n    mov [edx-4], eax\n    pop eax\n{cmp}    jl .join\n    push eax\n    mov eax, [edx-4]\n    sub eax, [edx+8]\n    mov [edx-4], eax\n    pop eax\n.join:\n{cmp}"
        );
        let out = registers(&code);
        assert_eq!(out.matches("push eax").count(), 1);
        assert!(out.ends_with(".join:\n    mov [edx-4], eax\n    cmp eax, [edx+8]\n    pop eax\n"));
        for unsafe_code in [
            code.replace("[edx+8]", "[edx-4]"),
            code.replace("sub eax, [edx+8]", "sub eax, [edx-4]"),
            format!("    jz .join\n{code}"),
            format!("    jmp [eax]\n{code}"),
            format!("    dw .join - .base\n{code}"),
        ] {
            assert_eq!(registers(&unsafe_code), unsafe_code);
        }
    }
}
