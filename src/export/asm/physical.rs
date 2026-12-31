//! Check the assembled COFF, including implicit NASM branch relaxation.
//! Temporary ..@ labels have no bytes and leave NASM local scope unchanged.
//! They never appear in the published source or in the linked object.
use super::{AsmNode, AsmProgram, AsmVisitor, AsmWriterVisitor, Operand, Policy};
use crate::packing::{
    check as check_cancel,
    tools::{TOOL_TIMEOUT, run},
};
use std::{collections::BTreeMap, fs, path::Path, process::Command, sync::atomic::AtomicBool};

const MARKER: &str = "..@synthen_check_";

#[derive(Clone, Copy)]
enum Probe {
    Editable(Policy),
    Branch,
    Entry,
}

impl AsmProgram {
    /// Compare all fixed spans, even across intervening editable blocks. The
    /// only permitted differences inside a frozen span are the displacements
    /// of explicitly referenced branches with identical opcodes and widths.
    pub fn verify_win32(&self, candidate: &Self, nasm: &Path) -> Result<(), String> {
        self.verify_win32_cancellable(candidate, nasm, &AtomicBool::new(false))
    }

    pub fn verify_win32_cancellable(
        &self,
        candidate: &Self,
        nasm: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        check_cancel(cancel)?;
        self.validate(candidate)?;
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut probes = vec![];
        let mut assemble = |program: &Self| {
            check_cancel(cancel)?;
            probes.clear();
            let mut writer = AsmWriterVisitor::default();
            let mut in_macro = false;
            for ((before, after), block) in self
                .blocks
                .iter()
                .zip(&candidate.blocks)
                .zip(&program.blocks)
            {
                if before != after {
                    let id = probes.len();
                    probes.push(Probe::Editable(block.policy));
                    marker(&mut writer, id * 2);
                    writer.visit_block(block);
                    marker(&mut writer, id * 2 + 1);
                    continue;
                }
                for node in &block.nodes {
                    if let AsmNode::Directive(directive) = node {
                        match directive.split_whitespace().next() {
                            Some("%macro" | "%imacro") => in_macro = true,
                            Some("%endmacro") => in_macro = false,
                            _ => {}
                        }
                    }
                    if in_macro {
                        // Macro expansions are checked as part of the spans in
                        // which they occur. They cannot share marker names.
                        writer.visit(node);
                        continue;
                    }
                    let probe = match node {
                        AsmNode::Instruction { mnemonic, operands }
                            if (mnemonic.starts_with('j') || mnemonic == "call")
                                && matches!(operands.as_slice(), [Operand::Reference(_)]) =>
                        {
                            Probe::Branch
                        }
                        AsmNode::Label(_) => Probe::Entry,
                        _ => {
                            writer.visit(node);
                            continue;
                        }
                    };
                    let id = probes.len();
                    probes.push(probe);
                    marker(&mut writer, id * 2);
                    writer.visit(node);
                    marker(&mut writer, id * 2 + 1);
                }
            }
            let asm = dir.path().join("check.asm");
            let obj = dir.path().join("check.obj");
            fs::write(&asm, writer.finish()).map_err(|e| e.to_string())?;
            run(
                Command::new(nasm)
                    .args(["-f", "win32", "-o"])
                    .arg(&obj)
                    .arg(&asm),
                dir.path(),
                &dir.path().join("stdout.txt"),
                cancel,
                TOOL_TIMEOUT,
            )?;
            check_cancel(cancel)?;
            fs::read(obj).map_err(|e| e.to_string())
        };
        let before = assemble(self)?;
        let after = assemble(candidate)?;
        check(&before, &after, &probes).ok_or_else(|| "Protected ASM layout changed".to_owned())?;
        check_cancel(cancel)
    }
}

fn marker(writer: &mut AsmWriterVisitor, id: usize) {
    writer.visit(&AsmNode::Label(format!("{MARKER}{id}")));
}

// Keep the bytes of each section between consecutive probes. A branch may
// change its relative target but cannot change encoding (short <-> near).
fn branch_opcode(bytes: &[u8]) -> Option<&[u8]> {
    match bytes {
        [0x70..=0x7f | 0xeb | 0xe3, _] | [0xe8 | 0xe9, _, _, _, _] => Some(&bytes[..1]),
        [0x0f, 0x80..=0x8f, _, _, _, _] => Some(&bytes[..2]),
        _ => None,
    }
}

