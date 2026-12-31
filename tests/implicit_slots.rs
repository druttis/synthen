//! SPEC.md §106 – Implicit slotadress i patchströmmen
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
fn layouts() -> (String, Vec<(String, String)>) {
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
    let mut extra = CountdownAlternatives {
        compare_bases: true,
        ..Default::default()
    };
    let (_, _, programs) = compile_countdown_layouts(
        &p,
        |_, keep| {
            let mut g = Graph::default();
            let sink = g.add("in x; in y; audioout l,r; l=x; r=y;")?;
            for (port, step) in [("x", 0.125), ("y", 0.0625)] {
                let clock = g.add(&format!("float n; out tick; n+={step}; tick=n;"))?;
                g.set_global(clock, true)?;
                let inv = g.add("in a; out z; z=1-a;")?;
                g.set_global(inv, true)?;
                g.connect(clock, "tick", inv, "a")?;
                let second = g.add("in a; out z; z=1-a;")?;
                g.connect(inv, "z", second, "a")?;
                g.connect(second, "z", sink, port)?;
            }
            Patch::compile_song_graph(g, 8, &[], keep)
        },
        |_| true,
        Precision::Extended,
        Some(&mut extra),
        None,
    )
    .unwrap();
    let base = programs
        .into_iter()
        .find(|x| x.0 == "dec-inline-ret")
        .unwrap()
        .1
        .render();
    let slots = extra
        .math
        .into_iter()
        .filter(|(name, _)| name.contains("-slot-") && name.contains("dec-inline-ret"))
        .map(|(name, p)| (name, p.render()))
        .collect();
    (base, slots)
}
fn bytes(asm: &str) -> usize {
    asm.split_once("; patch-bytes: ")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[test]
fn slot_in_opcode_saves_one_byte_per_operation() {
    let (base, slots) = layouts();
    for op in ["FSTO", "FLD"] {
        let count = base.matches(&format!("db VMOP_{op}\n")).count();
        assert!(
            count >= 2,
            "{}",
            base.split_once("patches_data:")
                .unwrap()
                .1
                .split_once("patches_end:")
                .unwrap()
                .0
        );
        let tag = format!("-slot-{}-", op.to_lowercase());
        let (_, asm) = slots
            .iter()
            .find(|(name, _)| name.contains(&tag))
            .unwrap_or_else(|| panic!("{tag}"));
        assert_eq!(asm.matches(&format!("db VMOP_{op}+")).count(), count);
        assert_eq!(bytes(asm) + count, bytes(&base));
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn global_slots_keep_distinct_channels_across_streams() {
    let (base, slots) = layouts();
    let frames = win32::render(&base);
    let expected: [[f32; 2]; 8] = std::array::from_fn(|i| {
        let n = (i + 1) as f32;
        [n * 0.125, n * 0.0625]
    });
    assert_eq!(frames, expected);
    assert!(slots.len() >= 2);
    for (name, asm) in slots {
        assert_eq!(win32::render(&asm), frames, "{name}");
    }
}
