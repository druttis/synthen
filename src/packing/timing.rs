//! Offline timing trials for trusted Synthen exports. The normal size search
//! never uses a measured shortcut or changes its PCM reference.
use super::{Tools, check, publish};
use crate::export::{activity, arithmetic};
use std::{fmt::Write, path::Path, sync::atomic::AtomicBool};

fn destination(line: &str) -> Option<&str> {
    let line = line.trim();
    if let Some(mem) = line
        .strip_prefix("mov ")
        .and_then(|v| v.strip_suffix(", edx"))
    {
        return mem.starts_with("[feedback_data + ").then_some(mem);
    }
    let mem = line
        .strip_prefix("fstp dword ")
        .or_else(|| line.strip_prefix("fst dword "))?;
    (mem.ends_with(']') && (mem.starts_with("[edi+") || mem.starts_with("[project_data+")))
        .then_some(mem)
}

enum Protection<'a> {
    Profile,
    All,
    Selected(&'a [u8]),
}

// Only f32 stores. FISTP writes integer bit patterns that may look subnormal.
// A profile records stores which actually needed flushing, including their
// effect on later feedback. Do not time this instrumented run.
fn protect(source: &str, mode: Protection<'_>) -> (String, usize) {
    let mut out = String::new();
    let mut count = 0;
    for line in source.lines() {
        writeln!(out, "{line}").unwrap();
        let Some(mem) = destination(line) else {
            continue;
        };
        let i = count;
        count += 1;
        if let Protection::Selected(hits) = mode
            && hits[i] == 0
        {
            continue;
        }
        if matches!(mode, Protection::Profile) {
            // Share the probe to stay below Crinkler's 64 KiB code-part limit.
            writeln!(out, "    push eax\n    lea eax,{mem}\n    call profile_float\n    pop eax\n    jnc .keep_float_{i}\n    mov byte [store_hits+{i}],1").unwrap();
        } else {
            writeln!(out, "    test dword {mem},0x7f800000\n    jnz .keep_float_{i}\n    and dword {mem},0x80000000").unwrap();
        }
        writeln!(out, ".keep_float_{i}:").unwrap();
    }
    if count > 0 && matches!(mode, Protection::Profile) {
        writeln!(
            out,
            "section .bss
%define PROFILE_STORES {count}
store_hits: resb PROFILE_STORES
section .text
profile_float:
    test dword [eax],0x7f800000
    jnz .skip
    test dword [eax],0x007fffff
    jz .skip
    and dword [eax],0x80000000
    stc
.skip:
    ret"
        )
        .unwrap();
    }
    (out, count)
}

struct Trial {
    name: &'static str,
    asm: String,
    times: Vec<f64>,
    size: usize,
    rejected: bool,
}
impl Trial {
    fn new(name: &'static str, asm: String) -> Self {
        Self {
            name,
            asm,
            times: Vec::new(),
            size: 0,
            rejected: false,
        }
    }
    fn median(&self) -> f64 {
        let mut t = self.times.clone();
        t.sort_by(f64::total_cmp);
        t[t.len() / 2]
    }
}

// The inliner emits a single space before instructions. Restore the
// exporter's indentation for matching only, preserving labels and host tags.
fn instructions(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        if line.starts_with(' ') && !line.starts_with("  ") {
            out.push_str("   ");
        }
        writeln!(out, "{line}").unwrap();
    }
    out
}

fn variants(source: &str, hits: &[u8]) -> Vec<Trial> {
    let mut trials = vec![Trial::new("reference", source.to_owned())];
    let canonical = instructions(source);
    let source = canonical.as_str();
    let mut add = |name, asm: String| {
        if asm == canonical {
            return;
        }
        if !trials
            .iter()
            .any(|t| t.asm.trim_end().lines().eq(asm.trim_end().lines()))
        {
            trials.push(Trial::new(name, asm));
        }
    };
    add("full", protect(source, Protection::All).0);
    let selected = protect(source, Protection::Selected(hits)).0;
    add("selective", selected.clone());
    if selected != canonical {
        add("selective-arithmetic", arithmetic::optimize(&selected));
    }
    add("inactive", activity::optimize(source, true, false));
    add("cache", activity::optimize(source, false, true));
    add("arithmetic", arithmetic::optimize(source));
    let all = arithmetic::optimize(&activity::optimize(source, true, true));
    add("combined", protect(&all, Protection::All).0);
    add(
        "combined-selective",
        arithmetic::optimize(&activity::optimize(&selected, true, true)),
    );
    trials
}

