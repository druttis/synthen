//! Inlining on NASM's preprocessed, active code.
use std::{collections::BTreeSet, fmt::Write};

fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn global_label(line: &str) -> bool {
    line.split_once(':')
        .is_some_and(|(s, _)| !s.is_empty() && s.chars().all(word))
}

/// Keep the two defines the WinMM host uses. Discard NASM's source locations
/// (which include temp paths), so identical players share the inlining search.
pub(super) fn normalize(source: &str, preprocessed: &str) -> Result<String, String> {
    let mut out = String::new();
    for key in ["SAMPLE_RATE", "SONG_SAMPLES"] {
        let prefix = format!("%define {key} ");
        let value = source
            .lines()
            .find_map(|s| s.strip_prefix(&prefix))
            .filter(|s| s.parse::<u32>().is_ok())
            .ok_or_else(|| format!("Missing {key}"))?;
        writeln!(out, "{prefix}{value}").unwrap();
    }
    for line in preprocessed.lines().map(str::trim) {
        if line.is_empty()
            || line.starts_with("%line ")
            || line.starts_with("[warning ")
            || line == "resb (((4) - (($-$$) % (4))) % (4))"
        {
            continue;
        }
        let line = match line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            Some("sectalign 4") => "alignb 4",
            Some(s) if s == "bits 32" || s.starts_with("section ") || s.starts_with("global ") => s,
            _ => {
                if !line.starts_with(['%', '.']) && !global_label(line) {
                    out.push(' ');
                }
                line
            }
        };
        writeln!(out, "{line}").unwrap();
    }
    Ok(out)
}

fn call(line: &str) -> Option<&str> {
    line.trim()
        .strip_prefix("call ")
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().all(word))
}

pub(super) fn targets(source: &str) -> BTreeSet<&str> {
    source.lines().filter_map(call).collect()
}

fn supported(name: &str) -> bool {
    matches!(
        name,
        "seq_render"
            | "seq_send"
            | "render_section"
            | "render_globals"
            | "history_store"
            | "random_float"
            | "vm_run"
            | "vm_round"
            | "vm_floor"
            | "vm_fract"
            | "vm_afract"
            | "vm_to_int"
            | "vm_sin"
            | "vm_exp2"
            | "vm_sin_full"
            | "vm_exp2_full"
    ) || name.split_once('_').is_some_and(|(prefix, id)| {
        matches!(prefix, "common" | "resume" | "outline")
            && !id.is_empty()
            && id.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Replace the implicit return address of vm_run with its only caller's
/// actual epilogue. Every END opcode reaches node_end through the jump table.
fn dispatch(source: &str, calls: usize) -> Result<String, &'static str> {
    const ENTRY: &str = "\nnode_end:\n ret\nvm_run:\n mov ebx, vm_tmp\nvm_next:\n";
    const EXIT: &str = "\n call vm_run\n popad\n ret\n";
    if calls != 1 || !source.contains(ENTRY) || !source.contains(EXIT) {
        return Err("VM dispatch needs one caller with popad and ret");
    }
    Ok(source
        .replace(ENTRY, "\nnode_end:\n popad\n ret\nvm_next:\n")
        .replace(EXIT, "\n mov ebx, vm_tmp\n jmp vm_next\n"))
}

/// Scope local and macro-local labels to one copy. Nested inlining will
/// rename these tokens again, even if their caller itself has several copies.
fn rename(out: &mut String, line: &str, prefix: &str) {
    let mut rest = line;
    while let Some(i) = rest.find(|c: char| word(c) || c == '.') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let n = rest
            .find(|c: char| !word(c) && c != '.' && c != '@')
            .unwrap_or(rest.len());
        let token = &rest[..n];
        if let Some(local) = token.strip_prefix("..@") {
            write!(out, "{prefix}macro_{}", local.replace('.', "_")).unwrap();
        } else if let Some(local) = token.strip_prefix('.') {
            write!(out, "{prefix}local_{local}").unwrap();
        } else if token == "vm_round" {
            write!(out, "{prefix}round").unwrap();
        } else {
            out.push_str(token);
        }
        rest = &rest[n..];
    }
    writeln!(out, "{rest}").unwrap();
}

fn routine<'a>(lines: &'a [&str], target: &str) -> Option<(usize, &'a [&'a str])> {
    let start = lines
        .iter()
        .position(|line| line.strip_suffix(':') == Some(target))?;
    let body = &lines[start + 1..];
    let len = body
        .iter()
        .take_while(|line| !global_label(line) && !line.starts_with("section "))
        .count();
    Some((start, &body[..len]))
}

