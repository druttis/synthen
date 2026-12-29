//! SPEC.md §55.1 – switch, case och default, §55.7 – Verifiering
//! SPEC.md §6 – DSP-språk, §18.7 – Verifiering
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    random::Random,
    stack::Patch,
    vm::{self, Frame, Graph},
};

const SOURCE: &str = "
    audioout l,r;
    int step;
    float y;
    switch int(random() * 3.0) {
        case -1 {
            y = random() * 0.5;
            switch step {
                case 2 { y += 0.125; }
                case 9 { y -= 0.125; }
            }
        }
        case 1 { y = random() * 0.25; }
        case 0 { y = 0.5; }
        default { y = -0.5; }
    }
    step += 1;
    l = y;
    r = random();
";

// The right channel exposes every extra selector evaluation or draw in
// an unselected block. Seed 1 also hits -1 at steps 2, 9 and 12.
fn reference() -> [[f32; 2]; 32] {
    let mut rng = Random::new(1);
    std::array::from_fn(|i| {
        let left = match (rng.sample() * 3.) as i32 {
            -1 => {
                let y = rng.sample() * 0.5;
                match i {
                    2 => y + 0.125,
                    9 => y - 0.125,
                    _ => y,
                }
            }
            1 => rng.sample() * 0.25,
            0 => 0.5,
            _ => -0.5,
        };
        [left, rng.sample()]
    })
}

fn graph() -> Graph {
    let mut graph = Graph::default();
    graph.add(SOURCE).unwrap();
    graph
}

fn check(frames: &[[f32; 2]]) {
    let expected = reference();
    assert_eq!(frames.len(), expected.len());
    for (i, (&actual, want)) in frames.iter().zip(expected).enumerate() {
        assert_eq!(
            actual.map(f32::to_bits),
            want.map(f32::to_bits),
            "frame {i}"
        );
    }
}

#[test]
fn nested_choices_only_consume_the_selected_draws() {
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
fn dynamic_switch_matches_seeded_stereo_in_both_precisions() {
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
