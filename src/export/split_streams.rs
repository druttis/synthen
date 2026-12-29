//! Split canonical patch records after specialization. Keep all operands
//! (including ACTIVE's variable list) in ESI order for the normalized mirror.
use super::OpcodeOrder;
use std::{collections::BTreeMap, fmt::Write};

const FETCH: &str = "vm_next:
    movzx eax, byte [esi]
    inc esi
    jmp [node_table + eax*4]";

// The caller saves all registers. EBP is still the array cursor, so keep
// the independent opcode cursor just below vm_run's return address.
const SPLIT_FETCH: &str = "vm_next:
    mov ecx, [esp+4]
    movzx eax, byte [opcodes_data + ecx]
    inc dword [esp+4]
    jmp [node_table + eax*4]";

struct Segment<'a> {
    code: usize,
    args: Vec<u8>,
    links: Option<&'a str>,
}

pub(super) fn split(source: &str, order: OpcodeOrder) -> Option<String> {
    if source.contains(" equ patches_data") {
        return None;
    }
    // The included player template can use CRLF on Windows.
    let canonical = source.replace("\r\n", "\n");
    let (header, rest) = canonical.split_once("\npatches_data:\n")?;
    let (records, player) = rest.split_once("patches_end:\n")?;
    let (before, table) = player.split_once("\nnode_table:\n")?;
    let (table, body) = table.split_once("node_end:\n")?;
    let entries: Vec<_> = table.lines().collect();
    if !body.contains(FETCH) || !before.contains("    call vm_run\n") || entries.len() > 255 {
        return None;
    }

    // Numeric defines occur in logical order. Aliases still point to
    // those defines when the wire IDs change after stream interning.
    let mut ids = BTreeMap::new();
    let mut definitions = Vec::new();
    for line in header.lines().filter(|l| l.starts_with("%define OP_")) {
        let (name, value) = line.strip_prefix("%define ")?.split_once(' ')?;
        let id = if let Ok(wire) = value.parse::<usize>() {
            let id = definitions.len();
            definitions.push((name, *entries.get(wire)?));
            id
        } else {
            *ids.get(value)?
        };
        ids.insert(name, id);
    }
    if definitions.len() != entries.len() || ids.get("OP_END") != Some(&0) {
        return None;
    }

    let mut pool = BTreeMap::new();
    let mut histogram = vec![0usize; definitions.len()];
    let mut opcodes = String::new();
    let mut code_bytes = 0;
    let mut segments = Vec::new();
    let mut lines = records.lines().peekable();
    let mut patches = 0;
    while let Some(comment) = lines.next() {
        comment.strip_prefix("; stack links: ")?;
        if lines.next()? != format!("patch_{patches}:") {
            return None;
        }
        patches += 1;
        let mut links = Some(comment);
        loop {
            let mut code = Vec::new();
            let mut args = Vec::new();
            loop {
                let item = lines.next()?.strip_prefix("    db ")?;
                if item.starts_with("OP_") {
                    code.push(item);
                    if item == "OP_END" {
                        break;
                    }
                } else {
                    for byte in item.split(", ") {
                        args.push(byte.parse::<u8>().ok()?);
                    }
                }
            }
            let mut offset = code_bytes;
            if let Some(&shared) = pool.get(&code) {
                offset = shared;
            } else {
                for &op in &code {
                    histogram[*ids.get(op)?] += 1;
                    writeln!(opcodes, "    db {op}").unwrap();
                }
                code_bytes += code.len();
                pool.insert(code, offset);
            }
            segments.push(Segment {
                code: offset,
                args,
                links,
            });
            if lines.peek().is_none_or(|line| line.starts_with(';')) {
                break;
            }
            // A second entry in this patch is the voice after Global.
            links.take()?;
        }
    }

    // Each entry starts with an index into the shared opcode stream. A
    // section's existing patch reference now points to this index.
    let (width, directive, size) = match segments.iter().map(|s| s.code).max()? {
        0..=255 => (1, "db", "byte"),
        256..=65535 => (2, "dw", "word"),
        _ => return None,
    };
    let mut data = String::new();
    let mut offsets = Vec::new();
    let mut bytes = 0;
    for segment in segments {
        if let Some(comment) = segment.links {
            writeln!(data, "{comment}\npatch_{}:", offsets.len()).unwrap();
            offsets.push((bytes, 0));
        } else {
            let (start, delta) = offsets.last_mut()?;
            *delta = bytes - *start;
        }
        writeln!(data, "    {directive} {}", segment.code).unwrap();
        bytes += width + segment.args.len();
        for chunk in segment.args.chunks(16) {
            let values: Vec<_> = chunk.iter().map(u8::to_string).collect();
            writeln!(data, "    db {}", values.join(", ")).unwrap();
        }
    }
    let mut logical: Vec<_> = (0..definitions.len()).collect();
    match order {
        OpcodeOrder::Original => (),
        OpcodeOrder::Ascending => logical.sort_by_key(|&i| histogram[i]),
        OpcodeOrder::Descending => logical.sort_by_key(|&i| std::cmp::Reverse(histogram[i])),
    }
    let mut wires = BTreeMap::new();
    let mut table = String::new();
    for (wire, id) in logical.into_iter().enumerate() {
        let (name, entry) = definitions[id];
        wires.insert(name, wire);
        writeln!(table, "{entry}").unwrap();
    }
    let mut out = String::new();
    for line in header.lines() {
        if let Some((name, _)) = line
            .strip_prefix("%define ")
            .and_then(|s| s.split_once(' '))
            && let Some(id) = wires.get(name)
        {
            writeln!(out, "%define {name} {id}").unwrap();
        } else if line.starts_with("; opcode-histogram:") {
            out.push_str("; opcode-histogram:");
            for (id, count) in histogram.iter().enumerate() {
                write!(out, " {id}={count}").unwrap();
            }
            out.push('\n');
        } else if line.starts_with("; patch-bytes:") {
            writeln!(out, "; patch-bytes: {}", bytes + code_bytes).unwrap();
            writeln!(out, "; opcode-bytes: {code_bytes}").unwrap();
        } else if let Some((reference, suffix)) = line.split_once(" - patches_data") {
            let (dir, id) = reference.trim().split_once(" patch_")?;
            let &(start, delta) = offsets.get(id.parse::<usize>().ok()?)?;
            let limit = match dir {
                "db" => u8::MAX as usize,
                "dw" => u16::MAX as usize,
                "dd" => u32::MAX as usize,
                _ => return None,
            };
            if start + delta > limit || suffix.is_empty() != (delta == 0) {
                return None;
            }
            write!(out, "{reference} - patches_data").unwrap();
            if delta != 0 {
                write!(out, " + {delta}").unwrap();
            }
            out.push('\n');
        } else {
            writeln!(out, "{line}").unwrap();
        }
    }
    let call = format!(
        "    movzx eax, {size} [esi]\n    add esi, {width}\n    push eax\n    call vm_run\n    pop eax\n"
    );
    let before = before.replace("    call vm_run\n", &call);
    let body = body.replace(FETCH, SPLIT_FETCH);
    write!(out, "opcodes_data:\n{opcodes}patches_data:\n{data}patches_end:\n{before}\nnode_table:\n{table}node_end:\n{body}").unwrap();
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> String {
        format!(
            "%define OP_END 1
%define OP_NODE_0 0
%define OP_DRIVE OP_NODE_0
%define OP_ACTIVE 2
; opcode-histogram: 0=3 1=4 2=2
; patch-bytes: 18
sections:
    db patch_0 - patches_data + 5
    db patch_1 - patches_data
patches_data:
; stack links: 0
patch_0:
    db OP_DRIVE
    db 44
    db OP_DRIVE
    db 42
    db OP_END
    db OP_DRIVE
    db 255
    db OP_ACTIVE
    db 0, 7
    db OP_END
; stack links: 0
patch_1:
    db OP_DRIVE
    db 12
    db OP_ACTIVE
    db 1, 5, 6
    db OP_END
patches_end:
    call vm_run
    ret
node_table:
    dd node_0
    dd node_end
    dd node_active
node_end:
    ret
vm_run:
{FETCH}
"
        )
    }

    // SPEC.md §54.3 – Separata strömmar, §35.7 – Exportlokala opkoder och packning
    #[test]
    fn shared_voice_code_retains_distinct_operands_after_global() {
        for order in OpcodeOrder::ALL {
            let asm = split(&example(), order).unwrap();
            assert!(asm.contains("db patch_0 - patches_data + 3\n"));
            assert!(
                asm.contains("patch_0:\n    db 0\n    db 44, 42\n    db 3\n    db 255, 0, 7\n")
            );
            assert!(asm.contains("patch_1:\n    db 3\n    db 12, 1, 5, 6\n"));
            assert!(asm.contains("; opcode-histogram: 0=2 1=3 2=1\n; patch-bytes: 18\n"));
            assert_eq!(asm.matches("    db OP_END\n").count(), 2);
            let table = asm.split_once("\nnode_table:\n").unwrap().1;
            let entries: Vec<_> = table.lines().take(3).collect();
            for (name, entry) in [
                ("END", "node_end"),
                ("NODE_0", "node_0"),
                ("ACTIVE", "node_active"),
            ] {
                let id = asm
                    .split_once(&format!("%define OP_{name} "))
                    .unwrap()
                    .1
                    .lines()
                    .next()
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                assert_eq!(entries[id], format!("    dd {entry}"));
            }
            if order == OpcodeOrder::Ascending {
                assert_eq!(
                    entries,
                    ["    dd node_active", "    dd node_end", "    dd node_0"]
                );
            }
        }
    }

    // SPEC.md §54.3 – Separata strömmar
    #[test]
    fn cursor_width_follows_entry_points_and_unrecognized_streams_fall_back() {
        let aliased =
            example().replace("node_table:", "literal_0 equ patches_data + 1\nnode_table:");
        assert!(split(&aliased, OpcodeOrder::Original).is_none());
        let large = example()
            .replace("db patch_", "dw patch_")
            .replace("patches_data + 5", "patches_data + 515")
            .replacen(
                "    db OP_DRIVE\n    db 44\n",
                &"    db OP_DRIVE\n    db 44\n".repeat(256),
                1,
            );
        let asm = split(&large, OpcodeOrder::Original).unwrap();
        assert!(asm.contains("movzx eax, word [esi]\n    add esi, 2\n"));
        assert!(asm.contains("patch_1:\n    dw 258\n"));
        let unterminated = example().replace("    db OP_END\npatches_end:", "patches_end:");
        assert!(split(&unterminated, OpcodeOrder::Original).is_none());
    }
}
