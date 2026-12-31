//! Stack-first transport. The slot numbers here are logical signal IDs.
//! Physical words are assigned only after lowering, for surviving memory uses.
mod locals;
mod schedule;
use super::{
    FORWARD, Inst, PICK, Patch, SKIP, SWAP, links, reach,
    sharing::{self, Bodies},
};
use crate::stack::op::*;
use std::collections::BTreeMap;

#[derive(Default)]
struct Call {
    inputs: Vec<u8>,
    outputs: Vec<u8>,
    reads: Vec<u8>,
    writes: Vec<u8>,
    peak: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Route {
    Load(u8),
    Store(u8),
    Pick(usize),
    Swap,
    Drop,
}

struct Plan {
    before: Vec<Vec<Route>>,
    after: Vec<Vec<Route>>,
    links: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    Memory,
    First,
    Second,
    Take,
    Right,
    Give,
}

#[derive(Clone)]
struct Contract {
    // An unreachable instruction cannot constrain other callers.
    sites: Vec<Option<Site>>,
    linear: bool,
}

impl Contract {
    fn propose(code: &[Inst], private: &[u8], outputs: &[bool; 256], routing: bool) -> Self {
        let (mut live, linear) = reach::analyze(code);
        if !linear {
            live.fill(true);
        }
        let mut sites: Vec<_> = live.iter().map(|&l| l.then_some(Site::Memory)).collect();
        let indices: Vec<_> = (0..code.len()).filter(|&pc| live[pc]).collect();
        // Non-static bodies may take arguments only before the first
        // branch, and return values only after the last possible join.
        let mut first_branch = code.len();
        let mut last_join = 0;
        if !linear {
            for (pc, i) in code.iter().enumerate() {
                if matches!(i.op, JZ | JMP | NEXT) {
                    first_branch = first_branch.min(pc).min(i.target);
                    last_join = last_join.max(pc + 1).max(i.target);
                }
            }
        }
        let source = |i: &Inst| {
            i.op == LOAD
                && !i.int
                && !private.contains(&(i.arg as u8))
                && !code
                    .iter()
                    .any(|other| matches!(other.op, STORE | NEXT) && other.arg == i.arg)
        };
        for &pc in &indices {
            if pc >= first_branch {
                break;
            }
            let i = &code[pc];
            if i.depth > 1 || !source(i) {
                continue;
            }
            if i.depth == 0
                && pc + 1 < first_branch
                && code.get(pc + 1).is_some_and(|j| j.depth == 1 && source(j))
            {
                sites[pc] = Some(Site::First);
                sites[pc + 1] = Some(Site::Second);
            } else {
                sites[pc] = Some(if i.depth == 0 {
                    Site::Take
                } else {
                    Site::Right
                });
            }
            break;
        }
        // Only return a final write. Other readers in the same routine
        // still need their original memory value at their original time.
        let mut touched = [false; 256];
        let mut count = 0;
        for &pc in indices.iter().rev() {
            if pc < last_join || count == 2 {
                break;
            }
            let i = &code[pc];
            if !matches!(i.op, LOAD | STORE | NEXT) {
                continue;
            }
            let slot = i.arg as usize;
            if i.op == STORE
                && !i.int
                && i.depth == 1
                && !touched[slot]
                && (routing || outputs[slot])
            {
                sites[pc] = Some(Site::Give);
                count += 1;
            }
            touched[slot] = true;
        }
        Self { sites, linear }
    }

    fn intersect(&mut self, other: &Self) -> Result<(), String> {
        if self.sites.len() != other.sites.len() {
            return Err("incompatible definition lengths".into());
        }
        for (a, &b) in self.sites.iter_mut().zip(&other.sites) {
            match (*a, b) {
                (None, _) => *a = b,
                (Some(x), Some(y)) if x != y => *a = Some(Site::Memory),
                _ => {}
            }
        }
        Ok(())
    }

