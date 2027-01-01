use super::{Patch, op};
use crate::dsp::{Binary as B, Globals, Kind, Op, Program, ScriptVisitor, Type, Unary as U, Value};
use crate::vm::number::Number;

#[derive(Clone, Copy)]
enum Expr {
    Constant(Number),
    Signal(u8),
    FxWord(u16),
    Transport(u8),
    Random,
    Load(u8),
    Project(u16),
    Array(ArrayId),
    Index(ArrayId, Value),
    Unary(u8, Value),
    Binary(u8, Value, Value),
    Effect,
}

#[derive(Clone, Copy)]
enum ArrayId {
    Voice(u8),
    Project(u16),
}

impl ArrayId {
    fn emit(self, code: &mut Vec<u8>, write: bool) {
        match self {
            Self::Voice(id) => code.extend([if write { op::SET_INDEX } else { op::INDEX }, id]),
            Self::Project(id) => {
                code.push(if write {
                    op::PROJECT_SET_INDEX
                } else {
                    op::PROJECT_INDEX
                });
                code.extend(id.to_le_bytes());
            }
        }
    }
}

fn channel(kind: Kind) -> Option<u8> {
    match kind {
        Kind::AudioOutLeft => Some(0),
        Kind::AudioOutRight => Some(1),
        _ => None,
    }
}

// Replace the common terminal pair "left = ...; right = left;" by a
// single send. No later read can observe the omitted assignment.
fn combine_stereo(ir: &mut Program) -> Option<usize> {
    if let [.., Op::Write(a, _), Op::Read(b), Op::Write(c, v)] = ir.ops.as_slice()
        && a == b
        && v.0 == ir.ops.len() - 2
        && channel(ir.bindings[a.0].kind) == Some(0)
        && channel(ir.bindings[c.0].kind) == Some(1)
    {
        let index = ir.ops.len() - 3;
        ir.ops.truncate(index + 1);
        Some(index)
    } else {
        None
    }
}

fn allocate(patch: &mut Patch, initial: f32) -> Result<u8, String> {
    let id = u8::try_from(patch.initial.len()).map_err(|_| "More than 256 voice slots")?;
    patch.initial.push(Number::Float(initial));
    Ok(id)
}

// Branch operands are distances from the end of the instruction. Record
// the operand position so a nested branch can be patched independently.
fn branch(code: &mut Vec<u8>, opcode: u8) -> usize {
    code.extend([opcode, 0, 0]);
    code.len() - 2
}

fn resolve(code: &mut [u8], operand: usize) -> Result<(), String> {
    let delta =
        u16::try_from(code.len() - (operand + 2)).map_err(|_| "Branch exceeds 65535 bytes")?;
    code[operand..operand + 2].copy_from_slice(&delta.to_le_bytes());
    Ok(())
}

type Ports = std::collections::BTreeMap<usize, u8>;

