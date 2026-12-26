use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

const WHITE: &str = include_str!("../src/designer/model/white_noise.dsp");
const PINK: &str = include_str!("../src/designer/model/pink_noise.dsp");
const BROWN: &str = include_str!("../src/designer/model/brown_noise.dsp");
const FM: &str = include_str!("../src/designer/model/fm_operator.dsp");
const SAW: &str = include_str!("../src/designer/model/supersaw.dsp");
const STRING: &str = include_str!("../src/designer/model/karplus_strong.dsp");

fn check(
    source: &str,
    sr: u32,
    settings: &[(&str, f32)],
    cases: impl IntoIterator<Item = (Frame, f32)>,
) {
    let graph = || {
        let mut g = Graph::default();
        let input = g.add("audioin a,b; out x; x=a;").unwrap();
        let src = g.add(source).unwrap();
        if source == FM {
            g.connect(input, "x", src, "fm").unwrap();
        }
        let sink = g.add("in x; audioout l,r; l=x; r=x;").unwrap();
        g.connect(src, "value", sink, "x").unwrap();
        g
    };
    let mut vm = graph().compile(sr).unwrap().voice_with_seed(1);
    let live = Patch::compile_graph(graph(), sr).unwrap();
    let mut editable = live.voice_with_seed(1);
    let mut controls = vec![];
    for &(key, value) in settings {
        vm.set_input(1, key, value).unwrap();
        editable.set_node_input(1, key, value).unwrap();
        controls.push((1, key, value));
    }
    let frozen = Patch::compile_fixed_graph(graph(), sr, &controls).unwrap();
    let mut fixed = frozen.voice_with_seed(1);
    for (i, (frame, expected)) in cases.into_iter().enumerate() {
        for (engine, actual) in [
            ("VM", vm.process(&mut { frame }).audio),
            ("live", editable.process(&mut { frame })),
            ("fixed", fixed.process(&mut { frame })),
        ] {
            assert!(
                (actual[0] - expected).abs() < 0.000002,
                "{engine} sample {i} {settings:?}: {actual:?} expected {expected}"
            );
        }
    }
}

// SPEC.md §6 – DSP-språk
fn noise() -> impl FnMut() -> f32 {
    // Independent wide-integer reference for the mixed seed 1.
    let mut state = 0x9e37_79b9_u64;
    move || {
        state = (125 * state + 1) % (1_u64 << 32);
        (state >> 16) as i16 as f32 / 32_768.0
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn noise_filters_share_one_draw_per_sample() {
    for source in [WHITE, PINK, BROWN] {
        let mut draw = noise();
        let mut bands = [0.; 3];
        let mut brown = 0.;
        check(
            source,
            48000,
            &[],
            (0..4096).map(|_| {
                let white = draw();
                let expected = match source {
                    WHITE => white,
                    PINK => {
                        for (state, pole) in bands.iter_mut().zip([0.998, 0.96, 0.6]) {
                            *state = pole * *state + (1. - pole) * white;
                        }
                        0.78 * bands[0] + 0.16 * bands[1] + 0.045 * bands[2] + 0.015 * white
                    }
                    _ => {
                        brown = (0.995 * brown + 0.05 * white).clamp(-1., 1.);
                        brown
                    }
                };
                (Frame::default(), expected)
            }),
        );
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn fm_offsets_only_readout_and_saws_detune_symmetrically() {
    let frame = |i| Frame {
        gate: i != 2,
        trigger: i != 1,
        note: 70,
        audio: [0.125, 0.],
        ..Default::default()
    };
    check(
        FM,
        7040,
        &[("ratio", 2.), ("index", 2.)],
        [0., -1., 0., 0.]
            .into_iter()
            .enumerate()
            .map(|(i, expected)| (frame(i), expected)),
    );
    for spread in [0., 12., 100.] {
        check(
            SAW,
            7040,
            &[("spread", spread)],
            [1., 2., 3., 1.]
                .into_iter()
                .enumerate()
                .map(|(i, elapsed)| {
                    let sum = [-spread, 0., spread]
                        .into_iter()
                        .map(|c| 2. * elapsed * (c / 1200.).exp2() / 8. - 1.)
                        .sum::<f32>();
                    (frame(i), sum / 3.)
                }),
        );
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn string_excites_one_period_then_feeds_back_until_retrigger() {
    for (rate, period) in [(440, 2), (2048, 5), (2_000_000, 4096)] {
        let mut draw = noise();
        let mut ring = std::collections::VecDeque::new();
        let silent = std::iter::once((Frame::default(), 0.));
        let notes = (0..period * 4).map(|i| {
            let trigger = i % (2 * period) == 0;
            if trigger {
                ring.clear();
            }
            let expected = if ring.len() < period {
                draw()
            } else {
                let prev = ring.pop_front().unwrap();
                (prev + ring[0]) * 0.49
            };
            ring.push_back(expected);
            (
                Frame {
                    note: 58,
                    gate: trigger,
                    trigger,
                    ..Default::default()
                },
                expected,
            )
        });
        check(STRING, rate, &[], silent.chain(notes));
    }
}
