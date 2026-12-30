use synthen::{
    dsp::{self, Kind, Storage},
    stack::Patch,
    vm::{Frame, Graph},
};

const DELAY: &str = include_str!("../src/designer/model/delay.dsp");
const CONTROLS: [&str; 6] = ["pregain", "dry", "feedback", "damp", "rate", "depth"];

// SPEC.md §77.2 – Linjer och modulation, §78.1 – Tid och tonhöjd
#[test]
fn delay_controls_have_typed_defaults_and_five_additive_signal_ports() {
    let program = dsp::compile(DELAY).unwrap();
    let binding = |name: &str| program.bindings.iter().find(|b| b.name == name).unwrap();
    let rows: Vec<_> = program
        .bindings
        .iter()
        .filter(|b| matches!(b.kind, Kind::Input | Kind::Parameter))
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(rows.len(), 16);
    assert!(!rows.contains(&"drymod"));
    assert!(
        rows.iter().position(|&n| n == "mode").unwrap()
            < rows.iter().position(|&n| n == "time").unwrap()
    );
    let time = binding("time").control.as_ref().unwrap();
    assert!(time.resolve(|_| 0.).is_none());
    for (mode, label, max, initial) in [(1., "Division", 64., 8.), (2., "Key", 120., 58.)] {
        let (control, default, visible) = time
            .resolve(|selector| {
                assert_eq!(selector, "mode");
                mode
            })
            .unwrap();
        assert!(visible);
        assert_eq!(control.label, label);
        assert_eq!(control.range(), (1., max));
        assert_eq!(default, initial);
        if mode == 1. {
            assert_eq!(control.display(default), "1/8");
            assert_eq!(control.display(max), "1/64");
        }
    }
    for (name, storage, range, initial) in [
        ("mode", Storage::U8, (0., 2.), 0.),
        ("time", Storage::U16, (1., 1000.), 250.),
        ("count", Storage::U8, (1., 8.), 1.),
        ("pregain", Storage::F32, (0., 1.), 0.5),
        ("dry", Storage::F32, (0., 1.), 1.),
        ("feedback", Storage::F32, (-1., 1.), 0.625),
        ("damp", Storage::F32, (0., 1.), 0.375),
        ("rate", Storage::F32, (0., 1.), 0.),
        ("depth", Storage::F32, (0., 1.), 0.),
    ] {
        let b = binding(name);
        assert_eq!(b.kind, Kind::Parameter);
        assert_eq!(b.initial, initial);
        let c = b.control.as_ref().unwrap();
        assert_eq!(c.storage().unwrap(), storage);
        assert_eq!(c.range(), range);
        if storage == Storage::F32 && name != "dry" {
            assert_eq!(binding(&format!("{name}mod")).kind, Kind::Input);
        }
    }
}

fn graph(modulation: &[(&str, f32)]) -> (Graph, usize) {
    let mut graph = Graph::default();
    let input = graph
        .add(include_str!("../src/designer/model/audio_input.dsp"))
        .unwrap();
    let mods: Vec<_> = modulation
        .iter()
        .map(|&(name, value)| {
            let id = graph
                .add(&format!("out signal; signal = {value};"))
                .unwrap();
            (id, name)
        })
        .collect();
    let fx = graph.add(DELAY).unwrap();
    let output = graph
        .add(include_str!("../src/designer/model/audio_output.dsp"))
        .unwrap();
    for (channel, port) in [("left", "l"), ("right", "r")] {
        graph.connect(input, channel, fx, port).unwrap();
        graph.connect(fx, channel, output, channel).unwrap();
    }
    for (id, name) in mods {
        graph
            .connect(id, "signal", fx, &format!("{name}mod"))
            .unwrap();
    }
    (graph, fx)
}

