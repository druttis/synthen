//! SPEC.md §129 – Temporära värden i DSP-loopar
//! SPEC.md §122 – Variabla heltalsloopar i DSP
use synthen::{
    cell::Cell,
    export::{
        CountdownAlternatives, Precision, compile_countdown_layouts, measure_loop_temporaries,
    },
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

const SCRIPT: &str = "
    param u8 taps range 1,4 default 2;
    uparam gain;
    out y;
    float ring[35]=1;
    float history[4]=2;
    float carry=3;
    float sample;
    y=carry;
    for k in 0..int(taps) {
        sample=ring[k];
        y+=sample;
        history[k]=gain*sample+gain*history[k];
        y+=history[k];
        ring[k]+=gain;
    }
    carry+=1;
";

fn song() -> Project {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..2 {
        let patch = p.add_patch("Sweep");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    *p.cell_mut(pattern, 1, 0).unwrap() = Cell::note(49, 128).unwrap();
    p.append(pattern).unwrap();
    p
}

fn build(p: &Project, script: &str, id: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    let left = g.add_named(script, "Sweep")?;
    let right = g.add_named(script, "Sweep")?;
    let sink = g.add_named(
        "in a; in b; uparam scale; audioout l,r; l=a*scale; r=b*scale;",
        "Mix",
    )?;
    g.connect(left, "y", sink, "a")?;
    g.connect(right, "y", sink, "b")?;
    let controls = [
        (left, "taps", 2.),
        (left, "gain", 0.25),
        (right, "taps", 4.),
        (right, "gain", 0.75),
        (sink, "scale", [0.25, 0.75][id]),
    ];
    Patch::compile_song_graph(g, p.sample_rate(), &controls, keep)?.with_type_ids(&[
        Some("sweep".into()),
        Some("sweep".into()),
        Some("mix".into()),
    ])
}

fn layouts(script: &str) -> Vec<(&'static str, String)> {
    let p = song();
    measure_loop_temporaries(&p, |id, keep| build(&p, script, id, keep), |_| false).unwrap()
}

#[test]
fn packed_search_keeps_the_base_and_avoids_duplicate_or_reference_trials() {
    let p = song();
    let no_loop = SCRIPT
        .replace("for k in 0..int(taps) {", "")
        .replace("[k]", "[0]")
        .replace("    }", "");
    for (script, precision, expected) in [
        (SCRIPT, Precision::Extended, true),
        (SCRIPT, Precision::Float32, false),
        (no_loop.as_str(), Precision::Extended, false),
    ] {
        let mut extra = CountdownAlternatives {
            compare_bases: true,
            ..Default::default()
        };
        compile_countdown_layouts(
            &p,
            |id, keep| build(&p, script, id, keep),
            |_| false,
            precision,
            Some(&mut extra),
            None,
        )
        .unwrap();
        let count = |key: &str| {
            extra
                .math
                .iter()
                .filter(|(name, _)| name.contains(key))
                .count()
        };
        assert_eq!(count("-mono-loop-"), usize::from(expected));
        if precision == Precision::Extended {
            assert_eq!(count("-mono-arrays-"), 1);
        }
    }
}

fn sweep<'a>(trials: &'a [(&str, String)], name: &str) -> &'a str {
    let source = &trials.iter().find(|t| t.0 == name).expect(name).1;
    assert_eq!(source.matches("CODE_SWEEP_node:").count(), 1);
    source
        .split_once("CODE_SWEEP_node:")
        .unwrap()
        .1
        .split_once("CODE_SWEEP_skip:")
        .unwrap()
        .0
}

#[test]
fn private_counter_and_sample_can_be_promoted_independently() {
    let trials = layouts(SCRIPT);
    for (name, counter, sample) in [
        ("base", false, false),
        ("integer", true, false),
        ("x87", false, true),
        ("both", true, true),
        ("full", true, true),
    ] {
        let body = sweep(&trials, name);
        assert_eq!(body.contains("inc dword [edx"), !counter, "{name}");
        assert_eq!(body.contains("inc ebx"), counter, "{name}");
        assert_eq!(body.contains("fst dword [edx"), !sample, "{name}");
        assert_eq!(body.contains("fld st0"), sample, "{name}");
    }
    let selected = sweep(&trials, "edi-clean-x87");
    assert!(selected.contains("inc edi"));
    assert!(selected.contains("[ebp+edi*4+"));
    assert!(selected.contains("fld st0"));
    assert!(sweep(&trials, "full").contains("[ebp+ebx*4+"));
}

#[test]
fn read_before_loop_keeps_the_last_value_for_the_next_sample() {
    let trials = layouts(&SCRIPT.replace("y=carry;", "y=carry+sample;"));
    for name in ["x87", "both", "full", "edi-clean-x87"] {
        let body = sweep(&trials, name);
        assert!(body.contains("fst dword [edx"), "{name} {body}");
        assert!(!body.contains("fld st0"), "{name} {body}");
    }
}

// SPEC.md §94 – Naturlig x87-precision i exporten
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_loop_instances_keep_outputs_and_state_on_every_render() {
    // Both gains are binary fractions. The loop sum uses the old sample,
    // and each history entry contributes after its update.
    fn channel(taps: usize, gain: f32) -> [f32; 8] {
        let mut history = 2.;
        std::array::from_fn(|i| {
            let sample = 1. + i as f32 * gain;
            history = gain * sample + gain * history;
            3. + i as f32 + taps as f32 * (sample + history)
        })
    }
    let left = channel(2, 0.25);
    let right = channel(4, 0.75);
    let expected: [[f32; 2]; 8] = std::array::from_fn(|i| [left[i], right[i]]);
    for (name, source) in layouts(SCRIPT) {
        assert_eq!(win32::render(&source), expected, "{name}");
    }
    // Before the first trip the previous value is zero. On later calls
    // it must come from the last iteration of this particular instance.
    let mut feedback = expected;
    for (n, frame) in feedback.iter_mut().enumerate().skip(1) {
        frame[0] += 1. + (n - 1) as f32 * 0.25;
        frame[1] += 1. + (n - 1) as f32 * 0.75;
    }
    for (name, source) in layouts(&SCRIPT.replace("y=carry;", "y=carry+sample;")) {
        assert_eq!(win32::render(&source), feedback, "{name}");
    }
}
