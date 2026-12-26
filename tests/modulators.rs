use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

const AD: &str = include_str!("../src/designer/model/ad.dsp");
const DECAY: &str = include_str!("../src/designer/model/decay.dsp");
const PITCH: &str = include_str!("../src/designer/model/pitch_envelope.dsp");
const HOLD: &str = include_str!("../src/designer/model/sample_hold.dsp");
const SLEW: &str = include_str!("../src/designer/model/slew.dsp");

fn check(
    source: &str,
    rate: u32,
    controls: &[(&str, f32)],
    frames: impl IntoIterator<Item = (Frame, f32)>,
) {
    let envelope = source == AD || source == DECAY;
    let setup = || {
        let mut g = Graph::default();
        let input = g.add("audioin a,b; out x; out y; x=a; y=b;").unwrap();
        let node = g.add(source).unwrap();
        if envelope {
            g.select_active(node, true).unwrap();
        }
        if source == HOLD || source == SLEW {
            g.connect(input, "x", node, "x").unwrap();
        }
        if source == HOLD {
            g.connect(input, "y", node, "clock").unwrap();
        }
        let out = g.add("in x; audioout l,r; l=x; r=x;").unwrap();
        g.connect(node, "value", out, "x").unwrap();
        g
    };
    let mut vm = setup().compile(rate).unwrap().voice();
    let live = Patch::compile_graph(setup(), rate).unwrap();
    let mut stack = live.voice();
    let mut settings = vec![];
    for &(name, value) in controls {
        vm.set_input(1, name, value).unwrap();
        stack.set_node_input(1, name, value).unwrap();
        settings.push((1, name, value));
    }
    let fixed = Patch::compile_fixed_graph(setup(), rate, &settings).unwrap();
    let mut frozen = fixed.voice();
    for (i, (frame, expected)) in frames.into_iter().enumerate() {
        let output = vm.process(&mut { frame });
        for (engine, sample, active) in [
            ("VM", output.audio[0], output.active),
            ("live", stack.process(&mut { frame })[0], stack.active()),
            ("fixed", frozen.process(&mut { frame })[0], frozen.active()),
        ] {
            assert!(
                (sample - expected).abs() < 1e-6,
                "{engine} sample {i}: expected {expected}, got {sample}"
            );
            let expected_active = if envelope { expected > 0. } else { frame.gate };
            assert_eq!(active, expected_active, "{engine} sample {i}");
        }
    }
}

fn note(gate: bool, trigger: bool) -> Frame {
    Frame {
        gate,
        trigger,
        ..Default::default()
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn ad_rounds_each_stage_restarts_and_finishes_after_gate_off() {
    let on = note(true, true);
    let off = note(false, true);
    let idle = note(false, false);
    check(
        AD,
        1500,
        &[("attack", 1.), ("decay", 3.)],
        [
            (idle, 0.),
            (on, 0.5),
            (off, 1.),
            (idle, 0.8),
            (on, 0.5),
            (off, 1.),
            (idle, 0.8),
            (idle, 0.6),
            (idle, 0.4),
            (idle, 0.2),
            (idle, 0.),
            (idle, 0.),
        ],
    );
    check(
        AD,
        200,
        &[("attack", 1.), ("decay", 1.)],
        [(on, 1.), (off, 0.)],
    );
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn envelope_times_round_half_samples_up_without_overflow() {
    // 1525 ms at 44100 Hz is exactly 67252.5 samples.
    let len = 67_253;
    check(
        AD,
        44_100,
        &[("attack", 1525.), ("decay", 1525.)],
        (1..=2 * len).map(|i| {
            let level = i.min(2 * len - i) as f32 / len as f32;
            (note(true, i == 1), level)
        }),
    );
    for source in [DECAY, PITCH] {
        check(
            source,
            44_100,
            &[("decay", 1525.)],
            (0..=len).map(|i| (note(true, i == 0), (len - i) as f32 / len as f32)),
        );
        check(
            source,
            768_000,
            &[("decay", 5000.)],
            (0..=16).map(|i| (note(true, i == 0), (3_840_000 - i) as f32 / 3_840_000.)),
        );
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn one_shots_peak_immediately_and_pitch_only_scales_in_octaves() {
    let on = note(true, true);
    let hold = note(true, false);
    let off = note(false, true);
    let idle = note(false, false);
    let frames = [
        (idle, 0.),
        (on, 1.),
        (hold, 0.75),
        (on, 1.),
        (off, 0.75),
        (idle, 0.5),
        (idle, 0.25),
        (idle, 0.),
        (idle, 0.),
    ];
    check(DECAY, 20, &[], frames);
    check(PITCH, 20, &[], frames);
    check(
        PITCH,
        1000,
        &[("decay", 4.), ("amount", -24.)],
        frames.map(|(frame, level)| (frame, level * -2.)),
    );
}

fn audio(audio: [f32; 2]) -> Frame {
    Frame {
        audio,
        ..Default::default()
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn sample_hold_only_updates_on_positive_edges() {
    check(
        HOLD,
        48000,
        &[],
        [
            (audio([1., 0.]), 0.),
            (audio([2., 0.5]), 2.),
            (audio([3., 1.]), 2.),
            (audio([4., -1.]), 2.),
            (audio([-5., 1.]), -5.),
            (audio([6., 0.]), -5.),
            (audio([7., 1.]), 7.),
        ],
    );
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn slew_limits_both_directions_without_overshoot() {
    let frames = [
        (audio([1., 0.]), 0.25),
        (audio([0.4, 0.]), 0.4),
        (audio([-1., 0.]), 0.15),
        (audio([-1., 0.]), -0.1),
        (audio([0., 0.]), 0.),
    ];
    check(SLEW, 80, &[], frames);
    check(SLEW, 1000, &[("time", 4.)], frames);
}
