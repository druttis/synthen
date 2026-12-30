//! Materialize one expensive, proven integer column of a fixed loop.
//! The existing project-table backend handles sharing and unsigned loads.
use super::{BTreeMap, Binary, Globals, Kind, Op, Program, StackNode, remap, static_loop};
use crate::dsp::{Binding, Control, Slot, Type, Value};
use std::sync::Arc;

pub(in crate::stack) struct Lookup {
    pc: usize,
    counter: Slot,
    offset: usize,
    data: Arc<[u16]>,
    bases: Vec<i32>,
    indexed: bool,
}

// Count arithmetic feeding each store. This is only a selection heuristic.
// The separate per-iteration proof decides whether replacement is safe.
fn costs(ir: &Program) -> Vec<usize> {
    let mut locals = vec![0; ir.bindings.len()];
    let mut cost = vec![0usize; ir.ops.len()];
    for (pc, op) in ir.ops.iter().enumerate() {
        cost[pc] = match *op {
            // Prefer a binding or tempo calculation over cheap counter math.
            Op::Read(s) if ir.bindings[s.0].kind == Kind::Parameter => 2,
            Op::Global(_) => 2,
            Op::Read(s) => locals[s.0],
            Op::Cast(_, x) | Op::Unary(_, x) => cost[x.0] + 1,
            Op::Binary(_, x, y) => 1 + cost[x.0] + cost[y.0],
            Op::Write(s, v) => {
                locals[s.0] = locals[s.0].max(cost[v.0]);
                cost[v.0]
            }
            _ => 0,
        }
        .min(100000);
    }
    cost
}

impl Lookup {
    pub(in crate::stack) fn plan<'a>(
        mut instances: impl Iterator<Item = (&'a StackNode, Globals)>,
        offset: usize,
    ) -> Option<Self> {
        let (first, globals) = instances.next()?;
        let ir = &first.program;
        let counter = ir.ops.iter().find_map(|op| match *op {
            Op::Loop(s, _) => Some(s),
            _ => None,
        })?;
        let mut columns = vec![static_loop::rows(first, globals)];
        if columns[0].is_empty() {
            return None;
        }
        for (node, globals) in instances {
            if node.program.ops != ir.ops {
                return None;
            }
            columns.push(static_loop::rows(node, globals));
        }
        let cost = costs(ir);
        let pc = columns[0]
            .keys()
            .copied()
            .filter(|pc| {
                cost[*pc] >= 9
                    && columns.iter().all(|c| c.contains_key(pc))
                    && columns.iter().any(|c| c[pc].iter().any(Option::is_some))
            })
            .max_by_key(|&pc| cost[pc])?;
        // A uniform row needs only a single word, regardless of iteration count.
        let indexed = columns.iter().any(|c| {
            let mut row = c[&pc].iter().flatten();
            row.next().is_some_and(|x| row.any(|y| x != y))
        });
        let mut data = Vec::new();
        let mut starts = BTreeMap::new();
        let mut bases = Vec::new();
        for column in columns {
            let row = &column[&pc];
            let Some(last) = row.iter().rposition(Option::is_some) else {
                // The selected write never executes on this instance.
                bases.push(0);
                continue;
            };
            let words = if indexed {
                row[..=last]
                    .iter()
                    .map(|w| w.unwrap_or(0))
                    .collect::<Vec<_>>()
            } else {
                vec![row[last]?]
            };
            let base = *starts.entry(words.clone()).or_insert_with(|| {
                let base = data.len();
                data.extend(words);
                base
            });
            if data.len() > 1024 {
                return None;
            }
            bases.push(base as i32);
        }
        Some(Self {
            pc,
            counter,
            offset,
            data: data.into(),
            bases,
            indexed,
        })
    }

    pub(in crate::stack) fn len(&self) -> usize {
        self.data.len()
    }

    pub(in crate::stack) fn apply(self, group: &mut [&mut StackNode]) {
        for (node, base) in group.iter_mut().zip(self.bases) {
            let ir = &mut node.program;
            let table = Slot(ir.bindings.len());
            ir.bindings.push(Binding {
                name: format!("@project:{}", self.offset),
                port_label: None,
                kind: Kind::Local,
                initial: 0.,
                integer: Some(0),
                table: Some(self.data.clone()),
                control: None,
                length: Some(self.data.len()),
            });
            let index = Slot(ir.bindings.len());
            ir.bindings.push(Binding {
                name: "@lookup".into(),
                port_label: None,
                kind: Kind::Parameter,
                initial: base as f32,
                integer: Some(base),
                table: None,
                control: Some(Control::table_offset()),
                length: None,
            });
            let pc = self.pc;
            let mut load = vec![Op::Read(index)];
            if self.indexed {
                load.push(Op::Read(self.counter));
                load.push(Op::Binary(Binary::Add, Value(pc), Value(pc + 1)));
            }
            load.push(Op::Index(table, Value(pc + load.len() - 1)));
            let n = load.len();
            let indices: Vec<_> = (0..ir.ops.len())
                .map(|i| if i < pc { i } else { i + n })
                .collect();
            for op in &mut ir.ops[pc..] {
                remap(op, &indices);
            }
            let Op::Write(_, value) = &mut ir.ops[pc] else {
                unreachable!()
            };
            *value = Value(pc + n - 1);
            ir.ops.splice(pc..pc, load);
            ir.types
                .splice(pc..pc, std::iter::repeat_n(Some(Type::Int), n));
        }
    }
}
