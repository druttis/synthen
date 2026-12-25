use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, io::Write, path::Path};
use synthen::{live::Pool, vm::Graph};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Unit {
    Sine,
    Saw,
    Lfo,
    Envelope,
    Gain,
    Add,
    Filter,
    Output,
}

pub const UNITS: [Unit; 8] = [
    Unit::Sine,
    Unit::Saw,
    Unit::Lfo,
    Unit::Envelope,
    Unit::Gain,
    Unit::Add,
    Unit::Filter,
    Unit::Output,
];

#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

const fn input(name: &'static str, min: f32, max: f32, default: f32) -> Input {
    Input {
        name,
        min,
        max,
        default,
    }
}

impl Unit {
    pub fn title(self) -> &'static str {
        match self {
            Self::Sine => "Sine",
            Self::Saw => "Saw",
            Self::Lfo => "LFO",
            Self::Envelope => "Envelope",
            Self::Gain => "Gain",
            Self::Add => "Add",
            Self::Filter => "Filter",
            Self::Output => "Output",
        }
    }

    pub fn inputs(self) -> &'static [Input] {
        const SIGNAL: Input = input("signal", -1.0, 1.0, 0.0);
        const OSC: &[Input] = &[
            input("pitch", -24.0, 24.0, 0.0),
            input("level", 0.0, 1.0, 1.0),
        ];
        const LFO: &[Input] = &[
            input("rate", 0.01, 20.0, 4.0),
            input("depth", 0.0, 12.0, 0.25),
        ];
        const AR: &[Input] = &[
            input("attack", 0.001, 2.0, 0.01),
            input("release", 0.001, 4.0, 0.25),
        ];
        const GAIN: &[Input] = &[SIGNAL, input("gain", -2.0, 2.0, 1.0)];
        const ADD: &[Input] = &[input("a", -1.0, 1.0, 0.0), input("b", -1.0, 1.0, 0.0)];
        const FILTER: &[Input] = &[SIGNAL, input("cutoff", 20.0, 20000.0, 2400.0)];
        const OUTPUT: &[Input] = &[SIGNAL, input("level", 0.0, 1.0, 0.15)];
        match self {
            Self::Sine | Self::Saw => OSC,
            Self::Lfo => LFO,
            Self::Envelope => AR,
            Self::Gain => GAIN,
            Self::Add => ADD,
            Self::Filter => FILTER,
            Self::Output => OUTPUT,
        }
    }

    pub fn output(self) -> Option<&'static str> {
        (self != Self::Output).then_some("value")
    }

    fn source(self) -> String {
        let mut code = String::new();
        for port in self.inputs() {
            code.push_str(&format!("in {};\n", port.name));
        }
        if let Some(name) = self.output() {
            code.push_str(&format!("out {name};\n"));
        }
        let body = match self {
            Self::Sine | Self::Saw => {
                // A-4 is note code 58 (C-0 = 1).
                code.push_str(
                    "nin note; state phase;
                    phase = fract(phase + 440 * exp2((note + pitch - 58) / 12) * DT);",
                );
                if self == Self::Sine {
                    "value = sin(TAU * phase) * level;"
                } else {
                    "value = (phase * 2 - 1) * level;"
                }
            }
            Self::Lfo => {
                "state phase; phase = fract(phase + rate * DT);
                         value = sin(TAU * phase) * depth;"
            }
            Self::Envelope => {
                "gtin gate, trigger; vin velocity; state level; aout active;
                if gate && trigger { level = 0; }
                if gate { level = min(1, level + DT / max(DT, attack)); }
                else { level = max(0, level - DT / max(DT, release)); }
                value = level * velocity; active = gate || level > 0;"
            }
            Self::Gain => "value = signal * gain;",
            Self::Add => "value = a + b;",
            Self::Filter => {
                "state z;
                z += (signal - z) * (1 - exp2(-9.06472 * max(0, cutoff) * DT));
                value = z;"
            }
            Self::Output => "audioout left, right; left = signal * level; right = left;",
        };
        code.push_str(body);
        code
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub input: usize,
    pub pos: [f32; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub unit: Unit,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub panel: Option<[f32; 2]>,
    #[serde(default)]
    pub panel_hidden: bool,
    #[serde(default)]
    pub controls: Vec<Control>,
    pub values: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Wire {
    pub from: usize,
    pub to: usize,
    pub input: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
}

impl Default for Model {
    fn default() -> Self {
        let mut model = Self {
            nodes: vec![],
            wires: vec![],
        };
        let osc = model.add(Unit::Sine, 48.0, 56.0);
        let env = model.add(Unit::Envelope, 48.0, 260.0);
        let gain = model.add(Unit::Gain, 358.0, 135.0);
        let out = model.add(Unit::Output, 650.0, 135.0);
        model.connect(osc, gain, 0);
        model.connect(env, gain, 1);
        model.connect(gain, out, 0);
        model
    }
}

#[derive(Serialize, Deserialize)]
struct Document<T> {
    version: u32,
    patch: T,
}

const VERSION: u32 = 1;

impl Model {
    pub fn add(&mut self, unit: Unit, x: f32, y: f32) -> usize {
        let id = self.nodes.len();
        let values = unit.inputs().iter().map(|p| p.default).collect();
        self.nodes.push(Node {
            unit,
            x,
            y,
            panel: None,
            panel_hidden: false,
            controls: vec![],
            values,
        });
        id
    }

    pub fn remove(&mut self, id: usize) {
        if id >= self.nodes.len() {
            return;
        }
        self.nodes.remove(id);
        self.wires.retain_mut(|w| {
            if w.from == id || w.to == id {
                return false;
            }
            w.from -= usize::from(w.from > id);
            w.to -= usize::from(w.to > id);
            true
        });
    }

    fn ports(&self, wire: Wire) -> Option<(&'static str, &'static str)> {
        let output = self.nodes.get(wire.from)?.unit.output()?;
        let input = self.nodes.get(wire.to)?.unit.inputs().get(wire.input)?;
        Some((output, input.name))
    }

    pub fn connect(&mut self, from: usize, to: usize, input: usize) -> bool {
        let wire = Wire { from, to, input };
        if self.ports(wire).is_none() || self.wires.contains(&wire) {
            return false;
        }
        self.wires.push(wire);
        true
    }

    fn validate(&self) -> Result<(), String> {
        for (i, node) in self.nodes.iter().enumerate() {
            let inputs = node.unit.inputs();
            if !node.x.is_finite()
                || !node.y.is_finite()
                || node.panel.is_some_and(|p| !p.iter().all(|v| v.is_finite()))
                || node.values.len() != inputs.len()
                || inputs
                    .iter()
                    .zip(&node.values)
                    .any(|(input, v)| !(input.min..=input.max).contains(v))
            {
                return Err(format!("Invalid {} node at index {i}", node.unit.title()));
            }
            let mut exposed = HashSet::new();
            for control in &node.controls {
                if control.input >= inputs.len()
                    || !exposed.insert(control.input)
                    || !control.pos.iter().all(|v| v.is_finite())
                {
                    return Err(format!("Invalid or duplicate control on node {i}"));
                }
            }
        }
        let mut unique = HashSet::new();
        for &wire in &self.wires {
            if self.ports(wire).is_none() || !unique.insert(wire) {
                return Err(format!("Invalid or duplicate wire {wire:?}"));
            }
        }
        Ok(())
    }

    pub fn build(&self, rate: u32) -> Result<Pool, String> {
        self.validate()?;
        let mut graph = Graph::default();
        for node in &self.nodes {
            graph.add(&node.unit.source())?;
        }
        let mut connected = HashSet::new();
        for &wire in &self.wires {
            let (output, input) = self.ports(wire).ok_or("Invalid wire")?;
            graph.connect(wire.from, output, wire.to, input)?;
            connected.insert((wire.to, wire.input));
        }
        let mut pool = Pool::new(&graph.compile(rate)?, 16).ok_or("Invalid voice capacity")?;
        for (id, node) in self.nodes.iter().enumerate() {
            for (i, port) in node.unit.inputs().iter().enumerate() {
                if !connected.contains(&(id, i)) {
                    pool.set_input(id, port.name, node.values[i])?;
                }
            }
        }
        Ok(pool)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(&Document {
            version: VERSION,
            patch: self,
        })
        .map_err(|e| e.to_string())?;
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        file.write_all(&bytes)
            .and_then(|_| file.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        file.persist(path).map_err(|e| e.error.to_string())?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let doc: Document<Self> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if doc.version != VERSION {
            return Err(format!("Unsupported patch version {}", doc.version));
        }
        doc.patch.validate()?;
        Ok(doc.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synthen::live::Event;

    fn play(model: &Model) -> Pool {
        let mut pool = model.build(48000).unwrap();
        pool.event(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        pool
    }

    // SPEC.md §5 – Återanvändbara frontpaneler, §8 – Verifiering av gränssnittet
    #[test]
    fn initial_patch_plays_and_visual_edits_preserve_audio() {
        let mut model = Model::default();
        let mut before = play(&model);
        model.nodes[0].x += 50.0;
        model.nodes[1].panel = Some([101.0, 52.0]);
        model.nodes[1].panel_hidden = true;
        model.nodes[1].controls.push(Control {
            input: 0,
            pos: [16., 32.],
        });
        let mut after = play(&model);
        let mut audible = false;
        for _ in 0..256 {
            let frame = before.sample();
            assert_eq!(frame, after.sample());
            audible |= frame[0].abs() > 0.0;
        }
        assert!(audible);
        for unit in UNITS {
            model.add(unit, 0.0, 0.0);
        }
        model.build(48000).unwrap();
    }

    // SPEC.md §5 – Visuell patchning, Moduler
    #[test]
    fn cables_replace_defaults_sum_and_survive_reindexing() {
        let mut model = Model {
            nodes: vec![],
            wires: vec![],
        };
        let a = model.add(Unit::Add, 0.0, 0.0);
        let b = model.add(Unit::Add, 0.0, 0.0);
        let out = model.add(Unit::Output, 0.0, 0.0);
        model.nodes[a].values[0] = 0.25;
        model.nodes[b].values[0] = 0.5;
        model.nodes[out].values = vec![-0.5, 1.0];
        assert!(model.connect(a, out, 0));
        assert!(!model.connect(a, out, 0));
        assert!(model.connect(b, out, 0));
        assert_eq!(play(&model).sample(), [0.75; 2]);
        model.remove(a);
        assert_eq!(play(&model).sample(), [0.5; 2]);
        model.wires.clear();
        assert_eq!(play(&model).sample(), [-0.5; 2]);
    }

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn controls_follow_their_instance_after_removal() {
        let mut model = Model::default();
        let second = model.add(Unit::Sine, 0., 0.);
        let first_control = Control {
            input: 1,
            pos: [8., 16.],
        };
        let second_control = Control {
            input: 1,
            pos: [24., 32.],
        };
        model.nodes[0].controls.push(first_control);
        model.nodes[second].controls.push(second_control);
        model.validate().unwrap();
        model.remove(0);
        assert_eq!(model.nodes[second - 1].controls, [second_control]);
        assert_eq!(
            model.nodes.iter().flat_map(|node| &node.controls).count(),
            1
        );
    }

    // SPEC.md §5 – Moduler och Återanvändbara frontpaneler
    #[test]
    fn patch_files_validate_both_views_and_connections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("patch.json");
        let mut model = Model::default();
        model.nodes[0].panel = Some([23.0, 90.0]);
        model.nodes[0].panel_hidden = true;
        let control = Control {
            input: 1,
            pos: [56., 80.],
        };
        model.nodes[0].controls.push(control);
        model.nodes[0].values[0] = 12.0;
        model.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), model);
        model.nodes[0].controls[0].pos[1] = f32::NAN;
        assert!(model.save(&path).is_err());
        model.nodes[0].controls[0] = control;
        model.nodes[0].panel = Some([f32::INFINITY, 0.0]);
        assert!(model.save(&path).is_err());
        let valid: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut legacy = valid.clone();
        let node = legacy["patch"]["nodes"][0].as_object_mut().unwrap();
        node.remove("panel_hidden");
        node.remove("controls");
        fs::write(&path, legacy.to_string()).unwrap();
        let loaded = Model::load(&path).unwrap();
        assert!(!loaded.nodes[0].panel_hidden);
        assert!(loaded.nodes[0].controls.is_empty());
        let mut duplicate = valid.clone();
        duplicate["patch"]["nodes"][0]["controls"] = serde_json::json!([control, control]);
        fs::write(&path, duplicate.to_string()).unwrap();
        assert!(Model::load(&path).is_err());
        for (field, invalid) in [
            ("/version", 99),
            ("/patch/nodes/0/controls/0/input", 99),
            ("/patch/nodes/0/values/0", 999),
            ("/patch/wires/0/input", 99),
            ("/patch/wires/0/from", 99),
        ] {
            let mut data = valid.clone();
            *data.pointer_mut(field).unwrap() = invalid.into();
            fs::write(&path, data.to_string()).unwrap();
            assert!(Model::load(&path).is_err(), "{field}");
        }
    }
}
