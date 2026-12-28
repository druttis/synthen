//! Pack straight x87 runs as short programs. Entry and exit retain the
//! caller's live x87 stack. Only EAX and ECX are borrowed (and saved).
//! The decoder uses flag-neutral instructions, with ECX pointing into the
//! current call site. RET targets a short jump, also valid with shadow stacks.
use super::instruction;
use crate::export::OpcodeOrder;
use std::{collections::BTreeMap, fmt::Write};

const END: usize = 0;
const MAX_OPS: usize = u8::MAX as usize;
const MAX_BYTES: usize = 126; // short jump also skips the terminating opcode
const CALL: usize = 5 + 2 + 1;
const DECODER: usize = 32; // dispatch, saved registers, return and end entry

#[derive(Clone, Copy)]
enum Operand<'a> {
    None,
    Byte(u8),
    Literal(&'a str),
    Wide(&'a str),
    Float(u32),
}

impl Operand<'_> {
    fn size(self) -> usize {
        match self {
            Self::None => 0,
            Self::Byte(_) | Self::Literal(_) => 1,
            Self::Wide(_) | Self::Float(_) => 4,
        }
    }
}

struct Op<'a> {
    code: String,
    arg: Operand<'a>,
    native: usize,
    needed: i8,
    delta: i8,
}

fn parse<'a>(line: &'a str, indexed: bool, fixed: bool) -> Option<Op<'a>> {
    let text = line.trim();
    // PICK n needs the selected register and one free register. EXCH n
    // also needs ST(n), but its stack depth is unchanged. Keep operands
    // intrinsic to their handlers so different indices never alias.
    if let Some((mnemonic, index)) = text.split_once(" st")
        && matches!(mnemonic, "fld" | "fxch")
    {
        let [n @ b'0'..=b'7'] = index.as_bytes() else {
            return None;
        };
        return Some(Op {
            code: text.to_owned(),
            arg: Operand::None,
            native: 2,
            needed: (n - b'0' + 1) as i8,
            delta: i8::from(mnemonic == "fld"),
        });
    }
    // Extend the straight-line whitelist with signed local offsets and
    // read-only parameters. No indirect index, branch or ESP-based operand.
    let normalized = text.replace("[edx-", "[edx+").replace("[esi+", "[edi+");
    let ins = instruction(&normalized)?;
    let (needed, delta) = match text {
        "fld1" | "fldz" => (0, 1),
        "fstp st1" | "faddp st1, st0" | "fsubp st1, st0" | "fmulp st1, st0" | "fdivp st1, st0" => {
            (2, -1)
        }
        _ => match text.split_whitespace().next()? {
            "fld" | "fild" => (0, 1),
            "fstp" | "fistp" => (1, -1),
            _ => (1, 0),
        },
    };
    let mut op = Op {
        code: text.to_owned(),
        arg: Operand::None,
        native: 2,
        needed,
        delta,
    };
    if ins.address.is_none() {
        return (!text.contains("project_data")).then_some(op);
    }
    let (prefix, mem) = text.strip_suffix(']')?.split_once('[')?;
    let (base, offset) = mem.split_at(3);
    let address = if base == "ebx" {
        let label = offset.strip_prefix('+')?.strip_suffix("-vm_tmp")?;
        op.native = 3;
        if indexed {
            op.arg = Operand::Literal(label);
            "ebx+eax*4-128".to_owned()
        } else {
            op.arg = Operand::Wide(label);
            "eax".to_owned()
        }
    } else {
        if base == "esi" && !matches!(text.split_whitespace().next()?, "fld" | "fild") {
            return None;
        }
        let offset = offset.parse::<i32>().ok()?;
        op.native = match offset {
            0 => 2,
            -128..=127 => 3,
            _ => 6,
        };
        let scale = if base == "esi" { 1 } else { 4 };
        if offset % scale != 0 {
            return None;
        }
        if fixed {
            return Some(op);
        }
        // EDX points into the active instance. Include its negative local
        // slots in the same handler as positive ones, with a disp8 bias.
        let bias = if base == "edx" { 32 } else { 0 };
        if let Ok(index) = u8::try_from(offset / scale + bias) {
            op.arg = Operand::Byte(index);
            format!("{base}+eax*{scale}-{}", bias * scale)
        } else {
            op.arg = Operand::Wide(&mem[3..]);
            format!("{base}+eax")
        }
    };
    op.code = format!("{prefix}[{address}]");
    Some(op)
}

