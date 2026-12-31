use std::{fs, io, process::Command};
use synthen::{
    cell::Cell,
    export::{self, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

// SPEC.md §94 – Naturlig x87-precision i exporten
#[test]
fn repeated_arithmetic_keeps_extended_precision() {
    let asm = compile(
        &song(false),
        [
            "nin n; audioout l,r; l=((((n*0.1)*0.2)*0.3)*0.4)*0.5; r=l;",
            "audioin l,r; audioout a,b; a=l; b=r;",
        ],
    )
    .source;
    assert!(!asm.contains("call calc_"));
    assert!(!asm.contains("call vm_round"));
    assert!(asm.contains("%define EXTENDED_PRECISION 1"));
    assert!(!asm.contains("fmulp st1, st0\n    fstp dword [ebx]\n    fld dword [ebx]"));
}

// SPEC.md §7 – Packningsvänlig x87-kod
#[test]
fn repeated_array_logic_and_extrema_are_inline() {
    let asm = compile(
        &song(false),
        [
            "gtin g,t; nin n; float a[128]; float b[128]; audioout l,r;
             if (g && t) { a[int(n)] = min(n,60); }
             if (g && n) { b[int(n)] = min(n,80); }
             l = max(a[int(n)],1.0); r = max(b[int(n)],2.0);",
            "audioin l,r; audioout a,b; a=l; b=r;",
        ],
    )
    .source;
    assert!(!asm.contains("call calc_"));
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn unity_controls_need_neither_operands_nor_arithmetic() {
    let source = "param level=1; vin v; audioout l,r; l=level*v/level; r=random()*level;";
    let direct = "vin v; audioout l,r; l=v; r=random();";
    let fx = "audioin a,b; audioout l,r; l=a; r=b;";
    assert_eq!(
        compile(&song(false), [source, fx]).source,
        compile(&song(false), [direct, fx]).source
    );
    let live = Patch::compile_node(source, 48000).unwrap();
    let mut voice = live.voice_with_seed(345);
    voice.set_input("level", 0.5).unwrap();
    let plain = Patch::compile_node(direct, 48000).unwrap();
    let mut reference = plain.voice_with_seed(345);
    let mut frame = synthen::vm::Frame::default();
    let mut other = frame;
    assert_eq!(
        voice.process(&mut frame)[1],
        reference.process(&mut other)[1] * 0.5
    );
}

fn song(feedback: bool) -> Project {
    let mut p = Project::new(48000, 125, 4, 1).unwrap();
    let instrument = p.add_patch("Instrument");
    let fx = p.add_patch("Stereo");
    p.add_patch("Unused");
    let a = p.add_lane();
    let b = p.add_lane();
    p.configure_lane(a, Some(fx), Some(if feedback { b } else { MASTER }))
        .unwrap();
    p.configure_lane(b, Some(fx), Some(a)).unwrap();
    p.configure_lane(MASTER, Some(fx), None).unwrap();
    for destination in [b, a] {
        p.add_track(Track {
            patch: instrument,
            destination,
            label: Default::default(),
        })
        .unwrap();
    }
    let id = p.add_pattern(Default::default());
    for track in 0..2 {
        *p.cell_mut(id, track, 0).unwrap() = Cell::note(58, 64).unwrap();
    }
    p.append(id).unwrap();
    p
}

// SPEC.md §7 – Jämförelse av packade nodrutiner
#[test]
fn arbitrary_nodes_can_share_a_prefix_with_live_operands() {
    let p = song(true);
    let sources = [
        "audioout l,r; l=random()*0.25+random(); r=l;",
        "audioin a,b; audioout l,r; l=random()*0.5-random()+a; r=b;",
    ];
    let [specialized, shared, hybrid] =
        export::compile_variants(&p, |id, keep| patch(sources[id], keep))
            .unwrap()
            .map(|s| s.source);
    assert_eq!(specialized, compile(&p, sources).source);
    assert_eq!(specialized.matches("%define OP_NODE_").count(), 2);
    assert_eq!(shared.matches("%define OP_NODE_").count(), 1);
    assert_eq!(hybrid.matches("%define OP_NODE_").count(), 2);
    assert_eq!(hybrid.matches("call common_").count(), 2);
    assert_eq!(shared.matches("call random_float").count(), 2);
    assert_eq!(hybrid.matches("call random_float").count(), 2);
}

// SPEC.md §7 – Jämförelse av packade nodrutiner
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_random_prefix_preserves_feedback_and_branches() {
    let sources = [
        "audioout l,r; l=(random()*0.25+random())*0.875+random(); if l>0.5 { l=l-1; } r=l;",
        "audioin a,b; audioout l,r; l=(random()*0.5+random()*0.25)*0.875+random()+a; for i in 0..2 { l*=0.25; } r=b;",
    ];
    let [specialized, shared, hybrid] =
        export::compile_variants(&song(true), |id, keep| patch(sources[id], keep)).unwrap();
    assert!(hybrid.source.contains("call common_"));
    for variant in [&shared, &hybrid] {
        assert_eq!(variant.source.matches("call resume_").count(), 2);
    }
    let render = |s: SongAsm| {
        win32::render(&s.source)
            .into_iter()
            .map(|frame| frame.map(f32::to_bits))
            .collect::<Vec<_>>()
    };
    let reference = render(specialized);
    assert_eq!(render(shared), reference);
    assert_eq!(render(hybrid), reference);
}

fn patch(source: &str, keep_random: bool) -> Result<Patch, String> {
    let mut graph = Graph::default();
    graph.add(source)?;
    Patch::compile_song_graph(graph, 48000, &[], keep_random)
}

fn compile(project: &Project, sources: [&str; 2]) -> SongAsm {
    export::compile(project, |id, keep| patch(sources[id], keep)).unwrap()
}

// SPEC.md §15 – Normaliserade konstanter vid packning
#[cfg(windows)]
fn check_byte_pool(base: &SongAsm) {
    let reference = win32::render(&base.source);
    assert!(reference.iter().flatten().any(|&v| v != 0.0));
    let data = base.byte_pool().unwrap();
    let bss = base.byte_pool_bss().unwrap();
    assert_ne!(data.source, bss.source);
    for (section, candidate) in [(".data", data), (".bss", bss)] {
        assert!(candidate.source.contains("%define USE_NORMALIZED 1"));
        let actual = win32::render(&candidate.source);
        assert_eq!(actual.len(), reference.len());
        for (i, (&a, &b)) in actual.iter().zip(&reference).enumerate() {
            assert_eq!(
                a.map(f32::to_bits),
                b.map(f32::to_bits),
                "{section} frame {i}"
            );
        }
    }
}

// SPEC.md §15 – Normaliserade konstanter vid packning
// SPEC.md §7 – Gemensam patchström och sektioner
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn byte_pool_preserves_new_and_existing_normalization_loops() {
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        for (reads, left, right) in [
            (0, "v*0.25", "v*0.25"),
            (1, "v*(-0.5)", "v*0.25"),
            (2, "v*(-1.0)+0.25", "v*0.25+0.5"),
        ] {
            let base = export::compile_with_precision(
                &song(false),
                |id, keep| {
                    if id == 1 {
                        // The integer and float 0.5 share the same 32 bits.
                        return patch(
                            "audioin a,b; audioout l,r; l=a*0.5+0.1;
                             r=b+float(int(a)+1056964608)*0.0000000001;",
                            keep,
                        );
                    }
                    let mut graph = Graph::default();
                    let a = graph.add(&format!("vin v; out y; y={left};"))?;
                    let b = graph.add(&format!("vin v; out y; y={right};"))?;
                    let sink = graph.add("in a; in b; audioout l,r; l=a+a; r=b+b;")?;
                    graph.connect(a, "y", sink, "a")?;
                    graph.connect(b, "y", sink, "b")?;
                    Patch::compile_song_graph(graph, 48000, &[], keep)
                },
                precision,
            )
            .unwrap();
            assert_eq!(base.source.matches("    syn_normalized ").count(), reads);
            assert_eq!(base.source.contains("%define USE_NORMALIZED 1"), reads > 1);
            check_byte_pool(&base);
        }
    }
}

// SPEC.md §37.2 – Normaliserade värden i minnet
fn normalized_song(precision: export::Precision, reads: usize) -> SongAsm {
    let (a, b) = match reads {
        0 => ("v*0.25", "v*0.25"),
        1 => ("v*(-0.25)", "v*0.25"),
        2 => ("v*(-0.25)+0.25", "v*0.25+(-0.25)"),
        _ => unreachable!(),
    };
    export::compile_with_precision(
        &song(false),
        |id, keep| {
            if id == 1 {
                return patch("audioin a,b; audioout l,r; l=a; r=b;", keep);
            }
            let mut graph = Graph::default();
            let a = graph.add(&format!("vin v; out y; y={a};"))?;
            let b = graph.add(&format!("vin v; out y; y={b};"))?;
            let sink = graph.add("in a; in b; audioout l,r; l=a+a; r=b+b;")?;
            graph.connect(a, "y", sink, "a")?;
            graph.connect(b, "y", sink, "b")?;
            Patch::compile_song_graph(graph, 48000, &[], keep)
        },
        precision,
    )
    .unwrap()
}

// SPEC.md §37.2 – Normaliserade värden i minnet
#[test]
fn normalization_search_adds_only_missing_modes_for_live_operands() {
    for reads in 0..=2 {
        let song = normalized_song(export::Precision::Float32, reads);
        assert_eq!(song.source.matches("    syn_normalized ").count(), reads);
        let variants = song.dsp_variants(false, &false.into()).unwrap();
        let native: Vec<_> = variants
            .iter()
            .filter(|(name, _)| name.starts_with("dsp-normal-native-"))
            .collect();
        if reads == 0 {
            assert!(native.is_empty());
            continue;
        }
        assert_eq!(native.len(), 2);
        let modes: std::collections::BTreeSet<_> = std::iter::once(&song.source)
            .chain(native.into_iter().map(|(_, asm)| asm))
            .map(|asm| {
                (
                    asm.contains("%define USE_NORMALIZED 1"),
                    asm.contains("%define USE_NTABLE 1"),
                )
            })
            .collect();
        assert_eq!(modes, [(true, false), (false, true), (false, false)].into());
    }
}

// SPEC.md §37.2 – Normaliserade värden i minnet
// SPEC.md §37.3 – Opkodordning, packning och verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries, optional SYNTHEN_TEST_CRINKLER"]
fn normalized_operand_modes_render_identical_stereo() {
    let tools = std::env::var_os("SYNTHEN_TEST_CRINKLER")
        .map(|path| synthen::packing::Tools::detect(Some(std::path::Path::new(&path))).unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let song = normalized_song(precision, 2);
        let reference = win32::render(&song.source);
        assert!(reference.iter().any(|[a, b]| *a != *b));
        let variants = song.dsp_variants(false, &cancel).unwrap();
        let native = variants
            .into_iter()
            .filter(|(name, _)| name.starts_with("dsp-normal-native-"));
        for (name, source) in std::iter::once(("mirror".to_owned(), song.source)).chain(native) {
            let actual = win32::render(&source);
            assert_eq!(actual.len(), reference.len());
            for (a, b) in reference.iter().zip(actual) {
                assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "{name}");
            }
            if let Some(tools) = &tools {
                let exe = tools.build(tmp.path(), &source, &cancel).unwrap();
                eprintln!("{precision:?} {name} {} bytes", exe.len());
            }
        }
    }
}

// SPEC.md §37.3 – Opkodordning, packning och verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
fn all_signed_operand_bytes_at_different_stream_positions() {
    // Exercise the generated startup and read macro directly. Include raw 0:
    // an ordinary constant of this value would have selected fldz instead.
    let values = (0..=u8::MAX)
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let stream = format!("probe_bytes:\n    db {values}\n    db 42\n    db {values}\npatches_end:");
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let song = normalized_song(precision, 2);
        let variants = song.dsp_variants(false, &false.into()).unwrap();
        let native = variants
            .into_iter()
            .filter(|(name, _)| name.starts_with("dsp-normal-native-"));
        for (name, source) in std::iter::once(("mirror".to_owned(), song.source)).chain(native) {
            let mut code = source
                .replace("patches_end:", &stream)
                .replace("    call seq_render", "    call probe_reads");
            code.push_str(
                "
section .text
probe_reads:
    mov ecx, SONG_SAMPLES
    xor edx, edx
.probe:
    lea esi, [probe_bytes + edx]
    syn_normalized 0
    fstp dword [edi]
    syn_normalized 257
    fstp dword [edi+4]
    add edi, 8
    inc dl
    loop .probe
    ret
",
            );
            let actual = win32::render(&code);
            assert!(actual.len() >= 256);
            for (i, pair) in actual.into_iter().enumerate() {
                let expected = (f32::from(i as i8) / 128.).to_bits();
                assert_eq!(
                    pair.map(f32::to_bits),
                    [expected; 2],
                    "{precision:?} {name} byte {i}"
                );
            }
        }
    }
}

