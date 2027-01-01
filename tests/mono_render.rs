//! SPEC.md §127 – Kompakt sektions- och samplingsslinga för en röst
//! SPEC.md §116 – Kompakt spelare och implicit sektionsminne
use synthen::{
    cell::Cell,
    export::{CountdownAlternatives, Precision, compile_countdown_layouts, measure_render_layouts},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

const VOICE: &str = "audioout l,r; aout active; int remaining; float history[2]=3;
    if $gate {remaining=5;} else {remaining-=1;}
    active=remaining>0;
    l=history[1]; history[1]+=1;
    r=$note+128*$gate+256*$trigger;";
const MASTER_DSP: &str = "audioin a,b; audioout l,r; float tail=2;
    l=a+tail; tail=l*0.5;
    r=b+$note+256*$trigger+2*$gate+$velocity;";

fn song(tracks: usize) -> Project {
    let mut p = Project::new(13, 60, 4, 8).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Shared");
    for _ in 0..tracks {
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
    for track in 0..tracks {
        let notes = if track == 0 {
            [(0, 1), (2, 1), (6, 120)]
        } else {
            [(1, 120), (2, 120), (5, 1)]
        };
        for (row, note) in notes {
            *p.cell_mut(id, track, row).unwrap() = Cell::note(note, 128).unwrap();
        }
        for row in [3, 4, 7] {
            *p.cell_mut(id, track, row).unwrap() = Cell::OFF;
        }
    }
    p.append(id).unwrap();
    p
}

fn build(p: &Project, src: &str, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    g.add_project(p.project_code(), src)?;
    Patch::compile_song_graph(g, p.sample_rate(), &[], keep)
}

fn layouts(p: &Project, voice: &str, master: &str) -> Result<Vec<(&'static str, String)>, String> {
    measure_render_layouts(
        p,
        |id, keep| build(p, if id == 0 { voice } else { master }, keep),
        |_| false,
    )
}

#[test]
fn extended_packing_retains_startup_when_the_loop_counter_is_too_narrow() {
    for (tracks, precision, startup, render) in [
        (2, Precision::Extended, true, true),
        (256, Precision::Extended, true, false),
        (2, Precision::Float32, false, false),
    ] {
        let p = song(tracks);
        let mut extra = CountdownAlternatives {
            compare_bases: true,
            ..Default::default()
        };
        compile_countdown_layouts(
            &p,
            |id, keep| build(&p, if id == 0 { VOICE } else { MASTER_DSP }, keep),
            |_| false,
            precision,
            Some(&mut extra),
            None,
        )
        .unwrap();
        for (tag, expected) in [("-startup-", startup), ("-render-", render)] {
            assert_eq!(
                extra.math.iter().any(|(name, _)| name.contains(tag)),
                expected,
                "{tracks} tracks, {precision:?}, {tag}"
            );
        }
    }
}

#[test]
fn comparison_keeps_the_base_and_isolates_each_loop() {
    for tracks in [1, 2] {
        let probes = layouts(&song(tracks), VOICE, MASTER_DSP).unwrap();
        assert_eq!(probes[0].0, "base");
        for name in ["section", "rows", "sample", "combined"] {
            let (_, asm) = probes.iter().find(|(n, _)| *n == name).expect(name);
            assert!(asm != &probes[0].1, "{name} matches the unmodified base");
        }
    }
}

#[test]
fn byte_track_counters_cannot_wrap_to_zero() {
    let limit = usize::from(u8::MAX);
    assert!(layouts(&song(limit), VOICE, MASTER_DSP).is_ok());
    assert!(layouts(&song(limit + 1), VOICE, MASTER_DSP).is_err());
}

#[test]
fn reject_transport_velocity_and_extra_routing() {
    let mut p = song(2);
    assert!(layouts(&p, "audioout l,r; l=$sample; r=$rowphase;", MASTER_DSP).is_err());
    let id = p.sequence()[0];
    *p.cell_mut(id, 0, 0).unwrap() = Cell::note(1, 64).unwrap();
    assert!(layouts(&p, "audioout l,r; l=$velocity; r=l;", MASTER_DSP).is_err());
    let mut p = song(2);
    let lane = p.add_lane();
    p.set_track_destination(1, lane).unwrap();
    assert!(layouts(&p, VOICE, MASTER_DSP).is_err());
}

// SPEC.md §94 – Naturlig x87-precision i exporten
#[cfg(windows)]
fn compare(p: &Project, voice: &str, master: &str) -> Vec<[f32; 2]> {
    let probes = layouts(p, voice, master).unwrap();
    let base = win32::render(&probes[0].1);
    assert_eq!(base.len(), 26);
    assert!(base.iter().flatten().all(|v| v.is_finite()));
    assert!(base.iter().flatten().any(|&v| v != 0.));
    for (name, source) in &probes[1..] {
        // The Win32 harness checks restart, guard words and the caller's registers.
        assert_eq!(win32::render(source), base, "{name}");
    }
    base
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_state_retrigger_release_and_master_at_fractional_boundaries() {
    for tracks in [1, 2, usize::from(u8::MAX)] {
        let pcm = compare(&song(tracks), VOICE, MASTER_DSP);
        let others = (tracks - 1) as f32;
        // Master note and trigger are zero, gate and velocity one.
        assert_eq!(pcm[0], [5., 3. + 1. + 128. + 256.]);
        assert_eq!(pcm[1][1], 3. + 1. + 128.);
        assert_eq!(pcm[3][1], 3. + 1. + 128. + others * (120. + 128. + 256.));
        assert_eq!(
            pcm[6][1],
            3. + 1. + 128. + 256. + others * (120. + 128. + 256.)
        );
        assert_eq!(pcm[9][1], 3. + 1. + 256. + others * (120. + 256.));
        // OFF again during release does not pulse. All voices go idle after this frame.
        assert_eq!(pcm[13][1], 3. + 1. + others * 120.);
        assert_eq!(pcm[14], [pcm[13][0] * 0.5, 3.]);
        assert_eq!(pcm[16][1], 3. + others * (1. + 128. + 256.));
        assert_eq!(pcm[19][1], 3. + 120. + 128. + 256. + others * (1. + 128.));
        // Track 0 was frozen for five samples. Others began three samples later
        // and were idle for two, so all have advanced the array value to 17.
        assert_eq!(pcm[19][0], pcm[18][0] * 0.5 + 17. * tracks as f32);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn nonfinite_channels_are_filtered_before_summing() {
    let pcm = compare(
        &song(2),
        // First voice gives NaN on the left, second gives infinity on the right.
        "audioout l,r; float n; n+=$trigger; l=($note-n)/($note-1); r=n/($note-120);",
        "audioin a,b; audioout l,r; l=a; r=b;",
    );
    assert_eq!(pcm[0][0], 0.);
    assert!(pcm[0][1] < 0.);
    assert!(pcm[3][0] > 0.);
    assert_eq!(pcm[3][1], pcm[0][1]);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_project_and_random_stream_preserve_call_order() {
    let mut p = song(2);
    p.set_project_code("global int visits=1;".into()).unwrap();
    let pcm = compare(
        &p,
        "audioout l,r; float n=1;
         l=float(visits)*n; visits+=1; n+=1; r=random()*n;",
        "audioin a,b; audioout l,r; l=a; r=b;",
    );
    assert_eq!(pcm[0][0], 1.);
    assert_eq!(pcm[3][0], 4. * 4. + 5.);
    assert!(pcm.windows(2).any(|w| w[0][1] != w[1][1]));
}