// These programs live at call sites in .text, outside patches_data.
// Their signed bytes are converted directly, never used as mirror offsets.
// MOVSX, PUSH and POP preserve the flags of the surrounding native code.
const NCONST: &str =
    "movsx eax, al\n    push eax\n    fild dword [esp]\n    pop eax\n    fmul dword [.scale]";
const CONST: &str = "fld dword [ecx-4]";

fn inline_float(op: &mut Op<'_>, literals: &BTreeMap<&str, u32>) {
    let (Operand::Literal(label) | Operand::Wide(label)) = op.arg else {
        return;
    };
    if !op.code.starts_with("fld dword ") {
        return;
    }
    let Some(&bits) = literals.get(label) else {
        return;
    };
    let (code, arg) = match bits {
        0 => ("fldz", Operand::None),
        0x3f80_0000 => ("fld1", Operand::None),
        _ => match crate::stack::normalized(bits) {
            Some(byte) => (NCONST, Operand::Byte(byte)),
            None => (CONST, Operand::Float(bits)),
        },
    };
    op.code = code.into();
    op.arg = arg;
}

struct Block<'a> {
    start: usize,
    end: usize,
    ops: Vec<Op<'a>>,
    saving: usize,
}

// Each block admits input depth d in [low, high] and exits with d+depth.
// The original operations execute unchanged, so any valid input remains
// valid even when a run starts or ends with values on the x87 stack.
fn blocks<'a>(
    lines: &[&'a str],
    indexed: bool,
    implicit: bool,
    literals: &BTreeMap<&str, u32>,
) -> Vec<Block<'a>> {
    let mut uses = BTreeMap::new();
    if implicit {
        for line in lines {
            *uses.entry(line.trim()).or_insert(0usize) += 1;
        }
    }
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let start = i;
        let mut ops = Vec::new();
        let (mut depth, mut low, mut high) = (0, 0, 8);
        let (mut bytes, mut native) = (0, 0);
        while let Some(line) = lines.get(i) {
            // A fixed slot saves one byte per use, and costs a handler and
            // table entry. Allow for sites that remain native after pruning.
            let fixed = implicit && uses[line.trim()] >= 24;
            let Some(mut op) = parse(line, indexed, fixed) else {
                break;
            };
            inline_float(&mut op, literals);
            if bytes + 1 + op.arg.size() > MAX_BYTES {
                break;
            }
            // A common f32 round trip is one handler, still performing both
            // memory operations, including the write to shared scratch.
            let round = op.code == "fstp dword [ebx]"
                && lines
                    .get(i + 1)
                    .is_some_and(|s| s.trim() == "fld dword [ebx]");
            if round {
                op.code.push_str("\n    fld dword [ebx]");
                op.delta = 0;
                op.native += 2;
            }
            low = low.max(op.needed - depth);
            depth += op.delta;
            high = high.min(8 - depth);
            native += op.native;
            bytes += 1 + op.arg.size();
            ops.push(op);
            i += 1 + usize::from(round);
            if low > high {
                break;
            }
        }
        if i == start {
            i += 1;
        } else if low <= high && native > bytes + CALL {
            blocks.push(Block {
                start,
                end: i,
                ops,
                saving: native - bytes - CALL,
            });
        }
    }
    blocks
}

// Account for one table word and one handler per distinct opcode. Prune
// blocks whose share of these costs exceeds their saving. A second pass
// accounts for handlers which are shared by fewer sites after pruning.
fn select(blocks: &mut Vec<Block<'_>>) -> bool {
    for _ in 0..2 {
        let mut freq = BTreeMap::new();
        for op in blocks.iter().flat_map(|b| &b.ops) {
            *freq.entry(op.code.clone()).or_insert(0usize) += 1;
        }
        blocks.retain(|b| {
            let cost: usize = b
                .ops
                .iter()
                .map(|op| {
                    let routine = if op.arg.size() == 0 { 10 } else { 17 };
                    (routine * 256) / freq[&op.code]
                })
                .sum();
            b.saving * 256 > cost
        });
    }
    let mut overhead = BTreeMap::new();
    let mut saving = 0;
    for block in blocks {
        saving += block.saving;
        for op in &block.ops {
            overhead.insert(&op.code, if op.arg.size() == 0 { 10 } else { 17 });
        }
    }
    overhead.len() <= MAX_OPS && saving > DECODER + overhead.values().sum::<usize>()
}