// SPEC.md §14 – DSP-patternmatchning och automatisk outlining
#[test]
fn outlining_skips_songs_without_repeated_dsp() {
    let base = compile(
        &song(false),
        [
            "audioout l,r; l=1; r=0;",
            "audioin a,b; audioout l,r; l=a; r=b;",
        ],
    );
    for mode in [
        export::OutlineMode::Exact,
        export::OutlineMode::Parameterized,
    ] {
        assert!(base.outlined(mode).is_none());
    }
}

// Each expression appears once in an instrument and once in a different
// node on the FX path. The asymmetric branch keeps the routines distinct.
fn outline_fixture(precision: export::Precision, terms: [&str; 2]) -> SongAsm {
    let [lead, effect] = terms.map(|term| {
        format!("phase * 0.83 + {term} - 0.13 + 0.41 - {term} * 0.17 + 0.375 - 0.125 + {term} * 0.03 - 0.15 + 0.4")
    });
    let sources = [
        format!(
            "float phase; gtin g,t; audioout l,r;
                 phase=phase*0.25+random()*0.1;
                 if t {{ l=phase; }} else {{ l={lead}; }}
                 r=phase;"
        ),
        format!(
            "audioin a,b; float memory; float phase; audioout l,r;
                 memory=memory*0.5+b; phase=phase*0.125+a;
                 l={effect}; r=memory;"
        ),
    ];
    export::compile_with_precision(
        &song(false),
        |id, keep| patch(&sources[id], keep),
        precision,
    )
    .unwrap()
}

