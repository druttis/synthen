use super::{Model, Node, Unit};
use serde::{Deserialize, Deserializer, de::Error};

// SPEC.md §5 – Oscillator och kompakt ADSR
#[test]
fn factory_osc_extends_old_values_and_keeps_legacy_lfo() {
    let mut m = Model::default();
    let lfo = m.add(Unit::Lfo, 0., 0.);
    assert_eq!(m.nodes[lfo].unit, Unit::Oscillator);
    assert_eq!(m.nodes[lfo].values[1], 0.25);
    assert_eq!(&m.nodes[lfo].values[8..10], &[1., 4.]);
    let hz = &m.nodes[lfo].inputs()[9];
    assert_eq!(hz.slider_value(hz.fraction(0.25)), 0.25);
    assert!(m.connect(lfo, 0, 7));
    let mut doc = serde_json::to_value(&m).unwrap();
    let old = [0.125, 0.5, 1., 0., 12., -7., 0.25, 0.];
    doc["nodes"][0]["values"] = serde_json::json!(old);
    doc["nodes"][lfo]["unit"] = "Lfo".into();
    doc["nodes"][lfo]["values"] = serde_json::json!([0.75, 8.0]);
    let restored = serde_json::from_value::<Model>(doc)
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(&restored.nodes[0].values[..8], &old);
    assert_eq!(&restored.nodes[0].values[8..], &m.nodes[0].values[8..]);
    assert_eq!(restored.nodes[lfo].values, [0.75, 8.]);
    assert_eq!(restored.wires, m.wires);
    restored.build(48000).unwrap();
    let edited = serde_json::json!({
        "nodes": [{"unit":"Oscillator","values":[0.0],"x":0,"y":0,
                   "source":"param hz; out x; x=hz;"}],
        "wires":[]
    });
    let restored = serde_json::from_value::<Model>(edited)
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(restored.nodes[0].values, [0.]);
}

// SPEC.md §10 – Kompilering och verifiering
// SPEC.md §5 – Oscillator och kompakt ADSR, §6 – Heltalsfas
#[test]
fn legacy_lfo_drives_both_osc_modulation_ports_after_round_trip() {
    use std::f32::consts::TAU;
    use synthen::live::{Event, Pool};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("instrument.json");
    for wave in [0., 1.] {
        let controls = [0.125, 0.5, wave, 0.25, -12., 0., 0., -0.5];
        let doc = serde_json::json!({"version":1,"patch":{
            "nodes":[
                {"unit":"Lfo","x":0,"y":0,"values":[8,0.5]},
                {"unit":"Oscillator","x":240,"y":0,"values":controls},
                {"unit":"AudioOutput","x":480,"y":0,"values":[0,0]}
            ],
            "wires":[
                {"from":0,"to":1,"input":3},
                {"from":0,"to":1,"input":7},
                {"from":1,"to":2,"input":0},
                {"from":0,"to":2,"input":1}
            ]
        }});
        std::fs::write(&path, doc.to_string()).unwrap();
        let model = Model::load(&path).unwrap();
        assert_eq!(model.nodes[0].unit, Unit::Lfo);
        assert_eq!(model.nodes[0].values, [8., 0.5]);
        assert_eq!(
            &model.nodes[1].values[..8],
            &[0.125, 0.5, wave, 0., -12., 0., 0., 0.]
        );
        assert_eq!(model.nodes[3].values, [0., 0.25]);
        assert_eq!(model.nodes[4].values, [0., -0.5]);
        assert_eq!(&model.nodes[1].values[8..], &[0., 4., 2., 0.5, 0., 0.]);
        assert_eq!(
            model
                .wires
                .iter()
                .map(|w| (w.from, w.output, w.to, w.input))
                .collect::<Vec<_>>(),
            [
                (0, 0, 3, 0),
                (0, 0, 4, 0),
                (1, 0, 2, 0),
                (0, 0, 2, 1),
                (3, 0, 1, 3),
                (4, 0, 1, 7)
            ]
        );
        model.save(&path).unwrap();
        let reopened = Model::load(&path).unwrap();
        assert_eq!(model, reopened);

        const RATE: u32 = 8192;
        let mut vm = model.build(RATE).unwrap();
        let patch = reopened.build_fixed_stack(RATE).unwrap();
        let mut stack = Pool::from_stack(&patch, 1).unwrap();
        let note = Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        };
        vm.event(note);
        stack.event(note);
        const TURN: f32 = 4_294_967_296.;
        let turns = |delta: f32| (delta * TURN).round_ties_even() as i32;
        let mut phase = 0i32;
        // Two complete 8 Hz LFO periods. Ratio 2 and -12 semitones cancel.
        for i in 1..=2048 {
            let lfo = (TAU * ((i % 1024) as f32 / 1024.)).sin() * 0.5;
            let hz = 880. * (-1. - lfo * 0.5).exp2();
            phase = phase.wrapping_add(turns(hz / RATE as f32));
            let read = phase.wrapping_add(turns(lfo * 0.25));
            let osc = if wave == 0. {
                (read as f32 * (TAU / TURN)).sin()
            } else {
                (read ^ i32::MIN) as f32 / (TURN / 2.)
            };
            for [left, right] in [vm.sample(), stack.sample()] {
                assert_eq!(right, lfo, "LFO sample {i}");
                assert!((left - osc * 0.5).abs() < 1e-6, "wave {wave}, sample {i}");
            }
        }
    }
}

