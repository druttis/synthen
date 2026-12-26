//! Generate one native routine per shape. ESI addresses the current instance's
//! operands until the final jump, including inside branches and loops.
use super::{
    math,
    nodes::{FORWARD, Inst, MEMORY, SKIP},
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

// Share common native sequences only when the calls cost less than
// repeating the instructions. These helpers never fetch patch opcodes.
#[derive(Default)]
pub(super) struct Pool {
    pub normalized: bool,
    pub constants: BTreeMap<u32, usize>,
    helpers: BTreeSet<(u8, bool)>,
}
fn helper_key(i: &Inst) -> (u8, bool) {
    // MIN and MAX compare x87 values identically for both numeric types.
    (i.op, i.int && !matches!(i.op, MIN | MAX))
}
impl Pool {
    pub fn new(variants: &[Vec<Vec<Inst>>]) -> Self {
        let mut counts = BTreeMap::new();
        for group in variants {
            let code = &group[0];
            for (pc, i) in code.iter().enumerate() {
                let next = code.get(pc + 1).map(|i| i.op);
                if matches!(i.op, ADD..=DIV) && !i.int && next == Some(STORE) {
                    continue;
                }
                if matches!(i.op, ADD..=MAX | AND | OR | NOT | INDEX | SET_INDEX) {
                    *counts.entry(helper_key(i)).or_insert(0usize) += 1;
                }
            }
        }
        let helpers = counts
            .into_iter()
            .filter_map(|(key, n)| {
                let threshold = if matches!(key.0, ADD..=DIV) { 4 } else { 2 };
                (n >= threshold).then_some(key)
            })
            .collect();
        Self {
            helpers,
            ..Default::default()
        }
    }

    pub fn finish(&self, out: &mut String) {
        for &(op, int) in &self.helpers {
            writeln!(out, "calc_{}_{}:", describe(op).0, int as u8).unwrap();
            if matches!(op, INDEX | SET_INDEX) {
                array(out, op, int, 0);
            } else {
                math::emit(out, op, int, 0, 0);
            }
            out.push_str("    ret\n");
        }
    }

    fn call(&self, out: &mut String, i: &Inst) -> bool {
        if !self.helpers.contains(&helper_key(i)) {
            return false;
        }
        writeln!(
            out,
            "    call calc_{}_{}",
            describe(i.op).0,
            helper_key(i).1 as u8
        )
        .unwrap();
        true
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
        if i.op == SKIP {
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
            pool.normalized |= kind == Encoding::Normalized;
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
                out.push_str("    call vm_round\n");
            }
            RANDOM => out.push_str("    call random_float\n"),
            DROP => out.push_str("    fstp st0\n"),
            CONST | INTEGER => match operand {
                Some((n, Encoding::Normalized)) => {
                    out.push_str("    mov eax, esi\n    sub eax, patches_data\n");
                    writeln!(out, "    fld dword [normalized + eax*4 + {n}*4]").unwrap();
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
                if !pool.call(out, i) {
                    array(out, i.op, i.int, pc);
                }
            }
            OUT => {
                if i.int {
                    out.push_str("    call vm_round\n");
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
            _ => {
                if !pool.call(out, i) {
                    math::emit(out, i.op, i.int, i.depth, pc);
                }
            }
        }
    }
    if labels.contains(&code.len()) {
        writeln!(out, ".at{}:", code.len()).unwrap();
    }
    if !args[0].is_empty() {
        writeln!(out, "    add esi, {}", args[0].len()).unwrap();
    }
    out.push_str("    jmp vm_next\n");
    args
}
