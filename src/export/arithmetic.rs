//! Even PC=24 retains x87's exponent range, so every
//! result needs the whole-song PCM comparison before it can be used.
use super::Precision;
use std::fmt::Write;

/// Additional trials for raw song sources, before NASM preprocessing.
/// The caller enters strict and extended separately and verifies every
/// prospective winner against the same strict stereo render.
pub fn precision_trials(strict: &str, extended: &str) -> Vec<(String, String)> {
    let mut trials = Vec::new();
    let mut add = |name: &str, source: String| {
        if source != strict && source != extended && !trials.iter().any(|(_, s)| s == &source) {
            trials.push((name.to_owned(), source));
        }
    };
    let pc24 = optimize(strict);
    // optimize can also return just an integer-counter rewrite.
    if pc24.contains("vm_nearest: dw 0x007f") {
        add("pc24", pc24);
    }

    // Relax one class of floating operations. Integer wraps, conversions
    // and helper boundaries retain their original rounding.
    for op in ["fmulp", "faddp", "fsubp", "fdivp"] {
        let instruction = format!("    {op} st1, st0\n");
        let rounded = format!("{instruction}    fstp dword [ebx]\n    fld dword [ebx]\n");
        if strict.contains(&rounded) {
            add("selective", strict.replace(&rounded, &instruction));
            break;
        }
    }

    // Expression spills and the nested math helper have separate lifetimes.
    // Narrow only floating operands. Integer saves use fistp/fild throughout.
    for source in [extended, strict] {
        if source.contains("vm_expr: rest EXPR_SPILLS") {
            add(
                "expr-spill32",
                source
                    .replace("vm_expr: rest EXPR_SPILLS", "vm_expr: resd EXPR_SPILLS")
                    .replace("tword [vm_expr+", "dword [vm_expr+")
                    .replace("[vm_expr+10*", "[vm_expr+4*"),
            );
            break;
        }
    }

    // vm_full is present even in songs that never need an eighth register.
    for source in [extended, strict] {
        if source
            .lines()
            .any(|line| matches!(line, "%define FULL_SIN 1" | "%define FULL_EXP2 1"))
            && source.contains("fstp tword [vm_spill]")
            && source.contains("fld tword [vm_spill]")
        {
            add(
                "spill32",
                source
                    .replace("tword [vm_spill]", "dword [vm_spill]")
                    .replace("vm_spill: rest 1", "vm_spill: resd 1"),
            );
            break;
        }
    }
    trials
}

/// NASM removes precision defines when inlining. Only recognize the
/// exporter's two known round helpers, never guess from a missing define.
pub fn render_precision(source: &str) -> Option<Precision> {
    if source.contains("%define EXTENDED_PRECISION") {
        return Some(Precision::Extended);
    }
    let mut lines = source.lines().map(str::trim);
    lines.find(|line| *line == "vm_round:")?;
    let first = lines.next()?;
    let conditional = first == "%ifndef EXTENDED_PRECISION";
    if first == "ret" {
        return Some(Precision::Extended);
    }
    let store = if conditional { lines.next()? } else { first };
    (store == "fstp dword [ebx]"
        && lines.next()? == "fld dword [ebx]"
        && (!conditional || lines.next()? == "%endif")
        && lines.next()? == "ret")
        .then_some(Precision::Float32)
}

// Accept fixed addresses only. In particular a saved EAX must not change
// an ESP-relative operand, and a load must not depend on the new EAX.
fn slot(address: &str) -> bool {
    address
        .strip_prefix("[edi+")
        .and_then(|v| v.strip_suffix(']'))
        .is_some_and(|v| v.parse::<u32>().is_ok())
}

fn integer(line: &str) -> Option<&str> {
    let address = line.strip_prefix("    fild dword ")?;
    let literal = address
        .strip_prefix("[ebx+literal_")
        .and_then(|v| v.strip_suffix("-vm_tmp]"))
        .is_some_and(|v| v.parse::<u32>().is_ok());
    (slot(address) || literal).then_some(address)
}

