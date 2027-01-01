//! Lower exclusive integer ranges to one counted loop. Keep a static trip
//! bound for the real-time budget even when the exit condition varies.
use super::*;
use crate::dsp::number::Number;

const DYNAMIC_LIMIT: i32 = 4096;

#[derive(Clone, Copy)]
enum Operand {
    Fixed(i32),
    Saved(Slot),
}

impl Operand {
    fn limits(self, p: &Parser<'_>) -> (i64, i64) {
        match self {
            Self::Fixed(n) => (n.into(), n.into()),
            Self::Saved(s) => {
                if let Some(c) = &p.program.bindings[s.0].control {
                    let (lo, hi) = c.range();
                    (lo as i64, hi as i64)
                } else if let Some((_, limits)) = p.counters.iter().find(|(slot, _)| *slot == s) {
                    *limits
                } else {
                    (i32::MIN.into(), i32::MAX.into())
                }
            }
        }
    }

    fn emit(self, p: &mut Parser<'_>) -> Value {
        match self {
            Self::Fixed(n) => p.emit(Op::Integer(n)),
            Self::Saved(s) => p.emit(Op::Read(s)),
        }
    }
}

// Evaluate closed arithmetic with the reference semantics once, before
// lowering to any backend. Calls, mutable reads and random draws stay live.
fn constant(ops: &[Op], base: usize) -> Option<i32> {
    let mut values = Vec::with_capacity(ops.len());
    for op in ops {
        let get = |v: Value| -> Number { values[v.0 - base] };
        let result = match *op {
            Op::Integer(x) => Number::Int(x),
            Op::Literal(x) => Number::Float(x),
            Op::Unary(op, v) => get(v).unary(op),
            Op::Cast(ty, v) => get(v).cast(ty),
            Op::Binary(op, a, b) => get(a).binary(op, get(b)),
            _ => return None,
        };
        values.push(result);
    }
    match values.last()? {
        Number::Int(n) => Some(*n),
        _ => None,
    }
}

fn trips(distance: i64, stride: i64) -> i64 {
    (distance.max(0) + stride - 1) / stride
}

