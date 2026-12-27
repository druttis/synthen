//! SPEC.md §7 – Win32-spelare med x87
//! Run with cargo test --release --test win32_player -- --ignored
#![cfg(windows)]

#[path = "support/win32.rs"]
mod win32;
use synthen::{
    cell::Cell,
    export,
    live::Pool,
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::{Frame, Graph},
};

const RATE: u32 = 8000;

// SPEC.md §12 – Rösthantering per låt
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn fixed_voice_retriggers_per_track_without_stealing_or_overlapping_releases() {
    let mut p = Project::new(1, 60, 1, 8).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Shared");
    for _ in 0..2 {
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    for (track, row, note) in [(0, 0, 49), (0, 1, 50), (1, 1, 60)] {
        *p.cell_mut(pattern, track, row).unwrap() = Cell::note(note, 128).unwrap();
    }
    *p.cell_mut(pattern, 0, 2).unwrap() = Cell::OFF;
    *p.cell_mut(pattern, 1, 3).unwrap() = Cell::OFF;
    let build = |_, keep| {
        let mut graph = Graph::default();
        graph.add("nin n; gtin g,t; audioout l,r; aout active; l=n; r=2*g+t; active=g;")?;
        Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)
    };
    // At OFF the final frame still carries the note, with gate low and trigger high.
    let mut expected = [[0.; 2]; 8];
    expected[..4].copy_from_slice(&[[49., 3.], [110., 6.], [110., 3.], [60., 1.]]);
    let mut frames = Vec::new();
    let reference =
        export::compile_with_reference(&p, build, Some(&mut |f| frames.push(f))).unwrap();
    assert_eq!(frames, expected);
    assert_eq!(reference.voices, 1);
    assert!(!reference.stolen);
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        for variant in export::compile_candidates_with_precision(&p, build, precision).unwrap() {
            assert_eq!(variant.voices, 1);
            assert!(!variant.stolen);
            assert!(!variant.source.contains("WARNING: active voice replaced"));
            assert_eq!(win32::render(&variant.source), expected);
        }
    }
}

