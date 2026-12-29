//! Factor repeated expressions and stores at forward branches within a node.
use super::Node;
use std::collections::BTreeMap;

pub(super) fn optimize(node: &mut Node) {
    if let Some(code) = rewrite(&node.code) {
        node.code = code;
    }
}

// The input is a verified stack plan. In particular every control-flow
// join already has equal incoming depth, even with live signals below ST0.
fn rewrite(code: &str) -> Option<String> {
    let lines: Vec<_> = code.lines().map(str::trim).collect();
    let mut labels = BTreeMap::new();
    for (i, &line) in lines.iter().enumerate() {
        if let Some(name) = line.strip_suffix(':')
            && (!name.starts_with('.') || labels.insert(name, i).is_some())
        {
            return None;
        }
    }
    let mut pred = vec![vec![]; lines.len()];
    for (i, &line) in lines.iter().enumerate() {
        if line == "jmp vm_next" && i + 1 == lines.len() {
            continue;
        }
        if line.starts_with('j') {
            let (op, target) = line.split_once(' ')?;
            let to = *labels.get(target)?;
            if to <= i {
                return None;
            }
            pred[to].push(i);
            if op == "jmp" {
                continue;
            }
        } else if line.starts_with("loop")
            || line.starts_with("ret")
            || line.starts_with("call ") && !line.starts_with("call vm_")
            || matches!(line.split_whitespace().next(), Some("dw" | "dd" | "db"))
        {
            return None;
        }
        pred.get_mut(i + 1)?.push(i);
    }

    let mut out: Vec<_> = code.split_inclusive('\n').map(String::from).collect();
    for i in 0..lines.len() {
        if lines[i].starts_with("mov eax, [frame_") {
            reuse_and(&lines, &pred, &mut out, i);
        }
        if lines[i].starts_with("test byte [esi") {
            compare(&lines, &labels, &pred, &mut out, i);
        }
    }
    // Visit outer joins first, so nested diamonds share a single store.
    for i in (0..lines.len()).rev() {
        if lines[i].ends_with(':') && pred[i].len() > 1 {
            sink_store(&lines, &pred, &mut out, i);
        }
    }
    Some(out.concat())
}

// Restrict changed scratch registers to suffixes that never read their
// previous contents. These three helpers take their sole argument in ST0.
fn dead(lines: &[&str], registers: &[&str]) -> bool {
    lines.iter().all(|&s| {
        if s.ends_with(':')
            || (s.starts_with('j') && !s.starts_with("jecxz") && !s.starts_with("jcxz"))
            || matches!(
                s,
                "call vm_sin" | "call vm_exp2" | "call vm_fract" | "pop ebp"
            )
        {
            return true;
        }
        let op = s.split_whitespace().next().unwrap_or("");
        (op.starts_with('f') || matches!(op, "test" | "add" | "movzx" | "mov" | "cmp"))
            && !s
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|r| registers.contains(&r))
    })
}

