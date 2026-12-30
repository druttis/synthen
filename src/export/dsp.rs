//! A bounded comparison on the original node bodies. Each pass sees only
//! emitter output, never the sequencer, player, or another pass's handlers.
use super::{
    SongAsm,
    outline::{bytecode, kernels, routing, stream},
};
use std::sync::atomic::{AtomicBool, Ordering};

impl SongAsm {
    /// Return distinct candidates in stable order. The caller retains the
    /// native reference and compares complete linked sizes before PCM checks.
    pub fn dsp_variants(
        &self,
        share: bool,
        cancel: &AtomicBool,
    ) -> Result<Vec<(String, String)>, String> {
        let Some(body) = self.source.get(self.dsp.clone()).filter(|s| !s.is_empty()) else {
            return Ok(Vec::new());
        };
        let check = || {
            if cancel.load(Ordering::Relaxed) {
                Err(String::from("Avbruten"))
            } else {
                Ok(())
            }
        };
        check()?;
        let indexed = !self.source.contains("\nliteral_252:");
        let mut trials = Vec::new();
        let mut add = |name: &str, replacement: Option<String>| -> Result<(), String> {
            check()?;
            if let Some(text) = replacement
                && text != body
            {
                let mut source = self.source.clone();
                source.replace_range(self.dsp.clone(), &text);
                if name.starts_with("immediate") {
                    source = bytecode::prune_literals(&source);
                }
                if !trials.iter().any(|(_, s)| s == &source) {
                    trials.push((format!("dsp-{name}"), source));
                }
            }
            Ok(())
        };
        // Try the existing layouts first, then the two additional opcode
        // orders per bytecode family. All use the same deduplication, size
        // ranking and PCM verification as native trials.
        let mut extra = Vec::new();
        let mut primary = |name: &str, [descending, original, ascending]: [String; 3]| {
            extra.push((format!("{name}-original"), original));
            extra.push((format!("{name}-reverse"), ascending));
            Some(descending)
        };
        if let Some(vm) = bytecode::variants(body, false, false) {
            add("bytecode", primary("bytecode", vm))?;
        }
        check()?;
        if indexed && let Some(vm) = bytecode::variants(body, true, false) {
            add("indexed", primary("indexed", vm))?;
        }
        check()?;
        let implicit = bytecode::variants(body, indexed, true);
        if let Some(vm) = &implicit {
            add("implicit", primary("implicit", vm.clone()))?;
        }
        add("round", routing::transform(body, true, false))?;
        add("route", routing::transform(body, false, true))?;
        let routed = routing::transform(body, true, true);
        add("stack", routed.clone())?;
        let routed = routed.as_deref().unwrap_or(body);
        add("kernels", kernels::transform(body))?;
        if share {
            add("shared", stream::transform(body, indexed))?;
        }
        let optimized = kernels::transform(routed);
        check()?;
        let optimized = optimized.as_deref().unwrap_or(routed);
        let end = optimized.find("\nkernel_0:").unwrap_or(optimized.len());
        let (main, tail) = optimized.split_at(end);
        let shared = if share {
            stream::transform(main, indexed)
        } else {
            None
        };
        check()?;
        let append = |text: &str| format!("{text}{tail}");
        add(
            "native-shared",
            Some(append(shared.as_deref().unwrap_or(main))),
        )?;
        // A shared block can remove enough sites to make the decoder
        // unprofitable. Give bytecode first choice on a separate path.
        let vm = bytecode::variants(main, indexed, true)
            .map(|orders| orders.map(|s| append(&s)))
            .or_else(|| bytecode::variants(routed, indexed, true))
            .or(implicit);
        if let Some(vm) = vm {
            // Sharing applies exclusively to remaining native instructions.
            // Bytecode sites and their handler counts remain unchanged.
            let mixed = vm.map(|asm| {
                let (sites, handlers) = asm.split_at(asm.find("\nbytecode_run:").expect("decoder"));
                let rest = share.then(|| stream::transform(sites, indexed)).flatten();
                format!("{}{handlers}", rest.as_deref().unwrap_or(sites))
            });
            add("mixed", primary("mixed", mixed))?;
        }
        if let Some(vm) = bytecode::immediate(body, indexed, &self.source) {
            add("immediate", primary("immediate", vm))?;
        }
        for (name, asm) in extra {
            add(&name, Some(asm))?;
        }
        // Keep this search bounded to the native stream and the shared
        // kernels path. Byte pools require the positional mirror and are
        // never inputs to these trials. Do not multiply the inline search.
        for base in ["native", "dsp-kernels"] {
            check()?;
            let source = if base == "native" {
                &self.source
            } else if let Some((_, source)) = trials.iter().find(|(name, _)| name == base) {
                source
            } else {
                continue;
            };
            if let Some(alternatives) = normalization_trials(base, source) {
                trials.extend(alternatives);
            }
        }
        // Keep the baseline and compare complete players, including setup.
        // Reuse kernels directly if that path already converts at read time.
        for (base, suffix) in [
            ("native", "native"),
            ("dsp-kernels", "kernels"),
            ("dsp-normal-dsp-kernels-direct", "kernels-direct"),
        ] {
            check()?;
            let source = if base == "native" {
                &self.source
            } else if let Some((_, source)) = trials.iter().find(|(name, _)| name == base) {
                source
            } else {
                continue;
            };
            let arrays = super::implicit::arrays(source);
            let patch = super::compact_active::transform(source);
            if arrays.is_some()
                && let Some(compact) = &patch
                && let Some(asm) = super::implicit::arrays(compact)
            {
                trials.push((format!("dsp-both-{suffix}"), asm));
            }
            if let Some(asm) = arrays {
                trials.push((format!("dsp-arrays-{suffix}"), asm));
            }
            if let Some(asm) = patch {
                trials.push((format!("dsp-patch-{suffix}"), asm));
            }
        }
        check()?;
        if let Some(source) = super::compact_stack::percent_candidate(self) {
            trials.push(("dsp-percent".into(), source));
        }
        check()?;
        Ok(trials)
    }
}

