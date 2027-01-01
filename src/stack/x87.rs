//! Generate one native routine per shape. ESI addresses the current instance's
//! operands until the final jump, including inside branches and loops.
use super::{
    math,
    nodes::{FORWARD, IndexBound, Inst, MEMORY, PICK, RESTORE, SKIP, SPILL, SWAP},
    normalized,
    op::*,
    routing::Route,
};
use crate::export::Precision;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

mod addresses;
pub(super) mod bounds;
mod integers;
pub(super) mod loops;
mod operands;
mod selectors;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Encoding {
    Byte,
    Signed,
    Normalized,
    Word32,
    Word16,
}

fn encoding(op: u8, values: &[u32]) -> Encoding {
    match op {
        FX_READ if values.iter().any(|&v| v > 255) => Encoding::Word16,
        CONST if values.iter().all(|&x| normalized(x).is_some()) => Encoding::Normalized,
        INTEGER if values.iter().all(|&x| i8::try_from(x as i32).is_ok()) => Encoding::Signed,
        INTEGER if values.iter().all(|&x| x <= u8::MAX as u32) => Encoding::Byte,
        CONST | INTEGER => Encoding::Word32,
        op if op >= MEMORY => Encoding::Word32,
        _ => Encoding::Byte,
    }
}

fn column(
    instances: &[Vec<Inst>],
    pc: usize,
    kind: Encoding,
    values: Vec<u32>,
    columns: &mut BTreeMap<(Encoding, Vec<u32>), usize>,
    args: &mut [Vec<u8>],
) -> usize {
    *columns.entry((kind, values)).or_insert_with(|| {
        let offset = args[0].len();
        for (bytes, body) in args.iter_mut().zip(instances) {
            let x = body[pc].arg;
            match kind {
                Encoding::Normalized => bytes.push(normalized(x).unwrap()),
                Encoding::Word32 => bytes.extend(x.to_le_bytes()),
                Encoding::Word16 => bytes.extend((x as u16).to_le_bytes()),
                _ => bytes.push(x as u8),
            }
        }
        offset
    })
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
            // Repeated reads of one slot already share an operand.
            let slots = groups.entry(delta).or_insert_with(BTreeMap::new);
            slots.entry(i.arg).or_insert((0, pc)).0 += 1;
        }
    }
    groups
        .into_values()
        .filter(|slots| slots.len() >= 2)
        .flat_map(|slots| {
            let count = slots.len();
            slots
                .iter()
                .map(|(&base, &(uses, pc))| {
                    let short: usize = slots
                        .iter()
                        .filter(|&(&slot, _)| i8::try_from((slot as i32 - base as i32) * 4).is_ok())
                        .map(|(_, &(n, _))| n)
                        .sum();
                    (count, short, uses, pc)
                })
                .max()
        })
        .max()
        .map(|(_, _, _, pc)| pc)
}

// Inline repeated operations so the compressor sees identical byte strings
// instead of calls with a different relative displacement at every site.
#[derive(Default)]
pub(super) struct Pool {
    pub countdown: bool,
    pub align_slots: bool,
    pub preserve_literals: bool,
    pub operands: bool,
    pub normalized_reads: usize,
    pub precision: Precision,
    pub compact: bool,
    pub needs_descriptors: bool,
    pub constants: BTreeMap<u32, usize>,
}

// Bounds are always checked on the element index before any base is
// added. A pointer cursor already includes the current voice address.
fn indexed_base(out: &mut impl crate::export::templates::Sink, i: &Inst) -> &'static str {
    if matches!(i.op, PROJECT_INDEX | PROJECT_SET_INDEX) {
        return "project_data";
    }
    if i.stepped {
        if i.byte_pointer {
            return "ebp";
        }
        out.push_str("    add eax, ebp\n");
    }
    "edi"
}

// An array starts at a fixed displacement from the voice base when all
// callers agree on its layout. Otherwise ECX points at its descriptor.
// Project arrays always have fixed offsets from the shared BSS symbol.
fn array(
    out: &mut impl crate::export::templates::Sink,
    i: &Inst,
    pc: usize,
    fixed: Option<(usize, usize)>,
    proven: bool,
) {
    if matches!(i.op, SET_INDEX | PROJECT_SET_INDEX) {
        Route::SWAP.emit(out);
    }
    out.push_str("    fistp dword [ebx]\n    mov eax, [ebx]\n");
    let bound = if proven {
        IndexBound::Proven
    } else {
        IndexBound::Checked
    };
    array_from_eax(out, i, pc, fixed, bound);
}

fn array_from_eax(
    out: &mut impl crate::export::templates::Sink,
    i: &Inst,
    pc: usize,
    fixed: Option<(usize, usize)>,
    bound: IndexBound,
) {
    let (op, int) = (i.op, i.int);
    let proven = bound == IndexBound::Proven;
    let offset = if let Some((start, len)) = fixed {
        if bound == IndexBound::UpperOnly {
            // The fused index ADD immediately precedes this instruction.
            writeln!(out, "    js .miss{pc}").unwrap();
        } else if !proven {
            writeln!(out, "    cmp eax, {len}\n    jae .miss{pc}").unwrap();
        }
        4 * start
    } else {
        writeln!(
            out,
            "    cmp eax, [ecx+4]\n    jae .miss{pc}\n    add eax, [ecx]"
        )
        .unwrap();
        0
    };
    let base = indexed_base(out, i);
    if proven && fixed.is_some() {
        let ins = match (matches!(op, INDEX | PROJECT_INDEX), int) {
            (true, true) => "fild",
            (true, false) => "fld",
            (false, true) => "fistp",
            (false, false) => "fstp",
        };
        writeln!(out, "    {ins} dword [{base}+eax*4+{offset}]").unwrap();
    } else if matches!(op, INDEX | PROJECT_INDEX) {
        let load = if int { "fild" } else { "fld" };
        writeln!(out,"    {load} dword [{base}+eax*4+{offset}]\n    jmp .read{pc}\n.miss{pc}:\n    fldz\n.read{pc}:").unwrap();
    } else {
        // Both valid and invalid writes consume exactly one value.
        let store = if int { "fist" } else { "fst" };
        writeln!(
            out,
            "    {store} dword [{base}+eax*4+{offset}]\n.miss{pc}:\n    fstp st0"
        )
        .unwrap();
    }
}

