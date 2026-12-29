use std::fmt::Write;

// Boundaries in the generated song, before NASM preprocessing. In particular,
// patches_data through patches_end is one unit, as is the vm_tmp literal pool.
const TABLES: [&str; 6] = [
    "sequences:",
    "note_pattern_pool:",
    "voice_bases:",
    "array_bases:",
    "array_sizes:",
    "patches_data:",
];

fn decimal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

fn terminated(line: &str) -> bool {
    line == "ret" || line.strip_prefix("ret ").is_some_and(decimal) || line == "jmp vm_next"
}

fn routine(line: &str) -> Option<(char, &str)> {
    let (kind, id) = line.strip_suffix(':')?.split_once('_')?;
    let prefix = match kind {
        "node" => 'n',
        "kernel" => 'k',
        _ => return None,
    };
    decimal(id).then_some((prefix, id))
}

pub(super) fn layouts(src: &str) -> Vec<(&'static str, String)> {
    let mut result = vec![("native", src.to_owned())];
    let mut cuts = Vec::new();
    let mut section = "";
    let mut previous = "";
    let mut depth = 0usize;
    let mut offset = 0;
    for raw in src.split_inclusive('\n') {
        let pos = offset;
        offset += raw.len();
        let line = raw.split(';').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let directive = line.split_whitespace().next().unwrap();
        if directive.starts_with("%if") || matches!(directive, "%macro" | "%rep") {
            depth += 1;
        } else if matches!(directive, "%endif" | "%endmacro" | "%endrep") {
            depth = depth.saturating_sub(1);
        }
        if let Some(name) = line.strip_prefix("section ") {
            section = if depth == 0 { name } else { "" };
        } else if depth == 0 && section == ".data" {
            if let Some(i) = TABLES.iter().position(|&table| table == line) {
                cuts.push((pos, true, format!(".sd{i} data")));
            }
            // From here on, offsets may be relative to other labels.
            if line == "patches_data:"
                || line.starts_with("literal_")
                || line.starts_with("vm_tmp:")
            {
                section = "";
            }
        } else if depth == 0
            && section == ".text"
            && terminated(previous)
            && let Some((kind, id)) = routine(line)
        {
            cuts.push((pos, false, format!(".{kind}{id} code")));
        }
        previous = line;
    }

    // Shared literals alias table bytes addressed relative to vm_tmp.
    // COFF cannot represent that difference across two sections.
    if src.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next().is_some_and(|s| s.starts_with("literal_")) && words.next() == Some("equ")
    }) {
        cuts.retain(|cut| !cut.1);
    }
    let data = cuts.iter().any(|cut| cut.1);
    let code = cuts.iter().any(|cut| !cut.1);
    for (name, enabled) in [("data", data), ("code", code), ("both", data && code)] {
        if !enabled {
            continue;
        }
        let mut asm = String::with_capacity(src.len());
        let mut start = 0;
        for (pos, table, directive) in &cuts {
            if name == "both" || (name == "data") == *table {
                asm.push_str(&src[start..*pos]);
                writeln!(asm, "section {directive} align=1").unwrap();
                start = *pos;
            }
        }
        asm.push_str(&src[start..]);
        result.push((name, asm));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §46.1 – Säkra sektionsgränser
    #[test]
    fn independent_tables_and_routines_keep_relative_groups() {
        let tables = "section .data\nsections:\n dw patch_1 - patches_data\nsequences:\n db 0\nnote_pattern_pool:\n db 2\nvoice_bases:\n db 0\narray_bases:\n db 0\narray_sizes:\n dw 4\n";
        let groups = "patches_data:\npatch_0:\n db 2\npatch_1:\n db 1\npatches_end:\nsection .data\nliteral_0: dd 1\nvm_tmp: dq 0\nliteral_1: dd 2\n";
        let code = "section .text\n ret\nnode_1:\n jmp .local\n.local:\n ret\nnode_1_resume:\n jmp vm_next\nkernel_12:\n ret 4\nkernel_5:\n ret\n";
        let bss = "section .bss\narray_layout: resb 4\nsyn_bss_end:";
        let src = format!("{tables}{groups}{code}{bss}");
        let variants = layouts(&src);
        assert_eq!(
            variants.iter().map(|v| v.0).collect::<Vec<_>>(),
            ["native", "data", "code", "both"]
        );
        assert_eq!(variants[0].1, src);
        assert!(variants[1].1.contains(code));
        assert!(variants[2].1.starts_with(tables));
        let both = &variants[3].1;
        assert_eq!(both.matches(" data align=1").count(), 6);
        assert_eq!(both.matches(" code align=1").count(), 3);
        assert!(both.contains(groups));
        assert!(
            both.contains("node_1:\n jmp .local\n.local:\n ret\nnode_1_resume:\n jmp vm_next\n")
        );
        assert!(both.ends_with(bss));
    }

    // SPEC.md §46.1 – Säkra sektionsgränser
    #[test]
    fn shared_literals_keep_tables_with_vm_tmp() {
        let src = "section .data\nsequences:\n db 0,1,2,3,4\nsection .data\nvm_tmp: dq 0\nliteral_0 equ sequences + 1\nsection .text\n ret\nnode_1:\n fld dword [ebx+literal_0-vm_tmp]\n ret\n";
        let variants = layouts(src);
        assert_eq!(variants.len(), 2);
        assert_eq!(variants[1].0, "code");
        assert!(!variants[1].1.contains(".sd0"));
    }

    // SPEC.md §46.1 – Säkra sektionsgränser
    #[test]
    fn fallthrough_conditionals_and_macros_are_not_boundaries() {
        let src = "section .text\n jnz vm_next\nnode_1:\n%if TEST\n ret\nnode_2:\n ret\n%endif\nnode_3:\n%macro test 0\n ret\nkernel_1:\n%endmacro\nsection .bss\nsequences:\n";
        assert_eq!(layouts(src), [("native", src.to_owned())]);
        let code = layouts(&format!("{src}section .text\n ret ; done\n\nnode_4:\n ret"));
        assert_eq!(code.len(), 2);
        assert!(
            code[1]
                .1
                .ends_with("section .n4 code align=1\nnode_4:\n ret")
        );
    }
}