// SPEC.md §11 – Globala signaler, §12 – Exportoptimering
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn global_lanes_feed_overlapping_voices_and_master_in_publication_order() {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    let clock = p.add_patch("Clock");
    let scale = p.add_patch("Scale");
    let last = p.add_patch("Override");
    let synth = p.add_patch("Synth");
    let master = p.add_patch("Master");
    p.add_global(clock).unwrap();
    p.add_global(scale).unwrap();
    let lane = p.add_global(last).unwrap();
    p.set_global_return(lane, Some(MASTER.index())).unwrap();
    p.configure_lane(MASTER, Some(master), None).unwrap();
    for _ in 0..2 {
        p.add_track(Track {
            label: Default::default(),
            patch: synth,
            destination: MASTER,
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    for i in 0..2 {
        for row in [1, 2] {
            *p.cell_mut(pattern, i, row).unwrap() = Cell::note(49, 64).unwrap();
        }
    }
    let build = |id, keep| {
        let mut g = Graph::default();
        let src = if id == clock.index() {
            "globalin doubled; globalout pulse; audioin a,b; gtin gate,t; vin v;
             audioout l,r; float count; count+=gate*v;
             pulse=count+doubled+t+a+b; l=99;"
        } else if id == scale.index() {
            "globalin pulse; globalout doubled; doubled=pulse*2;"
        } else if id == last.index() {
            "lastfx a,b; globalout pulse; globalout feedback; pulse=1; feedback=a;"
        } else if id == synth.index() {
            "globalin doubled; globalout pulse; vin v; audioout l,r; aout active;
             l=doubled; r=v; pulse=77; active=1;"
        } else {
            "audioin a,b; globalin pulse; globalin feedback; globalin missing;
             audioout l,r; l=a+pulse+missing; r=b+feedback;"
        };
        g.add(src)?;
        Patch::compile_song_graph(g, 1, &[], keep)
    };
    let mut reference = Vec::new();
    let song = export::compile_with_reference(&p, build, Some(&mut |frame| reference.push(frame)))
        .unwrap();
    assert_eq!(song.voices, 2);
    let expected = [[1., 0.], [9., 2.], [25., 3.], [33., 3.]];
    assert_eq!(reference, expected);
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        for variant in export::compile_candidates_with_precision(&p, build, precision).unwrap() {
            assert_eq!(win32::render(&variant.source), expected);
        }
    }
}

// SPEC.md §12 – Exportoptimering, §11 – Globala signaler
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_reused_reader_sees_missing_then_two_distinct_publisher_instances() {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    let publisher = p.add_patch("Publisher");
    let reader = p.add_patch("Reader");
    let before = p.add_patch("Before");
    let between = p.add_patch("Between");
    let master = p.add_patch("Master");
    // The same reader runs three times with different sources. The two
    // publishers share code but only the first receives the master return.
    p.add_global(reader).unwrap();
    p.add_global(before).unwrap();
    let feedback = p.add_global(publisher).unwrap();
    p.set_global_return(feedback, Some(MASTER.index())).unwrap();
    p.add_global(reader).unwrap();
    p.add_global(between).unwrap();
    p.add_global(publisher).unwrap();
    p.add_global(reader).unwrap();
    p.configure_lane(MASTER, Some(master), None).unwrap();
    p.add_track(Track {
        label: Default::default(),
        patch: reader,
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    let sources = [
        "lastfx a,b; globalout pulse; pulse=1+a;",
        "globalin pulse; globalout snapshot; snapshot=pulse;",
        "globalin snapshot; globalout first; first=snapshot;",
        "globalin snapshot; globalout second; second=snapshot;",
        "globalin first; globalin second; globalin snapshot; audioout l,r;
         l=first+0.25; r=second+snapshot;",
    ];
    compare_compact(&p, &sources, |_| {
        [[0.25, 2.], [0.25, 2.25], [0.25, 2.25], [0.25, 2.25]]
    });
}

fn silent_publisher() -> Project {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    let publisher = p.add_patch("Publisher");
    let master = p.add_patch("Master");
    p.add_global(publisher).unwrap();
    p.configure_lane(MASTER, Some(master), None).unwrap();
    p.add_track(Track {
        label: Default::default(),
        patch: publisher,
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    p
}

// SPEC.md §12 – Exportoptimering, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_conditional_publication_preserves_state_and_random_order() {
    let sources = [
        "globalout fixed; globalout switched; float n; float discarded;
         discarded=random(); fixed=0.125; n+=1; if n==2 { switched=0.5; }",
        "globalin fixed; globalin switched; globalin missing; audioout l,r;
         l=fixed+switched+missing; r=random();",
    ];
    let mut rng = synthen::random::Random::new(1);
    let expected = [0.125, 0.625, 0.625, 0.625].map(|level| {
        rng.sample();
        [level, rng.sample()]
    });
    compare_compact(&silent_publisher(), &sources, |_| expected);
}

// SPEC.md §12 – Exportoptimering, §7 – Packningsvänlig x87-kod
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_respects_intermediate_precision_and_negative_zero() {
    let sources = [
        "globalout tick; globalout neg; float n; n+=1; tick=n; neg=-0.0;",
        "globalin tick; globalin neg; audioout l,r;
         l=(tick+16777216.0)-16777216.0; r=(1.0/neg)<0;",
    ];
    compare_compact(&silent_publisher(), &sources, |precision| {
        // Adjacent float32 values at 2^24 are two units apart.
        match precision {
            export::Precision::Float32 => [0., 2., 4., 4.],
            export::Precision::Extended => [1., 2., 3., 4.],
        }
        .map(|x| [x, 1.])
    });
}

// SPEC.md §13 – Tidig konstantvikning och färre röstplatser
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_global_readers_distinguish_zero_signs_across_republication() {
    let mut p = silent_publisher();
    let reader = p.add_patch("Inspect sign");
    let capture = p.add_patch("Capture first sign");
    let overwrite = p.add_patch("Positive zero");
    for patch in [reader, capture, overwrite, reader] {
        p.add_global(patch).unwrap();
    }
    let sources = [
        "globalout bias; bias=-0.0;",
        "globalin first; globalin sign; audioout l,r; l=first; r=sign;",
        "globalin bias; globalout sign; sign=(1.0/bias)<0;",
        "globalin sign; globalout first; first=sign;",
        "globalout bias; bias=0.0;",
    ];
    compare_compact(&p, &sources, |_| [[1., 0.]; 4]);
}

// SPEC.md §13 – Tidig konstantvikning och färre röstplatser
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_global_constant_preserves_first_sample_of_self_feedback() {
    let p = silent_publisher();
    let build = |id: usize, keep| {
        let mut graph = Graph::default();
        if id == 0 {
            graph.add("globalout fixed; fixed=0.5;")?;
        } else {
            let node = graph.add(
                "globalin fixed; in previous; out value; audioout l,r;
                                value=fixed; l=previous; r=fixed;",
            )?;
            graph.connect(node, "value", node, "previous")?;
        }
        Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)
    };
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let [base, _, _, compact] =
            export::compile_candidates_with_precision(&p, build, precision).unwrap();
        let frames = win32::render(&base.source);
        assert_eq!(frames, [[0., 0.5], [0.5, 0.5], [0.5, 0.5], [0.5, 0.5]]);
        assert_eq!(win32::render(&compact.source), frames);
    }
}

// SPEC.md §13 – Tidig konstantvikning och färre röstplatser
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_global_constant_preserves_precision_dependent_branch() {
    let sources = [
        "globalout step; step=1;",
        "globalin step; audioout l,r;
         if (step+16777216.0)-16777216.0 { l=1; } else { l=0.25; }",
    ];
    compare_compact(&silent_publisher(), &sources, |precision| match precision {
        export::Precision::Float32 => [[0.25, 0.]; 4],
        export::Precision::Extended => [[1., 0.]; 4],
    });
}

// SPEC.md §13 – Tidig konstantvikning och färre röstplatser
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_global_zero_depth_keeps_dynamic_sign() {
    let sources = [
        "globalout pulse; globalout bipolar; pulse=1-pulse; bipolar=1-2*pulse;",
        "globalin absent; globalin bipolar; audioout l,r; l=(1.0/(bipolar*absent))<0;",
    ];
    compare_compact(&silent_publisher(), &sources, |_| {
        [[1., 0.], [0., 0.], [1., 0.], [0., 0.]]
    });
}

// SPEC.md §13 – Tidig konstantvikning och färre röstplatser, §11 – Globala signaler
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_global_dead_write_retains_publication_order_at_capacity() {
    let mut p = silent_publisher();
    for label in ["Fill", "Final slot", "Overflow"] {
        let patch = p.add_patch(label);
        p.add_global(patch).unwrap();
    }
    // The disabled output still publishes initial zero at index 255.
    // Overwriting an existing name remains legal after the table is full.
    use std::fmt::Write;
    let mut fill = String::new();
    for i in 0..254 {
        write!(&mut fill, "globalout filler{i};").unwrap();
    }
    let sources = [
        "globalout mode; mode=0;",
        "globalin mode; globalin overflow; audioout l,r; l=mode; r=overflow;",
        &fill,
        "globalin mode; globalout disabled; if mode { disabled=1; }",
        "globalout overflow; globalout mode; overflow=1; mode=0.75;",
    ];
    compare_compact(&p, &sources, |_| [[0.75, 0.]; 4]);
}

fn compare_compact(
    p: &Project,
    sources: &[&str],
    expected: impl Fn(export::Precision) -> [[f32; 2]; 4],
) {
    let build = |id: usize, keep| {
        let mut graph = Graph::default();
        graph.add(sources[id])?;
        Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)
    };
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let reference = export::compile_with_precision(p, build, precision).unwrap();
        let frames = win32::render(&reference.source);
        assert_eq!(frames, expected(precision), "{precision:?}");
        let [_, _, _, compact] =
            export::compile_candidates_with_precision(p, build, precision).unwrap();
        let actual = win32::render(&compact.source);
        assert_eq!(actual.len(), frames.len());
        for (i, (a, b)) in actual.iter().zip(frames).enumerate() {
            assert_eq!(
                a.map(f32::to_bits),
                b.map(f32::to_bits),
                "{precision:?} sample {i}"
            );
        }
    }
}

// SPEC.md §11 – Globala signaler
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn global_lanes_without_notes_keep_private_state() {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    let clock = p.add_patch("Clock");
    let master = p.add_patch("Master");
    for _ in 0..2 {
        p.add_global(clock).unwrap();
    }
    p.configure_lane(MASTER, Some(master), None).unwrap();
    p.add_track(Track {
        label: Default::default(),
        patch: clock,
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    let song = export::compile(&p, |id, keep| {
        let mut g = Graph::default();
        g.add(if id == clock.index() {
            "globalout tick; float n; n+=1; tick=n;"
        } else {
            "globalin tick; audioout l,r; r=tick;"
        })?;
        Patch::compile_song_graph(g, 1, &[], keep)
    })
    .unwrap();
    assert_eq!(
        win32::render(&song.source),
        [[0., 1.], [0., 2.], [0., 3.], [0., 4.]]
    );
}

// SPEC.md §10 – Audio Input och föregående utgång, §4 – Effect lanes och sends
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn bounded_fx_history_does_not_change_raw_delayed_sends() {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    let source = p.add_patch("Self send");
    let sink = p.add_patch("Return");
    let lane = p.add_lane();
    p.add_track(Track {
        label: Default::default(),
        patch: source,
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    p.configure_lane(lane, Some(source), Some(lane)).unwrap();
    p.configure_lane(MASTER, Some(sink), None).unwrap();
    let render = |project: &Project| {
        let mut reference = Vec::new();
        let song = export::compile_with_reference(
            project,
            |id, keep| {
                let mut g = Graph::default();
                g.add(if id == source.index() {
                    "audioin a,b; audioout l,r; int n; n+=1;
                     if n==1 { l=2; r=b/b; } else { l=a*0.25; r=-0.5; }"
                } else {
                    "lastfx a,b; audioout l,r; l=a; r=b;"
                })?;
                Patch::compile_song_graph(g, 1, &[], keep)
            },
            Some(&mut |frame| reference.push(frame)),
        )
        .unwrap();
        let native = win32::render(&song.source);
        assert_eq!(native, reference);
        native
    };
    assert_eq!(render(&p), [[0., 0.]; 4]);
    p.set_lane_return(0, Some(lane.index())).unwrap();
    assert_eq!(render(&p), [[0., 0.], [1., 0.], [0.5, -0.5], [0.125, -0.5]]);
}

// SPEC.md §10 – Audio Input och föregående utgång, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn voice_feedback_releases_and_resets_without_an_explicit_trigger_reader() {
    let mut p = Project::new(1, 60, 1, 8).unwrap();
    let patch = p.add_patch("Feedback");
    p.add_track(Track {
        label: Default::default(),
        patch,
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    for row in [0, 5] {
        *p.cell_mut(pattern, 0, row).unwrap() = Cell::note(49, 128).unwrap();
    }
    *p.cell_mut(pattern, 0, 3).unwrap() = Cell::OFF;
    let mut reference = Vec::new();
    let song = export::compile_with_reference(
        &p,
        |_, keep| {
            let mut g = Graph::default();
            g.add("lastvoice a,b; audioout l,r; l=0.5+a*0.5; r=b-0.75;")?;
            Patch::compile_song_graph(g, 1, &[], keep)
        },
        Some(&mut |frame| reference.push(frame)),
    )
    .unwrap();
    assert_eq!(song.voices, 1);
    let expected = [
        [0.5, -0.75],
        [0.75, -1.5],
        [0.875, -1.75],
        [0.9375, -1.75],
        [0., 0.],
        [0.5, -0.75],
        [0.75, -1.5],
        [0.875, -1.75],
    ];
    assert_eq!(reference, expected);
    assert_eq!(win32::render(&song.source), expected);
}

// SPEC.md §10 – Audio Input och föregående utgång, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn previous_outputs_follow_sections_and_stay_frozen_through_master() {
    let mut p = Project::new(1, 60, 1, 8).unwrap();
    let patch = p.add_patch("Strings");
    let effect = p.add_patch("Body");
    let body = p.add_lane();
    let empty = p.add_lane();
    p.configure_lane(body, Some(effect), Some(MASTER)).unwrap();
    p.configure_lane(empty, None, Some(body)).unwrap();
    p.configure_lane(MASTER, Some(effect), None).unwrap();
    for destination in [MASTER, empty, body] {
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination,
        })
        .unwrap();
    }
    p.set_track_return(1, Some(MASTER.index())).unwrap();
    p.set_track_return(2, Some(empty.index())).unwrap();
    p.set_lane_return(body.index(), Some(body.index())).unwrap();
    p.set_lane_return(MASTER.index(), Some(body.index()))
        .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    for track in [1, 2] {
        for row in [0, 1, 5] {
            *p.cell_mut(pattern, track, row).unwrap() = Cell::note(49, 128).unwrap();
        }
    }
    let build = |id, keep| {
        let mut g = Graph::default();
        if id == patch.index() {
            let shared = g.add("lasttrack a,b; lastfx x,y; out u; out v; u=a+x; v=b+y;")?;
            g.set_global(shared, true)?;
            let local = g.add(
                "in i; in j; lastvoice a,b; gtin gate,t; audioout l,r;
                l=gate*t*0.125+a*0.5+i*0.125; r=b*0.5+j*0.25-l*0.5;",
            )?;
            g.connect(shared, "u", local, "i")?;
            g.connect(shared, "v", local, "j")?;
        } else {
            g.add(
                "audioin i,j; lastfx a,b; lastvoice x,y; lasttrack u,v; audioout l,r;
                l=i+a*0.125+x*0.25+u; r=j+b*0.25+y*0.125+v;",
            )?;
        }
        Patch::compile_song_graph(g, 1, &[], keep)
    };
    let mut reference = Vec::new();
    let song = export::compile_with_reference(&p, build, Some(&mut |frame| reference.push(frame)))
        .unwrap();
    assert_eq!(song.voices, 2);
    assert_eq!(reference[0], [0.25, -0.125]);
    for variant in export::compile_variants(&p, build).unwrap() {
        assert_eq!(win32::render(&variant.source), reference);
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn factory_sources_with_ad_and_pan_match_stack_render() {
    for source in [
        include_str!("../src/designer/model/white_noise.dsp"),
        include_str!("../src/designer/model/pink_noise.dsp"),
        include_str!("../src/designer/model/brown_noise.dsp"),
        include_str!("../src/designer/model/fm_operator.dsp"),
        include_str!("../src/designer/model/supersaw.dsp"),
        include_str!("../src/designer/model/karplus_strong.dsp"),
    ] {
        let sine = source == include_str!("../src/designer/model/fm_operator.dsp");
        compare_graph_with_error(
            |keep| {
                let mut g = Graph::default();
                let src = g.add(source).unwrap();
                let env = g.add(include_str!("../src/designer/model/ad.dsp")).unwrap();
                let mul = g.add("in a; in b; out v; v=a*b;").unwrap();
                let pan = g
                    .add(include_str!("../src/designer/model/pan.dsp"))
                    .unwrap();
                let out = g.add("in x; in y; audioout a,b; a=x; b=y;").unwrap();
                g.connect(src, "value", mul, "a").unwrap();
                g.connect(env, "value", mul, "b").unwrap();
                g.connect(mul, "v", pan, "x").unwrap();
                g.connect(pan, "left", out, "x").unwrap();
                g.connect(pan, "right", out, "y").unwrap();
                Patch::compile_song_graph(g, RATE, &[(pan, "pan", 50.)], keep).unwrap()
            },
            None,
            if sine { 0.000002 } else { 0. },
        );
    }
}

// SPEC.md §10 – Stereo, filter och dynamik, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn stereo_filters_and_dynamics_match_stack_render() {
    for (name, source, settings, tolerance) in [
        (
            "Chorus",
            include_str!("../src/designer/model/chorus.dsp"),
            &[][..],
            0.00002,
        ),
        (
            "Flanger",
            include_str!("../src/designer/model/flanger.dsp"),
            &[],
            0.00002,
        ),
        (
            "Phaser",
            include_str!("../src/designer/model/phaser.dsp"),
            &[],
            0.000002,
        ),
        (
            "Comb Filter",
            include_str!("../src/designer/model/comb_filter.dsp"),
            &[],
            0.,
        ),
        (
            "EQ",
            include_str!("../src/designer/model/eq.dsp"),
            &[(1, "low", 3.), (1, "mid", -6.), (1, "high", 2.)],
            0.,
        ),
        (
            "Compressor",
            include_str!("../src/designer/model/compressor.dsp"),
            &[(1, "threshold", 20.)],
            0.,
        ),
        (
            "Limiter",
            include_str!("../src/designer/model/limiter.dsp"),
            &[(1, "ceiling", 40.)],
            0.,
        ),
    ] {
        eprintln!("{name}");
        render_effect(source, settings, tolerance);
    }
}

fn render_effect(source: &str, controls: &[(usize, &str, f32)], tolerance: f32) -> String {
    compare_graph_with_error(
        |keep| {
            let mut g = Graph::default();
            let input = g
                .add("out x; out y; float t; t+=0.0625; if t>=1 { t=0; } x=t-0.501; y=0.25-t;")
                .unwrap();
            let fx = g.add(source).unwrap();
            let output = g.add("in x; in y; audioout a,b; a=x; b=y;").unwrap();
            for (name, port, result) in [("x", "l", "left"), ("y", "r", "right")] {
                g.connect(input, name, fx, port).unwrap();
                g.connect(fx, result, output, name).unwrap();
            }
            Patch::compile_song_graph(g, RATE, controls, keep).unwrap()
        },
        None,
        tolerance,
    )
}

// SPEC.md §10 – Distortion och digitala effekter, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn factory_effects_match_stereo_stack_render() {
    let dist = include_str!("../src/designer/model/distortion.dsp");
    for (source, controls) in [
        (dist, &[(1, "mode", 0.)][..]),
        (dist, &[(1, "mode", 1.)]),
        (dist, &[(1, "mode", 2.)]),
        (dist, &[(1, "mode", 3.)]),
        (dist, &[(1, "mode", 4.)]),
        (include_str!("../src/designer/model/bit_reducer.dsp"), &[]),
        (
            include_str!("../src/designer/model/decimator.dsp"),
            &[(1, "rate", 3000.)],
        ),
        (include_str!("../src/designer/model/wavefolder.dsp"), &[]),
        (include_str!("../src/designer/model/saturator.dsp"), &[]),
        (include_str!("../src/designer/model/dc_blocker.dsp"), &[]),
    ] {
        let asm = render_effect(source, controls, 0.);
        if source == dist {
            // Only Foldback needs fract.
            assert_eq!(asm.contains("%define USE_FRACT 1"), controls[0].2 == 3.);
        }
    }
}

// SPEC.md §10 – Voice och Global, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn global_buffer_is_shared_and_local_buffers_keep_their_own_initial_values() {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    let patch = p.add_patch("Buffer");
    p.add_track(Track {
        label: Default::default(),
        patch,
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    for row in [0, 1] {
        *p.cell_mut(pattern, 0, row).unwrap() = Cell::note(49, 128).unwrap();
    }
    let render = |size| {
        let last = size - 1;
        let song = export::compile(&p, |_, keep| {
            let mut g = Graph::default();
            let global = g.add(&format!(
                "out y; float buf[{size}]=10; buf[{last}]+=1; y=buf[{last}];"
            ))?;
            g.set_global(global, true)?;
            let sink = g.add(
                "gtin gate,t; in x; audioout l,r; aout active;
                              float a[3]=3; a[2]+=1; l=x; r=a[2]; active=gate;",
            )?;
            g.connect(global, "y", sink, "x")?;
            Patch::compile_song_graph(g, 1, &[], keep)
        })
        .unwrap();
        assert_eq!(song.voices, 2);
        assert_eq!(
            win32::render(&song.source),
            [[11., 4.], [24., 9.], [13., 5.], [14., 6.]]
        );
        song.source
            .lines()
            .find_map(|s| s.strip_prefix("%define VOICE_WORDS "))
            .unwrap()
            .parse::<usize>()
            .unwrap()
    };
    assert_eq!(render(2048) - render(1024), 1024);
}

// SPEC.md §10 – Voice och Global, §6 – DSP-språk, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn global_random_on_silent_track_precedes_master_with_its_own_state() {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    let patch = p.add_patch("Common");
    p.add_track(Track {
        label: Default::default(),
        patch,
        destination: MASTER,
    })
    .unwrap();
    p.configure_lane(MASTER, Some(patch), None).unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    let build = |_, keep| {
        let mut g = Graph::default();
        let global = g
            .add("out draw; out tick; draw=random(); tick=tick+1;")
            .unwrap();
        g.set_global(global, true).unwrap();
        let sink = g.add("in a; in b; audioout l,r; l=a; r=b;").unwrap();
        g.connect(global, "draw", sink, "a").unwrap();
        g.connect(global, "tick", sink, "b").unwrap();
        Patch::compile_song_graph(g, 1, &[], keep)
    };
    let song = export::compile_scoped(&p, build, export::Precision::Float32, |_| true).unwrap();
    let mut reference = Vec::new();
    let checked = export::compile_scoped_with_reference(
        &p,
        build,
        |_| true,
        Some(&mut |frame| reference.push(frame)),
    )
    .unwrap();
    assert_eq!(song.source, checked.source);
    let mut rng = synthen::random::Random::new(1);
    let expected = [1., 2., 3., 4.].map(|tick| {
        rng.sample();
        [rng.sample(), tick]
    });
    assert_eq!(reference, expected);
    assert_eq!(win32::render(&song.source), expected);
}

// SPEC.md §10 – Voice och Global, §7 – Win32-spelare med x87
// SPEC.md §19.3 – Verifiering
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn global_clock_runs_before_overlapping_notes_and_during_silence() {
    let mut p = Project::new(1, 60, 1, 8).unwrap();
    let patch = p.add_patch("Clock");
    p.add_track(Track {
        label: Default::default(),
        patch,
        destination: MASTER,
    })
    .unwrap();
    let pattern = p.add_pattern(Default::default());
    p.append(pattern).unwrap();
    for row in [1, 2, 6] {
        *p.cell_mut(pattern, 0, row).unwrap() = Cell::note(49, 128).unwrap();
    }
    *p.cell_mut(pattern, 0, 3).unwrap() = Cell::OFF;
    let build = |_, keep| {
        let mut g = Graph::default();
        let voice = g
            .add("gtin gate,t; in x; audioout l,r; aout active; l=x; r=x; active=gate;")
            .unwrap();
        let clock = g.add("out y; y=y+1;").unwrap();
        g.set_global(clock, true).unwrap();
        g.connect(clock, "y", voice, "x").unwrap();
        Patch::compile_song_graph(g, 1, &[], keep)
    };
    let orders =
        export::compile_opcode_orders(&p, build, export::Precision::Float32, |_| true).unwrap();
    assert_eq!(orders.len(), 3);
    let expected = [0., 2., 6., 4., 0., 0., 7., 8.].map(|v: f32| [v.to_bits(); 2]);
    for (variants, previous) in orders {
        for song in variants.into_iter().chain(previous) {
            assert_eq!(song.voices, 2);
            let pcm = win32::render(&song.source);
            let bits: Vec<_> = pcm
                .into_iter()
                .map(|frame| frame.map(f32::to_bits))
                .collect();
            assert_eq!(bits, expected);
        }
    }
}

// SPEC.md §5 – Oscillator och kompakt ADSR, §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn oscillator_waveforms_and_sync_match_native_player() {
    for wave in 2..=6 {
        compare_graph(
            |keep| {
                let mut g = Graph::default().with_bpm(137);
                let osc = g
                    .add(include_str!("../src/designer/model/osc.dsp"))
                    .unwrap();
                let sink = g.add("in x; audioout l,r; l=x; r=x;").unwrap();
                g.connect(osc, "value", sink, "x").unwrap();
                Patch::compile_song_graph(
                    g,
                    RATE,
                    &[
                        (osc, "mode", 2.),
                        (osc, "division", 5.),
                        (osc, "wave", wave as f32),
                        (osc, "start", 0.375),
                        (osc, "width", 0.25),
                    ],
                    keep,
                )
                .unwrap()
            },
            None,
        );
    }
}

// SPEC.md §7 – Återanvändning av DSP-kod, Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_routine_keeps_independent_history_and_random_draws() {
    fn stereo(keep: bool) -> Patch {
        let code = "out y; float history[4]; float sum; int pos;
            sum=0;
            for i in 0..4 {
                if history[i]>0.5 {
                    sum+=history[i]*0.25;
                } else {
                    sum-=history[i]*0.125;
                }
            }
            sum=sum*0.25+history[0]*0.5;
            sum=sum*0.25+history[1]*0.5;
            sum=sum*0.25+history[2]*0.5;
            sum=sum*0.25+history[3]*0.5;
            sum=sum*0.25+history[pos]*0.5;
            history[pos]=random();
            if history[pos]>0.5 {
                y=sum+history[pos]+y*0.25;
            } else {
                y=sum-history[pos]+y*0.5;
            }
            pos+=1;
            if pos>=4 { pos=0; }";
        let mut graph = Graph::default();
        let left = graph.add(code).unwrap();
        let right = graph
            .add(&format!(
                "// Right channel\n{}",
                code.replace("history", "delay")
            ))
            .unwrap();
        let sink = graph
            .add("in a; in b; audioout l,r; l=a+a; r=b+b;")
            .unwrap();
        graph.connect(left, "y", sink, "a").unwrap();
        graph.connect(right, "y", sink, "b").unwrap();
        Patch::compile_song_graph(graph, RATE, &[], keep).unwrap()
    }

    let mut project = Project::new(RATE, 120, 4, 4).unwrap();
    let patch = project.add_patch("stereo");
    project
        .add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
    let pattern = project.add_pattern(Default::default());
    let note = Cell::note(49, 128).unwrap();
    *project.cell_mut(pattern, 0, 0).unwrap() = note;
    project.append(pattern).unwrap();
    let song = export::compile(&project, |_, keep| Ok(stereo(keep))).unwrap();
    // One shared producer, the stereo sink and the Master pass-through.
    assert_eq!(song.source.matches("%define OP_NODE_").count(), 3);
    let actual = win32::render(&song.source);
    let reference = stereo(true);
    let mut pool = Pool::from_stack_with_seed(&reference, song.voices, 1).unwrap();
    pool.row(note);
    assert_eq!(actual.len(), 4000);
    for (i, frame) in actual.into_iter().enumerate() {
        assert_eq!(frame, pool.sample(), "sample {i}");
    }
}

// SPEC.md §6 – DSP-språk och §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn fixed_phase_and_exact_fract_are_independent() {
    let asm = compare_graph(
        |keep| {
            patch(
                "nin n; float x; audioout l,r; x -= n*0.003; l=afract(x); r=afract(x*0.0000000001);",
                keep,
            )
        },
        None,
    );
    assert!(asm.contains("%define USE_AFRACT 1"));
    assert!(!asm.contains("%define USE_FRACT 1"));
    compare(
        "nin n; float x; audioout l,r; x+=1; l=afract(x*0.000000000116415321826934814453125); r=fract(-n/3.0);",
        None,
    );
}

