//! SPEC.md §37.4 – Signalingångar med konstant standardvärde
//! SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;
use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

fn graph(wires: usize, dynamic: bool) -> Graph {
    let mut g = Graph::default();
    let src = if dynamic {
        ["vin v; out y; y=v;", "vin v; out y; y=-v;"]
    } else {
        ["out y; y=0.5;", "out y; y=-0.5;"]
    };
    let sink = g
        .add(r#"in x "Offset" = -0.25; in one=1; in zero; audioout l,r; l=x+zero; r=one;"#)
        .unwrap();
    for source in &src[..wires] {
        let id = g.add(source).unwrap();
        g.connect(id, "y", sink, "x").unwrap();
    }
    g
}

#[test]
fn signal_defaults_follow_connections_in_live_and_frozen_graphs() {
    for dynamic in [true, false] {
        for (wires, left) in [(0, -0.25), (1, 0.5), (2, 0.)] {
            let frame = Frame {
                velocity: 0.5,
                ..Frame::default()
            };
            let expected = [left, 1.];
            let mut voice = graph(wires, dynamic).compile(48000).unwrap().voice();
            assert!(voice.set_input(0, "x", 0.125).is_err());
            assert_eq!(voice.process(&mut frame.clone()).audio, expected);
            for mut patch in [
                Patch::compile_graph(graph(wires, dynamic), 48000).unwrap(),
                Patch::compile_fixed_graph(graph(wires, dynamic), 48000, &[]).unwrap(),
                Patch::compile_song_graph(graph(wires, dynamic), 48000, &[], true).unwrap(),
            ] {
                assert!(patch.set_default(0, "x", 0.125).is_err());
                if wires == 0 {
                    assert_eq!(patch.slots(), 0);
                }
                let mut player = patch.voice();
                assert!(player.set_input("x", 0.125).is_err());
                assert_eq!(player.process(&mut frame.clone()), expected);
            }
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn signal_defaults_match_in_both_export_precisions() {
    use synthen::{
        cell::Cell,
        export::{self, Precision},
        project::{MASTER, Project, Track},
    };
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Inputs");
    p.add_track(Track {
        patch,
        label: Default::default(),
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 64).unwrap();
    p.append(pattern).unwrap();
    for precision in [Precision::Float32, Precision::Extended] {
        for (wires, left) in [(0, -0.25f32), (1, 0.5), (2, 0.)] {
            let song = export::compile_with_precision(
                &p,
                |_, keep| Patch::compile_song_graph(graph(wires, true), 8, &[], keep),
                precision,
            )
            .unwrap();
            let frames = win32::render(&song.source);
            assert_eq!(frames.len(), 8);
            for frame in frames {
                assert_eq!(frame.map(f32::to_bits), [left, 1.].map(f32::to_bits));
            }
        }
    }
}
