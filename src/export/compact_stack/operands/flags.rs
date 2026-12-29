//! Share a byte only if every reader of both columns is accounted for.
use super::{MIRROR, Node, remove};

pub(super) fn optimize(node: &mut Node) {
    // Each rule adds at most one short mask instruction. Avoid increasing
    // the displacement of the boolean load by using a low flag column.
    if node.rows.len() < 4 || node.code.contains("mov edx, esi") {
        return;
    }
    let lines: Vec<_> = node.code.lines().map(str::trim).collect();
    let mut seen = std::collections::BTreeSet::new();
    for (i, &line) in lines.iter().enumerate() {
        let Some((flags, mask)) = test(line) else {
            continue;
        };
        if flags >= node.rows[0].len() || !seen.insert(flags) {
            continue;
        }
        if mask == 1
            && lines
                .get(i + 1)
                .is_some_and(|s| s.starts_with("jz .") || s.starts_with("jnz ."))
            && let Some(candidate) = in_base(node, flags)
        {
            *node = candidate;
            return;
        }
        if let Some(candidate) = in_flags(node, flags, &lines) {
            *node = candidate;
            return;
        }
    }
}

fn test(line: &str) -> Option<(usize, u8)> {
    let (offset, mask) = line.strip_prefix("test byte [esi+")?.split_once("], ")?;
    Some((offset.parse().ok()?, mask.parse().ok()?))
}

const BASE: &str = "    movzx edx, byte [esi]\n    lea edx, [edi+edx*4]\n";

fn in_base(node: &Node, flags: usize) -> Option<Node> {
    // At routine entry the caller's arithmetic flags are dead. The mask
    // must execute before the address calculation, without a second entry.
    if flags == 0
        || !node
            .code
            .strip_prefix(MIRROR)
            .unwrap_or(&node.code)
            .starts_with(BASE)
        || node.rows.iter().any(|r| r[0] >= 128 || r[flags] > 1)
    {
        return None;
    }
    // Reuse the offset validator to reject any extra reader of the base,
    // including normalized aliases. Only the known prologue can use it.
    let mut trial = node.clone();
    trial.code = node.code.replacen(BASE, "", 1);
    if !remove(&mut trial, 0, 1) {
        return None;
    }
    let mut out = node.clone();
    out.code = node
        .code
        .replacen(
            "    lea edx, [edi+edx*4]\n",
            "    and edx, 127\n    lea edx, [edi+edx*4]\n",
            1,
        )
        .replacen(
            &format!("    test byte [esi+{flags}], 1\n"),
            "    test byte [esi], 128\n",
            1,
        );
    for row in &mut out.rows {
        row[0] |= row[flags] << 7;
    }
    remove(&mut out, flags, 1).then_some(out)
}

