//! SPEC.md §119 – Löpande bas för privat skriptminne
use synthen::{
    cell::Cell,
    export::{CountdownAlternatives, Precision, compile_countdown_layouts},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Separate,
    SharedPatch,
    SameStream,
    Nonzero,
    Gate,
}

fn fixture(case: Case) -> (Project, impl Fn(usize, bool) -> Result<Patch, String>) {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    let first = p.add_patch("A");
    let second = if case == Case::SharedPatch {
        first
    } else {
        p.add_patch("B")
    };
    for patch in [first, second] {
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for (i, note) in [24, 48].into_iter().enumerate() {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(note, 128).unwrap();
    }
    p.append(pattern).unwrap();

    (p, move |i, keep| {
        let mut graph = Graph::default();
        let mut prev = graph.add_named(
            "param f32 rate range 0,1; float count; out y; count+=1; y=count*rate;",
            "Clock",
        )?;
        let mut ids = vec![Some("clock".into())];
        let patch = if case == Case::SameStream { 0 } else { i };
        let mut values = vec![(prev, "rate", (patch + 1) as f32 / 4.)];
        let initial = if case == Case::Nonzero { 3 } else { 0 };
        let active = if case == Case::Gate {
            "if $gate || history { y=x*gain; } else { y=0; } history=x;"
        } else {
            "y=history; history=x*gain;"
        };
        let source = format!(
            "in x; out y; param u8 mode; param f32 gain range 0,1; float history={initial};
                 if mode {{ {active} }} else {{ y=x*gain; }}"
        );
        for (stage, gain) in [0.25, 0.5, 0.75, 0.5].into_iter().enumerate() {
            let id = graph.add_named(&source, "Delay")?;
            graph.connect(prev, "y", id, "x")?;
            ids.push(Some("delay".into()));
            values.push((id, "mode", if stage == 1 { 0. } else { 1. }));
            values.push((id, "gain", gain));
            prev = id;
        }
        let sink = graph.add_named("in x; audioout l,r; l=x; r=x*$note;", "Mix")?;
        graph.connect(prev, "y", sink, "x")?;
        ids.push(Some("mix".into()));
        Patch::compile_song_graph(graph, 8, &values, keep)?.with_type_ids(&ids)
    })
}

fn layouts(case: Case, precision: Precision) -> (String, Option<String>) {
    let (p, build) = fixture(case);
    let mut extra = CountdownAlternatives {
        compare_bases: true,
        ..Default::default()
    };
    let (_, _, programs) =
        compile_countdown_layouts(&p, build, |_| false, precision, Some(&mut extra), None).unwrap();
    let base = programs
        .iter()
        .find(|(name, _)| *name == "dec-inline-ret")
        .unwrap()
        .1
        .render();
    let cursor = extra
        .math
        .iter()
        .find(|(name, _)| name == "vm-cursor-mono-dec-inline-ret")
        .map(|(_, asm)| asm.render());
    (base, cursor)
}

#[test]
fn private_mirror_requires_unique_streams_and_matching_initial_state() {
    let (_, cursor) = layouts(Case::Separate, Precision::Extended);
    assert!(cursor.is_some());
    for case in [Case::SharedPatch, Case::SameStream, Case::Nonzero] {
        assert!(layouts(case, Precision::Extended).1.is_none());
    }
    assert!(layouts(Case::Separate, Precision::Float32).1.is_none());
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn repeated_calls_preserve_independent_history_and_reset_on_rerender() {
    let (base, cursor) = layouts(Case::Separate, Precision::Extended);
    // Three one-sample delays and one bypass. All four stages apply gain.
    let expected: [[f32; 2]; 8] = std::array::from_fn(|frame| {
        let value = (frame + 1).saturating_sub(3) as f32 * 0.25 * 0.5 * 0.75 * 0.5;
        let a = value * 0.25;
        let b = value * 0.5;
        [a + b, a * 24. + b * 48.]
    });
    assert_eq!(win32::render(&base), expected);
    assert_eq!(win32::render(&cursor.unwrap()), expected);
}

// SPEC.md §119 – Löpande bas för privat skriptminne
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn gate_or_history_preserves_both_operands() {
    let (base, cursor) = layouts(Case::Gate, Precision::Extended);
    let expected: [[f32; 2]; 8] = std::array::from_fn(|frame| {
        let value = (frame + 1) as f32 * 0.25 * 0.5 * 0.75 * 0.5;
        let a = value * 0.25;
        let b = value * 0.5;
        [a + b, a * 24. + b * 48.]
    });
    assert_eq!(win32::render(&base), expected);
    assert_eq!(win32::render(&cursor.unwrap()), expected);
}

// SPEC.md §125 – Separata opkoder och operandkolumner
#[test]
fn measurement_can_use_ordinary_state_without_a_private_mirror() {
    let (p, build) = fixture(Case::Nonzero);
    let layouts = synthen::export::measure_patch_layouts(&p, build, |_| false).unwrap();
    for required in ["mixed", "direct", "rows", "fields", "typed"] {
        assert!(layouts.iter().any(|(name, _)| *name == required));
    }
}

// SPEC.md §125 – Separata opkoder och operandkolumner
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn layouts_restore_private_and_shared_patch_state_on_every_render() {
    for case in [Case::Separate, Case::SharedPatch] {
        let (p, build) = fixture(case);
        let layouts = synthen::export::measure_patch_layouts(&p, build, |_| false).unwrap();
        for required in [
            "mixed",
            "direct",
            "short",
            "short-coff",
            "rows",
            "rows-coff",
            "fields",
            "typed",
        ] {
            let source = &layouts
                .iter()
                .find(|(name, _)| *name == required)
                .unwrap()
                .1;
            let expected: [[f32; 2]; 8] = std::array::from_fn(|frame| {
                let a = (frame + 1).saturating_sub(3) as f32 * 0.25 * 0.5 * 0.75 * 0.5 * 0.25;
                let b = if case == Case::SharedPatch { a } else { 2. * a };
                [a + b, a * 24. + b * 48.]
            });
            assert_eq!(win32::render(source), expected, "{required}");
        }
    }
}
