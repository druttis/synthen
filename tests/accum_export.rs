use synthen::{
    cell::Cell,
    export,
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::{Frame, Graph},
};

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

// SPEC.md §34.1 – Projektminne per sample, §34.4 – Verifiering
#[test]
fn standalone_stack_resets_once_before_each_stereo_frame() {
    let mut g = Graph::default();
    g.add_project(
        "accum float send; global float total;",
        "audioout l,r; total+=0.25; send+=total; l=send; send+=0.5; r=send;",
    )
    .unwrap();
    let patch = Patch::compile_graph(g, 48000).unwrap();
    let mut voice = patch.voice();
    for pair in [[0.25f32, 0.75], [0.5, 1.0], [0.75, 1.25]] {
        let frame = voice.process(&mut Frame::default());
        assert_eq!(frame.map(f32::to_bits), pair.map(f32::to_bits));
    }
}

// SPEC.md §34.1 – Projektminne per sample, §34.4 – Verifiering
fn song() -> Project {
    let mut p = Project::new(2, 60, 1, 2).unwrap();
    p.set_project_code(
        "global float clock; accum float send; global float before; accum float middle;
         fn contribute(x) { send+=x; return send; }
         fn pre_sample() { clock+=0.125; before=send; send=0.0625; }"
            .into(),
    )
    .unwrap();
    for name in ["First", "Second"] {
        let patch = p.add_patch(name);
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let fx = p.add_patch("FX");
    p.configure_lane(MASTER, Some(fx), None).unwrap();
    let id = p.add_pattern(Default::default());
    for track in 0..2 {
        for row in 0..2 {
            *p.cell_mut(id, track, row).unwrap() = Cell::note(49, 128).unwrap();
        }
    }
    p.append(id).unwrap();
    p
}

fn build(p: &Project, id: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    let source = [
        "gtin gate,t; if(t&&gate){send+=0.25;} if(gate==0){send+=0.125;}",
        "gtin gate,t; float unused; if(t&&gate){middle=send; unused=contribute(0.5);}",
        "audioout l,r; l=send; r=clock+before+middle;",
    ][id];
    g.add_project(p.project_code(), source)?;
    Patch::compile_song_graph(g, p.sample_rate(), &[], keep)
}

// SPEC.md §36.4 – Automatisk pre_sample i projektkod, §34.4 – Verifiering, §3 – Voice management
// On retrigger, the first track's released voice adds 1/8 before the
// second track reads the subtotal. No voice contributes between triggers.
fn assert_frames(actual: &[[f32; 2]]) {
    let expected = [
        [0.8125f32, 0.4375],
        [0.0625, 0.25],
        [0.9375, 0.8125],
        [0.0625, 0.5],
    ];
    assert_eq!(actual.len(), expected.len());
    for (got, want) in actual.iter().zip(expected) {
        assert_eq!(got.map(f32::to_bits), want.map(f32::to_bits));
    }
}

// SPEC.md §34.4 – Verifiering
#[test]
fn stack_shares_one_accumulator_bank_across_the_song() {
    let p = song();
    let mut frames = Vec::new();
    export::compile_with_reference(
        &p,
        |id, keep| build(&p, id, keep),
        Some(&mut |f| frames.push(f)),
    )
    .unwrap();
    assert_frames(&frames);
}

// SPEC.md §34.3 – Eliminering vid export, §34.4 – Verifiering
#[test]
fn unused_accumulator_before_live_project_slots_costs_no_code_or_storage() {
    let mut p = song();
    let compile = |p: &Project| {
        export::compile(p, |id, keep| build(p, id, keep))
            .unwrap()
            .source
    };
    let normal = compile(&p);
    p.set_project_code(format!("accum float unusedSend; {}", p.project_code()))
        .unwrap();
    let unused = compile(&p);
    assert_eq!(normal, unused);

    #[cfg(windows)]
    if let Some(linker) = std::env::var_os("SYNTHEN_TEST_CRINKLER") {
        let tools = synthen::packing::Tools::detect(Some(std::path::Path::new(&linker))).unwrap();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let dir = tempfile::tempdir().unwrap();
        let size = |asm: &str| tools.build(dir.path(), asm, &cancel).unwrap().len();
        let sizes = (size(&normal), size(&unused));
        eprintln!("Crinkler bytes (baseline, unused accumulator): {sizes:?}");
        assert_eq!(sizes.0, sizes.1);
    }
}

// SPEC.md §34.4 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn x87_resets_before_pre_sample_and_preserves_interleaved_persistent_words() {
    let p = song();
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let candidates = export::compile_candidates_with_precision(
            &p,
            |id, keep| build(&p, id, keep),
            precision,
        )
        .unwrap();
        for candidate in candidates {
            assert_frames(&win32::render(&candidate.source));
        }
    }
}

// SPEC.md §36.1 – Beslut om Global, §36.4 – Automatisk pre_sample i projektkod
// SPEC.md §17.3 – Sidoeffekter
#[test]
fn silent_track_clocks_run_after_one_hook_and_its_discarded_draw() {
    let mut p = song();
    p.set_project_code(
        "global float tick; accum float send;
        fn pre_sample() { tick+=1; send=tick; return random(); }"
            .into(),
    )
    .unwrap();
    let pattern = p.sequence()[0];
    for track in 0..2 {
        for row in 0..2 {
            *p.cell_mut(pattern, track, row).unwrap() = Cell::default();
        }
    }
    let mut frames = Vec::new();
    export::compile_scoped_with_reference(
        &p,
        |id, keep| {
            let mut g = Graph::default();
            let source = [
                "send=send*2;",
                "send+=4;",
                "audioout l,r; l=send; r=random();",
            ][id];
            let node = g.add_project(p.project_code(), source)?;
            if id < 2 {
                g.set_global(node, true)?;
            }
            Patch::compile_song_graph(g, p.sample_rate(), &[], keep)
        },
        |id| id < 2,
        Some(&mut |f| frames.push(f)),
    )
    .unwrap();
    let mut rng = synthen::random::Random::new(1);
    let expected = [6., 8., 10., 12.].map(|send| {
        rng.sample();
        [send, rng.sample()]
    });
    assert_eq!(frames, expected);
}