/// Only used with the exporter's internal call conventions. Refuse unknown
/// entries, references outside direct calls and control transfers out of body.
pub(super) fn expand(source: &str, target: &str) -> Result<String, &'static str> {
    if !supported(target) {
        return Err("Unknown player routine");
    }
    let lines: Vec<_> = source.lines().collect();
    let count = lines.iter().filter(|s| call(s) == Some(target)).count();
    if count == 0 || source.split(|c| !word(c)).filter(|&s| s == target).count() != count + 1 {
        return Err("Expected only direct calls to routine");
    }
    if target == "vm_run" {
        return dispatch(source, count);
    }
    let (start, body) = routine(&lines, target).ok_or("Missing routine")?;
    let (last, main) = body.split_last().ok_or("Empty routine")?;
    if !matches!(last.trim(), "ret" | "jmp vm_round") {
        return Err("Unknown return path");
    }
    let mut needs_round = false;
    for line in body {
        if call(line) == Some(target) {
            return Err("Recursive routine");
        }
        let (op, dest) = line.trim().split_once(' ').unwrap_or(("", ""));
        let branch = op.starts_with('j') || op.starts_with("loop");
        if branch && !dest.starts_with('.') && dest != "vm_round" {
            return Err("Branch leaves routine");
        }
        if dest == "vm_round" {
            if !branch {
                return Err("Unrecognized use of vm_round");
            }
            needs_round = true;
        }
    }
    // A math helper may branch or tail-call vm_round. Keep its exact x87
    // precision mode and fall through instead of consuming the outer RET.
    let rounding = if needs_round {
        match routine(&lines, "vm_round").map(|(_, b)| b) {
            Some([" ret"]) => "",
            Some([" fstp dword [ebx]", " fld dword [ebx]", " ret"]) => {
                " fstp dword [ebx]\n fld dword [ebx]\n"
            }
            _ => return Err("Unknown vm_round epilogue"),
        }
    } else {
        ""
    };
    let mut result = String::with_capacity(source.len());
    let mut copy = 0;
    for line in lines[..start]
        .iter()
        .chain(&lines[start + 1 + body.len()..])
    {
        if call(line) != Some(target) {
            writeln!(result, "{line}").unwrap();
            continue;
        }
        copy += 1;
        let prefix = format!(".inline_{target}_{copy}_");
        let mut early = false;
        for line in main {
            if line.trim() == "ret" {
                writeln!(result, " jmp {prefix}end").unwrap();
                early = true;
            } else {
                rename(&mut result, line, &prefix);
            }
        }
        if needs_round {
            if last.trim() == "ret" {
                writeln!(result, " jmp {prefix}end").unwrap();
                early = true;
            }
            writeln!(result, "{prefix}round:").unwrap();
            result.push_str(rounding);
        }
        if early {
            writeln!(result, "{prefix}end:").unwrap();
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §12 – Separata inliningprov
    #[test]
    fn rejects_indirect_or_recursive_entries_and_nonlocal_exits() {
        for extra in ["dd common_0", "call common_0", "jnz other"] {
            let code = format!("caller:\n call common_0\n ret\ncommon_0:\n {extra}\n ret\n");
            assert!(expand(&code, "common_0").is_err());
        }
        let unknown = "caller:\n call outside\n ret\noutside:\n ret\n";
        assert!(expand(unknown, "outside").is_err());
    }

    // SPEC.md §12 – Separata inliningprov
    #[test]
    fn macro_labels_and_early_returns_are_scoped_per_copy() {
        let code = "caller:\n call common_0\n call common_0\n ret\ncommon_0:\n jz ..@12.done\n ret\n..@12.done:\n jnz .local\n.local:\n ret\n";
        let result = expand(code, "common_0").unwrap();
        assert_eq!(result.matches(" ret\n").count(), 1);
        assert!(targets(&result).is_empty());
        for i in [1, 2] {
            for label in ["end", "macro_12_done", "local_local"] {
                let name = format!(".inline_common_0_{i}_{label}");
                assert_eq!(result.matches(&name).count(), 2);
                assert_eq!(result.matches(&format!("{name}:")).count(), 1);
            }
        }
    }

    // SPEC.md §12 – Separata inliningprov
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn native_individual_and_combined_players_are_bit_identical() {
        use crate::{
            cell::Cell,
            export,
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(1, 60, 1, 8).unwrap();
        let patch = p.add_patch("Signal");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        *p.cell_mut(pattern, 0, 1).unwrap() = Cell::note(49, 63).unwrap();
        *p.cell_mut(pattern, 0, 6).unwrap() = Cell::OFF;
        let reference=export::compile(&p,|_,keep|{
            let mut graph=Graph::default();
            graph.add("vin v; gtin g,t; audioout l,r; aout active; l=sin(v)*random(); r=exp2(g*0.21+t); active=g;")?;
            Patch::compile_song_graph(graph,p.sample_rate(),&[],keep)
        }).unwrap().source;
        let bits = |s: &str| {
            export::win32::render(s)
                .into_iter()
                .map(|f| f.map(f32::to_bits))
                .collect::<Vec<_>>()
        };
        let expected = bits(&reference);
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("song.asm"), &reference).unwrap();
        let out = std::process::Command::new("nasm")
            .current_dir(tmp.path())
            .args(["-E", "-f", "win32", "song.asm"])
            .output()
            .unwrap();
        assert!(out.status.success());
        let source = normalize(&reference, &String::from_utf8(out.stdout).unwrap()).unwrap();
        assert_eq!(bits(&source), expected);
        let mut combined = source.clone();
        let mut count = 0;
        for target in targets(&source) {
            let Ok(single) = expand(&source, target) else {
                continue;
            };
            assert_eq!(bits(&single), expected, "{target}");
            if let Ok(next) = expand(&combined, target) {
                combined = next;
                count += 1;
            }
        }
        assert!(count >= 2);
        assert_eq!(bits(&combined), expected);
    }
}