// The exporter uses FILD for signed dwords. An adjacent FISTP qword
// followed by FILD of its low half is the wrapping integer operation.
// Never infer an integer operation just from a float expression's inputs.
fn counter(lines: &[&str], out: &mut String) -> Option<usize> {
    let lhs = integer(lines.first()?)?;
    if let [_, "    fistp dword [ebx]", "    mov eax, [ebx]", ..] = lines {
        writeln!(out, "    mov eax, {lhs}").unwrap();
        return Some(3);
    }
    let rhs = integer(lines.get(1)?)?;
    match lines {
        [
            _,
            _,
            op,
            "    fistp qword [ebx]",
            "    fild dword [ebx]",
            store,
            ..,
        ] => {
            let dst = store.strip_prefix("    fistp dword ")?;
            if !slot(dst) {
                return None;
            }
            let op = match *op {
                "    faddp st1, st0" => "add",
                "    fsubp st1, st0" => "sub",
                "    fmulp st1, st0" => "imul",
                _ => return None,
            };
            writeln!(out, "    push eax\n    mov eax, {lhs}\n    {op} eax, {rhs}\n    mov {dst}, eax\n    pop eax").unwrap();
            Some(6)
        }
        [_, _, "    fucomip st0, st1", "    fstp st0", branch, ..] => {
            // FUCOMIP compares the right operand against the left. CMP
            // must use signed jumps, including for negative indices.
            let (jump, label) = branch.trim_start().split_once(' ')?;
            if !label.starts_with(".at") {
                return None;
            }
            let signed = match jump {
                "ja" => "jg",
                "jae" => "jge",
                "jb" => "jl",
                "jbe" => "jle",
                "je" | "jne" => jump,
                _ => return None,
            };
            writeln!(out, "    push eax\n    mov eax, {rhs}\n    cmp eax, {lhs}\n    pop eax\n    {signed} {label}").unwrap();
            Some(5)
        }
        _ => None,
    }
}

