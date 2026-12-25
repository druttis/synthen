use synthen::{
    dsp::{self, Kind, Storage, Type},
    stack::Patch,
    vm::{Frame, Graph},
};

// SPEC.md §6 – Modulationsingångar med modin
#[test]
fn modulation_is_a_read_only_float_with_a_bipolar_depth() {
    let program = dsp::compile(r#"modin fm; modin pm "Phase" = -0.5; modin rm = 1;"#).unwrap();
    for (binding, (label, amount)) in
        program
            .bindings
            .iter()
            .zip([("fm", 0.), ("Phase", -0.5), ("rm", 127. / 128.)])
    {
        assert_eq!(binding.kind, Kind::Modulation);
        assert_eq!(binding.ty(), Type::Float);
        let control = binding.control.as_ref().unwrap();
        assert_eq!(control.label, label);
        assert_eq!(control.storage().unwrap(), Storage::I8);
        assert_eq!(control.range(), (-1., 127. / 128.));
        assert_eq!(binding.initial, amount);
    }
    for source in [
        "modin fm; fm=1;",
        "modin fm; fm+=1;",
        "modin fm = -1.01;",
        "modin fm = 2;",
        "modin fm; in fm;",
        "in modin;",
        r#"modin x "";"#,
    ] {
        assert!(dsp::compile(source).is_err(), "{source}");
    }
}

fn graph(source: &str, wires: usize) -> Graph {
    let mut g = Graph::default();
    g.add(source).unwrap();
    g.add("audioin a,b; out x; out y; x=a; y=b;").unwrap();
    for name in ["x", "y"].into_iter().take(wires) {
        g.connect(1, name, 0, "fm").unwrap();
    }
    g
}

// SPEC.md §8 – Verifieringsfall för första prototypen
// SPEC.md §7 – Grafkopplingar i stackspelaren
#[test]
fn depth_survives_live_changes_and_is_independent_per_voice() {
    let source = r#"nparam freq "Frequency" [0,1] = 0.5;
        modin fm "Freq Mod" = 0.5; audioout l,r; l=freq+fm; r=fm;"#;
    for wires in 0..=2 {
        let reference = graph(source, wires).compile(48000).unwrap();
        let mut patch = Patch::compile_graph(graph(source, wires), 48000).unwrap();
        patch.set_default(0, "fm", 0.5).unwrap();
        let mut a = reference.voice();
        let mut b = patch.voice();
        let mut untouched = patch.voice();
        let mut frame = Frame {
            audio: [0.75, -0.25],
            ..Frame::default()
        };
        let sum = [0f32, 0.75, 0.5][wires];
        let expected = |amount: f32| [0.5 + sum * amount, sum * amount];
        assert_eq!(a.process(&mut frame).audio, expected(0.5));
        assert_eq!(b.process(&mut frame), expected(0.5));
        for (raw, amount) in [
            (-0.5, -0.5),
            (1., 127. / 128.),
            (-0.5 / 128., -1. / 128.),
            (-2., -1.),
            (0., 0.),
        ] {
            a.set_input(0, "fm", raw).unwrap();
            b.set_node_input(0, "fm", raw).unwrap();
            assert_eq!(a.process(&mut frame).audio, expected(amount));
            assert_eq!(b.process(&mut frame), expected(amount));
            assert_eq!(untouched.process(&mut frame), expected(0.5));
        }
    }
}

// SPEC.md §7 – Grafkopplingar i stackspelaren
#[test]
fn feedback_modulates_the_previous_sample_even_after_an_output_write() {
    let build = || {
        let mut g = Graph::default();
        g.add("modin fm = 0.5; out x; audioout l,r; x=1; l=fm; x+=fm; r=fm;")
            .unwrap();
        g.connect(0, "x", 0, "fm").unwrap();
        g
    };
    let patch = Patch::compile_graph(build(), 48000).unwrap();
    let mut a = build().compile(48000).unwrap().voice();
    let mut b = patch.voice();
    for value in [0., 0.5, 0.75, 0.875] {
        assert_eq!(a.process(&mut Frame::default()).audio, [value; 2]);
        assert_eq!(b.process(&mut Frame::default()), [value; 2]);
    }
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn disconnected_modulation_folds_to_zero_and_single_cable_needs_no_product_slot() {
    let source = "modin fm = 0.75; audioout l,r; if fm { l=random(); } else { l=0.5; }";
    let fixed = Patch::compile(&[source], 48000).unwrap();
    let hand = Patch::compile(&["audioout l,r; l=0.5;"], 48000).unwrap();
    assert_eq!(fixed.bytes(), hand.bytes());
    assert_eq!(fixed.slots(), 0);
    assert_eq!(fixed.random_streams(), 0);
    let live = Patch::compile_graph(graph("modin fm; audioout l,r; l=fm;", 1), 48000).unwrap();
    assert_eq!(live.slots(), 3); // x, y and the editable depth
    assert_eq!(live.stack_depth(), 2);
}

// SPEC.md §6 – Modulationsingångar med modin
// SPEC.md §7 – Grafkopplingar i stackspelaren
#[test]
fn modulation_in_loops_preserves_the_original_source_for_other_receivers() {
    let source = "modin fm = -0.5; audioout l,r; for i in 0..4 { l+=fm; }";
    for wires in [1, 2] {
        let build = || {
            let mut g = graph(source, wires);
            g.add("in dry; audioout l,r; r=dry;").unwrap();
            g.connect(1, "x", 2, "dry").unwrap();
            g
        };
        let patch = Patch::compile_graph(build(), 48000).unwrap();
        let mut a = build().compile(48000).unwrap().voice();
        let mut b = patch.voice();
        let mut frame = Frame {
            audio: [0.75, -0.25],
            ..Frame::default()
        };
        let expected = [if wires == 1 { -1.5 } else { -1. }, 0.75];
        assert_eq!(a.process(&mut frame).audio, expected);
        assert_eq!(b.process(&mut frame), expected);
        assert_eq!(b.node_output(1, "x"), Some(0.75));
    }
}

// SPEC.md §7 – Första stackspelaren
#[test]
fn inline_modulation_counts_both_operands_toward_the_stack_limit() {
    let build = |depth| {
        let expr = (0..depth).fold("fm".to_owned(), |rhs, _| format!("a-({rhs})"));
        graph(
            &format!("modin fm; audioin a,b; audioout l,r; l={expr};"),
            1,
        )
    };
    assert_eq!(
        Patch::compile_graph(build(6), 48000).unwrap().stack_depth(),
        8
    );
    assert!(Patch::compile_graph(build(7), 48000).is_err());
}
