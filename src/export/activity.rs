//! Trials for complete-song PCM verification only. Never infer inactivity from
//! a silent output, note-off, or a zero envelope elsewhere in a patch.
use std::{collections::BTreeSet, fmt::Write};

fn numbered(s: &str, prefix: &str, suffix: &str) -> bool {
    s.strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(suffix))
        .is_some_and(|s| s.parse::<u32>().is_ok())
}

fn literal(line: &str) -> Option<&str> {
    let name = line
        .strip_prefix("    fld dword [ebx+")?
        .strip_suffix("-vm_tmp]")?;
    numbered(name, "literal_", "").then_some(name)
}

// Exact fixed point of max(0, level - positive_constant) at +0. The whole
// matched block has zero net stack effect. Keep -0 on the ordinary path.
fn release<'a>(lines: &[&'a str], positive: &BTreeSet<&str>) -> Option<&'a str> {
    let [
        "    fldz",
        load,
        step,
        "    fsubp st1, st0",
        "    fstp dword [ebx]",
        "    fld dword [ebx]",
        "    fucomi st0, st0",
        unordered,
        "    fucomi st0, st1",
        nan,
        greater,
        left,
        "    fxch st1",
        right,
        "    fstp st1",
        store,
    ] = lines
    else {
        return None;
    };
    let addr = load.strip_prefix("    fld dword ")?;
    let id = left.strip_prefix(".left")?.strip_suffix(':')?;
    (numbered(addr, "[edi+", "]")
        && store.strip_prefix("    fstp dword ")? == addr
        && positive.contains(literal(step)?)
        && id.parse::<usize>().is_ok()
        && unordered.strip_prefix("    jp .left")? == id
        && nan.strip_prefix("    jp .right")? == id
        && greater.strip_prefix("    ja .right")? == id
        && right.strip_prefix(".right")?.strip_suffix(':')? == id)
        .then_some(addr)
}

// Walk back from EXP2 to a single self-contained expression. Every dynamic
// input must be keyed by its actual bits, even for simultaneous voices sharing
// a routine. Labels, project reads, random calls and indirect accesses stop it.
fn expression<'a>(lines: &[&'a str]) -> Option<(usize, Vec<&'a str>)> {
    let mut keys = Vec::new();
    let mut need = 1;
    let mut i = lines.len();
    while need != 0 {
        i = i.checked_sub(1)?;
        match lines[i] {
            "    fld dword [ebx]" if i > 0 && lines[i - 1] == "    fstp dword [ebx]" => {
                i -= 1;
            }
            "    faddp st1, st0" | "    fsubp st1, st0" | "    fmulp st1, st0"
            | "    fdivp st1, st0" => need += 1,
            "    fld1" | "    fldz" => need -= 1,
            line if literal(line).is_some() => need -= 1,
            line => {
                let addr = line
                    .strip_prefix("    fild dword ")
                    .or_else(|| line.strip_prefix("    fld dword "))?;
                if addr != "[frame_note]"
                    && !numbered(addr, "[edi+", "]")
                    && !numbered(addr, "[esi+", "]")
                {
                    return None;
                }
                if !keys.contains(&addr) {
                    keys.push(addr);
                }
                need -= 1;
            }
        }
    }
    Some((i, keys))
}

// Each site uses one player-local cache, zeroed by the renderer. Store the
// result at x87 precision so both precision modes use the same path.
fn cache(dst: &mut String, code: &[&str], keys: &[&str], id: usize) {
    let base = format!("syn_exp_{id}");
    writeln!(dst, "    cmp byte [{base}+10], 0\n    je .calc_{id}").unwrap();
    for (n, key) in keys.iter().enumerate() {
        writeln!(
            dst,
            "    mov eax, {key}\n    cmp eax, [{base}+{}]\n    jne .calc_{id}",
            12 + 4 * n
        )
        .unwrap();
    }
    writeln!(dst, "    jmp .reuse_{id}\n.calc_{id}:").unwrap();
    for (n, key) in keys.iter().enumerate() {
        writeln!(
            dst,
            "    mov eax, {key}\n    mov [{base}+{}], eax",
            12 + 4 * n
        )
        .unwrap();
    }
    for line in code {
        writeln!(dst, "{line}").unwrap();
    }
    writeln!(
        dst,
        "    fstp tword [{base}]\n    mov byte [{base}+10], 1\n.reuse_{id}:\n    fld tword [{base}]"
    )
    .unwrap();
}

