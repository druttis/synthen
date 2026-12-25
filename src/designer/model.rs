mod artwork;
pub use artwork::Artwork;
mod groups;
mod instances;
mod legacy;
mod shared;
pub use groups::Group;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::HashSet, fs, io::Write, path::Path};
use synthen::{
    dsp::{self, Kind},
    live::Pool,
    vm::{Graph, Voice},
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<Artwork>,
}
impl Metadata {
    fn empty(&self) -> bool {
        self.tags.is_empty() && self.artwork.is_none()
    }
    pub fn parse_tags(text: &str) -> Result<Vec<String>, String> {
        let mut seen = HashSet::new();
        let mut tags = Vec::new();
        for tag in text.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if tag.chars().count() > 24 || tag.chars().any(char::is_control) {
                return Err("Use up to 24 printable characters per tag".into());
            }
            if seen.insert(tag.to_lowercase()) {
                tags.push(tag.to_owned());
            }
            if tags.len() > 12 {
                return Err("Use up to 12 tags".into());
            }
        }
        Ok(tags)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Unit {
    Oscillator,
    Lfo,
    Envelope,
    Gain,
    Add,
    Filter,
    Output,
    Code,
}

pub const UNITS: [Unit; 8] = [
    Unit::Oscillator,
    Unit::Lfo,
    Unit::Envelope,
    Unit::Gain,
    Unit::Add,
    Unit::Filter,
    Unit::Output,
    Unit::Code,
];

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub name: Cow<'static, str>,
    pub control: Option<dsp::Control>,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    cable: bool,
}

impl Input {
    pub fn label(&self) -> &str {
        self.control.as_ref().map_or(&self.name, |c| &c.label)
    }

    pub fn fraction(&self, value: f32) -> f32 {
        if self.min == self.max {
            0.
        } else {
            (value - self.min) / (self.max - self.min)
        }
    }
}

const fn input(name: &'static str, min: f32, max: f32, default: f32) -> Input {
    Input {
        name: Cow::Borrowed(name),
        control: None,
        cable: true,
        min,
        max,
        default,
    }
}

const fn parameter(name: &'static str, min: f32, max: f32, default: f32) -> Input {
    let mut port = input(name, min, max, default);
    port.cable = false;
    port
}

