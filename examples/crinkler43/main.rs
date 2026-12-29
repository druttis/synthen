#[path = "../../src/packing/dsp/remap.rs"]
mod remap;
use remap::{Stream, model, parse, transform};
use std::{env, fmt::Write as _, fs, path::Path, process::Command, time::Instant};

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
            None if name == "remap" => transform(&src, &|| false).ok_or("unsupported remapping")?,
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
}
