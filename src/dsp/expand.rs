use crate::dsp::{Binding, Function, Kind, Op, Program, Slot, Type, Value};

pub(crate) fn expand(ir: &mut Program) -> Result<(), String> {
    if ir.functions.is_empty() {
        return Ok(());
    }
    let mut expanded = Expansion {
        bindings: &ir.bindings,
        base: ir.bindings.len(),
        body: Program::default(),
        remaining: 65_536,
    };
    expanded.inline(&ir.functions, &ir.ops, &ir.types, &[], 0)?;
    let body = expanded.body;
    ir.bindings.extend(body.bindings);
    ir.ops = body.ops;
    ir.types = body.types;
    ir.functions.clear();
    Ok(())
}

struct Expansion<'a> {
    bindings: &'a [Binding],
    base: usize,
    body: Program,
    remaining: usize,
}

impl Expansion<'_> {
    fn emit(&mut self, op: Op, ty: Option<Type>) -> Value {
        let value = Value(self.body.ops.len());
        self.body.ops.push(op);
        self.body.types.push(ty);
        value
    }

    fn save(&mut self, value: Value) -> Slot {
        let slot = Slot(self.base + self.body.bindings.len());
        self.body.bindings.push(Binding {
            name: String::new(),
            port_label: None,
            kind: Kind::Local,
            initial: 0.,
            integer: (self.body.types[value.0] == Some(Type::Int)).then_some(0),
            length: None,
            table: None,
            control: None,
        });
        self.emit(Op::Write(slot, value), None);
        slot
    }

    fn inline(
        &mut self,
        functions: &[Function],
        ops: &[Op],
        types: &[Option<Type>],
        params: &[Slot],
        depth: usize,
    ) -> Result<Vec<Value>, String> {
        if depth > 32 {
            return Err("Function nesting too deep".into());
        }
        // Charge every visit, including calls that ultimately emit no arithmetic.
        self.remaining = self
            .remaining
            .checked_sub(ops.len())
            .ok_or("Function expansion too large")?;
        let mut values = Vec::with_capacity(ops.len());
        for (op, &ty) in ops.iter().zip(types) {
            let remap = |v: Value| values[v.0];
            let instruction = match *op {
                Op::Call(id, ref args) => {
                    let f = &functions[id];
                    let slots: Vec<_> = args.iter().map(|&v| self.save(remap(v))).collect();
                    let body = self.inline(functions, &f.ops, &f.types, &slots, depth + 1)?;
                    values.push(body[f.result.0]);
                    continue;
                }
                // The stack compiler defers expressions until their consumer.
                // Freeze each draw here, even one preceding a call in the same expression.
                Op::Random => {
                    let draw = self.emit(Op::Random, ty);
                    Op::Read(self.save(draw))
                }
                Op::Parameter(i) => Op::Read(params[i]),
                Op::Unary(u, x) => Op::Unary(u, remap(x)),
                Op::Binary(b, x, y) => Op::Binary(b, remap(x), remap(y)),
                Op::Cast(t, x) => Op::Cast(t, remap(x)),
                Op::LoopGuard(x) => Op::LoopGuard(remap(x)),
                Op::If(x) => Op::If(remap(x)),
                Op::Write(s, x) => Op::Write(s, remap(x)),
                Op::Index(s, x) => Op::Index(s, remap(x)),
                Op::SetIndex(s, x, y) => Op::SetIndex(s, remap(x), remap(y)),
                _ => op.clone(),
            };
            // A later argument can modify the project memory read here.
            // Stack code defers expressions until their consumer, so capture
            // the old value now, whether scalar or indexed.
            let shared = matches!(op, Op::Read(s) | Op::Index(s, _)
                if self.bindings[s.0].project_offset().is_some() && self.bindings[s.0].table.is_none());
            let mut value = self.emit(instruction, ty);
            if shared {
                let slot = self.save(value);
                value = self.emit(Op::Read(slot), ty);
            }
            values.push(value);
        }
        Ok(values)
    }
}