/// Run only on trusted, locally generated assembly. NASM and the resulting
/// native programs execute with the caller's permissions. A separate output
/// pair is published only after complete PCM and repeatability checks.
pub fn measure(
    tools: &Tools,
    source: &str,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<(), String> {
    tools.check_destination(output)?;
    if source.contains(".keep_float_")
        || source.contains("syn_exp_")
        || source.contains(".released_")
    {
        return Err("Supply an original, unoptimized Synthen export".into());
    }
    let ensure_new = || {
        if !output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            || output.try_exists().map_err(|e| e.to_string())?
            || output
                .with_extension("asm")
                .try_exists()
                .map_err(|e| e.to_string())?
        {
            return Err("Use a new output name".into());
        }
        Ok::<(), String>(())
    };
    ensure_new()?;
    let work = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dir = work.path();
    let (profile, n) = protect(source, Protection::Profile);
    let mut hits = vec![0; n];
    let mut profiled = true;
    if n > 0 {
        println!("Profiling {n} stores (one untimed render)");
        if let Err(e) = tools.timed(dir, &profile, false, &mut hits, cancel) {
            check(cancel)?;
            println!("Profiling failed ({e}), disabling selective protection");
            hits.fill(1);
            profiled = false;
        } else {
            for (i, (line, _)) in source
                .lines()
                .enumerate()
                .filter(|(_, l)| destination(l).is_some())
                .enumerate()
            {
                if hits[i] != 0 {
                    println!("subnormal store at ASM line {}", line + 1);
                }
            }
        }
    }
    if profiled {
        println!(
            "subnormal stores {}/{n}",
            hits.iter().filter(|&&b| b != 0).count()
        );
    }
    let mut trials = variants(source, &hits);
    let total = trials.len();
    println!("{total} variants, 3 timed passes. Pass 1 includes an extra repeatability check.");
    let mut reference = None;
    for pass in 0..3 {
        for j in 0..trials.len() {
            let i = if pass % 2 == 0 {
                j
            } else {
                trials.len() - 1 - j
            };
            let t = &mut trials[i];
            if t.rejected {
                continue;
            }
            check(cancel)?;
            println!(
                "Rendering {} (pass {}/3, variant {}/{total}, {} full renders)",
                t.name,
                pass + 1,
                j + 1,
                if pass == 0 { 2 } else { 1 }
            );
            let result = tools.timed(dir, &t.asm, pass == 0, &mut [], cancel);
            let (seconds, pcm) = match result {
                Ok(pair) => pair,
                Err(e) if i != 0 => {
                    check(cancel)?;
                    t.rejected = true;
                    println!("{} rejected: {e}", t.name);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if reference.as_ref().is_some_and(|r| r != &pcm) {
                if i == 0 {
                    return Err("Reference PCM changed".into());
                }
                println!("{} rejected: PCM mismatch", t.name);
                t.rejected = true;
                continue;
            }
            if reference.is_none() {
                println!("{} stereo frames", pcm.len() / 8);
                reference = Some(pcm);
            }
            println!("{} pass {} {seconds:.6} s, PCM OK", t.name, pass + 1);
            t.times.push(seconds);
        }
    }
    let frames = reference.unwrap().len() / 8;
    let base = trials[0].median();
    let mut best = 0;
    let mut best_time = base;
    let mut binary = Vec::new();
    let mut baseline_size = 0;
    for (i, t) in trials.iter_mut().enumerate() {
        if t.rejected {
            continue;
        }
        println!("Packing {}", t.name);
        let exe = match tools.build(dir, &t.asm, cancel) {
            Ok(exe) => exe,
            Err(e) if i != 0 => {
                check(cancel)?;
                println!("{} rejected: {e}", t.name);
                continue;
            }
            Err(e) => return Err(e),
        };
        t.size = exe.len();
        if i == 0 {
            baseline_size = t.size
        }
        let time = t.median();
        let cache_bytes: usize = t
            .asm
            .lines()
            .filter(|s| s.starts_with("syn_exp_"))
            .filter_map(|s| s.split_once(": resd ")?.1.parse::<usize>().ok())
            .sum::<usize>()
            * 4;
        let lo = t.times.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = t.times.iter().copied().fold(0.0, f64::max);
        println!(
            "{} median {time:.6} s [{lo:.6}..{hi:.6}], cache {cache_bytes} B ({:+.2}%), {:.1} ns/frame, {} bytes ({:+})",
            t.name,
            100.0 * (time / base - 1.0),
            time * 1e9 / frames as f64,
            t.size,
            t.size as i64 - baseline_size as i64
        );
        if i == 0 || time < best_time {
            best = i;
            binary = exe;
            best_time = time;
        }
    }
    let winner = &trials[best];
    let (_, flags) = super::link::read(&winner.asm)?;
    println!("{} {}", tools.versions(), flags.join(" "));
    println!("Fastest verified: {}", winner.name);
    ensure_new()?;
    publish::save(output, &winner.asm, Some(&binary), cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §22.6 – Verifiering och urval
    #[test]
    fn inlined_player_keeps_host_and_requires_recognizable_float_rounding() {
        use crate::export::{Precision, render_precision};
        let source = "; synthen-host: small
%define SAMPLE_RATE 44100
%define SONG_SAMPLES 100
_synthen_render:
 fnsave [esp]
.inline_seq_render_1_local_row:
 fmulp st1, st0
 fstp dword [ebx]
 fld dword [ebx]
 fstp dword [edi+16]
 cmp dword [seq_row],100
 jb .inline_seq_render_1_local_row
 frstor [esp]
 ret
vm_nearest: dw 0x037f
vm_down: dw 0x077f
vm_trunc: dw 0x0f7f
vm_round:
 fstp dword [ebx]
 fld dword [ebx]
 ret
";
        for (helper, precision) in [
            (
                " fstp dword [ebx]\n fld dword [ebx]\n ret",
                Some(Precision::Float32),
            ),
            (" ret", Some(Precision::Extended)),
            (" nop\n ret", None),
        ] {
            let input = format!(
                "{}vm_round:\n{helper}\n",
                source.split_once("vm_round:").unwrap().0
            )
            .replace('\n', "\r\n");
            assert_eq!(render_precision(&input), precision);
            let trials = variants(&input, &[1]);
            assert_eq!(trials[0].asm, input);
            assert!(
                trials
                    .iter()
                    .all(|t| t.asm.starts_with("; synthen-host: small"))
            );
            let name = if precision == Some(Precision::Float32) {
                "selective-arithmetic"
            } else {
                assert!(trials.iter().all(|t| !t.asm.contains("dw 0x047f")));
                "full"
            };
            let fast = trials.iter().find(|t| t.name == name).unwrap();
            assert!(fast.asm.contains("and dword [edi+16],0x80000000"));
            assert_eq!(
                fast.asm
                    .contains("fldcw [vm_nearest]\n.inline_seq_render_1_local_row:"),
                precision == Some(Precision::Float32)
            );
            assert_eq!(
                fast.asm.contains("dw 0x047f"),
                precision == Some(Precision::Float32)
            );
        }
    }

    // SPEC.md §22.2 – Subnormaler i x87
    #[test]
    fn protection_only_targets_float_state() {
        let input = "    fistp dword [edi+0]\n    fstp dword [ebx]\n    fst dword [edi+eax*4+16]\n    fstp dword [project_data+4]\n    mov [feedback_data + ebp*8], edx\n";
        let (asm, n) = protect(input, Protection::Selected(&[1, 0, 1]));
        assert_eq!(n, 3);
        assert!(asm.contains("and dword [edi+eax*4+16],0x80000000"));
        assert!(asm.contains("and dword [feedback_data + ebp*8],0x80000000"));
        assert_eq!(asm.matches("0x7f800000").count(), 2);
        assert!(!asm.contains("store_hits"));
    }

    // SPEC.md §22.2 – Subnormaler i x87
    // SPEC.md §22.6 – Verifiering och urval
    #[cfg(windows)]
    #[test]
    fn profile_catches_signed_subnormals_and_rejects_late_divergence() {
        let Some(linker) = std::env::var_os("SYNTHEN_TEST_CRINKLER") else {
            return;
        };
        let tools = Tools::detect(Some(Path::new(&linker))).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut asm = String::from(
            "bits 32
%define SONG_SAMPLES 7
%define SAMPLE_RATE 48000
section .bss
slot: resd 1
section .text
global _synthen_render
_synthen_render:
    push edi
    mov edi,slot
    mov edx,[esp+8]
",
        );
        let mut expected = Vec::new();
        let mut hits = Vec::new();
        for bits in [
            0u32, 1, 0x007fffff, 0x00800000, 0x3f800000, 0x7f800000, 0x7fc00000,
        ] {
            for sign in [0, 0x80000000] {
                let value = bits | sign;
                let small = f32::from_bits(value).is_subnormal();
                hits.push(u8::from(small));
                expected.extend_from_slice(&if small { sign } else { value }.to_le_bytes());
                writeln!(asm,"    mov dword [edi],{value}\n    fld dword [edi]\n    fstp dword [edi+0]\n    mov eax,[edi]\n    mov [edx],eax\n    add edx,4").unwrap();
            }
        }
        asm.push_str("    pop edi\n    ret\n");
        let (profile, n) = protect(&asm, Protection::Profile);
        let mut found = vec![0; n];
        let (secs, pcm) = tools
            .timed(dir.path(), &profile, true, &mut found, &cancel)
            .unwrap();
        assert!(secs > 0.0);
        assert_eq!(found, hits);
        assert_eq!(pcm, expected);
        let selected = protect(&asm, Protection::Selected(&found)).0;
        assert_eq!(
            tools
                .timed(dir.path(), &selected, false, &mut [], &cancel)
                .unwrap()
                .1,
            expected
        );

        // A quiet internal difference becomes audible only in the last frame.
        let late=asm.replace("    fstp dword [edi+0]","    fstp dword [edi]")
            .replace("    pop edi", "    mov dword [edi],0x00400000\n    fld dword [edi]\n    fstp dword [edi+0]\n    mov dword [edx-4],0x7f000000\n    fld dword [edi]\n    fmul dword [edx-4]\n    fstp dword [edx-4]\n    pop edi");
        let output = dir.path().join("winner.exe");
        measure(&tools, &late, &output, &cancel).unwrap();
        assert_eq!(
            std::fs::read_to_string(output.with_extension("asm")).unwrap(),
            late
        );
    }
    // SPEC.md §22.2 – Subnormaler i x87
    // SPEC.md §22.6 – Verifiering och urval
    #[cfg(windows)]
    #[test]
    fn impulse_then_silence_with_feedback() {
        use crate::{
            cell::Cell,
            export::{self, Precision},
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let Some(linker) = std::env::var_os("SYNTHEN_TEST_CRINKLER") else {
            return;
        };
        let tools = Tools::detect(Some(Path::new(&linker))).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut p = Project::new(44100, 60, 1, 4).unwrap();
        p.set_voice_management(false);
        let instrument = p.add_patch("Impulse");
        let fx = p.add_patch("Delay");
        let lane = p.add_lane();
        p.configure_lane(lane, Some(fx), Some(MASTER)).unwrap();
        p.add_track(Track {
            label: Default::default(),
            patch: instrument,
            destination: lane,
        })
        .unwrap();
        let pat = p.add_pattern(Default::default());
        p.append(pat).unwrap();
        *p.cell_mut(pat, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        *p.cell_mut(pat, 0, 1).unwrap() = Cell::OFF;
        let build = |i, keep| {
            let mut g = Graph::default();
            g.add(if i == 0 {
                "gtin g,t; audioout l,r; if g && t {l=1;} else {l=0;} r=l;"
            } else {
                "audioin x,y; audioout l,r; float buf[64]; int i;
                 float filter; float phase; float tail;
                 phase=fract(phase+0.001);
                 filter=0.25*x+0.75*filter;
                 tail=filter+0.8*buf[i];
                 buf[i]=tail;
                 l=tail; r=buf[int(phase*30)];
                 i=i+1; if i >= 64 { i=0; }"
            })?;
            Patch::compile_song_graph(g, 44100, &[], keep)
        };
        let asm = export::compile_with_precision(&p, build, Precision::Float32)
            .unwrap()
            .source;
        let (profile, n) = protect(&asm, Protection::Profile);
        let mut hits = vec![0; n];
        let (_, flushed) = tools
            .timed(dir.path(), &profile, true, &mut hits, &cancel)
            .unwrap();
        assert!(hits.contains(&1));
        let (_, original) = tools
            .timed(dir.path(), &asm, true, &mut [], &cancel)
            .unwrap();
        assert_eq!(original.len(), 4 * 44100 * 8);
        assert!(original[..800].iter().any(|b| *b != 0));
        assert_ne!(original, flushed);
        let selected = protect(&asm, Protection::Selected(&hits)).0;
        assert_eq!(
            tools
                .timed(dir.path(), &selected, false, &mut [], &cancel)
                .unwrap()
                .1,
            flushed
        );
    }

    // SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
    // SPEC.md §22.1 – Reproducerbar tidmätning och profilering
    #[cfg(windows)]
    #[test]
    #[ignore = "requires SYNTHEN_TEST_CRINKLER, NASM, rust-lld and Windows SDK x86 libraries"]
    fn measure_expression_spills() {
        use crate::{
            cell::Cell,
            export::{self, Precision},
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let linker = std::env::var_os("SYNTHEN_TEST_CRINKLER").expect("SYNTHEN_TEST_CRINKLER");
        let tools = Tools::detect(Some(Path::new(&linker))).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut p = Project::new(48000, 128, 4, 64).unwrap();
        p.set_voice_management(false);
        let patch = p.add_patch("Nested");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 75).unwrap();
        p.append(pattern).unwrap();

        // Subtracting the same velocity from the right gives two exact
        // reference streams, one for each parity of the logical depth.
        let mut reference = [None, None];
        for depth in [7usize, 8, 9, 16, 24] {
            let expr = (1..depth).fold("v".to_owned(), |tail, _| format!("v-({tail})"));
            let source = format!("vin v; audioout l,r; l={expr}; r=v;");
            let build = |_, keep| {
                let mut graph = Graph::default();
                graph.add(&source)?;
                let patch = Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)?;
                assert_eq!(patch.stack_depth(), depth);
                Ok(patch)
            };
            let asm = export::compile_with_precision(&p, build, Precision::Float32)
                .unwrap()
                .source;
            let peak = asm
                .lines()
                .find_map(|line| line.strip_prefix("%define EXPR_SPILLS "))
                .map_or(0, |v| v.parse::<usize>().unwrap());
            assert_eq!(peak, depth.saturating_sub(8));
            let size = tools.build(dir.path(), &asm, &cancel).unwrap().len();

            // Warm up, including the host's repeatability and bounds checks.
            let (_, pcm) = tools
                .timed(dir.path(), &asm, true, &mut [], &cancel)
                .unwrap();
            let velocity = 75f32 / 128.;
            let expected =
                [if depth % 2 == 1 { velocity } else { 0. }, velocity].map(f32::to_le_bytes);
            assert_eq!(pcm.len(), 360000 * 8);
            assert!(
                pcm.as_chunks::<8>()
                    .0
                    .iter()
                    .all(|pair| pair == expected.as_flattened())
            );
            let reference = reference[depth % 2].get_or_insert_with(|| pcm.clone());
            assert!(pcm == *reference, "depth {depth} after warm-up");
            let mut ms = [0.; 3];
            for time in &mut ms {
                let (seconds, pcm) = tools
                    .timed(dir.path(), &asm, false, &mut [], &cancel)
                    .unwrap();
                assert!(pcm == *reference, "depth {depth} timed pass");
                *time = seconds * 1000.;
            }
            ms.sort_by(f64::total_cmp);
            eprintln!(
                "depth {depth}, {peak} spills ({} B), {size} B EXE, QPC median {:.3} ms ({ms:.3?})",
                peak * 10,
                ms[1]
            );
        }
    }
}
