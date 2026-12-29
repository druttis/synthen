//! Shorten scalar state updates within a single generated node.
use super::{MIRROR, Node, literal};
use std::collections::BTreeSet;

const BASE: &str = "    movzx edx, byte [esi]\n    lea edx, [edi+edx*4]\n";

pub(super) fn optimize(node: &mut Node, prefix: &str, private: &BTreeSet<i32>) {
    let cached = node.code.starts_with(MIRROR);
    let code = node.code.strip_prefix(MIRROR).unwrap_or(&node.code);
    let base = code.starts_with(BASE);
    let mut lines: Vec<_> = code.lines().map(str::trim).collect();
    if lines.iter().any(|line| {
        (line.starts_with("call ") && *line != "call vm_exp2")
            || line.starts_with("loop")
            || line.starts_with("ret")
            || (line.starts_with('j')
                && *line != "jmp vm_next"
                && !line
                    .split_once(' ')
                    .is_some_and(|(_, dst)| dst.starts_with('.')))
    }) {
        return;
    }
    if base {
        discard_reset(&mut lines, &node.rows);
    }
    let source = if base && !private.is_empty() {
        select_source(&lines, &node.rows, private)
    } else {
        None
    };
    let mut out = if cached {
        MIRROR.to_owned()
    } else {
        String::new()
    };
    let mut i = 0;
    while i < lines.len() {
        if let Some((start, end, replacement)) = &source
            && *start == i
        {
            for ins in replacement.lines() {
                if !ins.ends_with(':') {
                    out.push_str("    ");
                }
                out.push_str(ins);
                out.push('\n');
            }
            i = *end;
        } else if let Some((n, replacement)) = comparison(&lines, i, cached) {
            out.push_str(&replacement);
            i += n;
        } else if base && let Some(addr) = increment(&lines, i, prefix) {
            out.push_str(&format!("    inc dword {addr}\n"));
            i += 2;
        } else {
            if !lines[i].ends_with(':') {
                out.push_str("    ");
            }
            out.push_str(lines[i]);
            out.push('\n');
            i += 1;
        }
    }
    node.code = out;
}

fn slot(addr: &str) -> Option<i32> {
    let n: i32 = addr.strip_prefix("[edx")?.strip_suffix(']')?.parse().ok()?;
    (n % 4 == 0 && addr == format!("[edx{n:+}]")).then_some(n)
}

// Prove that the relative word is never referenced by a different address
// form in this node. Inspect the actual base and indirect index of every call.
fn unaliased(code: &[&str], rows: &[Vec<u8>], delta: i32) -> Option<()> {
    for (i, &line) in code.iter().enumerate().skip(2) {
        if line.contains("edx") && !line.contains("[edx") {
            return None;
        }
        if !line.contains("edi") {
            continue;
        }
        let (_, operand) = line.split_once("[edi+")?;
        let (index, _) = operand.split_once(']')?;
        let indirect = if index == "ecx*4" {
            Some(
                code[i - 1]
                    .strip_prefix("movzx ecx, byte [esi+")?
                    .strip_suffix(']')?
                    .parse::<usize>()
                    .ok()?,
            )
        } else {
            None
        };
        for row in rows {
            let other = if let Some(offset) = indirect {
                i32::from(*row.get(offset)?) * 4
            } else {
                index.parse().ok()?
            };
            if (i32::from(*row.first()?) * 4).checked_add(delta)? == other {
                return None;
            }
        }
    }
    Some(())
}

// A direct jump from outside this interval would bypass the dominating
// condition. Computed jumps are excluded by the enclosing operand pass.
fn closed_entry(code: &[&str], start: usize, end: usize) -> bool {
    code.iter().enumerate().all(|(i, line)| {
        (start..end).contains(&i)
            || !line.starts_with('j')
            || !line.split_once(' ').is_some_and(|(_, dst)| {
                code[start..end]
                    .iter()
                    .any(|l| l.strip_suffix(':') == Some(dst))
            })
    })
}

fn discard_reset(code: &mut Vec<&str>, rows: &[Vec<u8>]) {
    let [_, _, "fldz", store, rest @ ..] = code.as_slice() else {
        return;
    };
    let Some(addr) = store.strip_prefix("fstp dword ") else {
        return;
    };
    let Some(delta) = slot(addr) else {
        return;
    };
    let Some(end) = rest.iter().position(|l| l.contains(addr)) else {
        return;
    };
    if rest[end] != *store || unaliased(code, rows, delta).is_none() {
        return;
    }
    // Every branch must stay inside the region up to the overwriting store.
    for line in &rest[..end] {
        if line.starts_with('j')
            && !line.split_once(' ').is_some_and(|(_, dst)| {
                rest[..end].iter().any(|l| l.strip_suffix(':') == Some(dst))
            })
        {
            return;
        }
    }
    code.drain(2..4);
}