fn local(line: &str, op: &str) -> Option<i32> {
    line.strip_prefix(op)?
        .strip_prefix(" dword [edx")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

// The frame inputs are canonical booleans. A conditional reset leaves
// their AND in AL on both paths. Only CL changes after the following OR.
fn reuse_and(lines: &[&str], pred: &[Vec<usize>], out: &mut [String], i: usize) -> Option<()> {
    let [
        load,
        and,
        branch,
        "fldz",
        store,
        label,
        byte,
        mask,
        left,
        right,
        "or al, cl",
        jump,
        ..,
    ] = &lines[i..]
    else {
        return None;
    };
    let a = load.strip_prefix("mov eax, ")?;
    let b = and.strip_prefix("and eax, ")?;
    let c = left.strip_prefix("mov cl, ")?;
    let d = right.strip_prefix("and cl, ")?;
    if !matches!(
        (a, b),
        ("[frame_gate]", "[frame_trigger]") | ("[frame_trigger]", "[frame_gate]")
    ) || !((a, b) == (c, d) || (a, b) == (d, c))
        || branch.strip_prefix("jz ")? != label.strip_suffix(':')?
        || pred[i + 5] != [i + 2, i + 4]
        || !byte.starts_with("mov al, [esi+")
        || !mask.starts_with("and al, ")
        || !jump.starts_with("jz .")
        || !dead(&lines[i + 12..], &["ecx", "cx", "cl", "ch"])
    {
        return None;
    }
    local(store, "fstp")?;
    out[i + 6] = out[i + 6].replace("mov al,", "mov cl,");
    out[i + 7] = out[i + 7].replace("and al,", "and cl,");
    out[i + 8].clear();
    out[i + 9].clear();
    Some(())
}

// A chain of byte tests selects one of several arms. Every arm must
// begin with the same comparison, including the final default arm. No
// instructions except the selector tests run between LAHF and each SAHF.
fn compare(
    lines: &[&str],
    labels: &BTreeMap<&str, usize>,
    pred: &[Vec<usize>],
    out: &mut [String],
    start: usize,
) -> Option<()> {
    if out[start].trim() != lines[start] {
        return None;
    }
    let cmp = lines.get(start + 2..start + 6)?;
    local(cmp[0], "fld")?;
    local(cmp[1], "fld")?;
    if cmp[2..] != ["fucomip st0, st1", "fstp st0"] {
        return None;
    }
    let mut sites = Vec::new();
    let mut p = start;
    loop {
        let next = if lines.get(p)?.starts_with("test byte [esi") {
            let label = lines.get(p + 1)?.strip_prefix("jz ")?;
            let to = *labels.get(label)?;
            if pred[to] != [p + 1] {
                return None;
            }
            p += 2;
            Some(to + 1)
        } else {
            None
        };
        if lines.get(p..p + 4)? != cmp
            || !lines.get(p + 4)?.starts_with("jb .")
            || out[p].is_empty()
            || out[p].trim() != lines[p]
        {
            return None;
        }
        sites.push(p);
        let Some(to) = next else {
            break;
        };
        p = to;
    }
    if !dead(&lines[start..], &["eax", "ax", "ah", "al"]) {
        return None;
    }
    let first = sites[0];
    out[start] = format!("{}    lahf\n{}", out[first..first + 4].concat(), out[start]);
    for p in sites {
        out[p] = "    sahf\n".into();
        for l in &mut out[p + 1..p + 4] {
            l.clear();
        }
    }
    Some(())
}

// Follow only empty edges back from the join. Moving a Float32 pop
// through labels and unconditional jumps cannot cross an alias, change
// the peak stack depth or expose extra precision to another instruction.
fn sink_store(lines: &[&str], pred: &[Vec<usize>], out: &mut [String], join: usize) -> Option<()> {
    let mut pending = pred[join].clone();
    let mut stores = Vec::new();
    while let Some(i) = pending.pop() {
        let line = lines[i];
        if line.ends_with(':') || line.starts_with("jmp .") {
            if pred[i].is_empty() || i == 0 {
                return None;
            }
            pending.extend(&pred[i]);
        } else {
            local(line, "fstp")?;
            if out[i].trim() != line || stores.first().is_some_and(|&other| lines[other] != line) {
                return None;
            }
            stores.push(i);
        }
    }
    if stores.len() < 2 {
        return None;
    }
    out[join] = format!("{}{}", out[join], out[stores[0]]);
    for i in stores {
        out[i].clear();
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §68.2 – Gemensamma uttryck och lagringar
    #[test]
    fn only_reuse_frame_bits_across_a_private_reset() {
        let src = "    mov eax, [frame_trigger]
    and eax, [frame_gate]
    jz .join
    fldz
    fstp dword [edx+4]
.join:
    mov al, [esi+3]
    and al, 32
    mov cl, [frame_gate]
    and cl, [frame_trigger]
    or al, cl
    jz .done
    fld1
    fstp dword [edx-8]
.done:
    jmp vm_next
";
        let result = rewrite(src).unwrap();
        assert!(result.contains(".join:\n    mov cl, [esi+3]\n    and cl, 32\n    or al, cl\n"));
        for bad in [
            format!("    jnz .join\n{src}"),
            src.replace("and cl, [frame_trigger]", "and cl, [frame_gate]"),
            src.replace(".done:", ".done:\n    mov [edx+0], ecx"),
            src.replace("jz .done", "jz .done\n    jecxz .done"),
            src.replace("    fldz", "    xor eax, eax\n    fldz"),
        ] {
            assert_eq!(rewrite(&bad).unwrap(), bad);
        }
    }

    // SPEC.md §68.2 – Gemensamma uttryck och lagringar
    #[test]
    fn compare_once_across_private_arms_only() {
        let cmp =
            "    fld dword [edx-8]\n    fld dword [edx+4]\n    fucomip st0, st1\n    fstp st0\n";
        let src = format!(
            "    test byte [esi+4], 2\n    jz .fallback\n{cmp}    jb .end\n    jmp .end\n.fallback:\n{cmp}    jb .end\n    fld1\n    fstp st0\n.end:\n    jmp vm_next\n"
        );
        let result = rewrite(&src).unwrap();
        assert!(result.starts_with(&format!("{cmp}    lahf\n    test byte [esi+4], 2")));
        assert_eq!(result.matches("    sahf\n    jb .end").count(), 2);
        assert_eq!(result.matches("fucomip").count(), 1);
        for bad in [
            src.replace("    jmp .end\n", ""),
            format!("    jnz .fallback\n{src}"),
            src.replacen("[edx-8]", "[edx+8]", 1),
            src.replace(".end:", ".end:\n    mov ecx, eax"),
            src.replace(".fallback:", ".fallback:\n    mov ah, 0"),
            src.replace(".fallback:", ".fallback:\n    fstp dword [edx+4]"),
        ] {
            assert_eq!(rewrite(&bad).unwrap(), bad);
        }
    }

    // SPEC.md §68.2 – Gemensamma uttryck och lagringar, §68.5 – Integration och verifiering
    #[test]
    fn sink_store_across_nested_empty_edges_before_the_next_operation() {
        let store = "    fstp dword [edx+12]\n";
        let src = format!(
            "    test eax, eax\n    jz .other\n    fldz\n{store}    jmp .final\n.other:\n    test ecx, ecx\n    jz .default\n    fld1\n{store}    jmp .inner\n.default:\n    fld dword [edi+16]\n{store}.inner:\n    jmp .final\n.final:\n    fld dword [edx+12]\n    jmp vm_next\n"
        );
        let result = rewrite(&src).unwrap();
        assert_eq!(result.matches(store).count(), 1);
        assert!(result.contains(&format!(".final:\n{store}    fld dword [edx+12]\n")));
        for bad in [
            src.replacen(store, "    fstp dword [edx+8]\n", 1),
            src.replacen(store, &format!("{store}    mov eax, [edi+ecx*4]\n"), 1),
            format!("    jz .final\n{src}"),
        ] {
            assert!(
                !rewrite(&bad)
                    .unwrap()
                    .contains(&format!(".final:\n{store}"))
            );
        }
        for other in ["jmp eax", "loop .inner", "jmp .unknown", "jmp .other"] {
            assert!(
                rewrite(&src.replace("    jmp vm_next", &format!("    {other}\n    jmp vm_next")))
                    .is_none()
            );
        }
    }
}
