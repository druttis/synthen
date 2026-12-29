//! SPEC.md §53.1 – Instansens arbetsminne, §53.2 – Adressering och säkerhet,
//! §53.3 – Verifiering
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use std::collections::BTreeSet;
use synthen::{
    cell::Cell,
    export::{self, Precision, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

const PAIR: &str = "
    in drive=0.03125;
    in feedback;
    float u=0.25;
    float v=-0.125;
    int ticks=3;
    out a; out b;
    for i in 0..2 {
        u = u*0.5 + drive*0.25;
        v = v*0.25 + feedback*0.125;
        ticks += i;
    }
    a = u + float(ticks)*0.00390625;
    b = v - u*0.25;
";

fn exports() -> [SongAsm; 4] {
    let mut song = Project::new(8, 60, 1, 1).unwrap();
    song.set_voice_management(false);
    for name in ["Left", "Right"] {
        let patch = song.add_patch(name);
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
            let first = graph.add_named(PAIR, "Pair")?;
            let second = graph.add_named(PAIR, "Pair")?;
            let sink = graph.add_named("in x; in y; audioout l,r; l=x; r=y;", "Stereo")?;
            let mut ids = vec![Some("pair".into()), Some("pair".into()), None];
            for node in [first, second] {
                // Both previous outputs must survive the sample boundary.
                graph.connect(node, "a", node, "feedback")?;
                graph.connect(node, "b", node, "feedback")?;
            }
            graph.connect(first, "a", second, "drive")?;
            if id == 0 {
                graph.connect(second, "a", sink, "x")?;
            } else {
                let source = graph.add_named("gtin g,t; out p; p=g*0.125;", "Drive")?;
                ids.push(None);
                graph.connect(source, "p", first, "drive")?;
                graph.connect(first, "b", second, "drive")?;
                graph.connect(second, "b", sink, "y")?;
            }
            Patch::compile_song_graph(graph, song.sample_rate(), &[], keep)?.with_type_ids(&ids)
        },
        Precision::Float32,
    )
    .unwrap()
}

fn pair_body(asm: &str) -> &str {
    let symbol = asm
        .split_once("%define OP_PAIR ")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap();
    let opcode: usize = asm
        .split_once(&format!("%define {symbol} "))
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let label = asm
        .split_once("\nnode_table:\n")
        .unwrap()
        .1
        .lines()
        .nth(opcode)
        .unwrap()
        .trim()
        .strip_prefix("dd ")
        .unwrap();
    asm.split_once(&format!("\n{label}:\n"))
        .unwrap()
        .1
        .split_once("jmp vm_next")
        .unwrap()
        .0
}

#[test]
fn four_instances_share_one_body_with_relative_state_outputs_and_counter() {
    for player in exports() {
        let asm = &player.source;
        assert_eq!(asm.matches("%define OP_PAIR OP_NODE_").count(), 1);
        assert_eq!(asm.matches("db OP_PAIR\n").count(), 4);
        assert!(!asm.contains("\ntail_"));
        let code = pair_body(asm);
        assert_eq!(code.matches("lea edx, [edi+edx*4]").count(), 1, "{code}");
        let stores: BTreeSet<_> = code
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                line.strip_prefix("fstp dword [edx")
                    .or_else(|| line.strip_prefix("fistp dword [edx"))
            })
            .collect();
        // Two floats, one integer, two outputs and a loop counter must
        // occupy distinct words, all addressed from the same base.
        assert_eq!(stores.len(), 6, "{code}");
        assert!(code.contains("cmp dword [edx"), "{code}");
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn relocated_words_keep_initial_values_feedback_and_independent_histories() {
    #[derive(Clone, Copy)]
    struct Pair {
        u: f32,
        v: f32,
        ticks: i32,
        feedback: f32,
    }
    impl Pair {
        fn step(&mut self, drive: f32) -> [f32; 2] {
            for i in 0..2 {
                self.u = self.u * 0.5 + drive * 0.25;
                self.v = self.v * 0.25 + self.feedback * 0.125;
                self.ticks += i;
            }
            let a = self.u + self.ticks as f32 / 256.;
            let b = self.v - self.u * 0.25;
            self.feedback = a + b;
            [a, b]
        }
    }
    for player in exports() {
        let frames = win32::render(&player.source);
        assert_eq!(frames.len(), 8);
        let mut states = [Pair {
            u: 0.25,
            v: -0.125,
            ticks: 3,
            feedback: 0.,
        }; 4];
        for (i, frame) in frames.into_iter().enumerate() {
            let [a, _] = states[0].step(0.03125);
            let [left, _] = states[1].step(a);
            let [a, b] = states[2].step(0.125);
            let [_, right] = states[3].step(a + b);
            assert_eq!(
                frame.map(f32::to_bits),
                [left, right].map(f32::to_bits),
                "sample {i}"
            );
        }
    }
}
