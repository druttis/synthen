//! First export backend. Only the compiler constructs executable streams.
mod compiler;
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
}

#[derive(Debug)]
pub struct Patch {
    code: Vec<u8>,
    initial: Vec<f32>,
    depth: usize,
}

impl Patch {
    /// Compile independent nodes sharing the same frame and stereo destination.
    pub fn compile(sources: &[&str], rate: u32) -> Result<Self, String> {
        if sources.is_empty() {
            return Err("Expected at least one DSP node".into());
        }
        if rate == 0 {
            return Err("Invalid sample rate".into());
        }
        let mut patch = Self {
            code: Vec::new(),
            initial: Vec::new(),
            depth: 0,
        };
        for (index, source) in sources.iter().enumerate() {
            crate::dsp::compile(source)
                .map_err(|e| e.to_string())
                .and_then(|ir| compiler::emit(&mut patch, ir, rate as f32))
                .map_err(|e| format!("Node {}: {e}", index + 1))?;
        }
        patch.code.push(op::END);
        Ok(patch)
    }
    /// Instruction stream including END. Initial voice data is separate.
    pub fn bytes(&self) -> &[u8] {
        &self.code
    }
    pub fn stack_depth(&self) -> usize {
        self.depth
    }
    pub fn slots(&self) -> usize {
        self.initial.len()
    }
}
