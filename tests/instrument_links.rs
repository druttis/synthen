//! SPEC.md §57.3 – Samordnade signalvägar, §57.4 – Verifiering,
//! §35.4 – Livslängd över nodgränser, §52.3 – Kod och bindningar,
//! §56.3 – Stack genom statiska grenar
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

#[derive(Clone, Copy)]
enum Route {
    Tap,
    Mixed,
    Reversed,
    ConditionalEnd,
    Feedback,
}

fn instrument(route: Route, id: usize, keep: bool) -> Result<Patch, String> {
    let mut graph = Graph::default();
    if matches!(route, Route::Mixed | Route::Reversed) {
        let id = if matches!(route, Route::Reversed) {
            1 - id
        } else {
            id
        };
        let source = graph.add_named(
            r#"param mode "Mode" [0,1]; gtin g,t; float state; out a;
             if mode==0 {state=g;} else {state=-g;} a=state*0.25;"#,
            "Source",
        )?;
        let sink = graph.add(if id == 0 {
            "in x; audioout l,r; l=x;"
        } else {
            "in x; gtin g,t; audioout l,r; if t {r=x;}"
        })?;
        graph.connect(source, "a", sink, "x")?;
        return Patch::compile_song_graph(graph, 8, &[(source, "mode", id as f32)], keep);
    }
    let source = if matches!(route, Route::Feedback) {
        // The tap has to run before this root. Its conditional read must
        // see the previous sample, even though the sink needs this sample.
        let root = graph.add_named("in x; out a; a=x+0.125;", "Source")?;
        let tap = graph.add_named(
            "in x; gtin g,t; out y; if t { y=0.25; } else { y=x*0.5; }",
            "Tap",
        )?;
        graph.connect(root, "a", tap, "x")?;
        graph.connect(tap, "y", root, "x")?;
        root
    } else {
        let root = graph.add_named("vin v; out a; a=v*0.5;", "Source")?;
        if id == 0 {
            // The minuend is already live when the tap copies the source.
            let tap =
                graph.add_named("in x; gtin g,t; audioout l,r; if t { r=0.625-x; }", "Tap")?;
            graph.connect(root, "a", tap, "x")?;
        }
        root
    };
    if !matches!(route, Route::ConditionalEnd) {
        let sink = graph.add_named("in x; audioout l,r; l=x;", "Sink")?;
        graph.connect(source, "a", sink, "x")?;
    }
    Patch::compile_song_graph(graph, 8, &[], keep)
}

fn export_route(route: Route) -> SongAsm {
    let tracks = if matches!(route, Route::Tap | Route::Mixed | Route::Reversed) {
        2
    } else {
        1
    };
    let mut song = Project::new(8, 60, 1, 1).unwrap();
    song.set_voice_management(false);
    for _ in 0..tracks {
        let patch = song.add_patch("Instrument");
        song.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = song.add_pattern(Default::default());
    for track in 0..tracks {
        *song.cell_mut(pattern, track, 0).unwrap() =
            Cell::note(49, if track == 0 { 64 } else { 128 }).unwrap();
    }
    song.append(pattern).unwrap();
    export::compile_with_precision(
        &song,
        |id, keep| instrument(route, id, keep),
        Precision::Float32,
    )
    .unwrap()
}

fn instrument_links(asm: &str) -> Vec<usize> {
    asm.split("; stack links: ")
        .skip(1)
        .filter(|chunk| chunk.contains("db OP_SOURCE\n"))
        .map(|chunk| chunk.lines().next().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn conditional_pick_preserves_the_shared_sinks_stack_contract() {
    let asm = export_route(Route::Tap).source;
    assert_eq!(asm.matches("%define OP_SINK OP_NODE_").count(), 1);
    assert_eq!(asm.matches("db OP_SINK\n").count(), 2);
    assert_eq!(asm.matches("db OP_TAP\n").count(), 1);
    assert_eq!(instrument_links(&asm), [1, 1]);
    assert!(asm.contains("    fld st1\n"));
}

#[test]
fn one_source_uses_a_spare_selector_bit_for_the_stack_destination() {
    for (route, links) in [(Route::Mixed, [1, 0]), (Route::Reversed, [0, 1])] {
        let asm = export_route(route).source;
        assert_eq!(asm.matches("%define OP_SOURCE OP_NODE_").count(), 1);
        assert_eq!(instrument_links(&asm), links);
        assert!(asm.contains("jnz .pass"));
        assert!(!asm.contains("test ch, ch"));
    }
}

#[test]
fn conditional_last_use_and_feedback_keep_memory() {
    for route in [Route::ConditionalEnd, Route::Feedback] {
        let asm = export_route(route).source;
        assert_eq!(instrument_links(&asm), [0]);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn trigger_and_following_samples_keep_both_channels_and_feedback_bits() {
    let mut tapped = [[0.75, 0.]; 8];
    tapped[0][1] = 0.375;
    let mut last = [[0., 0.]; 8];
    last[0][1] = 0.375;
    let mut mixed = [[0.25, 0.]; 8];
    mixed[0][1] = -0.25;
    let mut previous = 0.;
    let history = std::array::from_fn(|i| {
        previous = 0.125 + if i == 0 { 0.25 } else { previous * 0.5 };
        [previous, 0.]
    });
    for (route, expected) in [
        (Route::Tap, tapped),
        (Route::Mixed, mixed),
        (Route::Reversed, mixed),
        (Route::ConditionalEnd, last),
        (Route::Feedback, history),
    ] {
        let frames = win32::render(&export_route(route).source);
        assert_eq!(frames.len(), expected.len());
        for (frame, want) in frames.iter().zip(expected) {
            assert_eq!(frame.map(f32::to_bits), want.map(f32::to_bits));
        }
    }
}