// SPEC.md §5 – Oscillator och kompakt ADSR
#[test]
fn old_wave_and_release_settings_survive_restore_and_resave() {
    let m = Model::default();
    let mut doc = serde_json::to_value(&m).unwrap();
    doc["nodes"][0]["values"] = serde_json::json!([2., 0.4]);
    doc["nodes"][1]["values"] = serde_json::json!([0.3, 1.8]);
    for (name, wave) in [("Sine", 0.), ("Saw", 1.)] {
        doc["nodes"][0]["unit"] = name.into();
        let upgraded = serde_json::from_value::<Model>(doc.clone())
            .unwrap()
            .restore()
            .unwrap();
        assert_eq!(upgraded.nodes[0].values, [2., 0.4, wave]);
        assert_eq!(upgraded.nodes[1].values, [0.3, 0.1, 1., 1.8]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("patch.json");
        upgraded.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), upgraded);
    }
}

// Version 1 encoded the oscillator waveform in the unit name.
pub(super) fn nodes<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Node>, D::Error> {
    let nodes = Vec::<serde_json::Value>::deserialize(d)?;
    nodes
        .into_iter()
        .map(|mut node| {
            let wave = match node["unit"].as_str() {
                Some("GlobalInput" | "GlobalOutput") => {
                    return Err(D::Error::custom(
                        "Global Input and Global Output are no longer supported",
                    ));
                }
                Some("Sine") => Some(0),
                Some("Saw") => Some(1),
                _ => None,
            };
            if let Some(wave) = wave {
                node["unit"] = "Oscillator".into();
                let values = node["values"]
                    .as_array_mut()
                    .ok_or_else(|| D::Error::custom("Missing oscillator values"))?;
                if values.len() != 2 {
                    return Err(D::Error::custom("Invalid legacy oscillator"));
                }
                values.push(wave.into());
            }
            serde_json::from_value(node).map_err(D::Error::custom)
        })
        .collect()
}

impl Model {
    pub(super) fn upgrade_synth_nodes(&mut self) {
        for n in &mut self.nodes {
            if n.source.is_none() && n.unit == Unit::Oscillator && n.values.len() == 3 {
                n.source = Some(
                    "param pitch; param level = 1; param wave; out value;
nin note; float phase;
phase = fract(phase + 440 * exp2((note + pitch - 58) / 12) * DT);
if wave < 0.5 { value = sin(TAU * phase) * level; }
else { value = (phase * 2 - 1) * level; }"
                        .into(),
                );
            }
        }
    }