// SPEC.md §6 – Heltalsfas och §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn integer_phase_reverses_wraps_and_modulates() {
    compare(
        "int p; int q; nin n; vin v; gtin g,t; audioout l,r;
        if g && t { p=phaseadd(0, random()); }
        p=phaseadd(p,-n/512.0); q=phaseadd(p,v*3.0);
        l=phasesquare(p)+phasetri(q); r=phasefloat(p)+phasesaw(q);",
        None,
    );
    compare(
        "int p; audioout l,r; p=phaseadd(p,0.25);
        l=phasesin(p); r=phasefloat(phaseadd(p,-0.5));",
        None,
    );
}

// SPEC.md §6 – Heltalsfas och §7 – Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn phase_store_accepts_a_linked_step_without_fusing_nested_additions() {
    let asm = compare_graph(
        |keep| {
            let mut graph = Graph::default();
            let step = graph.add("nin n; out y; y=n/256.0;").unwrap();
            let osc = graph
                .add(
                    "in a; int p; audioout l,r;
                p=phaseadd(p,a); l=phasefloat(p);
                p=phaseadd(phaseadd(p,-0.75),0.125); r=phasesaw(p);",
                )
                .unwrap();
            graph.connect(step, "y", osc, "a").unwrap();
            Patch::compile_song_graph(graph, RATE, &[], keep).unwrap()
        },
        None,
    );
    assert!(asm.contains("; stack links: 1"));
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn floating_zero_sign_survives_neutral_arithmetic() {
    compare(
        "vin v; float x; audioout l,r; x=v*(-0.0); l=(1.0/(x*1.0))<0; r=(1.0/(x+0.0))<0;",
        None,
    );
}

