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
mod definitions;
mod player;
pub(crate) mod routing;
mod specialize;
pub use player::Voice;

pub(crate) mod export;
mod links;
mod math;
mod operations;
pub use operations::operation_trials;
pub(crate) mod nodes;
mod x87;

// A signed byte names an exact multiple of 1/128. In particular -0.0
// must stay a full literal, even though it compares equal to +0.0.
pub(crate) fn normalized(value: u32) -> Option<u8> {
    let raw = (f32::from_bits(value) * 128.) as i8;
    ((raw as f32 / 128.).to_bits() == value).then_some(raw as u8)
}

mod op {
    // Keep instruction numbers, exported names and operand lengths together.
    macro_rules! instructions {
        ($($name:ident = $code:literal, $bytes:literal;)+) => {
            $(pub const $name: u8 = $code;)+

            pub(super) fn describe(opcode: u8) -> (&'static str, usize) {
                match opcode {
                    $($name => (stringify!($name), $bytes),)+
                    _ => unreachable!("invalid compiler opcode"),
                }
            }
        };
    }

    instructions! {
        END = 0, 0;
        LEFT = 1, 0;
        RIGHT = 2, 0;
        NOTE = 3, 0;
        VELOCITY = 4, 0;
        GATE = 5, 0;
        TRIGGER = 6, 0;
        CONST = 7, 4;
        LOAD = 8, 1;
        STORE = 9, 1;
        OUT = 10, 1;
        ADD = 11, 0;
        SUB = 12, 0;
        MUL = 13, 0;
        DIV = 14, 0;
        MIN = 15, 0;
        MAX = 16, 0;
        NEG = 17, 0;
        SIN = 18, 0;
        ABS = 19, 0;
        FLOOR = 20, 0;
        FRACT = 21, 0;
        EXP2 = 22, 0;
        NCONST = 23, 1;
        JZ = 24, 2;
        JMP = 25, 2;
        LT = 26, 0;
        LE = 27, 0;
        GT = 28, 0;
        GE = 29, 0;
        EQ = 30, 0;
        NE = 31, 0;
        NOT = 32, 0;
        AND = 33, 0;
        OR = 34, 0;
        RANDOM = 35, 0;
        DROP = 36, 0;
        INTEGER = 37, 4;
        TO_INT = 38, 0;
        TO_FLOAT = 39, 0;
        INDEX = 40, 1;
        SET_INDEX = 41, 1;
        NEXT = 42, 7;
        AFRACT = 43, 0;
        PHASE_ADD = 44, 0;
        PHASE_FLOAT = 45, 0;
        PHASE_SIN = 46, 0;
        PHASE_SAW = 47, 0;
        PHASE_SQUARE = 48, 0;
        PHASE_TRI = 49, 0;
        LAST_VOICE_L = 50, 0;
        LAST_VOICE_R = 51, 0;
        LAST_TRACK_L = 52, 0;
        LAST_TRACK_R = 53, 0;
        LAST_FX_L = 54, 0;
        LAST_FX_R = 55, 0;
        PROJECT_LOAD = 56, 2;
        PROJECT_STORE = 57, 2;
        PROJECT_INDEX = 58, 2;
        PROJECT_SET_INDEX = 59, 2;
        FX_READ = 60, 2;
        ZERO = 61, 0;
        ONE = 62, 0;
        ROUND = 63, 0;
        CEIL = 64, 0;
        TRANSPORT = 65, 1;
    }
}

// Shared by the entire player, never reserved in the per-voice layout.
// The bytecode operand indexes this patch's descriptor table. Native code
// embeds the project offset directly, independent of local slot numbering.
#[derive(Clone, Debug)]
pub(crate) struct ProjectSlot {
    pub table: Option<std::sync::Arc<[u16]>>,
    pub offset: usize,
    pub accum: bool,
    pub len: usize,
    pub bits: u32,
    pub integer: bool,
}