// SPEC.md §15 – Normaliserade konstanter vid packning
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn byte_pool_preserves_outlined_literal_addresses() {
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let base = outline_fixture(precision, ["0.25", "0.75"]);
        let outlined = base.outlined(export::OutlineMode::Parameterized).unwrap();
        check_byte_pool(&outlined);
    }
}

// SPEC.md §14 – DSP-patternmatchning och automatisk outlining
#[test]
fn outlining_is_deterministic_across_distinct_node_types() {
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let base = outline_fixture(precision, ["0.23", "0.23"]);
        let mode = export::OutlineMode::Exact;
        let candidate = base.outlined(mode).unwrap();
        assert_eq!(candidate.source, base.outlined(mode).unwrap().source);
        assert_eq!(
            (candidate.voices, candidate.stolen),
            (base.voices, base.stolen)
        );
        let callers = candidate
            .source
            .split("\nnode_")
            .skip(1)
            .filter(|node| node.contains("call outline_"))
            .count();
        assert!(callers >= 2);
        assert!(!base.source.contains("call outline_"));
    }
}

// SPEC.md §14 – DSP-patternmatchning och automatisk outlining
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn outlining_preserves_native_state_literals_branches_and_random_order() {
    use export::OutlineMode::{Exact, Parameterized};
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        for (mode, terms) in [
            (Exact, ["0.23", "0.23"]),
            (Parameterized, ["0.23", "0.67"]),
            (Parameterized, ["phase", "phase"]),
        ] {
            let base = outline_fixture(precision, terms);
            let outlined = base.outlined(mode).unwrap();
            if mode == Parameterized {
                let address = if terms[0] == "phase" {
                    "[edi+"
                } else {
                    "[ebx+literal_"
                };
                let operands: std::collections::BTreeSet<_> = outlined
                    .source
                    .lines()
                    .zip(outlined.source.lines().skip(1))
                    .filter(|(_, next)| next.trim_start().starts_with("call outline_"))
                    .filter_map(|(line, _)| line.split_once(address).map(|(_, offset)| offset))
                    .collect();
                assert!(operands.len() >= 2, "{precision:?} {terms:?} {operands:?}");
            }
            let original = win32::render(&base.source);
            let actual = win32::render(&outlined.source);
            assert_eq!(actual.len(), original.len());
            assert!(original.windows(2).any(|w| w[0] != w[1]));
            for (i, (&a, &b)) in actual.iter().zip(&original).enumerate() {
                assert_eq!(
                    a.map(f32::to_bits),
                    b.map(f32::to_bits),
                    "{mode:?} {precision:?} {terms:?} frame {i}"
                );
            }
        }
    }
}