fn patch(source: &str, keep_random: bool) -> Patch {
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    Patch::compile_song_graph(graph, RATE, &[], keep_random).unwrap()
}

// Each tracker row is a fractional number of samples. Two patterns differ
// in their need for velocity data and the first pattern is played twice.
fn compare(instrument: &str, fx: Option<&str>) {
    compare_graph(|keep| patch(instrument, keep), fx);
}

fn compare_graph(instrument: impl Fn(bool) -> Patch, fx: Option<&str>) -> String {
    compare_graph_with_error(instrument, fx, 0.)
}

fn compare_graph_with_error(
    instrument: impl Fn(bool) -> Patch,
    fx: Option<&str>,
    tolerance: f32,
) -> String {
    let mut peak = 0f32;
    let mut project = Project::new(RATE, 137, 32, 4).unwrap();
    let id = project.add_patch("instrument");
    let destination = if fx.is_some() {
        let effect = project.add_patch("effect");
        let lane = project.add_lane();
        project
            .configure_lane(lane, Some(effect), Some(MASTER))
            .unwrap();
        lane
    } else {
        MASTER
    };
    project
        .add_track(Track {
            label: Default::default(),
            patch: id,
            destination,
        })
        .unwrap();
    let a = project.add_pattern(Default::default());
    let b = project.add_pattern(Default::default());
    *project.cell_mut(a, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    *project.cell_mut(a, 0, 2).unwrap() = Cell::note(58, 128).unwrap();
    *project.cell_mut(a, 0, 3).unwrap() = Cell::OFF;
    *project.cell_mut(b, 0, 0).unwrap() = Cell::note(50, 65).unwrap();
    *project.cell_mut(b, 0, 1).unwrap() = Cell::OFF;
    for id in [a, b, a] {
        project.append(id).unwrap();
    }
    let song = export::compile(&project, |i, keep| {
        Ok(if i == 0 {
            instrument(keep)
        } else {
            patch(fx.unwrap(), keep)
        })
    })
    .unwrap();
    let actual = win32::render(&song.source);
    let instrument = instrument(true);
    let mut pool = Pool::from_stack_with_seed(&instrument, song.voices, 1).unwrap();
    let effect = fx.map(|src| patch(src, true));
    let mut lane = effect.as_ref().map(|p| p.voice_with_seed(1));
    let mut sample = 0;
    let mut row = 0;
    for &id in project.sequence() {
        for &cell in project.pattern(id).unwrap().column(0).unwrap() {
            pool.row(cell);
            row += 1;
            let end = project.sample_at_row(row).unwrap() as usize;
            while sample < end {
                let mut expected = pool.sample();
                if let Some(fx) = &mut lane {
                    expected = fx.process(&mut Frame {
                        audio: expected,
                        gate: true,
                        velocity: 1.,
                        ..Default::default()
                    });
                }
                for (a, b) in actual[sample].into_iter().zip(expected) {
                    let error = (a - b).abs();
                    assert!(
                        error <= tolerance,
                        "sample {sample}, row {}: {a} vs {b}",
                        row - 1
                    );
                    peak = peak.max(error);
                }
                sample += 1;
            }
        }
    }
    assert_eq!(actual.len(), sample);
    if tolerance > 0. {
        eprintln!("Peak absolute Win32 sample error: {peak:e}");
    }
    song.source
}

// SPEC.md §7 – Återanvändning av DSP-kod, Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_node_reads_signed_normalized_operands_per_instance() {
    for (reads, left, right) in [
        (0, "v*1.0", "v*1.0"),
        (0, "v*1.0", "v*0.25"),
        (0, "v*0.25", "v*0.25"),
        (1, "v*(-0.5)", "v*0.25"),
        (2, "v*(-1.0)+0.25", "v*0.25+0.5"),
    ] {
        let asm = compare_graph(
            |keep| {
                let mut graph = Graph::default();
                let left = graph.add(&format!("vin v; out y; y={left};")).unwrap();
                let right = graph.add(&format!("vin v; out y; y={right};")).unwrap();
                // Repeated reads keep both producers in the same storage mode.
                let sink = graph
                    .add("in a; in b; audioout l,r; l=a+a; r=b+b;")
                    .unwrap();
                graph.connect(left, "y", sink, "a").unwrap();
                graph.connect(right, "y", sink, "b").unwrap();
                Patch::compile_song_graph(graph, RATE, &[], keep).unwrap()
            },
            None,
        );
        // SPEC.md §7 – Gemensam patchström och sektioner
        assert_eq!(asm.matches("    syn_normalized ").count(), reads);
        assert_eq!(asm.contains("%define USE_SCALE 1"), reads > 0);
        assert_eq!(asm.contains("%define USE_NORMALIZED 1"), reads > 1);
        // Both gains use one routine, plus the stereo sink and Master.
        assert_eq!(asm.matches("%define OP_NODE_").count(), 3);
    }
}