// SPEC.md §77.2 – Linjer och modulation
// Independent oracle: keep every written sample in chronological order.
// No circular buffers, shared channel layout or wrapping indices.
fn check(
    sr: u32,
    frames: usize,
    time: usize,
    count: usize,
    knobs: [f32; 6],
    mods: &[(&str, f32)],
    input: impl Fn(usize) -> [f32; 2],
) {
    let (live, fx) = graph(mods);
    let mut vm = live.compile(sr).unwrap().voice();
    let mut settings = vec![(fx, "time", time as f32), (fx, "count", count as f32)];
    settings.extend(
        CONTROLS
            .into_iter()
            .zip(knobs)
            .map(|(name, x)| (fx, name, x)),
    );
    for &(id, name, x) in &settings {
        vm.set_input(id, name, x).unwrap();
    }
    let patch = Patch::compile_fixed_graph(graph(mods).0, sr, &settings).unwrap();
    let mut fixed = patch.voice();

    let mut values = knobs;
    for &(name, value) in mods {
        values[CONTROLS.iter().position(|&n| n == name).unwrap()] += value;
    }
    let [gain, dry, feedback, damp, rate, depth] = values;
    let gain = gain.clamp(0., 1.).powi(2);
    let feedback = feedback.clamp(-0.984375, 0.984375);
    let damp = damp.clamp(0., 0.984375);
    let lengths: Vec<[usize; 2]> = [1116, 1188, 1276, 1356, 1422, 1492, 1556, 1618]
        .into_iter()
        .take(count)
        .map(|tap| {
            [0u64, 24].map(|spread| {
                let (factor, divisor, cap) = if count == 1 {
                    (1, 1000, 48000)
                } else {
                    (tap + spread, 44100 * 250, 6000)
                };
                let numerator = factor * u64::from(sr) * time as u64;
                ((numerator + divisor / 2) / divisor).clamp(1, cap) as usize
            })
        })
        .collect();
    let mut histories = vec![Vec::<[f32; 2]>::new(); count];
    let mut memory = vec![[0.; 2]; count];
    let mut last_x = [0.; 2];
    let mut last_y = [0.; 2];
    for i in 0..frames {
        let audio = input(i);
        let mut frame = Frame {
            audio,
            gate: true,
            ..Frame::default()
        };
        let mut copy = frame;
        let actual = vm.process(&mut frame).audio;
        assert_eq!(
            fixed.process(&mut copy),
            actual,
            "fixed vs VM at sample {i}"
        );
        let phase = ((i + 1) as f64 * f64::from(rate.clamp(0., 1.)).powi(4) / 1024.).fract();
        let offset = ((1. + (std::f64::consts::TAU * phase).sin())
            * f64::from(depth.clamp(0., 1.)).powi(4)
            * 1024.)
            .round_ties_even() as usize;
        let mut wet = [0.; 2];
        for line in 0..count {
            let mut write = [0.; 2];
            for ch in 0..2 {
                let age = lengths[line][ch].saturating_sub(offset).max(1);
                let tap = if i < age {
                    0.
                } else {
                    histories[line][i - age][ch]
                };
                wet[ch] += tap;
                let state = &mut memory[line][ch];
                *state = tap + damp * (*state - tap);
                write[ch] = audio[ch] * gain + feedback * *state;
            }
            histories[line].push(write);
        }
        for ch in 0..2 {
            let x = wet[ch] + dry.clamp(0., 1.) * audio[ch];
            let y = x - last_x[ch] + 0.99609375 * last_y[ch];
            assert!(
                (actual[ch] - y).abs() < 0.00001,
                "time={time} count={count} sample={i} ch={ch} expected {y}, got {}",
                actual[ch]
            );
            last_x[ch] = x;
            last_y[ch] = y;
        }
    }
}

fn pulse(i: usize) -> [f32; 2] {
    if i == 0 { [1., -0.375] } else { [0.; 2] }
}