// Simplify only after grouping. Removing an operation from just one ADSR
// would otherwise turn a varying operand into an entire second routine.
// Track literal producers locally; incoming stack values are unknown.
fn literal_ops(
    instances: &[Vec<Inst>],
    labels: &BTreeSet<usize>,
    extended: bool,
) -> (Vec<bool>, Vec<Option<&'static str>>) {
    let code = &instances[0];
    let mut omit = vec![false; code.len()];
    let mut replace = vec![None; code.len()];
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
            LOAD
            | FX_READ
            | TRANSPORT
            | PROJECT_LOAD
            | NOTE
            | VELOCITY
            | GATE
            | TRIGGER
            | LEFT
            | RIGHT
            | RANDOM
            | LAST_VOICE_L..=LAST_FX_R => stack.push(None),
            ADD..=MAX | LT..=NE | AND | OR => {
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
                let factor = |bits| {
                    [right, left]
                        .into_iter()
                        .flatten()
                        .find(|&n| code[n].op == CONST && code[n].arg == bits)
                };
                let product = extended && i.op == MUL && !i.int;
                if product && let Some(n) = factor(2f32.to_bits()) {
                    // Reuse the other operand, even for 2 * (2 * x).
                    omit[n] = true;
                    replace[pc] = Some("    fadd st0, st0\n");
                } else if let Some(n) = right
                    .filter(|&n| neutral(n, true))
                    .or_else(|| left.filter(|&n| neutral(n, false)))
                {
                    omit[n] = true;
                    omit[pc] = true;
                } else if product
                    && code.get(pc + 1).is_some_and(|next| next.op == SIN)
                    && !labels.contains(&(pc + 1))
                {
                    // FLDPI is wider than a Float32 literal. Only use it
                    // for a direct angle, never for comparisons or indices.
                    // The original FLD already reserved this stack slot.
                    if let Some(n) = factor(std::f32::consts::PI.to_bits()) {
                        replace[n] = Some("    fldpi\n");
                    } else if let Some(n) = factor(std::f32::consts::TAU.to_bits()) {
                        replace[n] = Some("    fldpi\n    fadd st0, st0\n");
                    }
                }
                stack.push(None);
            }
            op if extended
                && op == MEMORY + MUL
                && i.arg == 2f32.to_bits()
                && instances.iter().all(|body| body[pc].arg == i.arg) =>
            {
                replace[pc] = Some("    fadd st0, st0\n");
                stack.clear();
            }
            NEG..=EXP2 | ROUND | CEIL | NOT | TO_INT | TO_FLOAT | INDEX | PROJECT_INDEX => {
                stack.pop();
                stack.push(None);
            }
            _ => stack.clear(),
        }
    }
    (omit, replace)
}

pub(super) fn emit_structured(
    out: &mut crate::export::asm::AsmBlock,
    instances: &[Vec<Inst>],
    pool: &mut Pool,
    history: Option<super::nodes::cursor::Pair>,
) -> Vec<Vec<u8>> {
    emit_body(
        &mut crate::export::templates::Builder::new(out),
        instances,
        pool,
        history,
    )
}

pub(super) fn emit(
    out: &mut impl crate::export::templates::Sink,
    instances: &[Vec<Inst>],
    pool: &mut Pool,
) -> Vec<Vec<u8>> {
    emit_body(out, instances, pool, None)
}

