//! Specialize complete fixed patches, preserving the original graph schedule.
use crate::dsp::{Binary, Globals, Kind, Op, Program, Type, Value};
use crate::vm::StackNode;
use crate::vm::number::Number::{self, Float, Int};
use std::collections::{BTreeMap, BTreeSet};

// Unspellable in source. Only used for discarded expressions with RNG effects.
pub(super) const DISCARD: &str = "@discard";

type Signals = BTreeMap<usize, f32>;

pub(super) fn freeze(
    nodes: &mut [StackNode],
    globals: Globals,
    controls: &[(usize, &str, f32)],
    keep_outputs: bool,
    keep_random: bool,
) -> Result<(), String> {
    // The graph is in execution order but controls and cables use designer indices.
    let mut order = vec![0; nodes.len()];
    for (pos, node) in nodes.iter().enumerate() {
        order[node.index] = pos;
    }
    for &(id, name, value) in controls {
        let pos = *order.get(id).ok_or("Unknown control node")?;
        let binding = nodes[pos]
            .program
            .bindings
            .iter_mut()
            .find(|b| matches!(b.kind, Kind::Parameter | Kind::Modulation) && b.name == name)
            .ok_or("Unknown control")?;
        binding.initial = value;
    }
    let mut all_muted = !keep_random;
    // Publish values only after the producer runs. Self and backward edges
    // must read the previous sample, including the initial zero.
    let mut outputs = vec![Signals::new(); nodes.len()];
    for node in &mut *nodes {
        inline_controls(node, &outputs);
        all_muted &= specialize(&mut node.program, globals, &mut outputs[node.index], false)?;
    }
    for node in &mut *nodes {
        if all_muted {
            for op in &mut node.program.ops {
                if matches!(op, Op::Random) {
                    *op = Op::Literal(0.);
                }
            }
        }
        super::functions::expand(&mut node.program)?;
    }
    prune(nodes, &order, keep_outputs);
    Ok(())
}

/// Revisit an already frozen graph. Its modin bindings are now plain inputs
/// followed by a multiply, and any remaining random draws must stay live.
pub(super) fn fold_signals(
    nodes: &mut [StackNode],
    globals: Globals,
    keep_outputs: bool,
    constants: &BTreeMap<String, u32>,
) -> Option<()> {
    let mut order = vec![0; nodes.len()];
    let mut outputs = vec![Signals::new(); nodes.len()];
    let mut changed = false;
    for (pos, node) in nodes.iter_mut().enumerate() {
        order[node.index] = pos;
        let ir = &mut node.program;
        for op in &mut ir.ops {
            if let Op::Read(slot) = op
                && let binding = &ir.bindings[slot.0]
                && binding.kind == Kind::GlobalIn
                && let Some(&bits) = constants.get(&binding.name)
            {
                *op = Op::Literal(f32::from_bits(bits));
                changed = true;
            }
        }
        inline_controls(node, &outputs);
        specialize(&mut node.program, globals, &mut outputs[node.index], true).ok()?;
    }
    if !changed {
        return None;
    }
    prune(nodes, &order, keep_outputs);
    Some(())
}

// Never regroup a partially dynamic sum. Starting with the first cable
// also preserves the sign of a single negative zero.
fn fixed_sum(wires: &[(usize, usize)], outputs: &[Signals]) -> Option<f32> {
    let mut values = wires
        .iter()
        .map(|&(from, slot)| outputs[from].get(&slot).copied());
    let first = values.next()??;
    values.try_fold(first, |sum, next| Some(sum + next?))
}

fn inline_controls(node: &mut StackNode, outputs: &[Signals]) {
    let fixed: Signals = node
        .inputs
        .iter()
        .filter_map(|(&port, wires)| fixed_sum(wires, outputs).map(|sum| (port, sum)))
        .collect();
    let ir = &mut node.program;
    let mut indices = Vec::with_capacity(ir.ops.len());
    let ops = std::mem::take(&mut ir.ops);
    let types = std::mem::take(&mut ir.types);
    for (mut op, ty) in ops.into_iter().zip(types) {
        remap(&mut op, &indices);
        if let Op::Read(slot) = op {
            let b = &ir.bindings[slot.0];
            let literal = || match Number::input(b.control.as_ref(), b.initial) {
                Float(x) => Op::Literal(x),
                Int(n) => Op::Integer(n),
            };
            op = match b.kind {
                Kind::Parameter => literal(),
                Kind::Modulation | Kind::Input if !node.inputs.contains_key(&slot.0) => {
                    Op::Literal(0.)
                }
                Kind::Input => fixed.get(&slot.0).copied().map_or(op, Op::Literal),
                Kind::Modulation => {
                    let i = ir.ops.len();
                    let signal = fixed.get(&slot.0).copied().map_or(op, Op::Literal);
                    ir.ops.extend([signal, literal()]);
                    ir.types.extend([Some(Type::Float); 2]);
                    Op::Binary(Binary::Mul, Value(i), Value(i + 1))
                }
                _ => op,
            };
        }
        indices.push(ir.ops.len());
        ir.ops.push(op);
        ir.types.push(ty);
    }
    for binding in &mut ir.bindings {
        if binding.kind == Kind::Modulation {
            binding.kind = Kind::Input;
        }
    }
}

