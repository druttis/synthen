use synthen::dsp::{ControlKind, Storage, Type, compile};

// SPEC.md §73.1 – Deklarationer i nodens DSP, §73.4 – Verifiering
#[test]
fn typed_controls_match_explicit_arithmetic_in_both_players() {
    use synthen::{
        stack::Patch,
        vm::{Frame, Graph},
    };
    let source = r#"
        enum Mode { MS, SYNC };
        param Mode mode default Mode.SYNC;
        nparam pitch range -99, 99 default -12;
        uparam level default 100 {
            when mode == Mode.SYNC { range 1, 16 default 4 }
        };
        param i16 offset default -32768;
        param u16 length default 65535;
        audioout l,r;
        l = pitch + level;
        r = 0;
        if (mode == Mode.SYNC) { r = length + offset; }
    "#;
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    let mut vm = graph.compile(48000).unwrap().voice();
    let patch = Patch::compile_node(source, 48000).unwrap();
    let mut player = patch.voice();
    for (write, pan) in [
        (None, -12.),
        (Some(-1.), -99.),
        (Some(0.375), 38.),
        (Some(1.), 99.),
    ] {
        if let Some(value) = write {
            vm.set_input(0, "pitch", value).unwrap();
            player.set_input("pitch", value).unwrap();
        }
        let expected = [pan / 100. + 4. / 100., 32767.];
        assert_eq!(vm.process(&mut Frame::default()).audio, expected);
        assert_eq!(player.process(&mut Frame::default()), expected);
    }
}

// SPEC.md §70.2 – Deklarativ presentation, §7 – Normaliserade parametrar
#[test]
fn display_uses_editor_units_and_preserves_storage_and_precision() {
    let node = compile(
        r#"
        param time "Time" [float 0.001, 2] [display 1000, 0, " ms"] = 0.01;
        param rate "Rate" [float 0.015625, 16384] [log] [display 1, 6, " Hz"];
        param gain "Gain" [float -12.25, 2];
        param samples "Samples" [0, 255] [display 0.5, 1, " ticks"] = 7;
        nparam pitch "Pitch" [-2, 2] [display 100, 1, "%"] = -0.5;
    "#,
    )
    .unwrap();
    for (binding, (storage, initial, display)) in node.bindings.iter().zip([
        (Storage::F32, 0.01, "10 ms"),
        (Storage::F32, 0.015625, "0.015625 Hz"),
        (Storage::F32, 0., "0"),
        (Storage::U8, 7., "3.5 ticks"),
        (Storage::I8, -0.25, "-50.0%"),
    ]) {
        let control = binding.control.as_ref().unwrap();
        assert_eq!(control.storage().unwrap(), storage);
        assert_eq!(binding.initial, initial);
        assert_eq!(control.display(initial), display);
    }
    assert!(matches!(
        node.bindings[1].control.as_ref().unwrap().kind,
        ControlKind::Float { log: true, .. }
    ));
}

// SPEC.md §70.2 – Deklarativ presentation
#[test]
fn invalid_float_ranges_and_display_annotations_are_rejected() {
    for decl in [
        r#"[float 1, 1]"#,
        r#"[float 3, 2]"#,
        r#"[float 0, 1e99]"#,
        r#"[float 0, 2] = 2.01"#,
        r#"[float 0, 2] [log]"#,
        r#"[float -1, 1] [log]"#,
        r#"[1, 2] [log]"#,
        r#"[float 1, 2] [log] [log]"#,
        r#"[float 1, 2] [display 1, 2, ""] [log]"#,
        r#"["One", "Two"] [display 1, 2, ""]"#,
        r#"[0, 1] [display -1, 0, ""]"#,
        r#"[0, 1] [display 0, 0, ""]"#,
        r#"[0, 1] [display 1e99, 0, ""]"#,
        r#"[0, 1] [display 1, -1, ""]"#,
        r#"[0, 1] [display 1, 7, ""]"#,
        r#"[0, 1] [display 1, 1.5, ""]"#,
        r#"[0, 1] [display 1, 1, ms]"#,
    ] {
        assert!(
            compile(&format!(r#"param x "X" {decl};"#)).is_err(),
            "{decl}"
        );
    }
    assert!(compile(r#"nparam x "X" [float 0, 1];"#).is_err());
}

// SPEC.md §70.2 – Deklarativ presentation, §7 – Förhandslyssning och redigering
#[test]
fn continuous_controls_clamp_live_changes_without_rounding_in_both_players() {
    use synthen::{
        stack::Patch,
        vm::{Frame, Graph},
    };
    let source = r#"
        param x "Time" [float 0.001, 4] [log] [display 1000, 0, " ms"] = 0.012345;
        audioout l,r; l=x; r=x;
    "#;
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    let mut reference = graph.compile(48000).unwrap().voice();
    let patch = Patch::compile_node(source, 48000).unwrap();
    let mut player = patch.voice();
    for (v, expected) in [
        (None, 0.012345),
        (Some(0.), 0.001),
        (Some(f32::NAN), 0.001),
        (Some(1.234567), 1.234567),
        (Some(5.), 4.),
    ] {
        if let Some(value) = v {
            reference.set_input(0, "x", value).unwrap();
            player.set_input("x", value).unwrap();
        }
        assert_eq!(
            reference.process(&mut Frame::default()).audio,
            [expected; 2]
        );
        assert_eq!(player.process(&mut Frame::default()), [expected; 2]);
    }
}

// SPEC.md §70.4 – Osignerade byte
#[test]
fn choices_and_ranges_use_the_smallest_storage_for_the_last_index() {
    for (last, storage) in [
        (127, Storage::I8),
        (128, Storage::U8),
        (255, Storage::U8),
        (256, Storage::U16),
    ] {
        let choices = (0..=last)
            .map(|i| format!(r#""{i}""#))
            .collect::<Vec<_>>()
            .join(",");
        let node = compile(&format!(
            r#"
            param mode "Mode" [{choices}] = {last};
            param steps "Steps" [0, {last}] = {last};
        "#
        ))
        .unwrap();
        for binding in &node.bindings {
            let control = binding.control.as_ref().unwrap();
            assert_eq!(control.storage().unwrap(), storage);
            assert_eq!(binding.integer, Some(last));
            assert_eq!(control.display(binding.initial), last.to_string());
        }
    }
}

// SPEC.md §7 – Normaliserade parametrar, §70.4 – Osignerade byte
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
        (1, Storage::U8),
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
