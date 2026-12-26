use crate::dsp::{Binary, Type, Unary};

#[derive(Clone, Copy, Debug, PartialEq)]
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
            (Unary::Fract, _) => {
                let x = self.float();
                Float(x - x.floor())
            }
            (Unary::AFract, _) => {
                let x = self.float();
                // Every finite f32 with this magnitude is already integral.
                if x.abs() >= 2147483648.0 || !x.is_finite() {
                    return Float(0.0);
                }
                const SCALE: f64 = 4294967296.0;
                let phase = (f64::from(x) * SCALE).round_ties_even() as i64 as u32;
                Float(phase as f32 / SCALE as f32)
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
    fn fixed_phase_wraps_at_32_bits() {
        let tick = 2.0_f32.powi(-32);
        for (x, expected) in [
            (-1.25, 0.75),
            (1.25, 0.25),
            (0.5 * tick, 0.0),
            (1.5 * tick, 2.0 * tick),
            (-tick, 1.0),
            (f32::MAX, 0.0),
            (f32::INFINITY, 0.0),
            (f32::NAN, 0.0),
        ] {
            assert_eq!(Float(x).unary(Unary::AFract), Float(expected));
        }
        assert_eq!(Float(0.5 * tick).unary(Unary::Fract), Float(0.5 * tick));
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
