use crate::dsp::{Binding, Function, Kind, Op, Program, Slot, Type, Value};

pub(super) fn expand(ir: &mut Program) -> Result<(), String> {
    if ir.functions.is_empty() {
        return Ok(());
    }
    let mut expanded = Expansion {
        base: ir.bindings.len(),
        body: Program::default(),
        remaining: 65_536,
    };
    expanded.inline(&ir.functions, &ir.ops, &ir.types, &[], 0)?;
    ir.bindings.extend(expanded.body.bindings);
    ir.ops = expanded.body.ops;
    ir.types = expanded.body.types;
    ir.functions.clear();
    Ok(())
}

struct Expansion {
    base: usize,
    body: Program,
    remaining: usize,
}

impl Expansion {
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
            kind: Kind::Local,
            initial: 0.,
            integer: None,
            length: None,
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
                Op::If(x) => Op::If(remap(x)),
                Op::Write(s, x) => Op::Write(s, remap(x)),
                Op::Index(s, x) => Op::Index(s, remap(x)),
                Op::SetIndex(s, x, y) => Op::SetIndex(s, remap(x), remap(y)),
                _ => op.clone(),
            };
            values.push(self.emit(instruction, ty));
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        stack::Patch,
        vm::{Frame, Graph},
    };

    // SPEC.md §7 – ADSR och röstlivslängd i stackspelaren, Slump och OSC i stackspelaren
    #[test]
    fn nested_calls_evaluate_unused_and_repeated_arguments_once_in_order() {
        let source = "fn twice(x) { return x+x; }
            fn choose(a,b,c) { return twice(c)-a; }
            audioout l,r; gtin g,t;
            if (g) { l = random() - choose(random(),random(),twice(random())); }
            r = random();";
        let mut graph = Graph::default();
        graph.add(source).unwrap();
        let reference = graph.compile(48000).unwrap();
        let patch = Patch::compile(&[source], 48000).unwrap();
        let mut a = reference.voice_with_seed(47);
        let mut b = patch.voice_with_seed(47);
        for gate in [true, false, true, true] {
            let mut frame = Frame {
                gate,
                ..Frame::default()
            };
            assert_eq!(a.process(&mut frame).audio, b.process(&mut frame));
        }
    }

    // SPEC.md §7 – ADSR och röstlivslängd i stackspelaren
    #[test]
    fn excessive_depth_and_exponential_expansion_are_rejected() {
        use std::fmt::Write;
        for (count, double) in [(40, false), (18, true)] {
            let mut source = String::from("fn f0(){return 1;}");
            for i in 1..=count {
                let prev = i - 1;
                write!(source, "fn f{i}(){{return f{prev}()").unwrap();
                if double {
                    write!(source, "+f{prev}()").unwrap();
                }
                source.push_str(";}");
            }
            write!(source, "out y; y=f{count}();").unwrap();
            let mut ir = crate::dsp::compile(&source).unwrap();
            assert!(expand(&mut ir).is_err());
        }
    }
}