pub fn optimize(asm: &str, skip: bool, hoist: bool) -> String {
    let lines: Vec<_> = asm.lines().collect();
    let positive: BTreeSet<_> = lines
        .iter()
        .filter_map(|line| {
            let (name, bits) = line.split_once(": dd 0x")?;
            let value = f32::from_bits(u32::from_str_radix(bits, 16).ok()?);
            (value.is_finite() && value > 0.0).then_some(name)
        })
        .collect();
    let mut out = String::new();
    let mut state = String::new();
    let mut next = 0;
    let hoist = hoist
        && lines.contains(&"    mov ecx, syn_bss_end - normalized")
        && lines.ends_with(&["section .bss", "syn_bss_end:"]);
    for (i, &line) in lines.iter().enumerate() {
        if skip
            && line == "    fldz"
            && let Some(chunk) = lines.get(i..i + 16)
            && let Some(addr) = release(chunk, &positive)
        {
            for prior in &lines[next..i] {
                writeln!(out, "{prior}").unwrap();
            }
            writeln!(out, "    cmp dword {addr}, 0\n    je .released_{i}").unwrap();
            for ins in chunk {
                writeln!(out, "{ins}").unwrap();
            }
            writeln!(out, ".released_{i}:").unwrap();
            next = i + chunk.len();
        }
        if hoist
            && line == "    call vm_exp2"
            && let Some((start, keys)) = expression(&lines[..i])
            && start >= next
        {
            for prior in &lines[next..start] {
                writeln!(out, "{prior}").unwrap();
            }
            cache(&mut out, &lines[start..=i], &keys, i);
            writeln!(state, "syn_exp_{i}: resd {}", 3 + keys.len()).unwrap();
            next = i + 1;
        }
    }
    if next == 0 {
        return asm.to_owned();
    }
    for line in &lines[next..] {
        if *line == "syn_bss_end:" {
            out.push_str(&state);
        }
        writeln!(out, "{line}").unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §22.3 – Inaktiv DSP
    // SPEC.md §22.5 – Beräkningar utanför sampleloopen
    // SPEC.md §22.6 – Verifiering och urval
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn native_activity_retrigger_and_modulated_release() {
        use crate::{
            cell::Cell,
            export::{self, Precision},
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(1, 60, 1, 8).unwrap();
        p.set_voice_management(false);
        p.set_project_code("global float ticks;".into()).unwrap();
        let patch = p.add_patch("Modulated decay");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        p.append(pattern).unwrap();
        for (row, note) in [(1, 49), (3, 49), (4, 61)] {
            *p.cell_mut(pattern, 0, row).unwrap() = Cell::note(note, 128).unwrap();
        }
        *p.cell_mut(pattern, 0, 5).unwrap() = Cell::OFF;
        let build = |_, keep| {
            let mut graph = Graph::default();
            graph.add_project(
                p.project_code(),
                "nin n; gtin g,t; audioout l,r; aout live;
                 state float env; state float modulation; state float tail;
                 live=1; ticks+=1;
                 if t && g { env=1; }
                 if g == 0 { env=max(0,env-0.5); }
                 if ticks > 1 { modulation=0.25; }
                 if ticks > 9 { modulation=-0.25; }
                 tail=tail*0.5+env*exp2((n-61)/12+modulation)*0.125;
                 l=tail; r=ticks*0.01+random()*0.001;",
            )?;
            Patch::compile_song_graph(graph, 1, &[], keep)
        };
        for precision in [Precision::Float32, Precision::Extended] {
            let song = export::compile_with_precision(&p, build, precision).unwrap();
            let candidate = optimize(&song.source, true, true);
            assert!(candidate.contains("syn_exp_"));
            if matches!(precision, Precision::Float32) {
                assert!(candidate.contains("je .released_"));
            }
            let reference = export::win32::render(&song.source);
            let frames = export::win32::render(&candidate);
            assert_eq!(frames.len(), 16);
            assert_eq!(frames.len(), reference.len());
            assert!(frames[8][0] > 0.0 && frames[8][0] < frames[7][0]);
            for (frame, expected) in frames.iter().zip(reference) {
                assert_eq!(frame.map(f32::to_bits), expected.map(f32::to_bits));
            }
        }
    }

    // SPEC.md §22.3 – Inaktiv DSP
    const RELEASE: &str = "literal_8: dd 0x38000000
    fldz
    fld dword [edi+8]
    fld dword [ebx+literal_8-vm_tmp]
    fsubp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fucomi st0, st0
    jp .left9
    fucomi st0, st1
    jp .right9
    ja .right9
.left9:
    fxch st1
.right9:
    fstp st1
    fstp dword [edi+8]
    call random_float
    fstp dword [project_data+4]
    call delay_tail
";

    #[test]
    fn only_a_finished_release_can_skip_its_own_arithmetic() {
        let candidate = optimize(RELEASE, true, false);
        assert!(candidate.contains("cmp dword [edi+8], 0\n    je "));
        let tail = candidate.split_once("    fstp dword [edi+8]\n").unwrap().1;
        let (target, effects) = tail.split_once(":\n").unwrap();
        assert!(candidate.contains(&format!("je {target}\n")));
        assert_eq!(
            effects,
            "    call random_float\n    fstp dword [project_data+4]\n    call delay_tail\n"
        );
        for unsafe_case in [
            RELEASE.replace("0x38000000", "0xb8000000"),
            RELEASE.replace("0x38000000", "0x7fc00000"),
            RELEASE.replace("fstp dword [edi+8]", "fstp dword [edi+12]"),
            RELEASE.replace("fsubp", "faddp"),
            RELEASE.replace("    fxch st1", "    call random_float\n    fxch st1"),
        ] {
            assert_eq!(optimize(&unsafe_case, true, false), unsafe_case);
        }
    }

    // SPEC.md §22.5 – Beräkningar utanför sampleloopen
    const PITCH: &str = "    mov ecx, syn_bss_end - normalized
    rep stosb
    fild dword [frame_note]
    fld dword [edi+4]
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    call vm_exp2
section .bss
syn_bss_end:
";

    #[test]
    fn reused_voice_checks_both_pitch_and_modulation_before_reuse() {
        for mode in ["", "%define EXTENDED_PRECISION\n"] {
            let input = format!("{mode}{PITCH}").replace('\n', "\r\n");
            let result = optimize(&input, false, true);
            let guard = result.split_once("    fild dword [frame_note]").unwrap().0;
            for key in ["[frame_note]", "[edi+4]"] {
                assert!(guard.contains(&format!("mov eax, {key}\n    cmp eax,")));
            }
            assert!(result.contains("fstp tword"));
            assert!(result.contains("fld tword"));
            assert!(result.contains("resd 5\nsyn_bss_end:"));
        }
        for dependency in [
            "fld dword [project_data+4]",
            "call random_float",
            "fld dword [edi+eax*4]",
        ] {
            let effectful = PITCH.replace("fld dword [edi+4]", dependency);
            assert_eq!(optimize(&effectful, false, true), effectful);
        }
    }
}
