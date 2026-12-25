use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

const RATE: u32 = 48_000;

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn current_controls_specialize_branches_and_remove_unused_signal_paths() {
    let mut graph = Graph::default();
    let source = graph.add("audioin a,b; out x; x = sin(a);").unwrap();
    let sink = graph
        .add(
            r#"
        in signal; param mode "Mode" ["Input", "Fixed"];
        nparam level "Level" [0, 2]; out unused; audioout l,r;
        unused = signal * signal;
        if mode == 0 { l = signal; } else { l = level; }
        r = l;
    "#,
        )
        .unwrap();
    graph.connect(source, "x", sink, "signal").unwrap();
    // A disconnected cycle has no observable consumer, despite both outputs being wired.
    let a = graph.add("in x; out y; y = x + 1;").unwrap();
    let b = graph.add("in x; out y; y = x * 0.5;").unwrap();
    graph.connect(a, "y", b, "x").unwrap();
    graph.connect(b, "y", a, "x").unwrap();
    let controls = [(sink, "mode", 0.9), (sink, "level", 0.501)];
    let mut fixed = Patch::compile_fixed_graph(graph, RATE, &controls).unwrap();
    let hand = Patch::compile(&["audioout l,r; l=0.5; r=l;"], RATE).unwrap();
    assert_eq!(fixed.slots(), hand.slots());
    assert!(fixed.bytes().len() <= hand.bytes().len());
    assert_eq!(fixed.voice().process(&mut Frame::default()), [0.5; 2]);
    for (node, name, _) in controls {
        assert!(fixed.set_default(node, name, 0.).is_err());
        assert!(fixed.voice().set_node_input(node, name, 0.).is_err());
    }
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn fixed_modulation_preserves_sums_feedback_and_selected_voice_lifetime() {
    let build = || {
        let mut graph = Graph::default();
        let sink = graph
            .add(
                "in prev; modin fm; out y; audioout l,r;
            if fm { y = prev * 0.5 + fm; } else { y = prev; }
            l = y; r = prev;",
            )
            .unwrap();
        let source = graph.add("audioin a,b; out x; out z; x=a; z=b;").unwrap();
        graph.connect(source, "x", sink, "fm").unwrap();
        graph.connect(source, "z", sink, "fm").unwrap();
        graph.connect(sink, "y", sink, "prev").unwrap();
        let env = graph.add("gtin g,t; aout active; active=g || t;").unwrap();
        graph.select_active(env, true).unwrap();
        let ignored = graph.add("aout active; active=1;").unwrap();
        graph.select_active(ignored, false).unwrap();
        graph
    };
    let fixed = Patch::compile_fixed_graph(build(), RATE, &[(0, "fm", -0.5)]).unwrap();
    let live = Patch::compile_graph(build(), RATE).unwrap();
    let mut reference = live.voice();
    reference.set_node_input(0, "fm", -0.5).unwrap();
    let mut voice = fixed.voice();
    for i in 0..8 {
        let mut frame = Frame {
            audio: [0.75, if i % 2 == 0 { -0.25 } else { -0.75 }],
            trigger: i == 0 || i == 4,
            gate: i < 4,
            ..Default::default()
        };
        let mut copy = frame;
        let actual = voice.process(&mut frame);
        assert_eq!(actual, reference.process(&mut copy));
        assert_eq!(voice.active(), i <= 4);
        assert_eq!(voice.active(), reference.active());
    }
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn draws_on_unused_outputs_still_advance_the_shared_generator() {
    let build = || {
        let mut graph = Graph::default();
        graph
            .add("gtin g,t; out unused; if t { unused=random(); }")
            .unwrap();
        graph.add("audioout l,r; l=random(); r=random();").unwrap();
        graph
    };
    let fixed = Patch::compile_fixed_graph(build(), RATE, &[]).unwrap();
    let mut voice = fixed.voice_with_seed(345);
    let mut reference = build().compile(RATE).unwrap().voice_with_seed(345);
    for i in 0..32 {
        let mut frame = Frame {
            trigger: i % 3 == 0,
            ..Default::default()
        };
        let mut copy = frame;
        assert_eq!(
            voice.process(&mut frame),
            reference.process(&mut copy).audio
        );
    }
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn zero_depth_still_multiplies_an_unbounded_signal() {
    let mut graph = Graph::default();
    let source = graph.add("audioin a,b; out x; x=a;").unwrap();
    let sink = graph
        .add("modin fm; audioout l,r; l=fm; r=1.0/fm;")
        .unwrap();
    graph.connect(source, "x", sink, "fm").unwrap();
    let fixed = Patch::compile_fixed_graph(graph, RATE, &[]).unwrap();
    let mut voice = fixed.voice();
    for sample in [-1., 1., f32::INFINITY, f32::NAN] {
        let [left, right] = voice.process(&mut Frame {
            audio: [sample, 0.],
            ..Default::default()
        });
        if sample.is_finite() {
            assert_eq!(right, f32::INFINITY.copysign(sample));
        } else {
            assert!(left.is_nan() && right.is_nan());
        }
    }
}