// SPEC.md §36.4 – Automatisk pre_sample i projektkod, §34.3 – Eliminering vid export
#[test]
fn dead_pre_sample_accumulator_needs_no_code_or_storage() {
    let mut p = song(false);
    let sources = [
        "audioout l,r; l=0.125;",
        "audioin a,b; audioout l,r; l=a; r=b;",
    ];
    let normal = compile(&p, sources).source;
    assert!(!normal.contains("pre_sample"));
    for code in [
        "fn pre_sample() { return 42; }",
        "accum float unused; fn pre_sample() { unused+=1; }",
    ] {
        p.set_project_code(code.into()).unwrap();
        assert_eq!(compile(&p, sources).source, normal);
    }
}

// SPEC.md §6 – DSP-språk, §7 – NASM-data för en låt
#[test]
fn project_bpm_folds_into_instruments_and_fx_before_song_export() {
    let mut p = song(false);
    p.set_bpm(173);
    let build = |tempo: &str| {
        export::compile(&p, |id, keep| {
            let mut graph = Graph::default().with_bpm(p.bpm());
            let source = [
                "audioout l,r; l=BPM/512; r=l;",
                "audioin a,b; audioout l,r; l=a/BPM; r=b;",
            ][id];
            graph.add(&source.replace("BPM", tempo))?;
            Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)
        })
        .unwrap()
        .source
    };
    assert_eq!(build("BPM"), build("173.0"));
}

