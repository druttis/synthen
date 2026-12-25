//! Compile a scalar DSP node into a backend-independent instruction stream.
mod lexer;
mod parser;

pub use parser::compile;

#[derive(Debug, PartialEq)]
pub struct Error {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.line, self.column, self.message)
    }
}
impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Input,
    Output,
    State,
    Gate,
    Trigger,
    Active,
    Note,
    Velocity,
    AudioInLeft,
    AudioInRight,
    AudioOutLeft,
    AudioOutRight,
}

#[derive(Debug, PartialEq)]
pub struct Binding {
    pub name: String,
    pub kind: Kind,
    pub initial: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Global {
    SampleRate,
    SamplePeriod,
    Pi,
    Tau,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
    Sin,
    Abs,
    Floor,
    Fract,
    Exp2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Min,
    Max,
}

/// Index of a value-producing instruction, local to this sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Value(pub usize);

/// Index into the node's bindings, independent of temporary values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot(pub usize);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Literal(f32),
    Global(Global),
    Read(Slot),
    Unary(Unary, Value),
    Binary(Binary, Value, Value),
    Write(Slot, Value),
    If(Value),
    Else,
    EndIf,
}

#[derive(Debug, Default, PartialEq)]
pub struct Program {
    pub bindings: Vec<Binding>,
    pub ops: Vec<Op>,
}
