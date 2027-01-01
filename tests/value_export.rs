//! SPEC.md §113 – Specialisering av transport och styrspår
//! SPEC.md §111 – Note Track och Value Track
//! SPEC.md §112 – Publicerade styrsignaler och Track Input
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    cell::Cell,
    export,
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

fn song() -> Project {
    let mut p = Project::new(31, 60, 4, 4).unwrap();
    p.set_voice_management(true);
    // Reverse dependency order: the instrument reads the relay and the source.
    for name in ["Instrument", "Relay", "Source"] {
        let patch = p.add_patch(name);
        let i = p
            .add_track(Track {
                patch,
                destination: MASTER,
                label: Default::default(),
            })
            .unwrap();
        p.set_value_track(i, i != 0).unwrap();
    }
    let intro = p.add_pattern(Default::default());
    let repeat = p.add_pattern(Default::default());
    *p.cell_mut(intro, 0, 0).unwrap() = Cell::note(58, 64).unwrap();
    *p.cell_mut(intro, 1, 0).unwrap() = Cell::value(32).unwrap();
    *p.cell_mut(intro, 2, 1).unwrap() = Cell::value(0).unwrap();
    *p.cell_mut(intro, 2, 2).unwrap() = Cell::value(64).unwrap();
    *p.cell_mut(intro, 2, 3).unwrap() = Cell::value(64).unwrap();
    *p.cell_mut(repeat, 2, 1).unwrap() = Cell::OFF;
    *p.cell_mut(repeat, 2, 3).unwrap() = Cell::value(128).unwrap();
    for id in [intro, repeat, repeat] {
        p.append(id).unwrap();
    }
    p
}

fn build(index: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    match index {
        0 => {
            let level = g.add_signal_project("", 7, false, "Level")?;
            let flags = g.add_signal_project("", 2, false, "Flags")?;
            let out = g.add("in a; in b; audioout l,r; l=a; r=b;")?;
            g.connect(level, "port", out, "a")?;
            g.connect(flags, "port", out, "b")?;
        }
        1 => {
            let input = g.add_signal_project("", 9, false, "Source")?;
            let relay = g.add("in a; out y; y=a+$value;")?;
            let output = g.add_signal_project("", 7, true, "Level")?;
            g.connect(input, "port", relay, "a")?;
            g.connect(relay, "y", output, "port")?;
        }
        2 => {
            let source =
                g.add("out a; out b; audioout l,r; a=$value; b=$gate+2*$trigger; l=9; r=9;")?;
            let level = g.add_signal_project("", 9, true, "Source")?;
            let flags = g.add_signal_project("", 2, true, "Flags")?;
            g.connect(source, "a", level, "port")?;
            g.connect(source, "b", flags, "port")?;
        }
        3 => {
            g.add("out unused; unused=$value*$rowphase;")?;
        }
        _ => return Err("Unexpected patch".into()),
    }
    Patch::compile_song_graph(g, 31, &[], keep)
}

fn check(frames: &[[f32; 2]]) {
    assert_eq!(frames.len(), 93);
    for line in 0..12 {
        let level = match line {
            2..=4 => 0.5,
            7 | 8 | 11 => 1.,
            _ => 0.,
        };
        let gate = matches!(line, 1..=4 | 7 | 8 | 11);
        let start = line * 31 / 4;
        for i in start..(line + 1) * 31 / 4 {
            let trigger = i == start && matches!(line, 1..=3 | 7 | 11);
            let flags = if trigger {
                3.
            } else if gate {
                1.
            } else {
                0.
            };
            assert_eq!(frames[i], [level + 0.25, flags], "sample {i}, line {line}");
        }
    }
}

#[test]
fn value_tracks_reference() {
    let mut frames = vec![];
    let result =
        export::compile_with_reference(&song(), build, Some(&mut |f| frames.push(f))).unwrap();
    assert_eq!(result.voices, 1);
    assert!(!result.stolen);
    // SPEC.md §114 – Storleksgranskning och onödig exportkod
    assert!(result.source.contains("%define NUM_FULL_PATTERNS 0\n"));
    check(&frames);
}