fn factory_variants(source: &str, controls: [&[(&str, f32)]; 2]) -> [String; 3] {
    export::compile_variants(&song(false), |id, keep| {
        let mut graph = Graph::default();
        let unit = graph.add_named(source, "Unit")?;
        let output = graph.add_named("in x; audioout l,r; l=x; r=x;", "Sink")?;
        graph.connect(unit, "value", output, "x")?;
        let values: Vec<_> = controls[id]
            .iter()
            .map(|&(name, value)| (unit, name, value))
            .collect();
        Patch::compile_song_graph(graph, 48000, &values, keep)
    })
    .unwrap()
    .map(|song| song.source)
}

// SPEC.md §7 – Återanvändning av DSP-kod, Jämförelse av packade nodrutiner
#[test]
fn waveform_changes_keep_one_opcode_across_patches() {
    let osc = include_str!("../src/designer/model/osc.dsp");
    for asm in factory_variants(osc, [&[("wave", 0.)], &[("wave", 1.)]]) {
        assert_eq!(asm.matches("%define OP_NODE_").count(), 2);
        assert_eq!(asm.matches("db OP_UNIT\n").count(), 2);
        assert!(
            asm.split_once("node_table:")
                .unwrap()
                .1
                .contains("    call vm_sin\n")
        );
    }
}

// SPEC.md §7 – Återanvändning av DSP-kod
#[test]
fn uniform_saw_omits_sine_and_wave_operand() {
    let osc = include_str!("../src/designer/model/osc.dsp");
    for asm in factory_variants(osc, [&[("wave", 1.)]; 2]) {
        assert!(
            !asm.split_once("node_table:")
                .unwrap()
                .1
                .contains("    call vm_sin\n")
        );
        assert!(asm.contains("db OP_UNIT\n    db OP_SINK\n"));
    }
}

// SPEC.md §7 – Återanvändning av DSP-kod
#[test]
fn full_sustain_removes_decay_from_code_and_data() {
    let adsr = include_str!("../src/designer/model/adsr.dsp");
    let fast = [("sustain", 1.), ("decay", 0.125)];
    let slow = [("sustain", 1.), ("decay", 0.75)];
    let reference = factory_variants(adsr, [&fast, &fast]);
    let varied = factory_variants(adsr, [&fast, &slow]);
    for (a, b) in reference.iter().zip(varied) {
        assert!(a.contains("db OP_UNIT\n    db OP_SINK\n"));
        assert_eq!(a, &b);
    }
}