// Keep the search linear in the number of strategies. Apply structural
// changes before rewriting the header and data (which move DSP offsets).
fn compact_player(mut source: String) -> String {
    if source.contains("    syn_normalized ") && !source.contains("\nliteral_bytes:\n") {
        source = source.replacen("%define USE_NORMALIZED 1\n", "", 1);
    }
    if let Some(patch) = super::compact_active::transform(&source) {
        source = patch;
    }
    super::implicit::arrays(&source).unwrap_or(source)
}

/// Packing only. Keep the product in ST0 across an immediately consuming
/// add/subtract. The removed pair has zero net stack effect. The result can
/// differ at a float32 boundary, so never use this for ordinary ASM export.
fn keep_product(body: &str) -> Option<String> {
    let mut result = String::new();
    let mut changed = false;
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        result.push_str(line);
        result.push('\n');
        if line == "    fmulp st1, st0" {
            let mut probe = lines.clone();
            if probe.next() == Some("    fstp dword [ebx]")
                && probe.next() == Some("    fld dword [ebx]")
                && matches!(
                    probe.peek(),
                    Some(&"    faddp st1, st0" | &"    fsubp st1, st0")
                )
            {
                lines = probe;
                changed = true;
            }
        }
    }
    changed.then_some(result)
}

impl SongAsm {
    /// Compare compatible DSP routines on the same compact player. Never
    /// replace the reference, even if a trial looks smaller before linking.
    pub fn routine_trials(
        &self,
        swapped: bool,
        cancel: &AtomicBool,
    ) -> Result<Vec<(String, String)>, String> {
        let Some(body) = self.source.get(self.dsp.clone()).filter(|s| !s.is_empty()) else {
            return Ok(vec![]);
        };
        let mut trials = Vec::new();
        let mut add = |name: &str, asm: String| {
            if (swapped || asm != self.source) && !trials.iter().any(|(_, s)| *s == asm) {
                let prefix = if swapped { "swap" } else { "direct" };
                trials.push((format!("dsp-{prefix}-{name}"), asm));
            }
        };
        if swapped {
            add("native", self.source.clone());
        }
        for shared in [false, true] {
            if cancel.load(Ordering::Relaxed) {
                return Err("Avbruten".into());
            }
            let transform = if shared {
                kernels::shared
            } else {
                kernels::transform
            };
            let name = if shared { "routines" } else { "kernels" };
            let mut source = self.source.clone();
            if let Some(code) = transform(body) {
                source.replace_range(self.dsp.clone(), &code);
            } else if shared {
                continue;
            }
            let source = compact_player(source);
            add(name, source.clone());
            if !swapped
                && !shared
                && let Some(product) = keep_product(body)
            {
                let mut asm = self.source.clone();
                let code = kernels::transform(&product).unwrap_or(product);
                asm.replace_range(self.dsp.clone(), &code);
                let asm = compact_player(asm);
                add(
                    "product",
                    super::relative_state::transform(&asm).unwrap_or(asm),
                );
            }
            if let Some(asm) = super::relative_state::transform(&source) {
                add(&format!("{name}-relative"), asm);
            }
            // Only rewrite the emitted DSP range. Calls, branches and
            // helper implementations outside it must retain their ABI.
            if let Some(rounded) = routing::transform(body, true, false) {
                let mut asm = self.source.clone();
                let code = transform(&rounded).unwrap_or(rounded);
                asm.replace_range(self.dsp.clone(), &code);
                let asm = compact_player(asm);
                if let Some(rel) = super::relative_state::transform(&asm) {
                    add(&format!("{name}-relative-round"), rel);
                }
                add(&format!("{name}-round"), asm);
            }
        }
        Ok(trials)
    }
}
// The original renderer already uses either direct conversion or a mirror.
// Compare the other mode and a fixed table against that original.
fn normalization_trials(base: &str, source: &str) -> Option<[(String, String); 2]> {
    const MIRROR: &str = "%define USE_NORMALIZED 1\n";
    if !source.contains("    syn_normalized ") || source.contains("\nliteral_bytes:\n") {
        return None;
    }
    let direct = source.replacen(MIRROR, "", 1);
    let alternative = if source.contains(MIRROR) {
        ("direct", direct.clone())
    } else {
        ("mirror", format!("{MIRROR}{source}"))
    };
    Some([
        (
            format!("dsp-normal-{base}-{}", alternative.0),
            alternative.1,
        ),
        (
            format!("dsp-normal-{base}-table"),
            format!("%define USE_NTABLE 1\n{direct}"),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cell::Cell,
        export::{Precision, compile_scoped},
        project::{MASTER, Project, Track},
        stack::Patch,
        vm::Graph,
    };
    use std::fmt::Write;

    // SPEC.md §24.1 – Gemensam bytekodstolk
    // SPEC.md §24.3 – Implicit adressering av nodminne
    // SPEC.md §24.4 – Delade delay- och filterrutiner
    fn fixture(precision: Precision) -> SongAsm {
        fixture_with_gains(precision, false)
    }

    fn fixture_with_gains(precision: Precision, gains: bool) -> SongAsm {
        let mut p = Project::new(96, 60, 1, 16).unwrap();
        p.set_project_code(
            "global float ticks; global float modulator;
            fn pre_sample() { ticks+=1; modulator=fract(ticks*0.001); }"
                .into(),
        )
        .unwrap();
        let voice = p.add_patch("Pulse");
        let fx = p.add_patch("Tap bank");
        for _ in 0..2 {
            let lane = p.add_lane();
            p.configure_lane(lane, Some(fx), Some(MASTER)).unwrap();
            p.set_lane_return(lane.index(), Some(lane.index())).unwrap();
            p.add_track(Track {
                label: Default::default(),
                patch: voice,
                destination: lane,
            })
            .unwrap();
        }
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        for (row, track, note) in [(0, 0, 49), (1, 1, 55), (2, 0, 64), (9, 1, 72)] {
            *p.cell_mut(pattern, track, row).unwrap() = Cell::note(note, 101).unwrap();
        }
        // SPEC.md §41.3 – Kombination och verifiering
        let mut instrument =
            String::from("nin note; gtin g,t; audioout l,r; aout live; float x; float y; ");
        if gains {
            *p.cell_mut(pattern, 0, 1).unwrap() = Cell::OFF;
            *p.cell_mut(pattern, 1, 5).unwrap() = Cell::OFF;
            instrument.push_str("in k; live=g; ");
        } else {
            instrument.push_str("live=1; ");
        }
        instrument.push_str("if t && g { x=note*0.003; } else { x=x*0.5; } y=x;\n");
        instrument.push_str(&"y=y*0.25+x*0.5;\n".repeat(36));
        instrument.push_str("if y>0 { y=y+random()*0.0001; } ");
        instrument.push_str(if gains { "l=y+k; r=x;" } else { "l=y; r=x;" });
        let mut delay = String::from("audioin a,b; lastfx u,v; audioout l,r; float mix;\n");
        for i in 0..10 {
            let n = if i == 9 { 1300 } else { 3 + i };
            writeln!(delay, "float buf{i}[{n}]; int pos{i}; float low{i};").unwrap();
        }
        delay.push_str("mix=a+u*0.1+v*0.01;\n");
        for i in 0..10 {
            let n = if i == 9 { 1300 } else { 3 + i };
            writeln!(
                delay,
                "low{i}=low{i}*0.75+buf{i}[pos{i}]*0.25;
                buf{i}[pos{i}]=a+low{i}*0.5;
                mix=mix+low{i}*0.01;
                pos{i}=pos{i}+1; if pos{i}>={n} {{ pos{i}=0; }}"
            )
            .unwrap();
        }
        delay.push_str("l=mix+buf0[pos0+1]*modulator; r=b-mix*0.25+ticks*1e-8;");
        compile_scoped(
            &p,
            |i, keep| {
                let mut graph = Graph::default();
                let node = graph
                    .add_project(p.project_code(), if i == 0 { &instrument } else { &delay })?;
                if i != 0 && gains {
                    for len in [3, 5, 7] {
                        graph.add_project(
                            p.project_code(),
                            &format!(
                                "audioin a,b; float x[{len}]; int i; audioout l,r;
                             l=x[i]; x[i]=a; r=b; i+=1; if i==8 {{ i=0; }}"
                            ),
                        )?;
                    }
                }
                if i == 0 && gains {
                    let clock = graph.add_project(p.project_code(), "out y; y=y+0.0001;")?;
                    graph.set_global(clock, true)?;
                    graph.connect(clock, "y", node, "k")?;
                    // SPEC.md §37.3 – Opkodordning, packning och verifiering
                    for gain in ["-0.25", "0.5"] {
                        graph.add_project(
                            p.project_code(),
                            &format!("vin v; audioout l,r; l=v*({gain}); r=v*({gain});"),
                        )?;
                    }
                }
                Patch::compile_song_graph(graph, 96, &[], keep)
            },
            precision,
            |i| gains && i == 0,
        )
        .unwrap()
    }

    // SPEC.md §42.4 – Färre explicita avrundningar
    #[test]
    fn product_trial_has_no_intervening_control_flow() {
        let product = "    fmulp st1, st0\n";
        let round = "    fstp dword [ebx]\n    fld dword [ebx]\n";
        for op in ["faddp", "fsubp"] {
            let end = format!("    {op} st1, st0\n");
            assert_eq!(
                super::keep_product(&format!("{product}{round}{end}")),
                Some(format!("{product}{end}"))
            );
            for barrier in [".join:", "    call vm_exp2", "    fucomi st0, st1"] {
                assert!(
                    super::keep_product(&format!("{product}{round}{barrier}\n{end}")).is_none()
                );
            }
        }
    }

    // SPEC.md §42.4 – Färre explicita avrundningar
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn product_threshold_changes_long_feedback_and_requires_pcm_gate() {
        let mut p = Project::new(4096, 60, 1, 4).unwrap();
        let patch = p.add_patch("Threshold");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        let song = compile_scoped(
            &p,
            |_, keep| {
                let mut graph = Graph::default();
                // 4097² is halfway between 16,785,408 and 16,785,410 in float32.
                graph.add(
                    "gtin g,t; audioout l,r; float x; float y;
                if t && g { x=4097; }
                if -16785408 + x*x > 0 { y=y*0.999+0.001; }
                l=y; r=y;",
                )?;
                Patch::compile_song_graph(graph, 4096, &[], keep)
            },
            Precision::Float32,
            |_| false,
        )
        .unwrap();
        let original = crate::export::win32::render(&song.source);
        let trials = song.routine_trials(false, &false.into()).unwrap();
        let (_, asm) = trials
            .iter()
            .find(|(n, _)| n == "dsp-direct-product")
            .unwrap();
        let relaxed = crate::export::win32::render(asm);
        assert!(original.len() >= 4096);
        assert_eq!(original.last(), Some(&[0.0, 0.0]));
        assert!(relaxed.last().unwrap()[0] > 0.9);
    }

    // SPEC.md §42.5 – Specialisering och verifierat storleksval
    #[test]
    fn routine_trials_are_bounded_distinct_and_cancellable() {
        let song = fixture_with_gains(Precision::Float32, true);
        let cancel = AtomicBool::new(false);
        let trials = song.routine_trials(false, &cancel).unwrap();
        assert!(!trials.is_empty() && trials.len() <= 9);
        assert_eq!(trials, song.routine_trials(false, &cancel).unwrap());
        for (i, (_, asm)) in trials.iter().enumerate() {
            assert_ne!(asm, &song.source);
            assert!(!trials[..i].iter().any(|(_, prev)| prev == asm));
        }
        assert!(song.routine_trials(false, &true.into()).is_err());
    }

    // SPEC.md §24.7 – Automatiskt urval och verifiering, §35.7 – Exportlokala opkoder och packning
    #[test]
    fn bounded_deterministic_search_keeps_the_native_reference() {
        let song = fixture(Precision::Float32);
        let cancel = AtomicBool::new(false);
        let variants = song.dsp_variants(true, &cancel).unwrap();
        assert_eq!(variants, song.dsp_variants(true, &cancel).unwrap());
        // Six native/sharing trials plus five families with three opcode orders.
        // SPEC.md §37.2 – Normaliserade värden i minnet
        // Two additional normalization alternatives on up to two paths.
        // SPEC.md §41.1 – Implicita arrayadresser
        // SPEC.md §41.2 – Kompaktare patchströmmar
        // SPEC.md §41.3 – Kombination och verifiering
        // SPEC.md §75.2 – Gemensam avkodning och urval
        assert!(variants.len() <= 6 + 5 * 3 + 2 * 2 + 3 * 3 + 1);
        for suffix in ["-original", "-reverse"] {
            assert!(
                variants
                    .iter()
                    .any(|(name, asm)| name.ends_with(suffix) && asm.contains("call bytecode_run"))
            );
        }
        assert!(variants.iter().all(|(_, asm)| *asm != song.source));
        assert!(
            variants
                .iter()
                .any(|(_, asm)| asm.contains("call bytecode_run"))
        );
        assert!(variants.iter().any(|(_, asm)| asm.contains("call kernel_")));
        assert!(
            variants
                .iter()
                .any(|(_, asm)| asm.contains("call bytecode_run")
                    && (asm.contains("call stream_") || asm.contains("call kernel_")))
        );
        assert!(!song.source.contains("bytecode_run"));
        cancel.store(true, Ordering::Relaxed);
        assert!(song.dsp_variants(true, &cancel).is_err());
    }

    // SPEC.md §41.2 – Kompaktare patchströmmar
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
    fn terminal_active_accepts_both_zero_signs_and_writes_the_full_word() {
        for precision in [Precision::Float32, Precision::Extended] {
            let song = fixture(precision);
            let compact = crate::export::compact_active::transform(&song.source).unwrap();
            // Invoke the emitted dispatch at a known voice slot, poisoning the
            // previous result so that a partial write cannot pass unnoticed.
            let mut probe = compact.replace("    call seq_render", "    call probe_active");
            probe.push_str(
                "
section .data
probe_stream: db OP_ACTIVE, 0
probe_values: dd 0, 0x80000000, 1, 0x80000001, 0x3f800000, 0xbf800000
section .text
probe_active:
    mov ebp, edi
    xor eax, eax
    mov ecx, SONG_SAMPLES * 2
    rep stosd
    mov edi, probe_values
    mov ebx, vm_tmp
.next:
    mov esi, probe_stream
    mov dword [frame_active], 0xffff0000
    call vm_next
    mov eax, [frame_active]
    mov [ebp], eax
    add ebp, 4
    add edi, 4
    cmp edi, probe_values+24
    jb .next
    ret
",
            );
            let actual = crate::export::win32::render(&probe);
            assert_eq!(
                actual[..3]
                    .iter()
                    .flatten()
                    .map(|x| x.to_bits())
                    .collect::<Vec<_>>(),
                [0, 0, 1, 1, 1, 1]
            );
        }
    }

    // SPEC.md §41.3 – Kombination och verifiering
    #[test]
    fn combined_trials_keep_separate_and_original_paths() {
        for precision in [Precision::Float32, Precision::Extended] {
            let song = fixture_with_gains(precision, true);
            let trials = song.dsp_variants(true, &false.into()).unwrap();
            for suffix in ["native", "kernels", "kernels-direct"] {
                for family in ["arrays", "patch", "both"] {
                    let name = format!("dsp-{family}-{suffix}");
                    let (_, asm) = trials.iter().find(|(n, _)| n == &name).expect(&name);
                    assert_eq!(asm.contains("array_sizes:"), family != "patch");
                    assert_eq!(
                        asm.contains("node_active:\n    movzx eax, byte [esi]"),
                        family != "arrays"
                    );
                }
            }
            assert!(!song.source.contains("array_sizes:"));
        }
    }

    // SPEC.md §41.3 – Kombination och verifiering
    // SPEC.md §35.7 – Exportlokala opkoder och packning, §35.8 – Verifiering
    #[cfg(windows)]
    #[test]
    #[ignore = "requires SYNTHEN_TEST_CRINKLER, NASM, rust-lld and Windows SDK x86 libraries"]
    fn compare_packed_dispatch_orders_and_inline_search() {
        use crate::packing::{self, Mode, Options, Tools};
        let Some(linker) = std::env::var_os("SYNTHEN_TEST_CRINKLER") else {
            return;
        };
        let options = Options {
            mode: Mode::SmallExe,
            inline: true,
            crinkler: Some(linker.into()),
            ..Default::default()
        };
        let tools = Tools::detect(options.crinkler.as_deref()).unwrap();
        let cancel = AtomicBool::new(false);
        let dir = tempfile::tempdir().unwrap();
        let song = fixture_with_gains(Precision::Float32, true);
        let candidates = std::iter::once(("native".to_owned(), song.source.clone()))
            .chain(song.dsp_variants(true, &cancel).unwrap())
            .collect::<Vec<_>>();
        let mut minimum = usize::MAX;
        for (name, asm) in &candidates {
            let size = tools.build(dir.path(), asm, &cancel).unwrap().len();
            eprintln!("{name}: {size} bytes");
            minimum = minimum.min(size);
        }
        let output = dir.path().join("best.exe");
        let summary = packing::pack(candidates, &output, &options, &cancel, |_| {}, true).unwrap();
        eprintln!("{summary}");
        let winner = std::fs::metadata(&output).unwrap().len() as usize;
        assert!(winner <= minimum);
        let asm = std::fs::read_to_string(output.with_extension("asm")).unwrap();
        assert_eq!(
            tools.build(dir.path(), &asm, &cancel).unwrap().len(),
            winner
        );
    }

    // SPEC.md §24.1 – Gemensam bytekodstolk
    // SPEC.md §24.5 – Färre x87-avrundningar
    // SPEC.md §35.8 – Verifiering
    // SPEC.md §24.6 – Stackbaserad signalrouting
    // SPEC.md §24.7 – Automatiskt urval och verifiering
    // SPEC.md §41.2 – Kompaktare patchströmmar
    // SPEC.md §41.3 – Kombination och verifiering
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
    fn native_dsp_programs_preserve_polyphony_stereo_and_delay_tails() {
        use crate::export::win32::render;
        for precision in [Precision::Float32, Precision::Extended] {
            let song = fixture_with_gains(precision, true);
            let frames = render(&song.source);
            assert!(frames.iter().any(|s| s[0] != s[1]));
            // SPEC.md §37.3 – Opkodordning, packning och verifiering
            let trials = song.dsp_variants(true, &AtomicBool::new(false)).unwrap();
            assert!(
                trials
                    .iter()
                    .any(|(name, _)| name == "dsp-normal-dsp-kernels-table")
            );
            assert!(trials.iter().any(|(name, _)| name == "dsp-immediate"));
            // SPEC.md §42.5 – Specialisering och verifierat storleksval
            let structural = song.routine_trials(false, &false.into()).unwrap();
            for (name, asm) in trials.into_iter().chain(
                structural
                    .into_iter()
                    .filter(|(name, _)| !name.ends_with("-product")),
            ) {
                let actual = render(&asm);
                assert_eq!(frames.len(), actual.len());
                for (i, (a, b)) in actual.into_iter().zip(&frames).enumerate() {
                    assert_eq!(
                        a.map(f32::to_bits),
                        b.map(f32::to_bits),
                        "{name} {precision:?} frame {i}"
                    );
                }
            }
        }
    }
}
