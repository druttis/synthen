//! Byte columns for Float32 literals. A key is the complete sequence of
//! bytes in instance order, independent of how each use decodes the column.
use super::{BTreeMap, Pool, normalized};

#[derive(Default)]
pub(super) struct Columns(BTreeMap<Vec<u8>, usize>);

#[derive(Clone, Copy)]
enum Decode {
    Direct,
    Absolute,
    AddOne,
    Complement,
    Double,
    Exponential,
    Power {
        fourth: bool,
        scale: f32,
        round: bool,
    },
}

use Decode::*;

impl Columns {
    fn select(&self, values: &[u32]) -> Option<(Vec<u8>, Decode)> {
        let mut first = None;
        for mode in [Direct, Absolute, AddOne, Complement, Double] {
            let bytes = values
                .iter()
                .map(|&bits| {
                    let x = f32::from_bits(bits);
                    let source = match mode {
                        Direct => x,
                        Absolute => -x.abs(),
                        AddOne => x - 1.,
                        Complement => 1. - x,
                        Double => x * 0.5,
                        Power { .. } | Exponential => unreachable!(),
                    };
                    // Zero always decodes as +0. Test the final value too:
                    // subtraction can lose bits even if the byte looks exact.
                    let byte = normalized((source + 0.).to_bits())?;
                    let y = f32::from(byte as i8) / 128.;
                    let decoded = match mode {
                        Direct => y,
                        Absolute => y.abs(),
                        AddOne => y + 1.,
                        Complement => 1. - y,
                        Double => y + y,
                        Power { .. } | Exponential => unreachable!(),
                    };
                    (decoded.to_bits() == bits).then_some(byte)
                })
                .collect::<Option<Vec<_>>>();
            if let Some(bytes) = bytes {
                if self.0.contains_key(&bytes) {
                    return Some((bytes, mode));
                }
                first.get_or_insert((bytes, mode));
            }
        }
        first.or_else(|| powers(values))
    }

    pub(super) fn emit<S: crate::export::templates::Sink>(
        &mut self,
        out: &mut S,
        pool: &mut Pool,
        values: &[u32],
        args: &mut [Vec<u8>],
        allow_exp: bool,
    ) -> bool {
        let Some((bytes, mode)) = self
            .select(values)
            .or_else(|| allow_exp.then(|| exponential(values)).flatten())
        else {
            return false;
        };
        let offset = *self.0.entry(bytes).or_insert_with_key(|column| {
            let offset = args[0].len();
            for (row, &byte) in args.iter_mut().zip(column) {
                row.push(byte);
            }
            offset
        });
        pool.normalized_reads += 1;
        writeln!(out, "    syn_normalized {offset}").unwrap();
        // Only the depth-checked exponential may use a second slot.
        let mut literal = |out: &mut S, ins: &str, x: f32| {
            let next = pool.constants.len();
            let id = pool.constants.entry(x.to_bits()).or_insert(next);
            writeln!(out, "    {ins} dword [ebx+literal_{id}-vm_tmp]").unwrap();
        };
        match mode {
            Direct => {}
            Exponential => {
                literal(out, "fmul", -24.);
                out.push_str("    call vm_exp2\n");
                if pool.precision == super::Precision::Extended {
                    out.push_str("    fstp dword [ebx]\n    fld dword [ebx]\n");
                }
            }
            Double => out.push_str("    fadd st0, st0\n"),
            Absolute => out.push_str("    fabs\n"),
            AddOne => literal(out, "fadd", 1.),
            Complement => literal(out, "fsubr", 1.),
            Power {
                fourth,
                scale,
                round,
            } => {
                out.push_str("    fmul st0, st0\n");
                if fourth {
                    out.push_str("    fmul st0, st0\n");
                }
                if scale != 1. {
                    literal(out, "fmul", scale);
                }
                // A folded constant is Float32 even in extended precision mode.
                if round {
                    out.push_str("    fstp dword [ebx]\n    fld dword [ebx]\n");
                }
            }
        }
        true
    }
}

