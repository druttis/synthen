//! SPEC.md §54.4 – Gemensamt stackkontrakt, §35.2 – Stackkontrakt,
//! §52.3 – Kod och bindningar
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    cell::Cell,
    export::{self, Precision},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

fn song() -> Project {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for label in ["A", "B"] {
        let patch = p.add_patch(label);
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..2 {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, 64).unwrap();
    }
    p.append(pattern).unwrap();
    p
}

fn chain(wired: bool, keep: bool) -> Result<Patch, String> {
    let mut graph = Graph::default();
    let osc = graph.add_named("gtin g,t; out z; z=g*0.5;", "Osc")?;
    let mul = graph.add_named("in x; in y=0.25; out z; z=x*y;", "Product")?;
    let post = graph.add_named("in x; out z; z=-x;", "Post")?;
    let left = graph.add_named("in x; audioout l,r; l=x;", "Left")?;
    graph.connect(osc, "z", mul, "x")?;
    if wired {
        let env = graph.add_named("vin v; out z; z=v;", "Env")?;
        graph.connect(env, "z", mul, "y")?;
    }
    graph.connect(mul, "z", post, "x")?;
    graph.connect(post, "z", left, "x")?;
    // Independent chain in the same patch.
    let other = graph.add_named("gtin g,t; out z; z=g*0.125;", "Other")?;
    let right = graph.add_named("in x; audioout l,r; r=x;", "Right")?;
    graph.connect(other, "z", right, "x")?;
    Patch::compile_song_graph(graph, 8, &[], keep)
}

#[test]
fn two_producers_multiply_and_continue_without_signal_addresses() {
    for precision in [Precision::Float32, Precision::Extended] {
        let orders = export::compile_opcode_orders(
            &song(),
            |_, keep| chain(true, keep),
            precision,
            |_| false,
        )
        .unwrap();
        for (variants, _) in orders {
            for player in variants {
                assert!(player.source.contains("%define VOICE_WORDS 0\n"));
                assert!(player.source.contains("; stack links: 5\n"));
            }
        }
    }
}

#[test]
fn one_conflicting_port_keeps_the_other_four_links_in_each_patch() {
    for player in export::compile_candidates_with_precision(
        &song(),
        |id, keep| chain(id == 0, keep),
        Precision::Float32,
    )
    .unwrap()
    {
        let asm = &player.source;
        assert_eq!(asm.matches("%define OP_PRODUCT OP_NODE_").count(), 1);
        assert_eq!(asm.matches("db OP_PRODUCT\n").count(), 2);
        assert_eq!(asm.matches("; stack links: 4\n").count(), 2);
        // Only the envelope and the other patch's default need storage.
        assert!(asm.contains("%define VOICE_WORDS 2\n"));
        assert!(!asm.contains("\ntail_"));
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn mixed_stack_and_memory_arguments_preserve_both_channels() {
    for precision in [Precision::Float32, Precision::Extended] {
        for conflict in [false, true] {
            let player = export::compile_with_precision(
                &song(),
                |id, keep| chain(!conflict || id == 0, keep),
                precision,
            )
            .unwrap();
            let left = if conflict { -0.375 } else { -0.5 };
            assert_eq!(win32::render(&player.source), [[left, 0.25]; 8]);
        }
    }
}
