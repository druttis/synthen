use synthen::{stack::Patch, vm::Frame};

const PHASER: &str = include_str!("../src/designer/model/phaser.dsp");
const EQ: &str = include_str!("../src/designer/model/eq.dsp");

#[path = "support/stereo.rs"]
mod stereo;
use stereo::graph;

fn check(
    source: &str,
    rate: u32,
    settings: &[(&str, f32)],
    frames: impl IntoIterator<Item = ([f32; 2], [f32; 2])>,
    tolerance: f32,
) {
    stereo::check(source, rate, settings, frames, tolerance, None);
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn phaser_sweeps_both_channels_through_two_allpass_stages() {
    // At 10 Hz with SR=40 the four coefficients are 0.5, 0.95, 0.5, 0.05.
    check(
        PHASER,
        40,
        &[("rate", 1000.), ("depth", 100.), ("mix", 100.)],
        [0.25, -1.0875, -0.639375, 0.375]
            .into_iter()
            .enumerate()
            .map(|(i, y)| (if i == 0 { [1., -0.5] } else { [0.; 2] }, [y, -0.5 * y])),
        2e-6,
    );
    check(
        PHASER,
        48000,
        &[("depth", 0.)],
        [
            ([1., 0.], [0.625, 0.]),
            ([0., -1.], [-0.375, -0.625]),
            ([0.; 2], [0.09375, 0.375]),
        ],
        0.,
    );
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn dry_phaser_keeps_the_allpass_memories_running() {
    let mut vm = graph(PHASER).compile(48000).unwrap().voice();
    let patch = Patch::compile_graph(graph(PHASER), 48000).unwrap();
    let mut stack = patch.voice();
    for (mix, audio, expected) in [(0., [0., 1.], [0., 1.]), (100., [0.; 2], [0., -0.75])] {
        for (key, value) in [("rate", 0.), ("mix", mix)] {
            vm.set_input(1, key, value).unwrap();
            stack.set_node_input(1, key, value).unwrap();
        }
        let frame = Frame {
            audio,
            ..Default::default()
        };
        assert_eq!(vm.process(&mut { frame }).audio, expected);
        assert_eq!(stack.process(&mut { frame }), expected);
    }
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn flat_eq_is_exact_and_each_band_has_its_own_impulse_response() {
    check(
        EQ,
        48000,
        &[],
        [[1., 0.], [0., -0.45], [0.001, 1.3], [0.; 2]].map(|x| (x, x)),
        0.,
    );
    for (band, db) in [("low", -24.), ("mid", 12.), ("high", 24.)] {
        let boost = 10f64.powf(db / 20.) - 1.;
        let impulse = |i: i32| {
            if i < 0 {
                return 0.;
            }
            let lowpass = |hz: f64| {
                let pole = (-std::f64::consts::TAU * hz / 48000.).exp();
                (1. - pole) * pole.powi(i)
            };
            let dry = if i == 0 { 1. } else { 0. };
            let part = match band {
                "low" => lowpass(250.),
                "mid" => lowpass(4000.) - lowpass(250.),
                _ => dry - lowpass(4000.),
            };
            (dry + boost * part) as f32
        };
        check(
            EQ,
            48000,
            &[(band, db as f32)],
            (0..256).map(|i| {
                let audio = match i {
                    0 => [1., 0.],
                    4 => [0., -0.5],
                    _ => [0.; 2],
                };
                (audio, [impulse(i), -0.5 * impulse(i - 4)])
            }),
            4e-6,
        );
    }
}