// Keep the previous descending layout as the first trial. The order of
// the underlying BTreeMap is the stable logical order before numbering.
pub(in crate::export) fn variants(
    body: &str,
    indexed: bool,
    implicit: bool,
) -> Option<[String; 3]> {
    layouts(body, indexed, implicit, &BTreeMap::new())
}

pub(in crate::export) fn immediate(body: &str, indexed: bool, source: &str) -> Option<[String; 3]> {
    let literals = source
        .lines()
        .filter_map(|line| {
            let (label, hex) = line.split_once(": dd 0x")?;
            if !label.starts_with("literal_") {
                return None;
            }
            Some((label, u32::from_str_radix(hex, 16).ok()?))
        })
        .collect::<BTreeMap<_, _>>();
    if literals.is_empty() {
        return None;
    }
    layouts(body, indexed, true, &literals)
}

// Keep any pool word also read by remaining native instructions, integer
// operations or indexed bytecode. NASM resolves the surviving displacements.
pub(in crate::export) fn prune_literals(source: &str) -> String {
    let used: std::collections::BTreeSet<_> = source
        .lines()
        .filter(|line| !line.starts_with("literal_"))
        .flat_map(|line| line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_'))
        .filter(|name| name.starts_with("literal_"))
        .collect();
    source
        .split_inclusive('\n')
        .filter(|line| {
            !line
                .split_once(": dd 0x")
                .is_some_and(|(label, _)| label.starts_with("literal_") && !used.contains(label))
        })
        .collect()
}

fn layouts(
    body: &str,
    indexed: bool,
    implicit: bool,
    literals: &BTreeMap<&str, u32>,
) -> Option<[String; 3]> {
    let (code, tail) = body.split_at(body.find("\nstream_0:").unwrap_or(body.len()));
    let lines: Vec<_> = code.lines().collect();
    let mut programs = blocks(&lines, indexed, implicit, literals);
    if !select(&mut programs) {
        return None;
    }
    let mut handlers = BTreeMap::new();
    for op in programs.iter().flat_map(|b| &b.ops) {
        let count = handlers
            .entry(op.code.as_str())
            .or_insert((0usize, op.arg.size()));
        count.0 += 1;
    }
    if !literals.is_empty() && !handlers.contains_key(NCONST) && !handlers.contains_key(CONST) {
        return None;
    }
    // Only stored operations in the selected runs participate. END stays
    // reserved at zero and the enclosing node stream has its own table.
    Some(
        [
            OpcodeOrder::Descending,
            OpcodeOrder::Original,
            OpcodeOrder::Ascending,
        ]
        .map(|layout| {
            let mut order: Vec<_> = handlers.iter().map(|(&key, &value)| (key, value)).collect();
            match layout {
                OpcodeOrder::Original => {}
                OpcodeOrder::Descending => {
                    order.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count))
                }
                OpcodeOrder::Ascending => order.sort_by_key(|(_, (count, _))| *count),
            }
            emit(&lines, &programs, tail, &order)
        }),
    )
}

