//! SPEC.md §107 – Gemensam normalisering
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
        "uparam x default 128; nparam y default -64; audioout l,r; l=x; r=y;",
        "Limits",
    )
    .unwrap();
    g
}
fn check(frames: &[[f32; 2]]) {
    assert!(!frames.is_empty());
    for f in frames {
        assert_eq!(*f, [1., -1.]);
    }
}
#[test]
fn normalized_limits_in_editor() {
    let render = |patch: &vm::Patch| {
        let mut voice = patch.voice_with_seed(1);
        let frames: [_; 32] = std::array::from_fn(|_| voice.process(&mut Frame::default()).audio);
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
    let frames: [_; 32] = std::array::from_fn(|_| voice.process(&mut Frame::default()));
    check(&frames);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn normalized_limits_in_export() {
    use synthen::{
        cell::Cell,
        export::{self, Precision},
        project::{MASTER, Project, Track},
    };
    let mut song = Project::new(32, 60, 1, 1).unwrap();
    song.set_voice_management(false);
    let patch = song.add_patch("Choices");
    song.add_track(Track {
        patch,
        destination: MASTER,
        label: Default::default(),
    })
    .unwrap();
    let pattern = song.add_pattern(Default::default());
    *song.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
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