fn check(before: &[u8], after: &[u8], probes: &[Probe]) -> Option<()> {
    let a = Coff::read(before)?;
    let b = Coff::read(after)?;
    if a.sections.len() != b.sections.len() {
        return None;
    }
    let mut offsets = vec![(0, 0); a.sections.len()];
    for (i, probe) in probes.iter().enumerate() {
        // NASM omits both labels of an inactive conditional. Editable blocks
        // must always be present and measured in both objects.
        if !matches!(probe, Probe::Editable(_))
            && [2 * i, 2 * i + 1]
                .iter()
                .all(|id| !a.markers.contains_key(id) && !b.markers.contains_key(id))
        {
            continue;
        }
        let (section, left) = a.span(i)?;
        let (other, right) = b.span(i)?;
        if section != other {
            return None;
        }
        let (x, y) = offsets.get_mut(section)?;
        let old = a.sections.get(section)?;
        let new = b.sections.get(section)?;
        // BSS occupies virtual space only. Section sizes are checked below.
        if old.identity.2 != 0 && matches!(probe, Probe::Entry) && left == right && left.is_empty()
        {
            continue;
        }
        if !old.same(*x..left.start, new, *y..right.start)? {
            return None;
        }
        let first = old.bytes.get(left.clone())?;
        let second = new.bytes.get(right.clone())?;
        match probe {
            Probe::Entry if !first.is_empty() || !second.is_empty() => return None,
            Probe::Branch if branch_opcode(first)? != branch_opcode(second)? => return None,
            Probe::Editable(Policy::SizeOnly) if second.len() >= first.len() => return None,
            Probe::Editable(Policy::Frozen) => return None,
            _ => {}
        }
        *x = left.end;
        *y = right.end;
    }
    for ((old, new), (x, y)) in a.sections.iter().zip(&b.sections).zip(offsets) {
        if old.identity != new.identity || !old.same(x..old.bytes.len(), new, y..new.bytes.len())? {
            return None;
        }
    }
    Some(())
}

type Range = std::ops::Range<usize>;
struct Section<'a> {
    identity: (&'a [u8], usize, usize),
    bytes: &'a [u8],
    relocations: BTreeMap<usize, &'a [u8]>,
}

impl Section<'_> {
    fn same(&self, left: Range, other: &Self, right: Range) -> Option<bool> {
        if self.bytes.get(left.clone())? != other.bytes.get(right.clone())? {
            return Some(false);
        }
        Some(
            self.relocations
                .range(left.clone())
                .map(|(i, r)| (i - left.start, r))
                .eq(other
                    .relocations
                    .range(right.clone())
                    .map(|(i, r)| (i - right.start, r))),
        )
    }
}

/// Read only the fields needed from the NASM i386 COFF object. No comparison
/// of source text or disassembly is involved.
struct Coff<'a> {
    sections: Vec<Section<'a>>,
    markers: BTreeMap<usize, (usize, usize)>,
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl<'a> Coff<'a> {
    fn read(data: &'a [u8]) -> Option<Self> {
        if u16_at(data, 0)? != 0x14c || u16_at(data, 16)? != 0 {
            return None;
        }
        let mut sections = Vec::new();
        for i in 0..u16_at(data, 2)? {
            let start = 20 + i * 40;
            let header = data.get(start..start + 40)?;
            let len = u32_at(header, 16)?;
            let pos = u32_at(header, 20)?;
            let rel = u32_at(header, 24)?;
            let mut relocations = BTreeMap::new();
            for i in 0..u16_at(header, 32)? {
                let at = rel + i * 10;
                relocations.insert(u32_at(data, at)?, data.get(at + 4..at + 10)?);
            }
            sections.push(Section {
                identity: (
                    &header[..8],
                    u32_at(header, 36)?,
                    if pos == 0 { len } else { 0 },
                ),
                bytes: if pos == 0 {
                    &[]
                } else {
                    data.get(pos..pos + len)?
                },
                relocations,
            });
        }
        let symbols = u32_at(data, 8)?;
        let count = u32_at(data, 12)?;
        let strings = data.get(symbols + 18 * count..)?;
        let mut markers = BTreeMap::new();
        let mut i = 0;
        while i < count {
            let at = symbols + 18 * i;
            let sym = data.get(at..at + 18)?;
            i += 1 + sym[17] as usize;
            if u32_at(sym, 0)? != 0 {
                continue;
            }
            let name = strings.get(u32_at(sym, 4)?..)?.split(|&b| b == 0).next()?;
            if let Some(tail) = name.strip_prefix(MARKER.as_bytes()) {
                let id = std::str::from_utf8(tail).ok()?.parse().ok()?;
                let section = u16_at(sym, 12)?.checked_sub(1)?;
                if markers.insert(id, (section, u32_at(sym, 8)?)).is_some() {
                    return None;
                }
            }
        }
        Some(Self { sections, markers })
    }

    fn span(&self, id: usize) -> Option<(usize, Range)> {
        let &(section, from) = self.markers.get(&(2 * id))?;
        let &(end, to) = self.markers.get(&(2 * id + 1))?;
        (section == end && from <= to).then_some((section, from..to))
    }
}