// SPEC.md §78.1 – Tid och tonhöjd, §78.3 – Verifiering
fn check_taps(sr: u32, bpm: u32, mode: f32, time: f32, note: u8, taps: &[[usize; 2]]) {
    let (live, fx) = graph(&[]);
    let mut vm = live.with_bpm(bpm).compile(sr).unwrap().voice();
    let settings = [
        (fx, "mode", mode),
        (fx, "time", time),
        (fx, "count", taps.len() as f32),
        (fx, "pregain", 1.),
        (fx, "feedback", 0.),
        (fx, "dry", 0.),
    ];
    for (id, name, value) in settings {
        vm.set_input(id, name, value).unwrap();
    }
    let patch = Patch::compile_fixed_graph(graph(&[]).0.with_bpm(bpm), sr, &settings).unwrap();
    let mut stack = patch.voice();
    let mut old_x = [0.; 2];
    let mut old_y = [0.; 2];
    for i in 0..=*taps.iter().flatten().max().unwrap() + 2 {
        let mut frame = Frame {
            audio: pulse(i),
            gate: note != 0,
            note,
            ..Frame::default()
        };
        let mut copy = frame;
        let pair = vm.process(&mut frame).audio;
        assert_eq!(pair, stack.process(&mut copy), "stack sample {i}");
        for ch in 0..2 {
            let x = pulse(0)[ch] * taps.iter().filter(|tap| tap[ch] == i).count() as f32;
            let y = x - old_x[ch] + 0.99609375 * old_y[ch];
            assert_eq!(
                pair[ch], y,
                "sr={sr} bpm={bpm} time={time} note={note} ch={ch} sample={i}"
            );
            old_x[ch] = x;
            old_y[ch] = y;
        }
    }
}

// SPEC.md §78.1 – Tid och tonhöjd
#[test]
fn sync_counts_four_beats_rounds_half_up_and_scales_parallel_lines() {
    check_taps(48000, 120, 1., 8., 0, &[[12000; 2]]);
    check_taps(44100, 192, 1., 2., 0, &[[27563; 2]]);
    check_taps(44100, 137, 1., 7., 0, &[[11036; 2]]);
    check_taps(96000, 120, 1., 1., 0, &[[48000; 2]]);
    check_taps(
        44100,
        120,
        1.,
        8.,
        0,
        &[[1116, 1140], [1188, 1212], [1276, 1300]],
    );
    check_taps(
        48000,
        127,
        1.,
        7.,
        0,
        &[[1312, 1340], [1396, 1425], [1500, 1528]],
    );
    // Outside the UI's 1..64 range, the DSP must still cap the denominator.
    check_taps(44100, 149, 1., 1000., 0, &[[1110; 2]]);
    check_taps(96000, 120, 1., 1., 0, &[[6000; 2]; 8]);
    // Odd denominator. The third left delay is 5965.50244 samples.
    check_taps(
        32000,
        149,
        1.,
        1.,
        0,
        &[[5217, 5330], [5554, 5666], [5966, 6000]],
    );
}

// SPEC.md §78.1 – Tid och tonhöjd
#[test]
fn note_uses_the_played_key_plus_transposition_with_a4_fallback_and_caps() {
    for (note, key, period) in [
        (0, 58., 109),
        (121, 58., 109),
        (0, 70., 55),
        (46, 70., 109),
        (62, 58., 87),
        (120, 120., 1),
        (0, 1000., 3),
    ] {
        check_taps(48000, 120, 2., key, note, &[[period; 2]]);
    }
    check_taps(96000, 120, 2., 1., 1, &[[48000; 2]]);
    check_taps(48000, 120, 2., 58., 46, &[[22, 23], [24, 24], [25, 26]]);
}

// SPEC.md §77.3 – Verifiering
#[test]
fn single_delay_rounds_half_up_caps_each_channel_and_filters_dry_and_wet() {
    for (sr, time, samples) in [(44100, 5, 930), (96000, 1000, 48020)] {
        check(
            sr,
            samples,
            time,
            1,
            [0.5, 0.75, -0.5, 0.25, 0., 0.],
            &[],
            pulse,
        );
    }
}

// SPEC.md §77.3 – Verifiering
#[test]
fn parallel_lines_have_independent_stereo_lengths_gain_and_feedback_memory() {
    check(
        44100,
        2048,
        25,
        8,
        [0.4, 0.75, -0.625, 0.375, 0., 0.],
        &[],
        |i| [(i % 37) as f32 / 64., -((i % 23) as f32) / 32.],
    );
    for (sr, time, count, samples) in [
        (44100, 250, 8, 4100),
        (48000, 100, 3, 1500),
        // Just below a half sample (third left and sixth right) and
        // exactly 253.5 samples (third right).
        (48000, 921, 3, 5150),
        (32000, 551, 6, 2450),
        (11025, 195, 3, 290),
        (96000, 1000, 8, 6020),
    ] {
        check(
            sr,
            samples,
            time,
            count,
            [1., 0., 0.625, 0.375, 0., 0.],
            &[],
            pulse,
        );
    }
}

