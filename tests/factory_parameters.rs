use std::{fs, path::Path};
use synthen::dsp::{ControlKind, Kind, Storage, compile};

// SPEC.md §74.3 – Övriga DSP-mallar, §77.2 – Linjer och modulation
#[test]
fn factory_parameters_use_absolute_integers_or_continuous_values() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/designer/model");
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|ext| ext != "dsp")
            || matches!(
                path.file_stem().and_then(|s| s.to_str()),
                Some(
                    "osc"
                        | "osc_voice_legacy"
                        | "osc_float"
                        | "osc_integer"
                        | "osc_division"
                        | "adsr"
                )
            )
        {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        let program = compile(&source).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for binding in program
            .bindings
            .iter()
            .filter(|b| b.kind == Kind::Parameter)
        {
            let control = binding.control.as_ref().unwrap();
            let expected = match control.kind {
                ControlKind::Integer { min, max } if min < 0 && min >= -128 && max <= 127 => {
                    Storage::I8
                }
                ControlKind::Integer { min, .. } if min < 0 => Storage::I16,
                ControlKind::Integer { max, .. } if max <= 255 => Storage::U8,
                ControlKind::Integer { .. } => Storage::U16,
                ControlKind::Choices(_) => Storage::U8,
                ControlKind::Float { .. } => Storage::F32,
                _ => panic!("{}: {} must be absolute", path.display(), binding.name),
            };
            assert_eq!(
                control.storage().unwrap(),
                expected,
                "{}: {}",
                path.display(),
                binding.name
            );
            assert_eq!(control.quantize(binding.initial), binding.initial);
        }
    }
}

// SPEC.md §74.3 – Övriga DSP-mallar, §77.2 – Linjer och modulation
#[test]
fn filter_and_delay_controls_keep_exact_defaults_and_allow_intermediate_values() {
    let filter = include_str!("../src/designer/model/svf.dsp");
    let delay = include_str!("../src/designer/model/delay.dsp");
    for (source, name, label, default) in [
        (filter, "q", "Resonance", 0.09375),
        (delay, "pregain", "Pre Gain", 0.5),
        (delay, "damp", "Damp", 0.375),
        (delay, "dry", "Dry", 1.),
        (delay, "rate", "Rate", 0.),
        (delay, "depth", "Depth", 0.),
    ] {
        let program = compile(source).unwrap();
        let binding = program.bindings.iter().find(|b| b.name == name).unwrap();
        let control = binding.control.as_ref().unwrap();
        assert_eq!(control.label, label);
        assert_eq!(binding.initial, default);
        assert_eq!(control.range(), (0., 1.));
        assert_eq!(control.quantize(0.123456), 0.123456);
    }
}

// SPEC.md §74.1 – Enumetiketter och deklarationsordning, §74.3 – Övriga DSP-mallar, §78.1 – Tid och tonhöjd
#[test]
fn mode_choices_keep_display_labels_in_order() {
    for (source, labels) in [
        (
            include_str!("../src/designer/model/delay.dsp"),
            &["Ms", "Sync", "Note"][..],
        ),
        (
            include_str!("../src/designer/model/distortion.dsp"),
            &[
                "Hard Clip",
                "Soft Clip",
                "Asymmetric",
                "Foldback",
                "Rectify",
            ][..],
        ),
        (
            include_str!("../src/designer/model/svf.dsp"),
            &["LP", "HP", "BP", "NOTCH"][..],
        ),
    ] {
        let program = compile(source).unwrap();
        let mode = program.bindings.iter().find(|b| b.name == "mode").unwrap();
        let control = mode.control.as_ref().unwrap();
        assert_eq!(mode.integer, Some(0));
        assert_eq!(control.label, "Mode");
        assert_eq!(control.range(), (0., (labels.len() - 1) as f32));
        for (i, label) in labels.iter().enumerate() {
            assert_eq!(control.display(i as f32), *label);
        }
    }
}

// SPEC.md §107 – Gemensam normalisering
#[test]
fn oscillator_percentages_use_dsp_values_at_every_step() {
    let osc = compile(include_str!("../src/designer/model/osc.dsp")).unwrap();
    for (name, default) in [("width", 0.5), ("offset", 0.), ("start", 0.)] {
        let binding = osc.bindings.iter().find(|b| b.name == name).unwrap();
        let control = binding.control.as_ref().unwrap();
        assert_eq!(binding.initial, default);
        assert_eq!(control.range(), (0., 1.));
        for raw in 0..=128 {
            let value = raw as f32 / 128.;
            assert_eq!(control.quantize(value), value);
            assert_eq!(control.display(value), format!("{:.1}%", value * 100.));
        }
    }
}

// SPEC.md §109 – Skrivskyddade DSP-variabler
#[test]
fn factory_voice_nodes_use_read_only_inputs_without_declarations() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/designer/model");
    for name in [
        "ad",
        "adsr",
        "decay",
        "fm_operator",
        "gate",
        "karplus_strong",
        "note",
        "osc",
        "pitch_envelope",
        "supersaw",
        "velocity",
    ] {
        let source = fs::read_to_string(dir.join(format!("{name}.dsp"))).unwrap();
        assert!(source.contains('$'), "{name}");
        assert!(
            !source
                .split_whitespace()
                .any(|token| matches!(token, "nin" | "vin" | "gtin")),
            "{name}"
        );
        compile(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