    fn site(&self, pc: usize) -> Site {
        match self.sites[pc].unwrap_or(Site::Memory) {
            Site::First if self.sites[pc + 1] != Some(Site::Second) => Site::Memory,
            Site::Second if self.sites[pc - 1] != Some(Site::First) => Site::Memory,
            s => s,
        }
    }
}

fn bind(
    code: &mut [Inst],
    local: &Contract,
    common: &Contract,
    stack: bool,
) -> Result<Call, String> {
    let mut call = Call::default();
    let mut active = Vec::new();
    for (pc, i) in code.iter_mut().enumerate() {
        let live = local.sites[pc].is_some();
        let id = i.arg as u8;
        let site = if stack { common.site(pc) } else { Site::Memory };
        match site {
            Site::First | Site::Second | Site::Take | Site::Right => {
                if live {
                    call.inputs.push(id);
                }
                i.op = if site == Site::Right { SWAP } else { SKIP };
                i.arg = 0;
            }
            Site::Give => {
                if live {
                    call.outputs.push(id);
                }
                i.op = FORWARD;
                i.arg = 0;
            }
            Site::Memory if live => match i.op {
                LOAD => call.reads.push(id),
                STORE => call.writes.push(id),
                NEXT => {
                    call.reads.push(id);
                    call.writes.push(id);
                }
                _ => {}
            },
            _ => {}
        }
        if live {
            active.push((pc, site));
        }
    }
    let mut pending = call.inputs.len();
    let mut returned = 0;
    let mut check = Vec::new();
    call.peak = pending;
    for (pc, site) in active {
        let i = &mut code[pc];
        let extra = pending + returned;
        i.depth += extra;
        if extra > 0 && i.depth >= 8 && matches!(i.op, SIN | EXP2 | FRACT) {
            return Err("helper needs a temporary".into());
        }
        call.peak = call
            .peak
            .max(links::peak(i).ok_or("unknown x87 instruction")?);
        match site {
            // The input suffix must be exhausted before introducing
            // any return above it. Depth alone cannot prove its order.
            Site::Give if pending != 0 => return Err("return hides unconsumed input".into()),
            Site::Give => returned += 1,
            Site::Memory => {}
            _ => pending -= 1,
        }
        let mut op = i.clone();
        if local.linear {
            match op.op {
                JZ => op.op = DROP,
                JMP => op.op = SKIP,
                _ => {}
            }
        }
        check.push(op);
    }
    let push: Vec<_> = (0..call.inputs.len())
        .map(|depth| Inst {
            op: LOAD,
            depth,
            ..Default::default()
        })
        .collect();
    let pop: Vec<_> = (1..=returned)
        .rev()
        .map(|depth| Inst {
            op: DROP,
            depth,
            ..Default::default()
        })
        .collect();
    if pending != 0 || !links::balanced(&[push, check, pop]) {
        return Err("unbalanced x87 contract".into());
    }
    Ok(call)
}

// Replay the proposed adapters independently. A slot on the symbolic stack
// must be the current version of that signal, including across feedback.
#[derive(Default)]
struct Machine {
    stack: Vec<u8>,
    dirty: std::collections::BTreeSet<u8>,
}

impl Machine {
    fn route(&mut self, r: Route) -> Result<(Inst, &'static str), String> {
        let n = self.stack.len();
        let (op, arg, label) = match r {
            Route::Load(id) if !self.dirty.contains(&id) => {
                self.stack.push(id);
                (LOAD, id as u32, "Route Load")
            }
            Route::Store(id) if self.stack.last() == Some(&id) => {
                self.stack.pop();
                self.dirty.remove(&id);
                (STORE, id as u32, "Route Store")
            }
            Route::Drop if n > 0 => {
                self.stack.pop();
                (DROP, 0, "Route Drop")
            }
            Route::Pick(depth) if depth < n => {
                self.stack.push(self.stack[n - 1 - depth]);
                (
                    PICK,
                    depth as u32,
                    if depth == 0 {
                        "Route Dup"
                    } else {
                        "Route Pick"
                    },
                )
            }
            Route::Swap if n >= 2 => {
                self.stack.swap(n - 2, n - 1);
                (SWAP, 0, "Route Exchange")
            }
            _ => return Err("invalid signal routing".into()),
        };
        if self.stack.len() > 8 {
            return Err("signal stack overflow".into());
        }
        Ok((
            Inst {
                op,
                arg,
                depth: n,
                ..Default::default()
            },
            label,
        ))
    }

