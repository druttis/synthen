#[path = "model.rs"]
pub(super) mod model;
use std::{collections::HashMap, fmt::Write as _};

#[derive(Default)]
pub(super) struct Stream {
    pub(super) ids: Vec<u8>,
    pub(super) ops: Vec<u8>,
    pub(super) sizes: Vec<u8>,
    pub(super) args: Vec<Vec<u8>>,
    pub(super) labels: Vec<(String, usize)>,
    pub(super) len: usize,
}

fn definition(line: &str) -> Result<Option<(&str, &str)>, String> {
    let mut words = line.split(';').next().unwrap().split_whitespace();
    if let (Some("%define"), Some(key)) = (words.next(), words.next())
        && key.starts_with("OP_")
    {
        let val = words.next().ok_or("missing opcode value")?;
        if words.next().is_some() {
            return Err(format!("unsupported definition: {line}"));
        }
        return Ok(Some((key, val)));
    }
    Ok(None)
}

pub(super) fn parse(source: &str) -> Result<Stream, String> {
    let (header, rest) = source
        .split_once("\npatches_data:\n")
        .ok_or("missing patches_data")?;
    let (body, _) = rest
        .split_once("\npatches_end:\n")
        .ok_or("missing patches_end")?;
    let mut defs = HashMap::<&str, u8>::new();
    for line in header.lines() {
        if let Some((key, val)) = definition(line)? {
            let n = val
                .parse()
                .ok()
                .or_else(|| defs.get(val).copied())
                .ok_or("invalid opcode or alias")?;
            if defs.insert(key, n).is_some() {
                return Err(format!("duplicate opcode: {key}"));
            }
        }
    }
    if defs.get("OP_END") != Some(&0) {
        return Err("unsupported END opcode".into());
    }
    let mut stream = Stream::default();
    for line in body.lines() {
        let line = line.split(';').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        if let Some(label) = line.strip_suffix(':')
            && label
                .strip_prefix("patch_")
                .is_some_and(|s| s.parse::<usize>().is_ok())
        {
            stream.labels.push((label.into(), stream.len));
        } else if let Some(data) = line.strip_prefix("db ") {
            if let Some(&op) = defs.get(data) {
                stream.ops.push(op);
                stream.args.push(Vec::new());
                stream.len += 1;
            } else {
                let args = stream.args.last_mut().ok_or("missing opcode")?;
                for b in data.split(',') {
                    args.push(
                        b.trim()
                            .parse()
                            .map_err(|_| format!("unsupported data: {line}"))?,
                    );
                    stream.len += 1;
                }
            }
        } else {
            return Err(format!("unsupported patch line: {line}"));
        }
    }
    if stream.ops.is_empty() || stream.labels.is_empty() {
        return Err("empty patches".into());
    }
    let mut kinds = HashMap::new();
    for (op, args) in stream.ops.iter_mut().zip(&stream.args) {
        let size = u8::try_from(args.len()).map_err(|_| "operand block exceeds 255 bytes")?;
        if let Some(&id) = kinds.get(&(*op, size)) {
            *op = id
        } else {
            let id = u8::try_from(stream.ids.len()).map_err(|_| "too many operand formats")?;
            kinds.insert((*op, size), id);
            stream.ids.push(*op);
            stream.sizes.push(size);
            *op = id;
        }
    }
    Ok(stream)
}

// Keep the hot loop unchanged. Search on the patch bytes, then score the
// complete object again, since a permutation also changes the jump table.
pub(super) fn transform(src: &str, cancelled: &dyn Fn() -> bool) -> Option<String> {
    if cancelled()
        || src.lines().any(|line| {
            let mut words = line.split_whitespace();
            words.next().is_some_and(|s| s.starts_with("literal_")) && words.next() == Some("equ")
        })
    {
        return None;
    }
    let stream = parse(src).ok()?;
    remap(src, &stream, cancelled).ok()
}

