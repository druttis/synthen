use super::{ControlKind, Model, Node, Unit};
use serde::{Deserialize, Deserializer, de::Error};

// SPEC.md §5 – Oscillator och kompakt ADSR
#[test]
fn old_wave_and_release_links_survive_restore_and_resave() {
    use super::Control;
    let mut m = Model::default();
    let group = m.group(&[1, 2], &[]).unwrap();
    let lfo = m.add(Unit::Lfo, 0., 0.);
    assert!(m.connect(lfo, 1, 1));
    m.nodes[1].root.controls.push(Control {
        kind: ControlKind::Slider,
        input: 1,
        pos: [0.; 2],
    });
    m.nodes[1].layout_mut(Some(group)).controls.push(Control {
        kind: ControlKind::Xy(1),
        input: 0,
        pos: [0.; 2],
    });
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
        assert_eq!(upgraded.nodes[1].root.controls[0].input, 3);
        assert_eq!(
            upgraded.nodes[1].layout(Some(group)).controls[0].kind,
            ControlKind::Xy(3)
        );
        assert_eq!(upgraded.wires.last().unwrap().input, 3);
        assert!(upgraded.groups[group].inputs.contains(&(1, 3)));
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
    pub(super) fn upgrade_envelopes(&mut self) -> Result<(), String> {
        let legacy: Vec<_> = self
            .nodes
            .iter()
            .map(|n| n.unit == Unit::Envelope && n.values.len() == 2)
            .collect();
        let remap = |id: usize, input: &mut usize| -> Result<(), String> {
            if legacy.get(id) == Some(&true) {
                match *input {
                    0 => {}
                    1 => *input = 3,
                    _ => return Err("Invalid legacy envelope input".into()),
                }
            }
            Ok(())
        };
        for (id, n) in self.nodes.iter_mut().enumerate() {
            if !legacy[id] {
                continue;
            }
            n.values = vec![
                n.values[0],
                Unit::Envelope.inputs()[1].default,
                1.,
                n.values[1],
            ];
            for layout in std::iter::once(&mut n.root).chain(n.layouts.values_mut()) {
                for c in &mut layout.controls {
                    if c.kind != ControlKind::Scope {
                        remap(id, &mut c.input)?;
                    }
                    if let ControlKind::Xy(y) = &mut c.kind {
                        remap(id, y)?;
                    }
                }
            }
        }
        for w in &mut self.wires {
            remap(w.to, &mut w.input)?;
        }
        for group in &mut self.groups {
            for (id, input) in &mut group.inputs {
                remap(*id, input)?;
            }
        }
        Ok(())
    }
}