fn emit(
    lines: &[&str],
    programs: &[Block<'_>],
    tail: &str,
    order: &[(&str, (usize, usize))],
) -> String {
    let ids: BTreeMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(i, (key, _))| (*key, i + 1))
        .collect();
    let mut out = String::new();
    let mut pos = 0;
    for block in programs {
        for line in &lines[pos..block.start] {
            writeln!(out, "{line}").unwrap();
        }
        let bytes: usize = block.ops.iter().map(|op| 1 + op.arg.size()).sum();
        writeln!(out, "    call bytecode_run\n    jmp short $+{}", bytes + 3).unwrap();
        for op in &block.ops {
            write!(out, "    db {}", ids[op.code.as_str()]).unwrap();
            match op.arg {
                Operand::None => out.push('\n'),
                Operand::Byte(n) => writeln!(out, ", {n}").unwrap(),
                Operand::Literal(l) => writeln!(out, ", ({l}-vm_tmp+128)/4").unwrap(),
                Operand::Float(bits) => writeln!(out, "\n    dd 0x{bits:08x}").unwrap(),
                Operand::Wide(v) => writeln!(out, "\n    dd {v}").unwrap(),
            }
        }
        writeln!(out, "    db {END}").unwrap();
        pos = block.end;
    }
    for line in &lines[pos..] {
        writeln!(out, "{line}").unwrap();
    }
    out.push_str(tail);
    out.push_str("\nbytecode_run:\n    push eax\n    push ecx\n    mov ecx, [esp+8]\n    lea ecx, [ecx+2]\n.next:\n    movzx eax, byte [ecx]\n    lea ecx, [ecx+1]\n    jmp [.table+eax*4]\n.end:\n    pop ecx\n    pop eax\n    ret\n.table:\n    dd .end\n");
    for id in 1..=order.len() {
        writeln!(out, "    dd .op{id}").unwrap();
    }
    if ids.contains_key(NCONST) {
        out.push_str(".scale: dd 0.0078125\n");
    }
    for (i, (code, (_, size))) in order.iter().enumerate() {
        writeln!(out, ".op{}:", i + 1).unwrap();
        match size {
            1 => out.push_str("    movzx eax, byte [ecx]\n    lea ecx, [ecx+1]\n"),
            4 if *code == CONST => out.push_str("    lea ecx, [ecx+4]\n"),
            4 => out.push_str("    mov eax, [ecx]\n    lea ecx, [ecx+4]\n"),
            _ => {}
        }
        writeln!(out, "    {code}\n    jmp .next").unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transform(body: &str, indexed: bool, implicit: bool) -> Option<String> {
        variants(body, indexed, implicit).map(|[first, ..]| first)
    }

    // SPEC.md §35.7 – Exportlokala opkoder och packning, §19.3 – Verifiering
    #[test]
    fn each_final_program_numbers_handlers_and_sites_together() {
        let run =
            "    fld dword [edi+0]\n    fabs\n    fchs\n    fchs\n    fstp dword [edi+1020]\n"
                .repeat(180);
        let layouts = variants(&run, true, false).unwrap();
        assert_eq!(layouts, variants(&run, true, false).unwrap());
        // Original IDs by handler name: fabs, fchs, fld, fstp. Only fchs
        // occurs twice. The operand bytes 0 and 255 are never opcodes.
        for (asm, ids) in layouts
            .iter()
            .zip([[2, 1, 3, 4], [1, 2, 3, 4], [1, 4, 2, 3]])
        {
            let (sites, decoder) = asm.split_once("\nbytecode_run:").unwrap();
            let [abs, neg, load, store] = ids;
            let unit = format!(
                "    db {load}, 0\n    db {abs}\n    db {neg}\n    db {neg}\n    db {store}, 255\n"
            );
            assert_eq!(sites.matches(&unit).count(), 180);
            assert_eq!(decoder.matches("    dd .op").count(), 4);
            for (id, ins) in ids.into_iter().zip([
                "fabs",
                "fchs",
                "fld dword [edi+eax*4-0]",
                "fstp dword [edi+eax*4-0]",
            ]) {
                let handler = decoder
                    .split_once(&format!("\n.op{id}:\n"))
                    .unwrap()
                    .1
                    .split_once("    jmp .next")
                    .unwrap()
                    .0;
                assert!(handler.ends_with(&format!("    {ins}\n")));
            }
        }
        let other = run.replace("    fchs\n    fchs", "    fabs\n    fchs");
        let [descending, ..] = variants(&other, true, false).unwrap();
        assert!(descending.contains(".op1:\n    fabs\n"));
    }

    // SPEC.md §37.3 – Opkodordning, packning och verifiering
    #[test]
    fn inline_constant_programs_preserve_bits_and_dispatch_boundaries() {
        let literals =
            "literal_0: dd 0xbe800000\nliteral_1: dd 0x80000000\nliteral_2: dd 0x3b800000\n";
        // One of each short operator, two full literals (negative zero and
        // halfway between steps) and a repeated signed byte at a new offset.
        let mut unit = String::new();
        for operand in [
            "fldz",
            "fld1",
            "fld dword [ebx+literal_0-vm_tmp]",
            "fld dword [ebx+literal_1-vm_tmp]",
            "fld dword [ebx+literal_2-vm_tmp]",
            "fld dword [ebx+literal_0-vm_tmp]",
        ] {
            writeln!(unit, "    {operand}\n    fstp dword [edi+1020]").unwrap();
        }
        // Each call stores 22 bytes, an END and a two-byte short jump.
        let body = format!("{unit}    jmp vm_next\n").repeat(48);
        for indexed in [true, false] {
            for asm in immediate(&body, indexed, literals).unwrap() {
                let (sites, decoder) = asm.split_once("\nbytecode_run:\n").unwrap();
                assert_eq!(decoder.matches("    dd .op").count(), 5);
                let id = |ins: &str| {
                    (1..=5)
                        .find(|n| {
                            let handler = decoder
                                .split_once(&format!("\n.op{n}:\n"))
                                .unwrap()
                                .1
                                .split_once("    jmp .next")
                                .unwrap()
                                .0;
                            handler.ends_with(&format!("    {ins}\n"))
                        })
                        .unwrap()
                };
                let (z, o, n, c, store) = (
                    id("fldz"),
                    id("fld1"),
                    id(NCONST),
                    id(CONST),
                    id("fstp dword [edi+1020]"),
                );
                let run = format!(
                    "    call bytecode_run
    jmp short $+25
    db {z}
    db {store}
    db {o}
    db {store}
    db {n}, 224
    db {store}
    db {c}
    dd 0x80000000
    db {store}
    db {c}
    dd 0x3b800000
    db {store}
    db {n}, 224
    db {store}
    db 0
    jmp vm_next
"
                );
                assert_eq!(sites, run.repeat(48));
                let source = format!("{literals}{asm}    fild dword [ebx+literal_2-vm_tmp]\n");
                let pruned = prune_literals(&source);
                assert!(!pruned.contains("literal_0:"));
                assert!(!pruned.contains("literal_1:"));
                assert!(pruned.contains("literal_2:"));
            }
        }
        let no_signed = body.replace("fld dword [ebx+literal_0-vm_tmp]", "fld1");
        for asm in immediate(&no_signed, true, literals).unwrap() {
            assert!(!asm.contains(".scale"));
        }
    }

    // SPEC.md §35.2 – Stackkontrakt, §35.5 – Stackbudget och minne
    #[test]
    fn pick_and_exchange_respect_the_eighth_register() {
        for (line, needed, delta) in [("fld st0", 1, 1), ("fld st6", 7, 1), ("fxch st7", 8, 0)] {
            let op = parse(line, true, false).unwrap();
            assert_eq!((op.needed, op.delta), (needed, delta));
        }
        for line in ["fld st8", "fxch st10", "fld st-1", "fld st0 extra"] {
            assert!(parse(line, true, false).is_none());
        }
        let legal = "fld st6\nfxch st7\nfstp st0\n".repeat(6);
        assert_eq!(
            blocks(
                &legal.lines().collect::<Vec<_>>(),
                true,
                false,
                &BTreeMap::new()
            )
            .len(),
            1
        );
        let overflow = legal.replace("fld st6", "fld st7");
        assert!(
            blocks(
                &overflow.lines().collect::<Vec<_>>(),
                true,
                false,
                &BTreeMap::new()
            )
            .is_empty()
        );
    }

    // SPEC.md §24.1 – Gemensam bytekodstolk
    // SPEC.md §24.7 – Automatiskt urval och verifiering
    #[test]
    fn interpreter_is_paid_once_and_uses_only_profitable_runs() {
        let a = "    fld1\n    fchs\n    fstp st0\n".repeat(7);
        let b = "    fld1\n    fchs\n    fchs\n    fstp st0\n".repeat(5);
        let pair = format!("{a}    call random_float\n{b}    jmp vm_next\n");
        assert!(transform(&pair, true, false).is_none());
        let shared = "\nstream_0:\n    fldz\n    fstp st0\n    ret\n";
        let body = format!(
            "node_0:\n{}node_1:\n    fabs\n    jmp vm_next\n{shared}",
            pair.repeat(10)
        );
        let asm = transform(&body, true, false).unwrap();
        assert_eq!(transform(&body, true, false).unwrap(), asm);
        assert_eq!(asm.matches("bytecode_run:").count(), 1);
        assert_eq!(asm.matches("call bytecode_run").count(), 20);
        assert_eq!(asm.matches("call random_float").count(), 10);
        assert_eq!(asm.matches("dd .op").count(), 3);
        assert!(asm.contains("node_1:\n    fabs\n    jmp vm_next"));
        assert!(asm.contains(shared));
    }

    // SPEC.md §24.2 – Kompakt parameterström
    #[test]
    fn mixed_widths_keep_operand_and_terminator_boundaries() {
        for (line, byte) in [
            ("fld dword [edi+0]", 0),
            ("fstp dword [edi+1020]", 255),
            ("fld dword [edx-128]", 0),
            ("fld dword [edx+892]", 255),
            ("fld dword [esi+255]", 255),
        ] {
            assert!(matches!(parse(line,true,false).unwrap().arg, Operand::Byte(n) if n==byte));
        }
        for line in [
            "fld dword [edi+1024]",
            "fld dword [esi+256]",
            "fld dword [edx-132]",
        ] {
            assert!(matches!(
                parse(line, true, false).unwrap().arg,
                Operand::Wide(_)
            ));
        }
        let literal = "fld dword [ebx+literal_0-vm_tmp]";
        assert!(matches!(
            parse(literal, true, false).unwrap().arg,
            Operand::Literal("literal_0")
        ));
        assert!(matches!(
            parse(literal, false, false).unwrap().arg,
            Operand::Wide("literal_0")
        ));
        let run =
            "    fld dword [edi+1020]\n    fchs\n    fabs\n    fstp dword [edi+1024]\n".repeat(160);
        let asm = transform(&run, true, false).unwrap();
        let mut remaining = 0;
        for line in asm
            .lines()
            .map(str::trim)
            .take_while(|s| *s != "bytecode_run:")
        {
            if let Some(size) = line.strip_prefix("jmp short $+") {
                assert_eq!(remaining, 0);
                remaining = size.parse::<usize>().unwrap() - 2;
                assert!(remaining <= 127);
            } else if let Some(bytes) = line.strip_prefix("db ") {
                remaining -= bytes.split(',').count();
                if bytes == "0" {
                    assert_eq!(remaining, 0);
                }
            } else if line.starts_with("dd ") {
                remaining -= 4;
            }
        }
        assert_eq!(remaining, 0);
        assert_eq!(asm.matches("dd +1024").count(), 160);
    }

    // SPEC.md §24.3 – Implicit adressering av nodminne
    #[test]
    fn fixed_offsets_are_relative_to_the_current_instance() {
        for round in ["", "    fstp dword [ebx]\n    fld dword [ebx]\n"] {
            let run = format!("    fld dword [edx-4]\n    fld dword [edi+4]\n    fmulp st1, st0\n{round}    fstp dword [edx+0]\n").repeat(96);
            let fixed = transform(&run, true, true).unwrap();
            let regular = transform(&run, true, false).unwrap();
            let handlers = fixed.split_once("bytecode_run:").unwrap().1;
            assert!(handlers.contains("fld dword [edx-4]"));
            assert!(handlers.contains("fld dword [edi+4]"));
            assert!(handlers.contains("fstp dword [edx+0]"));
            assert_ne!(fixed, regular);
        }
    }

    // SPEC.md §24.1 – Gemensam bytekodstolk
    #[test]
    fn unknown_addresses_and_impossible_stack_effects_stay_native() {
        for line in [
            "fstp dword [esi+4]",
            "fld dword [edi+3]",
            "fld dword [edi+eax]",
            "fld dword [esp+4]",
            "jne .at42",
            ".at42:",
        ] {
            assert!(parse(line, true, false).is_none());
        }
        let overflow = format!("{}{}", "fld1\n".repeat(9), "fstp st0\n".repeat(9));
        assert!(
            blocks(
                &overflow.lines().collect::<Vec<_>>(),
                true,
                false,
                &BTreeMap::new()
            )
            .is_empty()
        );
    }
}