    fn invoke(&mut self, call: &Call) -> Result<usize, String> {
        if !self.stack.ends_with(&call.inputs)
            || call.reads.iter().any(|id| self.dirty.contains(id))
        {
            return Err("wrong signal at call".into());
        }
        let carry = self.stack.len() - call.inputs.len();
        if carry + call.peak > 8 {
            return Err("call exceeds x87 budget".into());
        }
        self.stack.truncate(carry);
        for id in call.writes.iter().chain(&call.outputs) {
            if self.stack.contains(id) {
                return Err("overwritten live signal".into());
            }
            self.dirty.remove(id);
        }
        self.stack.extend_from_slice(&call.outputs);
        self.dirty.extend(&call.outputs);
        Ok(carry)
    }
}

fn routes(result: &mut Bodies<'_>, machine: &mut Machine, steps: &[Route]) -> Result<(), String> {
    for &step in steps {
        let (i, label) = machine.route(step)?;
        result.nodes.push(vec![i]);
        result.names.push((Some(label), None));
    }
    Ok(())
}

fn segment<'a>(
    result: &mut Bodies<'a>,
    src: &Bodies<'a>,
    range: std::ops::Range<usize>,
    calls: &[Call],
    pins: &[u8],
) -> Result<(), String> {
    let calls = &calls[range.clone()];
    let plan = schedule::schedule(calls, pins)?;
    let mut machine = Machine::default();
    for (pos, n) in range.enumerate() {
        routes(result, &mut machine, &plan.before[pos])?;
        let carry = machine.invoke(&calls[pos])?;
        let mut body = src.nodes[n].clone();
        // Literal decoding is selected after scheduling. Its optional exp2
        // needs a free register above both the local stack and live signals.
        if carry != 0 {
            for inst in body.iter_mut().filter(|i| i.op == CONST) {
                inst.depth += carry;
            }
        }
        result.nodes.push(body);
        result.names.push(src.names[n]);
        routes(result, &mut machine, &plan.after[pos])?;
    }
    if !machine.stack.is_empty() || pins.iter().any(|id| machine.dirty.contains(id)) {
        return Err("unfinished signal segment".into());
    }
    result.links += plan.links;
    Ok(())
}