fn constant(op: &Op, values: &[Option<Number>], globals: Globals) -> Option<Number> {
    Some(match *op {
        Op::Integer(x) => Int(x),
        Op::Literal(x) => Float(x),
        Op::Global(g) => Float(globals.get(g)),
        Op::Cast(ty, v) => values[v.0]?.cast(ty),
        Op::Unary(u, v) => values[v.0]?.unary(u),
        Op::Binary(b, x, y) => values[x.0]?.binary(b, values[y.0]?),
        _ => return None,
    })
}

/// Drop known branches and report whether every remaining draw is muted.
/// The caller can erase draws only if this holds for the whole player.
fn specialize(
    ir: &mut Program,
    globals: Globals,
    outputs: &mut Signals,
    exact: bool,
) -> Result<bool, &'static str> {
    let mut constants = Vec::with_capacity(ir.ops.len());
    let mut keep = Vec::with_capacity(ir.ops.len());
    let mut branches = Vec::new();
    let mut active = true;
    for op in &ir.ops {
        let value = constant(op, &constants, globals);
        // The original x87 player would evaluate these at runtime. Host
        // transcendentals, NaN payloads and signed-zero ties need not agree
        // bit for bit. Do not reject operations in a proven dead branch.
        if exact
            && active
            && let Some(Float(x)) = value
        {
            use crate::dsp::Unary;
            if !x.is_finite()
                || matches!(op, Op::Unary(Unary::Sin | Unary::PhaseSin | Unary::Exp2, _))
                || (x == 0. && matches!(op, Op::Binary(Binary::Min | Binary::Max, ..)))
            {
                return Err("Cannot prove exact x87 constant");
            }
        }
        constants.push(value);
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

    // Only the last surviving write determines what later nodes can read.
    // A write inside a dynamic branch or loop invalidates an earlier fact.
    let mut depth = 0usize;
    for (op, &retained) in ir.ops.iter().zip(&keep) {
        if !retained {
            continue;
        }
        match *op {
            Op::If(_) | Op::Loop(..) => depth += 1,
            Op::EndIf | Op::EndLoop => depth -= 1,
            Op::Write(slot, value) if ir.bindings[slot.0].kind == Kind::Output => {
                if depth == 0
                    && let Some(number) = constants[value.0]
                {
                    outputs.insert(slot.0, number.float());
                } else {
                    outputs.remove(&slot.0);
                }
            }
            _ => {}
        }
    }

    // A signed draw times zero can produce either sign of zero. Only
    // erase it where every consumer discards that sign (e.g. phaseadd).
    let mut muted = vec![false; ir.ops.len()];
    if ir.ops.iter().any(|op| matches!(op, Op::Random)) {
        let safe = zero_sign_unused(ir, &constants);
        for (i, op) in ir.ops.iter().enumerate() {
            if safe[i]
                && let Op::Binary(Binary::Mul, x, y) = op
            {
                if constants[y.0] == Some(Float(0.)) {
                    muted[x.0] = true;
                }
                if constants[x.0] == Some(Float(0.)) {
                    muted[y.0] = true;
                }
            }
        }
    }
    let all_muted = ir
        .ops
        .iter()
        .enumerate()
        .all(|(i, op)| !keep[i] || !matches!(op, Op::Random) || muted[i]);
    compact(ir, keep);
    Ok(all_muted)
}

