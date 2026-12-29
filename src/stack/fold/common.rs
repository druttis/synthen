//! Specialize one instruction stream for all the instances of a definition.
use super::{Binary, Float, Globals, Int, Kind, Number, Op, StackNode, compact, constant, remap};

#[derive(Clone, Copy, Default)]
struct Fact {
    live: bool,
    seen: bool,
    value: Option<Number>,
}

impl Fact {
    fn observe(&mut self, value: Option<Number>) {
        if !self.seen {
            self.seen = true;
            self.value = value;
        } else {
            self.value = match (self.value, value) {
                (Some(Float(x)), Some(Float(y))) if x.to_bits() == y.to_bits() => value,
                (Some(Int(x)), Some(Int(y))) if x == y => value,
                _ => None,
            };
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Arms {
    yes: bool,
    no: bool,
}

fn analyze(node: &StackNode, globals: Globals, facts: &mut [Fact], arms: &mut [Arms]) {
    let ir = &node.program;
    let mut values = Vec::with_capacity(ir.ops.len());
    let mut locals = vec![None; ir.bindings.len()];
    let mut branches = Vec::new();
    let mut loops = Vec::new();
    let mut dynamic = 0usize;
    let mut live = true;
    for (pc, op) in ir.ops.iter().enumerate() {
        let value = match *op {
            Op::Read(slot) => {
                let b = &ir.bindings[slot.0];
                match b.kind {
                    Kind::Parameter => Some(Number::input(b.control.as_ref(), b.initial)),
                    Kind::Input if !node.inputs.contains_key(&slot.0) => Some(Float(b.initial)),
                    Kind::Local if b.project_offset().is_none() => locals[slot.0],
                    _ => None,
                }
            }
            _ => constant(op, &values, globals),
        };
        values.push(value);
        facts[pc].live |= live;
        // A varying control or mixed cable remains an instance binding even
        // when only a subset of instances reaches this read.
        if live
            || matches!(*op, Op::Read(s) if matches!(ir.bindings[s.0].kind, Kind::Parameter | Kind::Input))
        {
            facts[pc].observe(value);
        }
        match *op {
            Op::If(test) => {
                let choice = values[test.0].map(Number::truth);
                let yes = live && choice != Some(false);
                let no = live && choice != Some(true);
                arms[pc].yes |= yes;
                arms[pc].no |= no;
                branches.push((live, no, pc, choice.is_none()));
                dynamic += usize::from(choice.is_none());
                live = yes;
            }
            Op::Else => {
                let &(_, no, start, _) = branches.last().expect("paired else");
                live = no;
                arms[pc] = arms[start];
            }
            Op::EndIf => {
                let (outer, _, start, unknown) = branches.pop().expect("paired if");
                live = outer;
                dynamic -= usize::from(unknown);
                arms[pc] = arms[start];
            }
            Op::Loop(_, count) => {
                loops.push(live);
                live &= count != 0;
                // A loop may also read a write from a previous iteration.
                if live {
                    locals.fill(None);
                }
                facts[pc].live &= count != 0;
            }
            Op::EndLoop => live = loops.pop().expect("paired loop"),
            Op::Write(slot, v) if live => {
                locals[slot.0] = if dynamic == 0 && loops.is_empty() {
                    values[v.0]
                } else {
                    None
                };
            }
            _ => {}
        }
    }
}

pub(in crate::stack) fn specialize_group(
    nodes: &mut [&mut StackNode],
    globals: impl Iterator<Item = Globals>,
) -> Result<(), String> {
    for node in nodes.iter_mut() {
        super::forward_choices(&mut node.program);
    }
    let Some(first) = nodes.first() else {
        return Ok(());
    };
    let ir = &first.program;
    let mut facts = vec![Fact::default(); ir.ops.len()];
    let mut arms = vec![Arms::default(); ir.ops.len()];
    for (node, globals) in nodes.iter().zip(globals) {
        let same_ops = node.program.ops.len() == ir.ops.len()
            && node
                .program
                .ops
                .iter()
                .zip(&ir.ops)
                .all(|(a, b)| match (a, b) {
                    (Op::Literal(x), Op::Literal(y)) => x.to_bits() == y.to_bits(),
                    _ => a == b,
                });
        if !same_ops
            || node.program.types != ir.types
            || node.program.bindings.len() != ir.bindings.len()
        {
            return Err("Incompatible instruction streams in one DSP definition".into());
        }
        analyze(node, globals, &mut facts, &mut arms);
    }
    let mut keep = Vec::with_capacity(ir.ops.len());
    let mut aliases: Vec<_> = (0..ir.ops.len()).collect();
    let mut ops = ir.ops.clone();
    for (pc, op) in ops.iter_mut().enumerate() {
        if matches!(op, Op::If(_) | Op::Else | Op::EndIf) {
            keep.push(arms[pc].yes && arms[pc].no);
        } else {
            keep.push(facts[pc].live);
        }
        if let Some(value) = facts[pc].value {
            *op = match value {
                Float(x) => Op::Literal(x),
                Int(n) => Op::Integer(n),
            };
        } else if let Op::Binary(Binary::Mul, x, y) = *op {
            for (factor, signal) in [(x, y), (y, x)] {
                if ir.types[signal.0] != ir.types[pc] {
                    continue;
                }
                match facts[factor.0].value {
                    Some(Int(1) | Float(1.)) => {
                        aliases[pc] = aliases[signal.0];
                        keep[pc] = false;
                        break;
                    }
                    // Dropping an arbitrary signal might drop a random
                    // draw, a function call, a NaN, or the sign of zero.
                    Some(Int(0)) if matches!(ir.ops[signal.0], Op::Read(_)) => {
                        *op = Op::Integer(0);
                        break;
                    }
                    Some(Float(z))
                        if z == 0.
                            && matches!(ir.ops[signal.0], Op::Read(s) if matches!(ir.bindings[s.0].kind, Kind::Gate | Kind::Trigger)) =>
                    {
                        *op = Op::Literal(z);
                        break;
                    }
                    _ => {}
                }
            }
        }
        remap(op, &aliases);
    }
    for node in nodes {
        node.program.ops.clone_from(&ops);
        compact(&mut node.program, keep.clone());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::{Slot, compile};

    fn node(source: &str) -> StackNode {
        StackNode {
            global: false,
            selected: true,
            index: 0,
            program: compile(source).unwrap(),
            inputs: Default::default(),
        }
    }

    fn group(a: &mut StackNode, b: &mut StackNode) {
        specialize_group(
            &mut [&mut *a, &mut *b],
            std::iter::repeat(Globals {
                rate: 48000.,
                bpm: 120.,
            }),
        )
        .unwrap();
        assert_eq!(a.program.ops, b.program.ops);
        assert_eq!(a.program.types, b.program.types);
    }

    // SPEC.md §52.2 – Gemensam specialisering
    #[test]
    fn dynamic_writes_and_previous_iterations_invalidate_local_choices() {
        let source = "gtin g,t; int choice; audioout l,r;
            choice=0;
            if g {choice=1;}
            if choice {l=random();}
            choice=0;
            for i in 0..2 {if choice {r=random();} choice=1;}
            for j in 0..0 {r=random();}";
        let mut a = node(source);
        let mut b = node(source);
        group(&mut a, &mut b);
        let ops = &a.program.ops;
        assert_eq!(ops.iter().filter(|op| matches!(op, Op::If(_))).count(), 3);
        assert_eq!(ops.iter().filter(|op| matches!(op, Op::Random)).count(), 2);
        assert_eq!(
            ops.iter().filter(|op| matches!(op, Op::Loop(..))).count(),
            1
        );
        assert_eq!(ops.iter().filter(|op| matches!(op, Op::EndLoop)).count(), 1);
    }

    // SPEC.md §52.2 – Gemensam specialisering
    #[test]
    fn nested_choices_keep_only_the_union_and_reachable_random_calls() {
        let source = r#"param mode "Mode" ["A","B","C","D"]; int choice; out o;
            choice=mode;
            if choice==0 {o=random();}
            else {if choice==1 {o=111.;}
                else {if choice==2 {o=random()+222.;} else {o=333.;}}}"#;
        let mut a = node(source);
        let mut b = node(source);
        b.program.bindings[0].initial = 2.;
        group(&mut a, &mut b);
        let ops = &a.program.ops;
        assert_eq!(ops.iter().filter(|op| matches!(op, Op::If(_))).count(), 1);
        assert_eq!(ops.iter().filter(|op| matches!(op, Op::Random)).count(), 2);
        assert!(ops.contains(&Op::Literal(222.)));
        assert!(!ops.contains(&Op::Literal(111.)));
        assert!(!ops.contains(&Op::Literal(333.)));
        assert!(ops.contains(&Op::Read(Slot(0))));
    }

    // SPEC.md §52.2 – Gemensam specialisering
    #[test]
    fn common_defaults_and_quantized_controls_keep_mixed_inputs_and_signed_zero_distinct() {
        let source = r#"in mix = 0.5; in bias = 0.125; nparam gain "Gain" [0,1]; param sign;
            audioout l,r; l=mix*gain+bias; r=sign;"#;
        let mut a = node(source);
        let mut b = node(source);
        a.program.bindings[2].initial = 0.501;
        b.program.bindings[2].initial = 0.499;
        b.program.bindings[3].initial = -0.;
        b.inputs.insert(0, vec![(3, 6)]);
        let bindings = b.program.bindings.clone();
        group(&mut a, &mut b);
        let ops = &a.program.ops;
        assert!(ops.contains(&Op::Read(Slot(0))));
        assert!(ops.contains(&Op::Read(Slot(3))));
        assert!(ops.contains(&Op::Literal(0.125)));
        assert!(ops.contains(&Op::Literal(0.5)));
        assert_eq!(b.program.bindings, bindings);
        assert_eq!(b.inputs[&0], [(3, 6)]);
    }

    // SPEC.md §52.2 – Gemensam specialisering
    #[test]
    fn unity_forwards_the_draw_and_zero_cannot_skip_it() {
        for gain in [0., 1.] {
            let source = "param gain; gtin g,t; audioout l,r; l=random()*gain; r=g*gain;";
            let mut a = node(source);
            let mut b = node(source);
            a.program.bindings[0].initial = gain;
            b.program.bindings[0].initial = gain;
            group(&mut a, &mut b);
            let ops = &a.program.ops;
            assert_eq!(ops.iter().filter(|op| matches!(op, Op::Random)).count(), 1);
            assert_eq!(
                ops.iter()
                    .filter(|op| matches!(op, Op::Binary(Binary::Mul, ..)))
                    .count(),
                usize::from(gain == 0.)
            );
        }
    }
}