pub(super) fn lower(
    patches: &[&Patch],
    batches: &mut [Bodies<'_>],
    operands: bool,
    promote_locals: bool,
) -> Result<usize, String> {
    let (mut bodies, spills) = sharing::prepare(patches, batches, operands);
    if promote_locals {
        locals::promote(patches, batches, &mut bodies)?;
    }
    let mut common = BTreeMap::<usize, Contract>::new();
    let mut proposals = Vec::new();
    for ((patch, batch), code) in patches.iter().zip(batches.iter_mut()).zip(bodies) {
        batch.nodes = code;
        let mut outputs = [false; 256];
        for &(_, _, slot) in &patch.outputs {
            outputs[slot as usize] = true;
        }
        let mut private = patch
            .bodies
            .iter()
            .zip(&patch.routing_ends)
            .zip(&patch.private_slots)
            .filter_map(|(((end, _), start), slots)| (end > start).then_some(slots.as_slice()));
        let mut local = Vec::new();
        for (node, &(_, owner)) in batch.nodes.iter().zip(&batch.names) {
            let slots = if owner.is_some() {
                private.next().ok_or("missing private slots")?
            } else {
                &[]
            };
            let proposal = Contract::propose(node, slots, &outputs, owner.is_none());
            if let Some(id) = owner {
                common
                    .entry(id)
                    .or_insert_with(|| proposal.clone())
                    .intersect(&proposal)?;
            }
            local.push(proposal);
        }
        proposals.push(local);
    }

    // Reject a transformation for the whole definition if any instance
    // needs too much scratch space. Other contracts stay stack-based.
    let mut blocked = std::collections::BTreeSet::new();
    for (batch, local) in batches.iter().zip(&proposals) {
        for ((node, &(_, owner)), proposal) in batch.nodes.iter().zip(&batch.names).zip(local) {
            if let Some(id) = owner
                && bind(&mut node.clone(), proposal, &common[&id], true).is_err()
            {
                blocked.insert(id);
            }
        }
    }
    // A port that cannot ever receive a stack signal would require a
    // separate LOAD or STORE at every call. Keep such accesses inside
    // the definition instead. One usable edge suffices for all callers.
    let mut useful = std::collections::BTreeSet::new();
    for ((patch, batch), local) in patches.iter().zip(batches.iter()).zip(&proposals) {
        let pins: Vec<_> = patch
            .global_slots
            .iter()
            .chain(&patch.active_slots)
            .copied()
            .collect();
        let calls: Vec<_> = batch
            .nodes
            .iter()
            .zip(&batch.names)
            .zip(local)
            .map(|((node, &(_, owner)), proposal)| {
                bind(
                    &mut node.clone(),
                    proposal,
                    owner.map_or(proposal, |id| &common[&id]),
                    owner.is_none_or(|id| !blocked.contains(&id)),
                )
            })
            .collect::<Result<_, _>>()?;
        for range in [0..batch.prefix, batch.prefix..calls.len()] {
            let eligible = schedule::candidates(&calls[range.clone()], &pins)?;
            for n in range {
                let Some(id) = batch.names[n].1 else {
                    continue;
                };
                for (pc, i) in batch.nodes[n].iter().enumerate() {
                    if local[n].sites[pc].is_some()
                        && common[&id].site(pc) != Site::Memory
                        && eligible[i.arg as usize]
                    {
                        useful.insert((id, pc));
                    }
                }
            }
        }
    }
    for (&id, contract) in &mut common {
        let keep = |pc| useful.contains(&(id, pc));
        let sites = (0..contract.sites.len())
            .map(|pc| {
                Some(match contract.site(pc) {
                    _ if !keep(pc) => Site::Memory,
                    Site::First if !keep(pc + 1) => Site::Take,
                    Site::Second if !keep(pc - 1) => Site::Right,
                    action => action,
                })
            })
            .collect();
        contract.sites = sites;
    }
    for ((patch, batch), local) in patches.iter().zip(batches).zip(proposals) {
        let mut calls = Vec::new();
        for ((code, &(_, owner)), proposal) in batch.nodes.iter_mut().zip(&batch.names).zip(local) {
            let contract = owner.map_or(&proposal, |id| &common[&id]);
            let call = bind(
                code,
                &proposal,
                contract,
                owner.is_none_or(|id| !blocked.contains(&id)),
            )?;
            calls.push(call);
        }
        let pins: Vec<_> = patch
            .global_slots
            .iter()
            .chain(&patch.active_slots)
            .copied()
            .collect();
        let mut result = Bodies::default();
        segment(&mut result, batch, 0..batch.prefix, &calls, &pins)?;
        result.prefix = result.nodes.len();
        segment(&mut result, batch, batch.prefix..calls.len(), &calls, &pins)?;
        *batch = result;
    }
    Ok(spills)
}

// SPEC.md §92 – Exponentiella parameterkolumner
// SPEC.md §94 – Naturlig x87-precision i exporten
#[test]
fn live_signal_below_a_call_reserves_the_last_exponential_register() {
    use crate::stack::x87::{Pool, emit};
    let calls = [
        Call {
            outputs: vec![0],
            peak: 1,
            ..Default::default()
        },
        Call {
            peak: 7,
            ..Default::default()
        },
        Call {
            inputs: vec![0],
            peak: 1,
            ..Default::default()
        },
    ];
    let inst = |op, depth| Inst {
        op,
        depth,
        ..Default::default()
    };
    let mut body = vec![inst(LEFT, 0), inst(EXP2, 1)];
    body.extend((1..6).map(|d| inst(LEFT, d)));
    let literal = body.len();
    body.push(inst(CONST, 6));
    body.extend((1..=7).rev().map(|d| inst(DROP, d)));
    let src = Bodies {
        nodes: vec![vec![inst(RIGHT, 0)], body, vec![inst(DROP, 1)]],
        names: vec![(None, None); 3],
        ..Default::default()
    };
    let mut result = Bodies::default();
    segment(&mut result, &src, 0..3, &calls, &[]).unwrap();
    assert_eq!(result.links, 1);
    let mut rows = vec![result.nodes[1].clone(); 8];
    for (k, row) in rows.iter_mut().enumerate() {
        row[literal].arg = ((-24. * k as f64 / 128.).exp2() as f32).to_bits();
    }
    let mut pool = Pool {
        countdown: true,
        operands: true,
        precision: crate::export::Precision::Extended,
        ..Default::default()
    };
    let mut asm = String::new();
    let args = emit(&mut asm, &rows, &mut pool);
    assert_eq!(asm.matches("call vm_exp2").count(), 1);
    assert!(args.iter().all(|row| row.len() == 4));
}
