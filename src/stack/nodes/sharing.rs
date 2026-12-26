//! Share a closed prefix of native operations. Each segment has its own
//! operand columns, ESI advances and local NASM label scope.
use super::{Inst, shape, x87};
use crate::{export::Strategy, stack::op::*};
use std::{collections::BTreeMap, fmt::Write};

type Instances = Vec<Vec<Inst>>;

struct Family {
    members: Vec<usize>,
    cut: usize,
    safe: Vec<bool>,
}

pub(super) struct Plan {
    families: Vec<Family>,
    pub entries: Vec<usize>,
    pub dispatch: Vec<usize>,
    shared: bool,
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
    pub fn new(variants: &[Instances], strategy: Strategy) -> Self {
        let shared = strategy == Strategy::Shared;
        let mut families = Vec::new();
        let mut groups = BTreeMap::<Vec<Inst>, usize>::new();
        for (id, instances) in variants.iter().enumerate() {
            let mut safe = Vec::new();
            if strategy != Strategy::Specialized {
                let key = shape(&instances[0]);
                safe = cuts(&key);
                // Amortize call/selector overhead over at least four operations.
                if let Some(first) = (4..=key.len()).find(|&n| safe[n]) {
                    let prefix = key[..first].to_vec();
                    if let Some(&group) = groups.get(&prefix) {
                        let f: &mut Family = &mut families[group];
                        if f.members.len() < 256 {
                            let prototype = &variants[f.members[0]][0];
                            let same = key
                                .iter()
                                .zip(shape(&prototype[..f.cut]))
                                .take_while(|(a, b)| *a == b)
                                .count();
                            for (allowed, other) in f.safe.iter_mut().zip(&safe) {
                                *allowed &= *other;
                            }
                            f.cut = (first..=same)
                                .rev()
                                .find(|&n| f.safe[n])
                                .expect("shared first cut");
                            f.members.push(id);
                            continue;
                        }
                    }
                    groups.insert(prefix, families.len());
                }
            }
            families.push(Family {
                members: vec![id],
                cut: instances[0].len(),
                safe,
            });
        }
        let mut entries = Vec::new();
        let mut dispatch = vec![0; variants.len()];
        for (index, f) in families.iter().enumerate() {
            if shared {
                entries.push(f.members[0]);
            }
            for &id in &f.members {
                dispatch[id] = if shared { index } else { id };
            }
        }
        if !shared {
            entries.extend(0..variants.len());
        }
        Self {
            families,
            entries,
            dispatch,
            shared,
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
            if self.shared {
                writeln!(out, "\nnode_{first}:").unwrap();
            } else {
                writeln!(out, "\ncommon_{first}:").unwrap();
            }
            let mut columns = x87::emit(out, &prefix, pool).into_iter();
            if self.shared {
                // Consume the selector only after the prefix, so it remains
                // valid across random calls and other register clobbers.
                out.push_str("    lodsb\n");
                for (choice, id) in f.members.iter().enumerate().skip(1) {
                    writeln!(out, "    cmp al, {choice}\n    je tail_{id}").unwrap();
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
                if self.shared {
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
                    if self.shared {
                        row.push(choice as u8);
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
