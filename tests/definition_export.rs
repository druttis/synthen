//! SPEC.md §52.2 – Gemensam specialisering, §52.3 – Kod och bindningar,
//! §52.4 – Verifiering
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    cell::Cell,
    export::{self, Precision, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

const UNIT: &str = r#"
    param mode "Mode" ["Positive", "Unused", "Negative"];
    nparam gain "Gain" [0,1];
    in drive=0.125;
    float state;
    float discarded;
    out a; out b;
    state += drive * gain;
    if mode == 0 {
        a = state + random()*0.125;
        b = 0;
    } else {
        if mode == 2 {
            discarded = random();
            a = 0;
            b = state - random()*0.125;
        } else {
            a = random();
            b = random();
        }
    }
"#;

fn exports() -> [SongAsm; 4] {
    let mut song = Project::new(8, 60, 1, 1).unwrap();
    song.set_voice_management(false);
    for label in ["Left", "Right"] {
        let patch = song.add_patch(label);
        song.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = song.add_pattern(Default::default());
    for track in 0..2 {
        *song.cell_mut(pattern, track, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    song.append(pattern).unwrap();
    export::compile_candidates_with_precision(
        &song,
        |id, keep| {
            let mut graph = Graph::default();
            let unit = graph.add_named(UNIT, "Stepper")?;
            let sink = graph.add_named("in x; in y; audioout l,r; l=x; r=y;", "Stereo")?;
            let (mode, gain) = if id == 0 {
                graph.connect(unit, "a", sink, "x")?;
                (0., 0.5)
            } else {
                let source =
                    graph.add_named("gtin g,t; out p; out q; p=g*0.25; q=g*0.125;", "Drive")?;
                graph.connect(source, "p", unit, "drive")?;
                graph.connect(source, "q", unit, "drive")?;
                graph.connect(unit, "b", sink, "y")?;
                (2., 0.25)
            };
            Patch::compile_song_graph(
                graph,
                song.sample_rate(),
                &[(unit, "mode", mode), (unit, "gain", gain)],
                keep,
            )
        },
        Precision::Float32,
    )
    .unwrap()
}

#[test]
fn varying_ports_and_choices_share_the_body_across_patch_boundaries() {
    for song in exports() {
        let asm = &song.source;
        assert_eq!(asm.matches("%define OP_STEPPER OP_NODE_").count(), 1);
        assert_eq!(asm.matches("db OP_STEPPER\n").count(), 2);
        assert!(!asm.lines().any(|line| line.starts_with("tail_")));
        // An optional inlining pass must not undo the one-body guarantee.
        assert!(song.direct_plain().is_none() && song.direct().is_none());
        // Both reachable branches, including the discarded draw, exactly
        // once. The middle choice would contribute two additional calls.
        assert_eq!(asm.matches("call random_float").count(), 3);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_body_preserves_stereo_state_sums_and_random_order() {
    for song in exports() {
        let frames = win32::render(&song.source);
        assert_eq!(frames.len(), 8);
        let mut rng = synthen::random::Random::new(1);
        let mut left = 0.;
        let mut right = 0.;
        for (i, frame) in frames.into_iter().enumerate() {
            left += 0.125 * 0.5;
            right += (0.25 + 0.125) * 0.25;
            let a = left + rng.sample() * 0.125;
            let _discarded = rng.sample();
            let b = right - rng.sample() * 0.125;
            assert_eq!(
                frame.map(f32::to_bits),
                [a, b].map(f32::to_bits),
                "sample {i}"
            );
        }
    }
}

// SPEC.md §52.2 – Gemensam specialisering
#[test]
fn one_factor_is_chosen_for_the_entire_definition() {
    let mut song = Project::new(8, 60, 1, 1).unwrap();
    let pattern = song.add_pattern(Default::default());
    for id in 0..2 {
        let patch = song.add_patch("Test");
        song.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
        *song.cell_mut(pattern, id, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    song.append(pattern).unwrap();
    for (factors, signal, mul, operand) in [
        ([0., 0.], false, false, false),
        ([1., 1.], true, false, false),
        ([0.75, 0.75], true, true, false),
        ([0.25, 0.75], true, true, true),
    ] {
        let exports = export::compile_candidates_with_precision(
            &song,
            |id, keep| {
                let mut graph = Graph::default();
                let gain =
                    graph.add_named("gtin g,t; param k; audioout l,r; l=k*g; r=l;", "Factor")?;
                Patch::compile_song_graph(graph, 8, &[(gain, "k", factors[id])], keep)
            },
            Precision::Float32,
        )
        .unwrap();
        for player in exports {
            let symbol = player
                .source
                .split_once("%define OP_FACTOR ")
                .unwrap()
                .1
                .lines()
                .next()
                .unwrap();
            let id: usize = player
                .source
                .split_once(&format!("%define {symbol} "))
                .unwrap()
                .1
                .lines()
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let label = player
                .source
                .split_once("\nnode_table:\n")
                .unwrap()
                .1
                .lines()
                .nth(id)
                .unwrap()
                .trim()
                .strip_prefix("dd ")
                .unwrap();
            let code = player
                .source
                .split_once(&format!("\n{label}:\n"))
                .unwrap()
                .1
                .split_once("jmp vm_next")
                .unwrap()
                .0;
            assert_eq!(code.contains("[frame_gate]"), signal, "{factors:?} {code}");
            assert_eq!(code.contains("fmul"), mul, "{factors:?} {code}");
            assert_eq!(
                code.contains("syn_normalized"),
                operand,
                "{factors:?} {code}"
            );
            assert!(!player.source.contains("\ntail_"));
        }
    }
}
