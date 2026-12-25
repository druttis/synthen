//! Compile a DSP node into a backend-independent instruction stream.
mod control;
pub use control::{Control, ControlKind, Storage};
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
    Local,
    Counter,
    Input,
    Modulation,
    Parameter,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Float,
    Int,
}

#[derive(Debug, PartialEq)]
pub struct Binding {
    pub name: String,
    pub kind: Kind,
    pub initial: f32,
    /// Exact initial value for int bindings. Controls also mirror it in initial for the UI.
    pub integer: Option<i32>,
    pub control: Option<Control>,
    pub length: Option<usize>,
}

impl Binding {
    pub fn ty(&self) -> Type {
        if self.integer.is_some() {
            Type::Int
        } else {
            Type::Float
        }
    }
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

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Random,
    Integer(i32),
    Cast(Type, Value),
    Index(Slot, Value),
    SetIndex(Slot, Value, Value),
    Loop(Slot, i32),
    EndLoop,
    Parameter(usize),
    Call(usize, Vec<Value>),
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

#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub parameters: Vec<String>,
    pub ops: Vec<Op>,
    pub types: Vec<Option<Type>>,
    pub result: Value,
}

#[derive(Debug, Default, PartialEq)]
pub struct Program {
    pub functions: Vec<Function>,
    pub bindings: Vec<Binding>,
    pub ops: Vec<Op>,
    /// Result type per instruction. Effects have no result.
    pub types: Vec<Option<Type>>,
}
