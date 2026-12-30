//! Re-encode the final stored records by actual dispatch target. Logical
//! opcode aliases and wire numbers can both change between layouts.
mod flags;
mod floats;
mod joins;
mod percent;
mod precision;
mod ranges;
mod state;
mod tail;
mod tap;

pub(in crate::export) use percent::candidate as percent_candidate;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Debug)]
struct Node {
    id: usize,
    code: String,
    rows: Vec<Vec<u8>>,
    data: String,
}

const NEXT: &str = "    jmp vm_next\n";
const MIRROR: &str =
    "    push ebp\n    mov ebp, esi\n    sub ebp, patches_data\n    lea ebp, [normalized+ebp*4]\n";

// All reads of the removed columns must already have been replaced.
// Rebase raw operands and both forms of the normalized mirror together.
fn remove(node: &mut Node, at: usize, count: usize) -> bool {
    let Some(width) = node.rows.first().map(Vec::len) else {
        return false;
    };
    if count == 0 || at > width || count > width - at || node.rows.iter().any(|r| r.len() != width)
    {
        return false;
    }
    let Some(code) = rebase(&node.code, width, at, at + count) else {
        return false;
    };
    for row in &mut node.rows {
        row.drain(at..at + count);
    }
    node.code = code;
    true
}

fn rebase(body: &str, width: usize, start: usize, end: usize) -> Option<String> {
    let adjust = |pos: usize, size: usize| {
        let limit = pos.checked_add(size)?;
        if limit > width {
            return None;
        }
        if limit <= start {
            Some(pos)
        } else if pos >= end {
            Some(pos - (end - start))
        } else {
            None
        }
    };
    let mut out = String::new();
    let mirror = body.starts_with(MIRROR);
    let code = body.strip_prefix(MIRROR).unwrap_or(body);
    if mirror {
        out.push_str(MIRROR);
    }
    let code = code.strip_suffix(&format!("    add esi, {width}\n{NEXT}"))?;
    for line in code.lines() {
        if let Some(n) = line.strip_prefix("    syn_normalized ") {
            writeln!(out, "    syn_normalized {}", adjust(n.parse().ok()?, 1)?).ok()?;
            continue;
        }
        let (base, scale) = if line.contains("[esi") {
            ("esi", 1)
        } else if mirror && line.contains("[ebp") {
            ("ebp", 4)
        } else {
            if line.contains("esi") || line.contains("normalized") || line.contains("lods") {
                return None;
            }
            writeln!(out, "{line}").ok()?;
            continue;
        };
        let (before, rest) = line.split_once(&format!("[{base}"))?;
        let (offset, after) = rest.split_once(']')?;
        let n = if offset.is_empty() {
            0
        } else {
            offset.strip_prefix('+')?.parse::<usize>().ok()?
        };
        if n % scale != 0 || before.contains('[') || after.contains('[') {
            return None;
        }
        let size = if scale == 4
            || before.ends_with("byte ")
            || matches!(before.trim(), "mov al," | "mov cl,")
        {
            1
        } else if before.ends_with("dword ") {
            4
        } else if before.ends_with("word ") {
            2
        } else {
            return None;
        };
        let pos = adjust(n / scale, size)? * scale;
        if n == pos {
            writeln!(out, "{line}").ok()?;
        } else {
            writeln!(out, "{before}[{base}+{pos}]{after}").ok()?;
        }
    }
    writeln!(out, "    add esi, {}", width - (end - start)).ok()?;
    out.push_str(NEXT);
    Some(out)
}

#[derive(Default)]
struct Stream<'a> {
    lines: Vec<(&'a str, Vec<u8>)>,
    groups: BTreeMap<usize, Vec<usize>>,
}

fn parse<'a>(header: &str, records: &'a str, player: &str) -> Option<Stream<'a>> {
    let table = player
        .split_once("\nnode_table:\n")?
        .1
        .split_once("node_end:\n")?
        .0;
    let entries = table
        .lines()
        .map(|l| l.strip_prefix("    dd node_"))
        .collect::<Option<Vec<_>>>()?;
    if entries.len() > 255 || header.contains(" equ patches_data") {
        return None;
    }
    let mut ids = BTreeMap::new();
    for line in header.lines().filter_map(|s| s.strip_prefix("%define OP_")) {
        let (key, value) = line.split_once(' ')?;
        let target = if let Some(alias) = value.strip_prefix("OP_") {
            *ids.get(alias)?
        } else {
            *entries.get(value.parse::<usize>().ok()?)?
        };
        ids.insert(key, target);
    }
    let mut stream = Stream::default();
    let mut it = records.lines().peekable();
    while let Some(line) = it.next() {
        let mut row = Vec::new();
        if let Some(op) = line.strip_prefix("    db OP_") {
            let name = *ids.get(op)?;
            if !matches!(name, "active" | "end") {
                stream
                    .groups
                    .entry(name.parse().ok()?)
                    .or_default()
                    .push(stream.lines.len());
            }
            while let Some(args) = it
                .peek()
                .and_then(|s| s.strip_prefix("    db "))
                .filter(|s| !s.starts_with("OP_"))
            {
                for byte in args.split(", ") {
                    row.push(byte.parse().ok()?);
                }
                it.next();
            }
        } else if !line.starts_with("; stack links: ") && !line.starts_with("patch_") {
            return None;
        }
        stream.lines.push((line, row));
    }
    Some(stream)
}

