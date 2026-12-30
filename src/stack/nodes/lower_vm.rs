//! Substitute complete straight-line bodies after signal routing and slot
//! allocation. The caller has verified the stack and selected Float32.
use super::{FORWARD, Inst, MEMORY, PICK, SKIP, SWAP, builtin::Builtin};
use crate::stack::op::*;
use Builtin::*;

type Command = (Builtin, Vec<u8>);

pub(super) fn lower(body: &[Inst]) -> Option<Vec<Command>> {
    let mut code = Vec::new();
    for i in body {
        if i.int
            || i.stepped
            || i.stride != 0
            || i.phase_store.is_some()
            || i.table
            || i.array.is_some()
        {
            return None;
        }
        let op = match i.op {
            // The producer has already left the value on the x87 stack.
            SKIP | FORWARD => continue,
            PICK if i.arg == 0 => Dup,
            SWAP => Swap,
            DROP => Pop,
            ZERO => Zero,
            ONE => One,
            CONST if i.arg == 0 => Zero,
            CONST if i.arg == 1f32.to_bits() => One,
            LOAD => {
                code.push((Fld, vec![u8::try_from(i.arg).ok()?]));
                continue;
            }
            STORE => {
                store(&mut code, u8::try_from(i.arg).ok()?);
                continue;
            }
            ADD => Addp,
            SUB => Subp,
            MUL => {
                // Both forms consume a literal one. Only skip the left
                // operand if the right producer is independent of ST0.
                match code.as_slice() {
                    [.., (One, _)] => {
                        code.pop();
                        continue;
                    }
                    [.., (One, _), (Fld | Zero, _)] => {
                        code.remove(code.len() - 2);
                        continue;
                    }
                    [.., (One, _), (Swap, _)] => {
                        code.truncate(code.len() - 2);
                        continue;
                    }
                    _ => Mulp,
                }
            }
            op if op == MEMORY + MUL && i.arg == 1f32.to_bits() => continue,
            _ => return None,
        };
        code.push((op, Vec::new()));
    }
    Some(code)
}

// Fold the RHS factor read into the write. MADD must round the product
// before adding, just like MULP followed by FADD.
fn write(code: &mut Vec<Command>, dest: u8, add: bool) {
    if let [.., (Fld, factor), (Mulp, _)] = code.as_slice() {
        let factor = factor[0];
        code.truncate(code.len() - 2);
        code.push((if add { Madd } else { Msto }, vec![dest, factor]));
    } else {
        code.push((if add { Fadd } else { Fsto }, vec![dest]));
    }
}

