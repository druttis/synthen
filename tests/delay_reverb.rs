use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

// SPEC.md §5 – Delay / Reverb
fn impulse(rate: u32, samples: usize, pulse: [f32; 2], settings: &[(&str, f32)]) -> Vec<[f32; 2]> {
    let graph = || {
        let mut graph = Graph::default();
        let input = graph
            .add(include_str!("../src/designer/model/audio_input.dsp"))
            .unwrap();
        let fx = graph
            .add(include_str!("../src/designer/model/delay_reverb.dsp"))
            .unwrap();
        let output = graph
            .add(include_str!("../src/designer/model/audio_output.dsp"))
            .unwrap();
        for (channel, port) in [("left", "l"), ("right", "r")] {
            graph.connect(input, channel, fx, port).unwrap();
            graph.connect(fx, channel, output, channel).unwrap();
        }
        (graph, fx)
    };
    let (live, fx) = graph();
    let mut reference = live.compile(rate).unwrap().voice();
    let controls: Vec<_> = settings.iter().map(|&(name, x)| (fx, name, x)).collect();
    for &(id, name, x) in &controls {
        reference.set_input(id, name, x).unwrap();
    }
    let patch = Patch::compile_fixed_graph(graph().0, rate, &controls).unwrap();
    assert_eq!(patch.array_elements(), 96_000);
    let mut player = patch.voice();
    (0..samples)
        .map(|i| {
            let mut frame = Frame {
                audio: if i == 0 { pulse } else { [0.; 2] },
                gate: true,
                ..Frame::default()
            };
            let mut copy = frame;
            let expected = reference.process(&mut frame).audio;
            let actual = player.process(&mut copy);
            assert_eq!(actual, expected, "sample {i}");
            assert!(actual.iter().all(|v| v.is_finite()), "sample {i}");
            actual
        })
        .collect()
}

// SPEC.md §5 – Delay / Reverb
#[test]
fn both_modes_preserve_dry_stereo() {
    for mode in [0., 1.] {
        let pulse = [0.75, -0.5];
        let frames = impulse(
            48_000,
            512,
            pulse,
            &[("mode", mode), ("mix", 0.), ("time", 1.)],
        );
        assert_eq!(frames[0], pulse);
        assert!(frames[1..].iter().all(|&pair| pair == [0.; 2]));
    }
}

// SPEC.md §5 – Delay / Reverb
#[test]
fn delay_rounds_time_limits_memory_and_stops_after_one_echo_without_feedback() {
    for (rate, time, offset) in [(44_100, 6., 265), (96_000, 1000., 48_000)] {
        let pulse = [0., -0.75];
        let frames = impulse(
            rate,
            2 * offset + 1,
            pulse,
            &[("mode", 0.), ("time", time), ("feedback", 0.), ("mix", 1.)],
        );
        for (i, frame) in frames.iter().enumerate() {
            assert_eq!(
                *frame,
                if i == offset { pulse } else { [0.; 2] },
                "sample {i}"
            );
        }
    }
}

// SPEC.md §5 – Delay / Reverb
#[test]
fn delay_keeps_channels_separate_and_filters_only_the_repeats() {
    let render = |damp| {
        impulse(
            48_000,
            145,
            [1., -0.25],
            &[
                ("mode", 0.),
                ("time", 1.),
                ("feedback", 0.5),
                ("damp", damp),
                ("mix", 1.),
            ],
        )
    };
    let plain = render(0.);
    assert_eq!(plain[48], [1., -0.25]);
    assert_eq!(plain[96], [0.5, -0.125]);
    assert_eq!(plain[144], [0.25, -0.0625]);
    let damped = render(0.5);
    assert_eq!(damped[48], plain[48]);
    assert!(damped[96][0] < plain[96][0]);
    assert!(damped[97][0] > plain[97][0]);
}

// SPEC.md §5 – Delay / Reverb
#[test]
fn reverb_without_feedback_has_four_distinct_taps_scaled_by_time() {
    let taps = |time| {
        let frames = impulse(
            48_000,
            12_000,
            [1., 1.],
            &[("mode", 1.), ("time", time), ("feedback", 0.), ("mix", 1.)],
        );
        let times: Vec<_> = frames
            .iter()
            .enumerate()
            .filter_map(|(i, &pair)| (pair != [0.; 2]).then_some(i))
            .collect();
        assert_eq!(times.len(), 4);
        times
    };
    for (short, long) in taps(50.).into_iter().zip(taps(100.)) {
        assert!(short > 0 && short < long && long < 4800);
    }
}

// SPEC.md §5 – Delay / Reverb
#[test]
fn reverb_spreads_a_left_impulse_and_decays_in_silence() {
    let frames = impulse(
        48_000,
        48_000,
        [1., 0.],
        &[
            ("mode", 1.),
            ("time", 100.),
            ("feedback", 0.75),
            ("damp", 0.25),
            ("mix", 1.),
        ],
    );
    assert_eq!(frames[0], [0.; 2]);
    for ch in 0..2 {
        let energy = |slice: &[[f32; 2]]| slice.iter().map(|pair| pair[ch].powi(2)).sum::<f32>();
        let first = energy(&frames[..12_000]);
        assert!(first > 0.);
        assert!(energy(&frames[36_000..]) < first);
    }
}
