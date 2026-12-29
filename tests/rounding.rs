//! SPEC.md §62.1 – Funktioner, §62.2 – Motorer och export,
//! §62.3 – Import och verifiering
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    stack::Patch,
    vm::{self, Frame, Graph},
};

// Keep the results of floor and int live across the following round. Their
// temporary rounding modes must not change the tie rule, even on a later frame.
const SOURCE: &str = "
    audioout l,r;
    int i; int n; int trunc; float x; float below; float zero;
    x = float(i) - 3.5;
    zero = x - x;
    if i == 8 { x = zero / zero; }
    if i == 9 { x = 1.0 / zero; }
    if i == 10 { x = -1.0 / zero; }
    if i == 11 { x = 2147483648.0; }
    if i == 12 { x = -2147483904.0; }
    if i == 13 { x = 2147483520.0; }
    if i == 14 { x = 2.75; }
    if i == 15 { x = -2.75; }
    below = floor(x);
    trunc = int(x);
    n = round(x);
    if i >= 8 && i <= 13 {
        l = float(n == -2147483648);
        r = float(n == 2147483520);
    } else {
        l = float(n);
        r = ceil(x) + 10.0 * below + 100.0 * float(trunc);
        if 1.0 / ceil(x) < 0 && ceil(x) == 0 { r += 0.5; }
    }
    i += 1;
";

fn graph() -> Graph {
    let mut graph = Graph::default();
    graph.add(SOURCE).unwrap();
    graph
}

fn check(frames: &[[f32; 2]]) {
    let expected: [[f32; 2]; 16] = [
        [-4., -343.],
        [-2., -232.],
        [-2., -121.],
        [0., -9.5],
        [0., 1.],
        [2., 112.],
        [2., 223.],
        [4., 334.],
        [1., 0.],
        [1., 0.],
        [1., 0.],
        [1., 0.],
        [1., 0.],
        [0., 1.],
        [3., 223.],
        [-3., -232.],
    ];
    assert_eq!(frames.len(), expected.len());
    for (i, (actual, want)) in frames.iter().zip(expected).enumerate() {
        assert_eq!(*actual, want, "frame {i}");
    }
}

#[test]
fn rounding_ties_bounds_and_invalid_values_match_in_vm_jit_and_stack() {
    let render = |patch: &vm::Patch| {
        let mut voice = patch.voice_with_seed(1);
        let frames: [_; 16] = std::array::from_fn(|_| voice.process(&mut Frame::default()).audio);
        check(&frames);
    };
    let patch = vm::with_native_buffer(|| {
        let patch = graph().compile(48000).unwrap();
        render(&patch);
        patch
    });
    #[cfg(all(windows, target_arch = "x86_64"))]
    assert!(vm::native_ready().unwrap() > 0);
    vm::with_native_buffer(|| render(&patch));

    let stack = Patch::compile_graph(graph(), 48000).unwrap();
    let mut voice = stack.voice();
    let frames: [_; 16] = std::array::from_fn(|_| voice.process(&mut Frame::default()));
    check(&frames);
}

#[test]
fn constant_folding_preserves_exact_integer_arguments_and_result_types() {
    let source = "audioout l,r;
        l=float(round(16777217)-16777216)+ceil(-2.25);
        r=float(round(2.5)+round(-3.5))+ceil(2.25);";
    let patch = Patch::compile(&[source], 48000).unwrap();
    let folded = Patch::compile(&["audioout l,r; l=-1.0; r=1.0;"], 48000).unwrap();
    assert_eq!(patch.bytes(), folded.bytes());
    assert_eq!(patch.voice().process(&mut Frame::default()), [-1., 1.]);
    assert!(synthen::dsp::compile("int n; n=round(2.5);").is_ok());
    assert!(synthen::dsp::compile("int n; n=ceil(2.5);").is_err());
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn x87_restores_nearest_after_ceiling_floor_and_truncation() {
    use synthen::{
        cell::Cell,
        export::{self, Precision},
        project::{MASTER, Project, Track},
    };
    let mut song = Project::new(16, 60, 1, 1).unwrap();
    song.set_voice_management(false);
    let patch = song.add_patch("Rounding");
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
    // No floor() in this project. A ceiling alone must bring in its helper.
    // The first round feeds a direct store, the second is an integer operand.
    let players = export::compile_stack_ir(
        &song,
        |_, keep| {
            let mut g = Graph::default();
            g.add(
                "audioout l,r; float x; int n;
                   x+=0.5; l=ceil(x); n=round(x); r=float(n+round(-x+1.0));",
            )?;
            Patch::compile_song_graph(g, song.sample_rate(), &[], keep)
        },
        |_| false,
        false,
    )
    .unwrap();
    let asm = &players[0].source;
    assert!(asm.contains("%define USE_FLOOR 1"));
    assert!(asm.contains("    fistp dword [ebx]\n    fild dword [ebx]"));
    for (i, frame) in win32::render(asm).iter().enumerate() {
        let x = (i + 1) as f32 * 0.5;
        assert_eq!(
            *frame,
            [x.ceil(), x.round_ties_even() + (1.0 - x).round_ties_even()]
        );
    }
    let array = export::compile_stack_ir(
        &song,
        |_, keep| {
            let mut g = Graph::default();
            g.add(
                "audioout l,r; int i=-1; int buf[2]; float x;
                   x=float(i)+1.5; buf[i]=round(x);
                   l=float(buf[0]); r=float(buf[1]); i+=1;",
            )?;
            Patch::compile_song_graph(g, song.sample_rate(), &[], keep)
        },
        |_| false,
        false,
    )
    .unwrap();
    let asm = &array[0].source;
    assert!(asm.contains("    fist dword ["));
    for (i, frame) in win32::render(asm).iter().enumerate() {
        assert_eq!(
            *frame,
            [if i >= 1 { 2. } else { 0. }, if i >= 2 { 2. } else { 0. }]
        );
    }
}
