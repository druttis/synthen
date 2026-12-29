//! SPEC.md §58.1 – Anrop och kontrakt, §58.2 – Stackplanering och routing,
//! §58.3 – Säker sänkning, §58.4 – Export och verifiering
//! §35.5 – Stackbudget och minne, §52.3 – Kod och bindningar,
//! §54.2 – Relativ hopptabell
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    cell::Cell,
    export::{self, OpcodeOrder, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

fn song(tracks: usize) -> Project {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..tracks {
        let patch = p.add_patch("Instrument");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..tracks {
        let velocity = if i == 1 { 64 } else { 128 };
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, velocity).unwrap();
    }
    p.append(pattern).unwrap();
    p
}

fn difference(id: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    // Both producers precede the consumer in execution order. Exchange
    // their input bindings without changing the order of the producers.
    let a = if id == 3 {
        g.add_named(
            "gtin g,t; out z; if t { z=0.5; } else { z=0.125; }",
            "Conditional",
        )?
    } else {
        g.add_named("gtin g,t; out z; z=g*0.75;", "Level")?
    };
    let b = if id == 2 {
        a
    } else {
        g.add_named("vin v; out z; z=v*0.25;", "Velocity")?
    };
    let sink = g.add_named("in x; in y; audioout l,r; l=x-y;", "Difference")?;
    let (x, y) = if id == 1 { (b, a) } else { (a, b) };
    g.connect(x, "z", sink, "x")?;
    g.connect(y, "z", sink, "y")?;
    Patch::compile_song_graph(g, 8, &[], keep)
}

fn links(asm: &str) -> Vec<usize> {
    asm.split("; stack links: ")
        .skip(1)
        .filter(|chunk| chunk.contains("db OP_DIFFERENCE\n"))
        .map(|chunk| chunk.lines().next().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn two_sources_need_no_signal_addresses_in_any_opcode_order() {
    let songs = export::compile_stack_ir(&song(1), difference, |_| false, true).unwrap();
    assert_eq!(songs.len(), OpcodeOrder::ALL.len());
    for (player, order) in songs.into_iter().zip(OpcodeOrder::ALL) {
        let asm = &player.source;
        assert!(asm.contains("; stack-ir: active"));
        assert!(asm.contains("%define VOICE_WORDS 0\n"));
        assert_eq!(links(asm), [2]);
        assert!(
            player
                .interpreter_variants(order)
                .iter()
                .any(|(name, variant)| {
                    *name == "relative" && variant.source.contains("dw node_end - node_table")
                })
        );
    }
}

#[test]
fn shared_subtraction_keeps_stack_inputs_despite_mixed_producers() {
    let songs = export::compile_stack_ir(&song(4), difference, |_| false, false).unwrap();
    assert_eq!(songs.len(), 1);
    let asm = &songs[0].source;
    assert!(asm.contains("; stack-ir: active"));
    assert_eq!(asm.matches("%define OP_DIFFERENCE OP_NODE_").count(), 1);
    assert_eq!(asm.matches("db OP_DIFFERENCE\n").count(), 4);
    assert!(!asm.contains("\ntail_"));
    let counts = links(asm);
    assert_eq!(counts.len(), 4);
    assert_eq!(&counts[..2], &[2, 2]);
    assert_eq!(counts[2], 1);
}

#[cfg(windows)]
fn protected() -> SongAsm {
    let mut p = song(1);
    p.set_voice_management(true);
    export::compile_stack_ir(
        &p,
        |_, keep| {
            let mut g = Graph::default();
            let clock = g.add("float n; out tick; n+=0.125; tick=n;")?;
            g.set_global(clock, true)?;
            let first = g.add("in old; out z; z=old+0.125;")?;
            let second = g.add("in now; out z; z=now*0.5;")?;
            g.connect(first, "z", second, "now")?;
            g.connect(second, "z", first, "old")?;
            let sink =
                g.add("in x; in y; gtin g,t; aout active; audioout l,r; active=g; l=x; r=y;")?;
            g.connect(first, "z", sink, "x")?;
            g.connect(clock, "tick", sink, "y")?;
            Patch::compile_song_graph(g, 8, &[], keep)
        },
        |_| true,
        false,
    )
    .unwrap()
    .remove(0)
}

fn crowded() -> SongAsm {
    export::compile_stack_ir(
        &song(1),
        |_, keep| {
            let mut g = Graph::default();
            // Nine distinct live results before the first consumer.
            let mut sources = Vec::new();
            for i in 1..=9 {
                sources.push(g.add(&format!("vin v; out z; z=v*{i}.0/64.0;"))?);
            }
            for src in sources {
                let sink = g.add("in x; audioout l,r; r=x;")?;
                g.connect(src, "z", sink, "x")?;
            }
            Patch::compile_song_graph(g, 8, &[], keep)
        },
        |_| false,
        false,
    )
    .unwrap()
    .remove(0)
}

#[test]
fn nine_simultaneous_signals_need_memory_or_a_safe_fallback() {
    let asm = crowded().source;
    assert!(asm.contains("; stack-ir: active") || asm.contains("; stack-ir: fallback"));
    assert!(!asm.contains("%define VOICE_WORDS 0\n"));
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn routed_subtraction_and_persistent_words_match_stereo_bit_for_bit() {
    let check = |asm: &str, expected: [[f32; 2]; 8]| {
        let frames = win32::render(asm);
        assert_eq!(frames.len(), expected.len());
        for (frame, want) in frames.iter().zip(expected) {
            assert_eq!(frame.map(f32::to_bits), want.map(f32::to_bits));
        }
    };
    // (0.75 - 0.25) + (0.125 - 0.75) + (0.75 - 0.75) + (triggered - 0.25).
    let mut expected = [[-0.25, 0.]; 8];
    expected[0][0] = 0.125;
    let songs = export::compile_stack_ir(&song(4), difference, |_| false, true).unwrap();
    for (player, order) in songs.into_iter().zip(OpcodeOrder::ALL) {
        check(&player.source, expected);
        let (_, relative) = player
            .interpreter_variants(order)
            .into_iter()
            .find(|(name, _)| *name == "relative")
            .unwrap();
        check(&relative.source, expected);
    }
    let mut previous = 0.;
    check(
        &protected().source,
        std::array::from_fn(|i| {
            previous = previous * 0.5 + 0.125;
            [previous, (i + 1) as f32 * 0.125]
        }),
    );
    check(&crowded().source, [[0., 45. / 64.]; 8]);
}

// SPEC.md §58.2 – Stackplanering och routing, §58.3 – Säker sänkning
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn early_result_cannot_hide_a_pending_input_or_sum() {
    for (expression, sum, expected_right) in [
        ("x", false, 0.5f32),
        ("1-x", false, 0.5),
        ("x", true, 0.625),
        ("1-x", true, 0.375),
    ] {
        let player = export::compile_stack_ir(
            &song(1),
            |_, keep| {
                let mut g = Graph::default();
                let first = g.add("vin v; out y; y=v*0.5;")?;
                let pair = g.add(&format!(
                    "gtin g,t; in x; out a; out b; a=g*0.25; b={expression};"
                ))?;
                g.connect(first, "y", pair, "x")?;
                if sum {
                    let second = g.add("gtin g,t; out y; y=g*0.125;")?;
                    g.connect(second, "y", pair, "x")?;
                }
                let sink = g.add("in x; in y; audioout l,r; l=x; r=y;")?;
                g.connect(pair, "a", sink, "x")?;
                g.connect(pair, "b", sink, "y")?;
                Patch::compile_song_graph(g, 8, &[], keep)
            },
            |_| false,
            false,
        )
        .unwrap()
        .remove(0);
        let frames = win32::render(&player.source);
        assert_eq!(frames.len(), 8);
        for frame in frames {
            assert_eq!(
                frame.map(f32::to_bits),
                [0.25, expected_right].map(f32::to_bits),
                "b={expression}, sum={sum}"
            );
        }
    }
}
