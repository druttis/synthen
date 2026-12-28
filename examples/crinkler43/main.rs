mod model;
use std::{
    collections::HashMap, env, fmt::Write as _, fs, path::Path, process::Command, time::Instant,
};

#[derive(Default)]
struct Stream {
    ids: Vec<u8>,
    ops: Vec<u8>,
    sizes: Vec<u8>,
    args: Vec<Vec<u8>>,
    labels: Vec<(String, usize)>,
    len: usize,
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

fn parse(source: &str) -> Result<Stream, String> {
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

fn db(out: &mut String, data: &[u8]) {
    for chunk in data.chunks(16) {
        writeln!(
            out,
            "    db {}",
            chunk
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        )
        .unwrap();
    }
}

#[derive(Clone, Copy)]
enum Layout {
    Split,
    Grouped,
    Columns,
}

fn operands(s: &Stream, layout: Layout) -> Vec<u8> {
    if matches!(layout, Layout::Split) {
        return s.args.iter().flatten().copied().collect();
    }
    let mut data = Vec::new();
    for (op, &size) in s.sizes.iter().enumerate() {
        let rows = s
            .ops
            .iter()
            .zip(&s.args)
            .filter(|(id, _)| usize::from(**id) == op);
        if matches!(layout, Layout::Grouped) {
            for (_, args) in rows {
                data.extend(args)
            }
        } else {
            for i in 0..size as usize {
                for (_, args) in rows.clone() {
                    data.push(args[i])
                }
            }
        }
    }
    data
}

fn export(source: &str, s: &Stream, layout: Layout) -> Result<String, String> {
    let (header, rest) = source
        .split_once("\npatches_data:\n")
        .ok_or("missing patch start")?;
    let (_, tail) = rest
        .split_once("\npatches_end:\n")
        .ok_or("missing patch end")?;
    let mut out = format!("{header}\npacked_sizes:\n");
    db(&mut out, &s.sizes);
    out.push_str("packed_ids:\n");
    db(&mut out, &s.ids);
    out.push_str("packed_ops:\n");
    db(&mut out, &s.ops);
    out.push_str("packed_ops_end:\npacked_args:\n");
    db(&mut out, &operands(s, layout));
    // Keep patch-relative references and the contiguous normalization mirror intact.
    out.push_str("section .bss align=4\npatches_data:\n");
    for (label, pos) in &s.labels {
        writeln!(out, "{label} equ patches_data + {pos}").unwrap();
    }
    writeln!(out, "    resb {}\npatches_end:\n    alignb 4", s.len).unwrap();
    let (init, body) = tail
        .split_once("_synthen_render:\n    pushad\n    sub esp, 108\n    fnsave [esp]\n    cld\n")
        .ok_or("unsupported render prologue")?;
    out.push_str(init);
    out.push_str("_synthen_render:\n    pushad\n    sub esp, 108\n    fnsave [esp]\n    cld\n    pushad\n    mov esi, packed_args\n");
    // Scan the opcode tape once per group. No per-sample decoding overhead.
    let grouped = !matches!(layout, Layout::Split);
    let columns = matches!(layout, Layout::Columns);
    if grouped {
        out.push_str("    xor edx, edx\n.group:\n")
    }
    if columns {
        out.push_str("    xor ebp, ebp\n.column:\n")
    }
    out.push_str("    mov ebx, packed_ops\n    mov edi, patches_data\n.scan:\n    movzx eax, byte [ebx]\n    inc ebx\n    movzx ecx, byte [packed_sizes+eax]\n    push eax\n    mov al, [packed_ids+eax]\n    stosb\n    pop eax\n");
    if grouped {
        out.push_str("    cmp eax, edx\n    jne .skip_args\n")
    }
    if columns {
        out.push_str("    test ecx, ecx\n    jz .skip_args\n    lodsb\n    mov [edi+ebp], al\n");
    } else {
        out.push_str("    rep movsb\n")
    }
    if grouped {
        out.push_str(".skip_args:\n    add edi, ecx\n")
    }
    out.push_str("    cmp ebx, packed_ops_end\n    jb .scan\n");
    if columns {
        out.push_str("    inc ebp\n    movzx eax, byte [packed_sizes+edx]\n    cmp ebp, eax\n    jb .column\n")
    }
    if grouped {
        writeln!(
            out,
            "    inc edx\n    cmp edx, {}\n    jb .group",
            s.sizes.len()
        )
        .unwrap()
    }
    out.push_str("    popad\n");
    out.push_str(body);
    Ok(out)
}

// Score NASM's actual COFF bytes before relocation. BSS has no on-disk contents.
fn score(obj: &[u8]) -> f64 {
    let n = u16::from_le_bytes(obj[2..4].try_into().unwrap()) as usize;
    let mut sum = 0.;
    for h in obj[20..20 + 40 * n].as_chunks::<40>().0 {
        let size = u32::from_le_bytes(h[16..20].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(h[20..24].try_into().unwrap()) as usize;
        if start != 0 && (h.starts_with(b".text\0") || h.starts_with(b".data\0")) {
            sum += model::bits(&obj[start..start + size]);
        }
    }
    sum / 8.
}

// Keep the hot loop unchanged. Search on the patch bytes, then score the
// complete object again, since a permutation also changes the jump table.
fn remap(src: &str, stream: &Stream) -> Result<String, String> {
    let (head, rest) = src
        .split_once("\nnode_table:\n")
        .ok_or("missing node table")?;
    let (table, tail) = rest.split_once("\nnode_end:\n").ok_or("missing node_end")?;
    let rows: Vec<_> = table.lines().collect();
    if rows.len() > 256
        || rows.first().map(|s| s.trim()) != Some("dd node_end")
        || rows.iter().any(|r| !r.trim().starts_with("dd node_"))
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

fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 3 {
        return Err("usage: crinkler43 input.asm new-directory".into());
    }
    let src = fs::read_to_string(&args[1])
        .map_err(|e| e.to_string())?
        .replace("\r\n", "\n");
    let stream = parse(&src)?;
    let dir = Path::new(&args[2]);
    fs::create_dir(dir).map_err(|e| e.to_string())?;
    let host = if src.lines().any(|l| l == "; synthen-host: small") {
        "tools/size20/play-small.asm"
    } else {
        "tools/play.asm"
    };
    for (name, layout) in [
        ("base", None),
        ("remap", None),
        ("split", Some(Layout::Split)),
        ("grouped", Some(Layout::Grouped)),
        ("columns", Some(Layout::Columns)),
    ] {
        let asm = dir.join(format!("{name}.asm"));
        let obj = asm.with_extension("obj");
        let text = match layout {
            Some(l) => export(&src, &stream, l)?,
            None if name == "remap" => remap(&src, &stream)?,
            None => src.clone(),
        };
        fs::write(&asm, text).map_err(|e| e.to_string())?;
        if !Command::new("nasm")
            .args(["-Werror", "-f", "win32", "-p"])
            .arg(&asm)
            .arg(host)
            .arg("-o")
            .arg(&obj)
            .status()
            .map_err(|e| e.to_string())?
            .success()
        {
            return Err("NASM failed".into());
        }
        let data = fs::read(obj).map_err(|e| e.to_string())?;
        let start = Instant::now();
        let bytes = score(&data);
        println!(
            "{name} {bytes:.2} {:.3} ms",
            start.elapsed().as_secs_f64() * 1000.
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = "%define OP_END 0\n%define OP_A  1 ; first\n%define OP_B 2\n%define OP_ALIAS OP_A\npatches_data:\npatch_0:\ndb OP_ALIAS\ndb 8, 9\ndb OP_B\ndb 10\ndb OP_END\npatch_1:\ndb OP_A\ndb 11, 12\ndb OP_B\ndb OP_END\npatches_end:\nnode_table:\n dd node_end\n dd node_a\n dd node_b\nnode_end:\n ret\n";

    // SPEC.md §43.5 – Experimentell exportör
    #[test]
    fn separate_formats_preserve_patch_boundaries_and_variable_lengths() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.labels, [("patch_0".into(), 0), ("patch_1".into(), 6)]);
        assert_eq!(s.len, 11);
        assert_eq!(s.ids, [1, 2, 0, 2]);
        assert_eq!(s.sizes, [2, 1, 0, 0]);
        assert_eq!(s.ops, [0, 1, 2, 0, 3, 2]);
        assert_eq!(operands(&s, Layout::Split), [8, 9, 10, 11, 12]);
        assert_eq!(operands(&s, Layout::Grouped), [8, 9, 11, 12, 10]);
        assert_eq!(operands(&s, Layout::Columns), [8, 11, 9, 12, 10]);
    }

    // SPEC.md §43.5 – Experimentell exportör
    #[test]
    fn incompatible_inputs_fail_before_assembly() {
        for unsupported in ["dw 3", "db 256", "db OP_UNKNOWN", "times 3 db 1"] {
            assert!(parse(&SAMPLE.replace("db 10", unsupported)).is_err());
        }
        assert!(parse(&SAMPLE.replace("OP_B 2", "OP_B 1 + 1")).is_err());
        assert!(export(SAMPLE, &parse(SAMPLE).unwrap(), Layout::Split).is_err());
    }

    // SPEC.md §43.5 – Experimentell exportör
    #[test]
    fn numbering_preserves_dispatch_and_operands() {
        let s = parse(SAMPLE).unwrap();
        let asm = remap(SAMPLE, &s).unwrap();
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
    }
}
