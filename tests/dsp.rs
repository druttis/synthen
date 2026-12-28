use synthen::dsp::{Kind, Op, Slot, compile};

// SPEC.md §30 – Explicit typ för lokala DSP-variabler, §17.2 – Projektminne
#[test]
fn typed_memory_persists_per_instance_alongside_shared_project_storage() {
    use synthen::{
        stack::Patch,
        vm::{Frame, Graph},
    };
    let graph = || {
        let mut g = Graph::default();
        let project = "global int tick=2; global float history[2]; const float step=0.5;";
        g.add_project(project, "history[1] = history[1] + step; tick += 1;")
            .unwrap();
        g.add_project(
            project,
            "float state=1; int n=1; float a[2]=0.25; int b[2]=2;
             audioout l,r; state += history[1]; a[n] = a[n] + state;
             b[n] = b[n] + tick; l=a[n]; r=float(b[n]);",
        )
        .unwrap();
        g
    };
    let vm = graph().compile(48000).unwrap();
    let stack = Patch::compile_graph(graph(), 48000).unwrap();
    let fixed = Patch::compile_fixed_graph(graph(), 48000, &[]).unwrap();
    for _ in 0..2 {
        let mut voice = vm.voice();
        let mut compiled = stack.voice();
        let mut optimized = fixed.voice();
        for expected in [[1.75, 5.], [4.25, 9.], [8.25, 14.]] {
            assert_eq!(voice.process(&mut Frame::default()).audio, expected);
            assert_eq!(compiled.process(&mut Frame::default()), expected);
            assert_eq!(optimized.process(&mut Frame::default()), expected);
        }
    }
}

// SPEC.md §6 – DSP-språk
#[test]
fn legacy_names_shadow_bpm_in_their_own_scope() {
    let src = "fn id(BPM) { return BPM; } float BPM; audioout l,r; BPM=42; l=BPM; r=id(73);";
    let patch = synthen::stack::Patch::compile_node(src, 48000).unwrap();
    assert_eq!(patch.voice().process(&mut Default::default()), [42., 73.]);
}

// SPEC.md §6 – DSP-språk, §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn bpm_is_a_read_only_float_in_both_backends() {
    use synthen::{
        stack::Patch,
        vm::{Frame, Graph},
    };
    assert!(compile("BPM = 60;").is_err());
    let graph = || {
        let mut g = Graph::default();
        g.add("fn beats(x) { return BPM * x; } audioout l,r; l=BPM/60; r=beats(DT);")
            .unwrap();
        g
    };
    for bpm in [None, Some(137)] {
        let build = || match bpm {
            Some(bpm) => graph().with_bpm(bpm),
            None => graph(),
        };
        let tempo = bpm.unwrap_or(125) as f32;
        let expected = [tempo / 60., tempo * (1. / 48000.)];
        let mut vm = build().compile(48000).unwrap().voice();
        assert_eq!(vm.process(&mut Frame::default()).audio, expected);
        for patch in [
            Patch::compile_graph(build(), 48000).unwrap(),
            Patch::compile_fixed_graph(build(), 48000, &[]).unwrap(),
        ] {
            assert_eq!(patch.voice().process(&mut Frame::default()), expected);
        }
    }
}

// SPEC.md §6 – Skalär delmängd för den första kompilatorn
#[test]
fn ar_example_keeps_gate_trigger_state_and_outputs_separate() {
    let source = include_str!("../SPEC.md")
        .split_once("Exempel på en AR-envelope")
        .unwrap()
        .1
        .split_once("~~~rust")
        .unwrap()
        .1
        .split_once("~~~")
        .unwrap()
        .0;
    let program = compile(source).unwrap();
    let slot = |name, kind| {
        Slot(
            program
                .bindings
                .iter()
                .position(|b| b.name == name && b.kind == kind)
                .unwrap(),
        )
    };
    let gate = slot("gate", Kind::Gate);
    let trigger = slot("trigger", Kind::Trigger);
    let level = slot("level", Kind::Local);
    let value = slot("value", Kind::Output);
    let active = slot("active", Kind::Active);
    assert_eq!(
        program.bindings[slot("attack", Kind::Parameter).0].initial,
        0.001
    );
    assert_eq!(
        program.bindings[slot("release", Kind::Parameter).0].initial,
        0.0001
    );
    assert!(program.ops.contains(&Op::Read(gate)));
    assert!(program.ops.contains(&Op::Read(trigger)));

    // Distinguish assignments inside the two branches from unconditional outputs.
    let mut effects = program
        .ops
        .iter()
        .filter(|op| matches!(op, Op::If(_) | Op::Else | Op::EndIf | Op::Write(..)));
    assert!(matches!(effects.next(), Some(Op::If(_))));
    assert!(matches!(effects.next(), Some(Op::Write(s, _)) if *s == level));
    assert_eq!(effects.next(), Some(&Op::EndIf));
    assert!(matches!(effects.next(), Some(Op::If(_))));
    assert!(matches!(effects.next(), Some(Op::Write(s, _)) if *s == level));
    assert_eq!(effects.next(), Some(&Op::Else));
    assert!(matches!(effects.next(), Some(Op::Write(s, _)) if *s == level));
    assert_eq!(effects.next(), Some(&Op::EndIf));
    assert!(matches!(effects.next(), Some(Op::Write(s, _)) if *s == value));
    assert!(matches!(effects.next(), Some(Op::Write(s, _)) if *s == active));
    assert_eq!(effects.next(), None);
}