// SPEC.md §7 – Återanvändning av DSP-kod, Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn single_use_product_preserves_rounding_across_node_calls() {
    let asm = compare_graph(
        |keep| {
            let mut graph = Graph::default();
            let pitch = graph.add("nin n; out y; y=n/3.0;").unwrap();
            let level = graph.add("vin v; out y; y=v/7.0;").unwrap();
            let mul = graph.add("in a; in b; out y; y=a*b;").unwrap();
            let sink = graph.add("in x; audioout l,r; l=x; r=0;").unwrap();
            graph.connect(pitch, "y", mul, "a").unwrap();
            graph.connect(level, "y", mul, "b").unwrap();
            graph.connect(mul, "y", sink, "x").unwrap();
            Patch::compile_song_graph(graph, RATE, &[], keep).unwrap()
        },
        None,
    );
    assert!(asm.contains("; stack links: 3\n"));
}

// SPEC.md §7 – NASM-data för en låt, Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn typed_initial_values_and_active_or_survive_overlapping_releases() {
    // Only the first node holds the voice while gated. Only the second
    // holds it during release. The final sample still has nonzero audio.
    compare_graph(
        |keep| {
            let mut graph = Graph::default();
            let held = graph
                .add(
                    "gtin g,t; aout held; audioout l,r;
                int count=16777217; int taps[3]=-7; float weights[4]=0.125;
                held=g;
                l=float(count-16777216+taps[0]+taps[1]+taps[2]);
                r=weights[0]+weights[1]+weights[2]+weights[3];
                count+=1; taps[2]+=1; weights[3]+=0.125;",
                )
                .unwrap();
            let released = graph
                .add(
                    "gtin g,t; aout tail; int remaining;
                if t { remaining=3; } else { remaining=max(0,remaining-1); }
                tail=remaining>0;
                if g { tail=0; }",
                )
                .unwrap();
            graph.select_active(held, true).unwrap();
            graph.select_active(released, true).unwrap();
            Patch::compile_song_graph(graph, RATE, &[], keep).unwrap()
        },
        Some(
            "audioin a,b; audioout l,r; int offset=-9; float buf[3]=0.25;
              l=a+float(offset); r=b+buf[2]; offset+=1; buf[2]=buf[0]+buf[1];",
        ),
    );
}

