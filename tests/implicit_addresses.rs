//! SPEC.md §118 – Implicita adresser i patchströmmen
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

const TRACKS: usize = 4;

fn layouts() -> (String, Vec<(String, String)>) {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..TRACKS {
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for track in 0..TRACKS {
        *p.cell_mut(pattern, track, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    let mut extra = CountdownAlternatives {
        compare_bases: true,
        ..Default::default()
    };
    let (_, _, programs) = compile_countdown_layouts(
        &p,
        |i, keep| {
            let mut g = Graph::default();
            let mut prev = g.add_named("float n=3; out y; n+=1; y=n;", "Clock")?;
            let mut ids = vec![Some("clock".into())];
            // Shift the sink's initial slot. Every repeated stage also needs
            // its own distinct state, even though its definition is shared.
            for _ in 0..i {
                let stage = g.add_named("in x; float d=7; out y; d+=x; y=d;", "Stage")?;
                g.connect(prev, "y", stage, "x")?;
                ids.push(Some("stage".into()));
                prev = stage;
            }
            let sink = g.add_named("in x; float t=5; audioout l,r; l=x+t; r=t; t+=x;", "Sink")?;
            g.connect(prev, "y", sink, "x")?;
            ids.push(Some("sink".into()));
            Patch::compile_song_graph(g, 8, &[], keep)?.with_type_ids(&ids)
        },
        |_| false,
        Precision::Extended,
        Some(&mut extra),
        None,
    )
    .unwrap();
    let base = programs
        .into_iter()
        .find(|(name, _)| *name == "dec-inline-ret")
        .unwrap()
        .1
        .render();
    let trials: Vec<_> = extra
        .math
        .into_iter()
        .filter(|(name, _)| name.contains("-mono-address-"))
        .map(|(name, program)| (name, program.render()))
        .collect();
    assert!(!trials.is_empty());
    (base, trials)
}

fn bytes_without_opcode_savings(asm: &str) -> usize {
    let bytes: usize = asm
        .split_once("; patch-bytes: ")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    bytes + asm.matches("db VMOP_FSTO+").count() + asm.matches("db VMOP_FLD+").count()
}

#[test]
fn shared_state_needs_no_variable_slot_operand_after_placement() {
    let (base, trials) = layouts();
    assert_eq!(trials, layouts().1);
    let before = bytes_without_opcode_savings(&base);
    assert!(
        trials
            .iter()
            .any(|(_, asm)| bytes_without_opcode_savings(asm) + TRACKS <= before)
    );
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_and_repeated_nodes_keep_independent_state() {
    let (base, trials) = layouts();
    let mut stages = [[7.; TRACKS]; TRACKS];
    let mut sums = [5.; TRACKS];
    let expected: [[f32; 2]; 8] = std::array::from_fn(|frame| {
        let mut mix = [0.; 2];
        for i in 0..TRACKS {
            let mut x = 4. + frame as f32;
            for state in &mut stages[i][..i] {
                *state += x;
                x = *state;
            }
            mix[1] += sums[i];
            sums[i] += x;
            mix[0] += sums[i];
        }
        mix
    });
    assert_eq!(win32::render(&base), expected);
    for (name, asm) in trials {
        assert_eq!(win32::render(&asm), expected, "{name}");
    }
}
