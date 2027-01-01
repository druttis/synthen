//! SPEC.md §109 – Skrivskyddade DSP-variabler
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    stack::Patch,
    vm::{self, Frame, Graph},
};
fn graph() -> Graph {
    let mut g = Graph::default();
    g.add_named(
        "int note; audioout l,r; note=$note; l=$frequency + $rate * SR + note; r=$gate + $velocity + $trigger;",
        "Voice",
    )
    .unwrap();
    g
}
fn check(frames: &[[f32; 2]]) {
    assert!(!frames.is_empty());
    for (i, f) in frames.iter().enumerate() {
        assert!((f[0] - 938.).abs() < 0.001);
        assert_eq!(f[1], if i == 0 { 2.5 } else { 1.5 });
    }
}
#[test]
fn voice_values_in_editor() {
    let render = |patch: &vm::Patch| {
        let mut voice = patch.voice_with_seed(1);
        let frames: [_; 32] = std::array::from_fn(|i| {
            voice
                .process(&mut Frame {
                    note: 58,
                    trigger: i == 0,
                    gate: true,
                    velocity: 0.5,
                    ..Frame::default()
                })
                .audio
        });
        check(&frames);
    };
    // Freeze the buffer's code version before the new program is submitted.
    let patch = vm::with_native_buffer(|| {
        let patch = graph().compile(48000).unwrap();
        render(&patch);
        patch
    });
    #[cfg(all(windows, target_arch = "x86_64"))]
    assert!(vm::native_ready().unwrap() > 0);
    vm::with_native_buffer(|| render(&patch));

    let stack = Patch::compile_graph(graph(), 48000).unwrap();
    let mut voice = stack.voice_with_seed(1);
    let frames: [_; 32] = std::array::from_fn(|i| {
        voice.process(&mut Frame {
            note: 58,
            trigger: i == 0,
            gate: true,
            velocity: 0.5,
            ..Frame::default()
        })
    });
    check(&frames);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn voice_values_in_export() {
    use synthen::{
        cell::Cell,
        export::{self, Precision},
        project::{MASTER, Project, Track},
    };
    let mut song = Project::new(48000, 60, 1, 1).unwrap();
    song.set_voice_management(false);
    let patch = song.add_patch("Choices");
    song.add_track(Track {
        patch,
        destination: MASTER,
        label: Default::default(),
    })
    .unwrap();
    let pattern = song.add_pattern(Default::default());
    *song.cell_mut(pattern, 0, 0).unwrap() = Cell::note(58, 64).unwrap();
    song.append(pattern).unwrap();
    for precision in [Precision::Float32, Precision::Extended] {
        let candidates = export::compile_candidates_with_precision(
            &song,
            |_, keep| Patch::compile_song_graph(graph(), song.sample_rate(), &[], keep),
            precision,
        )
        .unwrap();
        for candidate in candidates {
            check(&win32::render(&candidate.source));
        }
    }
}

#[test]
fn rejects_voice_values_outside_voice() {
    let mut g = graph();
    assert!(g.validate_fx().is_err());
    assert!(g.set_global(0, true).is_err());
}
