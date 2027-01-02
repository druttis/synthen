//! SPEC.md §130 – Delade jämförelser över förgreningar
use synthen::{
    cell::Cell,
    export::measure_branch_comparisons,
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

const SCRIPT: &str = "
    param u8 mode;
    uparam edge;
    out y;
    float history[4];
    float phase;
    float shift;
    float a;
    float b;
    phase=history[0];
    history[0]+=0.125;
    a=phase;
    b=edge+shift;
    switch mode {
        case 0 {if a<=b {y=1;} else {y=-1;}}
        case 1 {if a<=b {y=2;} else {y=-2;}}
        default {if a<=b {y=4;} else {y=-4;}}
    }
    shift+=0.0625;
    y+=a+b;
";

fn song() -> Project {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..3 {
        let patch = p.add_patch("Probe");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for id in 0..3 {
        *p.cell_mut(pattern, id, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    p
}

fn build(p: &Project, script: &str, id: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    let left = g.add_named(script, "Probe")?;
    let right = g.add_named(script, "Probe")?;
    let sink = g.add_named(
        "in a; in b; uparam scale; audioout l,r; l=a*scale; r=b*scale;",
        "Mix",
    )?;
    g.connect(left, "y", sink, "a")?;
    g.connect(right, "y", sink, "b")?;
    let controls = [
        (left, "mode", id as f32),
        (left, "edge", id as f32 * 0.125),
        (right, "mode", (2 - id) as f32),
        (right, "edge", 0.125 + id as f32 * 0.125),
        (sink, "scale", [0.25, 0.75, 0.5][id]),
    ];
    Patch::compile_song_graph(g, p.sample_rate(), &controls, keep)?.with_type_ids(&[
        Some("probe".into()),
        Some("probe".into()),
        Some("mix".into()),
    ])
}

fn layouts(script: &str) -> Vec<(&'static str, String)> {
    let p = song();
    measure_branch_comparisons(&p, |id, keep| build(&p, script, id, keep), |_| false).unwrap()
}

fn probe<'a>(trials: &'a [(&str, String)], name: &str) -> &'a str {
    let source = &trials.iter().find(|t| t.0 == name).expect(name).1;
    assert_eq!(source.matches("CODE_PROBE_node:").count(), 1);
    source
        .split_once("CODE_PROBE_node:")
        .unwrap()
        .1
        .split_once("CODE_PROBE_skip:")
        .unwrap()
        .0
}

#[test]
fn identical_operands_share_loads_and_flags_separately() {
    let trials = layouts(SCRIPT);
    let base = probe(&trials, "base");
    let loads = base.matches("fld dword [edx").count();
    for (name, fewer_loads, comparisons) in [
        ("base", 0, 3),
        ("loads", 4, 3),
        ("flags", 4, 1),
        ("live", 6, 3),
        ("both", 6, 1),
        ("stack", 4, 1),
        ("stack-live", 6, 1),
        ("split", 4, 1),
        ("split-live", 6, 1),
        ("reverse", 4, 1),
        ("reverse-live", 6, 1),
    ] {
        let body = probe(&trials, name);
        assert_eq!(
            body.matches("fld dword [edx").count() + fewer_loads,
            loads,
            "{name} {body}"
        );
        assert_eq!(
            body.matches("fucomip st0, st1").count(),
            comparisons,
            "{name} {body}"
        );
    }
}

fn reversed() -> String {
    SCRIPT.replace("case 1 {if a<=b", "case 1 {if b<=a")
}

#[test]
fn reversed_middle_comparison_keeps_distinct_loads() {
    let trials = layouts(&reversed());
    for name in [
        "loads", "flags", "live", "both", "split", "reverse", "stack",
    ] {
        assert_eq!(probe(&trials, name), probe(&trials, "base"), "{name}");
    }
}

// SPEC.md §94 – Naturlig x87-precision i exporten
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn repeated_renders_cover_every_arm_and_comparison_outcome() {
    // The finite inputs use exact binary fractions. Each arm has a unique
    // amplitude and each instance retains its own array and shift.
    for (script, sign, reverse, unordered) in [
        (SCRIPT.to_owned(), 1., false, false),
        (reversed(), 1., true, false),
        (SCRIPT.replace("a=phase;", "a=-phase;"), -1., false, false),
        (
            SCRIPT
                .replace("a=phase;", "a=phase/phase;")
                .replace("b=edge+shift;", "b=1.0+edge+shift;")
                .replace("y+=a+b;", "y+=b;"),
            1.,
            false,
            true,
        ),
    ] {
        let frames: [[f32; 2]; 8] = std::array::from_fn(|i| {
            let phase = i as f32 * 0.125;
            let a = if unordered {
                // A zero divisor at the first sample yields false even
                // though every finite probe would satisfy the comparison.
                if i == 0 { f32::NAN } else { 1. }
            } else {
                sign * phase
            };
            std::array::from_fn(|channel| {
                let mut mix = 0.;
                for (id, scale) in [0.25, 0.75, 0.5].into_iter().enumerate() {
                    let mode = if channel == 0 { id } else { 2 - id };
                    let bias = if unordered { 1. } else { 0. };
                    let b = bias + (id + channel) as f32 * 0.125 + i as f32 * 0.0625;
                    let pick = if reverse && mode == 1 { b <= a } else { a <= b };
                    let gain = [1., 2., 4.][mode];
                    let state = if unordered { b } else { a + b };
                    mix += scale * ((if pick { gain } else { -gain }) + state);
                }
                mix
            })
        });
        let trials = layouts(&script);
        if !reverse {
            assert_eq!(
                probe(&trials, "flags").matches("fucomip st0, st1").count(),
                1
            );
        }
        for (name, source) in trials {
            assert_eq!(win32::render(&source), frames, "{name} {script}");
        }
    }
}
