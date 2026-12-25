//! First export backend. Only the compiler constructs executable streams.
mod compiler;
mod fold;
mod functions;
#[derive(Debug)]
struct Input {
    node: usize,
    name: String,
    slot: u8,
    control: Option<crate::dsp::Control>,
}
use crate::vm::number::Number;
mod player;
pub use player::Voice;

mod op {
    pub const END: u8 = 0;
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const NOTE: u8 = 3;
    pub const VELOCITY: u8 = 4;
    pub const GATE: u8 = 5;
    pub const TRIGGER: u8 = 6;
    pub const CONST: u8 = 7;
    pub const LOAD: u8 = 8;
    pub const STORE: u8 = 9;
    pub const OUT: u8 = 10;
    pub const ADD: u8 = 11;
    pub const SUB: u8 = 12;
    pub const MUL: u8 = 13;
    pub const DIV: u8 = 14;
    pub const MIN: u8 = 15;
    pub const MAX: u8 = 16;
    pub const NEG: u8 = 17;
    pub const SIN: u8 = 18;
    pub const ABS: u8 = 19;
    pub const FLOOR: u8 = 20;
    pub const FRACT: u8 = 21;
    pub const EXP2: u8 = 22;
    pub const PUSH: u8 = 23;
    pub const JZ: u8 = 24;
    pub const JMP: u8 = 25;
    pub const LT: u8 = 26;
    pub const LE: u8 = 27;
    pub const GT: u8 = 28;
    pub const GE: u8 = 29;
    pub const EQ: u8 = 30;
    pub const NE: u8 = 31;
    pub const NOT: u8 = 32;
    pub const AND: u8 = 33;
    pub const OR: u8 = 34;
    pub const RANDOM: u8 = 35;
    pub const DROP: u8 = 36;
    pub const INTEGER: u8 = 37;
    pub const TO_INT: u8 = 38;
    pub const TO_FLOAT: u8 = 39;
    pub const INDEX: u8 = 40;
    pub const SET_INDEX: u8 = 41;
    pub const NEXT: u8 = 42;
}

#[derive(Debug)]
pub struct Patch {
    code: Vec<u8>,
    initial: Vec<Number>,
    pub(crate) budget: crate::vm::Budget,
    arrays: Vec<(usize, Number)>,
    active_slots: Vec<u8>,
    uses_random: bool,
    depth: usize,
    inputs: Vec<Input>,
    outputs: Vec<(usize, String, u8)>,
}

impl Patch {
    /// Compile independent nodes sharing the same frame and stereo destination.
    pub fn compile(sources: &[&str], rate: u32) -> Result<Self, String> {
        if sources.is_empty() {
            return Err("Expected at least one DSP node".into());
        }
        let mut graph = crate::vm::Graph::default();
        for (index, source) in sources.iter().enumerate() {
            graph
                .add(source)
                .map_err(|e| format!("Node {}: {e}", index + 1))?;
        }
        Self::frozen(graph, rate, &[], true)
    }

    /// Export a patch with all controls frozen in DSP units. Only stereo
    /// output, selected voice activity and shared random draws are observable.
    pub fn compile_fixed_graph(
        graph: crate::vm::Graph,
        rate: u32,
        controls: &[(usize, &str, f32)],
    ) -> Result<Self, String> {
        Self::frozen(graph, rate, controls, false)
    }

    fn frozen(
        graph: crate::vm::Graph,
        rate: u32,
        controls: &[(usize, &str, f32)],
        keep_outputs: bool,
    ) -> Result<Self, String> {
        let mut patch = Self::empty(rate)?;
        patch.budget = graph.budget()?;
        let mut nodes = graph.into_stack_nodes();
        fold::freeze(&mut nodes, rate as f32, controls, keep_outputs)?;
        compiler::graph(&mut patch, nodes, rate as f32)?;
        patch.code.push(op::END);
        Ok(patch)
    }

    /// Keep a single node's named controls and visible outputs in voice memory.
    pub fn compile_node(source: &str, rate: u32) -> Result<Self, String> {
        let mut graph = crate::vm::Graph::default();
        graph.add(source)?;
        Self::compile_graph(graph, rate)
    }

    /// Keep the original node indices for control access.
    pub fn compile_graph(graph: crate::vm::Graph, rate: u32) -> Result<Self, String> {
        let mut patch = Self::empty(rate)?;
        patch.budget = graph.budget()?;
        compiler::graph(&mut patch, graph.into_stack_nodes(), rate as f32)?;
        patch.code.push(op::END);
        Ok(patch)
    }

    fn empty(rate: u32) -> Result<Self, String> {
        if rate == 0 {
            return Err("Invalid sample rate".into());
        }
        Ok(Self {
            code: Vec::new(),
            initial: Vec::new(),
            arrays: Vec::new(),
            budget: Default::default(),
            active_slots: Vec::new(),
            uses_random: false,
            depth: 0,
            inputs: Vec::new(),
            outputs: Vec::new(),
        })
    }
    pub fn set_default(&mut self, node: usize, name: &str, value: f32) -> Result<(), &'static str> {
        let (id, value) = self.input_value(node, name, value)?;
        self.initial[id] = value;
        Ok(())
    }

    fn input_value(
        &self,
        node: usize,
        name: &str,
        value: f32,
    ) -> Result<(usize, Number), &'static str> {
        self.inputs
            .iter()
            .find(|input| input.node == node && input.name == name)
            .map(|input| {
                (
                    input.slot as usize,
                    Number::input(input.control.as_ref(), value),
                )
            })
            .ok_or("Unknown control")
    }

    /// Instruction stream including END. Initial voice data is separate.
    pub fn bytes(&self) -> &[u8] {
        &self.code
    }
    pub fn stack_depth(&self) -> usize {
        self.depth
    }
    /// The player shares one stream between all random instructions.
    pub fn random_streams(&self) -> usize {
        usize::from(self.uses_random)
    }
    pub fn array_elements(&self) -> usize {
        self.arrays.iter().map(|(len, _)| len).sum()
    }

    pub fn slots(&self) -> usize {
        self.initial.len()
    }
}
