//! SPEC.md §121 – Kortare loopar och säkra buffertindex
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

fn compile(counts: &[u8], limit: u32, extra: i32, precision: Precision) -> String {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in counts {
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..counts.len() {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    let source = format!(
        "param u8 count; int total; out v;
        for k in 0..{limit} {{
            if k < int(count) + ({extra}) {{ total += 1; }}
        }}
        v=float(total);"
    );
    let (_, _, programs) = compile_countdown(
        &p,
        |i, keep| {
            let mut g = Graph::default();
            let unit = g.add_named(&source, "Sum")?;
            let sink = g.add_named("in x; audioout l,r; l=x; r=x;", "Sink")?;
            g.connect(unit, "v", sink, "x")?;
            Patch::compile_song_graph(g, 8, &[(unit, "count", counts[i] as f32)], keep)?
                .with_type_ids(&[Some("common".into()), Some("output".into())])
        },
        |_| false,
        precision,
        None,
    )
    .unwrap();
    programs
        .into_iter()
        .find(|(name, _)| *name == "dec-inline-ret")
        .unwrap()
        .1
        .render()
}

#[test]
fn all_shared_limits_must_fit_the_counter_and_loop() {
    for (counts, limit, extra, short) in [
        ([1, 8], 8, 0, true),
        ([128, 255], 256, 0, true),
        ([0, 8], 8, 0, false),
        ([1, 9], 8, 0, false),
        ([0, 8], 8, -1, false),
        ([1, 255], 256, 1, false),
    ] {
        let asm = compile(&counts, limit, extra, Precision::Extended);
        let body = asm
            .split_once("CODE_SUM_node:")
            .unwrap()
            .1
            .split_once("CODE_SUM_skip:")
            .unwrap()
            .0;
        assert_eq!(body.contains("jb .at"), short, "{counts:?} {body}");
        assert_eq!(body.contains("jl .at"), !short, "{counts:?} {body}");
    }
    let asm = compile(&[1, 8], 8, 0, Precision::Float32);
    let body = asm
        .split_once("CODE_SUM_node:")
        .unwrap()
        .1
        .split_once("CODE_SUM_skip:")
        .unwrap()
        .0;
    assert!(body.contains("jl .at"));
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn positive_limits_and_unshortened_guards_accumulate_per_sample() {
    for (counts, limit, extra, step) in [
        ([1, 8], 8, 0, 9.),
        ([128, 255], 256, 0, 383.),
        ([0, 8], 8, -1, 7.),
        ([1, 9], 8, 0, 9.),
        ([1, 255], 256, 1, 258.),
    ] {
        let asm = compile(&counts, limit, extra, Precision::Extended);
        let expected: [[f32; 2]; 8] = std::array::from_fn(|i| [step * ((i + 1) as f32); 2]);
        assert_eq!(win32::render(&asm), expected, "{counts:?}");
    }
}
