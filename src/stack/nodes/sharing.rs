//! Share a closed prefix of native operations. Each segment has its own
//! operand columns, ESI advances and local NASM label scope.
use super::{Inst, Patch, fuse_phase_stores, links, shape, simplify, x87};
use crate::{
    export::{Precision, Strategy},
    stack::op::*,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

type Instances = Vec<Vec<Inst>>;

#[cfg(test)]
mod tests;

fn path(body: &[Inst], precision: Precision) -> Vec<bool> {
    if precision == Precision::Float32 && body.iter().any(|i| i.op == JZ) {
        super::reach::path(body)
    } else {
        vec![true; body.len()]
    }
}

// An unreachable read does not constrain the contract for a shared
// instruction. Give it the same stack operation as a reachable instance;
// disagreements between reachable instances are still handled by conflicts.
fn align_paths(decoded: &[Bodies<'_>], plans: &mut [Instances], paths: &[Vec<Vec<bool>>]) {
    let mut choices = BTreeMap::new();
    for (batch, masks) in decoded.iter().zip(paths) {
        for (&(_, owner), path) in batch.names.iter().zip(masks) {
            let Some(id) = owner else { continue };
            for (pc, &live) in path.iter().enumerate() {
                if !live {
                    choices.insert((id, pc), None);
                }
            }
        }
    }
    if choices.is_empty() {
        return;
    }
    for ((batch, nodes), masks) in decoded.iter().zip(plans.iter()).zip(paths) {
        for ((body, &(_, owner)), path) in nodes.iter().zip(&batch.names).zip(masks) {
            let Some(id) = owner else { continue };
            for (pc, &live) in path.iter().enumerate() {
                if live && let Some(choice) = choices.get_mut(&(id, pc)) {
                    *choice = Some((body[pc].op, body[pc].arg, body[pc].depth));
                }
            }
        }
    }
    for ((batch, nodes), masks) in decoded.iter().zip(plans).zip(paths) {
        for ((body, &(_, owner)), path) in nodes.iter_mut().zip(&batch.names).zip(masks) {
            let Some(id) = owner else { continue };
            for (pc, &live) in path.iter().enumerate() {
                if !live && let Some(&Some((op, arg, depth))) = choices.get(&(id, pc)) {
                    let i = &mut body[pc];
                    i.depth = depth;
                    match (i.op, op) {
                        (LOAD, super::SKIP | super::SWAP | super::PICK)
                        | (STORE, super::FORWARD) => {
                            i.op = op;
                            i.arg = arg;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Bodies<'a> {
    pub nodes: Instances,
    pub names: Vec<(Option<&'a str>, Option<usize>)>,
    pub prefix: usize,
    pub links: usize,
}

// All occurrences must agree on instructions, not on physical addresses.
// Remember the exact positions of incompatible reads, including PICK depths.
fn conflicts(decoded: &[Bodies<'_>], plans: &[Instances]) -> BTreeMap<usize, BTreeSet<usize>> {
    let mut keys = BTreeMap::<usize, Vec<Inst>>::new();
    let mut result = BTreeMap::<usize, BTreeSet<usize>>::new();
    for (batch, nodes) in decoded.iter().zip(plans) {
        for (body, &(_, owner)) in nodes.iter().zip(&batch.names) {
            let Some(id) = owner else { continue };
            let key = shape(body);
            if let Some(first) = keys.get(&id) {
                if *first != key {
                    let positions = result.entry(id).or_default();
                    for (pc, (a, b)) in first.iter().zip(&key).enumerate() {
                        if a != b {
                            positions.insert(pc);
                        }
                    }
                }
            } else {
                keys.insert(id, key);
            }
        }
    }
    result
}

pub(super) fn prepare(
    patches: &[&Patch],
    decoded: &[Bodies<'_>],
    operands: bool,
) -> (Vec<Instances>, usize) {
    // Resolve local optimizations before comparing stack choices. An
    // incompatible fusion only needs to be undone for its own definition.
    let mut original: Vec<_> = decoded.iter().map(|b| b.nodes.clone()).collect();
    super::dead::eliminate(patches, decoded, &mut original);
    for body in original.iter_mut().flatten() {
        if operands {
            simplify::overwrites(body);
        }
        fuse_phase_stores(body);
    }
    let incompatible = conflicts(decoded, &original);
    let mut spills = 0;
    for (batch, nodes) in decoded.iter().zip(&mut original) {
        for (index, body) in nodes.iter_mut().enumerate() {
            if batch.names[index]
                .1
                .is_some_and(|id| incompatible.contains_key(&id))
            {
                body.clone_from(&batch.nodes[index]);
            }
            spills = spills.max(links::lower_spills(body));
        }
    }
    (original, spills)
}

pub(super) fn uniform(
    patches: &[&Patch],
    decoded: &mut [Bodies<'_>],
    precision: Precision,
    swap: bool,
    operands: bool,
) -> Result<usize, String> {
    let (original, spills) = prepare(patches, decoded, operands);
    let paths: Vec<Vec<_>> = original
        .iter()
        .map(|nodes| nodes.iter().map(|body| path(body, precision)).collect())
        .collect();
    let mut pinned: Vec<BTreeSet<u8>> = patches
        .iter()
        .map(|p| {
            p.active_slots
                .iter()
                .chain(&p.global_slots)
                .copied()
                .collect()
        })
        .collect();
    loop {
        let mut trial = original.clone();
        let mut counts = Vec::new();
        for (((nodes, batch), pins), masks) in trial
            .iter_mut()
            .zip(decoded.iter())
            .zip(&pinned)
            .zip(&paths)
        {
            let active: Vec<_> = pins.iter().copied().collect();
            let (global, voice) = nodes.split_at_mut(batch.prefix);
            counts.push(
                links::plan_paths(global, &masks[..batch.prefix], &active, precision, swap)
                    + links::plan_paths(voice, &masks[batch.prefix..], &active, precision, swap),
            );
        }
        align_paths(decoded, &mut trial, &paths);
        let mismatches = conflicts(decoded, &trial);
        if std::env::var_os("SYNTHEN_STACK_REPORT").is_some() {
            eprintln!("stack links per patch {counts:?}");
            for (id, positions) in &mismatches {
                let mut summary = BTreeMap::new();
                for ((batch, nodes), masks) in decoded.iter().zip(&trial).zip(&paths) {
                    for ((body, &(label, owner)), path) in nodes.iter().zip(&batch.names).zip(masks)
                    {
                        if owner != Some(*id) {
                            continue;
                        }
                        for &pc in positions {
                            if !path[pc] {
                                continue;
                            }
                            let i = &body[pc];
                            let action = match i.op {
                                LOAD => "load",
                                super::SKIP => "consume",
                                super::SWAP => "exchange",
                                super::PICK => "copy",
                                _ => "other",
                            };
                            *summary.entry((label, pc, action)).or_insert(0usize) += 1;
                        }
                    }
                }
                eprintln!("stack conflict {id} {summary:?}");
            }
        }
        if mismatches.is_empty() {
            for ((batch, nodes), count) in decoded.iter_mut().zip(trial).zip(counts) {
                batch.nodes = nodes;
                batch.links = count;
            }
            return Ok(spills);
        }
        // Removing a link can change a later PICK or enable a previously
        // blocked link. Re-plan until stable; every retry pins a new slot.
        let mut changed = false;
        for (idx, batch) in decoded.iter().enumerate() {
            let mut live = BTreeSet::new();
            for (n, &(_, owner)) in batch.names.iter().enumerate() {
                let conflicts = owner.and_then(|id| mismatches.get(&id));
                for (pc, (before, after)) in original[idx][n].iter().zip(&trial[idx][n]).enumerate()
                {
                    if !paths[idx][n][pc] {
                        continue;
                    }
                    let slot = before.arg as u8;
                    if conflicts.is_some_and(|positions| positions.contains(&pc)) {
                        match before.op {
                            LOAD => changed |= pinned[idx].insert(slot),
                            // A full-stack unary operation has a different
                            // helper. Only links crossing it can raise depth.
                            SIN | EXP2 | FRACT if after.depth == 8 => {
                                for &id in &live {
                                    changed |= pinned[idx].insert(id);
                                }
                            }
                            _ => {}
                        }
                    }
                    match (before.op, after.op) {
                        (STORE, super::FORWARD) => {
                            live.insert(slot);
                        }
                        (LOAD, super::SKIP | super::SWAP) => {
                            live.remove(&slot);
                        }
                        _ => {}
                    }
                }
            }
        }
        if !changed {
            return Err(format!(
                "Inconsistent DSP bodies for definitions {mismatches:?}"
            ));
        }
    }
}

struct Family {
    members: Vec<usize>,
    cut: usize,
    safe: Vec<bool>,
    shared: bool,
}

pub(super) struct Plan {
    families: Vec<Family>,
    pub entries: Vec<usize>,
    pub dispatch: Vec<usize>,
}

// A jump to the end of the prefix is fine. Never split the body of
// an if/else or loop, or separate a comparison from its branch.
fn cuts(code: &[Inst]) -> Vec<bool> {
    let mut blocked = vec![0; code.len() + 1];
    for (pc, i) in code.iter().enumerate() {
        if matches!(i.op, JZ | JMP | NEXT) {
            let start = pc.min(i.target);
            let end = if i.op == NEXT { pc + 1 } else { i.target };
            blocked[start] = blocked[start].max(end);
        }
    }
    let mut until = 0;
    (0..=code.len())
        .map(|pos| {
            let safe = pos >= until && !code.get(pos).is_some_and(|i| i.op == JZ);
            until = until.max(blocked[pos]);
            safe
        })
        .collect()
}

// Specialization sometimes inserts work in the middle of an otherwise
// shared expression (for example a connected modulation input). Look for a
// common straight-line continuation after a short gap, starting at the cut
// in at least one specialization. Keep the search bounded for large songs.
fn continuation(f: &Family, variants: &[Instances]) -> Option<(Vec<usize>, usize)> {
    const WINDOW: usize = 32;
    const MIN: usize = 5;
    let keys: Vec<_> = f
        .members
        .iter()
        .map(|&id| {
            let code = shape(&variants[id][0]);
            let safe = cuts(&code);
            (code, safe)
        })
        .collect();
    let mut best = None;
    let mut seen = BTreeMap::new();
    for (key, _) in &keys {
        let Some(anchor) = key.get(f.cut..f.cut + MIN) else {
            continue;
        };
        if seen.insert(anchor, ()).is_some() {
            continue;
        }
        let mut starts = Vec::new();
        let mut length = key.len() - f.cut;
        for (code, safe) in &keys {
            let Some(offset) = code[f.cut..]
                .windows(MIN)
                .take(WINDOW)
                .enumerate()
                .find_map(|(n, part)| (part == anchor && safe[f.cut + n]).then_some(n))
            else {
                break;
            };
            let start = f.cut + offset;
            length = code[start..]
                .iter()
                .zip(&key[f.cut..f.cut + length])
                .take_while(|(a, b)| a == b && !matches!(a.op, JMP | NEXT | JZ))
                .count();
            starts.push(start);
        }
        if starts.len() != keys.len() {
            continue;
        }
        while length >= MIN
            && keys
                .iter()
                .zip(&starts)
                .any(|((_, safe), start)| !safe[start + length])
        {
            length -= 1;
        }
        if length >= MIN && best.as_ref().is_none_or(|(_, n)| length > *n) {
            best = Some((starts, length));
        }
    }
    best
}

fn segment(code: &[Inst], start: usize, end: usize) -> Vec<Inst> {
    let mut part = code[start..end].to_vec();
    for i in &mut part {
        if matches!(i.op, JZ | JMP | NEXT) {
            i.target -= start;
        }
    }
    part
}

impl Plan {
    pub fn new(variants: &[Instances], dedicated: &[bool], strategy: Strategy) -> Self {
        #[derive(PartialEq, Eq, PartialOrd, Ord)]
        enum Key {
            Dedicated(usize),
            Shape(Vec<Inst>),
            Prefix(Vec<Inst>),
        }
        let mut families: Vec<Family> = Vec::new();
        let mut groups = BTreeMap::new();
        let mut entries = Vec::new();
        let mut dispatch = vec![0; variants.len()];
        for (id, instances) in variants.iter().enumerate() {
            let code = shape(&instances[0]);
            let safe = cuts(&code);
            let key = if dedicated[id] {
                // Every definition already has a single verified body.
                // A unique type cannot dispatch to an instance selector.
                Key::Dedicated(id)
            } else if let Some(first) =
                (4..=code.len()).find(|&n| safe[n] && strategy != Strategy::Specialized)
            {
                Key::Prefix(code[..first].to_vec())
            } else {
                Key::Shape(code.clone())
            };
            let index = *groups.entry(key).or_insert_with(|| {
                families.push(Family {
                    members: Vec::new(),
                    cut: code.len(),
                    safe: safe.clone(),
                    shared: strategy == Strategy::Shared,
                });
                families.len() - 1
            });
            let f = &mut families[index];
            if let Some(&first) = f.members.first() {
                let same = code
                    .iter()
                    .zip(shape(&variants[first][0][..f.cut]))
                    .take_while(|(a, b)| *a == b)
                    .count();
                for (allowed, other) in f.safe.iter_mut().zip(safe) {
                    *allowed &= other;
                }
                f.cut = (0..=same).rev().find(|&n| f.safe[n]).unwrap_or(0);
            }
            dispatch[id] = if f.shared && !f.members.is_empty() {
                dispatch[f.members[0]]
            } else {
                entries.push(id);
                entries.len() - 1
            };
            f.members.push(id);
        }
        Self {
            families,
            entries,
            dispatch,
        }
    }

    pub fn emit(
        &self,
        out: &mut String,
        variants: &[Instances],
        pool: &mut x87::Pool,
    ) -> Vec<Vec<Vec<u8>>> {
        let mut args = vec![Vec::new(); variants.len()];
        for f in &self.families {
            let first = f.members[0];
            if f.members.len() == 1 {
                writeln!(out, "\nnode_{first}:").unwrap();
                args[first] = x87::emit(out, &variants[first], pool);
                out.push_str("    jmp vm_next\n");
                continue;
            }
            let prefix: Instances = f
                .members
                .iter()
                .flat_map(|&id| variants[id].iter())
                .map(|code| code[..f.cut].to_vec())
                .collect();
            let wide = f.members.len() > 256;
            if f.shared {
                writeln!(out, "\nnode_{first}:").unwrap();
            } else {
                writeln!(out, "\ncommon_{first}:").unwrap();
            }
            let mut columns = x87::emit(out, &prefix, pool).into_iter();
            if f.shared {
                // Consume the selector only after the prefix, so it remains
                // valid across random calls and other register clobbers.
                let reg = if wide { "eax" } else { "al" };
                writeln!(out, "    {}", if wide { "lodsd" } else { "lodsb" }).unwrap();
                for (choice, id) in f.members.iter().enumerate().skip(1) {
                    writeln!(out, "    cmp {reg}, {choice}\n    je tail_{id}").unwrap();
                }
            } else {
                out.push_str("    ret\n");
            }
            // Place a reusable middle block out of the fall-through path.
            let middle = continuation(f, variants);
            let mut common = String::new();
            let mut middle_args = Vec::new();
            if let Some((starts, len)) = &middle {
                writeln!(common, "resume_{first}:").unwrap();
                let parts: Instances = f
                    .members
                    .iter()
                    .zip(starts)
                    .flat_map(|(&id, &start)| {
                        variants[id]
                            .iter()
                            .map(move |body| segment(body, start, start + len))
                    })
                    .collect();
                middle_args = x87::emit(&mut common, &parts, pool);
                common.push_str("    ret\n");
            }
            let mut middle_args = middle_args.into_iter();
            for (choice, &id) in f.members.iter().enumerate() {
                if f.shared {
                    writeln!(out, "tail_{id}:").unwrap();
                } else {
                    writeln!(out, "node_{id}:\n    call common_{first}").unwrap();
                }
                let mut end = f.cut;
                let mut gap_args = Vec::new();
                if let Some((starts, len)) = &middle {
                    let start = starts[choice];
                    let gap: Instances = variants[id]
                        .iter()
                        .map(|body| segment(body, f.cut, start))
                        .collect();
                    gap_args = x87::emit(out, &gap, pool);
                    writeln!(out, "    call resume_{first}\nexit_{id}:").unwrap();
                    end = start + len;
                }
                let mut gap_args = gap_args.into_iter();
                let tails: Instances = variants[id]
                    .iter()
                    .map(|code| segment(code, end, code.len()))
                    .collect();
                for tail in x87::emit(out, &tails, pool) {
                    let mut row = columns.next().unwrap();
                    if f.shared {
                        if wide {
                            row.extend((choice as u32).to_le_bytes());
                        } else {
                            row.push(choice as u8);
                        }
                    }
                    if middle.is_some() {
                        row.extend(gap_args.next().unwrap());
                        row.extend(middle_args.next().unwrap());
                    }
                    row.extend(tail);
                    args[id].push(row);
                }
                out.push_str("    jmp vm_next\n");
            }
            out.push_str(&common);
        }
        args
    }
}
