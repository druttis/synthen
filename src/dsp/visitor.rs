//! Shared, backend-independent passes over typed value instructions.
use super::number::Number;
use super::{Binary, Program, ScriptNode, Type, Unary, Value};

/// Read-only consumers can produce an independent backend representation.
pub trait ScriptVisitor {
    type Output;
    fn visit_script(&mut self, program: &Program) -> Self::Output;
}

pub struct BasicScriptVisitor;

impl BasicScriptVisitor {
    pub fn run(&self, program: &mut Program) {
        for f in &mut program.functions {
            self.body(&mut f.ops, &mut f.types, Some(&mut f.result));
        }
        self.body(&mut program.ops, &mut program.types, None);
    }

    fn body(
        &self,
        ops: &mut Vec<ScriptNode>,
        types: &mut Vec<Option<Type>>,
        result: Option<&mut Value>,
    ) {
        ConstantFoldingScriptVisitor.run(ops);
        DeadCodeVisitor.run(ops, types, result);
    }
}

struct ConstantFoldingScriptVisitor;

impl ConstantFoldingScriptVisitor {
    fn run(&self, ops: &mut [ScriptNode]) {
        // Each operand refers to an earlier instruction. Replacing a node in
        // place makes its value immediately available to later expressions.
        for pc in 0..ops.len() {
            if let Some(value) = self.evaluate(&ops[..pc], &ops[pc]) {
                ops[pc] = match value {
                    Number::Int(n) => ScriptNode::Integer(n),
                    // Definition matching compares literal f32 values. Keep
                    // negative zero as an expression so it cannot merge with +0.
                    Number::Float(x) if x.is_finite() && x.to_bits() != (-0.0f32).to_bits() => {
                        ScriptNode::Literal(x)
                    }
                    Number::Float(_) => continue,
                };
            }
        }
    }

    fn evaluate(&self, previous: &[ScriptNode], node: &ScriptNode) -> Option<Number> {
        let constant = |v: Value| match previous[v.0] {
            ScriptNode::Integer(n) => Some(Number::Int(n)),
            ScriptNode::Literal(x) if x.is_finite() => Some(Number::Float(x)),
            _ => None,
        };
        Some(match *node {
            ScriptNode::Cast(ty, v) => constant(v)?.cast(ty),
            ScriptNode::Unary(op @ (Unary::Neg | Unary::Not | Unary::Abs), v) => {
                constant(v)?.unary(op)
            }
            ScriptNode::Binary(op, a, b)
                if !matches!(op, Binary::PhaseAdd | Binary::Min | Binary::Max) =>
            {
                constant(a)?.binary(op, constant(b)?)
            }
            _ => return None,
        })
    }
}

struct DeadCodeVisitor;

impl DeadCodeVisitor {
    fn run(
        &self,
        ops: &mut Vec<ScriptNode>,
        types: &mut Vec<Option<Type>>,
        result: Option<&mut Value>,
    ) {
        let mut live = vec![false; ops.len()];
        if let Some(v) = &result {
            live[v.0] = true;
        }
        for pc in (0..ops.len()).rev() {
            // Keep every statement, including control flow. A function may
            // change project memory or draw from the shared random stream.
            live[pc] |=
                types[pc].is_none() || matches!(ops[pc], ScriptNode::Random | ScriptNode::Call(..));
            if live[pc] {
                inputs(&mut ops[pc], |v| live[v.0] = true);
            }
        }
        if live.iter().all(|&keep| keep) {
            return;
        }
        let mut indices = vec![0; ops.len()];
        let mut next = 0;
        for (pc, keep) in live.into_iter().enumerate() {
            if keep {
                indices[pc] = next;
                inputs(&mut ops[pc], |v| v.0 = indices[v.0]);
                ops.swap(pc, next);
                types.swap(pc, next);
                next += 1;
            }
        }
        ops.truncate(next);
        types.truncate(next);
        if let Some(v) = result {
            v.0 = indices[v.0];
        }
    }
}

fn inputs(op: &mut ScriptNode, mut visit: impl FnMut(&mut Value)) {
    use ScriptNode::*;
    match op {
        Unary(_, v) | Cast(_, v) | Write(_, v) | Index(_, v) | If(v) => visit(v),
        Binary(_, a, b) | SetIndex(_, a, b) => {
            visit(a);
            visit(b);
        }
        Call(_, args) => args.iter_mut().for_each(visit),
        Random | Integer(_) | Loop(..) | EndLoop | Parameter(_) | Literal(_) | Global(_)
        | Read(_) | Else | EndIf => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::{Slot, compile};

    // SPEC.md §83.1 – Representationer och pass
    #[test]
    fn folding_keeps_value_ids_and_typed_precision_until_compaction() {
        let mut p =
            compile("int i; out y; i=2147483647+1; y=(16777216.0+1.0)-16777216.0;").unwrap();
        let count = p.ops.len();
        ConstantFoldingScriptVisitor.run(&mut p.ops);
        assert_eq!(p.ops.len(), count);
        assert!(p.ops.contains(&ScriptNode::Integer(i32::MIN)));
        let Some(ScriptNode::Write(_, v)) = p.ops.last() else {
            panic!()
        };
        assert_eq!(p.ops[v.0], ScriptNode::Literal(0.0));
        assert_eq!(p.types[v.0], Some(Type::Float));
    }

    // SPEC.md §83.1 – Representationer och pass
    #[test]
    fn negative_zero_does_not_merge_with_the_positive_definition() {
        let definition = |source| {
            let mut program = compile(source).unwrap();
            BasicScriptVisitor.run(&mut program);
            program.into_node_identity()
        };
        assert_ne!(
            definition("out y; y = -0.0;"),
            definition("out y; y = 0.0;")
        );
    }

    // SPEC.md §83.1 – Representationer och pass
    #[test]
    fn dead_code_keeps_effects_and_remaps_results_and_arguments() {
        use ScriptNode::*;
        let mut ops = vec![
            Integer(9),
            Random,
            Literal(1.0),
            Call(0, vec![Value(2)]),
            Write(Slot(0), Value(2)),
        ];
        let mut types = vec![
            Some(Type::Int),
            Some(Type::Float),
            Some(Type::Float),
            Some(Type::Float),
            None,
        ];
        let mut result = Value(2);
        DeadCodeVisitor.run(&mut ops, &mut types, Some(&mut result));
        assert_eq!(
            ops,
            [
                Random,
                Literal(1.0),
                Call(0, vec![Value(1)]),
                Write(Slot(0), Value(1))
            ]
        );
        assert_eq!(result, Value(1));
        assert_eq!(
            types,
            [
                Some(Type::Float),
                Some(Type::Float),
                Some(Type::Float),
                None
            ]
        );
    }
}
