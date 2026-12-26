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
    let old = [0.125, 0.5, 1., 0., 12., -7., 0.25, 0.5];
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
nin note; state phase;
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