fn store(code: &mut Vec<Command>, dest: u8) {
    // ((x + y) + z) in postfix order. Peel only consecutive pure RHS
    // terms; never move a store across a read of its old destination.
    let mut tail = Vec::new();
    let mut accumulate = false;
    while let [.., (Addp, _)] = code.as_slice() {
        match code.as_slice() {
            [.., (Fld, source), (Addp, _)] if source[0] == dest => {
                code.truncate(code.len() - 2);
                accumulate = true;
                break;
            }
            [.., (Fld, source), (Addp, _)] => {
                tail.push((source[0], None));
                code.truncate(code.len() - 2);
            }
            [.., (Fld, source), (Fld, factor), (Mulp, _), (Addp, _)]
                if source[0] != dest && factor[0] != dest =>
            {
                tail.push((source[0], Some(factor[0])));
                code.truncate(code.len() - 4);
            }
            _ => break,
        }
    }
    if !tail.is_empty()
        && !accumulate
        && matches!(code.last(), Some((Fld, args)) if args[0] == dest)
    {
        // The first term is already in its destination.
        code.pop();
    } else {
        write(code, dest, accumulate);
    }
    for (source, factor) in tail.into_iter().rev() {
        code.push((Fld, vec![source]));
        if let Some(factor) = factor {
            code.push((Madd, vec![dest, factor]));
        } else {
            code.push((Fadd, vec![dest]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(op: u8, arg: u32) -> Inst {
        Inst {
            op,
            arg,
            ..Inst::default()
        }
    }

    fn commands(ops: &[(u8, u32)]) -> Vec<Command> {
        lower(
            &ops.iter()
                .map(|&(op, arg)| ins(op, arg))
                .collect::<Vec<_>>(),
        )
        .unwrap()
    }

    // SPEC.md §81.2 – Stack och minne, §35.2 – Stackkontrakt
    #[test]
    fn stack_transport_does_not_consume_forwarded_results() {
        assert_eq!(
            commands(&[(SKIP, 0), (SKIP, 0), (MUL, 0), (FORWARD, 0)]),
            [(Mulp, vec![])]
        );
        assert_eq!(
            commands(&[(PICK, 0), (SWAP, 0), (SUB, 0), (DROP, 0)]),
            [(Dup, vec![]), (Swap, vec![]), (Subp, vec![]), (Pop, vec![])]
        );
        assert_eq!(
            commands(&[(CONST, 0), (CONST, 1f32.to_bits()), (ADD, 0), (FORWARD, 0)]),
            [(Zero, vec![]), (One, vec![]), (Addp, vec![])]
        );
    }

    // SPEC.md §81.2 – Stack och minne
    #[test]
    fn unity_products_leave_the_source_and_store_in_place() {
        let one = 1f32.to_bits();
        assert!(commands(&[(SKIP, 0), (CONST, one), (MUL, 0), (FORWARD, 0)]).is_empty());
        assert_eq!(
            commands(&[(CONST, one), (LOAD, 255), (MUL, 0), (STORE, 128)]),
            [(Fld, vec![255]), (Fsto, vec![128])]
        );
        assert_eq!(
            commands(&[(CONST, one), (SWAP, 0), (MUL, 0), (STORE, 17)]),
            [(Fsto, vec![17])]
        );
    }

    // SPEC.md §81.2 – Stack och minne, §81.3 – Verifiering
    #[test]
    fn mix_uses_destination_then_factor_for_each_weighted_contribution() {
        assert_eq!(
            commands(&[
                (LOAD, 12),
                (LOAD, 2),
                (MUL, 0),
                (LOAD, 13),
                (ADD, 0),
                (LOAD, 14),
                (LOAD, 3),
                (MUL, 0),
                (ADD, 0),
                (STORE, 211),
            ]),
            [
                (Fld, vec![12]),
                (Msto, vec![211, 2]),
                (Fld, vec![13]),
                (Fadd, vec![211]),
                (Fld, vec![14]),
                (Madd, vec![211, 3]),
            ]
        );
        assert_eq!(
            commands(&[
                (SKIP, 0),
                (LOAD, 17),
                (MUL, 0),
                (LOAD, 23),
                (ADD, 0),
                (STORE, 23)
            ]),
            [(Madd, vec![23, 17])]
        );
    }

    // SPEC.md §81.2 – Stack och minne
    #[test]
    fn feedback_reads_see_the_old_destination_before_any_write() {
        assert_eq!(
            commands(&[
                (LOAD, 1),
                (LOAD, 2),
                (ADD, 0),
                (LOAD, 7),
                (ADD, 0),
                (STORE, 7)
            ]),
            [
                (Fld, vec![1]),
                (Fld, vec![2]),
                (Addp, vec![]),
                (Fadd, vec![7])
            ]
        );
        assert_eq!(
            commands(&[
                (LOAD, 1),
                (LOAD, 2),
                (LOAD, 7),
                (MUL, 0),
                (ADD, 0),
                (STORE, 7)
            ]),
            [
                (Fld, vec![1]),
                (Fld, vec![2]),
                (Fld, vec![7]),
                (Mulp, vec![]),
                (Addp, vec![]),
                (Fsto, vec![7])
            ]
        );
    }

    // SPEC.md §81.1 – Patchprogram, §81.2 – Stack och minne
    #[test]
    fn unsupported_operation_keeps_the_whole_dynamic_body() {
        for unsupported in [
            ins(CONST, (-0f32).to_bits()),
            ins(CONST, 0.5f32.to_bits()),
            ins(PICK, 1),
            ins(LOAD, 256),
            ins(STORE, 256),
            ins(JZ, 0),
            ins(RANDOM, 0),
            ins(PROJECT_LOAD, 0),
            ins(OUT, 1),
            Inst {
                int: true,
                ..ins(ADD, 0)
            },
            Inst {
                stepped: true,
                ..ins(LOAD, 0)
            },
            Inst {
                stride: 12,
                ..ins(STORE, 0)
            },
        ] {
            assert!(lower(&[ins(LOAD, 1), unsupported, ins(STORE, 2)]).is_none());
        }
    }
}
