// SPEC.md §94 – Naturlig x87-precision i exporten
// SPEC.md §92 – Exponentiella parameterkolumner
use super::super::{CONST, EXP2, Inst, Pool, emit};
use crate::export::Precision;

fn coefficient(k: u8) -> f32 {
    (-24.0 * f64::from(k) / 128.0).exp2() as f32
}

fn generate(
    values: &[f32],
    depths: &[usize],
    exp2: bool,
    countdown: bool,
    precision: Precision,
) -> (String, Vec<Vec<u8>>) {
    let rows: Vec<_> = values
        .iter()
        .map(|x| {
            let mut row: Vec<_> = depths
                .iter()
                .map(|&depth| Inst {
                    op: CONST,
                    arg: x.to_bits(),
                    depth,
                    ..Inst::default()
                })
                .collect();
            if exp2 {
                row.push(Inst {
                    op: EXP2,
                    depth: depths.last().unwrap() + 1,
                    ..Inst::default()
                });
            }
            row
        })
        .collect();
    let mut pool = Pool {
        countdown,
        operands: true,
        precision,
        ..Pool::default()
    };
    let mut asm = String::new();
    let args = emit(&mut asm, &rows, &mut pool);
    (asm, args)
}

#[test]
fn exponential_column_keeps_extended_precision() {
    let indices = [0, 1, 5, 16, 31, 63, 96, 127];
    for precision in [Precision::Float32, Precision::Extended] {
        let (asm, args) = generate(&indices.map(coefficient), &[6], true, true, precision);
        assert_eq!(args, indices.map(|k| vec![k]));
        assert_eq!(asm.matches("call vm_exp2").count(), 2);
        if precision == Precision::Extended {
            assert!(!asm.contains("call vm_exp2\n    fstp dword [ebx]\n    fld dword [ebx]"));
        }
    }
}

#[test]
fn shared_column_keeps_one_float32_when_second_read_lacks_stack_space() {
    let values = [0, 1, 5, 16, 31, 63, 96, 127].map(coefficient);
    let (asm, args) = generate(&values, &[6, 7], true, true, Precision::Float32);
    assert_eq!(args, values.map(f32::to_le_bytes));
    assert_eq!(asm.matches("call vm_exp2").count(), 1);
}

#[test]
fn exponential_column_requires_exact_values_budget_and_existing_helper() {
    let values = [0, 1, 5, 16, 31, 63, 96, 127].map(coefficient);
    let mut changed = values;
    changed[7] = f32::from_bits(changed[7].to_bits() + 1);
    let mut outside = values;
    outside[7] = coefficient(128);
    for (input, depth, exp2, countdown) in [
        (&values[..7], 6, true, true),
        (&values, 7, true, true),
        (&values, 6, false, true),
        (&values, 6, true, false),
        (&changed, 6, true, true),
        (&outside, 6, true, true),
    ] {
        let (_, args) = generate(input, &[depth], exp2, countdown, Precision::Float32);
        assert_eq!(
            args,
            input.iter().map(|x| x.to_le_bytes()).collect::<Vec<_>>()
        );
    }
}