    pub(super) fn upgrade_envelopes(&mut self) {
        for n in &mut self.nodes {
            if n.unit != Unit::Envelope || n.source.is_some() || n.values.len() != 2 {
                continue;
            }
            n.values = vec![
                n.values[0],
                Unit::Envelope.inputs()[1].default,
                1.,
                n.values[1],
            ];
        }
    }
}

// These are the old factory templates. Edited instances carry their own DSP.
pub(super) fn upgrade_ports(node: &mut Node) -> Result<Vec<String>, String> {
    if let Some(source) = &mut node.source {
        if !source.contains("modin") {
            return Ok(Vec::new());
        }
        let (converted, names) = synthen::dsp::migrate_modin(source)?;
        *source = converted;
        return Ok(names);
    }
    let names: &[&str] = match node.unit {
        Unit::Oscillator => &["phasemod", "ratiomod", "pwm"],
        Unit::Filter => &["fm", "rm"],
        Unit::BitReducer => &["bitsmod"],
        Unit::Decimator => &["ratemod"],
        Unit::Wavefolder | Unit::Saturator | Unit::Distortion => &["drivemod"],
        _ => &[],
    };
    Ok(names.iter().map(|name| name.to_string()).collect())
}

pub(super) struct Depth {
    to: usize,
    input: usize,
    value: f32,
}

pub(super) fn take_depth(to: usize, node: &mut Node, name: &str) -> Result<Depth, String> {
    let invalid = || format!("Invalid legacy modulation depth on node {to} port '{name}'");
    let input = node
        .inputs()
        .iter()
        .position(|p| p.signal_only() && p.name == name)
        .ok_or_else(invalid)?;
    let value = node.values.get_mut(input).ok_or_else(invalid)?;
    if !(-1.0..1.0).contains(value) || (*value * 128.).fract() != 0. {
        return Err(invalid());
    }
    Ok(Depth {
        to,
        input,
        value: std::mem::take(value),
    })
}

impl Model {
    pub(super) fn add_depth_nodes(&mut self, depths: Vec<Depth>) -> Result<(), String> {
        // Appending keeps DFS roots and cable summation order unchanged, even for self feedback.
        const GAIN: &str = r#"label "Modulation Gain";
in signal;
nparam depth "Depth" [-1,1];
out scaled;
scaled=signal*depth;"#;
        let mut gains = std::collections::HashMap::new();
        for Depth { to, input, value } in depths {
            gains.insert((to, input), (value, None));
        }
        let mut links = Vec::new();
        for index in 0..self.wires.len() {
            let super::Wire { to, input, .. } = self.wires[index];
            let Some((value, id)) = gains.get_mut(&(to, input)) else {
                continue;
            };
            let gain = if let Some(existing) = *id {
                existing
            } else {
                let target = &self.nodes[to];
                let (x, y, global) = (
                    target.x - 245.,
                    target.y + input as f32 * 90.,
                    target.global,
                );
                let gain = self.add(Unit::Code, x, y);
                let node = &mut self.nodes[gain];
                node.global = global;
                node.type_name = Some("Modulation Gain".into());
                node.source = Some(GAIN.into());
                node.ports = super::Ports::for_node(&self.project_code, Unit::Code, Some(GAIN))?;
                node.values = vec![0., *value];
                *id = Some(gain);
                links.push(super::Wire {
                    from: gain,
                    output: 0,
                    to,
                    input,
                });
                gain
            };
            self.wires[index].to = gain;
            self.wires[index].input = 0;
        }
        self.wires.extend(links);
        Ok(())
    }
}

