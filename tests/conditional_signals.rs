//! SPEC.md §56.1 – Nåbarhet per instans, §56.2 – Delade adressoperander,
//! §56.3 – Stack genom statiska grenar, §56.4 – Verifiering
//! §35.2 – Stackkontrakt, §52.3 – Kod och bindningar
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

fn song(tracks: usize) -> Project {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..tracks {
        let patch = p.add_patch("Signal");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..tracks {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    p
}

fn branches(dynamic: bool) -> SongAsm {
    export::compile_with_precision(
        &song(if dynamic { 1 } else { 2 }),
        |id, keep| {
            let mut graph = Graph::default();
            let source = if dynamic {
                "gtin g,t; in x; in y; in z; audioout l,r; if t { l=x; } else { r=y-z; }"
            } else {
                r#"param mode "Mode" [0,1]; in x; in y; in z; audioout l,r;
                   if mode==0 { l=x; } else { r=y-z; }"#
            };
            let choice = graph.add_named(source, "Choice")?;
            if dynamic || id == 0 {
                let first = graph.add("gtin g,t; out a; a=g*0.25;")?;
                graph.connect(first, "a", choice, "x")?;
            }
            if dynamic || id == 1 {
                let second = graph.add("vin v; out b; b=v*0.5;")?;
                let third = graph.add("gtin g,t; out c; c=g*0.125;")?;
                graph.connect(second, "b", choice, "y")?;
                graph.connect(third, "c", choice, "z")?;
            }
            let controls = [(choice, "mode", id as f32)];
            Patch::compile_song_graph(graph, 8, if dynamic { &[] } else { &controls }, keep)
        },
        Precision::Float32,
    )
    .unwrap()
}

fn choice_links(asm: &str) -> Vec<usize> {
    // Exclude the independent pass-through FX patch.
    let mut links: Vec<usize> = asm
        .split("; stack links: ")
        .skip(1)
        .filter(|chunk| chunk.contains("db OP_CHOICE\n"))
        .map(|chunk| chunk.lines().next().unwrap().parse().unwrap())
        .collect();
    links.sort_unstable();
    links
}

#[test]
fn one_routine_consumes_one_or_two_live_signals_according_to_the_instance() {
    let asm = branches(false).source;
    assert_eq!(asm.matches("%define OP_CHOICE OP_NODE_").count(), 1);
    assert_eq!(asm.matches("db OP_CHOICE\n").count(), 2);
    assert!(!asm.contains("\ntail_"));
    assert_eq!(choice_links(&asm), [1, 2]);
}

#[test]
fn trigger_can_change_the_number_of_inputs_on_every_sample() {
    let asm = branches(true).source;
    assert_eq!(choice_links(&asm), [0]);
    assert!(asm.contains("db OP_CHOICE\n"));
}

fn alternate_inputs() -> SongAsm {
    // Both arms have two different live addresses. The other reader and
    // conditional writes keep these words in memory. Their displacements
    // do not vary in lockstep across the four instances.
    let wires = [("a", "b"), ("b", "c"), ("c", "a"), ("a", "c")];
    export::compile_with_precision(
        &song(wires.len()),
        |id, keep| {
            let mut graph = Graph::default();
            let producer =
                graph.add("gtin g,t; out a; out b; out c; if g { a=0.0625; b=0.125; c=0.25; }")?;
            let select = graph.add_named(
                r#"param side "Side" [0,1]; in x; in y; audioout l,r;
                   if side==0 { l=x; } else { l=y; }"#,
                "Choice",
            )?;
            let monitor = graph.add("in a; in b; in c; audioout l,r; r=a+b+c;")?;
            graph.connect(producer, wires[id].0, select, "x")?;
            graph.connect(producer, wires[id].1, select, "y")?;
            for port in ["a", "b", "c"] {
                graph.connect(producer, port, monitor, port)?;
            }
            Patch::compile_song_graph(graph, 8, &[(select, "side", (id / 2) as f32)], keep)
        },
        Precision::Float32,
    )
    .unwrap()
}

#[test]
fn disjoint_readers_share_one_address_byte_beside_the_selector() {
    let asm = alternate_inputs().source;
    assert_eq!(asm.matches("%define OP_CHOICE OP_NODE_").count(), 1);
    assert_eq!(asm.matches("db OP_CHOICE\n").count(), 4);
    for chunk in asm.split("db OP_CHOICE\n").skip(1) {
        let values = chunk
            .lines()
            .next()
            .unwrap()
            .trim()
            .strip_prefix("db ")
            .unwrap();
        assert_eq!(values.split(", ").count(), 2, "{values}");
    }
}

// SPEC.md §56.3 – Stack genom statiska grenar, §35.5 – Stackbudget och minne
fn feedback() -> SongAsm {
    export::compile_with_precision(
        &song(2),
        |id, keep| {
            let mut graph = Graph::default();
            // This root depends on Choice. Its output therefore still
            // contains the previous sample while the selected arm runs.
            let root = graph.add("in x; out previous; previous=x+0.0625;")?;
            let choice = graph.add_named(
                r#"param mode "Mode" [0,1]; in feedback; out z;
                   if mode==0 { z=feedback; } else { z=feedback*0.5; }"#,
                "Choice",
            )?;
            graph.connect(root, "previous", choice, "feedback")?;
            graph.connect(choice, "z", root, "x")?;
            let monitor = graph.add(if id == 0 {
                "in a; audioout l,r; l=a;"
            } else {
                "in a; audioout l,r; r=a;"
            })?;
            graph.connect(root, "previous", monitor, "a")?;
            Patch::compile_song_graph(graph, 8, &[(choice, "mode", id as f32)], keep)
        },
        Precision::Float32,
    )
    .unwrap()
}

#[test]
fn selected_backward_edges_keep_previous_samples_in_memory() {
    let asm = feedback().source;
    assert_eq!(asm.matches("db OP_CHOICE\n").count(), 2);
    // Both arms read the previous value. The forward edge back to the
    // root may still use the stack, so check the loads in Choice itself.
    let define = |name| {
        asm.split_once(&format!("%define {name} "))
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap()
    };
    let id = define(define("OP_CHOICE")).parse::<usize>().unwrap();
    let label = asm
        .split_once("\nnode_table:\n")
        .unwrap()
        .1
        .lines()
        .nth(id)
        .unwrap()
        .trim()
        .strip_prefix("dd ")
        .unwrap();
    let body = asm
        .split_once(&format!("\n{label}:\n"))
        .unwrap()
        .1
        .split_once("jmp vm_next")
        .unwrap()
        .0;
    assert_eq!(
        body.matches("fld dword [edi").count() + body.matches("fld dword [edx").count(),
        2,
        "{body}"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn stack_order_branch_balance_and_shared_addresses_preserve_stereo_bits() {
    let mut triggered = [[0., 0.375]; 8];
    triggered[0] = [0.25, 0.];
    let mut previous = [0., 0.];
    let history = std::array::from_fn(|_| {
        previous = [previous[0] + 0.0625, previous[1] * 0.5 + 0.0625];
        previous
    });
    for (player, expected) in [
        (branches(false), [[0.25, 0.375]; 8]),
        (branches(true), triggered),
        (alternate_inputs(), [[0.5, 1.75]; 8]),
        (feedback(), history),
    ] {
        let frames = win32::render(&player.source);
        assert_eq!(frames.len(), expected.len());
        for (frame, want) in frames.iter().zip(expected) {
            assert_eq!(frame.map(f32::to_bits), want.map(f32::to_bits));
        }
    }
}

// SPEC.md §56.3 – Stack genom statiska grenar, §35.2 – Stackkontrakt
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn right_operand_keeps_its_order_and_float32_rounding() {
    let players = export::compile_candidates_with_precision(
        &song(2),
        |id, keep| {
            let mut graph = Graph::default();
            // The halfway sum rounds to 1.0 at the producer in Float32.
            let producer = graph.add("gtin g,t; out a; a=g+0.000000059604644775390625;")?;
            let choice = graph.add_named(
                r#"param mode "Mode" [0,1]; in x; audioout l,r;
                   if mode==0 { l=1-x; } else { r=0.25-x; }"#,
                "Choice",
            )?;
            graph.connect(producer, "a", choice, "x")?;
            Patch::compile_song_graph(graph, 8, &[(choice, "mode", id as f32)], keep)
        },
        Precision::Float32,
    )
    .unwrap();
    for player in players {
        assert_eq!(choice_links(&player.source), [1, 1]);
        assert!(player.source.contains("fxch st1"));
        assert_eq!(win32::render(&player.source), [[0., -0.75]; 8]);
    }
}
