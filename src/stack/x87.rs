//! Generate one native routine per shape. ESI addresses the current instance's
//! operands until the final jump, including inside branches and loops.
use super::{
    math,
    nodes::{FORWARD, Inst, MEMORY, PhaseStore, SKIP},
    op::*,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Encoding {
    Byte,
    Signed,
    Normalized,
    Word32,
}

fn normalized(value: u32) -> Option<u8> {
    let raw = (f32::from_bits(value) * 128.) as i8;
    ((raw as f32 / 128.).to_bits() == value).then_some(raw as u8)
}

fn encoding(op: u8, values: &[u32]) -> Encoding {
    match op {
        CONST if values.iter().all(|&x| normalized(x).is_some()) => Encoding::Normalized,
        INTEGER if values.iter().all(|&x| i8::try_from(x as i32).is_ok()) => Encoding::Signed,
        CONST | INTEGER => Encoding::Word32,
        op if op >= MEMORY => Encoding::Word32,
        _ => Encoding::Byte,
    }
}

// Many instance slots differ by a common offset. One operand and one
// address calculation cover a whole block of private state.
fn base_column(instances: &[Vec<Inst>]) -> Option<usize> {
    let mut groups = BTreeMap::new();
    for (pc, i) in instances[0].iter().enumerate() {
        if !matches!(i.op, LOAD | STORE | NEXT) || instances.iter().any(|b| b[pc].op == FORWARD) {
            continue;
        }
        let delta: Vec<_> = instances
            .iter()
            .map(|b| b[pc].arg as i32 - i.arg as i32)
            .collect();
        if delta.iter().any(|&v| v != 0) {
            let entry = groups.entry(delta).or_insert((0, pc));
            entry.0 += 1;
        }
    }
    groups
        .into_values()
        .max()
        .filter(|&(n, _)| n >= 3)
        .map(|(_, pc)| pc)
}

// Inline repeated operations so the compressor sees identical byte strings
// instead of calls with a different relative displacement at every site.
#[derive(Default)]
pub(super) struct Pool {
    pub normalized_reads: usize,
    pub constants: BTreeMap<u32, usize>,
}

impl Pool {
    fn phase(&mut self, out: &mut String, op: u8) {
        // Keep p exact in ST0 until the waveform operation. The scratch qword
        // is private to the current operation, even with eight live registers.
        let mut literal = |out: &mut String, ins: &str, value: f32| {
            let next = self.constants.len();
            let id = self.constants.entry(value.to_bits()).or_insert(next);
            writeln!(out, "    {ins} dword [ebx+literal_{id}-vm_tmp]").unwrap();
        };
        match op {
            PHASE_ADD => {
                // Invalid FISTP yields the indefinite qword with zero low bits.
                // FIADD adds that low dword to p. Narrow again for modulo 2^32.
                literal(out, "fmul", 4294967296.0);
                out.push_str("    fistp qword [ebx]\n    fiadd dword [ebx]\n    fistp qword [ebx]\n    fild dword [ebx]\n");
            }
            PHASE_FLOAT | PHASE_SAW | PHASE_SQUARE => {
                out.push_str("    fistp dword [ebx]\n    mov eax, [ebx]\n");
                match op {
                    PHASE_FLOAT => out.push_str("    shr eax, 8\n"),
                    PHASE_SAW => out.push_str("    xor eax, 0x80000000\n"),
                    _ => out.push_str("    sar eax, 31\n    or eax, 1\n"),
                }
                out.push_str("    mov [ebx], eax\n    fild dword [ebx]\n");
                if op == PHASE_FLOAT {
                    literal(out, "fmul", 1.0 / 16777216.0);
                } else if op == PHASE_SAW {
                    literal(out, "fmul", 1.0 / 2147483648.0);
                    math::round_f32(out);
                }
            }
            PHASE_SIN => {
                // Signed phases keep the argument in [-pi, pi], so FSIN
                // never needs range reduction or an extra x87 register.
                literal(out, "fmul", std::f32::consts::TAU / 4294967296.0);
                math::round_f32(out);
                out.push_str("    fsin\n");
                math::round_f32(out);
            }
            PHASE_TRI => {
                out.push_str("    fabs\n");
                literal(out, "fmul", 1.0 / 1073741824.0);
                math::round_f32(out);
                literal(out, "fsub", 1.0);
                math::round_f32(out);
            }
            _ => unreachable!(),
        }
    }
}

fn array(out: &mut String, op: u8, int: bool, pc: usize) {
    let load = if int { "fild" } else { "fld" };
    let store = if int { "fistp" } else { "fstp" };
    if op == SET_INDEX {
        writeln!(out, "    {store} dword [ebx+4]").unwrap();
    }
    writeln!(out,"    fistp dword [ebx]\n    mov eax, [ebx]\n    cmp eax, [ecx+4]\n    jae .miss{pc}\n    add eax, [ecx]").unwrap();
    if op == INDEX {
        writeln!(
            out,
            "    {load} dword [edi+eax*4]\n    jmp .read{pc}\n.miss{pc}:\n    fldz\n.read{pc}:"
        )
        .unwrap();
    } else {
        writeln!(
            out,
            "    mov ecx, [ebx+4]\n    mov [edi+eax*4], ecx\n.miss{pc}:"
        )
        .unwrap();
    }
}

// Simplify only after grouping. Removing an operation from just one ADSR
// would otherwise turn a varying operand into an entire second routine.
// Track literal producers locally; incoming stack values are unknown.
fn neutral_ops(instances: &[Vec<Inst>], labels: &BTreeSet<usize>) -> Vec<bool> {
    let code = &instances[0];
    let mut omit = vec![false; code.len()];
    let mut stack: Vec<Option<usize>> = Vec::new();
    for (pc, i) in code.iter().enumerate() {
        if labels.contains(&pc) {
            stack.clear();
        }
        match i.op {
            CONST | INTEGER => stack.push(
                instances
                    .iter()
                    .all(|body| body[pc].arg == i.arg)
                    .then_some(pc),
            ),
            LOAD | NOTE | VELOCITY | GATE | TRIGGER | LEFT | RIGHT | RANDOM => stack.push(None),
            ADD..=MAX | LT..=NE | AND | OR | PHASE_ADD => {
                let right = stack.pop().flatten();
                let left = stack.pop().flatten();
                // Do not discard float +0: it changes the sign of -0.
                let neutral = |n: usize, rhs: bool| {
                    let literal = &code[n];
                    match (literal.op, literal.arg) {
                        (INTEGER, 0) => i.op == ADD || (rhs && i.op == SUB),
                        (INTEGER, 1) | (CONST, 0x3f800000) => i.op == MUL || (rhs && i.op == DIV),
                        _ => false,
                    }
                };
                if let Some(n) = right
                    .filter(|&n| neutral(n, true))
                    .or_else(|| left.filter(|&n| neutral(n, false)))
                {
                    omit[n] = true;
                    omit[pc] = true;
                }
                stack.push(None);
            }
            NEG..=EXP2 | AFRACT | PHASE_FLOAT..=PHASE_TRI | NOT | TO_INT | TO_FLOAT | INDEX => {
                stack.pop();
                stack.push(None);
            }
            _ => stack.clear(),
        }
    }
    omit
}

pub(super) fn emit(out: &mut String, instances: &[Vec<Inst>], pool: &mut Pool) -> Vec<Vec<u8>> {
    let code = &instances[0];
    let mut args = vec![Vec::new(); instances.len()];
    let mut columns = BTreeMap::new();
    let labels: BTreeSet<_> = code
        .iter()
        .filter(|i| matches!(i.op, JZ | JMP | NEXT))
        .map(|i| i.target)
        .collect();
    let base = base_column(instances);
    if let Some(slot) = base {
        for (body, bytes) in instances.iter().zip(&mut args) {
            bytes.push(body[slot].arg as u8);
        }
        out.push_str("    movzx edx, byte [esi]\n    lea edx, [edi+edx*4]\n");
    }
    let omit = neutral_ops(instances, &labels);
    let mut skip = false;
    for (pc, i) in code.iter().enumerate() {
        if std::mem::take(&mut skip) {
            continue;
        }
        if labels.contains(&pc) {
            writeln!(out, ".at{pc}:").unwrap();
        }
        if matches!(i.op, STORE | FORWARD) && instances.iter().any(|b| b[pc].op == FORWARD) {
            // Reserve 256 for stack forwarding. A fixed-size operand keeps
            // all later parameters addressable across branches and loops.
            if instances.iter().any(|b| b[pc].op == STORE) {
                let n = args[0].len();
                for (bytes, body) in args.iter_mut().zip(instances) {
                    let dest = if body[pc].op == FORWARD {
                        256
                    } else {
                        body[pc].arg as u16
                    };
                    bytes.extend(dest.to_le_bytes());
                }
                writeln!(out,"    movzx ecx, word [esi+{n}]\n    test ch, ch\n    jnz .pass{pc}\n    fstp dword [edi+ecx*4]\n.pass{pc}:").unwrap();
            }
            continue;
        }
        if i.op == SKIP || omit[pc] {
            continue;
        }
        let next = code.get(pc + 1).filter(|_| !labels.contains(&(pc + 1)));
        if matches!(i.op, LT..=NE)
            && let Some(jump) = next.filter(|n| n.op == JZ)
        {
            math::branch(out, i.op, pc, jump.target);
            skip = true;
            continue;
        }
        let relative = base
            .filter(|_| matches!(i.op, LOAD | STORE | NEXT))
            .and_then(|b| {
                let offset = i.arg as i32 - code[b].arg as i32;
                instances
                    .iter()
                    .all(|body| body[pc].arg as i32 - body[b].arg as i32 == offset)
                    .then_some(offset * 4)
            });
        let mut operand = None;
        if relative.is_none() && instances.iter().any(|body| body[pc].arg != i.arg) {
            let values: Vec<_> = instances.iter().map(|body| body[pc].arg).collect();
            let kind = encoding(i.op, &values);
            let offset = *columns.entry((kind, values)).or_insert_with(|| {
                let offset = args[0].len();
                for (bytes, body) in args.iter_mut().zip(instances) {
                    let x = body[pc].arg;
                    match kind {
                        Encoding::Normalized => bytes.push(normalized(x).unwrap()),
                        Encoding::Word32 => bytes.extend(x.to_le_bytes()),
                        _ => bytes.push(x as u8),
                    }
                }
                offset
            });
            operand = Some((offset, kind));
        }
        let load = if i.int { "fild" } else { "fld" };
        let store = if i.int { "fistp" } else { "fstp" };
        match i.op {
            PHASE_ADD..=PHASE_TRI => pool.phase(out, i.op),
            LEFT | RIGHT | NOTE | GATE | TRIGGER | VELOCITY => {
                let signal = match i.op {
                    LEFT => "fld dword [frame_input]",
                    RIGHT => "fld dword [frame_input+4]",
                    NOTE => "fild dword [frame_note]",
                    GATE => "fild dword [frame_gate]",
                    TRIGGER => "fild dword [frame_trigger]",
                    _ => "fld dword [frame_velocity]",
                };
                writeln!(out, "    {signal}").unwrap();
            }
            op if op >= MEMORY => {
                let ins = match op - MEMORY {
                    ADD => "fadd",
                    SUB => "fsub",
                    MUL => "fmul",
                    DIV => "fdiv",
                    _ => unreachable!(),
                };
                if let Some((n, _)) = operand {
                    writeln!(out, "    {ins} dword [esi+{n}]").unwrap();
                } else {
                    let next = pool.constants.len();
                    let id = pool.constants.entry(i.arg).or_insert(next);
                    writeln!(out, "    {ins} dword [ebx+literal_{id}-vm_tmp]").unwrap();
                }
                math::round_f32(out);
            }
            RANDOM => out.push_str("    call random_float\n"),
            DROP => out.push_str("    fstp st0\n"),
            CONST | INTEGER => match operand {
                Some((n, Encoding::Normalized)) => {
                    pool.normalized_reads += 1;
                    writeln!(out, "    syn_normalized {n}").unwrap();
                }
                Some((n, Encoding::Signed)) => {
                    writeln!(out, "    movsx eax, byte [esi+{n}]").unwrap();
                    out.push_str("    push eax\n    fild dword [esp]\n    pop eax\n");
                }
                Some((n, _)) => writeln!(out, "    {load} dword [esi+{n}]").unwrap(),
                None if i.arg == 0 => out.push_str("    fldz\n"),
                None if i.arg == (if i.int { 1 } else { 1f32.to_bits() }) => {
                    out.push_str("    fld1\n");
                }
                None => {
                    let next = pool.constants.len();
                    let id = pool.constants.entry(i.arg).or_insert(next);
                    writeln!(out, "    {load} dword [ebx+literal_{id}-vm_tmp]").unwrap();
                }
            },
            LOAD | STORE | NEXT => {
                let addr = if let Some(delta) = relative {
                    format!("[edx{delta:+}]")
                } else if let Some((n, _)) = operand {
                    writeln!(out, "    movzx ecx, byte [esi+{n}]").unwrap();
                    "[edi+ecx*4]".to_string()
                } else {
                    format!("[edi+{}]", i.arg * 4)
                };
                match i.op {
                    LOAD => writeln!(out, "    {load} dword {addr}").unwrap(),
                    STORE if i.phase_store.is_some() => {
                        let next = pool.constants.len();
                        let scale = pool
                            .constants
                            .entry(4294967296.0f32.to_bits())
                            .or_insert(next);
                        let ins = if i.phase_store == Some(PhaseStore::Advance) {
                            "add"
                        } else {
                            "mov"
                        };
                        writeln!(out,"    fmul dword [ebx+literal_{scale}-vm_tmp]\n    fistp qword [ebx]\n    mov eax, [ebx]\n    {ins} {addr}, eax").unwrap();
                    }
                    STORE => writeln!(out, "    {store} dword {addr}").unwrap(),
                    _ => {
                        writeln!(out, "    inc dword {addr}").unwrap();
                        writeln!(out, "    cmp dword {addr}, {}", i.limit).unwrap();
                        writeln!(out, "    jl .at{}", i.target).unwrap();
                    }
                }
            }
            INDEX | SET_INDEX => {
                if let Some((n, _)) = operand {
                    writeln!(out, "    movzx ecx, byte [esi+{n}]").unwrap();
                    out.push_str("    imul ecx, 9\n    add ecx, ebp\n");
                } else {
                    writeln!(out, "    lea ecx, [ebp+{}]", i.arg * 9).unwrap();
                }
                array(out, i.op, i.int, pc);
            }
            OUT => {
                if i.int {
                    math::round_f32(out);
                }
                if i.arg == 2 {
                    out.push_str("    fld st0\n");
                }
                if i.arg != 1 {
                    out.push_str("    fadd dword [frame_output]\n    fstp dword [frame_output]\n");
                }
                if i.arg != 0 {
                    out.push_str(
                        "    fadd dword [frame_output+4]\n    fstp dword [frame_output+4]\n",
                    );
                }
            }
            JMP => writeln!(out, "    jmp .at{}", i.target).unwrap(),
            JZ => {
                out.push_str("    ftst\n    fnstsw ax\n    sahf\n    fstp st0\n");
                writeln!(out, "    jp .true{pc}\n    jz .at{}\n.true{pc}:", i.target).unwrap();
            }
            // The following STORE already rounds to float32.
            ADD..=DIV
                if !i.int
                    && next.is_some_and(|n| n.op == STORE && !n.int)
                    && instances.iter().all(|b| b[pc + 1].op == STORE) =>
            {
                let ins = match i.op {
                    ADD => "faddp",
                    SUB => "fsubp",
                    MUL => "fmulp",
                    _ => "fdivp",
                };
                writeln!(out, "    {ins} st1, st0").unwrap();
            }
            _ => math::emit(out, i.op, i.int, i.depth, pc),
        }
    }
    if labels.contains(&code.len()) {
        writeln!(out, ".at{}:", code.len()).unwrap();
    }
    if !args[0].is_empty() {
        writeln!(out, "    add esi, {}", args[0].len()).unwrap();
    }
    args
}