// SPEC.md §77.3 – Verifiering
#[test]
fn modulation_moves_read_position_before_output_and_clamps_summed_controls() {
    // At zero rate this Float32 depth produces an exact half-step.
    // Round to the even offset 36, so a 48-sample ring echoes after 12.
    let depth = 0.43450844_f32;
    assert_eq!((depth * depth).powi(2) * 1024., 36.5);
    check(48000, 50, 1, 1, [1., 0., 0., 0., 0., depth], &[], pulse);
    check(
        48000,
        2050,
        4,
        1,
        [0.5, 0.25, -0.75, 0.5, 0.25, 0.25],
        &[
            ("pregain", 0.25),
            ("feedback", 0.25),
            ("damp", -0.25),
            ("rate", 0.25),
            ("depth", 0.25),
        ],
        |i| [(i % 31) as f32 / 32., -((i % 23) as f32) / 32.],
    );
    for sign in [1., -1.] {
        check(
            44100,
            256,
            1,
            8,
            [0.5, 0.5, 0., 0.5, 0.5, 0.5],
            &[
                ("pregain", 2.),
                ("feedback", sign * 2.),
                ("damp", 2.),
                ("rate", 2.),
                ("depth", 2.),
            ],
            pulse,
        );
    }
}

// SPEC.md §77.3 – Verifiering, §78.3 – Verifiering
#[test]
fn live_length_and_count_changes_remain_finite_and_channel_local() {
    let (live, fx) = graph(&[]);
    let mut vm = live.compile(48000).unwrap().voice();
    let patch = Patch::compile_graph(graph(&[]).0, 48000).unwrap();
    let mut stack = patch.voice();
    for (mode, time, count, frames) in [
        (0., 1000., 1., 6100),
        (2., 58., 8., 100),
        (1., 8., 3., 2500),
        (0., 1., 1., 200),
    ] {
        for (name, value) in [("mode", mode), ("time", time), ("count", count)] {
            vm.set_input(fx, name, value).unwrap();
            stack.set_node_input(fx, name, value).unwrap();
        }
        for i in 0..frames {
            let mut frame = Frame {
                audio: [pulse(i)[0], 0.],
                gate: true,
                ..Frame::default()
            };
            let mut copy = frame;
            let pair = vm.process(&mut frame).audio;
            assert_eq!(pair, stack.process(&mut copy));
            assert!(pair[0].is_finite());
            assert_eq!(pair[1], 0.);
        }
    }
}

// SPEC.md §77.2 – Linjer och modulation
#[test]
fn slowing_down_halfway_through_a_sweep_keeps_the_read_head_moving() {
    let (graph, fx) = graph(&[]);
    let mut vm = graph.compile(48000).unwrap().voice();
    for (name, value) in [
        ("time", 25.),
        ("dry", 0.),
        ("pregain", 1.),
        ("feedback", 0.),
        ("rate", 1.),
        ("depth", 1.),
    ] {
        vm.set_input(fx, name, value).unwrap();
    }
    for _ in 0..512 {
        vm.process(&mut Frame::default());
    }
    // At half a turn, float addition would lose this 2^-26 turn step.
    // After 10000 steps the read offset rounds to 1023 instead of 1024.
    vm.set_input(fx, "rate", 0.0625).unwrap();
    for i in 0..=10177 {
        let mut frame = Frame {
            audio: if i == 10000 { [1., 0.] } else { [0.; 2] },
            ..Frame::default()
        };
        let expected = if i == 10177 { [1., 0.] } else { [0.; 2] };
        assert_eq!(vm.process(&mut frame).audio, expected, "sample {i}");
    }
}