// A slot may be read on a later sample or in another branch. Require
// every read to be sign-insensitive, and never assume this for a cable.
fn zero_sign_unused(ir: &Program, constants: &[Option<Number>]) -> Vec<bool> {
    let mut safe = vec![true; ir.ops.len()];
    for op in &ir.ops {
        match *op {
            Op::Binary(Binary::PhaseAdd, _, _) | Op::If(_) => {}
            Op::Binary(Binary::Add, x, y) => {
                // Adding either signed zero to a nonzero constant is identical.
                safe[x.0] &= constants[y.0].is_some_and(|n| n.float() != 0.);
                safe[y.0] &= constants[x.0].is_some_and(|n| n.float() != 0.);
            }
            Op::Binary(_, x, y) | Op::SetIndex(_, x, y) => {
                safe[x.0] = false;
                safe[y.0] = false;
            }
            Op::Call(_, ref args) => {
                for arg in args {
                    safe[arg.0] = false;
                }
            }
            Op::Unary(_, x) | Op::Index(_, x) | Op::Cast(_, x) => safe[x.0] = false,
            Op::Write(_, x) => safe[x.0] = false,
            _ => {}
        }
    }
    let mut slots: Vec<_> = ir
        .bindings
        .iter()
        .map(|b| b.project_offset().is_none() && !matches!(b.kind, Kind::Output | Kind::GlobalOut))
        .collect();
    // A top-level assignment kills the previous sign. In loops a read
    // can also see a later write from the previous iteration.
    let mut exposed = vec![true; slots.len()];
    let mut loops = 0usize;
    let mut depth = 0usize;
    for (i, op) in ir.ops.iter().enumerate() {
        match *op {
            Op::If(_) => depth += 1,
            Op::EndIf => depth -= 1,
            Op::Loop(..) => loops += 1,
            Op::EndLoop => loops -= 1,
            Op::Write(slot, value) => {
                if matches!(ir.ops[value.0], Op::Binary(Binary::Mul, ..)) {
                    exposed[slot.0] = true;
                } else if depth == 0 && loops == 0 {
                    exposed[slot.0] = false;
                }
            }
            Op::Read(slot) if exposed[slot.0] || loops != 0 => slots[slot.0] &= safe[i],
            _ => {}
        }
    }
    // A write consumes the expression root, which has no other users.
    for op in &ir.ops {
        if let Op::Write(slot, value) = op
            && matches!(ir.ops[value.0], Op::Binary(Binary::Mul, ..))
        {
            safe[value.0] = slots[slot.0];
        }
    }
    safe
}

// Follow observable writes through expressions, enclosing blocks, state and
// cables. A feedback cycle without a path to any root never enters the queue.
struct Reachable {
    writers: Vec<Vec<usize>>,
    parent: Vec<Option<usize>>,
    live: Vec<bool>,
    used: Vec<bool>,
}

impl Reachable {
    fn new(
        node: &StackNode,
        keep_outputs: bool,
        pending: &mut Vec<(usize, usize)>,
        observed: Option<&BTreeSet<usize>>,
    ) -> Self {
        let ir = &node.program;
        let mut writers = vec![Vec::new(); ir.bindings.len()];
        let mut parent = vec![None; ir.ops.len()];
        let mut blocks = Vec::new();
        // An unwritten selected aout still suppresses the fallback to gate.
        let used: Vec<_> = ir
            .bindings
            .iter()
            .map(|b| match b.kind {
                Kind::Active => node.selected,
                Kind::Output => keep_outputs,
                Kind::AudioOutLeft | Kind::AudioOutRight | Kind::GlobalOut => true,
                _ => false,
            })
            .collect();
        let mut draw = false;
        for (i, op) in ir.ops.iter().enumerate() {
            parent[i] = blocks.last().copied();
            match *op {
                // Only the control flow around a discarded draw is observable.
                Op::Random if observed.is_some() => pending.push((node.index, i)),
                Op::Random => draw = true,
                Op::If(_) | Op::Loop(..) => {
                    blocks.push(i);
                    if draw {
                        pending.push((node.index, i));
                        draw = false;
                    }
                }
                Op::EndIf | Op::EndLoop => {
                    blocks.pop();
                }
                Op::Write(s, _) | Op::SetIndex(s, ..) => {
                    writers[s.0].push(i);
                    // A later node, track or FX patch can observe this write.
                    let b = &ir.bindings[s.0];
                    let shared = b.project_offset().is_some_and(|offset| {
                        !b.is_accum() || observed.is_none_or(|set| set.contains(&offset))
                    });
                    if draw || used[s.0] || shared {
                        pending.push((node.index, i));
                    }
                    draw = false;
                }
                _ => {}
            }
        }
        Self {
            writers,
            parent,
            live: vec![false; ir.ops.len()],
            used,
        }
    }

    fn read(&mut self, node: usize, slot: usize, pending: &mut Vec<(usize, usize)>) {
        self.used[slot] = true;
        pending.extend(self.writers[slot].drain(..).map(|op| (node, op)));
    }
}