// Only 16 fractional exponents occur. Scaling by a power of two is
// exact, and all results are normal. Reject even a one-bit difference.
fn exponential(values: &[u32]) -> Option<(Vec<u8>, Decode)> {
    static TABLE: std::sync::LazyLock<[u32; 128]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|k| ((-24. * k as f64 / 128.).exp2() as f32).to_bits())
    });
    let bytes = values
        .iter()
        .map(|bits| {
            TABLE
                .binary_search_by(|v| bits.cmp(v))
                .ok()
                .map(|k| k as u8)
        })
        .collect::<Option<Vec<_>>>()?;
    Some((bytes, Exponential))
}

fn powers(values: &[u32]) -> Option<(Vec<u8>, Decode)> {
    if values
        .iter()
        .any(|&v| v != 0 && (v >> 31 != 0 || !f32::from_bits(v).is_normal()))
    {
        return None;
    }
    // The largest nonzero base is in [1/128, 1]. Its exponent bounds
    // the common scale to at most 29 possibilities for a fourth power.
    let exponent = (*values.iter().max()? >> 23) as i32 - 127;
    for fourth in [false, true] {
        let upper = exponent + if fourth { 28 } else { 14 };
        let shifts = exponent..=upper.min(127);
        // Prefer a bare multiply over a multiply followed by a scale load.
        let unscaled = shifts.contains(&0).then_some(0);
        for shift in unscaled.into_iter().chain(shifts.filter(|&s| s != 0)) {
            let scale = f32::from_bits(((shift + 127) as u32) << 23);
            // At most 28 significant bits. Both f64 and x87 can evaluate
            // the entire expression exactly before the final Float32 cast.
            let decode = |k: u8| {
                let base = f64::from(k) / 128.;
                let square = base * base;
                let power = if fourth { square * square } else { square };
                power * f64::from(scale)
            };
            let mut round = false;
            let bytes = values
                .iter()
                .map(|&bits| {
                    let mut low = 0u8;
                    let mut high = 128u8;
                    while low < high {
                        let mid = low + (high - low) / 2;
                        if (decode(mid) as f32).to_bits() < bits {
                            low = mid + 1;
                        } else {
                            high = mid;
                        }
                    }
                    let exact = decode(low);
                    round |= exact != f64::from(f32::from_bits(bits));
                    ((exact as f32).to_bits() == bits).then_some(low.wrapping_neg())
                })
                .collect::<Option<Vec<_>>>();
            if let Some(bytes) = bytes {
                return Some((
                    bytes,
                    Power {
                        fourth,
                        scale,
                        round,
                    },
                ));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::{CONST, Inst, Pool, emit};
    use crate::export::Precision;

    fn generate<const N: usize>(rows: &[[f32; N]], operands: bool) -> (String, Vec<Vec<u8>>, Pool) {
        let instances: Vec<_> = rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|&x| Inst {
                        op: CONST,
                        arg: x.to_bits(),
                        depth: 7,
                        ..Inst::default()
                    })
                    .collect()
            })
            .collect();
        let mut pool = Pool {
            operands,
            precision: Precision::Extended,
            ..Pool::default()
        };
        let mut asm = String::new();
        let args = emit(&mut asm, &instances, &mut pool);
        (asm, args, pool)
    }

    // SPEC.md §51.2 – Kompakta kolumner
    #[test]
    fn complements_share_one_byte_only_when_every_row_matches() {
        let mut rows = [[0., 1.], [1., 0.], [0.25, 0.75]];
        let (asm, args, pool) = generate(&rows, true);
        assert_eq!(args, [vec![0], vec![128], vec![224]]);
        assert_eq!(pool.normalized_reads, 2);
        assert_eq!(asm.matches("syn_normalized 0").count(), 2);
        assert!(asm.contains("fabs"));
        assert!(asm.contains("fadd dword"));
        assert!(!asm.contains("fld1"));
        assert_eq!(generate(&rows, false).1[0].len(), 8);
        rows[2][1] = 0.5;
        assert_eq!(generate(&rows, true).1[0].len(), 2);
    }

    // SPEC.md §51.2 – Kompakta kolumner
    #[test]
    fn powers_round_before_consumption_even_in_extended_mode() {
        let rows = [0., 127., 128.].map(|k| {
            let x = k / 128.;
            let square = x * x;
            let fourth = square * square;
            [square, fourth / 1024., fourth * 1024.]
        });
        let (asm, args, pool) = generate(&rows, true);
        assert_eq!(args, [vec![0], vec![129], vec![128]]);
        assert_eq!(asm.matches("fmul st0, st0").count(), 5);
        assert_eq!(
            asm.matches("fstp dword [ebx]\n    fld dword [ebx]").count(),
            2
        );
        assert!(pool.constants.contains_key(&(1f32 / 1024.).to_bits()));
        assert!(pool.constants.contains_key(&1024f32.to_bits()));
    }

    // SPEC.md §51.2 – Kompakta kolumner
    #[test]
    fn preserve_literal_bits_if_any_row_cannot_be_recovered() {
        for x in [
            -0.,
            f32::from_bits(1),
            f32::from_bits(0.25f32.to_bits() + 1),
            f32::INFINITY,
            f32::NAN,
        ] {
            let (_, args, pool) = generate(&[[0.], [1.], [x]], true);
            assert_eq!(args[2], x.to_le_bytes());
            assert_eq!(pool.normalized_reads, 0);
        }
    }

    // SPEC.md §89.1 – Signerad byte och dubblering, §89.2 – Verifiering
    #[test]
    fn signed_sixty_fourths_cover_every_byte_and_share_with_direct_reads() {
        let rows: Vec<_> = (i8::MIN..=i8::MAX)
            .map(|k| [f32::from(k) / 128., f32::from(k) / 64.])
            .collect();
        let (asm, args, pool) = generate(&rows, true);
        assert_eq!(args.len(), rows.len());
        for (k, bytes) in (i8::MIN..=i8::MAX).zip(&args) {
            assert_eq!(bytes.as_slice(), &[k as u8]);
        }
        assert_eq!(asm.matches("syn_normalized 0").count(), 2);
        assert_eq!(asm.matches("fadd st0, st0").count(), 1);
        assert!(pool.constants.is_empty());
    }

    // SPEC.md §89.1 – Signerad byte och dubblering
    #[test]
    fn both_unit_endpoints_fit_one_byte_but_direct_reads_stay_direct() {
        let (asm, args, _) = generate(&[[-1.], [0.], [1.]], true);
        assert_eq!(args, [vec![192], vec![0], vec![64]]);
        assert!(asm.contains("syn_normalized 0\n    fadd st0, st0"));

        let (asm, args, _) = generate(&[[-1.], [0.], [0.5]], true);
        assert_eq!(args, [vec![128], vec![0], vec![64]]);
        assert!(!asm.contains("fadd st0, st0"));
    }

    // SPEC.md §89.1 – Signerad byte och dubblering, §89.2 – Verifiering
    #[test]
    fn one_inexact_sixty_fourth_preserves_the_entire_float_column() {
        for x in [
            -0.,
            1. / 128.,
            f32::from_bits(1.0_f32.to_bits() + 1),
            -129. / 64.,
            2.,
            f32::INFINITY,
            f32::NAN,
        ] {
            let rows = [[-1.], [1.], [x]];
            let (_, args, pool) = generate(&rows, true);
            assert_eq!(args, rows.map(|[v]| v.to_le_bytes().to_vec()));
            assert_eq!(pool.normalized_reads, 0);
        }
    }
}

#[cfg(test)]
mod exponential_tests;
