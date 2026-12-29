//! Lower pure node expressions to scalar Cranelift values. The parser has
//! already inserted mixed-type conversions and checked phase arguments.
use crate::dsp::{Binary, Op, Program, Type, Unary};
use crate::vm::number::Number::{Float, Int};
use cranelift_codegen::ir::{
    InstBuilder, Value,
    condcodes::{FloatCC, IntCC},
    types::{F32, I32},
};
use cranelift_frontend::FunctionBuilder;

pub(super) fn expression(
    b: &mut FunctionBuilder<'_>,
    op: &Op,
    values: &[Option<Value>],
    program: &Program,
    globals: Value,
    budget: &mut usize,
) -> Option<Value> {
    Some(match *op {
        Op::Literal(x) => b.ins().f32const(x),
        Op::Integer(i) => b.ins().iconst(I32, i64::from(i)),
        Op::Global(g) => super::global(b, globals, g),
        Op::Cast(ty, src) => {
            let x = values[src.0]?;
            match (b.func.dfg.value_type(x), ty) {
                (I32, Type::Float) => b.ins().fcvt_from_sint(F32, x),
                (F32, Type::Int) => b.ins().fcvt_to_sint_sat(I32, x),
                _ => x,
            }
        }
        Op::Unary(op, src) => unary(b, op, values[src.0]?),
        Op::Binary(op, a, c) => binary(b, op, values[a.0]?, values[c.0]?),
        Op::Call(id, ref args) => {
            let f = &program.functions[id];
            // Count every invocation, even if the same function has already
            // been lowered elsewhere in a diamond-shaped call graph.
            *budget = budget.checked_sub(f.ops.len())?;
            let mut locals = Vec::with_capacity(f.ops.len());
            for op in &f.ops {
                let result = match *op {
                    Op::Parameter(i) => values[args[i].0]?,
                    _ => expression(b, op, &locals, program, globals, budget)?,
                };
                locals.push(Some(result));
            }
            locals[f.result.0]?
        }
        _ => return None,
    })
}

pub(super) fn truth(b: &mut FunctionBuilder<'_>, x: Value) -> Value {
    if b.func.dfg.value_type(x) == I32 {
        b.ins().icmp_imm_s(IntCC::NotEqual, x, 0)
    } else {
        let zero = b.ins().f32const(0.0);
        b.ins().fcmp(FloatCC::NotEqual, x, zero)
    }
}

fn unary(b: &mut FunctionBuilder<'_>, op: Unary, x: Value) -> Value {
    use Unary::*;
    let integer = b.func.dfg.value_type(x) == I32;
    match op {
        Neg if integer => b.ins().ineg(x),
        Neg => b.ins().fneg(x),
        Abs if integer => b.ins().iabs(x),
        Abs => b.ins().fabs(x),
        Not => {
            let flag = truth(b, x);
            let negated = b.ins().bxor_imm_u(flag, 1);
            b.ins().uextend(I32, negated)
        }
        Floor => b.ins().floor(x),
        Ceil => b.ins().ceil(x),
        Round if integer => x,
        Round => {
            let rounded = b.ins().nearest(x);
            let limit = b.ins().f32const(2_147_483_648.0);
            // Ordered comparison rejects NaN as well as positive overflow.
            let valid = b.ins().fcmp(FloatCC::LessThan, rounded, limit);
            let result = b.ins().fcvt_to_sint_sat(I32, rounded);
            let invalid = b.ins().iconst(I32, i64::from(i32::MIN));
            b.ins().select(valid, result, invalid)
        }
        Fract => {
            let floor = b.ins().floor(x);
            b.ins().fsub(x, floor)
        }
        Sin => helper(b, sine as *const (), &[x], F32),
        Exp2 => helper(b, exp2 as *const (), &[x], F32),
        AFract => helper(b, afract as *const (), &[x], F32),
        PhaseFloat => helper(b, phase_float as *const (), &[x], F32),
        PhaseSin => helper(b, phase_sin as *const (), &[x], F32),
        PhaseSaw => helper(b, phase_saw as *const (), &[x], F32),
        PhaseSquare => helper(b, phase_square as *const (), &[x], F32),
        PhaseTri => helper(b, phase_tri as *const (), &[x], F32),
    }
}