fn remap(src: &str, stream: &Stream, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    let (head, rest) = src
        .split_once("\nnode_table:\n")
        .ok_or("missing node table")?;
    let (table, tail) = rest.split_once("\nnode_end:\n").ok_or("missing node_end")?;
    let rows: Vec<_> = table.lines().collect();
    // Byte 255 introduces an extended opcode, never a direct table index.
    if rows.len() > 255
        || rows.first().map(|s| s.trim()) != Some("dd node_end")
        || rows.iter().any(|r| {
            !r.trim().strip_prefix("dd node_").is_some_and(|name| {
                !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            })
        })
        || stream.ids.iter().any(|&op| op as usize >= rows.len())
    {
        return Err("unsupported dispatch table".into());
    }
    let mut bytes = Vec::new();
    let mut positions = Vec::new();
    for (&id, args) in stream.ops.iter().zip(&stream.args) {
        let op = stream.ids[id as usize];
        positions.push((bytes.len(), op as usize));
        bytes.push(op);
        bytes.extend(args);
    }
    let mut best = model::bits(&bytes);
    let mut map: Vec<_> = (0..rows.len()).map(|i| i as u8).collect();
    // Two deterministic sweeps, bounded for large tables. Preserve END=0.
    for _ in 0..2 {
        for (i, j) in (1..rows.len())
            .flat_map(|i| (i + 1..rows.len()).map(move |j| (i, j)))
            .take(1024)
        {
            if cancelled() {
                return Err("cancelled".into());
            }
            map.swap(i, j);
            for &(pos, op) in &positions {
                bytes[pos] = map[op]
            }
            let cost = model::bits(&bytes);
            if cost < best {
                best = cost
            } else {
                map.swap(i, j)
            }
        }
    }
    let mut reordered = rows.clone();
    for (&index, &row) in map.iter().zip(&rows) {
        reordered[index as usize] = row
    }
    let mut out = String::new();
    for line in head.lines() {
        if let Some((key, value)) = definition(line)?
            && let Ok(old) = value.parse::<u8>()
        {
            let new = map.get(old as usize).ok_or("opcode outside table")?;
            writeln!(out, "%define {key} {new}").unwrap();
        } else {
            writeln!(out, "{line}").unwrap()
        }
    }
    write!(
        out,
        "node_table:\n{}\nnode_end:\n{tail}",
        reordered.join("\n")
    )
    .unwrap();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "%define OP_END 0\n%define OP_A  1 ; first\n%define OP_B 2\n%define OP_ALIAS OP_A\npatches_data:\npatch_0:\ndb OP_ALIAS\ndb 8, 9\ndb OP_B\ndb 10\ndb OP_END\npatch_1:\ndb OP_A\ndb 11, 12\ndb OP_B\ndb OP_END\npatches_end:\nnode_table:\n dd node_end\n dd node_a\n dd node_b\nnode_end:\n ret\n";

    // SPEC.md §47.1 – Generera alternativ
    #[test]
    fn numbering_preserves_dispatch_and_operands() {
        let s = parse(SAMPLE).unwrap();
        let asm = transform(SAMPLE, &|| false).unwrap();
        let updated = parse(&asm).unwrap();
        let table: Vec<_> = asm
            .split_once("node_table:\n")
            .unwrap()
            .1
            .lines()
            .take(3)
            .map(str::trim)
            .collect();
        let calls: Vec<_> = updated
            .ops
            .iter()
            .map(|&id| table[updated.ids[id as usize] as usize])
            .collect();
        assert_eq!(
            calls,
            [
                "dd node_a",
                "dd node_b",
                "dd node_end",
                "dd node_a",
                "dd node_b",
                "dd node_end"
            ]
        );
        assert_eq!(s.args, updated.args);
        assert!(asm.contains("%define OP_ALIAS OP_A"));
        assert!(asm.contains("%define OP_END 0"));
    }

    // SPEC.md §47.1 – Generera alternativ
    #[test]
    fn reject_shared_constants_unknown_dispatch_and_cancellation() {
        for src in [
            SAMPLE.replace(" dd node_b\n", &" dd node_b\n".repeat(254)),
            format!("{SAMPLE}literal_1 equ patches_data + 1"),
            SAMPLE.replace("dd node_a", "dd node_a, node_b"),
            SAMPLE.replace("OP_END 0", "OP_END 1"),
            SAMPLE.replace("db OP_A", "db OP_UNKNOWN"),
        ] {
            assert!(transform(&src, &|| false).is_none());
        }
        let checks = std::cell::Cell::new(0);
        assert!(
            transform(SAMPLE, &|| {
                checks.set(checks.get() + 1);
                checks.get() >= 3
            })
            .is_none()
        );
        assert_eq!(checks.get(), 3);
    }
}
