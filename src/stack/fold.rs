//! Specialize complete fixed patches, preserving the original graph schedule.
use crate::dsp::{Binary, Globals, Kind, Op, Program, Value};
use crate::vm::StackNode;
use crate::vm::number::Number::{self, Float, Int};
use std::collections::{BTreeMap, BTreeSet};

// Unspellable in source. Only used for discarded expressions with RNG effects.
pub(super) const DISCARD: &str = "@discard";

mod common;
mod lookup;
mod static_loop;
pub(super) use common::specialize_group;
pub(super) use lookup::Lookup;

type Signals = BTreeMap<usize, f32>;

pub(super) fn set_controls(
    nodes: &mut [StackNode],
    controls: &[(usize, &str, f32)],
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
            .find(|b| b.kind == Kind::Parameter && b.name == name)
            .ok_or("Unknown control")?;
        binding.initial = value;
    }
    Ok(())
}

pub(super) fn freeze(
    nodes: &mut [StackNode],
    globals: Globals,
    keep_outputs: bool,
    keep_random: bool,
) -> Result<(), String> {
    let order = node_order(nodes);
    let mut all_muted = !keep_random;
    // Publish values only after the producer runs. Self and backward edges
    // must read the previous sample, including the initial zero.
    let mut outputs = vec![Signals::new(); nodes.len()];
    for node in &mut *nodes {
        inline_controls(node, &outputs);
        all_muted &= specialize(&mut node.program, globals, &mut outputs[node.index]);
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
    for op in &mut ir.ops {
        let Op::Read(slot) = *op else {
            continue;
        };
        let b = &ir.bindings[slot.0];
        match b.kind {
            Kind::Parameter => {
                *op = match Number::input(b.control.as_ref(), b.initial) {
                    Float(x) => Op::Literal(x),
                    Int(n) => Op::Integer(n),
                }
            }
            Kind::Input if !node.inputs.contains_key(&slot.0) => *op = Op::Literal(b.initial),
            Kind::Input => {
                if let Some(&value) = fixed.get(&slot.0) {
                    *op = Op::Literal(value);
                }
            }
            _ => {}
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

// A switch selector or an explicit int alias can be materialized before
// the tests. Forward only pure expressions of immutable controls/literals.
// Keep the original write until liveness proves it has no other readers.
fn forward_choices(ir: &mut Program) {
    if !ir
        .bindings
        .iter()
        .any(|b| b.kind == Kind::Local && b.integer.is_some())
    {
        return;
    }
    let mut known = Vec::<bool>::with_capacity(ir.ops.len());
    let mut aliases = vec![None; ir.ops.len()];
    let mut needed = vec![false; ir.ops.len()];
    let mut locals: Vec<Option<(usize, usize)>> = vec![None; ir.bindings.len()];
    let mut depth = 0;
    for pc in 0..ir.ops.len() {
        let fixed = match ir.ops[pc] {
            Op::Integer(_) | Op::Literal(_) | Op::Global(_) => true,
            Op::Read(s) if ir.bindings[s.0].kind == Kind::Parameter => true,
            Op::Read(s) => {
                if let Some((source, _)) = locals[s.0] {
                    aliases[pc] = Some(source);
                    true
                } else {
                    false
                }
            }
            Op::Unary(_, x) | Op::Cast(_, x) => known[x.0],
            Op::Binary(_, x, y) => known[x.0] && known[y.0],
            Op::Write(s, v) => {
                let b = &ir.bindings[s.0];
                locals[s.0] = (b.kind == Kind::Local
                    && b.integer.is_some()
                    && b.project_offset().is_none()
                    && known[v.0])
                    .then_some((v.0, depth));
                false
            }
            Op::If(test) => {
                needed[test.0] = known[test.0];
                depth += 1;
                false
            }
            Op::Else | Op::EndIf => {
                for slot in &mut locals {
                    if slot.is_some_and(|(_, d)| d >= depth) {
                        *slot = None;
                    }
                }
                if matches!(ir.ops[pc], Op::EndIf) {
                    depth -= 1;
                }
                false
            }
            Op::Loop(..) | Op::EndLoop => {
                locals.fill(None);
                false
            }
            _ => false,
        };
        known.push(fixed);
    }
    // Leave arithmetic uses alone: materializing an expression again can
    // cost a second operand column even when a local is already available.
    for pc in (0..ir.ops.len()).rev() {
        if !needed[pc] {
            continue;
        }
        match ir.ops[pc] {
            Op::Read(_) => {
                if let Some(source) = aliases[pc] {
                    needed[source] = true;
                }
            }
            Op::Unary(_, x) | Op::Cast(_, x) => needed[x.0] = true,
            Op::Binary(_, x, y) => {
                needed[x.0] = true;
                needed[y.0] = true;
            }
            _ => (),
        }
    }
    for (pc, source) in aliases.into_iter().enumerate() {
        if let Some(source) = source
            && needed[pc]
        {
            ir.ops[pc] = ir.ops[source].clone();
        }
    }
}

/// Drop known branches and report whether every remaining draw is muted.
/// The caller can erase draws only if this holds for the whole player.
fn specialize(ir: &mut Program, globals: Globals, outputs: &mut Signals) -> bool {
    forward_choices(ir);
    let mut constants = Vec::with_capacity(ir.ops.len());
    let mut keep = Vec::with_capacity(ir.ops.len());
    let mut branches = Vec::new();
    let mut active = true;
    for op in &ir.ops {
        let value = constant(op, &constants, globals);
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
    // erase it where every consumer discards that sign.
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
    all_muted
}

// A slot may be read on a later sample or in another branch. Require
// every read to be sign-insensitive, and never assume this for a cable.
fn zero_sign_unused(ir: &Program, constants: &[Option<Number>]) -> Vec<bool> {
    let mut safe = vec![true; ir.ops.len()];
    for op in &ir.ops {
        match *op {
            // fract(±0) subtracts the same signed zero from itself.
            Op::Unary(crate::dsp::Unary::Fract, _) | Op::If(_) => {}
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
        .map(|b| b.project_offset().is_none() && !matches!(b.kind, Kind::Output))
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

// Signal writers run before their readers on every sample. Trace their
// consumers like accumulators without adding them to the sample clear.
pub(super) fn tracked(b: &crate::dsp::Binding) -> bool {
    b.is_accum() || b.name.starts_with("@signal:")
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
        keep_audio: bool,
        keep_activity: bool,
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
                Kind::Active => keep_activity && node.selected,
                Kind::Output => keep_outputs,
                Kind::AudioOutLeft | Kind::AudioOutRight => keep_audio,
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
                Op::LoopGuard(_) => {
                    // A live body needs the test and, through it, the loop.
                    *blocks.last_mut().expect("guard inside loop") = i;
                }
                Op::EndIf | Op::EndLoop => {
                    blocks.pop();
                }
                Op::Write(s, _) | Op::SetIndex(s, ..) => {
                    writers[s.0].push(i);
                    // A later node, track or FX patch can observe this write.
                    let b = &ir.bindings[s.0];
                    let shared = b.project_offset().is_some_and(|offset| {
                        !tracked(b) || observed.is_none_or(|set| set.contains(&offset))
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
    families: Option<&Families>,
) -> Vec<Reachable> {
    let mut pending = Vec::new();
    let mut reach: Vec<_> = nodes
        .iter()
        .enumerate()
        .map(|(pos, n)| {
            Reachable::new(
                n,
                families.map_or(keep_outputs, |f| f.keep_outputs[pos]),
                families.is_none_or(|f| f.keep_audio[pos]),
                families.is_none_or(|f| f.keep_activity[pos]),
                &mut pending,
                observed,
            )
        })
        .collect();
    // Every live operation must be available to every instance, including
    // all its input producers in the other patches. Propagate each union once.
    let mut seen = BTreeSet::new();
    while let Some((id, i)) = pending.pop() {
        let pos = order[id];
        let node = &nodes[pos];
        let r = &mut reach[pos];
        if std::mem::replace(&mut r.live[i], true) {
            continue;
        }
        if let Some(f) = families {
            let group = f.group[pos];
            if f.members[group].len() > 1 && seen.insert((group, i)) {
                pending.extend(
                    f.members[group]
                        .iter()
                        .filter(|&&other| other != pos)
                        .map(|&other| (nodes[other].index, i)),
                );
            }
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
            Op::Unary(_, v)
            | Op::Cast(_, v)
            | Op::Write(_, v)
            | Op::If(v)
            | Op::LoopGuard(v)
            | Op::Index(_, v) => pending.push((id, v.0)),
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
    families: Option<&Families>,
) {
    let order = node_order(nodes);
    let reach = mark(nodes, &order, keep_outputs, Some(observed), families);
    for (node, r) in nodes.iter().zip(reach) {
        for (op, live) in node.program.ops.iter().zip(r.live) {
            if live
                && let Op::Read(slot) = op
                && let b = &node.program.bindings[slot.0]
                && tracked(b)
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
    let reach = mark(nodes, order, keep_outputs, None, None);
    apply_reach(nodes, reach);
}

pub(super) struct Families {
    pub group: Vec<usize>,
    pub members: Vec<Vec<usize>>,
    pub keep_outputs: Vec<bool>,
    pub keep_audio: Vec<bool>,
    pub keep_activity: Vec<bool>,
}

pub(super) fn prune_together(nodes: &mut [StackNode], families: &Families) {
    let mut reach = mark(nodes, &node_order(nodes), false, None, Some(families));
    // Include unwritten outputs and the zero initial state of an unselected
    // ACTIVE binding if another instance uses the same slot.
    for members in &families.members {
        if members.len() < 2 {
            continue;
        }
        let mut used = reach[members[0]].used.clone();
        for &pos in &members[1..] {
            for (dst, src) in used.iter_mut().zip(&reach[pos].used) {
                *dst |= src;
            }
        }
        for &pos in members {
            reach[pos].used.clone_from(&used);
        }
    }
    apply_reach(nodes, reach);
}

fn apply_reach(nodes: &mut [StackNode], reach: Vec<Reachable>) {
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
        Op::Unary(_, v)
        | Op::Cast(_, v)
        | Op::Write(_, v)
        | Op::Index(_, v)
        | Op::If(v)
        | Op::LoopGuard(v) => remap(v),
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

// Only incoming wires from previously executed constant producers can
// become fixed bindings. The proof uses the original schedule for each patch.
pub(super) fn fixed_wires(nodes: &mut [StackNode], globals: Globals) {
    let mut outputs = vec![Signals::new(); nodes.len()];
    for node in nodes {
        let mut probe = node.clone();
        inline_controls(&mut probe, &outputs);
        node.inputs.retain(|&slot, wires| {
            if let Some(value) = fixed_sum(wires, &outputs) {
                node.program.bindings[slot].initial = value;
                false
            } else {
                true
            }
        });
        specialize(&mut probe.program, globals, &mut outputs[node.index]);
    }
}