fn in_flags(node: &Node, flags: usize, lines: &[&str]) -> Option<Node> {
    if flags > 127 {
        return None;
    }
    // Ignore only masked reads, and reserve even bits that happen to be
    // clear in every row if a TEST instruction observes them.
    let mut occupied = node.rows.iter().fold(0, |bits, row| bits | row[flags]);
    let mut trial = node.clone();
    trial.code = node
        .code
        .split_inclusive('\n')
        .filter(|line| {
            if let Some((offset, mask)) = test(line.trim())
                && offset == flags
            {
                occupied |= mask;
                return false;
            }
            true
        })
        .collect();
    if occupied == u8::MAX || !remove(&mut trial, flags, 1) {
        return None;
    }
    let bit = 1u8 << occupied.trailing_ones();
    // The local boolean rewrite emits a logical OR consumed only by ZF.
    // AL is scratch at a DSP branch. A value consumer must canonicalize
    // the result immediately, before the packed bit can escape.
    for window in lines.windows(5) {
        let [load, left, right, "or al, cl", consumer] = window else {
            continue;
        };
        if !matches!(*left, "mov cl, [frame_trigger]" | "mov cl, [frame_gate]")
            || !matches!(*right, "and cl, [frame_trigger]" | "and cl, [frame_gate]")
            || !(consumer.starts_with("jz .") || *consumer == "setnz al")
        {
            continue;
        }
        let offset = load
            .strip_prefix("mov al, [esi+")?
            .strip_suffix(']')?
            .parse::<usize>()
            .ok()?;
        if offset == flags
            || node
                .rows
                .iter()
                .any(|row| row.get(offset).is_none_or(|&b| b > 1))
        {
            continue;
        }
        let mut out = node.clone();
        out.code = node.code.replacen(
            &format!("    {load}\n"),
            &format!("    mov al, [esi+{flags}]\n    and al, {bit}\n"),
            1,
        );
        for row in &mut out.rows {
            row[flags] |= row[offset] * bit;
        }
        if remove(&mut out, offset, 1) {
            return Some(out);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(body: &str, rows: &[[u8; 3]]) -> Node {
        Node {
            id: 17,
            code: format!("{body}    add esi, 3\n    jmp vm_next\n"),
            rows: rows.iter().map(|r| r.to_vec()).collect(),
            data: String::new(),
        }
    }

    fn unchanged(mut node: Node) {
        let before = node.clone();
        optimize(&mut node);
        assert_eq!(node.rows, before.rows);
        assert_eq!(node.code, before.code);
    }

    // SPEC.md §66.3 – Flaggor, §66.4 – Integration och verifiering
    #[test]
    fn high_bit_is_masked_before_computing_the_base() {
        let body =
            format!("{BASE}    test byte [esi+1], 1\n    jz .at3\n    syn_normalized 2\n.at3:\n");
        let rows = [[0, 0, 3], [0, 1, 4], [127, 0, 5], [127, 1, 6]];
        let mut node = example(&body, &rows);
        optimize(&mut node);
        assert_eq!(node.rows, [[0, 3], [128, 4], [127, 5], [255, 6]]);
        assert!(node.code.contains("and edx, 127\n    lea edx, [edi+edx*4]"));
        assert!(node.code.contains("test byte [esi], 128"));
        assert!(node.code.contains("syn_normalized 1"));
        assert!(node.code.contains("add esi, 2"));
        for bad in [[128, 0, 0], [1, 2, 0]] {
            let mut other = rows;
            other[2] = bad;
            unchanged(example(&body, &other));
        }
        for extra in [
            "mov al, [esi]",
            "syn_normalized 0",
            "movzx ecx, byte [esi+1]",
        ] {
            unchanged(example(&format!("{body}    {extra}\n"), &rows));
        }
        unchanged(example(&body.replace("jz .at3", "js .at3"), &rows));
    }

    // SPEC.md §66.3 – Flaggor, §66.4 – Integration och verifiering
    #[test]
    fn spare_bit_must_be_unobserved_and_consumed_as_a_boolean() {
        let body = "    test byte [esi+1], 2
    jz .at3
    mov al, [esi+2]
    mov cl, [frame_trigger]
    and cl, [frame_gate]
    or al, cl
    jz .at3
    fldz
    fstp st0
.at3:
";
        let rows = [[1, 0, 1], [1, 1, 0], [1, 1, 1], [1, 0, 0]];
        let mut node = example(body, &rows);
        optimize(&mut node);
        // Bit 0 occurs in a row and bit 1 is tested even when always clear.
        assert_eq!(node.rows, [[1, 4], [1, 1], [1, 5], [1, 0]]);
        assert!(node.code.contains("mov al, [esi+1]\n    and al, 4"));
        assert!(node.code.contains("test byte [esi+1], 2"));
        unchanged(example(body, &[[1, 255, 1]; 4]));
        unchanged(example(body, &[[1, 0, 2]; 4]));
        unchanged(example(&body.replace("or al, cl", "add al, cl"), &rows));
        for extra in ["mov al, [esi+1]", "mov al, [esi+2]", "syn_normalized 1"] {
            unchanged(example(&format!("{body}    {extra}\n"), &rows));
        }
    }
}