// SPEC.md §37.5 – Fabriksnoder, editor och äldre patchar
// SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
#[test]
fn shared_legacy_ports_scale_sums_and_keep_feedback_after_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("patch.json");
    let source = r#"modin feed "Feed" = 0.125; out value; value = feed + 0.25;"#;
    let node = |depth: f32| serde_json::json!({"unit":"Code","global":true,"x":1,"y":1,"source":source,"values":[depth],"type_id":"shared"});
    let mut doc = serde_json::json!({"version":1,"patch":{
        "nodes":[node(-0.5),node(0.5),node(0.),node(-1.)],
        "wires":[{"from":0,"to":0,"input":0},{"from":3,"to":0,"input":0},
        {"from":3,"to":1,"input":0},{"from":1,"to":2,"input":0}]
    }});
    let original = doc.to_string();
    std::fs::write(&path, &original).unwrap();
    let model = Model::load(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(model.nodes.len(), 7);
    for n in &model.nodes[..4] {
        assert_eq!(n.type_id.as_deref(), Some("shared"));
        assert_eq!(n.inputs()[0].label(), "Feed");
        assert_eq!(n.source(), model.nodes[0].source());
    }
    assert!(model.nodes.iter().all(|n| n.global));
    assert_eq!(model.wires[0].to, 4);
    assert_eq!(model.wires[1].to, 4);
    model.save(&path).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["version"], 2);
    let reopened = Model::load(&path).unwrap();
    assert_eq!(reopened, model);
    let mut v = reopened.build_lanes(48000, 1).unwrap().pop().unwrap();
    let mut previous = 0.;
    for _ in 0..8 {
        v.process(&mut Default::default());
        previous = 0.25 - (previous + 0.25) * 0.5;
        for (i, y) in [previous, 0.375, 0.25, 0.25].into_iter().enumerate() {
            assert_eq!(v.output(i, "value"), Some(y));
        }
    }
    doc["patch"]["nodes"] = serde_json::json!([node(0.5)]);
    doc["patch"]["wires"] = serde_json::json!([]);
    std::fs::write(&path, doc.to_string()).unwrap();
    let standalone = Model::load(&path).unwrap();
    assert_eq!(standalone.nodes.len(), 1);
    assert!(standalone.nodes[0].inputs()[0].signal_only());
    for depth in [0.123, 1.] {
        doc["patch"]["nodes"][0] = node(depth);
        let invalid = doc.to_string();
        std::fs::write(&path, &invalid).unwrap();
        assert!(Model::load(&path).unwrap_err().contains("depth"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
    }
    doc["patch"]["nodes"][0] = node(-1.);
    doc["patch"]["wires"] = serde_json::json!([{"from":1,"to":0,"input":0}]);
    std::fs::write(&path, doc.to_string()).unwrap();
    assert!(Model::load(&path).unwrap_err().contains("wire"));
}

// SPEC.md §37.5 – Fabriksnoder, editor och äldre patchar
#[test]
fn legacy_factory_modulations_keep_their_destinations() {
    let mut model = Model::default();
    let mut expected = Vec::new();
    for (unit, names) in [
        (Unit::Oscillator, &["phasemod", "ratiomod", "pwm"][..]),
        (Unit::Filter, &["fm", "rm"]),
        (Unit::Wavefolder, &["drivemod"]),
        (Unit::Saturator, &["drivemod"]),
        (Unit::Distortion, &["drivemod"]),
        (Unit::Decimator, &["ratemod"]),
        (Unit::BitReducer, &["bitsmod"]),
    ] {
        let id = model.add(unit, 0., 0.);
        for &name in names {
            let port = model.nodes[id]
                .inputs()
                .iter()
                .position(|p| p.name == name)
                .unwrap();
            model.nodes[id].values[port] = -1.;
            assert!(model.connect(1, id, port));
            expected.push((id, port));
        }
    }
    let start = model.nodes.len();
    let upgraded = model.restore_version(true).unwrap();
    assert_eq!(upgraded.nodes.len(), start + expected.len());
    for (i, (to, input)) in expected.into_iter().enumerate() {
        let id = start + i;
        assert_eq!(upgraded.nodes[id].values, [0., -1.]);
        assert!(upgraded.wires.contains(&super::Wire {
            from: id,
            output: 0,
            to,
            input
        }));
    }
}