fn emit_body(
    out: &mut impl crate::export::templates::Sink,
    instances: &[Vec<Inst>],
    pool: &mut Pool,
    history: Option<super::nodes::cursor::Pair>,
) -> Vec<Vec<u8>> {
    let safe = if pool.countdown && pool.precision == Precision::Extended {
        bounds::prove(instances)
    } else {
        BTreeSet::new()
    };
    let packed = addresses::pack(instances, pool.align_slots);
    let instances = packed.as_deref().unwrap_or(instances);
    let precision = pool.precision;
    let code = &instances[0];
    let mut args = vec![Vec::new(); instances.len()];
    let mut columns = BTreeMap::new();
    let mut floats = operands::Columns::default();
    let exponential = pool.countdown && instances.len() >= 8 && code.iter().any(|i| i.op == EXP2);
    // A column has one encoding across all its uses. A single deep
    // load or an identical integer operand requires the shared dword.
    let mut reserved_columns = BTreeSet::new();
    if exponential {
        for (pc, inst) in code.iter().enumerate() {
            if inst.op == INTEGER
                || inst.op >= MEMORY
                || (inst.op == CONST && instances.iter().any(|body| body[pc].depth > 6))
            {
                reserved_columns.insert(
                    instances
                        .iter()
                        .map(|body| body[pc].arg)
                        .collect::<Vec<_>>(),
                );
            }
        }
    }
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
    let mut tests = selectors::Tests::plan(instances, &labels, &mut args);
    let history = history.and_then(|pair| {
        tests
            .reserve_history(instances, pair, &mut args)
            .map(|pos| (pair, pos))
    });
    let mut spare = tests
        .passes
        .values()
        .next_back()
        .map_or(0, |&(_, mask)| mask << 1);
    let (omit, replace) = literal_ops(
        instances,
        &labels,
        pool.countdown && !pool.preserve_literals && precision == Precision::Extended,
    );
    let mut skip = 0;
    let mut keep_top = None;
    let mut rounded_store = None;
    let mut frame_or = None;
    let mut limits = BTreeMap::new();
    for (pc, i) in code.iter().enumerate() {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        if labels.contains(&pc) {
            writeln!(out, ".at{pc}:").unwrap();
        }
        // Keep the front test in the IR through bounds analysis. Only
        // replace it when every caller can stop at the shorter limit.
        if let Some(end) = i.short_loop_end
            && instances
                .iter()
                .all(|row| row[pc].short_loop_end == Some(end))
        {
            let values: Vec<_> = instances.iter().map(|row| row[pc + 1].arg).collect();
            let limit = if values.iter().all(|&n| n == values[0]) {
                loops::Limit::Fixed(values[0])
            } else {
                let kind = encoding(INTEGER, &values);
                loops::Limit::Column(column(
                    instances,
                    pc + 1,
                    kind,
                    values,
                    &mut columns,
                    &mut args,
                ))
            };
            limits.insert(end, limit);
            skip = 3;
            continue;
        }
        if let Some((pair, offset)) = history {
            if pc == pair.load {
                writeln!(out, "    syn_history_load {offset}").unwrap();
                continue;
            }
            if pc == pair.store {
                writeln!(out, "    syn_history_store {offset}").unwrap();
                continue;
            }
        }
        // Keep the original operation in each row for rounding and
        // liveness. Only the instruction emitted under this guard is STORE.
        let mut guarded;
        let i = if let Some(&(n, mask)) = tests.passes.get(&pc) {
            writeln!(out, "    test byte [esi+{n}], {mask}\n    jnz .pass{pc}").unwrap();
            if spare != 0
                && n <= 127
                && let Some(b) = base
                && let Some((low, high)) = addresses::pair(instances, pc, b)
            {
                for (row, bytes) in instances.iter().zip(&mut args) {
                    if row[pc].op == STORE && (row[pc].arg as i32 - row[b].arg as i32) * 4 == high {
                        bytes[n] |= spare;
                    }
                }
                writeln!(out,"    test byte [esi+{n}], {spare}\n    jnz .high{pc}\n    fstp dword [edx{low:+}]\n    jmp .pass{pc}\n.high{pc}:\n    fstp dword [edx{high:+}]\n.pass{pc}:").unwrap();
                spare <<= 1;
                continue;
            }
            guarded = i.clone();
            guarded.op = STORE;
            &guarded
        } else {
            i
        };
        if !tests.passes.contains_key(&pc)
            && matches!(i.op, STORE | FORWARD)
            && instances.iter().any(|b| b[pc].op == FORWARD)
        {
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
        if let Some(text) = replace[pc] {
            out.push_str(text);
            continue;
        }
        if tests.emit(out, pc, code) {
            skip = 1;
            continue;
        }
        let next = code.get(pc + 1).filter(|_| !labels.contains(&(pc + 1)));
        // FIST writes the rounded copy while ST0 keeps the original.
        // Leave address and operand selection to the normal store emitter.
        if i.op == PICK
            && i.arg == 0
            && next.is_some_and(|n| n.op == ROUND)
            && !labels.contains(&(pc + 2))
            && code
                .get(pc + 2)
                .is_some_and(|n| matches!(n.op, STORE | PROJECT_STORE))
            && instances.iter().all(|body| {
                body[pc].arg == 0 && body[pc + 2].op == code[pc + 2].op && body[pc + 2].int
            })
        {
            keep_top = Some(pc + 2);
            skip = 1;
            continue;
        }
        // Fold a literal stereo average only when every shared instance
        // agrees. Keep the order and rounding of the source expression.
        if i.op == ADD
            && !i.int
            && let [half, mul, ..] = &code[pc + 1..]
            && half.op == CONST
            && half.arg == 0.5f32.to_bits()
            && mul.op == MUL
            && !mul.int
            && labels.range(pc + 1..=pc + 2).next().is_none()
            && instances.iter().all(|body| body[pc + 1].arg == half.arg)
        {
            let next = pool.constants.len();
            let id = *pool.constants.entry(half.arg).or_insert(next);
            Route::Average {
                half: id,
                precision,
            }
            .emit(out);
            skip = 2;
            continue;
        }
        // Gate and trigger are canonical 0/1 dwords. Test them without
        // constructing x87 temporaries, even when other values are live.
        if matches!(i.op, GATE | TRIGGER) {
            let frame = if i.op == GATE {
                "frame_gate"
            } else {
                "frame_trigger"
            };
            // Let the next LOAD select its usual address before testing
            // the stored float. The frame bit can be read after that load.
            if pool.countdown
                && precision == Precision::Extended
                && let [src, op, ..] = &code[pc + 1..]
                && src.op == LOAD
                && !src.int
                // The mirror load bypasses ordinary slot lowering, where
                // frame_or is consumed. Keep both operands on x87 here.
                && history.is_none_or(|(pair, _)| pair.load != pc + 1)
                && op.op == OR
                && labels.range(pc + 1..=pc + 2).next().is_none()
                && !omit[pc + 1]
                && !omit[pc + 2]
                && instances
                    .iter()
                    .all(|body| body[pc + 1].op == LOAD && !body[pc + 1].int)
            {
                frame_or = Some(frame);
                continue;
            }
            if let Some(jump) = next.filter(|n| n.op == JZ) {
                writeln!(out, "    cmp byte [{frame}], 0\n    je .at{}", jump.target).unwrap();
                skip = 1;
                continue;
            }
            if let [a, b, op, jump, ..] = &code[pc..]
                && matches!(b.op, GATE | TRIGGER)
                && a.op != b.op
                && matches!(op.op, AND | OR)
                && jump.op == JZ
                && labels.range(pc + 1..=pc + 3).next().is_none()
            {
                let ins = if op.op == AND { "and" } else { "or" };
                writeln!(
                    out,
                    "    mov eax, [frame_gate]\n    {ins} eax, [frame_trigger]\n    jz .at{}",
                    jump.target
                )
                .unwrap();
                skip = 3;
                continue;
            }
        }
        if matches!(i.op, LT..=NE | NOT | AND | OR)
            && let Some(jump) = next.filter(|n| n.op == JZ)
        {
            math::branch(out, i.op, i.int, pc, jump.target);
            skip = 1;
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
        let relative = relative.or_else(|| {
            if !tests.passes.contains_key(&pc) {
                return None;
            }
            let b = base?;
            let mut offsets = instances
                .iter()
                .filter(|r| r[pc].op == STORE)
                .map(|r| (r[pc].arg as i32 - r[b].arg as i32) * 4);
            let first = offsets.next()?;
            offsets.all(|d| d == first).then_some(first)
        });
        let fixed = i
            .array
            .filter(|&a| instances.iter().all(|body| body[pc].array == Some(a)));
        let mut operand = None;
        if fixed.is_none()
            && relative.is_none()
            && instances.iter().any(|body| body[pc].arg != i.arg)
        {
            let values: Vec<_> = instances.iter().map(|body| body[pc].arg).collect();
            if pool.operands
                && i.op == CONST
                && floats.emit(
                    out,
                    pool,
                    &values,
                    &mut args,
                    exponential && !reserved_columns.contains(&values),
                )
            {
                continue;
            }
            let kind = encoding(i.op, &values);
            // A previously stored selector can determine another two-valued
            // integer column even when those constants need full dwords.
            if pool.operands
                && i.op == INTEGER
                && kind == Encoding::Word32
                && integers::select(out, &values, &columns, pc)
            {
                continue;
            }
            let offset = column(instances, pc, kind, values, &mut columns, &mut args);
            operand = Some((offset, kind));
        }
        // A branch consumes only the zero flag. OR with a frame bit
        // preserves truth for every byte, including negative signed bytes.
        // EAX is scratch at an IR branch, and ECX and ST0 stay untouched.
        if pool.countdown
            && precision == Precision::Extended
            && i.op == INTEGER
            && let Some((n, Encoding::Byte | Encoding::Signed)) = operand
            && let [a, b, bits, combine, jump, ..] = &code[pc + 1..]
            && matches!((a.op, b.op), (GATE, TRIGGER) | (TRIGGER, GATE))
            && matches!(bits.op, AND | OR)
            && combine.op == OR
            && jump.op == JZ
            && labels.range(pc + 1..=pc + 5).next().is_none()
        {
            let ins = if bits.op == AND { "and" } else { "or" };
            writeln!(out,"    mov al, [frame_gate]\n    {ins} al, [frame_trigger]\n    or al, [esi+{n}]\n    jz .at{}", jump.target).unwrap();
            skip = 5;
            continue;
        }
        if pool.operands && matches!(i.op, INTEGER | LOAD | PROJECT_LOAD) {
            let window = integers::Window {
                safe: &safe,
                instances,
                base,
                omit: &omit,
                labels: &labels,
            };
            let consumed = window.emit(out, pc, operand).or_else(|| {
                if pool.countdown && precision == Precision::Extended && operand.is_none() {
                    window.scalar(out, pc, &mut columns, &mut args)
                } else {
                    None
                }
            });
            if let Some(consumed) = consumed {
                skip = consumed - 1;
                continue;
            }
        }
        // Rounding at an actual float write suffices. A forwarded STORE
        // may leave the value live, so every instance must write to memory.
        let mut write = pc + 1;
        if pool.compact {
            // Neutral arithmetic and fused memory operands can leave gaps.
            // Never carry an unrounded value across a branch target.
            while write < code.len()
                && !labels.contains(&write)
                && (code[write].op == SKIP || omit[write])
            {
                write += 1;
            }
        }
        let rounds_on_write = code.get(write).is_some_and(|n| {
            !labels.contains(&write)
                && !n.int
                && (n.op == SET_INDEX
                    || (n.op == STORE && instances.iter().all(|b| b[write].op == STORE)))
        });
        let load = if i.int { "fild" } else { "fld" };
        let store = if keep_top == Some(pc) {
            "fist"
        } else if i.int {
            "fistp"
        } else {
            "fstp"
        };
        // The fused ROUND is performed by the destination's FIST(P).
        // Both valid and invalid array writes rejoin before restoring CW.
        let nearest =
            precision == Precision::Extended && (keep_top == Some(pc) || rounded_store == Some(pc));
        if nearest {
            out.push_str("    fldcw [vm_nearest]\n");
        }
        match i.op {
            TRANSPORT => writeln!(out, "    {load} dword [transport_{}]", i.arg).unwrap(),
            FX_READ => {
                if let Some((n, kind)) = operand {
                    let width = if kind == Encoding::Word16 {
                        "word"
                    } else {
                        "byte"
                    };
                    writeln!(
                        out,
                        "    movzx ecx, {width} [esi+{n}]\n    fld dword [lane_inputs+ecx*4]"
                    )
                    .unwrap();
                } else {
                    writeln!(out, "    fld dword [lane_inputs+{}]", i.arg * 4).unwrap()
                }
            }
            PROJECT_LOAD | PROJECT_STORE => {
                let ins = if i.op == PROJECT_LOAD { load } else { store };
                writeln!(out, "    {ins} dword [project_data+{}]", i.arg * 4).unwrap();
            }
            PROJECT_INDEX if i.table => {
                // Unsigned comparison rejects negative indices too. x87 fild
                // would sign-extend a word, so widen it before conversion.
                writeln!(out, "    fistp dword [ebx]\n    mov eax, [ebx]\n    cmp eax, {}\n    jae .miss{pc}\n    movzx eax, word [project_u16_{}+eax*2]\n    mov [ebx], eax\n    fild dword [ebx]\n    jmp .read{pc}\n.miss{pc}:\n    fldz\n.read{pc}:", i.limit, i.arg).unwrap();
            }
            PROJECT_INDEX | PROJECT_SET_INDEX => {
                array(
                    out,
                    i,
                    pc,
                    Some((i.arg as usize, i.limit as usize)),
                    safe.contains(&pc),
                );
            }
            LAST_VOICE_L..=LAST_FX_R => {
                let slot = match i.op {
                    LAST_VOICE_L | LAST_VOICE_R => "last_voice",
                    LAST_TRACK_L | LAST_TRACK_R => "last_track",
                    _ => "last_fx",
                };
                let offset = if matches!(i.op, LAST_VOICE_R | LAST_TRACK_R | LAST_FX_R) {
                    4
                } else {
                    0
                };
                writeln!(
                    out,
                    "    mov eax, [{slot}]\n    fld dword [history + eax*8 + {offset}]"
                )
                .unwrap();
            }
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
            SPILL | RESTORE => {
                let slot = i.arg;
                let ins = match (i.op, i.int) {
                    (SPILL, true) => "fistp dword",
                    (SPILL, false) => "fstp tword",
                    (_, true) => "fild dword",
                    (_, false) => "fld tword",
                };
                if i.op == SPILL {
                    out.push_str("    fxch st1\n");
                }
                writeln!(out, "    {ins} [vm_expr+10*{slot}]").unwrap();
                if i.op == RESTORE {
                    out.push_str("    fxch st1\n");
                }
            }
            PICK => Route::Pick(i.arg as usize).emit(out),
            SWAP => Route::SWAP.emit(out),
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
                if !(pool.compact && rounds_on_write) {
                    math::round_f32(out, precision);
                }
            }
            RANDOM => out.push_str("    call random_float\n"),
            DROP => Route::Drop.emit(out),
            CONST | INTEGER => match operand {
                Some((n, Encoding::Normalized)) => {
                    pool.normalized_reads += 1;
                    writeln!(out, "    syn_normalized {n}").unwrap();
                }
                Some((n, kind @ (Encoding::Signed | Encoding::Byte))) => {
                    let extend = if kind == Encoding::Signed {
                        "movsx"
                    } else {
                        "movzx"
                    };
                    writeln!(out, "    {extend} eax, byte [esi+{n}]").unwrap();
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
                // Doubling the raw dword discards just the sign bit.
                // Both zeros are false, even a subnormal stays true.
                if let Some(frame) = frame_or.take() {
                    debug_assert_eq!(i.op, LOAD);
                    let branch = code
                        .get(pc + 2)
                        .filter(|n| n.op == JZ && !labels.contains(&(pc + 2)));
                    writeln!(out, "    mov ecx, {addr}").unwrap();
                    if branch.is_none() {
                        out.push_str("    xor eax, eax\n");
                    }
                    writeln!(out, "    add ecx, ecx\n    or ecx, [{frame}]").unwrap();
                    if let Some(jump) = branch {
                        writeln!(out, "    jz .at{}", jump.target).unwrap();
                        skip = 2;
                    } else {
                        out.push_str("    setnz al\n    mov [ebx], eax\n    fild dword [ebx]\n");
                        skip = 1;
                    }
                    continue;
                }
                match i.op {
                    // EQ is false for NaN, NE true. Dropping only the
                    // sign bit recognizes both zeros and no other float.
                    LOAD if pool.countdown
                        && precision == Precision::Extended
                        && pc + 3 < code.len()
                        && matches!(code[pc + 2].op, EQ | NE)
                        && labels.range(pc + 1..=pc + 3).next().is_none()
                        && instances.iter().all(|body| {
                            let [v, zero, cmp, jump] = &body[pc..pc + 4] else {
                                unreachable!()
                            };
                            v.op == LOAD
                                && !v.int
                                && ((zero.op == CONST && f32::from_bits(zero.arg) == 0.)
                                    || (zero.op == INTEGER && zero.arg == 0))
                                && cmp.op == code[pc + 2].op
                                && !cmp.int
                                && jump.op == JZ
                                && jump.target == code[pc + 3].target
                        }) =>
                    {
                        let jcc = if code[pc + 2].op == EQ { "jne" } else { "je" };
                        writeln!(
                            out,
                            "    mov eax, {addr}\n    add eax, eax\n    {jcc} .at{}",
                            code[pc + 3].target
                        )
                        .unwrap();
                        skip = 3;
                    }
                    LOAD if !i.int
                        && pool.countdown
                        && precision == Precision::Extended
                        && next.is_some_and(|j| j.op == JZ)
                        && instances
                            .iter()
                            .all(|body| body[pc].op == LOAD && !body[pc].int) =>
                    {
                        writeln!(
                            out,
                            "    mov eax, {addr}\n    add eax, eax\n    jz .at{}",
                            code[pc + 1].target
                        )
                        .unwrap();
                        skip = 1;
                    }
                    // INC/DEC on dword state has the same wrapping behavior
                    // as integer DSP arithmetic. Check aliases across all calls.
                    LOAD if i.int
                        && pc + 3 < code.len()
                        && code[pc + 1].op == INTEGER
                        && matches!(code[pc + 2].op, ADD | SUB)
                        && code[pc + 2].int
                        && labels.range(pc + 1..=pc + 3).next().is_none()
                        && instances.iter().all(|body| {
                            let dest = &body[pc + 3];
                            body[pc + 1].arg == 1
                                && dest.op == STORE
                                && dest.int
                                && dest.arg == body[pc].arg
                        }) =>
                    {
                        let ins = if code[pc + 2].op == ADD { "inc" } else { "dec" };
                        writeln!(out, "    {ins} dword {addr}").unwrap();
                        skip = 3;
                    }
                    // Dynamic selectors and local integer conditions stay
                    // full-width, even outside the exact Float32 range.
                    LOAD if i.int && next.is_some_and(|j| j.op == JZ) => {
                        writeln!(
                            out,
                            "    cmp dword {addr}, 0\n    je .at{}",
                            code[pc + 1].target
                        )
                        .unwrap();
                        skip = 1;
                    }
                    LOAD if i.int
                        && pc + 3 < code.len()
                        && code[pc + 1].op == INTEGER
                        && matches!(code[pc + 2].op, EQ | NE)
                        && code[pc + 2].int
                        && code[pc + 3].op == JZ
                        && labels.range(pc + 1..=pc + 3).next().is_none()
                        && instances
                            .iter()
                            .all(|row| row[pc + 1].arg == code[pc + 1].arg) =>
                    {
                        let jcc = if code[pc + 2].op == EQ { "jne" } else { "je" };
                        writeln!(
                            out,
                            "    cmp dword {addr}, {}\n    {jcc} .at{}",
                            code[pc + 1].arg as i32,
                            code[pc + 3].target
                        )
                        .unwrap();
                        skip = 3;
                    }
                    LOAD if !i.int => Route::Load(&addr).emit(out),
                    LOAD => writeln!(out, "    {load} dword {addr}").unwrap(),
                    // FST rounds the saved state but leaves ST0 unrounded for
                    // the immediate consumer. No other load is bypassed.
                    STORE
                        if pool.countdown
                            && precision == Precision::Extended
                            && next.is_some_and(|n| n.op == LOAD)
                            && instances.iter().all(|body| {
                                let (dst, src) = (&body[pc], &body[pc + 1]);
                                dst.op == STORE
                                    && src.op == LOAD
                                    && !dst.int
                                    && !src.int
                                    && dst.arg == src.arg
                            }) =>
                    {
                        Route::Keep(&addr).emit(out);
                        skip = 1;
                    }
                    STORE if !i.int => Route::Store(&addr).emit(out),
                    STORE => writeln!(out, "    {store} dword {addr}").unwrap(),
                    _ => {
                        writeln!(out, "    inc dword {addr}").unwrap();
                        match limits
                            .get(&pc)
                            .copied()
                            .unwrap_or(loops::Limit::Fixed(i.limit))
                        {
                            loops::Limit::Column(n) => {
                                writeln!(
                                    out,
                                    "    mov al, {addr}\n    cmp al, [esi+{n}]\n    jb .at{}",
                                    i.target
                                )
                                .unwrap();
                            }
                            loops::Limit::Fixed(n) => {
                                writeln!(out, "    cmp dword {addr}, {n}\n    jl .at{}", i.target)
                                    .unwrap();
                            }
                        }
                    }
                }
                if tests.passes.contains_key(&pc) {
                    writeln!(out, ".pass{pc}:").unwrap();
                }
            }
            INDEX | SET_INDEX if fixed.is_some() => array(out, i, pc, fixed, safe.contains(&pc)),
            INDEX | SET_INDEX => {
                pool.needs_descriptors = true;
                if let Some((n, _)) = operand {
                    writeln!(out, "    movzx ecx, byte [esi+{n}]").unwrap();
                    out.push_str("    imul ecx, 9\n    add ecx, ebp\n");
                } else {
                    writeln!(out, "    lea ecx, [ebp+{}]", i.arg * 9).unwrap();
                }
                array(out, i, pc, None, false);
            }
            OUT => {
                if i.int {
                    math::round_f32(out, precision);
                }
                if i.arg == 2 {
                    Route::DUP.emit(out);
                }
                if i.arg != 1 {
                    Route::Accumulate("[frame_output]").emit(out);
                }
                if i.arg != 0 {
                    Route::Accumulate("[frame_output+4]").emit(out);
                }
            }
            JMP => writeln!(out, "    jmp .at{}", i.target).unwrap(),
            JZ => math::jump_zero(out, i.target),
            // A boolean converted to float is already exactly representable.
            TO_FLOAT
                if rounds_on_write
                    || (pc > 0 && !labels.contains(&pc) && matches!(code[pc - 1].op, LT..=OR)) => {}
            // Scalar stores use FISTP. Array stores use FIST followed by
            // the same pop on both the valid and out-of-bounds paths.
            ROUND
                if next.is_some_and(|n| {
                    matches!(n.op, STORE | PROJECT_STORE | SET_INDEX | PROJECT_SET_INDEX) && n.int
                }) && instances
                    .iter()
                    .all(|body| body[pc + 1].op == code[pc + 1].op) =>
            {
                rounded_store = Some(pc + 1);
            }
            // The following STORE already rounds to float32.
            ADD..=DIV if !i.int && rounds_on_write => {
                let ins = match i.op {
                    ADD => "faddp",
                    SUB => "fsubp",
                    MUL => "fmulp",
                    _ => "fdivp",
                };
                writeln!(out, "    {ins} st1, st0").unwrap();
            }
            _ => math::emit(out, i.op, i.int, i.depth, pc, precision),
        }
        if nearest {
            out.push_str("    fldcw [vm_down]\n");
        }
    }
    if labels.contains(&code.len()) {
        writeln!(out, ".at{}:", code.len()).unwrap();
    }
    if let Some(last) = code.last()
        && last.stride != 0
    {
        let unit = if last.byte_pointer { 4 } else { 1 };
        writeln!(out, "    add ebp, {}", last.stride * unit).unwrap();
    }
    if !args[0].is_empty() {
        writeln!(out, "    add esi, {}", args[0].len()).unwrap();
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instruction(op: u8) -> Inst {
        Inst {
            op,
            ..Inst::default()
        }
    }

    fn assembly(instances: &[Vec<Inst>], compact: bool) -> String {
        let mut pool = Pool {
            compact,
            precision: Precision::Float32, // Explicit reference for the store-folding tests.
            ..Pool::default()
        };
        let mut out = String::new();
        emit(&mut out, instances, &mut pool);
        out
    }

    fn countdown_code(rows: &[Vec<Inst>]) -> (String, Pool) {
        let mut pool = Pool {
            countdown: true,
            precision: Precision::Extended,
            ..Pool::default()
        };
        let mut out = String::new();
        emit(&mut out, rows, &mut pool);
        (out, pool)
    }

    fn literal(x: f32) -> Inst {
        Inst {
            arg: x.to_bits(),
            ..instruction(CONST)
        }
    }

    // SPEC.md §102 – Frekvensordnade val i skriptnoder
    #[test]
    fn double_in_place_without_storing_a_two_or_repeating_a_draw() {
        let mut memory = literal(2.);
        memory.op = MEMORY + MUL;
        for row in [
            vec![instruction(RANDOM), literal(2.), instruction(MUL)],
            vec![literal(2.), instruction(RANDOM), instruction(MUL)],
            vec![instruction(RANDOM), memory, instruction(SKIP)],
        ] {
            let (out, pool) = countdown_code(&[row]);
            assert_eq!(out, "    call random_float\n    fadd st0, st0\n");
            assert!(pool.constants.is_empty());
        }
        let row = vec![
            literal(2.),
            literal(2.),
            instruction(LEFT),
            instruction(MUL),
            instruction(FLOOR),
            instruction(MUL),
        ];
        let (out, pool) = countdown_code(&[row]);
        assert!(out.contains("fadd st0, st0\n    call vm_floor\n    fadd st0, st0"));
        assert!(pool.constants.is_empty());
    }

    // SPEC.md §102 – Frekvensordnade val i skriptnoder
    #[test]
    fn angle_constants_are_compact_in_both_operand_orders() {
        for (x, count) in [(std::f32::consts::PI, 0), (std::f32::consts::TAU, 1)] {
            let mut row = vec![
                literal(x),
                instruction(LEFT),
                instruction(MUL),
                instruction(SIN),
            ];
            for _ in 0..2 {
                let (out, pool) = countdown_code(std::slice::from_ref(&row));
                assert!(out.contains("    fldpi\n"));
                assert_eq!(out.matches("    fadd st0, st0\n").count(), count);
                assert!(out.ends_with("    fmulp st1, st0\n    call vm_sin\n"));
                assert!(pool.constants.is_empty());
                row.swap(0, 1);
            }
            row.pop();
            assert!(!countdown_code(&[row]).0.contains("fldpi"));
        }
    }

    // SPEC.md §102 – Frekvensordnade val i skriptnoder
    #[test]
    fn varying_literals_and_alternate_entries_keep_the_multiply() {
        let row = vec![instruction(LEFT), literal(2.), instruction(MUL)];
        let mut other = row.clone();
        other[1] = literal(3.);
        let mut targeted = row.clone();
        targeted.push(Inst {
            target: 2,
            ..instruction(JMP)
        });
        for out in [
            assembly(std::slice::from_ref(&row), true),
            countdown_code(&[row, other]).0,
            countdown_code(&[targeted]).0,
        ] {
            assert!(out.contains("fmulp st1, st0"), "{out}");
            assert!(!out.contains("fadd st0, st0"));
        }
    }

    // SPEC.md §100 – Round down och kompakta matematikfunktioner
    #[test]
    fn nearest_conversion_restores_down_even_after_fused_stores() {
        let integer = |op| Inst {
            int: true,
            ..instruction(op)
        };
        let array = Inst {
            array: Some((0, 4)),
            ..integer(SET_INDEX)
        };
        for (row, store) in [
            (vec![instruction(ROUND)], "fistp dword [ebx]"),
            (
                vec![instruction(ROUND), integer(STORE)],
                "fistp dword [edi+0]",
            ),
            (
                vec![instruction(PICK), instruction(ROUND), integer(STORE)],
                "fist dword [edi+0]",
            ),
            (
                vec![instruction(ROUND), integer(PROJECT_STORE)],
                "fistp dword [project_data+0]",
            ),
            (vec![instruction(ROUND), array], "fist dword [edi+eax*4+0]"),
            (
                vec![instruction(ROUND), integer(PROJECT_SET_INDEX)],
                "fist dword [project_data+eax*4+0]",
            ),
        ] {
            let rows = [row];
            assert!(!assembly(&rows, true).contains("fldcw"));
            let mut out = String::new();
            emit(
                &mut out,
                &rows,
                &mut Pool {
                    precision: Precision::Extended,
                    countdown: true,
                    ..Default::default()
                },
            );
            let (_, after) = out.split_once("fldcw [vm_nearest]").unwrap();
            let (conversion, _) = after.split_once("fldcw [vm_down]").unwrap();
            assert!(conversion.contains(store), "{out}");
            assert_eq!(out.matches("fldcw").count(), 2);
            if store.contains("eax*4") {
                assert!(conversion.contains(".miss1:\n    fstp st0"), "{out}");
            }
        }
    }

    // SPEC.md §100 – Round down och kompakta matematikfunktioner
    #[test]
    fn integer_division_restores_the_selected_render_mode() {
        for (precision, mode) in [
            (Precision::Extended, "vm_down"),
            (Precision::Float32, "vm_nearest"),
        ] {
            let mut out = String::new();
            math::emit(&mut out, DIV, true, 2, 0, precision);
            assert!(out.contains(&format!(
                "fldcw [vm_trunc]\n    fistp qword [ebx]\n    fldcw [{mode}]"
            )));
        }
    }

    // SPEC.md §87.1 – Direkt återläsning i Compact
    #[test]
    fn retaining_a_float_store_requires_the_same_reload_in_every_call() {
        let row = |slot| {
            vec![
                instruction(VELOCITY),
                Inst {
                    arg: slot,
                    depth: 1,
                    ..instruction(STORE)
                },
                Inst {
                    arg: slot,
                    ..instruction(LOAD)
                },
                Inst {
                    depth: 1,
                    ..instruction(OUT)
                },
            ]
        };
        let emit_pair = |instances: &[Vec<Inst>], countdown, precision| {
            let mut out = String::new();
            emit(
                &mut out,
                instances,
                &mut Pool {
                    countdown,
                    precision,
                    ..Default::default()
                },
            );
            out
        };
        let compact = |rows: &[Vec<Inst>]| emit_pair(rows, true, Precision::Extended);
        let rows = [row(1), row(3)];
        assert!(compact(&rows).contains("    fst dword "));
        for source in [
            emit_pair(&rows, true, Precision::Float32),
            emit_pair(&rows, false, Precision::Extended),
        ] {
            assert!(source.contains("    fstp dword "));
            assert!(!source.contains("    fst dword "));
        }
        let mut other = row(3);
        other[2].arg = 4;
        assert!(!compact(&[row(1), other]).contains("    fst dword "));
        let mut forward = row(3);
        forward[1].op = FORWARD;
        assert!(!compact(&[row(1), forward]).contains("    fst dword "));
        let mut target = row(1);
        target.push(Inst {
            target: 2,
            ..instruction(JMP)
        });
        assert!(compact(&[target]).contains(".at2:\n    fld dword "));
        let mut int = row(1);
        int[1].int = true;
        int[2].int = true;
        assert!(compact(&[int]).contains("fistp dword "));
    }

    // SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
    #[test]
    fn stored_zero_comparison_requires_a_uniform_zero_and_no_entry() {
        let row = |cmp, bits, target| {
            vec![
                instruction(LOAD),
                Inst {
                    arg: bits,
                    ..instruction(CONST)
                },
                instruction(cmp),
                Inst {
                    target,
                    ..instruction(JZ)
                },
            ]
        };
        let compile = |rows: &[Vec<Inst>]| {
            let mut out = String::new();
            emit(
                &mut out,
                rows,
                &mut Pool {
                    countdown: true,
                    precision: Precision::Extended,
                    ..Default::default()
                },
            );
            out
        };
        for (cmp, jump) in [(EQ, "jne"), (NE, "je")] {
            let common = row(cmp, 0, 4);
            let branch = format!("add eax, eax\n    {jump} .at4");
            assert!(compile(&[common.clone(), row(cmp, (-0.0f32).to_bits(), 4)]).contains(&branch));
            assert!(!compile(&[common, row(cmp, 1, 4)]).contains(&branch));
            assert!(compile(&[row(cmp, 0, 1)]).contains("fucomip"));
        }
    }

    // SPEC.md §114 – Storleksgranskning och onödig exportkod
    #[test]
    fn only_a_zero_branch_can_consume_an_unnormalized_byte_or() {
        let branch = |value: i32, combine, end, entry| {
            let rows = [0, value].map(|v| {
                vec![
                    Inst {
                        arg: v as u32,
                        int: true,
                        ..instruction(INTEGER)
                    },
                    instruction(TRIGGER),
                    instruction(GATE),
                    instruction(AND),
                    instruction(combine),
                    Inst {
                        target: 6,
                        ..instruction(end)
                    },
                    Inst {
                        target: entry,
                        ..instruction(JMP)
                    },
                ]
            });
            let mut out = String::new();
            emit(
                &mut out,
                &rows,
                &mut Pool {
                    countdown: true,
                    precision: Precision::Extended,
                    ..Default::default()
                },
            );
            out
        };
        for v in [-128, 2, 255] {
            let code = branch(v, OR, JZ, 0);
            assert!(
                code.contains("and al, [frame_trigger]\n    or al, [esi+0]\n    jz .at6"),
                "{code}"
            );
            assert!(!code.contains("vm_truth"));
        }
        for code in [
            branch(256, OR, JZ, 0),
            branch(2, AND, JZ, 0),
            branch(2, OR, OUT, 0),
            branch(2, OR, JZ, 2),
        ] {
            assert!(!code.contains("or al, [esi+0]"), "{code}");
        }
    }

    // SPEC.md §114 – Storleksgranskning och onödig exportkod
    #[test]
    fn stored_float_truth_preserves_numeric_boolean_and_incoming_edges() {
        let compact = |ops: &[u8], entry| {
            let mut row = ops.iter().copied().map(instruction).collect::<Vec<_>>();
            row.push(Inst {
                target: entry,
                ..instruction(JMP)
            });
            let mut out = String::new();
            emit(
                &mut out,
                &[row],
                &mut Pool {
                    countdown: true,
                    precision: Precision::Extended,
                    ..Default::default()
                },
            );
            out
        };
        assert!(compact(&[LOAD, JZ], 0).contains("add eax, eax\n    jz"));
        assert!(compact(&[LOAD, JZ], 1).contains("call vm_truth"));
        assert!(compact(&[LOAD, ABS, JZ], 0).contains("call vm_truth"));
        let ops = [GATE, LOAD, OR, OUT];
        let value = compact(&ops, 0);
        assert!(
            value.contains("or ecx, [frame_gate]\n    setnz al"),
            "{value}"
        );
        assert!(!value.contains("vm_truth"));
        assert!(compact(&ops, 2).contains("call vm_truth"));
        assert!(compact(&[TRIGGER, LOAD, OR, JZ], 0).contains("or ecx, [frame_trigger]\n    jz"));
    }

    // SPEC.md §114 – Storleksgranskning och onödig exportkod
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn stored_float_truth_win32() {
        let row = vec![
            instruction(GATE),
            instruction(LOAD),
            instruction(OR),
            instruction(LOAD),
            Inst {
                target: 7,
                ..instruction(JZ)
            },
            Inst {
                int: true,
                arg: 1,
                ..instruction(INTEGER)
            },
            Inst {
                target: 8,
                ..instruction(JMP)
            },
            Inst {
                int: true,
                ..instruction(INTEGER)
            },
        ];
        let render = |row: Vec<Inst>| {
            let mut body = String::new();
            emit(
                &mut body,
                &[row],
                &mut Pool {
                    countdown: true,
                    precision: Precision::Extended,
                    ..Default::default()
                },
            );
            let asm = format!(
                r#"bits 32
%define SONG_SAMPLES 7
section .data
frame_gate: dd 0
inputs: dd 0, 0x80000000, 1, 0x80000001, 0x7f800000, 0x7fc00000, 0
section .text
_synthen_render:
    mov edx, [esp+4]
    push edi
    push ebx
    push eax
    mov ebx, esp
    mov edi, inputs
.loop:
    cmp edi, inputs+24
    sete byte [frame_gate]
{body}
    fstp dword [edx]
    fstp dword [edx+4]
    add edx, 8
    add edi, 4
    cmp edi, inputs+28
    jb .loop
    pop eax
    pop ebx
    pop edi
    ret
"#
            );
            crate::export::win32::render(&asm)
        };
        let expected = [
            [0.; 2],
            [0.; 2],
            [1.; 2],
            [1.; 2],
            [1.; 2],
            [1.; 2],
            [0., 1.],
        ];
        assert_eq!(render(row.clone()), expected);

        // SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
        // Explicit comparisons consume two extra IR instructions.
        for cmp in [EQ, NE] {
            for bits in [0, (-0.0f32).to_bits()] {
                let mut explicit = row.clone();
                explicit[4].target += 2;
                explicit[6].target += 2;
                explicit.splice(
                    4..4,
                    [
                        Inst {
                            arg: bits,
                            ..instruction(CONST)
                        },
                        instruction(cmp),
                    ],
                );
                let frames = expected.map(|[v, other]| [if cmp == EQ { 1. - v } else { v }, other]);
                assert_eq!(render(explicit), frames);
            }
        }
    }

    // SPEC.md §70.4 – Osignerade byte
    #[test]
    fn shared_integers_use_the_smallest_safe_byte_encoding() {
        for (values, width, load) in [
            ([0i32, 127, 128, 255], 1, "movzx eax, byte [esi+0]"),
            ([-128, -1, 0, 127], 1, "movsx eax, byte [esi+0]"),
            ([-1, 0, 128, 255], 4, "fild dword [esi+0]"),
            ([0, 1, 255, 256], 4, "fild dword [esi+0]"),
        ] {
            let instances = values.map(|value| {
                vec![Inst {
                    int: true,
                    arg: value as u32,
                    ..instruction(INTEGER)
                }]
            });
            let mut out = String::new();
            let args = emit(&mut out, &instances, &mut Pool::default());
            assert!(out.contains(load), "{out}");
            for (row, v) in args.iter().zip(values) {
                assert_eq!(row, &v.to_le_bytes()[..width]);
            }
        }
    }

    // SPEC.md §62.2 – Motorer och export
    #[test]
    fn rounded_copy_preserves_only_a_live_stack_top() {
        let dst = Inst {
            int: true,
            ..instruction(STORE)
        };
        let row = vec![instruction(PICK), instruction(ROUND), dst];
        let direct = assembly(std::slice::from_ref(&row), true);
        assert!(direct.contains("    fist dword [edi+0]"), "{direct}");
        assert!(!direct.contains("fld st0"));
        let mut deep = row.clone();
        deep[0].arg = 1;
        let copy = assembly(&[deep], true);
        assert!(copy.contains("fistp dword [edi+0]"), "{copy}");
        let mut jump = vec![Inst {
            target: 2,
            ..instruction(JMP)
        }];
        jump.extend(row);
        let targeted = assembly(&[jump], true);
        assert!(targeted.contains("fistp dword [edi+0]"), "{targeted}");
        assert!(targeted.contains(".at2:"));
    }

    // SPEC.md §57.3 – Samordnade signalvägar, §57.4 – Verifiering
    #[test]
    fn mixed_outputs_use_only_free_bits_and_short_relative_offsets() {
        for (flags, high) in [(1, 31), (1, 32), (7, 31), (8, 31)] {
            let rows: Vec<_> = (0..12u32)
                .map(|id| {
                    let base = 32 + id;
                    let mut row = vec![];
                    for n in 0..flags {
                        row.push(Inst {
                            arg: u32::from(n == id),
                            ..instruction(INTEGER)
                        });
                        row.push(Inst {
                            target: row.len() + 1,
                            ..instruction(JZ)
                        });
                    }
                    row.extend([
                        Inst {
                            arg: base - 1,
                            ..instruction(LOAD)
                        },
                        Inst {
                            arg: base,
                            ..instruction(LOAD)
                        },
                        instruction(ADD),
                        match id % 3 {
                            0 => instruction(FORWARD),
                            1 => Inst {
                                arg: base - 32,
                                ..instruction(STORE)
                            },
                            _ => Inst {
                                arg: base + high,
                                ..instruction(STORE)
                            },
                        },
                    ]);
                    row
                })
                .collect();
            let mut out = String::new();
            let args = emit(&mut out, &rows, &mut Pool::default());
            assert_eq!(out.contains("test ch, ch"), flags == 8);
            let short = flags == 1 && high == 31;
            assert_eq!(out.contains(".high"), short);
            if short {
                assert!(out.contains("fstp dword [edx-128]"));
                assert!(out.contains("fstp dword [edx+124]"));
                for (id, bytes) in args.iter().enumerate() {
                    assert_eq!(bytes.len(), 2);
                    assert_eq!(bytes[1] & 6, [2, 0, 4][id % 3]);
                }
            }
        }
    }

    // SPEC.md §53.2 – Adressering och säkerhet
    #[test]
    fn base_saves_distinct_addresses_even_at_the_last_slot() {
        let row = |external, first| {
            let load = |arg| Inst {
                arg,
                ..instruction(LOAD)
            };
            let mut body = vec![load(external); 5];
            body.extend([load(first), load(first + 1)]);
            body
        };
        let mut rows = [row(3, 254), row(4, 30)];
        assert!(matches!(base_column(&rows), Some(5 | 6)));
        rows[0][6].op = FORWARD;
        rows[1][6].op = STORE;
        assert_eq!(base_column(&rows), None);
        rows[0].truncate(5);
        rows[1].truncate(5);
        assert_eq!(base_column(&rows), None);
    }

    // SPEC.md §35.3 – Standardoperatorer, §35.6 – Kanalhantering och summering
    #[test]
    fn average_preserves_both_float32_rounds_and_only_fuses_a_fixed_half() {
        let mut code = vec![
            instruction(LEFT),
            instruction(RIGHT),
            instruction(ADD),
            instruction(CONST),
            instruction(MUL),
            instruction(OUT),
        ];
        code[3].arg = 0.5f32.to_bits();
        let mut pool = Pool::default();
        for precision in [Precision::Float32, Precision::Extended] {
            pool.precision = precision;
            let mut out = String::new();
            emit(&mut out, std::slice::from_ref(&code), &mut pool);
            assert!(out.contains("faddp st1, st0"));
            assert!(out.contains("fmul dword [ebx+literal_0-vm_tmp]"));
            assert_eq!(
                out.matches("fstp dword [ebx]").count(),
                if precision == Precision::Float32 {
                    2
                } else {
                    0
                }
            );
        }
        let mut scaled = code.clone();
        scaled[3].arg = 0.25f32.to_bits();
        assert!(assembly(&[code, scaled], false).contains("fmulp st1, st0"));
    }

    // SPEC.md §35.3 – Standardoperatorer, §35.4 – Livslängd över nodgränser
    #[test]
    fn pick_depth_is_part_of_the_routine_and_blocks_literal_elimination() {
        let mut code = vec![
            instruction(CONST),
            instruction(PICK),
            instruction(MUL),
            instruction(DROP),
        ];
        code[0].arg = 1f32.to_bits();
        code[1].arg = 1;
        let text = assembly(&[code], true);
        assert!(text.contains("fld1\n    fld st1\n    fmulp st1, st0"));
        assert!(text.ends_with("fstp st0\n"));
    }

    // SPEC.md §12 – Exportoptimering
    #[test]
    fn compact_rounds_memory_arithmetic_at_store_only_without_intervening_math() {
        let mut code = vec![
            instruction(LOAD),
            instruction(MEMORY + ADD),
            instruction(SKIP),
            instruction(STORE),
        ];
        let scratch = "fstp dword [ebx]";
        let instances = std::slice::from_ref(&code);
        assert!(assembly(instances, false).contains(scratch));
        assert!(!assembly(instances, true).contains(scratch));
        code.insert(3, instruction(SIN));
        assert!(assembly(&[code], true).contains(scratch));
    }
}