// SPEC.md §7 – Win32-spelare med x87, §3 – Gemensam kapacitet och round-robin
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn timing_velocity_releases_and_stereo_fx() {
    compare(
        "nin n; vin v; gtin g,t; audioout l,r; aout active; int tail;
        if t { tail=3; } else { tail=max(0,tail-1); }
        active=g || tail>0;
        l=n+v; r=g-t;",
        Some(
            "audioin a,b; audioout l,r;
        float buf[3]=0.5; int pos;
        l=b; r=buf[pos]; buf[pos]=a;
        pos+=1; if pos>=3 { pos=0; }",
        ),
    );
}

// SPEC.md §7 – Storleksoptimering av Win32-exporten, §6 – DSP-språk
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn nan_and_signed_zero_in_logic_branches_and_extrema() {
    compare(
        "nin n; audioout l,r; float z; float x; int flags;
         z=-(n-n); x=z/z;
         flags=(!x)+2*(!z)+4*(x && n)+8*(z || x)+16*(x > z)+32*(x >= z);
         if x { flags+=64; }
         if !z { flags+=128; }
         if x && n { flags+=256; }
         if x || z { flags+=512; }
         if z && x { flags+=1024; }
         if z || z { flags+=2048; }
         l=float(flags)+min(x,n)+max(n,x);
         r=min(n,x)+max(x,n)+float((x!=x)+(x==z)*2);",
        None,
    );
    compare(
        "nin n; audioout l,r; float z; int i; int j;
         z=n-n; i=int(n)-50; j=-2147483647-1;
         l=float((1.0/min(-z,n)<0)+(1.0/max(-n,z)>0)*2);
         r=float(min(i,0)+max(0,i)+(i && j)+(i || j));
         if i>=0 { r+=4; }
         if i!=0 { r+=8; }",
        None,
    );
}

