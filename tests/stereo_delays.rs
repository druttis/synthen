use synthen::{stack::Patch, vm::Frame};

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
fn comb_alternates_decaying_echoes_after_left_impulse() {
    check(
        COMB,
        &[("time", 1.), ("feedback", -95.)],
        1500,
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

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn maximum_taps_wrap_without_overwriting_old_samples() {
    let delay = 8192;
    check(
        COMB,
        &[("mix", 100.)],
        5_000_000,
        (0..16_388).map(|i| {
            let input = if i == 0 { -1. } else { 0. };
            let expected = if i == delay {
                -1.
            } else if i == delay * 2 {
                -0.5
            } else {
                0.
            };
            ([0., input], [0., expected])
        }),
    );
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn dry_mix_still_records_both_channels() {
    let delay = 10;
    let mut vm = graph(COMB).compile(1000).unwrap().voice();
    let patch = Patch::compile_graph(graph(COMB), 1000).unwrap();
    let mut live = patch.voice();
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
