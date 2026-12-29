//! SPEC.md §55.2 – Befintliga villkor, §55.3 – Gemensam selektor,
//! §55.4 – Direkt villkorskod, §55.6 – Specialisering, §55.7 – Verifiering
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

fn compile(source: &str, choices: &[i32]) -> SongAsm {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in choices {
        let patch = p.add_patch("Selection");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for id in 0..choices.len() {
        *p.cell_mut(pattern, id, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    export::compile_with_precision(
        &p,
        |id, keep| {
            let mut g = Graph::default();
            let unit = g.add_named(source, "Selector")?;
            Patch::compile_song_graph(g, 8, &[(unit, "mode", choices[id] as f32)], keep)?
                .with_type_ids(&[Some("common".into())])
        },
        Precision::Float32,
    )
    .unwrap()
}

fn choice_source(statement: &str) -> String {
    format!(r#"param mode "Mode" [0,15]; audioout l,r; int k; {statement}"#)
}

const OLD: &str = "k=mode+100000; if k==100000 {l=0.125;} else {if k==100001 {l=0.25;} else {if k==100002 {l=0.5;} else {r=0.25;}}}";
const NEW: &str = "switch mode+100000 {case 100000 {l=0.125;} case 100001 {l=0.25;} case 100002 {l=0.5;} case 100004 {l=random();} default {r=0.25;}}";

#[test]
fn old_and_new_choices_each_keep_one_byte_and_remove_unreachable_draws() {
    for statement in [OLD, NEW] {
        let source = choice_source(statement);
        let song = compile(&source, &[0, 1, 2, 3]);
        let s = &song.source;
        assert_eq!(s.matches("%define OP_SELECTOR OP_NODE_").count(), 1);
        assert_eq!(s.matches("db OP_SELECTOR\n").count(), 4);
        assert!(!s.contains("call random_float"));
        assert_eq!(s.matches("test byte [esi+0]").count(), 3);
        assert!(
            !s.split_once("\nnode_table:\n")
                .unwrap()
                .1
                .rsplit_once("    jmp vm_next")
                .unwrap()
                .0
                .contains("movsx eax, byte [esi+")
        );
        for chunk in s.split("db OP_SELECTOR\n").skip(1) {
            assert!(
                chunk
                    .lines()
                    .next()
                    .unwrap()
                    .trim()
                    .strip_prefix("db ")
                    .unwrap()
                    .parse::<u8>()
                    .is_ok()
            );
        }
        let fixed = compile(&source, &[1]);
        assert!(!fixed.source.contains("call random_float"));
        assert!(!fixed.source.contains("test byte [esi+"));
        assert!(fixed.source.contains("db OP_SELECTOR\n    db OP_END"));
    }
}

fn dense(extra: i32) -> SongAsm {
    let mut source = String::from("switch mode {");
    for id in 0..10 {
        source.push_str(&format!("case {id} {{ l={}.0; }}", id + 1));
    }
    source.push_str("default {r=2;}}");
    compile(
        &choice_source(&source),
        &(0..11).chain([extra]).collect::<Vec<_>>(),
    )
}

#[test]
fn dense_choice_retains_one_operand_for_more_than_eight_tests() {
    let song = dense(7);
    // The extra track reuses the same encoded patch.
    assert_eq!(song.source.matches("db OP_SELECTOR\n").count(), 11);
    assert!(song.source.contains("    add esi, 1\n"));
    assert_eq!(song.source.matches("    dw .arm").count(), 10);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn static_choices_preserve_default_and_each_arm() {
    for source in [OLD, NEW] {
        let song = compile(&choice_source(source), &[0, 1, 2, 3]);
        assert_eq!(win32::render(&song.source), [[0.875, 0.25]; 8]);
    }
    for extra in 0..10 {
        let song = dense(extra);
        assert_eq!(win32::render(&song.source), [[56. + extra as f32, 2.]; 8]);
    }
}
