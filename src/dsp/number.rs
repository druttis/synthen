//! Numeric semantics shared by script optimization, VM execution and export.
use super::{Binary, Type, Unary};

#[derive(Clone, Copy, Debug, PartialEq)]
// Native DSP accesses only the 32-bit payload at byte four.
#[repr(C, u32)]
pub(crate) enum Number {
    Int(i32),
    Float(f32),
}

use Number::{Float, Int};

impl Number {
    pub(crate) fn input(control: Option<&crate::dsp::Control>, value: f32) -> Self {
        match control {
            Some(c) if c.is_integer() => Int(c.quantize(value) as i32),
            Some(c) => Float(c.quantize(value)),
            None => Float(value),
        }
    }

    pub(crate) fn float(self) -> f32 {
        match self {
            Int(n) => n as f32,
            Float(x) => x,
        }
    }

    pub(crate) fn truth(self) -> bool {
        match self {
            Int(n) => n != 0,
            Float(x) => x != 0.0,
        }
    }

    pub(crate) fn cast(self, ty: Type) -> Self {
        match (self, ty) {
            (Float(x), Type::Int) => Int(x as i32),
            (Int(n), Type::Float) => Float(n as f32),
            _ => self,
        }
    }

    pub(crate) fn unary(self, op: Unary) -> Self {
        match (op, self) {
            (Unary::Neg, Int(n)) => Int(n.wrapping_neg()),
            (Unary::Neg, Float(x)) => Float(-x),
            (Unary::Not, _) => Int(i32::from(!self.truth())),
            (Unary::Abs, Int(n)) => Int(n.wrapping_abs()),
            (Unary::Abs, Float(x)) => Float(x.abs()),
            (Unary::Sin, _) => Float(self.float().sin()),
            (Unary::Floor, _) => Float(self.float().floor()),
            (Unary::Ceil, _) => Float(self.float().ceil()),
            (Unary::Round, Int(_)) => self,
            (Unary::Round, Float(x)) => {
                let rounded = x.round_ties_even();
                // The signed cast already saturates negative overflow to MIN.
                Int(if rounded < 2_147_483_648.0 {
                    rounded as i32
                } else {
                    i32::MIN
                })
            }
            (Unary::Fract, _) => {
                let x = self.float();
                Float(x - x.floor())
            }
            (Unary::Exp2, _) => Float(self.float().exp2()),
        }
    }

    pub(crate) fn binary(self, op: Binary, rhs: Self) -> Self {
        use Binary::*;
        if let (Int(a), Int(b)) = (self, rhs) {
            return match op {
                Add => Int(a.wrapping_add(b)),
                Sub => Int(a.wrapping_sub(b)),
                Mul => Int(a.wrapping_mul(b)),
                Div if b == 0 => Int(0),
                Div => Int(a.wrapping_div(b)),
                Min => Int(a.min(b)),
                Max => Int(a.max(b)),
                Lt => Int(i32::from(a < b)),
                Le => Int(i32::from(a <= b)),
                Gt => Int(i32::from(a > b)),
                Ge => Int(i32::from(a >= b)),
                Eq => Int(i32::from(a == b)),
                Ne => Int(i32::from(a != b)),
                And => Int(i32::from(a != 0 && b != 0)),
                Or => Int(i32::from(a != 0 || b != 0)),
            };
        }
        let (a, b) = (self.float(), rhs.float());
        match op {
            Add => Float(a + b),
            Sub => Float(a - b),
            Mul => Float(a * b),
            Div => Float(a / b),
            Min => Float(a.min(b)),
            Max => Float(a.max(b)),
            Lt => Int(i32::from(a < b)),
            Le => Int(i32::from(a <= b)),
            Gt => Int(i32::from(a > b)),
            Ge => Int(i32::from(a >= b)),
            Eq => Int(i32::from(a == b)),
            Ne => Int(i32::from(a != b)),
            And => Int(i32::from(a != 0.0 && b != 0.0)),
            Or => Int(i32::from(a != 0.0 || b != 0.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §62.1 – Funktioner, §62.2 – Motorer och export
    #[test]
    fn round_uses_nearest_even_and_integer_indefinite() {
        for (x, expected) in [
            (0.5, 0),
            (-0.5, 0),
            (1.5, 2),
            (-1.5, -2),
            (2.5, 2),
            (-2.5, -2),
            (3.5, 4),
            (-3.5, -4),
            (2_147_483_520., 2_147_483_520),
            (2_147_483_648., i32::MIN),
            (-2_147_483_904., i32::MIN),
            (f32::INFINITY, i32::MIN),
            (f32::NEG_INFINITY, i32::MIN),
            (f32::NAN, i32::MIN),
        ] {
            assert_eq!(Float(x).unary(Unary::Round), Int(expected));
        }
        assert_eq!(Int(i32::MAX).unary(Unary::Round), Int(i32::MAX));
        for x in [-1.25, -0.5, -0.0, 0.0, 0.25, 1.0, f32::INFINITY] {
            let result = Float(x).unary(Unary::Ceil).float();
            assert_eq!(result.to_bits(), (-(-x).floor()).to_bits());
        }
    }

    // SPEC.md §6 – Typer, arrayer, loopar och funktioner
    #[test]
    fn integer_operations_preserve_precision_and_wrap() {
        assert_eq!(Int(16_777_217).binary(Binary::Gt, Int(16_777_216)), Int(1));
        assert_eq!(Int(i32::MAX).binary(Binary::Add, Int(1)), Int(i32::MIN));
        assert_eq!(Int(i32::MIN).binary(Binary::Div, Int(-1)), Int(i32::MIN));
        assert_eq!(Int(-7).binary(Binary::Div, Int(2)), Int(-3));
        assert_eq!(Int(7).binary(Binary::Div, Int(0)), Int(0));
    }

    // SPEC.md §6 – Typer, arrayer, loopar och funktioner
    #[test]
    fn float_fraction_and_cast_handle_negative_values_differently() {
        assert_eq!(Float(-1.25).unary(Unary::Fract), Float(0.75));
        assert_eq!(Float(-1.25).cast(Type::Int), Int(-1));
        assert_eq!(
            Float(1.0).binary(Binary::Div, Float(0.0)),
            Float(f32::INFINITY)
        );
    }
}