#[derive(Debug)]
pub struct Patch {
    pub(crate) project_slots: Vec<ProjectSlot>,
    pub(crate) reads: crate::vm::HistoryUse,
    code: Vec<u8>,
    // Global nodes form a prefix of the same stream. A local voice only
    // needs the output slots crossing that boundary, never global state.
    pub(crate) global_nodes: usize,
    global_end: usize,
    global_arrays: usize,
    pub(crate) global_slots: Vec<u8>,
    // End offsets include input summation. Labels only name generated routines.
    bodies: Vec<(usize, Option<String>)>,
    private_slots: Vec<Vec<u8>>,
    identities: Vec<crate::dsp::Program>,
    type_ids: Vec<Option<String>>,
    routing_ends: Vec<usize>,
    source: Option<Box<specialize::Frozen>>,
    shared_nodes: Vec<bool>,
    initial: Vec<Number>,
    pub(crate) budget: crate::vm::Budget,
    arrays: Vec<(usize, Number)>,
    active_slots: Vec<u8>,
    uses_random: bool,
    depth: usize,
    inputs: Vec<Input>,
    outputs: Vec<(usize, String, u8)>,
    frozen: Option<Box<specialize::Frozen>>,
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
        Self::frozen(graph, rate, &[], true, false)
    }

    /// Export a patch with all controls frozen in DSP units. Only stereo
    /// output, project writes, selected voice activity and shared random draws are observable.
    pub fn compile_fixed_graph(
        graph: crate::vm::Graph,
        rate: u32,
        controls: &[(usize, &str, f32)],
    ) -> Result<Self, String> {
        Self::compile_song_graph(graph, rate, controls, false)
    }

    /// Keep muted draws if another patch shares this player's random stream
    /// and has observable draws. Live and standalone exports are unchanged.
    pub fn compile_song_graph(
        graph: crate::vm::Graph,
        rate: u32,
        controls: &[(usize, &str, f32)],
        keep_random: bool,
    ) -> Result<Self, String> {
        Self::frozen(graph, rate, controls, false, keep_random)
    }

    fn frozen(
        graph: crate::vm::Graph,
        rate: u32,
        controls: &[(usize, &str, f32)],
        keep_outputs: bool,
        keep_random: bool,
    ) -> Result<Self, String> {
        let mut patch = Self::empty(rate)?;
        patch.budget = graph.budget()?;
        let globals = graph.globals(rate);
        let mut nodes = graph.into_stack_nodes();
        // Keep the project type before control overrides and branch pruning.
        patch.identities = Self::node_types(&nodes);
        fold::set_controls(&mut nodes, controls)?;
        patch.source = Some(Box::new(specialize::Frozen::new(
            &nodes,
            globals,
            keep_outputs,
        )));
        fold::freeze(&mut nodes, globals, keep_outputs, keep_random)?;
        patch.frozen = specialize::Frozen::capture(&nodes, rate, globals.bpm, keep_outputs);
        compiler::graph(&mut patch, nodes, globals)?;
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
        let globals = graph.globals(rate);
        let nodes = graph.into_stack_nodes();
        patch.source = Some(Box::new(specialize::Frozen::new(&nodes, globals, true)));
        patch.frozen = specialize::Frozen::capture(&nodes, rate, globals.bpm, true);
        patch.identities = Self::node_types(&nodes);
        compiler::graph(&mut patch, nodes, globals)?;
        patch.code.push(op::END);
        Ok(patch)
    }

    fn node_types(nodes: &[crate::vm::StackNode]) -> Vec<crate::dsp::Program> {
        nodes
            .iter()
            .map(|n| {
                let mut identity = n.program.clone().into_node_identity();
                // Named FX buses bind an address after the graph has been
                // parsed. It is an instance operand, not part of the DSP.
                for binding in &mut identity.bindings {
                    if matches!(binding.kind, crate::dsp::Kind::FxIn(_)) {
                        binding.kind = crate::dsp::Kind::FxIn(0);
                    }
                }
                identity
            })
            .collect()
    }

    fn empty(rate: u32) -> Result<Self, String> {
        if rate == 0 {
            return Err("Invalid sample rate".into());
        }
        Ok(Self {
            project_slots: Vec::new(),
            reads: Default::default(),
            code: Vec::new(),
            global_nodes: 0,
            global_end: 0,
            global_arrays: 0,
            global_slots: Vec::new(),
            bodies: Vec::new(),
            private_slots: Vec::new(),
            identities: Vec::new(),
            type_ids: Vec::new(),
            routing_ends: Vec::new(),
            source: None,
            shared_nodes: Vec::new(),
            initial: Vec::new(),
            arrays: Vec::new(),
            budget: Default::default(),
            active_slots: Vec::new(),
            uses_random: false,
            depth: 0,
            inputs: Vec::new(),
            outputs: Vec::new(),
            frozen: None,
        })
    }
    pub fn set_default(&mut self, node: usize, name: &str, value: f32) -> Result<(), &'static str> {
        let (id, value) = self.input_value(node, name, value)?;
        if let Some(source) = &mut self.source
            && let Some(n) = source.nodes.iter_mut().find(|n| n.index == node)
            && let Some(b) = n.program.bindings.iter_mut().find(|b| b.name == name)
        {
            b.initial = value.float();
        }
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

    pub fn has_globals(&self) -> bool {
        self.global_end != 0
    }

    /// Logical operand stack high-water mark, independent of the x87 register file.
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

    /// Analysis keeps scalar slot numbers stable in every voice. Only the
    /// first voice owns the arrays referenced by the global prefix.
    pub(crate) fn pool_cells(&self, copies: usize) -> usize {
        let (shared, local) = self.arrays.split_at(self.global_arrays);
        let elements = |arrays: &[(usize, Number)]| arrays.iter().map(|(n, _)| n).sum::<usize>();
        self.slots()
            .saturating_add(self.stack_depth())
            .saturating_add(elements(local))
            .saturating_mul(copies)
            .saturating_add(elements(shared))
    }

    pub fn slots(&self) -> usize {
        self.initial.len()
    }
}