pub fn optimize(asm: &str) -> String {
    let mut ints = String::with_capacity(asm.len());
    let rows: Vec<_> = asm.lines().collect();
    let mut lines = &rows[..];
    while let Some((line, tail)) = lines.split_first() {
        if let Some(n) = counter(lines, &mut ints) {
            lines = &lines[n..];
        } else {
            writeln!(ints, "{line}").unwrap();
            lines = tail;
        }
    }
    let changed = !asm.lines().eq(ints.lines());
    // Leave arithmetic in full precision when remaining integer expressions
    // may rely on all 64 significand bits before their low dword is taken.
    let inline_seq = ints.contains("\n.inline_seq_render_1_local_row:\n")
        && ints.contains("    jb .inline_seq_render_1_local_row\n    frstor [esp]\n");
    let pc24 = render_precision(&ints) == Some(Precision::Float32)
        && !ints.lines().any(|l| l.trim() == "fistp qword [ebx]")
        && ints.contains("    fnsave [esp]\n")
        && (inline_seq || ints.contains("    call seq_render\n    frstor [esp]\n"))
        && ints.contains("vm_nearest: dw 0x037f\n");
    let mut out = String::with_capacity(ints.len());
    let mut lines = ints.lines().peekable();
    let mut rounded = false;
    while let Some(line) = lines.next() {
        if pc24 {
            let replacement = match line {
                "    call seq_render" => "    fldcw [vm_nearest]\n    call seq_render",
                ".inline_seq_render_1_local_row:" => {
                    "    fldcw [vm_nearest]\n.inline_seq_render_1_local_row:"
                }
                "vm_nearest: dw 0x037f" => "vm_nearest: dw 0x007f",
                "vm_down:    dw 0x077f" | "vm_down: dw 0x077f" => "vm_down:    dw 0x047f",
                "vm_trunc:   dw 0x0f7f" | "vm_trunc: dw 0x0f7f" => "vm_trunc:   dw 0x0c7f",
                _ => line,
            };
            writeln!(out, "{replacement}").unwrap();
            if matches!(
                line,
                "    faddp st1, st0"
                    | "    fsubp st1, st0"
                    | "    fmulp st1, st0"
                    | "    fdivp st1, st0"
            ) && lines.peek() == Some(&"    fstp dword [ebx]")
                && lines.clone().nth(1) == Some("    fld dword [ebx]")
            {
                lines.next();
                lines.next();
                rounded = true;
            }
        }
    }
    if rounded {
        out
    } else if changed {
        ints
    } else {
        asm.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §37.8 – Automatisk exportprecision
    #[test]
    fn expression_spill_trial_packs_slots_and_keeps_integer_bits() {
        let asm = "vm_expr: rest EXPR_SPILLS
    fistp dword [vm_expr+10*0]
    fstp tword [vm_expr+10*1]
    fld tword [vm_expr+10*1]
    fild dword [vm_expr+10*0]";
        let trials = precision_trials(asm, asm);
        let source = &trials
            .iter()
            .find(|(name, _)| name == "expr-spill32")
            .unwrap()
            .1;
        assert!(source.contains("vm_expr: resd EXPR_SPILLS"));
        assert!(source.contains("fistp dword [vm_expr+4*0]"));
        assert!(source.contains("fild dword [vm_expr+4*0]"));
        assert!(source.contains("fstp dword [vm_expr+4*1]"));
        assert!(source.contains("fld dword [vm_expr+4*1]"));
    }

    // SPEC.md §37.8 – Automatisk exportprecision
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn precision_trials_render_full_stack() {
        use crate::{
            cell::Cell,
            export,
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(1, 60, 1, 4).unwrap();
        let patch = p.add_patch("Stack");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        let build = |_, keep| {
            let mut graph = Graph::default();
            graph.add(
                "audioout l,r; aout live; float t; t+=1; live=1;
                l=t+(t+(t+(t+(t+(t+(t+exp2(t))))))); r=t*t;",
            )?;
            Patch::compile_song_graph(graph, 1, &[], keep)
        };
        let strict = export::compile_with_precision(&p, build, Precision::Float32).unwrap();
        let extended = export::compile_with_precision(&p, build, Precision::Extended).unwrap();
        let trials = precision_trials(&strict.source, &extended.source);
        assert_eq!(
            trials.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["pc24", "selective", "spill32"]
        );
        let reference = export::win32::render(&strict.source);
        for (_, source) in trials {
            let frames = export::win32::render(&source);
            assert_eq!(frames.len(), 4);
            for (i, [l, r]) in frames.into_iter().enumerate() {
                let t = (i + 1) as f32;
                assert_eq!([l, r].map(f32::to_bits), reference[i].map(f32::to_bits));
                assert_eq!(l, 7.0 * t + t.exp2());
                assert_eq!(r, t * t);
            }
        }
    }

    // SPEC.md §22.4 – x87-stack och minnestrafik
    // SPEC.md §22.6 – Verifiering och urval
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn native_rounding_branch_and_range_limits() {
        use crate::{
            cell::Cell,
            export::{self, Precision},
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(1, 60, 1, 4).unwrap();
        let patch = p.add_patch("Limits");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        let build = |_, keep| {
            let mut graph = Graph::default();
            graph.add(
                "audioout l,r; aout live; float tick; int n=2147483647; int step=1;
                 tick+=1; live=1; n=n+step;
                 if (tick+16777216.0)-16777216.0 > 0 { l=1; } else { l=0; }
                 if n>=0 { l=-1; }
                 if tick < 3 { r=tick*1e-30*1e-30; } else { r=tick*1e30*1e30; }",
            )?;
            Patch::compile_song_graph(graph, 1, &[], keep)
        };
        for precision in [Precision::Float32, Precision::Extended] {
            let song = export::compile_with_precision(&p, build, precision).unwrap();
            let candidate = optimize(&song.source);
            let reference = export::win32::render(&song.source);
            let frames = export::win32::render(&candidate);
            assert_eq!(frames.len(), 4);
            let first = if matches!(precision, Precision::Float32) {
                0.0
            } else {
                1.0
            };
            assert_eq!(frames[0][0], first);
            assert_eq!(frames[1][0], 1.0);
            for (frame, expected) in frames.iter().zip(reference) {
                assert_eq!(frame.map(f32::to_bits), expected.map(f32::to_bits));
            }
        }
    }

    // SPEC.md §22.4 – x87-stack och minnestrafik
    #[test]
    fn ring_wrap_preserves_operand_order_and_bounds_check() {
        let input = "    fild dword [edi+8]\n    fild dword [ebx+literal_3-vm_tmp]\n    fsubp st1, st0\n    fistp qword [ebx]\n    fild dword [ebx]\n    fistp dword [edi+8]\n    fild dword [edi+8]\n    fistp dword [ebx]\n    mov eax, [ebx]\n    cmp eax, 1000\n    jae .miss3\n";
        let result = optimize(input);
        assert!(result.contains(
            "mov eax, [edi+8]\n    sub eax, [ebx+literal_3-vm_tmp]\n    mov [edi+8], eax"
        ));
        assert!(result.ends_with("mov eax, [edi+8]\n    cmp eax, 1000\n    jae .miss3\n"));
        for unsafe_input in [
            input.replace("fild", "fld"),
            input.replace("[edi+8]", "[esp]"),
        ] {
            assert_eq!(optimize(&unsafe_input), unsafe_input);
        }
    }

    // SPEC.md §22.4 – x87-stack och minnestrafik
    #[test]
    fn signed_compare_keeps_branch_direction() {
        let input = "    fild dword [edi+0]\n    fild dword [edi+4]\n    fucomip st0, st1\n    fstp st0\n    ja .at19\n";
        assert_eq!(
            optimize(input),
            "    push eax\n    mov eax, [edi+4]\n    cmp eax, [edi+0]\n    pop eax\n    jg .at19\n"
        );
    }

    // SPEC.md §22.4 – x87-stack och minnestrafik
    #[test]
    fn precision_switch_requires_saved_environment_and_no_integer_wrap() {
        let input = "    fnsave [esp]\n    call seq_render\n    frstor [esp]\nvm_nearest: dw 0x037f\nvm_down:    dw 0x077f\nvm_trunc:   dw 0x0f7f\nvm_round:\n%ifndef EXTENDED_PRECISION\n    fstp dword [ebx]\n    fld dword [ebx]\n%endif\n    ret\n    fmulp st1, st0\n    fstp dword [ebx]\n    fld dword [ebx]\n";
        let result = optimize(input);
        assert!(result.contains("fldcw [vm_nearest]\n    call seq_render\n    frstor [esp]"));
        // SPEC.md §37.8 – Automatisk exportprecision
        let wrap = format!("{input}    fistp qword [ebx]\n");
        let trials = precision_trials(&wrap, "");
        assert_eq!(trials.len(), 1);
        assert_eq!(trials[0].0, "selective");
        assert!(
            trials[0]
                .1
                .ends_with("fmulp st1, st0\n    fistp qword [ebx]\n")
        );
        assert!(
            precision_trials(
                "vm_spill: rest 1\n    fstp tword [vm_spill]\n    fld tword [vm_spill]\n",
                ""
            )
            .is_empty()
        );
        assert!(result.contains("0x007f\nvm_down:    dw 0x047f\nvm_trunc:   dw 0x0c7f"));
        assert!(result.ends_with("fmulp st1, st0\n"));
        for unchanged in [
            format!("%define EXTENDED_PRECISION 1\n{input}"),
            format!("{input}    fistp qword [ebx]\n"),
            input.replace("frstor", "nop"),
            input.replace("fmulp st1, st0", "call vm_sin"),
            input.replace("    fstp dword", ".at4:\n    fstp dword"),
        ] {
            assert_eq!(optimize(&unchanged), unchanged);
        }
    }
}