// Move plain loads ahead of the condition and consume the selected input
// in FADD. The peak depth is unchanged and no arm can modify the inputs.
fn select_source(
    code: &[&str],
    rows: &[Vec<u8>],
    private: &BTreeSet<i32>,
) -> Option<(usize, usize, String)> {
    for (i, w) in code.windows(9).enumerate() {
        let &[
            test,
            branch,
            left,
            store,
            jump,
            otherwise,
            right,
            second,
            join,
        ] = w
        else {
            continue;
        };
        if !test.starts_with("test byte [esi+")
            || !branch.starts_with("jz .")
            || !jump.starts_with("jmp .")
            || store != second
            || otherwise.strip_suffix(':') != branch.strip_prefix("jz ")
            || join.strip_suffix(':') != jump.strip_prefix("jmp ")
            || !closed_entry(code, i + 1, i + 9)
        {
            continue;
        }
        let addr = store.strip_prefix("fstp dword ")?;
        let delta = slot(addr)?;
        if !private.contains(&delta)
            || unaliased(code, rows, delta).is_none()
            || code.iter().filter(|l| l.contains(addr)).count() != 3
        {
            continue;
        }
        let tail = &code[i + 9..];
        let n = tail.iter().position(|s| s.contains(addr))?;
        if n == 0
            || tail[n] != format!("fadd dword {addr}")
            || !tail[..n]
                .iter()
                .all(|l| l.starts_with("fld dword [") || matches!(*l, "fldz" | "fld1" | "fabs"))
        {
            continue;
        }
        if ![left, right]
            .iter()
            .all(|s| s.starts_with("fld dword [edx") || s.starts_with("fld dword [project_data+"))
        {
            continue;
        }
        let result = format!(
            "{}\n{test}\n{branch}\nfadd {}\n{jump}\n{otherwise}\nfadd {}\n{join}",
            tail[..n].join("\n"),
            &left[4..],
            &right[4..]
        );
        return Some((i, i + 9 + n + 1, result));
    }
    None
}

// Equality on entry and no intervening write imply the exact old value.
fn increment<'a>(code: &[&'a str], i: usize, prefix: &str) -> Option<&'a str> {
    let addr = code.get(i + 1)?.strip_prefix("fistp dword ")?;
    slot(addr)?;
    let value = match code[i] {
        "fld1" => 1,
        s => literal(prefix, s.strip_prefix("fild dword ")?)? as i32,
    };
    let guard = format!("cmp dword {addr}, {}", value.checked_sub(1)?);
    let start = code[..i].iter().rposition(|l| *l == guard)?;
    if !code[start + 1].starts_with("jne .") || !closed_entry(code, start + 2, i + 2) {
        return None;
    }
    for line in &code[start + 2..i] {
        if line.contains(addr)
            || line.contains("edi")
            || (line.contains("edx") && !line.contains("[edx"))
        {
            return None;
        }
    }
    Some(addr)
}

// Walk the expression producing the right operand backwards. Stop at
// control flow, unknown effects or any operation using the buried bound.
fn bound(code: &[&str]) -> Option<usize> {
    let mut depth = 1usize;
    let mut i = code.len();
    while i > 0 {
        if i >= 2 && code[i - 2..i] == ["fstp dword [ebx]", "fld dword [ebx]"] {
            i -= 2;
            continue;
        }
        i -= 1;
        let ins = code[i];
        match ins {
            "faddp st1, st0" | "fsubp st1, st0" | "fmulp st1, st0" | "fdivp st1, st0" => depth += 1,
            "fabs" | "fchs" | "call vm_exp2" => (),
            _ if ins.starts_with("fld dword [") || matches!(ins, "fld1" | "fldz") => depth -= 1,
            _ if ins.starts_with("fstp dword [") => depth += 1,
            _ if [
                "fsub dword [",
                "fadd dword [",
                "fmul dword [",
                "fdiv dword [",
                "movzx ecx, byte [esi+",
            ]
            .iter()
            .any(|s| ins.starts_with(s)) =>
            {
                ()
            }
            _ => return None,
        }
        if depth == 0 {
            return Some(i);
        }
    }
    None
}

