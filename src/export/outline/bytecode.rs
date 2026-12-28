//! Pack straight x87 runs as short programs. Entry and exit retain the
//! caller's live x87 stack. Only EAX and ECX are borrowed (and saved).
//! The decoder uses flag-neutral instructions, with ECX pointing into the
//! current call site. RET targets a short jump, also valid with shadow stacks.
use super::instruction;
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
}

impl Operand<'_> {
    fn size(self) -> usize {
        match self {
            Self::None => 0,
            Self::Byte(_) | Self::Literal(_) => 1,
            Self::Wide(_) => 4,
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
    // Extend the straight-line whitelist with signed local offsets and
    // read-only parameters. No indirect index, branch or ESP-based operand.
    let normalized = text.replace("[edx-", "[edx+").replace("[esi+", "[edi+");
    let ins = instruction(&normalized)?;
    let (needed, delta) = match text {
        "fld1" | "fldz" => (0, 1),
        "fld st0" => (1, 1),
        "fxch st1" => (2, 0),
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

struct Block<'a> {
    start: usize,
    end: usize,
    ops: Vec<Op<'a>>,
    saving: usize,
}

// Each block admits input depth d in [low, high] and exits with d+depth.
// The original operations execute unchanged, so any valid input remains
// valid even when a run starts or ends with values on the x87 stack.
fn blocks<'a>(lines: &[&'a str], indexed: bool, implicit: bool) -> Vec<Block<'a>> {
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

pub(in crate::export) fn transform(body: &str, indexed: bool, implicit: bool) -> Option<String> {
    let (code, tail) = body.split_at(body.find("\nstream_0:").unwrap_or(body.len()));
    let lines: Vec<_> = code.lines().collect();
    let mut programs = blocks(&lines, indexed, implicit);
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
    let mut order: Vec<_> = handlers.into_iter().collect();
    order.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
    let ids: BTreeMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(i, (key, _))| (*key, i + 1))
        .collect();
    let mut out = String::new();
    let mut pos = 0;
    for block in &programs {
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
    for (i, (code, (_, size))) in order.iter().enumerate() {
        writeln!(out, ".op{}:", i + 1).unwrap();
        match size {
            1 => out.push_str("    movzx eax, byte [ecx]\n    lea ecx, [ecx+1]\n"),
            4 => out.push_str("    mov eax, [ecx]\n    lea ecx, [ecx+4]\n"),
            _ => {}
        }
        writeln!(out, "    {code}\n    jmp .next").unwrap();
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(blocks(&overflow.lines().collect::<Vec<_>>(), true, false).is_empty());
    }
}