fn mark(
    nodes: &[StackNode],
    order: &[usize],
    keep_outputs: bool,
    observed: Option<&BTreeSet<usize>>,
) -> Vec<Reachable> {
    let mut pending = Vec::new();
    let mut reach: Vec<_> = nodes
        .iter()
        .map(|n| Reachable::new(n, keep_outputs, &mut pending, observed))
        .collect();
    while let Some((id, i)) = pending.pop() {
        let pos = order[id];
        let node = &nodes[pos];
        let r = &mut reach[pos];
        if std::mem::replace(&mut r.live[i], true) {
            continue;
        }
        if let Some(parent) = r.parent[i] {
            pending.push((id, parent));
        }
        let op = &node.program.ops[i];
        match *op {
            Op::Read(s) | Op::Index(s, _) => {
                let first = !r.used[s.0];
                r.read(id, s.0, &mut pending);
                if first && let Some(sources) = node.inputs.get(&s.0) {
                    for &(from, out) in sources {
                        reach[order[from]].read(from, out, &mut pending);
                    }
                }
            }
            Op::Loop(s, _) | Op::Write(s, _) | Op::SetIndex(s, ..) => r.used[s.0] = true,
            _ => {}
        }
        match *op {
            Op::Unary(_, v) | Op::Cast(_, v) | Op::Write(_, v) | Op::If(v) | Op::Index(_, v) => {
                pending.push((id, v.0))
            }
            Op::Binary(_, x, y) | Op::SetIndex(_, x, y) => pending.extend([(id, x.0), (id, y.0)]),
            _ => {}
        }
    }

    reach
}

pub(super) fn project_reads(
    nodes: &[StackNode],
    keep_outputs: bool,
    observed: &mut BTreeSet<usize>,
) {
    let order = node_order(nodes);
    let reach = mark(nodes, &order, keep_outputs, Some(observed));
    for (node, r) in nodes.iter().zip(reach) {
        for (op, live) in node.program.ops.iter().zip(r.live) {
            if live
                && let Op::Read(slot) = op
                && let b = &node.program.bindings[slot.0]
                && b.is_accum()
            {
                observed.insert(b.project_offset().unwrap());
            }
        }
    }
}

fn node_order(nodes: &[StackNode]) -> Vec<usize> {
    let mut order = vec![0; nodes.len()];
    for (pos, node) in nodes.iter().enumerate() {
        order[node.index] = pos;
    }
    order
}

pub(super) fn prune_project(nodes: &mut [StackNode], keep_outputs: bool) {
    let order = node_order(nodes);
    prune(nodes, &order, keep_outputs);
}

fn prune(nodes: &mut [StackNode], order: &[usize], keep_outputs: bool) {
    let reach = mark(nodes, order, keep_outputs, None);
    // Compute every slot mapping before rewriting either end of a cable.
    let mut maps = vec![Vec::new(); nodes.len()];
    for (node, r) in nodes.iter_mut().zip(reach) {
        maps[node.index] = compact_bindings(&mut node.program, r);
    }
    for node in nodes {
        node.inputs = std::mem::take(&mut node.inputs)
            .into_iter()
            .filter_map(|(input, mut wires)| {
                let slot = maps[node.index][input]?;
                for (from, out) in &mut wires {
                    *out = maps[*from][*out].expect("live wire source");
                }
                Some((slot, wires))
            })
            .collect();
    }
}

fn compact_bindings(ir: &mut Program, r: Reachable) -> Vec<Option<usize>> {
    let Reachable {
        mut live,
        parent,
        used,
        ..
    } = r;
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
        slots.push(keep.then_some(next));
        next += usize::from(keep);
        keep
    });
    for op in &mut ir.ops {
        match op {
            Op::Read(s)
            | Op::Index(s, _)
            | Op::Loop(s, _)
            | Op::Write(s, _)
            | Op::SetIndex(s, ..) => s.0 = slots[s.0].expect("live operand"),
            _ => {}
        }
    }
    slots
}

fn remap(op: &mut Op, indices: &[usize]) {
    let remap = |v: &mut Value| v.0 = indices[v.0];
    match op {
        Op::Unary(_, v) | Op::Cast(_, v) | Op::Write(_, v) | Op::Index(_, v) | Op::If(v) => {
            remap(v)
        }
        Op::Binary(_, x, y) | Op::SetIndex(_, x, y) => {
            remap(x);
            remap(y);
        }
        Op::Call(_, args) => args.iter_mut().for_each(remap),
        _ => {}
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
            remap(&mut ir.ops[i], &indices);
            ir.ops.swap(next, i);
            ir.types.swap(next, i);
            next += 1;
        }
    }
    ir.ops.truncate(next);
    ir.types.truncate(next);
}
