//! SPEC.md §36.3 – Förstudie av gemensam FX-patch
//! SPEC.md §38.3 – Ljudväg och export
//! Compare production input bindings with the earlier test-only lowerings.
use synthen::{
    cell::Cell,
    export,
    project::{FxInput, MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

const RATE: u32 = 48000;
const LEVELS: [u8; 4] = [32, 64, 16, 48];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    Serial,
    Parallel,
    Feedback,
}
const CASES: [Case; 3] = [Case::Serial, Case::Parallel, Case::Feedback];

// SPEC.md §35.6 – Kanalhantering och summering
// Stereo sources 0/1 feed a mono bus. Mono source 2 and stereo source 3
// feed the stereo bus. In the serial case all tracks feed the same pair.
fn voice(track: usize, slots: bool) -> String {
    let (a, b) = if track == 2 {
        ("pulse", "pulse")
    } else {
        ("pulse", "pulse*0.5")
    };
    let send = if !slots {
        format!("l={a}; r={b};")
    } else if track < 2 {
        format!("room+=({a}+{b})*0.5;")
    } else {
        format!("wideL+={a}; wideR+={b};")
    };
    let ports = if slots { "" } else { "audioout l,r;" };
    format!("{ports} vin vel; gtin gate,t; float pulse; pulse=vel*t; {send}")
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Routing {
    Lanes,
    PerVoice,
    Prototype,
    Shared,
}

fn render(case: Case, routing: Routing) -> (String, Vec<[f32; 2]>) {
    let mut p = Project::new(RATE, 60, 1, 4).unwrap();
    let split = case != Case::Serial;
    let shared = routing != Routing::Lanes;
    let slots = routing == Routing::PerVoice && split;
    let bound = routing == Routing::Shared && split;
    let post_mix = routing == Routing::Prototype;
    if routing == Routing::Shared {
        p.enable_shared_fx();
    }
    if bound {
        p.set_fx_inputs(vec![FxInput {
            id: 7,
            name: "Room".into(),
            mono: true,
        }])
        .unwrap();
    } else if post_mix {
        // A read-only accum would be folded away before our external send is
        // installed. Reserve one scalar beside lane_inputs and clear it below.
        p.set_project_code("global float room;".into()).unwrap();
    } else if slots {
        p.set_project_code("accum float room; accum float wideL; accum float wideR;".into())
            .unwrap();
    }
    let mut nodes: Vec<String> = Vec::new();
    let mut add = |p: &mut Project, name: &str, code: String| {
        let id = p.add_patch(name);
        assert_eq!(id.index(), nodes.len());
        nodes.push(code);
        id
    };
    let room = if shared { MASTER } else { p.add_lane() };
    let wide = if shared { MASTER } else { p.add_lane() };
    for track in 0..4 {
        let patch = add(&mut p, "Voice", voice(track, slots));
        p.add_track(Track {
            patch,
            destination: if split && track >= 2 { wide } else { room },
            label: Default::default(),
        })
        .unwrap();
        if bound && track < 2 {
            p.set_track_input(track, 7).unwrap();
        }
    }
    let feedback = case == Case::Feedback;
    let master = if !shared {
        let a = if !split {
            "audioin a,b; audioout l,r; l=a*0.5; r=b*0.5;"
        } else if feedback {
            "audioin a,b; lastfx x,y; audioout l,r; l=(a+b)*0.25+x*0.5; r=l;"
        } else {
            "audioin a,b; audioout l,r; l=(a+b)*0.25; r=l;"
        };
        let first = add(&mut p, "Room", a.into());
        let second = add(
            &mut p,
            "Wide",
            "audioin a,b; audioout l,r; l=b; r=a*0.5;".into(),
        );
        p.configure_lane(room, Some(first), Some(if split { MASTER } else { wide }))
            .unwrap();
        p.configure_lane(wide, Some(second), Some(MASTER)).unwrap();
        if feedback {
            p.set_lane_return(room.index(), Some(room.index())).unwrap();
        }
        "audioin a,b; audioout l,r; l=a*0.5; r=b*0.5;"
    } else if !split {
        "audioin a,b; audioout l,r; l=b*0.5*0.5; r=a*0.5*0.5*0.5;"
    } else if feedback {
        "float last; audioout l,r; last=room*0.5+last*0.5; l=(last+wideR)*0.5; r=(last+wideL*0.5)*0.5;"
    } else {
        "audioout l,r; l=(room*0.5+wideR)*0.5; r=(room*0.5+wideL*0.5)*0.5;"
    };
    let master = if bound {
        format!("in room; audioin wideL,wideR; {master}")
    } else if post_mix {
        format!("audioin wideL,wideR; {master}")
    } else {
        master.into()
    };
    let fx = add(&mut p, "Master", master);
    p.configure_lane(MASTER, Some(fx), None).unwrap();
    let pattern = p.add_pattern(Default::default());
    for (i, v) in LEVELS.into_iter().enumerate() {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, v).unwrap();
    }
    p.append(pattern).unwrap();
    let mut frames = Vec::new();
    let song = export::compile_with_reference(
        &p,
        |id, keep| {
            let mut g = Graph::default();
            let node = g.add_project(p.project_code(), &nodes[id])?;
            if bound && id == fx.index() {
                let input = g.add("audioin a,b; out signal; signal=a;")?;
                g.set_fx_input(input, 2, true)?;
                g.connect(input, "signal", node, "room")?;
            }
            Patch::compile_song_graph(g, RATE, &[], keep)
        },
        Some(&mut |f| frames.push(f)),
    )
    .unwrap();
    (song.source, frames)
}

// Independent impulse response. No graph or project code in the oracle.
fn check(case: Case, frames: &[[f32; 2]]) {
    assert_eq!(frames.len(), 4 * RATE as usize);
    let mut tail = 0f32;
    for (i, frame) in frames.iter().enumerate() {
        let impulse = if i == 0 { 1f32 } else { 0. };
        // Left sum 1.25, right sum 0.6875. Split buses before effects:
        // mono 0.5625, stereo (0.5, 0.3125).
        let expected = if case == Case::Serial {
            [0.171875 * impulse, 0.15625 * impulse]
        } else {
            tail = 0.28125 * impulse
                + if case == Case::Feedback {
                    tail * 0.5
                } else {
                    0.
                };
            [
                (tail + 0.3125 * impulse) * 0.5,
                (tail + 0.25 * impulse) * 0.5,
            ]
        };
        assert_eq!(
            frame.map(f32::to_bits),
            expected.map(f32::to_bits),
            "{case:?} frame {i}"
        );
    }
}

#[test]
fn separate_and_shared_fx_match_the_stereo_impulse_response() {
    for case in CASES {
        for routing in [Routing::Lanes, Routing::PerVoice, Routing::Shared] {
            check(case, &render(case, routing).1);
        }
    }
}

// SPEC.md §22.1 – Reproducerbar tidmätning och profilering
#[cfg(windows)]
fn timed(asm: &str) -> (Vec<f64>, Vec<[f32; 2]>) {
    const RUNS: usize = 7;
    // The test host emits a QPC frequency and RUNS + 1 timestamps as u64s
    // after two warmup renders. Decode the header without any FP conversions.
    let mut frames = win32::render(&format!("%define BENCH_RUNS {RUNS}\n{asm}"));
    let counters: Vec<_> = frames
        .drain(..RUNS + 2)
        .map(|[lo, hi]| u64::from(lo.to_bits()) | (u64::from(hi.to_bits()) << 32))
        .collect();
    assert!(counters[0] > 0);
    let times = counters[1..]
        .windows(2)
        .map(|p| {
            assert!(p[1] > p[0]);
            1000. * (p[1] - p[0]) as f64 / counters[0] as f64
        })
        .collect();
    (times, frames)
}

// SPEC.md §36.3 – Förstudie av gemensam FX-patch
// Test-only Win32 lowering for two named inputs. Wide uses the existing
// stereo destination. Room is one extra word in the same clear operation.
// Route after Last Track and non-finite handling. The static split is a
// specialization for tracks 0/1 -> Room, 2/3 -> Wide in this fixture.
#[cfg(windows)]
fn post_mix_asm(case: Case) -> String {
    let (asm, _) = render(case, Routing::Prototype);
    assert!(asm.contains("project_data: resd 1"));
    assert!(!asm.contains("%define ACCUM_WORDS"));
    let send = "seq_send:";
    assert_eq!(asm.matches(send).count(), 1);
    let code = r#"seq_send:
    cmp eax, 2
    jae .wide
    fld dword [esi]
    fadd dword [esi+4]
    fstp dword [esi]
    fld dword [esi]
    fmul dword [fx_half]
    fstp dword [esi]
    fld dword [esi]
    fadd dword [project_data]
    fstp dword [project_data]
    ret
.wide:
"#;
    format!(
        "%define ACCUM_WORDS 1\n{}\nsection .data\nfx_half: dd 0.5\n",
        asm.replace(send, code)
    )
}

#[cfg(windows)]
#[test]
#[ignore = "Requires SYNTHEN_TEST_CRINKLER, NASM, Windows SDK and rust-lld"]
fn compare_fx_routing() {
    let linker = std::env::var_os("SYNTHEN_TEST_CRINKLER").unwrap();
    let tools = synthen::packing::Tools::detect(Some(std::path::Path::new(&linker))).unwrap();
    let dir = tempfile::tempdir().unwrap();
    eprintln!("{}", tools.versions());
    for case in CASES {
        let mut trials = Vec::new();
        for variant in [
            Routing::Lanes,
            Routing::PerVoice,
            Routing::Prototype,
            Routing::Shared,
        ] {
            let asm = if variant == Routing::Prototype {
                if case == Case::Serial {
                    continue;
                }
                post_mix_asm(case)
            } else {
                let (asm, reference) = render(case, variant);
                check(case, &reference);
                asm
            };
            trials.push((variant, asm, Vec::new()));
        }
        // Rotate the starting player between independent renderer processes.
        for _ in 0..3 {
            for (_, asm, results) in &mut trials {
                let (times, frames) = timed(asm);
                check(case, &frames);
                results.extend(times);
            }
            trials.rotate_left(1);
        }
        for (variant, asm, mut times) in trials {
            times.sort_by(f64::total_cmp);
            let ms = times[times.len() / 2];
            let ns = ms * 1e6 / (4 * RATE) as f64;
            let size = tools
                .build(dir.path(), &asm, &std::sync::atomic::AtomicBool::new(false))
                .unwrap()
                .len();
            eprintln!(
                "{case:?} {variant:?} exe={size} median={ms:.3} ms min={:.3} max={:.3} ns/frame={ns:.2}",
                times[0],
                times.last().unwrap()
            );
        }
    }
}
