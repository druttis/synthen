//! Logical signal operations lowered directly at their use sites. No wire IDs.
use super::math;
use crate::export::Precision;

pub(crate) enum Route<'a> {
    Pick(usize),
    Exchange(usize),
    Drop,
    Add,
    Average { half: usize, precision: Precision },
    Load(&'a str),
    Store(&'a str),
    Keep(&'a str),
    Accumulate(&'a str),
}

impl Route<'_> {
    pub(crate) const DUP: Self = Self::Pick(0);
    pub(crate) const SWAP: Self = Self::Exchange(1);

    pub(crate) fn emit(self, out: &mut impl crate::export::templates::Sink) {
        use Route::*;
        match self {
            Pick(n) => {
                debug_assert!(n < 7);
                writeln!(out, "    fld st{n}").unwrap();
            }
            Exchange(n) => {
                debug_assert!(n < 8);
                writeln!(out, "    fxch st{n}").unwrap();
            }
            Drop => out.push_str("    fstp st0\n"),
            Add => out.push_str("    faddp st1, st0\n"),
            Average { half, precision } => {
                Add.emit(out);
                // Preserve both arithmetic boundaries, including overflow in L+R.
                math::round_f32(out, precision);
                writeln!(out, "    fmul dword [ebx+literal_{half}-vm_tmp]").unwrap();
                math::round_f32(out, precision);
            }
            Load(addr) => writeln!(out, "    fld dword {addr}").unwrap(),
            Store(addr) => writeln!(out, "    fstp dword {addr}").unwrap(),
            Keep(addr) => writeln!(out, "    fst dword {addr}").unwrap(),
            Accumulate(addr) => {
                writeln!(out, "    fadd dword {addr}").unwrap();
                Store(addr).emit(out);
            }
        }
    }
}