pub(super) fn graph(
    patch: &mut Patch,
    nodes: Vec<crate::vm::StackNode>,
    globals: Globals,
) -> Result<(), String> {
    if nodes.is_empty() {
        return Err("Expected at least one DSP node".into());
    }
    // Reserve all outputs first. A back edge then reads the old slot before
    // the producer has run, while a forward edge reads the current sample.
    let mut ports = vec![Ports::new(); nodes.len()];
    let mut global_outputs = 0;
    for node in &nodes {
        for (binding, b) in node.program.bindings.iter().enumerate() {
            if b.kind == Kind::Output {
                let id = allocate(patch, b.initial)?;
                ports[node.index].insert(binding, id);
                patch.outputs.push((node.index, b.name.clone(), id));
            }
        }
        if node.global {
            global_outputs = patch.initial.len();
        }
    }
    let mut shared = vec![false; global_outputs];
    for node in nodes {
        let index = node.index;
        for (input, wires) in node.inputs {
            if !node.global && global_outputs != 0 {
                for &(from, out) in &wires {
                    if let Some(flag) = shared.get_mut(ports[from][&out] as usize) {
                        *flag = true;
                    }
                }
            }
            // A single external source stays unchanged during this node.
            // A self-loop must be sampled before any output can be written.
            let port = if let [(from, out)] = wires.as_slice()
                && *from != index
            {
                ports[*from][out]
            } else {
                let id = allocate(patch, 0.)?;
                for (i, (from, out)) in wires.into_iter().enumerate() {
                    patch.code.extend([op::LOAD, ports[from][&out]]);
                    if i != 0 {
                        patch.code.push(op::ADD);
                    }
                    patch.depth = patch.depth.max(if i == 0 { 1 } else { 2 });
                }
                patch.code.extend([op::STORE, id]);
                id
            };
            ports[index].insert(input, port);
        }
        for (slot, binding) in node.program.bindings.iter().enumerate() {
            let signal = match binding.name.as_str() {
                "@frame:note" => op::NOTE,
                "@frame:gate" => op::GATE,
                "@frame:trigger" => op::TRIGGER,
                _ => continue,
            };
            let id = allocate(patch, 0.)?;
            ports[index].insert(slot, id);
            patch.code.extend([signal, op::STORE, id]);
            patch.depth = patch.depth.max(1);
        }
        patch.routing_ends.push(patch.code.len());
        let label = node.program.label.clone();
        ScriptToAsmVisitor {
            patch,
            globals,
            ports: &ports[index],
            node: index,
            selected: node.selected,
        }
        .visit_script(&node.program)
        .map_err(|e| format!("Node {}: {e}", index + 1))?;
        patch.bodies.push((patch.code.len(), label));
        if node.global {
            patch.global_nodes += 1;
            patch.global_end = patch.code.len();
            patch.global_arrays = patch.arrays.len();
        }
    }
    patch.global_slots = shared
        .into_iter()
        .enumerate()
        .filter_map(|(slot, used)| used.then_some(slot as u8))
        .collect();
    Ok(())
}

/// Lower a bound script to the stack operations shared by x87 code families.
/// The final emitter can select operands only after all instances are known.
struct ScriptToAsmVisitor<'a> {
    patch: &'a mut Patch,
    globals: Globals,
    ports: &'a Ports,
    node: usize,
    selected: bool,
}

impl ScriptVisitor for ScriptToAsmVisitor<'_> {
    type Output = Result<(), String>;

    fn visit_script(&mut self, program: &Program) -> Self::Output {
        emit(
            self.patch,
            program.clone(),
            self.globals,
            self.ports,
            self.node,
            self.selected,
        )
    }
}

