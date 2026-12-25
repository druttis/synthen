//! Specialize only nodes whose inputs and parameters are fixed at export.
use crate::dsp::{Binary, Global, Kind, Op, Program, Value};
use crate::vm::number::Number::{self, Float, Int};

fn constant(ir: &Program, op: &Op, values: &[Option<Number>], rate: f32) -> Option<Number> {
    Some(match *op {
        Op::Integer(x) => Int(x),
        Op::Literal(x) => Float(x),
        Op::Read(s) => {
            let b = &ir.bindings[s.0];
            // Fixed standalone nodes have no incoming modulation cables.
            if b.kind == Kind::Modulation {
                return Some(Float(0.));
            }
            if !matches!(b.kind, Kind::Parameter | Kind::Input) {
                return None;
            }
            b.integer.map_or(Float(b.initial), Int)
        }
        Op::Global(g) => Float(match g {
            Global::SampleRate => rate,
            Global::SamplePeriod => rate.recip(),
            Global::Pi => std::f32::consts::PI,
            Global::Tau => std::f32::consts::TAU,
        }),
        Op::Cast(ty, v) => values[v.0]?.cast(ty),
        Op::Unary(u, v) => values[v.0]?.unary(u),
        Op::Binary(b, x, y) => values[x.0]?.binary(b, values[y.0]?),
        _ => return None,
    })
}

/// Drop known branches and report whether every remaining draw is muted.
/// The caller can erase draws only if this holds for the whole player.
pub(super) fn specialize(ir: &mut Program, rate: f32) -> bool {
    if !ir.ops.iter().any(|op| matches!(op, Op::If(_) | Op::Random)) {
        return true;
    }
    let mut constants = Vec::with_capacity(ir.ops.len());
    let mut keep = Vec::with_capacity(ir.ops.len());
    let mut branches = Vec::new();
    let mut active = true;
    for op in &ir.ops {
        constants.push(constant(ir, op, &constants, rate));
        // A dynamic condition retains both arms and their control instructions.
        let emit = match *op {
            Op::If(test) => {
                let condition = constants[test.0].map(Number::truth);
                branches.push((active, condition));
                active &= condition != Some(false);
                active && condition.is_none()
            }
            Op::Else => {
                let &(outer, condition) = branches.last().expect("paired else");
                active = outer && condition != Some(true);
                active && condition.is_none()
            }
            Op::EndIf => {
                let (outer, condition) = branches.pop().expect("paired if");
                active = outer;
                active && condition.is_none()
            }
            _ => active,
        };
        keep.push(emit);
    }

    // Only the direct product is safe: a random draw is finite and nonnegative.
    // Replace the draw with +0 so multiplication preserves the other zero's sign.
    // Other reachable draws must still see the same generator sequence.
    let mut muted = vec![false; ir.ops.len()];
    for op in &ir.ops {
        if let Op::Binary(Binary::Mul, x, y) = op {
            if constants[y.0] == Some(Float(0.)) {
                muted[x.0] = true;
            }
            if constants[x.0] == Some(Float(0.)) {
                muted[y.0] = true;
            }
        }
    }
    let all_muted = ir
        .ops
        .iter()
        .enumerate()
        .all(|(i, op)| !keep[i] || !matches!(op, Op::Random) || muted[i]);
    compact(ir, keep);
    all_muted
}

// Follow observable writes back through expressions, enclosing blocks and
// persistent slots. Any sample can read a write from a previous sample.
pub(super) fn prune(ir: &mut Program) {
    let mut writers = vec![Vec::new(); ir.bindings.len()];
    let mut parent = vec![None; ir.ops.len()];
    let mut blocks = Vec::new();
    let mut pending = Vec::new();
    let mut draw = false;
    for (i, op) in ir.ops.iter().enumerate() {
        parent[i] = blocks.last().copied();
        match *op {
            Op::Random => draw = true,
            Op::If(_) | Op::Loop(..) => {
                blocks.push(i);
                if draw {
                    pending.push(i);
                    draw = false;
                }
            }
            Op::EndIf | Op::EndLoop => {
                blocks.pop();
            }
            Op::Write(s, _) | Op::SetIndex(s, ..) => {
                writers[s.0].push(i);
                if draw
                    || matches!(
                        ir.bindings[s.0].kind,
                        Kind::Output | Kind::Active | Kind::AudioOutLeft | Kind::AudioOutRight
                    )
                {
                    pending.push(i);
                }
                draw = false;
            }
            _ => {}
        }
    }
    let mut live = vec![false; ir.ops.len()];
    // An unwritten aout still suppresses the fallback to gate.
    let mut used: Vec<_> = ir
        .bindings
        .iter()
        .map(|b| {
            matches!(
                b.kind,
                Kind::Active | Kind::AudioOutLeft | Kind::AudioOutRight
            )
        })
        .collect();
    while let Some(i) = pending.pop() {
        if std::mem::replace(&mut live[i], true) {
            continue;
        }
        pending.extend(parent[i]);
        match ir.ops[i] {
            Op::Read(s) | Op::Index(s, _) => {
                pending.append(&mut writers[s.0]);
                used[s.0] = true;
            }
            Op::Loop(s, _) | Op::Write(s, _) | Op::SetIndex(s, ..) => used[s.0] = true,
            _ => {}
        }
        match ir.ops[i] {
            Op::Unary(_, v) | Op::Cast(_, v) | Op::Write(_, v) | Op::If(v) | Op::Index(_, v) => {
                pending.push(v.0)
            }
            Op::Binary(_, x, y) | Op::SetIndex(_, x, y) => pending.extend([x.0, y.0]),
            _ => {}
        }
    }
    for (i, op) in ir.ops.iter().enumerate() {
        if matches!(op, Op::Else | Op::EndIf | Op::EndLoop) {
            live[i] = live[parent[i].expect("paired block")];
        }
    }
    compact(ir, live);
    let mut slots = Vec::with_capacity(used.len());
    let mut next = 0;
    ir.bindings.retain(|_| {
        let keep = used[slots.len()];
        slots.push(next);
        next += usize::from(keep);
        keep
    });
    for op in &mut ir.ops {
        match op {
            Op::Read(s)
            | Op::Index(s, _)
            | Op::Loop(s, _)
            | Op::Write(s, _)
            | Op::SetIndex(s, ..) => s.0 = slots[s.0],
            _ => {}
        }
    }
}

fn compact(ir: &mut Program, keep: Vec<bool>) {
    if keep.iter().all(|&live| live) {
        return;
    }
    // Values are instruction indices. Rebase operands as the chosen arms
    // are compacted before stereo combining.
    let mut indices = Vec::with_capacity(ir.ops.len());
    let mut next = 0;
    for (i, live) in keep.into_iter().enumerate() {
        indices.push(next);
        if live {
            let remap = |v: &mut Value| v.0 = indices[v.0];
            match &mut ir.ops[i] {
                Op::Unary(_, v)
                | Op::Cast(_, v)
                | Op::Write(_, v)
                | Op::Index(_, v)
                | Op::If(v) => remap(v),
                Op::Binary(_, x, y) | Op::SetIndex(_, x, y) => {
                    remap(x);
                    remap(y);
                }
                Op::Call(_, args) => args.iter_mut().for_each(remap),
                _ => {}
            }
            ir.ops.swap(next, i);
            ir.types.swap(next, i);
            next += 1;
        }
    }
    ir.ops.truncate(next);
    ir.types.truncate(next);
}