fn binary(b: &mut FunctionBuilder<'_>, op: Binary, x: Value, y: Value) -> Value {
    use Binary::*;
    let integer = b.func.dfg.value_type(x) == I32;
    let flag = match op {
        Add if integer => return b.ins().iadd(x, y),
        Sub if integer => return b.ins().isub(x, y),
        Mul if integer => return b.ins().imul(x, y),
        Div if integer => return helper(b, divide as *const (), &[x, y], I32),
        Min if integer => return b.ins().smin(x, y),
        Max if integer => return b.ins().smax(x, y),
        Add => return b.ins().fadd(x, y),
        Sub => return b.ins().fsub(x, y),
        Mul => return b.ins().fmul(x, y),
        Div => return b.ins().fdiv(x, y),
        // Cranelift's fmin/fmax propagate a single NaN, Rust's ignore it.
        Min => return helper(b, minimum as *const (), &[x, y], F32),
        Max => return helper(b, maximum as *const (), &[x, y], F32),
        PhaseAdd => return helper(b, phase_add as *const (), &[x, y], I32),
        And | Or => {
            let a = truth(b, x);
            let c = truth(b, y);
            if op == And {
                b.ins().band(a, c)
            } else {
                b.ins().bor(a, c)
            }
        }
        Lt if integer => b.ins().icmp(IntCC::SignedLessThan, x, y),
        Le if integer => b.ins().icmp(IntCC::SignedLessThanOrEqual, x, y),
        Gt if integer => b.ins().icmp(IntCC::SignedGreaterThan, x, y),
        Ge if integer => b.ins().icmp(IntCC::SignedGreaterThanOrEqual, x, y),
        Eq if integer => b.ins().icmp(IntCC::Equal, x, y),
        Ne if integer => b.ins().icmp(IntCC::NotEqual, x, y),
        Lt => b.ins().fcmp(FloatCC::LessThan, x, y),
        Le => b.ins().fcmp(FloatCC::LessThanOrEqual, x, y),
        Gt => b.ins().fcmp(FloatCC::GreaterThan, x, y),
        Ge => b.ins().fcmp(FloatCC::GreaterThanOrEqual, x, y),
        Eq => b.ins().fcmp(FloatCC::Equal, x, y),
        Ne => b.ins().fcmp(FloatCC::NotEqual, x, y),
    };
    b.ins().uextend(I32, flag)
}

// Only fixed extern "C" targets take this path. All arguments and returns
// are scalar i32 or f32, using the same native ABI as the node entry point.
fn helper(
    b: &mut FunctionBuilder<'_>,
    address: *const (),
    args: &[Value],
    result: cranelift_codegen::ir::Type,
) -> Value {
    super::lower::call(b, address, args, Some(result)).expect("numeric helper has one result")
}

extern "C" fn sine(x: f32) -> f32 {
    x.sin()
}

extern "C" fn exp2(x: f32) -> f32 {
    x.exp2()
}

extern "C" fn minimum(x: f32, y: f32) -> f32 {
    x.min(y)
}

extern "C" fn maximum(x: f32, y: f32) -> f32 {
    x.max(y)
}

extern "C" fn divide(x: i32, y: i32) -> i32 {
    if y == 0 { 0 } else { x.wrapping_div(y) }
}

extern "C" fn phase_add(p: i32, x: f32) -> i32 {
    let Int(result) = Int(p).binary(Binary::PhaseAdd, Float(x)) else {
        unreachable!()
    };
    result
}

extern "C" fn afract(x: f32) -> f32 {
    Float(x).unary(Unary::AFract).float()
}

extern "C" fn phase_float(p: i32) -> f32 {
    Int(p).unary(Unary::PhaseFloat).float()
}

extern "C" fn phase_sin(p: i32) -> f32 {
    Int(p).unary(Unary::PhaseSin).float()
}

extern "C" fn phase_saw(p: i32) -> f32 {
    Int(p).unary(Unary::PhaseSaw).float()
}