impl Unit {
    pub fn title(self) -> &'static str {
        match self {
            Self::Oscillator => "Oscillator",
            Self::Lfo => "LFO",
            Self::Envelope => "Envelope",
            Self::Gain => "Gain",
            Self::Add => "Add",
            Self::Filter => "SVF",
            Self::Output => "Output",
            Self::Code => "Code",
        }
    }

    pub fn inputs(self) -> &'static [Input] {
        const SIGNAL: Input = input("signal", -1.0, 1.0, 0.0);
        const OSC: &[Input] = &[
            input("ratio", 0., 16., 1.),
            input("level", 0.0, 1.0, 1.0),
            parameter("wave", 0.0, 1.0, 0.0),
            input("phasemod", -1., 1., 0.),
            parameter("semitones", -24., 24., 0.),
            parameter("cents", -100., 100., 0.),
            parameter("offset", 0., 1., 0.),
        ];
        const LFO: &[Input] = &[
            input("rate", 0.01, 20.0, 4.0),
            input("depth", 0.0, 12.0, 0.25),
        ];
        const ADSR: &[Input] = &[
            input("attack", 0.001, 2.0, 0.01),
            input("decay", 0.001, 4.0, 0.1),
            input("sustain", 0.0, 1.0, 0.7),
            input("release", 0.001, 4.0, 0.25),
        ];
        const GAIN: &[Input] = &[SIGNAL, input("gain", -2.0, 2.0, 1.0)];
        const ADD: &[Input] = &[input("a", -1.0, 1.0, 0.0), input("b", -1.0, 1.0, 0.0)];
        const FILTER: &[Input] = &[
            SIGNAL,
            input("cutoff", 20.0, 20000.0, 2400.0),
            input("q", 0.5, 20., std::f32::consts::FRAC_1_SQRT_2),
            parameter("mode", 0., 3., 0.),
        ];
        const OUTPUT: &[Input] = &[SIGNAL, input("level", 0.0, 1.0, 0.15)];
        const CODE: &[Input] = &[SIGNAL];
        match self {
            Self::Oscillator => OSC,
            Self::Lfo => LFO,
            Self::Envelope => ADSR,
            Self::Gain => GAIN,
            Self::Add => ADD,
            Self::Filter => FILTER,
            Self::Output => OUTPUT,
            Self::Code => CODE,
        }
    }

    fn accepts_setting(self, port: &Input, value: f32) -> bool {
        if let Some(control) = &port.control {
            return control.quantize(value) == value;
        }
        (port.min..=port.max).contains(&value)
            && (!(self == Self::Oscillator && port.name == "semitones") || value.fract() == 0.)
    }

    fn factory_control(self, name: &str) -> Option<Input> {
        match (self, name) {
            (Self::Code, _) => None,
            (Self::Oscillator, "pitch") => Some(input("pitch", -24., 24., 0.)),
            _ => self.inputs().iter().find(|p| p.name == name).cloned(),
        }
    }

    pub fn output(self) -> Option<&'static str> {
        (self != Self::Output).then_some("value")
    }

    fn source(self) -> String {
        let mut code = String::new();
        for port in self.inputs() {
            code.push_str(&format!("in {} = {};\n", port.name, port.default));
        }
        if let Some(name) = self.output() {
            code.push_str(&format!("out {name};\n"));
        }
        let body = match self {
            Self::Oscillator => return include_str!("model/osc.dsp").into(),
            Self::Lfo => {
                "state phase; phase = fract(phase + rate * DT);
                         value = sin(TAU * phase) * depth;"
            }
            Self::Envelope => return include_str!("model/adsr.dsp").into(),
            Self::Gain => "value = signal * gain;",
            Self::Add => "value = a + b;",
            Self::Filter => return include_str!("model/svf.dsp").into(),
            Self::Output => "audioout left, right; left = signal * level; right = left;",
            Self::Code => "value = signal;",
        };
        code.push_str(body);
        code
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlKind {
    #[default]
    Slider,
    Knob,
    Button,
    Select,
    Display,
    Xy(usize),
    Scope,
}

impl ControlKind {
    pub fn height(self) -> f32 {
        match self {
            Self::Xy(_) => 176.,
            Self::Scope => 128.,
            _ => 80.,
        }
    }
    pub fn single(self) -> bool {
        !matches!(self, Self::Xy(_) | Self::Scope)
    }
    pub fn next(self) -> Self {
        match self {
            Self::Slider => Self::Knob,
            Self::Knob => Self::Button,
            Self::Button => Self::Select,
            Self::Select => Self::Display,
            Self::Display => Self::Slider,
            Self::Xy(_) | Self::Scope => self,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Slider => "SLIDER",
            Self::Knob => "KNOB",
            Self::Button => "BUTTON",
            Self::Select => "SELECT",
            Self::Display => "DISPLAY",
            Self::Xy(_) => "XY",
            Self::Scope => "SCOPE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    #[serde(default)]
    pub kind: ControlKind,
    pub input: usize,
    pub pos: [f32; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default)]
    pub panel: Option<[f32; 2]>,
    #[serde(default)]
    pub panel_hidden: bool,
    #[serde(default)]
    pub controls: Vec<Control>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeMode {
    #[default]
    Expanded,
    Compact,
    Minimal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    #[serde(default)]
    pub mode: NodeMode,
    #[serde(default)]
    pub group: Option<usize>,
    pub unit: Unit,
    pub x: f32,
    pub y: f32,
    #[serde(flatten)]
    root: Layout,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    layouts: BTreeMap<usize, Layout>,
    pub values: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip)]
    ports: Option<Ports>,
}

#[derive(Clone, Debug, PartialEq)]
struct Ports {
    inputs: Vec<Input>,
    output: Option<String>,
}

impl Ports {
    fn parse(unit: Unit, source: &str) -> Result<Self, String> {
        if source.len() > 64 * 1024 {
            return Err("Code exceeds 64 KiB".into());
        }
        let program = dsp::compile(source).map_err(|e| e.to_string())?;
        let mut inputs: Vec<Input> = vec![];
        let mut output = None;
        for binding in program.bindings {
            match binding.kind {
                Kind::Input | Kind::Parameter => {
                    let cable = binding.kind == Kind::Input;
                    if inputs.len() == 7
                        || (cable && inputs.iter().filter(|p| p.cable).count() == 6)
                    {
                        return Err("At most six inputs and seven controls allowed".into());
                    }
                    if let Some(control) = binding.control {
                        let (min, max) = control.range();
                        // Slider endpoints describe the entire display range.
                        // Quantize only after interpolation, keeping zero centered.
                        inputs.push(Input {
                            name: Cow::Owned(binding.name),
                            cable: false,
                            min,
                            max: if control.is_integer() { max } else { 1. },
                            default: binding.initial,
                            control: Some(control),
                        });
                        continue;
                    }
                    if let Some(mut port) = unit.factory_control(&binding.name) {
                        if !unit.accepts_setting(&port, binding.initial) {
                            return Err(format!(
                                "Invalid {} default (range {}..{})",
                                binding.name, port.min, port.max
                            ));
                        }
                        port.cable = cable;
                        port.default = binding.initial;
                        inputs.push(port);
                        continue;
                    }
                    inputs.push(Input {
                        name: Cow::Owned(binding.name),
                        control: None,
                        cable,
                        min: binding.initial.min(-1.0),
                        max: binding.initial.max(1.0),
                        default: binding.initial,
                    });
                }
                Kind::Output if output.is_some() => {
                    return Err("Code supports at most one visible output".into());
                }
                Kind::Output => output = Some(binding.name),
                _ => {}
            }
        }
        Ok(Self { inputs, output })
    }

    fn include_values(&mut self, unit: Unit, values: &[f32]) {
        // A changed default can shrink a range past an existing user setting.
        for (port, &value) in self.inputs.iter_mut().zip(values) {
            if port.control.is_some() || unit.factory_control(&port.name).is_some() {
                continue;
            }
            port.min = port.min.min(value);
            port.max = port.max.max(value);
        }
    }
}

impl Node {
    pub fn layout(&self, scope: Option<usize>) -> &Layout {
        static EMPTY: Layout = Layout {
            panel: None,
            panel_hidden: false,
            controls: Vec::new(),
        };
        match scope {
            None => &self.root,
            Some(id) => self.layouts.get(&id).unwrap_or(&EMPTY),
        }
    }

    pub fn layout_mut(&mut self, scope: Option<usize>) -> &mut Layout {
        match scope {
            None => &mut self.root,
            Some(id) => self.layouts.entry(id).or_default(),
        }
    }
    pub fn inputs(&self) -> &[Input] {
        match &self.ports {
            Some(p) => &p.inputs,
            None => self.unit.inputs(),
        }
    }

    pub fn connectable(&self, i: usize) -> bool {
        self.inputs().get(i).is_some_and(|p| p.cable)
    }

    pub fn output(&self) -> Option<&str> {
        match &self.ports {
            Some(p) => p.output.as_deref(),
            None => self.unit.output(),
        }
    }

    pub fn source(&self) -> String {
        self.source.clone().unwrap_or_else(|| self.unit.source())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Wire {
    pub from: usize,
    pub to: usize,
    pub input: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Model {
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(deserialize_with = "legacy::nodes")]
    pub nodes: Vec<Node>,
    pub wires: Vec<Wire>,
}

impl Default for Model {
    fn default() -> Self {
        let mut model = Self {
            groups: vec![],
            nodes: vec![],
            wires: vec![],
        };
        let osc = model.add(Unit::Oscillator, 48.0, 24.0);
        let env = model.add(Unit::Envelope, 48.0, 266.0);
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
    pub(super) fn new_fx() -> Result<Self, String> {
        let mut model = Self {
            groups: vec![],
            nodes: vec![],
            wires: vec![],
        };
        let id = model.add(Unit::Code, 48., 56.);
        model.set_code(
            id,
            "audioin l, r;
in level = 1;
audioout left, right;

left = l * level;
right = r * level;",
        )?;
        Ok(model)
    }

    pub fn add(&mut self, unit: Unit, x: f32, y: f32) -> usize {
        let id = self.nodes.len();
        let values = unit.inputs().iter().map(|p| p.default).collect();
        self.nodes.push(Node {
            mode: NodeMode::Expanded,
            group: None,
            unit,
            x,
            y,
            root: Layout::default(),
            layouts: BTreeMap::new(),
            values,
            source: (unit == Unit::Code).then(|| unit.source()),
            ports: (unit == Unit::Code).then(|| Ports {
                inputs: unit.inputs().to_vec(),
                output: unit.output().map(str::to_owned),
            }),
        });
        id
    }

    pub fn remove(&mut self, id: usize) {
        if id >= self.nodes.len() {
            return;
        }
        self.nodes.remove(id);
        self.remove_node_ports(id);
        self.wires.retain_mut(|w| {
            if w.from == id || w.to == id {
                return false;
            }
            w.from -= usize::from(w.from > id);
            w.to -= usize::from(w.to > id);
            true
        });
    }

    fn ports(&self, wire: Wire) -> Option<(&str, &str)> {
        let output = self.nodes.get(wire.from)?.output()?;
        let target = self.nodes.get(wire.to)?;
        if !target.connectable(wire.input) {
            return None;
        }
        let input = target.inputs().get(wire.input)?;
        Some((output, input.name.as_ref()))
    }

    pub fn set_code(&mut self, id: usize, source: &str) -> Result<(), String> {
        let mut candidate = self.clone();
        if id >= self.nodes.len() {
            return Err("Expected Code node".into());
        }
        for n in self.linked_nodes(id).into_iter().chain([id]) {
            candidate.set_one_code(n, source)?;
        }
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    fn set_one_code(&mut self, id: usize, source: &str) -> Result<(), String> {
        let old = self.nodes.get(id).ok_or("Expected Code node")?.clone();
        let mut ports = Ports::parse(old.unit, source)?;
        if old.output() != ports.output.as_deref()
            && (self.wires.iter().any(|w| w.from == id)
                || self.groups.iter().any(|g| g.outputs.contains(&id)))
        {
            return Err("Disconnect the output before renaming or removing it".into());
        }
        let node = &mut self.nodes[id];
        let remap = |i: usize| {
            let name = &old.inputs().get(i).ok_or("Invalid input")?.name;
            ports
                .inputs
                .iter()
                .position(|p| p.name == *name)
                .ok_or_else(|| format!("Disconnect or unexpose '{name}' before removing it"))
        };
        for wire in self.wires.iter_mut().filter(|w| w.to == id) {
            wire.input = remap(wire.input)?;
        }
        for group in &mut self.groups {
            for (target, input) in &mut group.inputs {
                if *target == id {
                    *input = remap(*input)?;
                }
            }
        }
        for layout in std::iter::once(&mut node.root).chain(node.layouts.values_mut()) {
            for control in &mut layout.controls {
                if control.kind == ControlKind::Scope {
                    if old.output() != ports.output.as_deref() {
                        return Err("Remove Scope before changing the output".into());
                    }
                    continue;
                }
                control.input = remap(control.input)?;
                if let ControlKind::Xy(y) = &mut control.kind {
                    *y = remap(*y)?;
                }
            }
        }
        node.values = ports
            .inputs
            .iter()
            .map(|p| {
                old.inputs()
                    .iter()
                    .zip(&old.values)
                    .find(|(prev, value)| prev.name == p.name && prev.default != **value)
                    .map_or(p.default, |(_, &v)| {
                        p.control.as_ref().map_or(v, |c| c.quantize(v))
                    })
            })
            .collect();
        ports.include_values(node.unit, &node.values);
        node.source = Some(source.into());
        node.ports = Some(ports);
        Ok(())
    }

    pub fn connect(&mut self, from: usize, to: usize, input: usize) -> bool {
        let wire = Wire { from, to, input };
        if self.ports(wire).is_none() || self.wires.contains(&wire) {
            return false;
        }
        self.expose_wire(wire);
        self.wires.push(wire);
        true
    }

    fn validate(&self) -> Result<(), String> {
        for (i, node) in self.nodes.iter().enumerate() {
            let inputs = node.inputs();
            if !node.x.is_finite()
                || !node.y.is_finite()
                || node.values.len() != inputs.len()
                || inputs.iter().zip(&node.values).any(|(input, v)| {
                    !(input.max - input.min).is_finite() || !node.unit.accepts_setting(input, *v)
                })
            {
                return Err(format!("Invalid {} node at index {i}", node.unit.title()));
            }
            for layout in std::iter::once(&node.root).chain(node.layouts.values()) {
                if layout
                    .panel
                    .is_some_and(|p| !p.iter().all(|v| v.is_finite()))
                {
                    return Err(format!("Invalid panel position on node {i}"));
                }
                let mut exposed = HashSet::new();
                for control in &layout.controls {
                    let valid = match control.kind {
                        ControlKind::Scope => {
                            control.input == 0
                                && node.output().is_some()
                                && exposed.insert(inputs.len())
                        }
                        ControlKind::Xy(y) => {
                            control.input < inputs.len()
                                && y < inputs.len()
                                && control.input != y
                                && exposed.insert(inputs.len() + 1)
                        }
                        _ => control.input < inputs.len() && exposed.insert(control.input),
                    };
                    if !valid || !control.pos.iter().all(|v| v.is_finite()) {
                        return Err(format!("Invalid or duplicate control on node {i}"));
                    }
                }
            }
        }
        let mut unique = HashSet::new();
        for &wire in &self.wires {
            if self.ports(wire).is_none() || !unique.insert(wire) {
                return Err(format!("Invalid or duplicate wire {wire:?}"));
            }
        }
        self.validate_groups()?;
        self.validate_instances()
    }

    pub fn graph(&self) -> Result<Graph, String> {
        self.validate()?;
        let mut graph = Graph::default();
        for node in &self.nodes {
            graph.add(&node.source())?;
        }

        for &wire in &self.wires {
            let (output, input) = self.ports(wire).ok_or("Invalid wire")?;
            graph.connect(wire.from, output, wire.to, input)?;
        }
        Ok(graph)
    }

    pub fn build(&self, rate: u32) -> Result<Pool, String> {
        self.build_pools(rate, 1)?
            .pop()
            .ok_or("Missing preview pool".into())
    }

    fn unconnected_inputs(&self) -> Vec<(usize, &str, f32)> {
        let connected: HashSet<_> = self.wires.iter().map(|w| (w.to, w.input)).collect();
        let mut controls = Vec::new();
        for (id, node) in self.nodes.iter().enumerate() {
            for (i, port) in node.inputs().iter().enumerate() {
                if !connected.contains(&(id, i)) {
                    controls.push((id, port.name.as_ref(), node.values[i]));
                }
            }
        }
        controls
    }

    pub(crate) fn build_stack(&self, rate: u32) -> Result<synthen::stack::Patch, String> {
        let mut patch = synthen::stack::Patch::compile_graph(self.graph()?, rate)?;
        for (node, name, value) in self.unconnected_inputs() {
            patch.set_default(node, name, value)?;
        }
        Ok(patch)
    }

    pub(super) fn build_lanes(&self, rate: u32, count: usize) -> Result<Vec<Voice>, String> {
        let patch = self.graph()?.compile_with_capacity(rate, 16)?;
        let controls = self.unconnected_inputs();
        (0..count)
            .map(|_| {
                let mut voice = patch.voice();
                for &(id, name, value) in &controls {
                    voice.set_input(id, name, value)?;
                }
                Ok(voice)
            })
            .collect()
    }

    pub(super) fn build_pools(&self, rate: u32, count: usize) -> Result<Vec<Pool>, String> {
        let patch = self.graph()?.compile_with_capacity(rate, 16)?;
        let controls = self.unconnected_inputs();
        (0..count)
            .map(|_| {
                let mut pool = Pool::new(&patch, 16).ok_or("Invalid voice capacity")?;
                for &(id, name, value) in &controls {
                    pool.set_input(id, name, value)?;
                }
                Ok(pool)
            })
            .collect()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(&Document {
            version: VERSION,
            patch: self,
        })
        .map_err(|e| e.to_string())?;
        Self::write_document(path, &bytes)
    }

    pub(super) fn write_document(path: &Path, bytes: &[u8]) -> Result<(), String> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        file.write_all(bytes)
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
        doc.patch.restore()
    }

    pub(super) fn restore(mut self) -> Result<Self, String> {
        self.upgrade_envelopes()?;
        self.upgrade_synth_nodes();
        for node in &mut self.nodes {
            match (node.unit, node.source.as_deref()) {
                (unit, Some(source)) => {
                    let mut ports = Ports::parse(unit, source)?;
                    ports.include_values(node.unit, &node.values);
                    node.ports = Some(ports);
                }
                (Unit::Code, None) => return Err("Missing Code source".into()),
                (_, None) => {}
            }
        }
        self.validate()?;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synthen::live::Event;

    // SPEC.md §4 – Routing i trackern, Renderingsordning per sample
    #[test]
    fn new_fx_passes_stereo_and_negative_level_inverts_polarity() {
        let mut m = Model::new_fx().unwrap();
        let mut frame = synthen::vm::Frame {
            audio: [0.5, -0.75],
            gate: true,
            velocity: 1.,
            ..Default::default()
        };
        assert_eq!(m.nodes.len(), 1);
        assert_eq!(m.nodes[0].unit, Unit::Code);
        let control = &m.nodes[0].inputs()[0];
        assert_eq!((control.min, control.max, control.default), (-1., 1., 1.));
        let mut voice = m.build_lanes(48000, 1).unwrap().pop().unwrap();
        assert_eq!(voice.process(&mut frame).audio, frame.audio);
        m.nodes[0].values[0] = -0.5;
        let mut voice = m.build_lanes(48000, 1).unwrap().pop().unwrap();
        assert_eq!(voice.process(&mut frame).audio, [-0.25, 0.375]);
    }

    // SPEC.md §4 – Effect lanes och sends, §5 – Visuell patchning
    #[test]
    fn lanes_share_controls_but_keep_independent_state_and_respect_cables() {
        let mut m = Model::new_fx().unwrap();
        let source = m.add(Unit::Code, 0., 0.);
        m.set_code(source, "in step = 0.1; out count; count += step;")
            .unwrap();
        m.nodes[source].values[0] = 0.25;
        assert!(m.connect(source, 0, 0));
        let mut voices = m.build_lanes(48000, 2).unwrap();
        let mut frame = synthen::vm::Frame {
            audio: [1., -1.],
            gate: true,
            velocity: 1.,
            ..Default::default()
        };
        assert_eq!(voices[0].process(&mut frame).audio, [0.25, -0.25]);
        assert_eq!(voices[0].process(&mut frame).audio, [0.5, -0.5]);
        assert_eq!(voices[1].process(&mut frame).audio, [0.25, -0.25]);
    }

    // SPEC.md §5 – Återanvändbara frontpaneler, Redigering av kodnoder
    #[test]
    fn nested_layouts_share_parameters_but_keep_their_own_controls() {
        let mut m = Model::default();
        let id = m.add(Unit::Code, 0., 0.);
        m.nodes[id].layout_mut(None).panel_hidden = true;
        let inner = m.group(&[id, 0], &[]).unwrap();
        let outer = m.group(&[1], &[inner]).unwrap();
        assert_eq!(m.nodes[id].layout(Some(inner)), &Layout::default());
        for scope in [None, Some(inner), Some(outer)] {
            let layout = m.nodes[id].layout_mut(scope);
            layout.panel = Some([scope.map_or(-1., |i| i as f32), 20.]);
            layout.controls.push(Control {
                kind: ControlKind::Knob,
                input: 0,
                pos: [1., 2.],
            });
        }
        m.set_code(id, "in x; in signal; out value; value = signal;")
            .unwrap();
        for scope in [None, Some(inner), Some(outer)] {
            assert_eq!(m.nodes[id].layout(scope).controls[0].input, 1);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested.json");
        m.save(&path).unwrap();
        let mut loaded = Model::load(&path).unwrap();
        assert_eq!(loaded, m);
        loaded.ungroup(inner).unwrap();
        assert_eq!(
            loaded.nodes[id].layout(Some(0)),
            m.nodes[id].layout(Some(outer))
        );
        assert_eq!(loaded.nodes[id].layout(None), m.nodes[id].layout(None));
        loaded.validate().unwrap();
    }

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn patch_rejects_foreign_layouts_and_invalid_nested_controls() {
        let mut m = Model::default();
        let g = m.group(&[0, 1], &[]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid.json");
        m.save(&path).unwrap();
        let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        doc["patch"]["nodes"][2]["layouts"] = serde_json::json!({"0":{"panel_hidden":true}});
        fs::write(&path, doc.to_string()).unwrap();
        assert!(Model::load(&path).is_err());
        m.nodes[0].layout_mut(Some(g)).controls.push(Control {
            kind: ControlKind::Slider,
            input: 99,
            pos: [0., 0.],
        });
        assert!(m.validate().is_err());
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn code_edits_follow_port_names_and_survive_save() {
        let mut m = Model::default();
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(
            id,
            "in signal; in x = 2; in y = 0.5; out z; z = signal + x + y;",
        )
        .unwrap();
        m.nodes[id].values[1] = 1.5;
        m.nodes[id].root.controls.push(Control {
            kind: ControlKind::Button,
            input: 1,
            pos: [10., 20.],
        });
        assert!(m.connect(0, id, 0));
        assert!(m.connect(id, 3, 0));
        let source = "in x; in y = -2; in signal; out z; z = signal * x + y;";
        m.set_code(id, source).unwrap();
        assert_eq!(m.nodes[id].values, [1.5, -2., 0.]);
        assert_eq!(m.nodes[id].root.controls[0].input, 0);
        assert!(m.wires.contains(&Wire {
            from: 0,
            to: id,
            input: 2
        }));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("custom.json");
        m.save(&path).unwrap();
        let restored = Model::load(&path).unwrap();
        assert_eq!(restored, m);
        assert_eq!(restored.nodes[id].source(), source);
        assert_eq!(play(&restored).sample(), play(&m).sample());
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn broken_code_and_lost_connections_leave_patch_intact() {
        let mut m = Model::default();
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(id, "in a; in b; out y; y = a + b;").unwrap();
        m.nodes[id].root.controls.push(Control {
            kind: ControlKind::Slider,
            input: 1,
            pos: [1., 2.],
        });
        assert!(m.connect(0, id, 0));
        assert!(m.connect(id, 3, 0));
        let before = m.clone();
        for bad in [
            "in a; in b; out y; y = ;",
            "in b; out y;",
            "in a; out y;",
            "in a; in b; out z;",
            "in a; in b; out y; out z;",
            "in a; in b; in c; in d; in e; in f; in g; out y;",
        ] {
            assert!(m.set_code(id, bad).is_err(), "{bad}");
            assert_eq!(m, before);
        }
    }

    // SPEC.md §5 – Redigering av kodnoder, §6 – Referens-VM
    #[test]
    fn implicit_stereo_is_independent_of_visible_ports() {
        let mut m = Model {
            groups: vec![],
            nodes: vec![],
            wires: vec![],
        };
        let id = m.add(Unit::Code, 0., 0.);
        m.set_code(id, "audioout l, r; l = 0.5; r = -0.5;").unwrap();
        assert!(m.nodes[id].inputs().is_empty());
        assert!(m.nodes[id].output().is_none());
        assert_eq!(play(&m).sample(), [0.5, -0.5]);
    }

    // SPEC.md §5 – Redigering av kodnoder, §6 – Referens-VM
    #[test]
    fn dsp_help_examples_build_and_envelope_matches_factory() {
        let manual = include_str!("../../docs/dsp.md").replace("\r\n", "\n");
        let mut compared = false;
        for topic in manual.split("\n## ").skip(1) {
            for block in topic.split("~~~rust\n").skip(1) {
                let (code, _) = block.split_once("\n~~~").unwrap();
                let mut m = Model::default();
                let id = m.add(Unit::Code, 0., 0.);
                m.set_code(id, code)
                    .unwrap_or_else(|e| panic!("{code}\n{e}"));
                m.build(48000).unwrap();
                if topic.starts_with("Envelope\n") {
                    let mut reference = play(&Model::default());
                    let env = m
                        .nodes
                        .iter()
                        .position(|n| n.unit == Unit::Envelope)
                        .unwrap();
                    m.nodes.swap(env, id);
                    m.nodes.pop();
                    let mut example = play(&m);
                    for i in 0..14000 {
                        if i == 960 {
                            reference.event(Event::Off { key: 1 });
                            example.event(Event::Off { key: 1 });
                        }
                        assert_eq!(example.sample(), reference.sample());
                        assert_eq!(example.active(), reference.active());
                    }
                    assert_eq!(example.active(), 0);
                    compared = true;
                }
            }
        }
        assert!(compared);
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn factory_control_limits_survive_edits_and_restore() {
        let mut m = Model::default();
        for code in [
            "in ratio = 32; out value;",
            "param semitones = 48; out value;",
            "param semitones = 0.5; out value;",
        ] {
            assert!(m.set_code(0, code).is_err());
        }
        m.set_code(0, "in ratio = 1; out value; value = ratio;")
            .unwrap();
        let mut fractional = Model::default();
        fractional.nodes[0].values[4] = 0.5;
        assert!(fractional.restore().is_err());
        m.nodes[0].values[0] = 32.;
        assert!(m.restore().is_err());
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn factory_sources_edit_locally_and_reload_with_controls() {
        let mut m = Model::default();
        for unit in UNITS {
            let id = m.add(unit, 0., 0.);
            let original = m.nodes[id].source();
            let code = format!("float extra;\n{original}\nextra = 1;");
            let expected = m.nodes[id].inputs().to_vec();
            m.set_code(id, &code).unwrap();
            assert_eq!(m.nodes[id].source(), code);
            assert_eq!(m.nodes[id].inputs(), expected);
        }
        assert_eq!(m.nodes[1].source(), Unit::Envelope.source());
        for i in [2, 4, 5, 6] {
            assert!(!m.connect(1, 0, i));
        }
        assert!(m.connect(1, 0, 3));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("custom.json");
        m.save(&path).unwrap();
        let restored = Model::load(&path).unwrap();
        assert_eq!(restored, m);
        restored.build(48000).unwrap();
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn ratio_tuning_and_phase_modulation_do_not_accumulate_modulation() {
        let mut g = Graph::default();
        let id = g.add(&Unit::Oscillator.source()).unwrap();
        let mut v = g.compile(48000).unwrap().voice();
        let mut f = synthen::vm::Frame {
            gate: true,
            trigger: true,
            note: 58,
            ..Default::default()
        };
        for (port, value) in [
            ("wave", 1.),
            ("ratio", 2.),
            ("semitones", -12.),
            ("cents", 50.),
        ] {
            v.set_input(id, port, value).unwrap();
        }
        let step = 440. * 2f32.powf(0.5 / 12.) / 48000.;
        for (i, pm) in [-0.25, 0., 1., 0.].into_iter().enumerate() {
            v.set_input(id, "phasemod", pm).unwrap();
            v.process(&mut f);
            let phase = (step * (i + 1) as f32 + pm).rem_euclid(1.);
            assert!((v.output(id, "value").unwrap() - (2. * phase - 1.)).abs() < 1e-6);
        }
        v.set_input(id, "ratio", 0.).unwrap();
        v.set_input(id, "offset", 0.5).unwrap();
        let mut starts = Vec::new();
        for _ in 0..8 {
            f.trigger = true;
            v.process(&mut f);
            let sample = v.output(id, "value").unwrap();
            assert!((-1.0..0.0).contains(&sample));
            starts.push(sample);
            v.process(&mut f);
            assert_eq!(v.output(id, "value"), Some(sample));
        }
        assert!(starts.windows(2).any(|p| p[0] != p[1]));
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn svf_modes_share_integrators_and_notch_sums_low_and_high() {
        let mut graph = Graph::default();
        let id = graph.add(&Unit::Filter.source()).unwrap();
        let patch = graph.compile(32000).unwrap();
        let mut voices = [0., 1., 2., 3., 0.].map(|mode| {
            let mut voice = patch.voice();
            voice.set_input(id, "mode", mode).unwrap();
            voice.set_input(id, "cutoff", 20000.).unwrap();
            voice.set_input(id, "q", 20.).unwrap();
            voice
        });
        for i in 0..1024 {
            let mode = i % 4;
            voices[4].set_input(id, "mode", mode as f32).unwrap();
            let [lp, hp, bp, notch, selected] = voices.each_mut().map(|v| {
                v.set_input(id, "signal", if i == 0 { 1. } else { 0. })
                    .unwrap();
                v.process(&mut Default::default());
                v.output(id, "value").unwrap()
            });
            assert_eq!(selected, [lp, hp, bp, notch][mode]);
            assert!((notch - lp - hp).abs() < 1e-5);
            assert!((lp + hp + bp / 20. - if i == 0 { 1. } else { 0. }).abs() < 1e-4);
            if i == 0 {
                assert!(lp > 0.9 && hp > 0. && bp > 0.);
            }
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn oscillator_switches_shape_without_resetting_phase() {
        let mut g = Graph::default();
        let id = g.add(&Unit::Oscillator.source()).unwrap();
        let mut voice = g.compile(48000).unwrap().voice();
        let mut frame = synthen::vm::Frame {
            note: 58,
            gate: true,
            ..Default::default()
        };
        voice.set_input(id, "level", 0.5).unwrap();
        for (i, wave) in [0., 0.5, 1., 1., 0.49].into_iter().enumerate() {
            let phase = (i + 1) as f32 * 440. / 48000.;
            let expected = if wave < 0.5 {
                (phase * std::f32::consts::TAU).sin() * 0.5
            } else {
                phase - 0.5
            };
            voice.set_input(id, "wave", wave).unwrap();
            voice.process(&mut frame);
            assert!((voice.output(id, "value").unwrap() - expected).abs() < 1e-6);
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    fn adsr_releases_from_each_stage_and_retriggers() {
        let mut g = Graph::default();
        let id = g.add(&Unit::Envelope.source()).unwrap();
        let mut voice = g.compile(1024).unwrap().voice();
        for (name, value) in [
            ("attack", 4. / 1024.),
            ("decay", 2. / 1024.),
            ("sustain", 0.5),
            ("release", 2. / 1024.),
        ] {
            voice.set_input(id, name, value).unwrap();
        }
        let mut frame = synthen::vm::Frame {
            velocity: 0.5,
            ..Default::default()
        };
        for duration in [2, 5, 8] {
            let levels = [0.25, 0.5, 0.75, 1., 0.75, 0.5, 0.5, 0.5];
            frame.gate = true;
            frame.trigger = true;
            for &level in &levels[..duration] {
                assert!(voice.process(&mut frame).active);
                assert_eq!(voice.output(id, "value"), Some(level * 0.5));
            }
            frame.gate = false;
            frame.trigger = true;
            assert!(voice.process(&mut frame).active);
            assert_eq!(voice.output(id, "value"), Some(levels[duration - 1] * 0.25));
            if duration != 2 {
                assert!(!voice.process(&mut frame).active);
                assert_eq!(voice.output(id, "value"), Some(0.));
            }
        }
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR
    #[test]
    #[ignore = "renders 400 seconds of audio"]
    fn long_release_ends_at_the_requested_sample() {
        let mut g = Graph::default();
        let id = g.add(&Unit::Envelope.source()).unwrap();
        let mut voice = g.compile(48000).unwrap().voice();
        let mut frame = synthen::vm::Frame {
            velocity: 1.,
            gate: true,
            trigger: true,
            ..Default::default()
        };
        voice.set_input(id, "release", 400.).unwrap();
        voice.process(&mut frame);
        frame.gate = false;
        frame.trigger = true;
        for _ in 1..19_200_000 {
            assert!(voice.process(&mut frame).active);
        }
        assert!(!voice.process(&mut frame).active);
    }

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
        model.nodes[1].root.panel = Some([101.0, 52.0]);
        model.nodes[1].root.panel_hidden = true;
        model.nodes[1].root.controls.push(Control {
            kind: ControlKind::Display,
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
            groups: vec![],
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
        let second = model.add(Unit::Oscillator, 0., 0.);
        let first_control = Control {
            kind: ControlKind::Slider,
            input: 1,
            pos: [8., 16.],
        };
        let second_control = Control {
            kind: ControlKind::Select,
            input: 1,
            pos: [24., 32.],
        };
        model.nodes[0].root.controls.push(first_control);
        model.nodes[second].root.controls.push(second_control);
        model.validate().unwrap();
        model.remove(0);
        assert_eq!(model.nodes[second - 1].root.controls, [second_control]);
        assert_eq!(
            model
                .nodes
                .iter()
                .flat_map(|node| &node.root.controls)
                .count(),
            1
        );
    }

    // SPEC.md §5 – Kontrolltyper på frontpanelen
    #[test]
    fn control_kind_cycles_and_round_trips_with_legacy_fallback() {
        use ControlKind::*;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("controls.json");
        let mut m = Model::default();
        m.nodes[0].root.controls.push(Control {
            kind: Slider,
            input: 0,
            pos: [12., 24.],
        });
        for expected in [Slider, Knob, Button, Select, Display] {
            assert_eq!(m.nodes[0].root.controls[0].kind, expected);
            m.save(&path).unwrap();
            assert_eq!(Model::load(&path).unwrap(), m);
            m.nodes[0].root.controls[0].kind = expected.next();
        }
        assert_eq!(m.nodes[0].root.controls[0].kind, Slider);

        let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let field = "/patch/nodes/0/controls/0";
        doc.pointer_mut(field)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("kind");
        fs::write(&path, doc.to_string()).unwrap();
        assert_eq!(Model::load(&path).unwrap(), m);
        doc.pointer_mut(field).unwrap()["kind"] = "Unknown".into();
        fs::write(&path, doc.to_string()).unwrap();
        assert!(Model::load(&path).is_err());
    }

    // SPEC.md §5 – Moduler och Återanvändbara frontpaneler
    #[test]
    fn patch_files_validate_both_views_and_connections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("patch.json");
        let mut model = Model::default();
        model.nodes[0].root.panel = Some([23.0, 90.0]);
        model.nodes[0].root.panel_hidden = true;
        let control = Control {
            kind: ControlKind::Knob,
            input: 1,
            pos: [56., 80.],
        };
        model.nodes[0].root.controls.push(control);
        model.nodes[0].values[0] = 12.0;
        model.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), model);
        model.nodes[0].root.controls[0].pos[1] = f32::NAN;
        assert!(model.save(&path).is_err());
        model.nodes[0].root.controls[0] = control;
        model.nodes[0].root.panel = Some([f32::INFINITY, 0.0]);
        assert!(model.save(&path).is_err());
        let valid: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut legacy = valid.clone();
        let node = legacy["patch"]["nodes"][0].as_object_mut().unwrap();
        node.remove("panel_hidden");
        node.remove("controls");
        fs::write(&path, legacy.to_string()).unwrap();
        let loaded = Model::load(&path).unwrap();
        assert!(!loaded.nodes[0].root.panel_hidden);
        assert!(loaded.nodes[0].root.controls.is_empty());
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
