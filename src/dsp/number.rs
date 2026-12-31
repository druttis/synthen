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

const TURN: f32 = 4294967296.0;

fn phase_delta(x: f32) -> i32 {
    // Outside signed 32.32 range every finite f32 is already integral.
    if x.abs() >= 2147483648.0 || !x.is_finite() {
        return 0;
    }
    (f64::from(x) * f64::from(TURN)).round_ties_even() as i64 as i32
}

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
            (Unary::AFract, _) => Float(phase_delta(self.float()) as u32 as f32 / TURN),
            (Unary::PhaseFloat, Int(p)) => Float((p as u32 >> 8) as f32 / 16777216.0),
            (Unary::PhaseSin, Int(p)) => {
                let scale = std::f32::consts::TAU / TURN;
                Float(((f64::from(p) * f64::from(scale)) as f32).sin())
            }
            (Unary::PhaseSaw, Int(p)) => Float((p ^ i32::MIN) as f32 / 2147483648.0),
            (Unary::PhaseSquare, Int(p)) => Float(if p < 0 { -1.0 } else { 1.0 }),
            (Unary::PhaseTri, Int(p)) => Float(p.unsigned_abs() as f32 / 1073741824.0 - 1.0),
            (Unary::Exp2, _) => Float(self.float().exp2()),
            (_, Float(_)) => unreachable!("phase requires an integer"),
        }
    }

    pub(crate) fn binary(self, op: Binary, rhs: Self) -> Self {
        use Binary::*;
        if op == PhaseAdd {
            let Int(p) = self else {
                unreachable!("phase requires an integer")
            };
            return Int(p.wrapping_add(phase_delta(rhs.float())));
        }
        if let (Int(a), Int(b)) = (self, rhs) {
            return match op {
                PhaseAdd => unreachable!(),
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
            PhaseAdd => unreachable!(),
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

    // SPEC.md §6 – Heltalsfas
    #[test]
    fn phase_wrap_rounding_and_wave_boundaries() {
        use Unary::*;
        let step = |p, d| Int(p).binary(Binary::PhaseAdd, Float(d));
        assert_eq!(step(i32::MAX, 1.0 / TURN), Int(i32::MIN));
        assert_eq!(step(0, -0.25), Int(-1073741824));
        assert_eq!(step(7, 0.5 / TURN), Int(7));
        assert_eq!(step(7, 1.5 / TURN), Int(9));
        for d in [1.0, -5.0, f32::NAN, f32::INFINITY, f32::MAX] {
            assert_eq!(step(123456789, d), Int(123456789));
        }
        assert_eq!(Int(-1).unary(PhaseFloat), Float(1.0 - 1.0 / 16777216.0));
        assert_eq!(Int(255).unary(PhaseFloat), Float(0.0));
        assert_eq!(Int(1073741824).unary(PhaseSin), Float(1.0));
        assert_eq!(Int(-1073741824).unary(PhaseSin), Float(-1.0));
        assert_eq!(Int(0).unary(PhaseSaw), Float(-1.0));
        assert_eq!(Int(i32::MIN).unary(PhaseSaw), Float(0.0));
        assert_eq!(Int(i32::MAX).unary(PhaseSquare), Float(1.0));
        assert_eq!(Int(i32::MIN).unary(PhaseSquare), Float(-1.0));
        assert_eq!(Int(0).unary(PhaseTri), Float(-1.0));
        assert_eq!(Int(i32::MIN).unary(PhaseTri), Float(1.0));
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