fn emit(
    patch: &mut Patch,
    mut ir: Program,
    globals: Globals,
    ports: &Ports,
    node: usize,
    selected: bool,
) -> Result<(), String> {
    use Expr::*;
    let shared = patch
        .shared_nodes
        .get(patch.bodies.len())
        .copied()
        .unwrap_or(false);
    if !ir.functions.is_empty() {
        super::functions::expand(&mut ir)?;
    }
    // Multiple audioout declarations are summed in declaration order, even
    // when the user writes them in a different order.
    let conditional = ir
        .ops
        .iter()
        .any(|op| matches!(op, Op::If(_) | Op::Loop(..)));
    let ordered = conditional
        || ir
            .bindings
            .iter()
            .filter(|b| b.kind == Kind::AudioOutLeft)
            .count()
            > 1;
    let mut last_write = vec![None; ir.bindings.len()];
    let mut last_read = last_write.clone();
    // Find final writes before combining, so overwritten right-channel
    // assignments do not turn into additional sends.
    for (i, op) in ir.ops.iter().enumerate() {
        if let Op::Write(s, _) = op {
            last_write[s.0] = Some(i);
        }
    }
    let stereo = if ordered {
        None
    } else {
        combine_stereo(&mut ir)
    };
    for (i, op) in ir.ops.iter().enumerate() {
        if let Op::Read(s) = op {
            last_read[s.0] = Some(i);
        }
    }
    let mut bindings = Vec::new();
    for (index, b) in ir.bindings.iter().enumerate() {
        if b.name == super::fold::DISCARD {
            bindings.push(Effect);
            continue;
        }
        if let Some(offset) = b.project_offset() {
            let id = match patch
                .project_slots
                .iter()
                .position(|slot| slot.offset == offset)
            {
                Some(id) => id,
                None => {
                    let id = patch.project_slots.len();
                    patch.project_slots.push(super::ProjectSlot {
                        offset,
                        table: b.table.clone(),
                        accum: b.is_accum(),
                        len: b.length.unwrap_or(1),
                        integer: b.integer.is_some(),
                        bits: b.integer.map_or_else(|| b.initial.to_bits(), |n| n as u32),
                    });
                    id
                }
            };
            let id = u16::try_from(id).map_err(|_| "Too many project variables")?;
            bindings.push(if b.length.is_some() {
                Array(ArrayId::Project(id))
            } else {
                Project(id)
            });
            continue;
        }
        if let Some(len) = b.length {
            let id = u8::try_from(patch.arrays.len()).map_err(|_| "More than 256 arrays")?;
            patch
                .arrays
                .push((len, b.integer.map_or(Number::Float(b.initial), Number::Int)));
            bindings.push(Array(ArrayId::Voice(id)));
            continue;
        }
        if let Some(&slot) = ports.get(&index) {
            bindings.push(Load(slot));
            continue;
        }
        bindings.push(match b.kind {
            Kind::Counter | Kind::Local | Kind::Output => {
                let id = allocate(patch, b.initial)?;
                if let Some(value) = b.integer {
                    patch.initial[id as usize] = Number::Int(value);
                }
                Load(id)
            }
            Kind::Active => {
                let id = allocate(patch, 0.)?;
                if selected {
                    patch.active_slots.push(id);
                }
                patch.code.extend([op::ZERO, op::STORE, id]);
                patch.depth = patch.depth.max(1);
                Load(id)
            }
            Kind::Parameter if shared => Constant(Number::input(b.control.as_ref(), b.initial)),
            Kind::Parameter => {
                let id = allocate(patch, b.initial)?;
                patch.initial[id as usize] = Number::input(b.control.as_ref(), b.initial);
                patch.inputs.push(super::Input {
                    node,
                    name: b.name.clone(),
                    slot: id,
                    control: b.control.clone(),
                });
                Load(id)
            }
            // A branch may skip every write or read the other arm's output.
            // Start the sample with zero and send once after the join.
            Kind::AudioOutLeft | Kind::AudioOutRight
                if conditional && last_write[index].is_some() =>
            {
                let id = allocate(patch, 0.)?;
                patch.code.extend([op::ZERO, op::STORE, id]);
                patch.depth = patch.depth.max(1);
                Load(id)
            }
            // The common routine uses a LOAD for a port wired on some rows only.
            Kind::Input if shared => Load(allocate(patch, b.initial)?),
            Kind::Input => Constant(Number::Float(b.initial)),
            Kind::AudioInLeft => Signal(op::LEFT),
            Kind::AudioInRight => Signal(op::RIGHT),
            Kind::FxIn(offset) => FxWord(offset),
            Kind::Transport(slot) => Transport(slot),
            Kind::LastVoiceLeft => Signal(op::LAST_VOICE_L),
            Kind::LastVoiceRight => Signal(op::LAST_VOICE_R),
            Kind::LastTrackLeft => Signal(op::LAST_TRACK_L),
            Kind::LastTrackRight => Signal(op::LAST_TRACK_R),
            Kind::LastFxLeft => Signal(op::LAST_FX_L),
            Kind::LastFxRight => Signal(op::LAST_FX_R),
            Kind::Gate => Signal(op::GATE),
            Kind::Trigger => Signal(op::TRIGGER),
            Kind::Note => Signal(op::NOTE),
            Kind::Velocity => Signal(op::VELOCITY),
            Kind::AudioOutLeft | Kind::AudioOutRight => Constant(Number::Float(0.)),
        });
    }
    // Keep ownership in DSP binding order even though feedback outputs
    // were allocated before any node ran. Mixed input defaults and cable
    // snapshots are invocation-specific, outside the private block.
    let mut private = Vec::new();
    let mut outputs = Vec::new();
    for (binding, expr) in ir.bindings.iter().zip(&bindings) {
        if let Load(id) = *expr {
            match binding.kind {
                Kind::Input => (),
                Kind::Output => outputs.push(id),
                _ => private.push(id),
            }
        }
    }
    let scratch_start = patch.initial.len();
    let varying_literals = shared
        && (ir.bindings.iter().any(|b| b.kind == Kind::Parameter)
            || ir.ops.iter().any(|op| matches!(op, Op::Global(_))));
    let mut values = Vec::with_capacity(ir.ops.len());
    let mut deferred = Vec::new();
    let mut branches = Vec::new();
    let mut has_draw = false;
    let mut loops = Vec::new();
    let mut destinations = vec![false; ir.ops.len()];
    for op in &ir.ops {
        if let Op::SetIndex(_, x, _) = op {
            destinations[x.0] = true;
        }
    }
    // Inlined functions in the RHS may start another compound assignment.
    // Recycle a slot only after its own SET_INDEX has consumed it.
    let mut saved_indices = vec![None; ir.ops.len()];
    let mut free_indices = Vec::new();
    for (i, inst) in ir.ops.iter().enumerate() {
        let expr = match *inst {
            Op::Random => {
                patch.uses_random = true;
                has_draw = true;
                Random
            }
            Op::Literal(x) => Constant(Number::Float(x)),
            Op::Integer(x) => Constant(Number::Int(x)),
            Op::Global(g) => Constant(Number::Float(globals.get(g))),
            Op::Read(s) => bindings[s.0],
            Op::Cast(ty, v) => match values[v.0] {
                Constant(x) => Constant(x.cast(ty)),
                _ => Unary(
                    if ty == Type::Int {
                        op::TO_INT
                    } else {
                        op::TO_FLOAT
                    },
                    v,
                ),
            },
            Op::Unary(u, v) => match values[v.0] {
                Constant(x) => Constant(x.unary(u)),
                _ => Unary(
                    match u {
                        U::Neg => op::NEG,
                        U::Sin => op::SIN,
                        U::Abs => op::ABS,
                        U::Floor => op::FLOOR,
                        U::Round => op::ROUND,
                        U::Ceil => op::CEIL,
                        U::Fract => op::FRACT,
                        U::AFract => op::AFRACT,
                        U::PhaseFloat => op::PHASE_FLOAT,
                        U::PhaseSin => op::PHASE_SIN,
                        U::PhaseSaw => op::PHASE_SAW,
                        U::PhaseSquare => op::PHASE_SQUARE,
                        U::PhaseTri => op::PHASE_TRI,
                        U::Exp2 => op::EXP2,
                        U::Not => op::NOT,
                    },
                    v,
                ),
            },
            Op::Binary(b, l, r) => match (values[l.0], values[r.0]) {
                (Constant(x), Constant(y)) => Constant(x.binary(b, y)),
                (phase, Constant(delta))
                    if !varying_literals && b == B::PhaseAdd && delta.float().fract() == 0.0 =>
                {
                    phase
                }
                _ => Binary(
                    match b {
                        B::Add => op::ADD,
                        B::Sub => op::SUB,
                        B::Mul => op::MUL,
                        B::Div => op::DIV,
                        B::Min => op::MIN,
                        B::Max => op::MAX,
                        B::PhaseAdd => op::PHASE_ADD,
                        B::Lt => op::LT,
                        B::Le => op::LE,
                        B::Gt => op::GT,
                        B::Ge => op::GE,
                        B::Eq => op::EQ,
                        B::Ne => op::NE,
                        B::And => op::AND,
                        B::Or => op::OR,
                    },
                    l,
                    r,
                ),
            },
            Op::Index(s, x) => {
                let Array(id) = bindings[s.0] else {
                    unreachable!()
                };
                // Compound assignments share the index between read and write.
                // Save it once, including any random draws, before the RHS.
                if destinations[x.0] && !matches!(values[x.0], Constant(_) | Load(_)) {
                    let slot = match free_indices.pop() {
                        Some(slot) => slot,
                        None => {
                            let slot = allocate(patch, 0.)?;
                            patch.initial[slot as usize] = Number::Int(0);
                            slot
                        }
                    };
                    expression(patch, &values, x);
                    patch.code.extend([op::STORE, slot]);
                    saved_indices[x.0] = Some(slot);
                    values[x.0] = Load(slot);
                }
                Index(id, x)
            }
            Op::SetIndex(s, x, v) => {
                let Array(id) = bindings[s.0] else {
                    unreachable!()
                };
                expression(patch, &values, x);
                expression_at(patch, &values, v, 1);
                id.emit(&mut patch.code, true);
                if let Some(slot) = saved_indices[x.0].take() {
                    free_indices.push(slot);
                }
                Effect
            }
            Op::Loop(s, count) => {
                let Load(slot) = bindings[s.0] else {
                    unreachable!()
                };
                let start = if count == 0 {
                    branch(&mut patch.code, op::JMP)
                } else {
                    patch.code.push(op::INTEGER);
                    patch.code.extend(0i32.to_le_bytes());
                    patch.code.extend([op::STORE, slot]);
                    patch.depth = patch.depth.max(1);
                    patch.code.len()
                };
                loops.push((start, slot, count));
                Effect
            }
            Op::EndLoop => {
                let (start, slot, count) = loops.pop().expect("paired loop");
                if count == 0 {
                    resolve(&mut patch.code, start)?;
                } else {
                    patch.code.extend([op::NEXT, slot]);
                    patch.code.extend(count.to_le_bytes());
                    let distance = u16::try_from(patch.code.len() + 2 - start)
                        .map_err(|_| "Loop exceeds 65535 bytes")?;
                    patch.code.extend(distance.to_le_bytes());
                }
                Effect
            }
            Op::If(test) => {
                expression(patch, &values, test);
                branches.push(branch(&mut patch.code, op::JZ));
                Effect
            }
            Op::Else => {
                let skip_else = branch(&mut patch.code, op::JMP);
                resolve(&mut patch.code, branches.pop().expect("paired if"))?;
                branches.push(skip_else);
                Effect
            }
            Op::EndIf => {
                resolve(&mut patch.code, branches.pop().expect("paired branch"))?;
                Effect
            }
            Op::Write(s, v) => {
                let slot = s.0;
                let output = channel(ir.bindings[slot].kind);
                let final_write = last_write[slot] == Some(i);
                let read_again = last_read[slot].is_some_and(|j| j > i);
                if ir.bindings[slot].name == super::fold::DISCARD {
                    expression(patch, &values, v);
                    patch.code.push(op::DROP);
                } else if let Project(id) = bindings[slot] {
                    expression(patch, &values, v);
                    patch.code.push(op::PROJECT_STORE);
                    patch.code.extend(id.to_le_bytes());
                } else if let Some(ch) = output
                    && !ordered
                    && !read_again
                {
                    if final_write {
                        expression(patch, &values, v);
                        patch
                            .code
                            .extend([op::OUT, if stereo == Some(i) { 2 } else { ch }]);
                    } else if has_draw {
                        // A discarded assignment can still advance the player's RNG.
                        expression(patch, &values, v);
                        patch.code.push(op::DROP);
                    }
                } else {
                    // A read of an audio output before its first assignment
                    // already resolved to zero, not last sample's value.
                    let id = match bindings[slot] {
                        Load(id) => id,
                        _ => allocate(patch, 0.)?,
                    };
                    bindings[slot] = Load(id);
                    expression(patch, &values, v);
                    patch.code.extend([op::STORE, id]);
                    if let Some(ch) = output
                        && final_write
                    {
                        deferred.push((slot, id, ch));
                    }
                }
                Effect
            }
            _ => return Err(format!("Unsupported DSP instruction {inst:?}")),
        };
        values.push(expr);
    }
    deferred.sort_unstable();
    for (_, id, ch) in deferred {
        patch.code.extend([op::LOAD, id, op::OUT, ch]);
    }
    private.extend((scratch_start..patch.initial.len()).map(|slot| slot as u8));
    // Stack forwarding can remove an output. Put outputs last so it
    // never shifts persistent variables or loop counters.
    private.extend(outputs);
    patch.private_slots.push(private);
    Ok(())
}

