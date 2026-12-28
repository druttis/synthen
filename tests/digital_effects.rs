use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

const DIST: &str = include_str!("../src/designer/model/distortion.dsp");
const BITS: &str = include_str!("../src/designer/model/bit_reducer.dsp");
const HOLD: &str = include_str!("../src/designer/model/decimator.dsp");
const FOLD: &str = include_str!("../src/designer/model/wavefolder.dsp");
const SAT: &str = include_str!("../src/designer/model/saturator.dsp");
const DC: &str = include_str!("../src/designer/model/dc_blocker.dsp");

fn graph(source: &str, modulation: Option<&str>) -> Graph {
    let mut g = Graph::default();
    let input = g
        .add("audioin a,b; param depth; out x; out y; out m; x=a; y=b; m=8*depth;")
        .unwrap();
    let fx = g.add(source).unwrap();
    let output = g.add("in x; in y; audioout a,b; a=x; b=y;").unwrap();
    for (name, port, result) in [("x", "l", "left"), ("y", "r", "right")] {
        g.connect(input, name, fx, port).unwrap();
        g.connect(fx, result, output, name).unwrap();
    }
    if let Some(port) = modulation {
        g.connect(input, "m", fx, port).unwrap();
    }
    g
}

fn check(
    source: &str,
    settings: &[(&str, f32)],
    modulation: Option<&str>,
    frames: impl IntoIterator<Item = ([f32; 2], [f32; 2])>,
) {
    let setup = || graph(source, modulation);
    let mut vm = setup().compile(48000).unwrap().voice();
    let live = Patch::compile_graph(setup(), 48000).unwrap();
    let mut editable = live.voice();
    let mut controls = vec![];
    for &(name, value) in settings {
        let (node, name) = if Some(name) == modulation {
            (0, "depth")
        } else {
            (1, name)
        };
        vm.set_input(node, name, value).unwrap();
        editable.set_node_input(node, name, value).unwrap();
        controls.push((node, name, value));
    }
    let frozen = Patch::compile_fixed_graph(setup(), 48000, &controls).unwrap();
    let mut fixed = frozen.voice();
    for (i, (audio, expected)) in frames.into_iter().enumerate() {
        let mut frame = Frame {
            audio,
            ..Default::default()
        };
        for (engine, actual) in [
            ("VM", vm.process(&mut frame).audio),
            ("live", editable.process(&mut frame)),
            ("fixed", fixed.process(&mut frame)),
        ] {
            for (a, e) in actual.into_iter().zip(expected) {
                assert!(
                    (a - e).abs() < 0.000002,
                    "{engine} sample {i} {settings:?} input {audio:?}: {actual:?} expected {expected:?}"
                );
            }
        }
    }
}

// SPEC.md §10 – Distortion och digitala effekter
#[test]
fn distortion_modes_scale_only_the_wet_part() {
    check(DIST, &[], Some("drivemod"), [([0.125, -1.], [0.25, -0.5])]);
    // With the default drive, the unprocessed pair maps to +1.5 and -0.5.
    let x = [0.375, -0.125];
    for (mode, wet) in [
        [1., -0.5],
        [0.6, -1. / 3.],
        [0.6, -0.2],
        [0.5, -0.5],
        [1., 0.5],
    ]
    .into_iter()
    .enumerate()
    {
        let expected = [x[0] * 0.75 + 0.125 * wet[0], x[1] * 0.75 + 0.125 * wet[1]];
        check(
            DIST,
            &[("mode", mode as f32), ("mix", 25.)],
            None,
            [(x, expected)],
        );
    }
    check(
        DIST,
        &[("level", 100.), ("drivemod", 0.75)],
        Some("drivemod"),
        [([0.0078125, -0.5], [0.5, -1.])],
    );
}

// SPEC.md §10 – Distortion och digitala effekter
#[test]
fn folding_handles_negative_periods_and_saturation_blends_curves() {
    check(FOLD, &[], None, [([0.5, -0.5], [0.5, -0.5])]);
    check(
        FOLD,
        &[("bias", -50.), ("drivemod", 0.125), ("mix", 50.)],
        Some("drivemod"),
        [([0.75, -1.], [0.375, -0.25])],
    );
    for (warmth, wet) in [
        (0., 1. / 3.),
        (50., (1. / 3. + 0.6875) / 2.),
        (100., 0.6875),
    ] {
        check(
            SAT,
            &[("warmth", warmth)],
            None,
            [([0.25, -0.25], [wet, -wet])],
        );
    }
    check(
        SAT,
        &[
            ("drive", 16.),
            ("drivemod", -0.75),
            ("warmth", 100.),
            ("mix", 50.),
        ],
        Some("drivemod"),
        [([0.5, -2.], [0.59375, -1.5])],
    );
}