// SPEC.md §7 – Storleksoptimering av Win32-exporten
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn relative_array_writes_and_wrapping_counters() {
    let source = "nin n; gtin g,t; audioout l,r; float buf[3]; int a=2147483647;
        int b; int i;
        if g && t { b=-2147483647-1; a+=1; b-=1; }
        i=int(n)-49;
        buf[i]=n/3.0;
        buf[i-4]=n*n;
        l=buf[i]+float(a<0);
        r=buf[i-4]+float(b>0);";
    let asm = compare_graph(|keep| patch(source, keep), None);
    assert!(!asm.contains("array_layout:"));
}

// SPEC.md §7 – Win32-spelare med x87, §6 – Typer, arrayer, loopar och funktioner
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn precision_loops_and_bounds() {
    compare(
        "nin n; audioout l,r; int x=16777217; int buf[3]=2; int i0; int total;
        total=0;
        for i in 0..3 { total+=buf[i]; buf[2-i]+=1; }
        i0=int(n)-200; buf[i0]=7;
        x+=1; l=float(x-16777216+buf[i0]); r=float((-total)/3)+fract(-0.25*n);",
        None,
    );
}

// SPEC.md §7 – Win32-spelare med x87, Slump och OSC i stackspelaren
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_random_stream_across_overlapping_notes() {
    compare(
        "gtin g,t; audioout l,r; l=random(); if t {r=random();} else {r=-l;}",
        None,
    );
}