// SPEC.md §5 – Projektets nodtyper, §7 – Återanvändning av DSP-kod
#[test]
fn readable_aliases_follow_routines_without_affecting_sharing() {
    let a = "label \"Osc\"; nin n; audioout l,r; l=n; r=n;";
    let b = "label \"osc!\"; audioin x,y; audioout l,r; l=x; r=y;";
    let asm = compile(&song(false), [a, b]).source;
    for name in ["OP_OSC", "OP_OSC_2"] {
        assert!(asm.contains(&format!("%define {name} OP_NODE_")));
        assert!(asm.contains(&format!("db {name}\n")));
    }

    let shared = export::compile(&song(false), |id, keep| {
        let mut graph = Graph::default();
        graph.add_named(a, ["Active", "Other"][id])?;
        Patch::compile_song_graph(graph, 48000, &[], keep)
    })
    .unwrap()
    .source;
    assert_eq!(shared.matches("%define OP_NODE_").count(), 1);
    assert!(shared.contains("%define NUM_PATCHES 1\n"));
    assert!(shared.contains("db OP_ACTIVE_2\n"));
}

// SPEC.md §7 – NASM-data för en låt, §2 – Två patternpooler vid export
#[test]
fn referenced_instruments_alone_decide_velocity_storage() {
    let p = song(false);
    let fx = "vin v; audioout l,r; l=v; r=v;";
    let plain = ["nin n; audioout l,r; l=n/120.0; r=l;", fx];
    let asm = compile(&p, plain).source;
    assert_eq!(asm, compile(&p, plain).source);
    assert!(asm.contains("%define USE_VELOCITY "));
    assert!(asm.contains("note_pattern_pool:"));
    assert!(!asm.contains("full_pattern_pool:"));
    assert!(!asm.contains("delayed_lanes:"));
    let with_velocity = compile(&p, ["vin v; audioout l,r; l=v; r=v;", fx]).source;
    assert!(!with_velocity.contains("note_pattern_pool:"));
    assert!(with_velocity.contains("full_pattern_pool:"));
}

// SPEC.md §7 – Återanvändning av DSP-kod
#[test]
fn same_code_different_initial_state() {
    let asm = compile(
        &song(false),
        [
            "float x=0.25; audioout l,r; x=x*0.5; l=x; r=x;",
            "float y=0.75; audioout l,r; y=y*0.5; l=y; r=y;",
        ],
    )
    .source;
    assert!(asm.contains("%define NUM_PATCHES 1\n"));
    assert_eq!(asm.matches("patch_0 - patches_data").count(), 5);
    assert!(!asm.contains("patch_metadata"));
    assert!(asm.contains("0x3e800000"));
    assert!(asm.contains("0x3f400000"));
    assert_eq!(asm.matches("%define OP_NODE_").count(), 1);
}

// SPEC.md §7 – Återanvändning av DSP-kod
#[test]
fn same_shape_across_patches_shares_code_with_varying_constants() {
    let asm = compile(
        &song(false),
        [
            "float x; audioout l,r; x=x*0.99+random(); l=x; r=x;",
            "float y; audioout l,r; y=y*0.75+random(); l=y; r=y; // renamed",
        ],
    )
    .source;
    assert_eq!(asm.matches("%define OP_NODE_").count(), 1);
    assert_eq!(asm.matches("node_0:").count(), 1);
    assert!(asm.contains("%define NUM_PATCHES 2\n"));
}

// SPEC.md §7 – Återanvändning av DSP-kod
#[test]
fn single_use_product_chain_keeps_three_edges_on_the_x87_stack() {
    let asm = export::compile(&song(false), |id, keep| {
        if id != 0 {
            return patch("audioin a,b; audioout l,r; l=a; r=b;", keep);
        }
        let mut graph = Graph::default();
        let pitch = graph.add("nin n; out y; y=n*0.125;")?;
        let level = graph.add("vin v; out y; y=v+0.25;")?;
        let mul = graph.add("in a; in b; out y; y=a*b;")?;
        let sink = graph.add("in x; audioout l,r; l=x; r=0;")?;
        graph.connect(pitch, "y", mul, "a")?;
        graph.connect(level, "y", mul, "b")?;
        graph.connect(mul, "y", sink, "x")?;
        Patch::compile_song_graph(graph, 48000, &[], keep)
    })
    .unwrap()
    .source;
    assert!(asm.contains("; stack links: 3\n"));
}
// Return the raw bytes of the requested section in a Win32 COFF object.
fn section<'a>(object: &'a [u8], name: &[u8]) -> &'a [u8] {
    assert_eq!(&object[..2], &0x14cu16.to_le_bytes());
    let count = u16::from_le_bytes(object[2..4].try_into().unwrap()) as usize;
    let headers = &object[20..20 + 40 * count];
    let header = headers
        .as_chunks::<40>()
        .0
        .iter()
        .find(|h| h.starts_with(name))
        .unwrap();
    let len = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
    let start = u32::from_le_bytes(header[20..24].try_into().unwrap()) as usize;
    &object[start..start + len]
}