extern "C" fn phase_square(p: i32) -> f32 {
    Int(p).unary(Unary::PhaseSquare).float()
}

extern "C" fn phase_tri(p: i32) -> f32 {
    Int(p).unary(Unary::PhaseTri).float()
}

// SPEC.md §18.7 – Verifiering, §6 – Heltalsfas, §6 – Typer, arrayer, loopar och funktioner
// SPEC.md §62.1 – Funktioner, §62.2 – Motorer och export
#[test]
fn native_numeric_expressions_match_reference_at_boundaries() {
    use crate::vm::{Frame, Graph};
    use std::fmt::Write;
    if std::env::var("SYNTHEN_VM").as_deref() == Ok("1") {
        return;
    }

    let expressions = [
        "i+j",
        "i-j",
        "i*j",
        "i/j",
        "min(i,j)",
        "max(i,j)",
        "abs(i)",
        "-i",
        "i<j",
        "i<=j",
        "i>j",
        "i>=j",
        "i==j",
        "i!=j",
        "i&&j",
        "i||j",
        "!i",
        "x+y",
        "x-y",
        "x*y",
        "x/y",
        "min(x,y)",
        "max(x,y)",
        "abs(x)",
        "-x",
        "x<y",
        "x<=y",
        "x>y",
        "x>=y",
        "x==y",
        "x!=y",
        "x&&y",
        "x||y",
        "!x",
        "sin(x)",
        "floor(x)",
        "ceil(x)",
        "round(x)",
        "round(i)",
        "fract(x)",
        "exp2(x)",
        "afract(x)",
        "phasefloat(p)",
        "phasesin(p)",
        "phasesaw(p)",
        "phasesquare(p)",
        "phasetri(p)",
        "outer(x,y)",
        "sin(i)",
        "exp2(j)",
        "min(i,y)",
        "max(x,j)",
        "i+y",
        "j>x",
        "phasefloat(phaseadd(i,j))",
    ];
    let mut source = String::from(
        "fn inner(a) { return a*DT; } fn outer(a,b) { return inner(a)+inner(b)*BPM; }
         audioin x,y; int i; int j; int p;",
    );
    for n in 0..expressions.len() {
        write!(source, "out z{n};").unwrap();
    }
    source.push_str("i=int(x); j=int(y); p=phaseadd(i,y);");
    for (n, expression) in expressions.iter().enumerate() {
        write!(source, "z{n}={expression};").unwrap();
    }
    let mut graph = Graph::default();
    let id = graph.add(&source).unwrap();
    let patch = graph.compile(48000).unwrap();
    super::assert_native(&patch);
    let ticket = patch.graph.nodes[id].native.as_ref().unwrap();
    assert!(matches!(ticket.0.get(), Some(Ok(_))));
    let mut reference = patch.voice_with_seed(1);
    let mut native = patch.voice_with_seed(1);
    for audio in [
        [0., -0.],
        [-0., 0.],
        [1., 0.],
        [-1.25, 0.25],
        [2.75, -0.125],
        [2.5, 0.],
        [-3.5, 0.],
        [-0.5, 0.],
        [2_147_483_648., 0.],
        [i32::MIN as f32, -1.],
        [f32::MAX, 1.],
        [-7., 2.],
        [16_777_216., -1.],
        [0., 1.5 / 4_294_967_296.],
        [f32::NAN, 1.],
        [1., f32::NAN],
        [f32::INFINITY, f32::NEG_INFINITY],
    ] {
        let mut frame = Frame {
            audio,
            ..Frame::default()
        };
        let mut reference_frame = frame;
        super::scoped(0, || reference.process(&mut reference_frame));
        native.process(&mut frame);
        for (n, expression) in expressions.iter().enumerate() {
            let name = format!("z{n}");
            let expected = reference.output(id, &name).unwrap();
            let actual = native.output(id, &name).unwrap();
            assert!(
                (expected.is_nan() && actual.is_nan()) || expected.to_bits() == actual.to_bits(),
                "{expression} at {audio:?}: {actual:?} vs {expected:?}",
            );
        }
    }
}
