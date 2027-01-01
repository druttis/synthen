//! Compile a DSP node into a backend-independent instruction stream.
mod control;
pub use control::{Control, ControlKind, Storage};
pub(crate) mod expand;
mod legacy;
mod lexer;
pub(crate) mod number;
pub use legacy::migrate_modin;
mod parser;
pub(crate) use parser::project_words;
mod visitor;
pub use visitor::{BasicScriptVisitor, ScriptVisitor};

pub use parser::{
    STANDARD_LIBRARY, compile, compile_pre_sample, compile_project, project_float_names,
    validate_project,
};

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
    Parameter,
    Output,
    Gate,
    Trigger,
    Active,
    Note,
    Velocity,
    /// Player transport word. Slots 0..=9 are signed integers.
    Transport(u8),
    AudioInLeft,
    AudioInRight,
    /// Compiled FX input word, local to the current player.
    FxIn(u16),
    LastVoiceLeft,
    LastVoiceRight,
    LastTrackLeft,
    LastTrackRight,
    LastFxLeft,
    LastFxRight,
    AudioOutLeft,
    AudioOutRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Float,
    Int,
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub name: String,
    /// Optional display text for signal inputs and outputs.
    pub port_label: Option<String>,
    pub kind: Kind,
    pub initial: f32,
    /// Exact initial value for int bindings. Controls also mirror it in initial for the UI.
    pub integer: Option<i32>,
    /// Immutable Project Code data shared across node and voice instances.
    pub table: Option<std::sync::Arc<[u16]>>,
    pub control: Option<Control>,
    pub length: Option<usize>,
}

impl PartialEq for Binding {
    fn eq(&self, other: &Self) -> bool {
        // Signed zero in a declaration is observable, e.g. through division.
        self.initial.to_bits() == other.initial.to_bits()
            && self.name == other.name
            && self.port_label == other.port_label
            && self.kind == other.kind
            && self.integer == other.integer
            && self.table == other.table
            && self.control == other.control
            && self.length == other.length
    }
}

impl Binding {
    /// The DSP identifier remains the key for expressions and cables.
    pub fn display_name(&self) -> &str {
        self.port_label
            .as_deref()
            .or_else(|| self.control.as_ref().map(|c| c.label.as_str()))
            .unwrap_or(&self.name)
    }

    /// Word offset in the project memory. '@' is not a legal DSP identifier.
    pub fn project_offset(&self) -> Option<usize> {
        if let Some(signal) = self.name.strip_prefix("@signal:") {
            return signal.split(':').nth(1)?.parse().ok();
        }
        self.name
            .strip_prefix("@project:")
            .or_else(|| self.name.strip_prefix("@accum:"))?
            .parse()
            .ok()
    }

    /// An accumulator shares the project address space, but resets every sample.
    pub fn is_accum(&self) -> bool {
        self.name.starts_with("@accum:")
    }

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
    Bpm,
    Pi,
    Tau,
}

pub const DEFAULT_BPM: u32 = 125;

#[derive(Clone, Copy)]
pub(crate) struct Globals {
    pub rate: f32,
    pub bpm: f32,
}

impl Globals {
    pub fn get(self, global: Global) -> f32 {
        match global {
            Global::SampleRate => self.rate,
            Global::SamplePeriod => self.rate.recip(),
            Global::Bpm => self.bpm,
            Global::Pi => std::f32::consts::PI,
            Global::Tau => std::f32::consts::TAU,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
    Sin,
    Abs,
    Floor,
    Ceil,
    Round,
    Fract,
    AFract,
    PhaseFloat,
    PhaseSin,
    PhaseSaw,
    PhaseSquare,
    PhaseTri,
    Exp2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    PhaseAdd,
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
pub enum ScriptNode {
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

// Keep the short spelling inside opcode matches.
pub use ScriptNode as Op;

#[derive(Clone, Debug, PartialEq)]
pub struct Function {
    pub name: String,
    pub parameters: Vec<String>,
    pub ops: Vec<Op>,
    pub types: Vec<Option<Type>>,
    pub result: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    /// Complete DSP values in parameter declaration order, excluding signals.
    pub values: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Program {
    pub label: Option<String>,
    pub group: Option<String>,
    pub presets: Vec<Preset>,
    pub functions: Vec<Function>,
    pub bindings: Vec<Binding>,
    pub ops: Vec<Op>,
    /// Result type per instruction. Effects have no result.
    pub types: Vec<Option<Type>>,
}

/// Compare compiled programs by public interface and instructions. The IR
/// already addresses locals, functions and arguments by ordinal.
pub fn node_identity(source: &str) -> Result<Program, String> {
    node_identity_project("", source)
}

pub fn node_identity_project(project: &str, source: &str) -> Result<Program, String> {
    Ok(compile_project(project, source)
        .map_err(|e| e.to_string())?
        .into_node_identity())
}

impl Program {
    pub fn into_node_identity(self) -> Self {
        let mut program = self;
        program.label = None;
        program.group = None;
        program.presets.clear();
        for binding in &mut program.bindings {
            binding.port_label = None;
            if matches!(binding.kind, Kind::Local | Kind::Counter)
                && binding.project_offset().is_none()
            {
                binding.name.clear();
            }
        }
        for function in &mut program.functions {
            function.name.clear();
            function.parameters.iter_mut().for_each(String::clear);
        }
        program
    }
}

// SPEC.md §76.4 – Publicerad nodgrupp
#[test]
fn group_is_optional_presentation_and_survives_rename() {
    let code = "float group; out y; group = 2; y = group;";
    for fields in [
        r#"group " Generator "; label "Tone";"#,
        r#"label "Tone"; group " Generator ";"#,
        r#"group " Generator ";"#,
    ] {
        let renamed = with_label(&format!("{fields} {code}"), "New").unwrap();
        let p = compile(&renamed).unwrap();
        assert_eq!(p.group.as_deref(), Some("Generator"));
        assert_eq!(p.label.as_deref(), Some("New"));
        assert_eq!(p.into_node_identity(), node_identity(code).unwrap());
    }
    assert!(compile(r#"group " "; "#).is_err());
    assert!(compile(r#"group "A"; label "Tone"; group "B";"#).is_err());
}

/// Change only the quoted token, leaving comments and control labels intact.
pub fn with_label(source: &str, name: &str) -> Result<String, String> {
    with_label_project("", source, name)
}

pub fn with_label_project(project: &str, source: &str, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['"', '\r', '\n']) {
        return Err("Expected a non-empty name without quotes or line breaks".into());
    }
    let (_, range) = parser::parse_project(project, source).map_err(|e| e.to_string())?;
    if let Some(range) = range {
        let mut updated = source.to_owned();
        updated.replace_range(range, &format!("\"{name}\""));
        Ok(updated)
    } else {
        Ok(format!("label \"{name}\";\n{source}"))
    }
}
