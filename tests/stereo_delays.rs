use synthen::{stack::Patch, vm::Frame};

const CHORUS: &str = include_str!("../src/designer/model/chorus.dsp");
const FLANGER: &str = include_str!("../src/designer/model/flanger.dsp");
const COMB: &str = include_str!("../src/designer/model/comb_filter.dsp");

#[path = "support/stereo.rs"]
mod stereo;
use stereo::graph;

fn check(
    source: &str,
    settings: &[(&str, f32)],
    sr: u32,
    frames: impl IntoIterator<Item = ([f32; 2], [f32; 2])>,
) {
    stereo::check(source, sr, settings, frames, 0.000002, None);
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn modulated_delays_interpolate_a_ramp_with_opposite_channel_phase() {
    for (source, base, span) in [(CHORUS, 15., 10.), (FLANGER, 2., 1.9)] {
        let mut settings = vec![("rate", 1000.), ("depth", 100.), ("mix", 100.)];
        if source == FLANGER {
            settings.push(("feedback", 0.));
        }
        check(
            source,
            &settings,
            1000,
            (0..100).map(|i| {
                let t = i as f32;
                let swing = (t * std::f32::consts::TAU / 100.).sin() * span;
                let expected = [base + swing, base - swing].map(|d| (t - d.max(1.)).max(0.) / 128.);
                ([t / 128.; 2], expected)
            }),
        );
    }
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn comb_and_flanger_alternate_decaying_echoes_after_left_impulse() {
    for source in [COMB, FLANGER] {
        let time = if source == COMB {
            ("time", 1.)
        } else {
            ("rate", 0.)
        };
        let sr = if source == COMB { 1500 } else { 1000 };
        check(
            source,
            &[time, ("feedback", -95.)],
            sr,
            (0..400).map(|i| {
                let input = if i == 0 { 1. } else { 0. };
                let result = if i == 0 {
                    0.5
                } else if i % 2 == 0 {
                    0.5 * (-0.95f32).powi(i / 2 - 1)
                } else {
                    0.
                };
                ([input, 0.], [result, 0.])
            }),
        );
    }
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn maximum_taps_wrap_without_overwriting_old_samples() {
    for (source, delay) in [(COMB, 8192), (CHORUS, 8191), (FLANGER, 8191)] {
        let mut settings = vec![("mix", 100.)];
        if source != COMB {
            settings.push(("rate", 0.));
        }
        check(
            source,
            &settings,
            5_000_000,
            (0..16_388).map(|i| {
                let input = if i == 0 { -1. } else { 0. };
                let expected = if i == delay {
                    -1.
                } else if i == delay * 2 && source != CHORUS {
                    -0.5
                } else {
                    0.
                };
                ([0., input], [0., expected])
            }),
        );
    }
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn dry_mix_still_records_both_channels() {
    for (source, delay) in [(COMB, 10), (CHORUS, 15), (FLANGER, 2)] {
        let mut vm = graph(source).compile(1000).unwrap().voice();
        let patch = Patch::compile_graph(graph(source), 1000).unwrap();
        let mut live = patch.voice();
        if source != COMB {
            vm.set_input(1, "depth", 0.).unwrap();
            live.set_node_input(1, "depth", 0.).unwrap();
        }
        for i in 0..=delay {
            let mix = if i == 0 { 0. } else { 100. };
            vm.set_input(1, "mix", mix).unwrap();
            live.set_node_input(1, "mix", mix).unwrap();
            let impulse = [0.75, -0.5];
            let audio = if i == 0 { impulse } else { [0.; 2] };
            let expected = if i == 0 || i == delay {
                impulse
            } else {
                [0.; 2]
            };
            let mut frame = Frame {
                audio,
                ..Default::default()
            };
            assert_eq!(vm.process(&mut frame).audio, expected);
            assert_eq!(live.process(&mut frame), expected);
        }
    }
}
