use synthen::{stack::Patch, vm::Frame};

const COMPRESSOR: &str = include_str!("../src/designer/model/compressor.dsp");
const LIMITER: &str = include_str!("../src/designer/model/limiter.dsp");

#[path = "support/stereo.rs"]
mod stereo;
use stereo::graph;

fn check(
    source: &str,
    rate: u32,
    controls: &[(&str, f32)],
    cases: impl IntoIterator<Item = ([f32; 2], f32)>,
) {
    let ceiling = controls
        .iter()
        .find(|(name, _)| *name == "ceiling")
        .map_or(0.95, |(_, v)| v / 100.);
    stereo::check(
        source,
        rate,
        controls,
        cases
            .into_iter()
            .map(|(audio, gain)| (audio, audio.map(|x| x * gain))),
        0.000002,
        (source == LIMITER).then_some(ceiling),
    );
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn linked_compressor_halves_gain_error_in_one_attack_or_release_interval() {
    // At 100 Hz, 10 ms is one sample and 100 ms is ten samples.
    // A unit peak with threshold 0.5 and ratio 4 has target gain 0.625.
    let onset = [
        ([0., 0.], 1.),
        ([0.5, -0.25], 1.),
        ([0.25, -1.], 0.8125),
        ([1., 0.25], 0.71875),
    ];
    let tail = (1..=10).map(|i| ([-0.25, 0.125], 1. - 0.28125 * (-i as f32 / 10.).exp2()));
    check(COMPRESSOR, 100, &[], onset.into_iter().chain(tail));
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn compressor_blends_dry_signal_and_keeps_tracking_during_bypass() {
    for mix in [0., 25., 100.] {
        // Threshold 0.25, ratio 2 gives target 0.625 for a unit peak.
        check(
            COMPRESSOR,
            1000,
            &[
                ("threshold", 25.),
                ("ratio", 2.),
                ("attack", 1.),
                ("mix", mix),
            ],
            [([1., -0.25], 1. - 0.1875 * mix / 100.)],
        );
    }
    let mut vm = graph(COMPRESSOR).compile(100).unwrap().voice();
    let live = Patch::compile_graph(graph(COMPRESSOR), 100).unwrap();
    let mut editable = live.voice();
    for (mix, gain) in [(0., 1.), (100., 0.71875)] {
        vm.set_input(1, "mix", mix).unwrap();
        editable.set_node_input(1, "mix", mix).unwrap();
        let frame = Frame {
            audio: [1., -1.],
            ..Default::default()
        };
        assert_eq!(vm.process(&mut { frame }).audio, [gain, -gain]);
        assert_eq!(editable.process(&mut { frame }), [gain, -gain]);
    }
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn long_release_accumulates_changes_smaller_than_one_float_step() {
    // Start near unity so each individual recovery step is below 0.5 ULP.
    let initial = 0.95 / 0.955;
    let tail = (1..=1000).map(|i| {
        let gain = 1. - (1. - initial) * (-i as f32 / 240000.).exp2();
        ([0.9, -0.5], gain)
    });
    check(
        LIMITER,
        48000,
        &[("release", 5000.)],
        std::iter::once(([0.955, 0.], initial)).chain(tail),
    );

    // At 2x threshold and 4:1 the target gain is 0.625. Apply one attack step.
    let initial = 0.625 + 0.375 * (-1.0_f32 / 48.).exp2();
    let tail = (1..=2000).map(|i| {
        let gain = 1. - (1. - initial) * (-i as f32 / 240000.).exp2();
        ([0.5, -0.25], gain)
    });
    check(
        COMPRESSOR,
        48000,
        &[("attack", 1.), ("release", 5000.)],
        std::iter::once(([1., 0.], initial)).chain(tail),
    );
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn limiter_attacks_immediately_and_releases_toward_the_current_stereo_target() {
    check(
        LIMITER,
        1000,
        &[("ceiling", 50.), ("release", 1.)],
        [
            ([0., 0.], 1.),
            ([-0.5, 0.25], 1.),
            ([0.25, -2.], 0.25),
            ([1., -0.5], 0.375),
            ([-0.5, 0.125], 0.6875),
            ([0., 2.], 0.25),
        ],
    );
    // Check division roundoff against the exact default ceiling on rising peaks.
    check(
        LIMITER,
        48000,
        &[],
        (10..=1000).map(|i| {
            let peak = i as f32 / 10.;
            ([peak, -peak], 0.95 / peak)
        }),
    );
}
