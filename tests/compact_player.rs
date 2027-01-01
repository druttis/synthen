//! SPEC.md §116 – Kompakt spelare och implicit sektionsminne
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

const VOICE: &str = "float n=3; audioout l,r;
    l=n; n+=1; r=$gate*$note+$trigger;";
const MASTER_DSP: &str = "audioin a,b; audioout l,r; float tail=2;
    l=a+tail; tail=l*0.5; r=b;";

fn song() -> Project {
    let mut p = Project::new(31, 60, 4, 8).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Shared");
    for _ in 0..2 {
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let master = p.add_patch("Tail");
    p.configure_lane(MASTER, Some(master), None).unwrap();
    let id = p.add_pattern(Default::default());
    for (track, row, note) in [(0, 0, 58), (1, 1, 46), (0, 2, 70), (1, 5, 12)] {
        *p.cell_mut(id, track, row).unwrap() = Cell::note(note, 128).unwrap();
    }
    for (track, row) in [(0, 3), (1, 4), (1, 6)] {
        *p.cell_mut(id, track, row).unwrap() = Cell::OFF;
    }
    p.append(id).unwrap();
    p.append(id).unwrap();
    p
}

fn layouts(p: &Project, voice: &str) -> (String, Vec<(String, String)>) {
    let mut extra = CountdownAlternatives {
        compare_bases: true,
        ..Default::default()
    };
    let (_, _, programs) = compile_countdown_layouts(
        p,
        |id, keep| {
            let mut g = Graph::default();
            g.add_project(p.project_code(), if id == 0 { voice } else { MASTER_DSP })?;
            Patch::compile_song_graph(g, p.sample_rate(), &[], keep)
        },
        |_| false,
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
    let compact = extra
        .math
        .into_iter()
        .filter(|(name, _)| name.contains("-mono-"))
        .map(|(name, p)| (name, p.render()))
        .collect();
    (base, compact)
}

#[test]
fn shared_patch_gets_a_stride_and_keeps_the_general_candidate() {
    let (base, compact) = layouts(&song(), VOICE);
    assert!(base.contains("voice_bases:"));
    assert!(!compact.is_empty());
    for (name, asm) in compact {
        assert!(asm.contains("%define MONO_STRIDE "), "{name}");
        assert!(!asm.contains("voice_bases:"), "{name}");
    }
}

#[test]
fn unsupported_inputs_and_routing_keep_general_layouts() {
    for voice in [
        "audioin a,b; audioout l,r; l=a; r=b;",
        "lastvoice a,b; audioout l,r; l=a+1; r=b;",
        "audioout l,r; l=$sample; r=$rowphase;",
    ] {
        assert!(layouts(&song(), voice).1.is_empty(), "{voice}");
    }
    let mut p = song();
    let id = p.sequence()[0];
    *p.cell_mut(id, 0, 0).unwrap() = Cell::note(58, 64).unwrap();
    assert!(layouts(&p, "audioout l,r; l=$velocity; r=l;").1.is_empty());
    let mut p = song();
    let lane = p.add_lane();
    p.set_track_destination(1, lane).unwrap();
    assert!(layouts(&p, VOICE).1.is_empty());
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_state_initialization_and_fractional_row_timing_match_general_player() {
    let (base, compact) = layouts(&song(), VOICE);
    let expected = win32::render(&base);
    assert_eq!(expected.len(), 124);
    assert_eq!(expected[0], [5., 59.]);
    assert_eq!(expected[6][1], 58.);
    assert_eq!(expected[7][1], 58. + 46. + 1.);
    assert_eq!(expected[15][1], 70. + 1. + 46.);
    assert_eq!(expected[32][1], 0.);
    assert_eq!(expected[62][1], 59.);
    assert!(!compact.is_empty());
    for (name, asm) in compact {
        assert_eq!(win32::render(&asm), expected, "{name}");
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn single_track_filters_each_channel_and_keeps_master_tail() {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Test");
    p.add_track(Track {
        patch,
        destination: MASTER,
        label: Default::default(),
    })
    .unwrap();
    let master = p.add_patch("Tail");
    p.configure_lane(MASTER, Some(master), None).unwrap();
    for cell in [Cell::note(58, 128).unwrap(), Cell::OFF, Cell::OFF] {
        let id = p.add_pattern(Default::default());
        *p.cell_mut(id, 0, 0).unwrap() = cell;
        p.append(id).unwrap();
    }
    // Reuse the integer bits 0x3f800000 as exp2's 1.0. Note 58 makes
    // the right denominator zero, so only that channel must be dropped.
    let (base, compact) = layouts(
        &p,
        "audioout l,r; l=exp2($gate)*$velocity+1.0; r=1.0/float(int($note)+1065353216-1065353274);",
    );
    let expected = win32::render(&base);
    assert_eq!(expected[0], [5., 0.]);
    assert!(expected[16][0] > 0.);
    assert!(expected.iter().all(|v| v[1] == 0.));
    assert!(!compact.is_empty());
    for (name, asm) in compact {
        assert!(asm.contains("%define vm_one ebx+literal_"), "{name}");
        assert_eq!(win32::render(&asm), expected, "{name}");
    }
}

// SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn reordered_byte_fields_preserve_signed_and_normalized_reads() {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..4 {
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let id = p.add_pattern(Default::default());
    for i in 0..4 {
        *p.cell_mut(id, i, 0).unwrap() = Cell::note(58, 128).unwrap();
    }
    p.append(id).unwrap();
    let mut extra = CountdownAlternatives {
        compare_bases: true,
        ..Default::default()
    };
    let (_, _, programs) = compile_countdown_layouts(
        &p,
        |i, keep| {
            let mut g = Graph::default();
            let unit = g.add(
                "param i8 high; param u8 low; param f32 level range 0,1;
            int state; audioout l,r;
            state=state+int(high); l=float(state)*level; r=$note*low;",
            )?;
            let n = i as f32 + 1.;
            Patch::compile_song_graph(
                g,
                8,
                &[
                    (unit, "high", -n),
                    (unit, "low", n),
                    (unit, "level", n / 8.),
                ],
                keep,
            )?
            .with_type_ids(&[Some("same".into())])
        },
        |_| false,
        Precision::Extended,
        Some(&mut extra),
        None,
    )
    .unwrap();
    let (_, base) = programs
        .iter()
        .find(|(name, _)| *name == "dec-inline-ret")
        .unwrap();
    let (_, sorted) = extra
        .math
        .iter()
        .find(|(name, _)| name.contains("-mono-fields-"))
        .unwrap();
    let expected = win32::render(&base.render());
    assert_eq!(expected[0], [-3.75, 580.]);
    assert_eq!(win32::render(&sorted.render()), expected);
}
