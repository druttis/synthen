//! SPEC.md §54.1 – Anrop och retur, §54.2 – Relativ hopptabell,
//! §54.3 – Separata strömmar, §54.5 – Destinationsstyrd modulation
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    cell::Cell,
    export::{self, OpcodeOrder, Precision, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

fn players() -> Vec<(OpcodeOrder, SongAsm)> {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Test");
    p.add_track(Track {
        patch,
        destination: MASTER,
        label: Default::default(),
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    p.append(pattern).unwrap();
    let build = |_, keep| {
        let mut g = Graph::default();
        let driver = g.add_named("gtin g,t; out z; z=g*0.5;", "Driver")?;
        let source =
            "in drive=0.25; float state=0.125; out z; for i in 0..2 { state += drive; } z=state;";
        let first = g.add_named(source, "Receiver")?;
        let second = g.add_named(source, "Receiver")?;
        let sink = g.add_named("in x; in y; audioout l,r; l=x; r=y;", "Stereo")?;
        g.connect(driver, "z", first, "drive")?;
        g.connect(first, "z", sink, "x")?;
        g.connect(second, "z", sink, "y")?;
        Patch::compile_song_graph(g, 8, &[], keep)?.with_type_ids(&[
            None,
            Some("r".into()),
            Some("r".into()),
            None,
        ])
    };
    OpcodeOrder::ALL
        .into_iter()
        .zip(
            export::compile_opcode_orders(&p, build, Precision::Float32, |_| false)
                .unwrap()
                .into_iter()
                .map(|([song, ..], _)| song),
        )
        .collect()
}

#[test]
fn shared_receiver_uses_a_relative_modulation_word_in_every_order() {
    for (order, song) in players() {
        let asm = &song.source;
        assert!(asm.contains("; destination layout saved:"), "{asm}");
        assert_eq!(asm.matches("db OP_RECEIVER\n").count(), 2);
        let layouts = song.interpreter_variants(order);
        assert_eq!(layouts.len(), 4);
        for (name, variant) in layouts {
            let code = variant.source;
            assert!(code.contains("cmp al, OP_END"));
            assert_eq!(
                code.contains("dw node_end - node_table"),
                name.contains("relative")
            );
            assert_eq!(code.contains("opcodes_data:"), name.starts_with("split"));
            assert_eq!(code.matches("jmp short vm_next").count(), 1);
            assert!(!code.contains("jmp vm_next"));
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn call_and_split_preserve_modulation_initial_state_and_channel_order() {
    for (order, song) in players() {
        for (name, variant) in song.interpreter_variants(order) {
            let frames = win32::render(&variant.source);
            assert_eq!(frames.len(), 8);
            for (i, frame) in frames.iter().enumerate() {
                let t = (i + 1) as f32;
                assert_eq!(
                    *frame,
                    [0.125 + t, 0.125 + t * 0.5],
                    "{order:?} {name} sample {i}"
                );
            }
        }
    }
}
