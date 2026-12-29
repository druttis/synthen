//! A branch to the final join skips one byte of the usual ESI advance.
//! Fallthrough keeps the old stride. Prove which edge each row takes before
//! removing its last address, following both edges of runtime conditions.
use super::Node;
use std::collections::BTreeMap;

pub(super) fn optimize(node: &mut Node) {
    let Some((code, short)) = plan(node) else {
        return;
    };
    for (row, omit) in node.rows.iter_mut().zip(short) {
        if omit {
            row.pop();
        }
    }
    node.code = code;
}

fn plan(node: &Node) -> Option<(String, Vec<bool>)> {
    let width = node.rows.first()?.len();
    if width < 2 || node.rows.iter().any(|r| r.len() != width) {
        return None;
    }
    let tail = width - 1;
    let end = format!("    add esi, {width}\n    jmp vm_next\n");
    let body = node.code.strip_suffix(&end)?.strip_suffix('\n')?;
    let (prefix, join) = body.rsplit_once('\n')?;
    let label = join.strip_suffix(':')?;
    if !label.starts_with('.') {
        return None;
    }
    let scaled = prefix.strip_prefix(super::floats::BASE);
    let lines: Vec<_> = scaled.unwrap_or(prefix).lines().map(str::trim).collect();
    let mut labels = BTreeMap::from([(label, lines.len())]);
    for (pc, line) in lines.iter().enumerate() {
        if let Some(name) = line.strip_suffix(':')
            && (!name.starts_with('.') || labels.insert(name, pc).is_some())
        {
            return None;
        }
    }
    let mut ops = Vec::new();
    for (pc, &line) in lines.iter().enumerate() {
        let op = if line.starts_with('j') {
            let (kind, dest) = line.split_once(' ')?;
            let target = *labels.get(dest)?;
            if target <= pc {
                return None;
            }
            match kind {
                "jmp" => Op::Jump(target),
                "jz" | "jnz" => match ops.last() {
                    Some(&Op::Test(offset, mask)) => Op::Flag(target, offset, mask, kind == "jz"),
                    _ => Op::Runtime(target),
                },
                _ => return None,
            }
        } else if let Some(test) = line.strip_prefix("test byte [esi+") {
            let (offset, mask) = test.split_once("], ")?;
            let offset = offset.parse().ok()?;
            if offset >= tail {
                return None;
            }
            Op::Test(offset, mask.parse().ok()?)
        } else if let Some(addr) = line.strip_prefix("movzx ecx, byte [esi+") {
            match addr.strip_suffix(']')?.parse::<usize>().ok()?.cmp(&tail) {
                std::cmp::Ordering::Less => Op::Other,
                std::cmp::Ordering::Equal => Op::Read,
                std::cmp::Ordering::Greater => return None,
            }
        } else if let Some(addr) = line.strip_prefix("fmul dword [esi+") {
            if addr
                .strip_suffix(']')?
                .parse::<usize>()
                .ok()?
                .checked_add(4)?
                > tail
            {
                return None;
            }
            Op::Other
        } else if scaled.is_some() && line.contains("edx") {
            let displacement = line
                .strip_prefix("fmul dword [edx+")?
                .strip_suffix(']')?
                .parse::<usize>()
                .ok()?;
            if displacement % 4 != 0 || displacement / 4 >= tail {
                return None;
            }
            Op::Other
        } else {
            // Only known straight-line operations, no other ESI aliases,
            // calls, implicit cursor advances or access via a second mirror.
            if line.contains("esi")
                || line.contains("patches_data")
                || line.contains("normalized")
                || !(line.ends_with(':')
                    || matches!(
                        line.split_whitespace().next()?,
                        "mov"
                            | "movzx"
                            | "and"
                            | "or"
                            | "add"
                            | "setnz"
                            | "test"
                            | "fld"
                            | "fldz"
                            | "fild"
                            | "fstp"
                            | "fmul"
                            | "fmulp"
                            | "fadd"
                            | "faddp"
                    ))
            {
                return None;
            }
            Op::Other
        };
        ops.push(op);
    }
    if !ops.iter().any(|op| matches!(op, Op::Read)) {
        return None;
    }
    let short: Vec<_> = node
        .rows
        .iter()
        .map(|row| omit(&ops, row))
        .collect::<Option<_>>()?;
    if short.iter().filter(|&&b| b).count() <= 1 {
        return None;
    }
    let advance = if tail == 1 {
        "inc esi".to_owned()
    } else {
        format!("add esi, {tail}")
    };
    Some((
        format!("{prefix}\n    inc esi\n{join}\n    {advance}\n    jmp vm_next\n"),
        short,
    ))
}