// SPEC.md §113 – Specialisering av transport och styrspår
#[test]
fn unused_value_track_has_no_export_cost() {
    let mut p = song();
    let baseline = export::compile_with_reference(&p, build, None).unwrap();
    let patch = p.add_patch("Unused");
    let track = p
        .add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    p.set_value_track(track, true).unwrap();
    let intro = p.sequence()[0];
    *p.cell_mut(intro, track, 0).unwrap() = Cell::value(91).unwrap();
    let result = export::compile_with_reference(&p, build, None).unwrap();
    assert!(
        result.source == baseline.source,
        "Unused control changed the exported program"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "Requires NASM and Windows SDK"]
fn value_tracks_native() {
    let p = song();
    let asm = export::compile_with_reference(&p, build, None).unwrap();
    check(&win32::render(&asm.source));
    let (_, _, programs) =
        export::compile_countdown(&p, build, |_| false, export::Precision::Extended, None).unwrap();
    assert!(!programs.is_empty());
    for (_, program) in programs {
        check(&win32::render(&program.render()));
    }
}

// SPEC.md §113 – Specialisering av transport och styrspår
#[test]
fn disconnected_receivers_do_not_retain_value_tracks() {
    let p = song();
    let asm = export::compile_with_reference(
        &p,
        |id, keep| {
            if id != 0 {
                return build(id, keep);
            }
            let mut g = Graph::default();
            g.add_signal_project("", 7, false, "Disconnected")?;
            g.add("audioout l,r; l=$velocity; r=l;")?;
            Patch::compile_song_graph(g, 31, &[], keep)
        },
        None,
    )
    .unwrap();
    assert!(!asm.source.contains("VALUE_TRACKS"));
    assert!(asm.source.contains("%define NUM_TRACKS 1\n"));
}

// SPEC.md §114 – Storleksgranskning och onödig exportkod
#[test]
fn value_audio_and_activity_alone_do_not_observe_track_inputs() {
    let asm = export::compile_with_reference(
        &song(),
        |id, keep| {
            let mut g = Graph::default();
            match id {
                0 => {
                    g.add("audioout l,r; l=$velocity; r=l;")?;
                }
                1 => {
                    let input = g.add_signal_project("", 9, false, "Unused input")?;
                    let out = g.add("in x; audioout l,r; aout active; l=x; r=x; active=x;")?;
                    g.connect(input, "port", out, "x")?;
                }
                _ => return build(id, keep),
            }
            Patch::compile_song_graph(g, 31, &[], keep)
        },
        None,
    )
    .unwrap();
    assert!(!asm.source.contains("VALUE_TRACKS"));
    assert!(asm.source.contains("%define NUM_TRACKS 1\n"));
    assert!(!asm.source.contains("%define NUM_FULL_PATTERNS 0\n"));
}

// SPEC.md §114 – Storleksgranskning och onödig exportkod
#[test]
fn value_audio_reaches_last_voice_and_random_draws_are_retained() {
    let mut frames = vec![];
    let result = export::compile_with_reference(
        &song(),
        |id, keep| {
            let mut g = Graph::default();
            match id {
                0 => {
                    let input = g.add_signal_project("", 7, false, "History")?;
                    let out = g.add("in x; audioout l,r; l=x; r=random();")?;
                    g.connect(input, "port", out, "x")?;
                }
                1 => {
                    let source =
                        g.add("lastvoice a,b; audioout l,r; out y; l=a+0.0078125; r=0; y=a;")?;
                    let sink = g.add_signal_project("", 7, true, "History")?;
                    g.connect(source, "y", sink, "port")?;
                }
                _ => {
                    g.add("audioout l,r; l=random(); r=0;")?;
                }
            }
            Patch::compile_song_graph(g, 31, &[], keep)
        },
        Some(&mut |f| frames.push(f)),
    )
    .unwrap();
    assert!(result.source.contains("%define VALUE_TRACKS 2\n"));
    let mut rng = synthen::random::Random::new(1);
    assert_eq!(frames.len(), 93);
    for (sample, frame) in frames.iter().enumerate() {
        rng.sample();
        assert_eq!(*frame, [sample as f32 / 128., rng.sample()]);
    }
}

// SPEC.md §114 – Storleksgranskning och onödig exportkod
#[test]
fn shared_note_and_value_patch_keeps_the_instrument_audio() {
    let mut p = song();
    for i in [1, 2] {
        p.set_track_patch(i, p.tracks()[0].patch).unwrap();
    }
    let mut frames = vec![];
    export::compile_with_reference(
        &p,
        |_, keep| {
            let mut g = Graph::default();
            let src = g.add("out y; y=$gate*0.25;")?;
            let out = g.add("in x; audioout l,r; l=x; r=-x;")?;
            g.connect(src, "y", out, "x")?;
            Patch::compile_song_graph(g, 31, &[], keep)
        },
        Some(&mut |f| frames.push(f)),
    )
    .unwrap();
    assert_eq!(frames, vec![[0.25, -0.25]; 93]);
}