// SPEC.md §7 – NASM-data för en låt, Gemensam patchström och sektioner
#[test]
fn nasm_resolves_shared_offsets_destinations_and_delayed_edges() {
    // Long DSP bodies compile to one node opcode and END per patch,
    // so both references fit into one byte.
    let inst = format!(
        "nin n; audioout l,r; float x=0.25; x+=n; {} r=l+random()*0.0;",
        "l+=x*0.001;".repeat(48)
    );
    let fx = format!(
        "audioin a,b; audioout l,r; {} r=b+random();",
        "l+=a*0.01;".repeat(48)
    );
    let sources = [inst.as_str(), fx.as_str()];
    // The muted draw in the instrument affects the audible FX draw.
    let patches = sources.map(|s| patch(s, true).unwrap());
    assert!(patches.iter().all(|p| p.bytes().len() > 255));
    for feedback in [false, true] {
        let mut src = compile(&song(feedback), sources).source;
        // Ask NASM to measure the labels instead of inferring offsets from
        // textual directives or looking for END bytes inside operands.
        src.push_str(
            "\nsection .verify\n\
            dd sequences - sections, note_pattern_pool - sections\n\
            dd voice_bases - sections\n\
            dd patches_data - sections, patches_end - sections\n",
        );
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("song.asm"), src).unwrap();
        let result = Command::new("nasm")
            .current_dir(dir.path())
            .args(["-Werror", "-f", "win32", "song.asm", "-o", "song.obj"])
            .output();
        let result = match result {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                eprintln!("NASM unavailable, skipping Win32 assembly");
                return;
            }
            other => other.unwrap(),
        };
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let object = fs::read(dir.path().join("song.obj")).unwrap();
        let data = section(&object, b".data");
        let offsets = section(&object, b".verify")
            .as_chunks::<4>()
            .0
            .iter()
            .map(|a| u32::from_le_bytes(*a) as usize)
            .collect::<Vec<_>>();
        let &[seq, notes, bases, code, end] = offsets.as_slice() else {
            panic!("missing offsets");
        };
        assert_eq!(&data[seq..notes], &[0, 0]);
        assert_eq!(&data[notes..bases], &[58]);
        assert_eq!(end - code, 4);
        assert_eq!(data[code + 1], 0);
        assert_eq!(data[code + 3], 0);
        assert_ne!(data[code], data[code + 2]);
        assert_ne!(data[code], 0);
        assert_ne!(data[code + 2], 0);
        // In the cycle, lane 2 sends to lane 1 one sample later. Without
        // feedback, lane 2 precedes lane 1 and lane 1 feeds Master.
        let destinations = if feedback { [1, 0, 1, 0] } else { [0, 1, 1, 2] };
        assert_eq!(seq, 5 * 2 + usize::from(feedback));
        if feedback {
            assert_eq!(data[seq - 1], 1);
        }
        for i in 0..5 {
            let entry = i * 2;
            let id = usize::from(i >= 2);
            let offset = data[entry];
            assert!(matches!(offset, 0 | 2));
            assert_eq!(offset, data[id * 4]);
            assert_ne!(data[0], data[4]);
            let base: usize = (0..i).map(|j| patches[usize::from(j >= 2)].slots()).sum();
            assert_eq!(data[bases + i] as usize, base);
            if let Some(&dest) = destinations.get(i) {
                assert_eq!(data[entry + 1], dest);
            }
        }
    }
}

// SPEC.md §7 – Återanvändning av DSP-kod, ADSR och röstlivslängd i stackspelaren
#[test]
fn factory_oscillator_and_adsr_feed_mul_on_the_stack() {
    let asm = factory_song(None).source;
    assert!(asm.contains("; stack links: 3\n"));
}

