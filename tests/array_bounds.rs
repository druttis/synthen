//! SPEC.md §104 – Intervallanalys för arrayindex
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
const SCRIPT: &str = "
param i8 shift range -2, 3;
float buf[5];
out v;
v=0;
for i in 0..4 {
    buf[i]=float(i+1);
    buf[i+int(shift)]=float(i+10);
    v+=buf[i+int(shift)]+buf[i];
}
";
fn compile(choices: &[i8]) -> Vec<(String, String)> {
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
            let unit = g.add_named(SCRIPT, "Window")?;
            let sink = g.add_named("in x; audioout l,r; l=x; r=x;", "Sink")?;
            g.connect(unit, "v", sink, "x")?;
            Patch::compile_song_graph(g, 8, &[(unit, "shift", choices[i] as f32)], keep)?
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

#[test]
fn each_access_must_be_safe_for_every_instance() {
    for (choices, guards) in [(&[0, 1][..], 0), (&[0, -1][..], 2), (&[1, 2][..], 2)] {
        let (_, asm) = compile(choices)
            .into_iter()
            .find(|x| x.0 == "dec-inline-ret")
            .unwrap();
        assert_eq!(asm.matches("CODE_WINDOW_node:").count(), 1);
        let body = asm
            .split_once("CODE_WINDOW_node:")
            .unwrap()
            .1
            .split_once("CODE_WINDOW_skip:")
            .unwrap()
            .0;
        assert_eq!(
            body.matches("jae .miss").count(),
            guards,
            "{choices:?} {body}"
        );
        if guards == 0 {
            assert!(!body.contains(".miss"), "{body}");
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn invalid_reads_return_zero_and_invalid_writes_are_discarded() {
    for shifts in [&[0, 1][..], &[0, -1, 1, 2][..]] {
        // A zero shift overwrites the first write. Nonzero shifts leave
        // the current cell intact and can miss the first or last element.
        let mut sum = 0.;
        for &shift in shifts {
            for i in 0..4 {
                let read = if (0..5).contains(&(i + shift)) {
                    i + 10
                } else {
                    0
                };
                let current = if shift == 0 { i + 10 } else { i + 1 };
                sum += f32::from(read + current);
            }
        }
        for (name, asm) in compile(shifts) {
            assert_eq!(win32::render(&asm), [[sum; 2]; 8], "{name} {shifts:?}");
        }
    }
}