// SPEC.md §7 – Win32-spelare med x87, §4 – Effect lanes och sends
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_patch_and_master_draw_from_one_stream_even_on_silent_rows() {
    let mut project = Project::new(RATE, 120, 4, 4).unwrap();
    let synth = project.add_patch("synth");
    let master = project.add_patch("master");
    project.configure_lane(MASTER, Some(master), None).unwrap();
    for _ in 0..2 {
        project
            .add_track(Track {
                label: Default::default(),
                patch: synth,
                destination: MASTER,
            })
            .unwrap();
    }
    let pattern = project.add_pattern(Default::default());
    for track in 0..2 {
        *project.cell_mut(pattern, track, track).unwrap() = Cell::note(49, 128).unwrap();
        *project.cell_mut(pattern, track, track + 2).unwrap() = Cell::OFF;
    }
    project.append(pattern).unwrap();
    let song = export::compile(&project, |i, keep| {
        let code = if i == 0 {
            "gtin g,t; audioout l,r; aout active; active=g; if g {l=random();} else {l=0;} r=0;"
        } else {
            "audioin a,b; audioout l,r; l=a; r=random();"
        };
        Ok(patch(code, keep))
    })
    .unwrap();
    let actual = win32::render(&song.source);
    let mut rng = synthen::random::Random::new(1);
    // At 8 kHz, 120 BPM and four rows per beat each row lasts 1000 samples.
    assert_eq!(actual.len(), 4000);
    for (i, frame) in actual.into_iter().enumerate() {
        let voices = [1, 2, 1, 0][i / 1000];
        let left: f32 = (0..voices).map(|_| rng.sample()).sum();
        assert_eq!(frame, [left, rng.sample()], "sample {i}");
    }
}

// SPEC.md §7 – Återanvändning av DSP-kod, Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn extended_dispatch_crosses_the_byte_boundary() {
    let asm = compare_graph(
        |keep| {
            let mut graph = Graph::default();
            for mask in 0..256 {
                let mut expr = String::from("n");
                for bit in 0..8 {
                    let op = if mask & (1 << bit) == 0 { "+" } else { "-" };
                    expr = format!("({expr}{op}n)");
                }
                graph
                    .add(&format!("nin n; audioout l,r; l={expr}; r=0;"))
                    .unwrap();
            }
            Patch::compile_song_graph(graph, RATE, &[], keep).unwrap()
        },
        None,
    );
    assert!(asm.contains("%define OP_NODE_255 256\n"));
}

// SPEC.md §7 – Återanvändning av DSP-kod, Win32-spelare med x87
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_routine_can_forward_or_store_its_result() {
    let asm = compare_graph(
        |keep| {
            let mut graph = Graph::default();
            let a = graph.add("vin v; out y; y=v*0.125;").unwrap();
            let b = graph.add("vin v; out y; y=v*0.75;").unwrap();
            let sink = graph.add("in a; in b; audioout l,r; l=a; r=b+b;").unwrap();
            graph.connect(a, "y", sink, "a").unwrap();
            graph.connect(b, "y", sink, "b").unwrap();
            Patch::compile_song_graph(graph, RATE, &[], keep).unwrap()
        },
        None,
    );
    assert_eq!(asm.matches("%define OP_NODE_").count(), 3);
    assert!(asm.contains("; stack links: 1\n"));
}