impl Stream<'_> {
    // Measure both sides of each Global boundary. Only its prefix length
    // needs a numeric fixup. NASM resolves the symbolic patch starts.
    fn emit(&self) -> Option<(String, usize, Vec<usize>)> {
        let mut text = String::new();
        let mut bytes = 0;
        let mut start = 0;
        let mut prefixes = Vec::new();
        for (i, (line, row)) in self.lines.iter().enumerate() {
            writeln!(text, "{line}").ok()?;
            if line.starts_with("patch_") {
                if *line != format!("patch_{}:", prefixes.len()) {
                    return None;
                }
                prefixes.push(0);
                start = bytes;
            } else if line.starts_with("    db OP_") {
                bytes += 1 + row.len();
                if *line == "    db OP_END"
                    && self
                        .lines
                        .get(i + 1)
                        .is_some_and(|(next, _)| next.starts_with("    db OP_"))
                {
                    let prefix = prefixes.last_mut()?;
                    if *prefix != 0 {
                        return None;
                    }
                    *prefix = bytes - start;
                }
                for chunk in row.chunks(16) {
                    let values = chunk
                        .iter()
                        .map(u8::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    writeln!(text, "    db {values}").ok()?;
                }
            }
        }
        Some((text, bytes, prefixes))
    }
}

fn eligible(node: &Node) -> bool {
    let width = node.rows[0].len();
    width > 0
        && node.rows.iter().all(|r| r.len() == width)
        && node
            .code
            .ends_with(&format!("    add esi, {width}\n{NEXT}"))
        && node.code.matches("add esi, ").count() == 1
        && ![
            "common_", "tail_", "resume_", "exit_", "lods", "inc esi", "sub esi", "mov esi,",
        ]
        .iter()
        .any(|s| node.code.contains(s))
        && node.code.lines().all(|l| {
            let ins = l.trim();
            if ins.starts_with('j') {
                return ins == "jmp vm_next"
                    || ins
                        .split_once(' ')
                        .is_some_and(|(_, dst)| dst.starts_with('.'));
            }
            l.starts_with("    ") || l.starts_with('.')
        })
}

fn literal(prefix: &str, address: &str) -> Option<u32> {
    let name = address.strip_prefix("[ebx+")?.strip_suffix("-vm_tmp]")?;
    name.strip_prefix("literal_")?.parse::<usize>().ok()?;
    let (_, value) = prefix.split_once(&format!("\n{name}: dd 0x"))?;
    u32::from_str_radix(value.lines().next()?, 16).ok()
}

pub(super) fn transform(
    prefix: &str,
    body: &str,
    facts: &crate::stack::nodes::SlotFacts,
) -> Option<String> {
    let normalized = prefix.contains("%define USE_NORMALIZED 1\n");
    rewrite(prefix, body, |node| {
        floats::optimize(node, normalized);
        flags::optimize(node);
        tail::optimize(node);
        let empty = std::collections::BTreeSet::new();
        let private = if node
            .code
            .strip_prefix(MIRROR)
            .unwrap_or(&node.code)
            .starts_with("    movzx edx, byte [esi]\n")
        {
            facts.private.get(&node.id).unwrap_or(&empty)
        } else {
            &empty
        };
        node.code = precision::optimize(&node.code, prefix);
        state::optimize(node, prefix, private);
        joins::optimize(node);
        ranges::optimize(node, prefix, private, facts.zeroed_groups);
        if facts.zeroed_groups {
            tap::optimize(node, private);
        }
    })
}