fn factory_song(reference: Option<&mut dyn FnMut([f32; 2])>) -> SongAsm {
    export::compile_with_reference(
        &song(false),
        |id, keep| {
            if id != 0 {
                return patch("audioin a,b; audioout l,r; l=a; r=b;", keep);
            }
            let mut graph = Graph::default();
            let osc = graph.add(include_str!("../src/designer/model/osc.dsp"))?;
            let adsr = graph.add(include_str!("../src/designer/model/adsr.dsp"))?;
            graph.select_active(adsr, true)?;
            let mul = graph.add("in a; in b; out y; y=a*b;")?;
            let sink = graph.add("in x; audioout l,r; l=x; r=0;")?;
            graph.connect(osc, "value", mul, "a")?;
            graph.connect(adsr, "value", mul, "b")?;
            graph.connect(mul, "y", sink, "x")?;
            Patch::compile_song_graph(graph, 48000, &[], keep)
        },
        reference,
    )
    .unwrap()
}

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

// SPEC.md §7 – Återanvändning av DSP-kod, Win32-spelare med x87
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn native_factory_chain_matches_reference() {
    let mut reference = Vec::new();
    let song = factory_song(Some(&mut |frame| reference.push(frame)));
    let actual = win32::render(&song.source);
    assert_eq!(actual.len(), reference.len());
    assert!(reference.iter().any(|frame| frame[0] != 0.0));
    for (got, want) in actual.iter().flatten().zip(reference.iter().flatten()) {
        assert!((got - want).abs() < 0.00001);
    }
}

fn sparse_song(with_note: bool) -> (String, Vec<[f32; 2]>) {
    let mut p = Project::new(48000, 127, 4, 2).unwrap();
    let silent = p.add_patch("Unused");
    let instrument = p.add_patch("Instrument");
    let master = p.add_patch("Autonomous FX");
    p.configure_lane(MASTER, Some(master), None).unwrap();
    for patch in [silent, instrument] {
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let unused = p.add_pattern(Default::default());
    *p.cell_mut(unused, 0, 0).unwrap() = Cell::note(32, 127).unwrap();
    let played = p.add_pattern(Default::default());
    *p.cell_mut(played, 0, 0).unwrap() = Cell::OFF;
    if with_note {
        *p.cell_mut(played, 1, 0).unwrap() = Cell::note(64, 32).unwrap();
        *p.cell_mut(played, 1, 1).unwrap() = Cell::OFF;
    }
    p.append(played).unwrap();
    let mut reference = Vec::new();
    let song = export::compile_with_reference(
        &p,
        |id, keep| {
            let source = match id {
                1 if with_note => "nin n; vin v; audioin a,b; audioout l,r; l=a+n*v; r=b;",
                2 => "audioin a,b; audioout l,r; l=a+0.25; r=random();",
                _ => panic!("instrument without a note in the arrangement"),
            };
            patch(source, keep)
        },
        Some(&mut |frame| reference.push(frame)),
    )
    .unwrap();
    (song.source, reference)
}

// SPEC.md §7 – Storleksoptimering av Win32-exporten
#[test]
fn off_and_unsequenced_notes_need_no_track_or_instrument() {
    for with_note in [false, true] {
        let (asm, reference) = sparse_song(with_note);
        let tracks = usize::from(with_note);
        assert!(asm.contains(&format!("%define NUM_TRACKS {tracks}\n")));
        assert!(asm.contains(&format!("%define NUM_PATCHES {}\n", tracks + 1)));
        assert_eq!(reference[0][0], if with_note { 16.25 } else { 0.25 });
        assert_eq!(reference.last().unwrap()[0], 0.25);
    }
}

// SPEC.md §7 – Storleksoptimering av Win32-exporten, Win32-spelare med x87
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn autonomous_fx_keep_running_without_tracks() {
    for with_note in [false, true] {
        let (asm, reference) = sparse_song(with_note);
        let rendered = win32::render(&asm);
        assert_eq!(rendered.len(), reference.len());
        for (frame, expected) in rendered.iter().zip(reference) {
            assert_eq!(frame.map(f32::to_bits), expected.map(f32::to_bits));
        }
    }
}