// Explicit postorder walk avoids Rust recursion on long left-associated sums.
fn expression(patch: &mut Patch, values: &[Expr], root: Value) {
    expression_at(patch, values, root, 0)
}

fn expression_at(patch: &mut Patch, values: &[Expr], root: Value, base: usize) {
    enum Task {
        ReadIndex(ArrayId),
        Visit(Value),
        Apply(u8, usize),
    }
    use Task::*;
    let mut pending = vec![Visit(root)];
    let mut depth = base;
    while let Some(task) = pending.pop() {
        match task {
            ReadIndex(id) => {
                id.emit(&mut patch.code, false);
                continue;
            }
            Apply(op, pops) => {
                patch.code.push(op);
                depth -= pops;
                continue;
            }
            Visit(v) => match values[v.0] {
                Expr::Constant(Number::Int(n)) => {
                    patch.code.push(op::INTEGER);
                    patch.code.extend(n.to_le_bytes());
                }
                Expr::Constant(Number::Float(value)) => match value.to_bits() {
                    0 => patch.code.push(op::ZERO),
                    0x3f80_0000 => patch.code.push(op::ONE),
                    bits => match super::normalized(bits) {
                        Some(raw) => patch.code.extend([op::NCONST, raw]),
                        None => {
                            patch.code.push(op::CONST);
                            patch.code.extend(bits.to_le_bytes());
                        }
                    },
                },
                Expr::Random => patch.code.push(op::RANDOM),
                Expr::Signal(op) => {
                    match op {
                        op::LAST_VOICE_L | op::LAST_VOICE_R => patch.reads.voice = true,
                        op::LAST_TRACK_L | op::LAST_TRACK_R => patch.reads.track = true,
                        op::LAST_FX_L | op::LAST_FX_R => patch.reads.fx = true,
                        _ => {}
                    }
                    patch.code.push(op);
                }
                Expr::Load(i) => patch.code.extend([op::LOAD, i]),
                Expr::Transport(slot) => patch.code.extend([op::TRANSPORT, slot]),
                Expr::FxWord(offset) => {
                    patch.code.push(op::FX_READ);
                    patch.code.extend(offset.to_le_bytes());
                }
                Expr::Project(id) => {
                    patch.code.push(op::PROJECT_LOAD);
                    patch.code.extend(id.to_le_bytes());
                }
                Expr::Unary(op, x) => {
                    pending.extend([Apply(op, 0), Visit(x)]);
                    continue;
                }
                Expr::Binary(op, l, r) => {
                    pending.extend([Apply(op, 1), Visit(r), Visit(l)]);
                    continue;
                }
                Expr::Index(id, x) => {
                    pending.extend([ReadIndex(id), Visit(x)]);
                    continue;
                }
                Expr::Array(_) | Expr::Effect => unreachable!(),
            },
        }
        depth += 1;
        patch.depth = patch.depth.max(depth);
    }
    debug_assert_eq!(depth, base + 1);
}