// SPEC.md §10 – Distortion och digitala effekter
#[test]
fn bit_reducer_rounds_half_up_and_clamps_depth_and_levels() {
    check(BITS, &[], None, [([1., -1.], [127. / 128., -1.])]);
    check(
        BITS,
        &[("bitsmod", -0.75)],
        Some("bitsmod"),
        [
            ([-0.75, -0.25], [-0.5, 0.]),
            ([0.25, 0.75], [0.5, 0.5]),
            ([-2., 2.], [-1., 0.5]),
        ],
    );
    check(
        BITS,
        &[("bitsmod", 0.75)],
        Some("bitsmod"),
        [([1., -1.], [32767. / 32768., -1.])],
    );
    // 3 + 8 * 8 * (-1/128) = 2.5 rounds up to three bits.
    check(
        BITS,
        &[("bits", 3.), ("bitsmod", -1. / 128.), ("mix", 50.)],
        Some("bitsmod"),
        [([0.1875, -0.25], [0.21875, -0.25])],
    );
}

// SPEC.md §10 – Distortion och digitala effekter
#[test]
fn decimator_holds_pairs_with_fractional_period_and_modulation() {
    let ramp = |i: usize| [i as f32 / 16., 0.5 - i as f32 / 32.];
    check(HOLD, &[], None, (0..12).map(|i| (ramp(i), ramp(i / 4 * 4))));
    check(
        HOLD,
        &[("rate", 20000.), ("mix", 50.)],
        None,
        [0, 0, 0, 3, 3, 5, 5, 5, 8, 8, 10]
            .into_iter()
            .enumerate()
            .map(|(i, k)| {
                (
                    ramp(i),
                    std::array::from_fn(|c| (ramp(i)[c] + ramp(k)[c]) / 2.),
                )
            }),
    );
    check(
        HOLD,
        &[("ratemod", 0.125)],
        Some("ratemod"),
        (0..8).map(|i| (ramp(i), ramp(i / 2 * 2))),
    );
    check(
        HOLD,
        &[("rate", 1500.), ("ratemod", 0.75)],
        Some("ratemod"),
        (0..8).map(|i| (ramp(i), ramp(i / 2 * 2))),
    );
}

// SPEC.md §10 – Distortion och digitala effekter
#[test]
fn dry_decimator_keeps_sampling_until_wet_mix_returns() {
    let mut vm = graph(HOLD, None).compile(48000).unwrap().voice();
    let patch = Patch::compile_graph(graph(HOLD, None), 48000).unwrap();
    let mut live = patch.voice();
    for (mix, audio, expected) in [
        (0., [0.75, -0.5], [0.75, -0.5]),
        (0., [0.2, 0.4], [0.2, 0.4]),
        (100., [0., 0.], [0.75, -0.5]),
    ] {
        vm.set_input(1, "mix", mix).unwrap();
        live.set_node_input(1, "mix", mix).unwrap();
        let mut frame = Frame {
            audio,
            ..Default::default()
        };
        assert_eq!(vm.process(&mut frame).audio, expected);
        assert_eq!(live.process(&mut frame), expected);
    }
}

// SPEC.md §10 – Distortion och digitala effekter
#[test]
fn dc_blocker_rejects_constant_input_and_tracks_channels_independently() {
    for cutoff in [20., 200.] {
        let pole = (-9.064_72_f32 * cutoff / 48000.).exp2();
        let mut y = 1.;
        let mut right = 0.;
        check(
            DC,
            &[("cutoff", cutoff)],
            None,
            (0..3000).map(|i| {
                if i == 3 {
                    right = -0.5;
                }
                let pair = ([1., if i < 3 { 0. } else { -0.5 }], [y, right]);
                y *= pole;
                right *= pole;
                pair
            }),
        );
        assert!(y < 0.001);
    }
}

// SPEC.md §10 – Distortion och digitala effekter
#[test]
fn zero_mix_passes_dry_audio_even_after_held_samples() {
    for source in [DIST, BITS, HOLD, FOLD, SAT] {
        check(
            source,
            &[("mix", 0.)],
            None,
            [[-0.7, 0.3], [0.25, -0.125]].map(|x| (x, x)),
        );
    }
}