impl Parser<'_> {
    fn loop_slot(&mut self, kind: Kind) -> Slot {
        let s = Slot(self.program.bindings.len());
        self.program.bindings.push(Binding {
            name: format!("@range{}", s.0),
            kind,
            port_label: None,
            control: None,
            integer: Some(0),
            initial: 0.,
            length: None,
            table: None,
        });
        s
    }

    fn range_operand(&mut self) -> Result<Operand, Error> {
        let token = self.peek();
        let base = self.program.ops.len();
        let value = self.expr(1, 0)?;
        if self.ty(value) != Type::Int {
            return Err(token.error("loop bounds and step must be int"));
        }
        let code = &self.program.ops[base..];
        let operand = if let Some(n) = constant(code, base) {
            Operand::Fixed(n)
        } else if let [Op::Read(s)] = code
            && matches!(
                self.program.bindings[s.0].kind,
                Kind::Parameter | Kind::Counter
            )
        {
            // Parameters and enclosing counters are immutable during this
            // loop. A direct load keeps the short per-instance NEXT form.
            Operand::Saved(*s)
        } else {
            // Materialize before parsing the next expression. Its calls may
            // mutate project memory, including the value just read.
            let slot = self.loop_slot(Kind::Local);
            self.emit(Op::Write(slot, value));
            return Ok(Operand::Saved(slot));
        };
        self.program.ops.truncate(base);
        self.program.types.truncate(base);
        Ok(operand)
    }

    pub(super) fn for_statement(&mut self, depth: usize) -> Result<(), Error> {
        use Operand::*;
        let name = self.peek();
        let index = Slot(self.program.bindings.len());
        self.declare(Kind::Counter, Type::Int, false)?;
        self.names.remove(name.text);
        self.expect("in")?;
        let start = self.range_operand()?;
        self.expect("..")?;
        let stop = self.range_operand()?;
        let step = if self.take("step") {
            let at = self.peek();
            let step = self.range_operand()?;
            if matches!(step, Fixed(0)) {
                return Err(at.error("loop step cannot be zero"));
            }
            step
        } else {
            Fixed(1)
        };
        self.names.insert(name.text, index);

        let (a, b) = start.limits(self);
        let (c, d) = stop.limits(self);
        let (lo, hi) = step.limits(self);
        let max = if lo >= 0 {
            trips(d - a, lo.max(1))
        } else if hi <= 0 {
            trips(b - c, (-hi).max(1))
        } else {
            (d - a).max(b - c)
        };
        let fixed = matches!((start, stop, step), (Fixed(_), Fixed(_), Fixed(_)));
        let count = if fixed {
            i32::try_from(max).map_err(|_| name.error("too many loop iterations"))?
        } else {
            max.clamp(1, i64::from(DYNAMIC_LIMIT)) as i32
        };

        // Use the ordinary induction variable whenever it already has the
        // requested value. This also keeps old literal loops byte-for-byte.
        let direct = matches!((start, step), (Fixed(0), Fixed(1)));
        let counter = if direct {
            index
        } else {
            self.loop_slot(Kind::Counter)
        };
        if !direct && !fixed {
            let initial = start.emit(self);
            self.emit(Op::Write(index, initial));
        }
        self.emit(Op::Loop(counter, count));
        if !fixed {
            let condition = self.range_test(index, stop, step);
            self.emit(Op::LoopGuard(condition));
        } else if !direct {
            // start + k * step is exact modulo 2^32 and every observed
            // result fits i32 by construction, even with an i32::MIN step.
            let k = self.emit(Op::Read(counter));
            let stride = step.emit(self);
            let delta = self.binary(Binary::Mul, k, stride);
            let origin = start.emit(self);
            let current = self.binary(Binary::Add, origin, delta);
            self.emit(Op::Write(index, current));
        }
        // A nested range may reference this counter. Bound its possible
        // values using the exclusive stop and the maximum number of steps.
        let advances = i64::from((count - 1).max(0));
        let limits = if max <= 0 {
            (0, 0)
        } else if lo >= 0 {
            (a, (d - 1).min(b + advances * hi))
        } else if hi <= 0 {
            ((c + 1).max(a + advances * lo), b)
        } else {
            (a.min(c), b.max(d))
        };
        self.counters.push((index, limits));
        self.block(depth + 1)?;
        self.counters.pop();
        if !direct && !fixed {
            self.advance_range(index, stop, step);
        }
        self.emit(Op::EndLoop);
        self.names.remove(name.text);
        Ok(())
    }

    fn range_binary(&mut self, a: Operand, op: Binary, b: Operand) -> Value {
        let lhs = a.emit(self);
        let rhs = b.emit(self);
        self.binary(op, lhs, rhs)
    }

    fn range_test(&mut self, index: Slot, stop: Operand, step: Operand) -> Value {
        use Binary::*;
        use Operand::*;
        if let Fixed(n) = step {
            return self.range_binary(Saved(index), if n > 0 { Lt } else { Gt }, stop);
        }
        let positive = self.range_binary(step, Gt, Fixed(0));
        let below = self.range_binary(Saved(index), Lt, stop);
        let forward = self.binary(And, positive, below);
        let negative = self.range_binary(step, Lt, Fixed(0));
        let above = self.range_binary(Saved(index), Gt, stop);
        let backward = self.binary(And, negative, above);
        self.binary(Or, forward, backward)
    }

    fn advance_range(&mut self, index: Slot, stop: Operand, step: Operand) {
        use Binary::*;
        use Operand::*;
        // Unit steps cannot wrap while the strict bound holds. For larger
        // steps finish at the sentinel instead of exposing a wrapped index.
        let overflow = match step {
            Fixed(-1 | 1) => None,
            Fixed(n) if n > 0 => Some(self.range_binary(Saved(index), Gt, Fixed(i32::MAX - n))),
            Fixed(n) => Some(self.range_binary(Saved(index), Lt, Fixed(i32::MIN - n))),
            Saved(_) => {
                let mut check = |op, edge| {
                    let direction = self.range_binary(step, op, Fixed(0));
                    let limit = self.range_binary(Fixed(edge), Sub, step);
                    let current = self.emit(Op::Read(index));
                    let wraps = self.binary(op, current, limit);
                    self.binary(And, direction, wraps)
                };
                let high = check(Gt, i32::MAX);
                let low = check(Lt, i32::MIN);
                Some(self.binary(Or, high, low))
            }
        };
        if let Some(test) = overflow {
            self.emit(Op::If(test));
            let end = stop.emit(self);
            self.emit(Op::Write(index, end));
            self.emit(Op::Else);
        }
        let next = self.range_binary(Saved(index), Add, step);
        self.emit(Op::Write(index, next));
        if overflow.is_some() {
            self.emit(Op::EndIf);
        }
    }
}
