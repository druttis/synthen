//! Reference execution of compiled DSP graphs. Only construction allocates.
mod node;
#[cfg(all(windows, target_arch = "x86_64"))]
pub use node::native::{native_ready, with_native_buffer};

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn with_native_buffer<T>(render: impl FnOnce() -> T) -> T {
    render()
}
#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn native_ready() -> Result<usize, String> {
    Ok(0)
}
pub(crate) use crate::dsp::number;

use crate::dsp::{self, Kind};
use crate::random::{PlayerState as Random, fresh_seed};
pub(crate) use node::Budget;
use node::{Memory, Node};
use number::Number;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub gate: bool,
    pub trigger: bool,
    pub note: u8,
    /// Already normalized by the tracker or live input.
    pub velocity: f32,
    pub audio: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Output {
    pub active: bool,
    pub audio: [f32; 2],
}

/// Clamp only the feedback tap. Ordinary outputs and sends retain their level.
pub fn history(audio: [f32; 2]) -> [f32; 2] {
    audio.map(|x| if x.is_finite() { x.clamp(-1., 1.) } else { 0. })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct History {
    pub voice: [f32; 2],
    pub track: [f32; 2],
    pub fx: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HistoryUse {
    pub voice: bool,
    pub track: bool,
    pub fx: bool,
}

#[derive(Default)]
pub struct Graph {
    nodes: Vec<Node>,
    bpm: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct StackNode {
    pub(crate) global: bool,
    pub(crate) selected: bool,
    pub(crate) index: usize,
    pub(crate) program: dsp::Program,
    pub(crate) inputs: BTreeMap<usize, Vec<(usize, usize)>>,
}

#[derive(Clone)]
pub struct Patch {
    pub(crate) reads: HistoryUse,
    graph: Arc<Graph>,
    order: Arc<[Step]>,
    global_count: usize,
    globals: dsp::Globals,
}

// Shared between all voices. Resolve graph metadata once, but read each
// source from its live slot so back edges still see the preceding sample.
struct Step {
    id: usize,
    inputs: Box<[Input]>,
    outputs: Box<[(usize, Kind)]>,
}

struct Input {
    port: usize,
    sources: Box<[Source]>,
}

struct Source {
    node: usize,
    slot: usize,
    global: bool,
}

impl Step {
    fn new(id: usize, nodes: &[Node]) -> Self {
        let node = &nodes[id];
        let inputs = node
            .inputs
            .iter()
            .map(|(&port, wires)| Input {
                port,
                sources: wires
                    .iter()
                    .map(|&(from, slot)| Source {
                        node: from,
                        slot,
                        global: nodes[from].global,
                    })
                    .collect(),
            })
            .collect();
        let outputs = node
            .program
            .bindings
            .iter()
            .enumerate()
            .filter_map(|(slot, b)| match b.kind {
                Kind::AudioOutLeft | Kind::AudioOutRight => Some((slot, b.kind)),
                Kind::Active if node.selected => Some((slot, b.kind)),
                _ => None,
            })
            .collect();
        Self {
            id,
            inputs,
            outputs,
        }
    }
}

pub struct Voice<R = Random> {
    random: R,
    pub(crate) history: History,
    patch: Patch,
    memory: Vec<Memory>,
}

impl Graph {
    fn signal_bindings(&self) -> impl Iterator<Item = &str> {
        self.nodes.iter().flat_map(|node| {
            node.program
                .bindings
                .iter()
                .filter_map(|b| b.name.strip_prefix("@signal:"))
        })
    }

    pub fn signal_ports(&self) -> Vec<(u16, bool)> {
        self.signal_bindings()
            .filter_map(|binding| {
                let (slot, suffix) = binding.split_once(':')?;
                let (_, direction) = suffix.split_once(':')?;
                Some((slot.parse().ok()?, direction == "out"))
            })
            .collect()
    }

    /// Set project tempo before compiling the graph for either backend.
    pub fn with_bpm(mut self, bpm: u32) -> Self {
        self.bpm = Some(bpm);
        self
    }

    pub(crate) fn globals(&self, rate: u32) -> dsp::Globals {
        dsp::Globals {
            rate: rate as f32,
            bpm: self.bpm.unwrap_or(dsp::DEFAULT_BPM) as f32,
        }
    }

    /// Reference VM budget per voice: estimated bytes and work units per sample.
    pub fn estimate(&self) -> Result<(usize, usize), String> {
        Ok(self.budget()?.estimate())
    }

    pub(crate) fn budget(&self) -> Result<Budget, String> {
        let mut budget = Budget::default();
        for n in &self.nodes {
            budget.include(n)?;
        }
        Ok(budget)
    }
    pub fn add(&mut self, source: &str) -> Result<usize, String> {
        let program = dsp::compile(source).map_err(|error| error.to_string())?;
        self.add_program(program)
    }

    pub fn add_project(&mut self, project: &str, source: &str) -> Result<usize, String> {
        let program = dsp::compile_project(project, source).map_err(|e| e.to_string())?;
        self.add_program(program)
    }

    /// Signal slots follow user-declared writable memory. The public ID stays
    /// stable when the display name or the track position changes.
    pub fn add_signal_project(
        &mut self,
        project: &str,
        slot: u16,
        output: bool,
        name: &str,
    ) -> Result<usize, String> {
        let offset = dsp::project_words(project)? + usize::from(slot);
        if offset >= crate::random::PROJECT_WORDS {
            return Err("Track signal exceeds project memory".into());
        }
        let (source, dir) = if output {
            ("float bus; in port; bus=port;", "out")
        } else {
            ("float bus; out port; port=bus;", "in")
        };
        let mut p = dsp::compile(source).map_err(|e| e.to_string())?;
        p.bindings[0].name = format!("@signal:{slot}:{offset}:{dir}");
        p.label = Some(name.into());
        self.add_program(p)
    }

    pub fn add_named_project(
        &mut self,
        project: &str,
        source: &str,
        name: &str,
    ) -> Result<usize, String> {
        let mut program = dsp::compile_project(project, source).map_err(|e| e.to_string())?;
        program.label = Some(name.into());
        self.add_program(program)
    }

    /// Use the project type name for this instance without rewriting the source.
    pub fn add_named(&mut self, source: &str, name: &str) -> Result<usize, String> {
        let mut program = dsp::compile(source).map_err(|error| error.to_string())?;
        program.label = Some(name.into());
        self.add_program(program)
    }

    /// Build and validate the single shared hook before installing a project.
    pub fn pre_sample(project: &str) -> Result<Option<Self>, String> {
        let Some(program) = dsp::compile_pre_sample(project).map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let mut graph = Self::default();
        graph.add_program(program)?;
        graph.budget()?.check_capacity(1)?;
        Ok(Some(graph))
    }

    pub(crate) fn add_program(&mut self, mut program: dsp::Program) -> Result<usize, String> {
        // Both the editor and export derive their storage and jumps from this IR.
        dsp::BasicScriptVisitor.run(&mut program);
        let index = self.nodes.len();
        self.nodes.push(Node::new(program)?);
        Ok(index)
    }

    fn port(&self, node: usize, name: &str, kind: Kind) -> Option<usize> {
        self.nodes
            .get(node)?
            .program
            .bindings
            .iter()
            .position(|b| b.name == name && b.kind == kind)
    }

    /// Rebind just this instance of an audio input before stack or JIT compilation.
    pub fn set_fx_input(&mut self, node: usize, offset: usize, mono: bool) -> Result<(), String> {
        // Words 0 and 1 form the reserved stereo pair. Named inputs start at 2.
        if !(offset == 0 && !mono || (2..u16::MAX as usize).contains(&offset)) {
            return Err("Invalid FX input offset".into());
        }
        self.nodes
            .get_mut(node)
            .ok_or("Unknown FX node")?
            .set_fx_input(offset as u16, mono)
    }

    /// Bind the known factory templates to their non-voice defaults without
    /// changing the instruction indices shared by all scopes.
    pub fn add_adapted_project(
        &mut self,
        project: &str,
        source: &str,
        name: &str,
        global: bool,
    ) -> Result<usize, String> {
        use dsp::{Op, Slot, Type, Value};
        let mut p = dsp::compile_project(project, source).map_err(|e| e.to_string())?;
        p.label = Some(name.into());
        for (i, b) in p.bindings.iter_mut().enumerate() {
            match b.kind {
                Kind::Note => b.initial = 0.,
                Kind::Gate if global => b.initial = 1.,
                Kind::Trigger if global => {
                    b.initial = 1.;
                    let zero = Value(p.ops.len());
                    p.ops.extend([Op::Literal(0.), Op::Write(Slot(i), zero)]);
                    p.types.extend([Some(Type::Float), None]);
                }
                _ => continue,
            }
            b.kind = Kind::Local;
            if !global {
                b.name = "@fx:note".into();
            }
        }
        self.add_program(p)
    }

    /// A Value processor uses the normalized frame word in place of velocity.
    /// Keep the language scopes distinct despite the shared storage.
    pub fn validate_track(&self, value: bool) -> Result<(), String> {
        for node in &self.nodes {
            for b in &node.program.bindings {
                match (value, b.name.as_str()) {
                    (false, "$value") => return Err("$value requires a Value track".into()),
                    (true, "$note" | "$velocity") => {
                        return Err(format!("{} requires a Note track", b.name));
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub fn validate_fx(&self) -> Result<(), String> {
        for node in &self.nodes {
            for binding in &node.program.bindings {
                if binding.name.starts_with('$')
                    && matches!(
                        binding.kind,
                        Kind::Note | Kind::Velocity | Kind::Gate | Kind::Trigger
                    )
                {
                    return Err(format!("{} requires a voice", binding.name));
                }
            }
        }
        Ok(())
    }

    pub fn select_active(&mut self, node: usize, selected: bool) -> Result<(), String> {
        self.nodes.get_mut(node).ok_or("unknown node")?.selected = selected;
        Ok(())
    }

    /// Global nodes run once for the instrument, before its active voices.
    pub fn set_global(&mut self, id: usize, global: bool) -> Result<(), String> {
        let node = self.nodes.get(id).ok_or("unknown node")?;
        if global {
            for binding in &node.program.bindings {
                let reason = match binding.kind {
                    Kind::Note => "note",
                    Kind::Velocity => "velocity",
                    Kind::Gate | Kind::Trigger => "gate/trigger",
                    Kind::AudioInLeft | Kind::AudioInRight => "audioin",
                    Kind::LastVoiceLeft | Kind::LastVoiceRight => "lastvoice",
                    Kind::AudioOutLeft | Kind::AudioOutRight => "audioout",
                    Kind::Active => "aout",
                    _ => continue,
                };
                return Err(format!(
                    "Node #{}: Global cannot use {reason} ({})",
                    id + 1,
                    binding.name
                ));
            }
            for &(from, _) in node.inputs.values().flatten() {
                if from != id && !self.nodes[from].global {
                    return Err(Self::scope_error(from, id));
                }
            }
        } else if let Some(to) = self.nodes.iter().enumerate().find_map(|(to, n)| {
            (id != to && n.global && n.inputs.values().flatten().any(|&(from, _)| from == id))
                .then_some(to)
        }) {
            return Err(Self::scope_error(id, to));
        }
        self.nodes[id].global = global;
        Ok(())
    }

    fn scope_error(from: usize, to: usize) -> String {
        format!(
            "Voice node #{} cannot feed Global node #{}",
            from + 1,
            to + 1
        )
    }

    pub fn connect(
        &mut self,
        from: usize,
        out: &str,
        to: usize,
        input: &str,
    ) -> Result<(), String> {
        let source = self.port(from, out, Kind::Output).ok_or("unknown output")?;
        let target = self.port(to, input, Kind::Input).ok_or("unknown input")?;
        if self.nodes[to].global && !self.nodes[from].global {
            return Err(Self::scope_error(from, to));
        }
        self.nodes[to]
            .inputs
            .entry(target)
            .or_default()
            .push((from, source));
        Ok(())
    }

    pub fn compile(self, sample_rate: u32) -> Result<Patch, String> {
        self.compile_with_capacity(sample_rate, 1)
    }

    /// Realtime rendering discards subnormal feedback without changing
    /// the host floating-point environment or offline reference semantics.
    pub fn compile_for_editor(mut self, sample_rate: u32, voices: usize) -> Result<Patch, String> {
        for node in &mut self.nodes {
            node.flush_subnormals = true;
            for binding in &mut node.program.bindings {
                if binding.kind == Kind::Local
                    && binding.ty() == dsp::Type::Float
                    && binding.initial.is_subnormal()
                {
                    binding.initial = 0.0f32.copysign(binding.initial);
                }
            }
        }
        self.compile_with_capacity(sample_rate, voices)
    }

    pub fn compile_with_capacity(
        mut self,
        sample_rate: u32,
        voices: usize,
    ) -> Result<Patch, String> {
        if !(1..=16).contains(&voices) {
            return Err("invalid voice count".into());
        }
        if sample_rate == 0 {
            return Err("invalid sample rate".into());
        }
        let mut budget = node::Budget::default();
        let mut reads = HistoryUse::default();
        for node in &self.nodes {
            budget.include(node)?;
            budget.check_capacity(voices)?;
            for binding in &node.program.bindings {
                match binding.kind {
                    Kind::LastVoiceLeft | Kind::LastVoiceRight => reads.voice = true,
                    Kind::LastTrackLeft | Kind::LastTrackRight => reads.track = true,
                    Kind::LastFxLeft | Kind::LastFxRight => reads.fx = true,
                    _ => {}
                }
            }
        }
        let order = self.execution_order();
        for node in &mut self.nodes {
            node.prepare_native();
        }
        let order = order
            .into_iter()
            .map(|id| Step::new(id, &self.nodes))
            .collect();
        Ok(Patch {
            reads,
            global_count: self.nodes.iter().filter(|n| n.global).count(),
            globals: self.globals(sample_rate),
            graph: Arc::new(self),
            order,
        })
    }

    pub(crate) fn into_stack_nodes(mut self) -> Vec<StackNode> {
        self.execution_order()
            .into_iter()
            .map(|index| {
                let node = &mut self.nodes[index];
                StackNode {
                    global: node.global,
                    selected: node.selected,
                    index,
                    program: std::mem::take(&mut node.program),
                    inputs: std::mem::take(&mut node.inputs),
                }
            })
            .collect()
    }

    fn execution_order(&mut self) -> Vec<usize> {
        let mut dependencies = Vec::new();
        for node in &mut self.nodes {
            let mut edges = Vec::new();
            for wires in node.inputs.values_mut() {
                wires.sort_unstable();
                edges.extend(wires.iter().map(|&(from, _)| from));
            }
            dependencies.push(edges);
        }
        // Iterative DFS postorder. An edge to a visiting ancestor reads that
        // node's output before it runs, so its slot still holds the last sample.
        let mut order = Vec::new();
        let mut seen = vec![false; self.nodes.len()];
        let roots = 0..self.nodes.len();
        for root in roots.clone().filter(|&i| self.nodes[i].global).chain(roots) {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            let mut stack = vec![(root, dependencies[root].iter())];
            while let Some((id, inputs)) = stack.last_mut() {
                if let Some(&next) = inputs.next() {
                    if !seen[next] {
                        seen[next] = true;
                        stack.push((next, dependencies[next].iter()));
                    }
                } else {
                    order.push(*id);
                    stack.pop();
                }
            }
        }
        order
    }
}

impl Patch {
    pub(crate) fn check_capacity(&self, voices: usize) -> Result<(), String> {
        self.graph.budget()?.check_capacity(voices)
    }

    pub fn voice(&self) -> Voice {
        self.voice_with_seed(fresh_seed())
    }

    pub fn voice_with_seed(&self, seed: u64) -> Voice {
        self.make_voice(Random::new(seed), true)
    }

    pub(crate) fn pooled_voice(&self, first: bool) -> Voice<()> {
        self.make_voice((), first)
    }

    fn make_voice<R>(&self, random: R, first: bool) -> Voice<R> {
        Voice {
            random,
            history: History::default(),
            patch: self.clone(),
            memory: self
                .graph
                .nodes
                .iter()
                .map(|n| {
                    if first || !n.global {
                        Memory::new(n)
                    } else {
                        Memory::default()
                    }
                })
                .collect(),
        }
    }
}

// SPEC.md §110 – Transport och låtkonstanter
#[test]
fn global_transport_keeps_integer_precision_past_the_float_mantissa() {
    let mut graph = Graph::default();
    let id = graph
        .add("out x; out y; x=$sample-16777216; y=$rowphase;")
        .unwrap();
    graph.set_global(id, true).unwrap();
    graph.validate_fx().unwrap();
    let mut voice = graph.compile(48000).unwrap().voice();
    let mut random = Random::new(1);
    random.set_transport_row(4, 1, 8192, 33554432, 4096, 0, 16777216, 16781312);
    random.set_transport_sample(16777217, 48000);
    voice.process_with_random(&mut Frame::default(), &mut random);
    assert_eq!(voice.output(id, "x"), Some(1.));
    assert_eq!(voice.output(id, "y"), Some(1. / 4096.));
}

// SPEC.md §18.6 – Nodgränser, §10 – Voice och Global
#[test]
fn shared_source_and_local_feedback_preserve_sum_order_and_depth() {
    use crate::live::{Event, Pool};

    let mut g = Graph::default();
    let source = g.add("out y; y += 0.25;").unwrap();
    g.set_global(source, true).unwrap();
    let sink = g
        .add("param depth = 0.5; in m; out z; audioout l,r; z=m*depth; l=z; r=z;")
        .unwrap();
    g.connect(sink, "z", sink, "m").unwrap();
    g.connect(source, "y", sink, "m").unwrap();
    let patch = g.compile_with_capacity(48000, 2).unwrap();
    #[cfg(all(windows, target_arch = "x86_64"))]
    node::native::assert_native(&patch);
    let mut pool = Pool::new(&patch, 2).unwrap();
    for key in [1, 2] {
        pool.event(Event::On {
            key,
            note: 58,
            velocity: 128,
        });
    }
    // Both voices use the same global output and their own previous sample.
    assert_eq!(pool.sample(), [0.25; 2]);
    assert_eq!(pool.sample(), [0.625; 2]);
    pool.set_port(sink, 0, -0.5);
    assert_eq!(pool.sample(), [-1.0625; 2]);
}

// SPEC.md §18.6 – Nodgränser, §18.7 – Verifiering
#[test]
fn single_wire_preserves_negative_zero() {
    let mut g = Graph::default();
    let source = g.add("audioin a,b; out x; x=a;").unwrap();
    let sink = g.add("in x; out y; y=x;").unwrap();
    g.connect(source, "x", sink, "x").unwrap();
    let mut voice = g.compile(48000).unwrap().voice();
    voice.process(&mut Frame {
        audio: [-0., 0.],
        ..Frame::default()
    });
    assert_eq!(
        voice.output(sink, "y").unwrap().to_bits(),
        (-0f32).to_bits()
    );
}

// SPEC.md §7 – Slump och OSC i stackspelaren, §6 – DSP-språk
#[test]
fn seeded_random_is_local_and_advances_only_on_executed_calls() {
    let mut graph = Graph::default();
    let source = "gtin g,t; audioout l,r; if (g) { l=random(); } r=random();";
    graph.add(source).unwrap();
    let patch = graph.compile(48000).unwrap();
    let mut a = patch.voice_with_seed(u64::MAX);
    let mut b = patch.voice_with_seed(u64::MAX);
    let mut frame = Frame {
        gate: true,
        ..Frame::default()
    };
    for _ in 0..8 {
        let [first, second] = a.process(&mut frame).audio;
        assert_eq!(b.process(&mut Frame::default()).audio, [0., first]);
        assert_eq!(b.process(&mut Frame::default()).audio, [0., second]);
    }
}

impl Voice {
    pub fn into_shared(self) -> Voice<()> {
        Voice {
            patch: self.patch,
            memory: self.memory,
            history: self.history,
            random: (),
        }
    }

    pub fn process(&mut self, frame: &mut Frame) -> Output {
        let mut random = self.random.take();
        random.begin_sample();
        let output = self.process_with_random(frame, &mut random);
        self.random = random;
        output
    }
}

impl<R> Voice<R> {
    pub fn signal_ports(&self) -> Vec<(u16, bool)> {
        self.patch.graph.signal_ports()
    }

    pub fn same_signal_bindings(&self, other: &Self) -> bool {
        self.patch
            .graph
            .signal_bindings()
            .eq(other.patch.graph.signal_bindings())
    }

    pub fn clear_history(&mut self) {
        self.history = History::default();
    }

    pub fn set_last_fx(&mut self, audio: [f32; 2]) {
        if self.patch.reads.fx {
            self.history.fx = history(audio);
        }
    }

    /// Resolve a visual port by declaration order without sending owned strings
    /// to the audio thread. Implicit bindings never count as visible ports.
    pub fn set_port(&mut self, node: usize, input: usize, value: f32) {
        let Some(n) = self.patch.graph.nodes.get(node) else {
            return;
        };
        if let Some((slot, binding)) = n
            .program
            .bindings
            .iter()
            .enumerate()
            .filter(|(_, b)| matches!(b.kind, Kind::Input | Kind::Parameter))
            .nth(input)
            && binding.kind != Kind::Input
            && !self.memory[node].slots.is_empty()
        {
            self.memory[node].set_control(slot, binding, value);
        }
    }
    pub fn output(&self, node: usize, name: &str) -> Option<f32> {
        let port = self.patch.graph.port(node, name, Kind::Output)?;
        Some(self.memory[node].slots.get(port)?[0].float())
    }

    pub fn set_input(&mut self, node: usize, name: &str, value: f32) -> Result<(), &'static str> {
        let port = self
            .patch
            .graph
            .port(node, name, Kind::Input)
            .or_else(|| self.patch.graph.port(node, name, Kind::Parameter))
            .ok_or("unknown input")?;
        let binding = &self.patch.graph.nodes[node].program.bindings[port];
        if binding.kind == Kind::Input {
            return Err("signal inputs are read-only");
        }
        if !self.memory[node].slots.is_empty() {
            self.memory[node].set_control(port, binding, value);
        }
        Ok(())
    }

    pub fn set_bpm(&mut self, bpm: u32) {
        self.patch.globals.bpm = bpm as f32;
    }

    pub fn process_with_random(&mut self, frame: &mut Frame, random: &mut Random) -> Output {
        self.process_globals(random);
        self.process_local(frame, random, None)
    }

    pub(crate) fn process_globals(&mut self, random: &mut Random) {
        if self.patch.global_count != 0 {
            self.run_nodes(0..self.patch.global_count, &Frame::default(), random, None);
        }
    }

    pub(crate) fn process_local(
        &mut self,
        frame: &mut Frame,
        random: &mut Random,
        shared: Option<&Self>,
    ) -> Output {
        if self.patch.reads.voice && frame.gate && frame.trigger {
            self.history.voice = [0.; 2];
        }
        let output = self.run_nodes(
            self.patch.global_count..self.patch.order.len(),
            frame,
            random,
            shared,
        );
        frame.trigger = false;
        if self.patch.reads.voice {
            self.history.voice = history(output.audio);
        }
        output
    }

    fn run_nodes(
        &mut self,
        range: std::ops::Range<usize>,
        frame: &Frame,
        random: &mut Random,
        shared: Option<&Self>,
    ) -> Output {
        let mut output = Output::default();
        let mut selected = false;
        for step in &self.patch.order[range] {
            let id = step.id;
            let node = &self.patch.graph.nodes[id];
            for input in &step.inputs {
                let read = |source: &Source| {
                    let voice = if source.global {
                        shared.unwrap_or(self)
                    } else {
                        &*self
                    };
                    voice.memory[source.node].slots[source.slot][0].float()
                };
                let sum = match &*input.sources {
                    [source] => read(source),
                    sources => sources.iter().map(read).sum(),
                };
                self.memory[id].set_signal(input.port, sum);
            }
            let memory = &mut self.memory[id];
            memory.run(node, frame, &self.history, self.patch.globals, random);
            for &(slot, kind) in &step.outputs {
                match kind {
                    Kind::Active => {
                        selected = true;
                        output.active |= memory.slots[slot][0].truth();
                    }
                    Kind::AudioOutLeft => output.audio[0] += memory.slots[slot][0].float(),
                    Kind::AudioOutRight => output.audio[1] += memory.slots[slot][0].float(),
                    _ => {}
                }
            }
        }
        if !selected {
            output.active = frame.gate;
        }
        output
    }
}

// SPEC.md §18.9 – Subnormala tal i editorn
#[test]
fn editor_breaks_subnormal_feedback_without_changing_reference_or_normal_values() {
    fn graph() -> Graph {
        let mut g = Graph::default();
        g.add_project(
            "global float bank[2]; global float scalar; global float start=1e-40;",
            "audioin x,y; gtin gate,t; out sample; out neg; out saved; out array; out amplified;
             out project; out counter; out init; float pad[2]=1e-40; float history; float ring[2]; int n;
             if t { history=x; ring[1]=y; bank[1]=x; scalar=y; n=1; }
             else { history*=0.5; ring[1]*=0.5; bank[1]*=0.5; scalar*=0.5; }
             amplified=x*8; init=(pad[1]+start)*1e38; sample=x*0.5; neg=y*0.5;
             saved=history*8; array=ring[1]*8;
             project=(bank[1]-scalar)*8; counter=float(n);",
        )
        .unwrap();
        g
    }
    let reference = graph().compile(48000).unwrap();
    let editor = graph().compile_for_editor(48000, 1).unwrap();
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        node::native::assert_native(&reference);
        node::native::assert_native(&editor);
    }
    let check = |patch: &Patch, protected: bool| {
        let mut voice = patch.voice();
        let x = f32::MIN_POSITIVE;
        let mut frame = Frame {
            trigger: true,
            gate: true,
            audio: [x, -x],
            ..Frame::default()
        };
        voice.process(&mut frame);
        assert_eq!(voice.output(0, "saved"), Some(8.0 * x));
        assert_eq!(
            voice.output(0, "init"),
            Some(if protected {
                0.0
            } else {
                (1e-40f32 + 1e-40f32) * 1e38
            })
        );
        let tiny = if protected { 0.0 } else { x * 0.5 };
        assert_eq!(voice.output(0, "sample").unwrap().to_bits(), tiny.to_bits());
        assert_eq!(voice.output(0, "neg").unwrap().to_bits(), (-tiny).to_bits());
        voice.process(&mut frame);
        assert_eq!(voice.output(0, "saved"), Some(tiny * 8.0));
        assert_eq!(
            voice.output(0, "array").unwrap().to_bits(),
            (-tiny * 8.0).to_bits()
        );
        assert_eq!(voice.output(0, "project"), Some(tiny * 16.0));
        assert_eq!(voice.output(0, "counter"), Some(1.0));
        frame.audio[0] = x * 0.5;
        voice.process(&mut frame);
        assert_eq!(voice.output(0, "amplified"), Some(tiny * 8.0));
    };
    check(&reference, false);
    check(&editor, true);
}