fn comparison(code: &[&str], i: usize, cached: bool) -> Option<(usize, String)> {
    let (pick, max) = match code[i..] {
        ["fucomi st0, st1", "fcmovbe st0, st1", "fstp st1", ..] => (3, true),
        [
            "fucomi st0, st1",
            "fcmovnb st0, st1",
            "fcmovu st0, st1",
            "fstp st1",
            ..,
        ] => (4, false),
        _ => return None,
    };
    let addr = code.get(i + pick)?.strip_prefix("fst dword ")?;
    let reload = i + pick + 1;
    let length = match code.get(reload..)? {
        ["fldz" | "fld1", ..] => 1,
        [load, "fabs", ..] if cached && load.starts_with("fld dword [ebp+") => 2,
        _ => return None,
    };
    let low = bound(&code[..i])?;
    if code.get(low.checked_sub(length)?..low)? != &code[reload..reload + length] {
        return None;
    }
    let cmp = reload + length;
    let ["fucomip st0, st1", "fstp st0", rest @ ..] = &code[cmp..] else {
        return None;
    };
    let mut output = String::new();
    for ins in &code[i..i + pick] {
        output.push_str(&format!("    {ins}\n"));
    }
    output.push_str(&format!("    fstp dword {addr}\n"));
    // FUCOMI compared raw right against numeric left. On unordered the
    // selection takes the left operand, so the second comparison was equal.
    let branches = if max {
        let dest = rest.first()?.strip_prefix("jb .")?;
        output.push_str(&format!("    ja .{dest}\n"));
        1
    } else {
        let dest = rest.first()?.strip_prefix("jp .")?;
        if rest.get(1)?.strip_prefix("ja .")? != dest {
            return None;
        }
        output.push_str(&format!(
            "    jp .selected_{i}\n    jb .{dest}\n.selected_{i}:\n"
        ));
        2
    };
    Some((cmp + 2 + branches - i, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(body: &str, private: &[i32]) -> String {
        let mut node = Node {
            id: 4,
            code: format!("{BASE}{body}    add esi, 3\n    jmp vm_next\n"),
            rows: vec![vec![6, 0, 9], vec![8, 1, 7]],
            data: String::new(),
        };
        optimize(&mut node, "", &private.iter().copied().collect());
        node.code
    }

    // SPEC.md §68.1 – Jämförelseflaggor och tillstånd
    #[test]
    fn both_clamps_keep_equality_and_unordered_on_the_update_path() {
        for (bound, select, skip, branch) in [
            ("fldz", "fcmovbe st0, st1", "jb .end", "ja .end"),
            (
                "fld1",
                "fcmovnb st0, st1\n    fcmovu st0, st1",
                "jp .end\n    ja .end",
                "jp .selected_",
            ),
        ] {
            let body = format!(
                "    {bound}\n    fld dword [edx+4]\n    fucomi st0, st1\n    {select}\n    fstp st1\n    fst dword [edx+4]\n    {bound}\n    fucomip st0, st1\n    fstp st0\n    {skip}\n.end:\n"
            );
            let result = run(&body, &[]);
            assert!(result.contains(&format!("fstp dword [edx+4]\n    {branch}")));
            if bound == "fld1" {
                assert!(result.contains("jb .end"));
            }
            for other in [
                body.replacen(bound, "fld dword [edx+0]", 1),
                body.replace("    fucomi st0", ".entry:\n    fucomi st0"),
            ] {
                assert!(run(&other, &[]).contains("fucomip"));
            }
        }
    }

    // SPEC.md §68.1 – Jämförelseflaggor och tillstånd
    #[test]
    fn increment_needs_an_unchanged_known_value_on_every_path() {
        let body = "    cmp dword [edx+4], 0\n    jne .end\n.next:\n    fld1\n    fistp dword [edx+4]\n.end:\n";
        assert!(run(body, &[]).contains("inc dword [edx+4]"));
        for bad in [
            body.replace("jne .end", "jne .next"),
            body.replace(", 0", ", 2"),
            body.replace(".next:", ".next:\n    mov [edx+4], eax"),
            format!("    jz .next\n{body}"),
        ] {
            assert!(run(&bad, &[]).contains("fistp"));
        }
    }

    // SPEC.md §68.1 – Jämförelseflaggor och tillstånd
    #[test]
    fn every_row_must_be_disjoint_and_the_second_store_unavoidable() {
        let body = "    fldz\n    fstp dword [edx-8]\n    movzx ecx, byte [esi+2]\n    fld dword [edi+ecx*4]\n    fstp dword [edx-8]\n.end:\n";
        assert!(!run(body, &[]).contains("fldz"));
        for bad in [
            body.replace("edx-8", "edx-4"),
            body.replace("    movzx ecx", "    jz .end\n    movzx ecx"),
            body.replace("[edi+ecx*4]", "[edi+16]"),
        ] {
            assert!(run(&bad, &[]).contains("fldz"));
        }
    }

    // SPEC.md §68.1 – Jämförelseflaggor och tillstånd
    #[test]
    fn fold_only_a_private_single_consumer() {
        let body = "    test byte [esi+1], 1\n    jz .local\n    fld dword [project_data+4]\n    fstp dword [edx+8]\n    jmp .join\n.local:\n    fld dword [edx-12]\n    fstp dword [edx+8]\n.join:\n    fld dword [edx+0]\n    fadd dword [edx+8]\n";
        let result = run(body, &[8]);
        assert!(result.contains("fadd dword [project_data+4]"));
        assert!(result.contains("fadd dword [edx-12]"));
        assert!(run(body, &[]).contains("fstp dword [edx+8]"));
        for bad in [
            format!("{body}    fld dword [edx+8]\n"),
            format!("    jnz .local\n{body}"),
            body.replace("fld dword [edx+0]", "call vm_exp2"),
        ] {
            assert!(run(&bad, &[8]).contains("fstp dword [edx+8]"));
        }
    }
}
