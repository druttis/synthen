//! A call site is either one dynamic definition or a sequence of VM operations.
//! Keep physical opcodes out of the IR until complete streams have been interned.
use super::{Inst, builtin::Builtin, lower_vm};
use std::collections::BTreeSet;

/// A fan-in and its stack shuffles can span several caller-side records.
/// Join only linear routing instructions that lower completely. Never move a
/// read past a DSP call or cross the Global/Voice boundary.
pub(super) fn join_routes(batch: &mut super::sharing::Bodies<'_>) {
    let prefix = batch.prefix;
    let mut previous_route = false;
    let nodes = std::mem::take(&mut batch.nodes);
    let names = std::mem::take(&mut batch.names);
    for (pos, (mut body, name)) in nodes.into_iter().zip(names).enumerate() {
        let route = name.1.is_none() && lower_vm::lower(&body).is_some();
        if route && previous_route && pos != prefix {
            batch.nodes.last_mut().unwrap().append(&mut body);
        } else {
            batch.nodes.push(body);
            batch.names.push(name);
        }
        if pos + 1 == prefix {
            batch.prefix = batch.nodes.len();
        }
        previous_route = route;
    }
}

pub(super) enum Call {
    Dynamic(usize),
    Fixed(Vec<Vec<(Builtin, Vec<u8>)>>),
}

#[derive(Default)]
pub(super) struct Program {
    pub calls: Vec<Call>,
    pub ops: Vec<Builtin>,
}

impl Program {
    pub fn select(
        enabled: bool,
        variants: &mut Vec<Vec<Vec<Inst>>>,
        labels: &mut Vec<Option<&str>>,
        dedicated: &mut Vec<bool>,
    ) -> Self {
        let mut result = Self::default();
        let mut ids = BTreeSet::new();
        let mut next = 0;
        for (old, instances) in variants.iter().enumerate() {
            if enabled
                && let Some(rows) = instances
                    .iter()
                    .map(|code| lower_vm::lower(code))
                    .collect::<Option<Vec<_>>>()
                && rows
                    .iter()
                    .all(|row| row.iter().map(|x| x.0).eq(rows[0].iter().map(|x| x.0)))
            {
                for (op, _) in &rows[0] {
                    if ids.insert(*op) {
                        result.ops.push(*op);
                    }
                }
                result.calls.push(Call::Fixed(rows));
            } else {
                labels[next] = labels[old];
                dedicated[next] = dedicated[old];
                result.calls.push(Call::Dynamic(next));
                next += 1;
            }
        }
        let mut keep = result.calls.iter();
        variants.retain(|_| matches!(keep.next(), Some(Call::Dynamic(_))));
        labels.truncate(next);
        dedicated.truncate(next);
        result
    }
}

// SPEC.md §81.1 – Patchprogram, §52.2 – Gemensam specialisering
#[test]
fn keep_the_whole_dynamic_definition_when_instances_disagree() {
    use crate::stack::op::CONST;
    let constant = |v: f32| {
        vec![Inst {
            op: CONST,
            arg: v.to_bits(),
            ..Default::default()
        }]
    };
    let mut variants = vec![
        vec![constant(0.)],
        vec![constant(1.), constant(0.5)],
        vec![constant(0.), constant(1.)],
    ];
    let mut labels = vec![Some("one"), Some("two"), Some("three")];
    let mut dedicated = vec![true, false, true];
    let program = Program::select(true, &mut variants, &mut labels, &mut dedicated);
    assert_eq!(program.ops, [Builtin::Zero]);
    assert!(matches!(
        program.calls.as_slice(),
        [Call::Fixed(_), Call::Dynamic(0), Call::Dynamic(1)]
    ));
    assert_eq!(labels, [Some("two"), Some("three")]);
    assert_eq!(dedicated, [false, true]);
    assert_eq!(variants[0], [constant(1.), constant(0.5)]);
}