fn rewrite(prefix: &str, body: &str, mut optimize: impl FnMut(&mut Node)) -> Option<String> {
    let (header, rest) = prefix.split_once("\npatches_data:\n")?;
    let (records, player) = rest.split_once("patches_end:\n")?;
    let mut stream = parse(header, records, player)?;
    let (_, old_bytes, old_prefixes) = stream.emit()?;
    let mut data = String::new();
    let mut dsp = String::new();
    for block in body.split_inclusive(NEXT) {
        let Some((id, code)) = block
            .strip_prefix("\nnode_")
            .and_then(|s| s.split_once(":\n"))
            .and_then(|(id, code)| Some((id.parse::<usize>().ok()?, code)))
        else {
            dsp.push_str(block);
            continue;
        };
        let Some(indices) = stream.groups.get(&id) else {
            dsp.push_str(block);
            continue;
        };
        let rows = indices.iter().map(|&i| stream.lines[i].1.clone()).collect();
        let mut node = Node {
            id,
            code: code.into(),
            rows,
            data: String::new(),
        };
        if eligible(&node) {
            optimize(&mut node);
        }
        for (&idx, row) in indices.iter().zip(node.rows) {
            stream.lines[idx].1 = row;
        }
        write!(dsp, "\nnode_{id}:\n{}", node.code).ok()?;
        data.push_str(&node.data);
    }
    let (records, bytes, prefixes) = stream.emit()?;
    if bytes > old_bytes || (bytes == old_bytes && dsp == body) {
        return None;
    }
    let mut out = String::new();
    let mut reported = false;
    for line in header.lines() {
        if let Some(n) = line.strip_prefix("; patch-bytes: ") {
            if n.parse::<usize>().ok()? != old_bytes {
                return None;
            }
            writeln!(out, "; patch-bytes: {bytes}").ok()?;
            reported = true;
        } else if line.contains("patches_data") {
            let (reference, suffix) = line.split_once(" - patches_data")?;
            let (dir, id) = reference.trim().split_once(" patch_")?;
            let id = id.parse::<usize>().ok()?;
            let delta = if suffix.is_empty() {
                0
            } else {
                suffix.strip_prefix(" + ")?.parse().ok()?
            };
            if !matches!(dir, "db" | "dw" | "dd") || *old_prefixes.get(id)? != delta {
                return None;
            }
            write!(out, "{reference} - patches_data").ok()?;
            if delta != 0 {
                write!(out, " + {}", prefixes[id]).ok()?;
            }
            out.push('\n');
        } else {
            writeln!(out, "{line}").ok()?;
        }
    }
    if !reported {
        return None;
    }
    write!(
        out,
        "{data}patches_data:\n{records}patches_end:\n{player}{dsp}"
    )
    .ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §66.4 – Integration och verifiering
    #[test]
    fn global_boundary_and_aliased_calls_follow_the_wire_table() {
        let header = "%define OP_END 1
%define OP_NODE_0 2
%define OP_FIRST OP_NODE_0
%define OP_NODE_1 0
%define OP_SECOND OP_NODE_1
; patch-bytes: 14
sections:
    db patch_0 - patches_data + 7
patches_data:
; stack links: 0
patch_0:
    db OP_FIRST
    db 0, 3
    db OP_SECOND
    db 1, 4
    db OP_END
    db OP_FIRST
    db 0, 5
    db OP_SECOND
    db 0, 6
    db OP_END
patches_end:
section .text
node_table:
    dd node_9
    dd node_end
    dd node_9
node_end:
";
        let code = "\nnode_9:\n    test byte [esi+0], 1\n    jz .done\n    movzx ecx, byte [esi+1]\n.done:\n    add esi, 2\n    jmp vm_next\n";
        let transform = |p: &str, c: &str| super::transform(p, c, &Default::default());
        let out = transform(header, code).unwrap();
        assert!(out.contains("; patch-bytes: 11\n"));
        assert!(out.contains("patch_0 - patches_data + 6\n"));
        assert!(out.contains("db OP_SECOND\n    db 1, 4\n"));
        assert_eq!(out.matches("    db 0\n").count(), 3);
        assert_eq!(out.matches("\nnode_9:\n").count(), 1);
        assert!(out.contains("    inc esi\n.done:\n    inc esi\n"));
        assert!(transform(header, &code.replace("jz .done", "jmp eax")).is_none());
        for invalid in [
            header.replace("+ 7", "+ 5"),
            header.replace("14", "13"),
            header.replace("db 0, 6", "db 0"),
            header.replace("db OP_FIRST", "dd OP_FIRST"),
        ] {
            assert!(transform(&invalid, code).is_none());
        }
    }

    // SPEC.md §66.4 – Integration och verifiering
    #[test]
    fn raw_and_normalized_offsets_move_together() {
        let code = format!(
            "{MIRROR}    mov al, [esi+5]\n    fld dword [ebp+24]\n    syn_normalized 7\n    pop ebp\n    add esi, 8\n{NEXT}"
        );
        let rebased = rebase(&code, 8, 2, 5).unwrap();
        assert!(rebased.contains("mov al, [esi+2]\n    fld dword [ebp+12]\n    syn_normalized 4"));
        for read in [
            "fld dword [esi+0]",
            "fld dword [ebp+8]",
            "syn_normalized 3",
            "mov cl, [esi+eax]",
        ] {
            let other = code.replace("mov al, [esi+5]", read);
            assert!(rebase(&other, 8, 2, 5).is_none());
        }
    }
}
