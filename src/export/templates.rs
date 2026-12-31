//! Expand individual NASM templates into nodes at the emitter boundary.
//! The sink never holds a rendered routine or inspects a previous instruction.
use super::asm::{AsmBlock, AsmNode, Operand};
use std::fmt;

pub(crate) trait Sink: fmt::Write {
    fn push_str(&mut self, template: &str);
}

impl Sink for String {
    fn push_str(&mut self, template: &str) {
        String::push_str(self, template);
    }
}

pub(crate) struct Builder<'a> {
    block: &'a mut AsmBlock,
    pending: String,
}

impl<'a> Builder<'a> {
    pub fn new(block: &'a mut AsmBlock) -> Self {
        Self {
            block,
            pending: String::new(),
        }
    }
}

impl fmt::Write for Builder<'_> {
    fn write_str(&mut self, mut part: &str) -> fmt::Result {
        while let Some((head, tail)) = part.split_once('\n') {
            self.pending.push_str(head);
            line(self.block, self.pending.trim_end_matches('\r'));
            self.pending.clear();
            part = tail;
        }
        self.pending.push_str(part);
        Ok(())
    }
}

impl Sink for Builder<'_> {
    fn push_str(&mut self, template: &str) {
        fmt::Write::write_str(self, template).unwrap();
    }
}

impl Drop for Builder<'_> {
    fn drop(&mut self) {
        if !self.pending.is_empty() {
            line(self.block, &self.pending);
        }
    }
}

pub(crate) fn emit(block: &mut AsmBlock, template: &str) {
    for s in template.lines() {
        line(block, s);
    }
}

fn line(block: &mut AsmBlock, s: &str) {
    let node = if s.is_empty() {
        AsmNode::Blank
    } else if let Some(label) = s
        .strip_suffix(':')
        .filter(|l| !l.contains(char::is_whitespace))
    {
        AsmNode::Label(label.into())
    } else if let Some(section) = s.strip_prefix("section ") {
        AsmNode::Section(section.into())
    } else if let Some(body) = s.strip_prefix("    ").filter(|b| {
        !b.is_empty() && !b.starts_with([' ', ';', '%']) && !b.contains([';', ':', '\t', '\'', '"'])
    }) {
        let (op, args) = body.split_once(' ').unwrap_or((body, ""));
        let operands = args
            .split(", ")
            .filter(|v| !v.is_empty())
            .map(Operand::from)
            .collect();
        match op {
            "db" | "dw" | "dd" | "dq" | "resb" | "resd" => AsmNode::Data {
                directive: op.into(),
                values: operands,
            },
            _ => AsmNode::Instruction {
                mnemonic: op.into(),
                operands,
            },
        }
    } else {
        AsmNode::Directive(s.into())
    };
    block.push(node);
}