// SPEC.md §6 – DSP-språk
#[test]
fn voice_and_stereo_bindings_with_global_constants() {
    let program = compile(
        "nin note; vin velocity; audioin l, r; audioout left, right;
         left = l * velocity * sin(note * TAU * DT);
         right = r * abs(floor(fract(PI)) - exp2(note / SR));",
    )
    .unwrap();
    for (name, kind) in [
        ("note", Kind::Note),
        ("velocity", Kind::Velocity),
        ("l", Kind::AudioInLeft),
        ("r", Kind::AudioInRight),
        ("left", Kind::AudioOutLeft),
        ("right", Kind::AudioOutRight),
    ] {
        assert!(
            program
                .bindings
                .iter()
                .any(|b| b.name == name && b.kind == kind)
        );
    }
}

// SPEC.md §6 – Skalär delmängd för den första kompilatorn
#[test]
fn signed_defaults_and_compound_assignments() {
    let prefix = "in x; param X = +.5; float _z1 = -2e-2; out y; // åäö\n";
    let program = compile(&format!(
        "{prefix}_z1 += x; _z1 -= X; y = _z1; y *= x; y /= X;"
    ))
    .unwrap();
    for (name, initial) in [("x", 0.0), ("X", 0.5), ("_z1", -0.02)] {
        assert_eq!(
            program
                .bindings
                .iter()
                .find(|b| b.name == name)
                .unwrap()
                .initial,
            initial
        );
    }
    assert_eq!(
        program,
        compile(&format!(
            "{prefix}_z1 = _z1 + x; _z1 = _z1 - X; y = _z1; y = y * x; y = y / X;"
        ))
        .unwrap()
    );
}

// SPEC.md §6 – Skalär delmängd för den första kompilatorn
#[test]
fn precedence_and_left_associativity_match_explicit_grouping() {
    let expression = |expr| compile(&format!("in a; in b; in c; out y; y = {expr};")).unwrap();
    for (implicit, explicit) in [
        ("a - b - c", "(a - b) - c"),
        ("a / b * c", "(a / b) * c"),
        (
            "!a || b && -c * +a + b <= c != a",
            "(!a) || (b && ((((-c) * (+a)) + b <= c) != a))",
        ),
    ] {
        assert_eq!(expression(implicit), expression(explicit));
    }
    assert_ne!(expression("a - b - c"), expression("a - (b - c)"));
}

// SPEC.md §6 – Skalär delmängd för den första kompilatorn
#[test]
fn invalid_syntax_names_and_assignments_report_positions() {
    for source in [
        "in x; out x;",
        "in SR;",
        "in min;",
        "float if;",
        "out in;",
        "out x; x = missing;",
        "in x; x = 1;",
        "SR = 1;",
        "gtin g, t; t = 0;",
        "param x = 1 + 2;",
        "out x; x = 1; in y;",
        "out x; x = min(1);",
        "out x; x = sin(1,2);",
        "float x = 1e999;",
        "float x = 1e+;",
        "float x = 2.0.1;",
        "out x; if 1 { x = 0;",
        "out x; x = ;",
        "out å;",
    ] {
        let err = compile(source).expect_err(source);
        assert_eq!(err.line, 1, "{source}");
        assert!(err.column > 0, "{source}");
    }
    for invalid in ["@", "unknown = 1;"] {
        let err = compile(&format!("// rad ett\r\n  {invalid}")).unwrap_err();
        assert_eq!((err.line, err.column), (2, 3));
    }
}

// SPEC.md §37.4 – Signalingångar med konstant standardvärde
#[test]
fn signal_defaults_are_finite_float_literals_without_controls() {
    let source = r#"in p; in a = 1; in x "Offset" = -0.25; in y = -0.0;"#;
    let program = compile(source).unwrap();
    for (name, value) in [("p", 0f32), ("a", 1.), ("x", -0.25), ("y", -0.)] {
        let binding = program.bindings.iter().find(|b| b.name == name).unwrap();
        assert_eq!(binding.kind, Kind::Input);
        assert!(binding.control.is_none() && binding.integer.is_none());
        assert_eq!(binding.initial.to_bits(), value.to_bits());
        assert_eq!(
            binding.port_label.as_deref(),
            (name == "x").then_some("Offset")
        );
    }
    for source in [
        "in x = 1e999;",
        "in x = random();",
        "in x; in y=x;",
        "in x = ;",
        "out x=1;",
    ] {
        assert!(compile(source).is_err(), "{source}");
    }
}