enum Op {
    Test(usize, u8),
    Jump(usize),
    Flag(usize, usize, u8, bool),
    Runtime(usize),
    Read,
    Other,
}

fn omit(ops: &[Op], row: &[u8]) -> Option<bool> {
    let mut reachable = vec![false; ops.len() + 1];
    reachable[0] = true;
    let mut read = false;
    let mut skip = false;
    for (pc, op) in ops.iter().enumerate() {
        if !reachable[pc] {
            continue;
        }
        let (target, fallthrough) = match *op {
            Op::Jump(t) => (t, false),
            Op::Flag(t, offset, mask, zero) if (row[offset] & mask == 0) == zero => (t, false),
            Op::Runtime(t) => (t, true),
            _ => {
                read |= matches!(op, Op::Read);
                reachable[pc + 1] = true;
                continue;
            }
        };
        if target == ops.len() {
            skip = true;
        } else {
            reachable[target] = true;
        }
        reachable[pc + 1] |= fallthrough;
    }
    // A row with any runtime path falling through must retain the byte
    // and may never branch around the new INC, even on a path with no read.
    if skip && (read || reachable[ops.len()]) {
        return None;
    }
    Some(skip)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(body: &str) -> Node {
        Node {
            id: 8,
            data: String::new(),
            code: format!(
                "{body}    movzx ecx, byte [esi+1]\n    fld dword [edi+ecx*4]\n.done:\n    add esi, 2\n    jmp vm_next\n"
            ),
            rows: vec![vec![0, 9], vec![1, 13], vec![2, 20], vec![0, 25]],
        }
    }

    // SPEC.md §66.2 – Villkorliga adresser
    #[test]
    fn advance_on_the_selected_path_only() {
        let mut selected = example("    test byte [esi+0], 1\n    jz .done\n");
        optimize(&mut selected);
        assert_eq!(selected.rows, [vec![0], vec![1, 13], vec![2], vec![0]]);
        assert!(
            selected
                .code
                .ends_with("    inc esi\n.done:\n    inc esi\n    jmp vm_next\n")
        );

        let mut default = example(
            "    test byte [esi+0], 1\n    jnz .done\n    test byte [esi+0], 2\n    jnz .done\n",
        );
        optimize(&mut default);
        assert_eq!(default.rows, [vec![0, 9], vec![1], vec![2], vec![0, 25]]);
    }

    // SPEC.md §66.2 – Villkorliga adresser
    #[test]
    fn a_runtime_branch_can_bypass_a_read_without_changing_the_stride() {
        let mut node =
            example("    test byte [esi+0], 1\n    jz .done\n    test eax, eax\n    jz .next\n");
        node.code = node.code.replace(".done:", "    fstp st0\n.next:\n.done:");
        optimize(&mut node);
        assert_eq!(node.rows, [vec![0], vec![1, 13], vec![2], vec![0]]);
        assert!(node.code.contains(".next:\n    inc esi\n.done:"));
    }

    // SPEC.md §66.2 – Villkorliga adresser
    #[test]
    fn all_paths_must_agree_on_the_stride_and_retain_live_reads() {
        let check = "    test byte [esi+0], 1\n    jz .done\n";
        for extra in [
            "    movzx ecx, byte [esi+1]\n",
            "    mov eax, [esi+0]\n",
            "    fmul dword [esi+0]\n",
            "    call helper\n",
            "    jmp eax\n",
            "    jz .done\n",
            "    jz .missing\n",
            ".loop:\n    jnz .loop\n",
            "    inc esi\n",
        ] {
            let mut node = example(&format!("{extra}{check}"));
            let old = node.clone();
            optimize(&mut node);
            assert_eq!(node.code, old.code);
            assert_eq!(node.rows, old.rows);
        }
    }
}
