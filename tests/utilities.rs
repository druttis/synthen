use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

const MONO: [&str; 2] = ["value", "value"];
const STEREO: [&str; 2] = ["left", "right"];

fn check(
    source: &str,
    ports: &[&str],
    settings: &[(&str, f32)],
    outputs: [&str; 2],
    samples: &[(Frame, [f32; 2])],
) {
    let graph = || {
        let mut g = Graph::default();
        let input = g
            .add("audioin a,b; out p; out q; out s; out t; p=a; q=b; s=0.5; t=-0.125;")
            .unwrap();
        let node = g.add(source).unwrap();
        let sink = g.add("in x; in y; audioout l,r; l=x; r=y;").unwrap();
        for (src, dst) in ["p", "q", "s", "t"].into_iter().zip(ports) {
            g.connect(input, src, node, dst).unwrap();
        }
        for (src, dst) in outputs.into_iter().zip(["x", "y"]) {
            g.connect(node, src, sink, dst).unwrap();
        }
        g
    };
    let mut vm = graph().compile(48000).unwrap().voice();
    let live = Patch::compile_graph(graph(), 48000).unwrap();
    let mut stack = live.voice();
    let mut controls = vec![];
    for &(name, value) in settings {
        vm.set_input(1, name, value).unwrap();
        stack.set_node_input(1, name, value).unwrap();
        controls.push((1, name, value));
    }
    let frozen = Patch::compile_fixed_graph(graph(), 48000, &controls).unwrap();
    let mut fixed = frozen.voice();
    for &(frame, expected) in samples {
        let [mut a, mut b, mut c] = [frame; 3];
        for (engine, actual) in [
            ("VM", vm.process(&mut a).audio),
            ("stack", stack.process(&mut b)),
            ("fixed", fixed.process(&mut c)),
        ] {
            assert_eq!(actual, expected, "{engine} {source} {settings:?} {frame:?}");
        }
    }
}

fn sample(audio: [f32; 2]) -> Frame {
    Frame {
        audio,
        ..Default::default()
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn constants_mixer_and_crossfade() {
    let f = sample([-0.75, 0.25]);
    let constant = include_str!("../src/designer/model/constant.dsp");
    check(constant, &[], &[], MONO, &[(f, [0.; 2])]);
    check(constant, &[], &[("amount", -25.)], MONO, &[(f, [-0.25; 2])]);
    let mixer = include_str!("../src/designer/model/mixer.dsp");
    let abcd = ["a", "b", "c", "d"];
    check(mixer, &abcd, &[], MONO, &[(f, [-0.125; 2])]);
    check(
        mixer,
        &abcd,
        &[
            ("levela", 50.),
            ("levelb", 0.),
            ("levelc", 25.),
            ("leveld", 75.),
        ],
        MONO,
        &[(f, [-0.34375; 2])],
    );
    let fade = include_str!("../src/designer/model/crossfade.dsp");
    check(fade, &["a", "b"], &[], MONO, &[(f, [-0.25; 2])]);
    for (mix, expected) in [(0., -0.75), (25., -0.5), (100., 0.25)] {
        check(
            fade,
            &["a", "b"],
            &[("mix", mix)],
            MONO,
            &[(f, [expected; 2])],
        );
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn linear_pan_and_mid_side_width() {
    let f = sample([-0.75, 0.25]);
    let pan = include_str!("../src/designer/model/pan.dsp");
    check(pan, &["x"], &[], STEREO, &[(f, [-0.375; 2])]);
    for (pos, expected) in [
        (-100., [-0.75, 0.]),
        (50., [-0.1875, -0.5625]),
        (100., [0., -0.75]),
    ] {
        check(pan, &["x"], &[("pan", pos)], STEREO, &[(f, expected)]);
    }
    let width = include_str!("../src/designer/model/stereo_width.dsp");
    check(width, &["l", "r"], &[], STEREO, &[(f, f.audio)]);
    for (amount, expected) in [(0., [-0.25; 2]), (200., [-1.25, 0.75])] {
        check(
            width,
            &["l", "r"],
            &[("width", amount)],
            STEREO,
            &[(f, expected)],
        );
    }
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn order_independent_bounds_and_signs() {
    let f = sample([-2., 0.25]);
    let g = sample([1.5, -0.5]);
    let clamp = include_str!("../src/designer/model/clamp.dsp");
    check(clamp, &["x"], &[], MONO, &[(f, [-1.; 2]), (g, [1.; 2])]);
    check(
        clamp,
        &["x"],
        &[("low", 25.), ("high", -50.)],
        MONO,
        &[(f, [-0.5; 2]), (g, [0.25; 2]), (sample([0., 0.]), [0.; 2])],
    );
    check(
        include_str!("../src/designer/model/abs.dsp"),
        &["x"],
        &[],
        MONO,
        &[(f, [2.; 2]), (g, [1.5; 2])],
    );
    check(
        include_str!("../src/designer/model/invert.dsp"),
        &["x"],
        &[],
        MONO,
        &[(f, [2.; 2]), (g, [-1.5; 2])],
    );
    check(
        include_str!("../src/designer/model/min.dsp"),
        &["a", "b"],
        &[],
        MONO,
        &[(f, [-2.; 2]), (g, [-0.5; 2])],
    );
    check(
        include_str!("../src/designer/model/max.dsp"),
        &["a", "b"],
        &[],
        MONO,
        &[(f, [0.25; 2]), (g, [1.5; 2])],
    );
}

// SPEC.md §10 – Verktyg, ljudkällor och modulation
#[test]
fn voice_sources_preserve_trigger_independently_of_gate() {
    let on = Frame {
        gate: true,
        trigger: true,
        note: 58,
        velocity: 0.625,
        ..Default::default()
    };
    let held = Frame {
        trigger: false,
        ..on
    };
    let off = Frame { gate: false, ..on };
    check(
        include_str!("../src/designer/model/note.dsp"),
        &[],
        &[],
        MONO,
        &[(on, [58.; 2])],
    );
    check(
        include_str!("../src/designer/model/velocity.dsp"),
        &[],
        &[],
        MONO,
        &[(on, [0.625; 2])],
    );
    check(
        include_str!("../src/designer/model/gate.dsp"),
        &[],
        &[],
        ["value", "pulse"],
        &[
            (on, [1., 1.]),
            (held, [1., 0.]),
            (off, [0., 1.]),
            (Frame::default(), [0., 0.]),
        ],
    );
}
