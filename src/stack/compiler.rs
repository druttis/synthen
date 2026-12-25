use super::{Patch, op};
use crate::dsp::{Global, Kind, Op, Program, Type, Value};
use crate::vm::number::Number;

#[derive(Clone, Copy)]
enum Expr {
    Constant(Number),
    Signal(u8),
    Load(u8),
    Unary(u8, Value),
    Binary(u8, Value, Value),
    Effect,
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
    patch.initial.push(initial);
    Ok(id)
}

pub(super) fn emit(patch: &mut Patch, mut ir: Program, rate: f32) -> Result<(), String> {
    use Expr::*;
    if !ir.functions.is_empty() {
        return Err("Functions are not supported yet".into());
    }
    // Multiple audioout declarations are summed in declaration order, even
    // when the user writes them in a different order.
    let ordered = ir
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
    for b in &ir.bindings {
        if b.length.is_some() || b.ty() != Type::Float {
            return Err(format!("Expected scalar float for {}", b.name));
        }
        bindings.push(match b.kind {
            Kind::Local | Kind::State | Kind::Output => Load(allocate(patch, b.initial)?),
            Kind::Input | Kind::Parameter => Constant(Number::Float(b.initial)),
            Kind::AudioInLeft => Signal(op::LEFT),
            Kind::AudioInRight => Signal(op::RIGHT),
            Kind::Gate => Signal(op::GATE),
            Kind::Trigger => Signal(op::TRIGGER),
            Kind::Note => Signal(op::NOTE),
            Kind::Velocity => Signal(op::VELOCITY),
            Kind::AudioOutLeft | Kind::AudioOutRight => Constant(Number::Float(0.)),
            _ => return Err(format!("Unsupported binding {}", b.name)),
        });
    }
    let mut values = Vec::with_capacity(ir.ops.len());
    let mut deferred = Vec::new();
    for (i, inst) in ir.ops.iter().enumerate() {
        let expr = match *inst {
            Op::Literal(x) => Constant(Number::Float(x)),
            Op::Integer(x) => Constant(Number::Int(x)),
            Op::Global(g) => Constant(Number::Float(match g {
                Global::SampleRate => rate,
                Global::SamplePeriod => rate.recip(),
                Global::Pi => std::f32::consts::PI,
                Global::Tau => std::f32::consts::TAU,
            })),
            Op::Read(s) => bindings[s.0],
            Op::Cast(ty, v) => match values[v.0] {
                Constant(x) => Constant(x.cast(ty)),
                _ => return Err("Dynamic casts are not supported yet".into()),
            },
            Op::Unary(u, v) => match values[v.0] {
                Constant(x) => Constant(x.unary(u)),
                _ => Unary(
                    match u {
                        crate::dsp::Unary::Neg => op::NEG,
                        crate::dsp::Unary::Sin => op::SIN,
                        crate::dsp::Unary::Abs => op::ABS,
                        crate::dsp::Unary::Floor => op::FLOOR,
                        crate::dsp::Unary::Fract => op::FRACT,
                        crate::dsp::Unary::Exp2 => op::EXP2,
                        _ => return Err("Unsupported unary operation".into()),
                    },
                    v,
                ),
            },
            Op::Binary(b, l, r) => match (values[l.0], values[r.0]) {
                (Constant(x), Constant(y)) => Constant(x.binary(b, y)),
                _ => Binary(
                    match b {
                        crate::dsp::Binary::Add => op::ADD,
                        crate::dsp::Binary::Sub => op::SUB,
                        crate::dsp::Binary::Mul => op::MUL,
                        crate::dsp::Binary::Div => op::DIV,
                        crate::dsp::Binary::Min => op::MIN,
                        crate::dsp::Binary::Max => op::MAX,
                        _ => return Err("Unsupported binary operation".into()),
                    },
                    l,
                    r,
                ),
            },
            Op::Write(s, v) => {
                let slot = s.0;
                let output = channel(ir.bindings[slot].kind);
                let final_write = last_write[slot] == Some(i);
                let read_again = last_read[slot].is_some_and(|j| j > i);
                if let Some(ch) = output
                    && !ordered
                    && !read_again
                {
                    if final_write {
                        expression(patch, &values, v)?;
                        patch
                            .code
                            .extend([op::OUT, if stereo == Some(i) { 2 } else { ch }]);
                    }
                } else {
                    // A read of an audio output before its first assignment
                    // already resolved to zero, not last sample's value.
                    let id = match bindings[slot] {
                        Load(id) => id,
                        _ => allocate(patch, 0.)?,
                    };
                    bindings[slot] = Load(id);
                    expression(patch, &values, v)?;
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
    Ok(())
}

// Explicit postorder walk avoids Rust recursion on long left-associated sums.
fn expression(patch: &mut Patch, values: &[Expr], root: Value) -> Result<(), String> {
    enum Task {
        Visit(Value),
        Apply(u8, usize),
    }
    use Task::*;
    let mut pending = vec![Visit(root)];
    let mut depth = 0;
    while let Some(task) = pending.pop() {
        match task {
            Apply(op, pops) => {
                patch.code.push(op);
                depth -= pops;
                continue;
            }
            Visit(v) => match values[v.0] {
                Expr::Constant(n) => {
                    let value = n.float();
                    let raw = (value * 128.) as u8;
                    if raw < 128 && (f32::from(raw) / 128.).to_bits() == value.to_bits() {
                        patch.code.extend([op::PUSH, raw]);
                    } else {
                        patch.code.push(op::CONST);
                        patch.code.extend(value.to_le_bytes());
                    }
                }
                Expr::Signal(op) => patch.code.push(op),
                Expr::Load(i) => patch.code.extend([op::LOAD, i]),
                Expr::Unary(op, x) => {
                    pending.extend([Apply(op, 0), Visit(x)]);
                    continue;
                }
                Expr::Binary(op, l, r) => {
                    pending.extend([Apply(op, 1), Visit(r), Visit(l)]);
                    continue;
                }
                Expr::Effect => unreachable!(),
            },
        }
        depth += 1;
        if depth > 8 {
            return Err("Expression exceeds eight stack values".into());
        }
        patch.depth = patch.depth.max(depth);
    }
    debug_assert_eq!(depth, 1);
    Ok(())
}
