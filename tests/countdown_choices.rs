//! SPEC.md §102 – Frekvensordnade val i skriptnoder
use synthen::{
    cell::Cell,
    export::{Precision, compile_countdown},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;
const OSC: &str =
    "enum Shape { Sine, Saw, Square, Unused }; param Shape mode; float p; out v; nin note;
p=fract(p+note/392.0);
switch mode {
 case Shape.Sine {v=sin(TAU*p);}
 case Shape.Saw {v=2*p-1;}
 case Shape.Square {v=1-2*floor(2*p);}
 case Shape.Unused {v=random();}
}";
const OTHER: &str = "param u8 mode; nin note; out v; switch mode {case 2 {v=note;} case 7 {v=note+1;} case 9 {v=note+2;} default {v=note+3;}}";
fn compile(src: &str, choices: &[u8]) -> Vec<(String, String)> {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in choices {
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..choices.len() {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    let (_, _, programs) = compile_countdown(
        &p,
        |i, keep| {
            let mut g = Graph::default();
            let (param, output) = if src == FACTORY {
                ("wave", "value")
            } else {
                ("mode", "v")
            };
            let unit = g.add_named(src, "Choice")?;
            let sink = g.add_named("in x; audioout l,r; l=x; r=x;", "Sink")?;
            g.connect(unit, output, sink, "x")?;
            Patch::compile_song_graph(g, 8, &[(unit, param, choices[i] as f32)], keep)?
                .with_type_ids(&[Some("common".into()), Some("output".into())])
        },
        |_| false,
        Precision::Extended,
        None,
    )
    .unwrap();
    programs
        .into_iter()
        .map(|(n, p)| (n.to_owned(), p.render()))
        .collect()
}
const FACTORY: &str = include_str!("../src/designer/model/osc.dsp");

fn inline(src: &str, choices: &[u8]) -> String {
    compile(src, choices)
        .into_iter()
        .find(|x| x.0 == "dec-inline-ret")
        .unwrap()
        .1
}

#[test]
fn frequency_order_is_local_to_the_selector_and_reuses_the_saved_value() {
    for src in [OSC, FACTORY] {
        let asm = inline(src, &[0, 1, 2, 2, 2]);
        let body = asm
            .split_once("CODE_CHOICE_node:")
            .unwrap()
            .1
            .split_once("CODE_CHOICE_skip:")
            .unwrap()
            .0;
        assert_eq!(asm.matches("CODE_CHOICE_node:").count(), 1);
        let ids: Vec<_> = asm
            .split("db CODE_CHOICE\n")
            .skip(1)
            .map(|p| p.lines().next().unwrap().trim())
            .collect();
        assert_eq!(ids, ["db 2", "db 3", "db 1"]);
        assert_eq!(body.matches("dec eax").count(), 2);
        assert_eq!(body.matches("movzx eax, byte [esi").count(), 1);
        assert_eq!(body.matches("inc esi").count(), 1);
        assert!(body.contains("fst dword [edi+0]"));
        assert!(body.contains("fldpi\n    fadd st0, st0\n    fmulp st1, st0\n    fsin"));
        assert!(!body.contains("jmp "));
        assert!(body.matches("    ret\n").count() >= 3);
        assert!(!body.contains("call random_float"));
        let fixed = inline(src, &[1, 1]);
        assert!(!fixed.contains(".choice_"));
        assert!(!fixed.contains("call random_float"));
    }
}

#[test]
fn choices_are_not_specific_to_waveforms() {
    let text = inline(OTHER, &[2, 7, 9, 0, 9]);
    let body = text
        .split_once("CODE_CHOICE_node:")
        .unwrap()
        .1
        .split_once("CODE_CHOICE_skip:")
        .unwrap()
        .0;
    assert_eq!(body.matches("dec eax").count(), 3);
    assert_eq!(body.matches("    ret\n").count(), 4);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn selector_outputs_are_preserved_across_dispatch_layouts() {
    for (_, asm) in compile(OTHER, &[2, 7, 9, 0, 9]) {
        assert_eq!(win32::render(&asm), [[253., 253.]; 8]);
    }
    for (_, asm) in compile(OSC, &[0, 1, 2, 2, 2]) {
        let frames = win32::render(&asm);
        assert_eq!(frames.len(), 8);
        for (i, pair) in frames.iter().enumerate() {
            let p = ((i + 1) % 8) as f32 / 8.;
            let expected =
                (p * std::f32::consts::TAU).sin() + 2. * p - 1. + if p < 0.5 { 3. } else { -3. };
            assert!(pair.iter().all(|v| (*v - expected).abs() < 0.00001));
        }
    }
}

#[test]
fn square_stays_bipolar_when_negative_modulation_rounds_to_a_whole_turn() {
    let mut g = Graph::default();
    let osc = g.add(FACTORY).unwrap();
    let input = g.add("audioin a,b; out x; x=a;").unwrap();
    g.connect(input, "x", osc, "phasemod").unwrap();
    let mut voice = g.compile(48000).unwrap().voice();
    voice.set_input(osc, "wave", 2.).unwrap();
    voice.set_input(osc, "ratio", 0.).unwrap();
    let mut frame = synthen::vm::Frame {
        audio: [-1e-9, 0.],
        ..Default::default()
    };
    voice.process(&mut frame);
    assert_eq!(voice.output(osc, "value"), Some(-1.));
}
