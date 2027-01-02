//! Structured NASM. Passes can replace nodes in a block, but cannot move
//! block boundaries, assign weaker policies or edit the original program.
mod boolean;
mod canonical;
mod choices;
mod clamp;
mod comparisons;
pub(crate) use comparisons::Comparison;
mod fields;
mod globals;
mod integer;
mod join;
mod live_integer;
mod live_x87;
mod loop_temps;
pub(crate) use loop_temps::Temps;
mod math;
mod normalized;
mod physical;
mod registers;
mod slots;
mod tail;
#[cfg(test)]
mod tests;
mod x87;

use std::fmt::{self, Write};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Policy {
    Frozen,
    SizeOnly,
    Full,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Operand {
    Register(String),
    Immediate(i64),
    Reference(String),
    Memory(String),
    Expression(String),
}

impl From<&str> for Operand {
    fn from(value: &str) -> Self {
        value.to_owned().into()
    }
}

impl From<String> for Operand {
    fn from(value: String) -> Self {
        match value.as_str() {
            "eax" | "ebx" | "ecx" | "edx" | "edi" | "esi" | "ebp" | "esp" | "ax" | "bx" | "cx"
            | "dx" | "si" | "di" | "bp" | "sp" | "al" | "bl" | "cl" | "dl" | "ah" | "bh" | "ch"
            | "dh" | "st0" | "st1" | "st2" | "st3" | "st4" | "st5" | "st6" | "st7" => {
                Self::Register(value)
            }
            s if s.contains('[') => Self::Memory(value),
            s if let Ok(n) = s.parse::<i64>()
                && n.to_string() == s =>
            {
                Self::Immediate(n)
            }
            s if s.starts_with(['.', '_']) || s.starts_with(|c: char| c.is_ascii_alphabetic()) => {
                if s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._".contains(c))
                {
                    Self::Reference(value)
                } else {
                    Self::Expression(value)
                }
            }
            _ => Self::Expression(value),
        }
    }
}

impl fmt::Display for Operand {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Immediate(n) => write!(out, "{n}"),
            Self::Register(s) | Self::Memory(s) | Self::Reference(s) | Self::Expression(s) => {
                out.write_str(s)
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum AsmNode {
    /// Optional COFF cut selected by the generator at an independent data
    /// table. This node cannot be added or moved by an optimization pass.
    DataBoundary(u8),
    Section(String),
    Label(String),
    Instruction {
        mnemonic: String,
        operands: Vec<Operand>,
    },
    Bytes(Vec<u8>),
    Data {
        directive: String,
        values: Vec<Operand>,
    },
    Directive(String),
    Comment(String),
    Blank,
    /// Opaque pre-existing NASM, emitted verbatim. Never an optimization target.
    Template(String),
}

impl AsmNode {
    pub fn inst(mnemonic: impl Into<String>, operands: impl IntoIterator<Item = Operand>) -> Self {
        Self::Instruction {
            mnemonic: mnemonic.into(),
            operands: operands.into_iter().collect(),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AsmBlock {
    policy: Policy,
    nodes: Vec<AsmNode>,
}

impl AsmBlock {
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            nodes: Vec::new(),
        }
    }
    pub fn nodes(&self) -> &[AsmNode] {
        &self.nodes
    }
    pub fn policy(&self) -> Policy {
        self.policy
    }
    pub fn push(&mut self, node: AsmNode) {
        self.nodes.push(node);
    }
    pub fn extend(&mut self, nodes: impl IntoIterator<Item = AsmNode>) {
        self.nodes.extend(nodes);
    }
    pub fn label(&mut self, label: impl Into<String>) {
        self.push(AsmNode::Label(label.into()));
    }
    pub fn inst(
        &mut self,
        mnemonic: impl Into<String>,
        operands: impl IntoIterator<Item = Operand>,
    ) {
        self.push(AsmNode::inst(mnemonic, operands));
    }
    pub fn db(&mut self, byte: u8) {
        self.push(AsmNode::Bytes(vec![byte]));
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct AsmProgram {
    blocks: Vec<AsmBlock>,
}

pub trait AsmVisitor {
    fn visit(&mut self, node: &AsmNode);
    fn visit_block(&mut self, block: &AsmBlock) {
        for node in block.nodes() {
            self.visit(node);
        }
    }
}

pub trait AsmPass {
    fn transform(&mut self, policy: Policy, nodes: &mut Vec<AsmNode>);
}

impl AsmProgram {
    pub fn blocks(&self) -> &[AsmBlock] {
        &self.blocks
    }
    pub fn push(&mut self, block: AsmBlock) {
        self.blocks.push(block);
    }
    pub fn extend(&mut self, blocks: impl IntoIterator<Item = AsmBlock>) {
        self.blocks.extend(blocks);
    }
    pub fn visit(&self, visitor: &mut impl AsmVisitor) {
        for block in &self.blocks {
            visitor.visit_block(block);
        }
    }
    pub(crate) fn render_data_sections(&self) -> String {
        let mut writer = AsmWriterVisitor {
            split_data: true,
            ..Default::default()
        };
        self.visit(&mut writer);
        writer.finish()
    }

    pub fn render(&self) -> String {
        let mut writer = AsmWriterVisitor::default();
        self.visit(&mut writer);
        writer.finish()
    }

    /// Commit only after checking the whole candidate. A pass cannot observe
    /// protected bodies for inlining or use them as destinations for new code.
    pub fn apply(
        &mut self,
        pass: &mut impl AsmPass,
        nasm: &std::path::Path,
    ) -> Result<bool, String> {
        self.apply_cancellable(pass, nasm, &std::sync::atomic::AtomicBool::new(false))
    }

    pub fn apply_cancellable(
        &mut self,
        pass: &mut impl AsmPass,
        nasm: &std::path::Path,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<bool, String> {
        crate::packing::check(cancel)?;
        self.apply_checked(pass, |a, b| a.verify_win32_cancellable(b, nasm, cancel))
    }

    /// Unit tests can isolate structural checks on non-assemblable fragments.
    #[cfg(test)]
    pub(crate) fn apply_for_test(&mut self, pass: &mut impl AsmPass) -> Result<bool, String> {
        self.apply_checked(pass, |_, _| Ok(()))
    }

    fn apply_checked(
        &mut self,
        pass: &mut impl AsmPass,
        verify: impl FnOnce(&Self, &Self) -> Result<(), String>,
    ) -> Result<bool, String> {
        let mut candidate = self.clone();
        for block in &mut candidate.blocks {
            if block.policy != Policy::Frozen {
                pass.transform(block.policy, &mut block.nodes);
            }
        }
        if self == &candidate {
            return Ok(false);
        }
        self.validate(&candidate)?;
        verify(self, &candidate)?;
        *self = candidate;
        Ok(true)
    }

    fn validate(&self, after: &Self) -> Result<(), String> {
        if self.blocks.len() != after.blocks.len() {
            return Err("ASM block count changed".into());
        }
        for (original, trial) in self.blocks.iter().zip(&after.blocks) {
            if original == trial {
                continue;
            }
            if original.policy != trial.policy || original.policy == Policy::Frozen {
                return Err("Protected ASM block changed".into());
            }
            if original.policy == Policy::Full
                && terminal_return(original) != terminal_return(trial)
            {
                return Err("ASM return contract changed".into());
            }
            if anchors(original) != anchors(trial) {
                return Err("ASM labels, references or directives changed".into());
            }
            if original.policy == Policy::SizeOnly && data_size(trial)? >= data_size(original)? {
                return Err("Patch data did not shrink".into());
            }
        }
        Ok(())
    }
}

fn terminal_return(block: &AsmBlock) -> Option<&AsmNode> {
    block.nodes.iter().rev()
        .find(|n| !matches!(n, AsmNode::Blank | AsmNode::Comment(_)))
        .filter(|n| matches!(n, AsmNode::Instruction { mnemonic, .. } if mnemonic.eq_ignore_ascii_case("ret")))
}

// Keep binding sites and opaque nodes intact. Full blocks can change their own
// instructions. Patch data must retain its ordered symbolic references as well.
fn anchors(block: &AsmBlock) -> Vec<&AsmNode> {
    let labels: std::collections::BTreeSet<_> = block
        .nodes
        .iter()
        .filter_map(|n| {
            if let AsmNode::Label(name) = n {
                Some(name)
            } else {
                None
            }
        })
        .collect();
    block
        .nodes
        .iter()
        .filter(|node| match node {
            AsmNode::Instruction { mnemonic, operands } => {
                block.policy != Policy::Full || ((mnemonic.starts_with(['j', 'J'])
                    || mnemonic.eq_ignore_ascii_case("call") || mnemonic.to_ascii_lowercase().starts_with("loop"))
                    && !matches!(operands.as_slice(), [Operand::Reference(target)] if labels.contains(target)))
            }
            AsmNode::Data { values, .. } => {
                block.policy == Policy::SizeOnly
                    && values.iter().any(|v| !matches!(v, Operand::Immediate(_)))
            }
            AsmNode::Bytes(_) | AsmNode::Blank | AsmNode::Comment(_) => false,
            _ => true,
        })
        .collect()
}

pub(super) fn data_size(block: &AsmBlock) -> Result<usize, String> {
    let mut total = 0;
    for node in &block.nodes {
        total += match node {
            AsmNode::Bytes(bytes) => bytes.len(),
            AsmNode::Data { directive, values } => {
                values.len()
                    * match directive.as_str() {
                        "db" => 1,
                        "dw" => 2,
                        "dd" => 4,
                        "dq" => 8,
                        _ => return Err("Unmeasurable patch directive".into()),
                    }
            }
            AsmNode::Label(_) | AsmNode::Blank | AsmNode::Comment(_) => 0,
            _ => return Err("Non-data node in patch block".into()),
        };
    }
    Ok(total)
}

#[derive(Default)]
pub struct AsmWriterVisitor {
    split_data: bool,
    output: String,
}

impl AsmWriterVisitor {
    pub fn finish(self) -> String {
        self.output
    }

    fn line(&mut self, mnemonic: &str, values: &[Operand]) {
        write!(self.output, "    {mnemonic}").unwrap();
        for (i, operand) in values.iter().enumerate() {
            write!(self.output, "{}{operand}", if i == 0 { " " } else { ", " }).unwrap();
        }
        self.output.push('\n');
    }
}

impl AsmVisitor for AsmWriterVisitor {
    fn visit(&mut self, node: &AsmNode) {
        use AsmNode::*;
        match node {
            DataBoundary(id) => {
                if self.split_data {
                    writeln!(self.output, "section .sd{id} data align=1").unwrap();
                }
            }
            Section(name) => writeln!(self.output, "section {name}").unwrap(),
            Label(name) => writeln!(self.output, "{name}:").unwrap(),
            Instruction { mnemonic, operands } => self.line(mnemonic, operands),
            Bytes(bytes) => {
                if !bytes.is_empty() {
                    self.output.push_str("    db ");
                    for (i, b) in bytes.iter().enumerate() {
                        if i != 0 {
                            self.output.push_str(", ");
                        }
                        write!(self.output, "0x{b:02x}").unwrap();
                    }
                    self.output.push('\n');
                }
            }
            Data { directive, values } => self.line(directive, values),
            Directive(text) => writeln!(self.output, "{text}").unwrap(),
            Comment(text) => writeln!(self.output, "; {text}").unwrap(),
            Blank => self.output.push('\n'),
            Template(text) => self.output.push_str(text),
        }
    }
}
