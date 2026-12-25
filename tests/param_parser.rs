use synthen::dsp::{ControlKind, Storage, Type, compile};

// SPEC.md §7 – Normaliserade parametrar
#[test]
fn choices_index_arrays_and_integer_storage_covers_the_entire_range() {
    let node = compile(
        r#"
        param mode "Vågform" ["Sinus", "Såg // 2"] = 1;
        param semi "Semitones" [-128, 127];
        param steps "Steps" [1, 128];
        param samples "Samples" [0, 65535] = 32768;
        float buf[2]; out o;
        o = buf[mode];
    "#,
    )
    .unwrap();
    let b = &node.bindings;
    let mode = b[0].control.as_ref().unwrap();
    assert_eq!(mode.label, "Vågform");
    assert_eq!(
        mode.kind,
        ControlKind::Choices(vec!["Sinus".into(), "Såg // 2".into()])
    );
    for (binding, (value, storage)) in b.iter().zip([
        (1, Storage::I8),
        (0, Storage::I8),
        (1, Storage::U16),
        (32768, Storage::U16),
    ]) {
        assert_eq!(binding.ty(), Type::Int);
        assert_eq!(binding.integer, Some(value));
        assert_eq!(
            binding.control.as_ref().unwrap().storage().unwrap(),
            storage
        );
    }
}

// SPEC.md §7 – Förhandslyssning och redigering
#[test]
fn normalized_defaults_use_display_units_and_round_half_steps_away_from_zero() {
    let node = compile(
        r#"
        param legacy = 2.25;
        nparam gain "Gain" [0, 2] = 1;
        nparam high "High" [0, 2] = 2;
        nparam low "Low" [-100, 100] = -100;
        nparam up "Up" [0, 128] = 0.5;
        nparam down "Down" [-128, 128] = -0.5;
    "#,
    )
    .unwrap();
    assert!(node.bindings[0].control.is_none());
    for (binding, value) in
        node.bindings
            .iter()
            .zip([2.25, 0.5, 127. / 128., -1., 1. / 128., -1. / 128.])
    {
        assert_eq!(binding.ty(), Type::Float);
        assert_eq!(binding.initial, value);
    }
}

// SPEC.md §6 – DSP-språk och §7 – Normaliserade parametrar
#[test]
fn rejects_malformed_unsupported_and_writable_controls() {
    for source in [
        r#"param x "X" [-129, 10];"#,
        r#"param x "X" [-1, 128];"#,
        r#"param x "X" [0, 65536];"#,
        r#"param x "X" [2, 1];"#,
        r#"param x "X" [1, 2] = 1.5;"#,
        r#"param x "X" [1, 2] = 0;"#,
        r#"param x "X" [0.1, 1];"#,
        r#"param x "" [0, 1];"#,
        r#"param x "X" [];"#,
        r#"param x "X" ["LP", ""];"#,
        r#"param x "X" ["LP"] = 1;"#,
        r#"param x "X" ["LP", "BP];"#,
        r#"param x "X" ["LP"]; x = 0;"#,
        r#"nparam x = 0.5;"#,
        r#"nparam x "X" [-1, 2];"#,
        r#"nparam x "X" [0, 0];"#,
        r#"nparam x "X" [0, 2] = 2.5;"#,
        r#"nparam x "X" [0, 1]; x = 0;"#,
        r#"nparam x "X" [0, 1]; float buf[2]; out o; o = buf[x];"#,
    ] {
        assert!(compile(source).is_err(), "{source}");
    }
}

// SPEC.md §7 – Förhandslyssning och redigering
#[test]
fn typed_defaults_and_live_edits_match_both_players() {
    use synthen::{
        stack::Patch,
        vm::{Frame, Graph},
    };
    let source = r#"
        param mode "Type" ["A","B"] = 1;
        param samples "Samples" [0,65535] = 32768;
        nparam x "X" [-1,1] = -0.001;
        float buf[2]; audioout l,r;
        buf[0]=samples/2; buf[1]=7;
        l=buf[mode]; r=1.0/x;
    "#;
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    let mut reference = graph.compile(48000).unwrap().voice();
    let mut patch = Patch::compile_node(source, 48000).unwrap();
    let mut player = patch.voice();
    let initial = [7., f32::INFINITY];
    assert_eq!(reference.process(&mut Frame::default()).audio, initial);
    assert_eq!(player.process(&mut Frame::default()), initial);
    for (mode, x, expected) in [
        (0.25, -0.5 / 128., [32767., -128.]),
        (3., 1., [7., 128. / 127.]),
    ] {
        for (name, value) in [("mode", mode), ("samples", 65535.), ("x", x)] {
            reference.set_input(0, name, value).unwrap();
            player.set_input(name, value).unwrap();
        }
        assert_eq!(reference.process(&mut Frame::default()).audio, expected);
        assert_eq!(player.process(&mut Frame::default()), expected);
    }
    patch.set_default(0, "mode", 0.).unwrap();
    assert_eq!(patch.voice().process(&mut Frame::default())[0], 16384.);
}
