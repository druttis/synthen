use super::*;

impl Unary {
    pub(super) fn is_phase(self) -> bool {
        matches!(
            self,
            Self::PhaseFloat | Self::PhaseSin | Self::PhaseSaw | Self::PhaseSquare | Self::PhaseTri
        )
    }
}

impl Token<'_> {
    pub(super) fn integer(self, negative: bool) -> Result<i32, Error> {
        let magnitude = self
            .text
            .parse::<u32>()
            .map_err(|_| self.error("expected integer literal"))?;
        let value = i64::from(magnitude);
        i32::try_from(if negative { -value } else { value })
            .map_err(|_| self.error("integer outside i32 range"))
    }
}

impl Parser<'_> {
    pub(super) fn phase(&mut self, depth: usize) -> Result<Value, Error> {
        let token = self.peek();
        let value = self.expr(1, depth + 1)?;
        if self.ty(value) != Type::Int {
            return Err(token.error("phase must be an int"));
        }
        Ok(value)
    }

    pub(super) fn ty(&self, value: Value) -> Type {
        self.program.types[value.0].expect("expected a value-producing instruction")
    }

    pub(super) fn result_type(&self, op: &Op) -> Option<Type> {
        use Binary::*;
        use Type::*;
        Some(match *op {
            Op::Integer(_) | Op::Unary(Unary::Not | Unary::Round, _) => Int,
            Op::Cast(ty, _) => ty,
            Op::Read(slot) | Op::Index(slot, _) => self.program.bindings[slot.0].ty(),
            Op::Unary(op, _) if op.is_phase() => Float,
            Op::Unary(_, value) => self.ty(value),
            Op::Binary(Lt | Le | Gt | Ge | Eq | Ne | And | Or, _, _) => Int,
            Op::Binary(_, left, _) => self.ty(left),
            Op::Random | Op::Global(_) | Op::Literal(_) | Op::Parameter(_) | Op::Call(..) => Float,
            Op::Loop(..)
            | Op::EndLoop
            | Op::Write(..)
            | Op::SetIndex(..)
            | Op::If(_)
            | Op::Else
            | Op::EndIf => return None,
        })
    }

    pub(super) fn cast(&mut self, value: Value, ty: Type) -> Value {
        if self.ty(value) == ty {
            value
        } else {
            self.emit(Op::Cast(ty, value))
        }
    }

    pub(super) fn binary(&mut self, op: Binary, mut a: Value, mut b: Value) -> Value {
        if self.ty(a) != self.ty(b) {
            a = self.cast(a, Type::Float);
            b = self.cast(b, Type::Float);
        }
        self.emit(Op::Binary(op, a, b))
    }

    pub(super) fn read(&mut self, slot: Slot, index: Option<Value>) -> Value {
        self.emit(match index {
            Some(i) => Op::Index(slot, i),
            None => Op::Read(slot),
        })
    }

    pub(super) fn index(&mut self, slot: Slot, depth: usize) -> Result<Option<Value>, Error> {
        let Some(length) = self.program.bindings[slot.0].length else {
            if self.peek().text == "[" {
                return Err(self.peek().error("cannot index a scalar"));
            }
            return Ok(None);
        };
        self.expect("[")?;
        let token = self.peek();
        let index = self.expr(1, depth + 1)?;
        self.expect("]")?;
        if self.ty(index) != Type::Int {
            return Err(token.error("array index must be an int"));
        }
        let literal = match self.program.ops[index.0] {
            Op::Integer(n) => Some(n),
            Op::Unary(Unary::Neg, inner) => match self.program.ops[inner.0] {
                Op::Integer(n) => Some(n.wrapping_neg()),
                _ => None,
            },
            _ => None,
        };
        if literal.is_some_and(|n| n < 0 || n as usize >= length) {
            return Err(token.error("array index out of bounds"));
        }
        Ok(Some(index))
    }
}
