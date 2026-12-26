use super::{
    nodes::{FORWARD, Inst, MEMORY, SKIP},
    op::*,
};

#[derive(Default)]
struct Slot {
    store: Option<(usize, usize)>,
    load: Option<(usize, usize)>,
    blocked: bool,
}

// Keep the values below a promoted result out of reach until its LOAD.
// In particular, an earlier skipped LOAD exposes no operands yet, so
// consecutive loads can consume two producers in their original order.
fn fits(inst: &Inst, below: usize) -> bool {
    let operands = match inst.op {
        SKIP
        | FORWARD
        | JMP
        | NOTE
        | VELOCITY
        | GATE
        | TRIGGER
        | LEFT
        | RIGHT
        | RANDOM
        | PROJECT_LOAD
        | LOAD
        | CONST
        | PUSH
        | INTEGER
        | LAST_VOICE_L..=LAST_FX_R => 0,
        STORE
        | OUT
        | DROP
        | JZ
        | NEG
        | SIN
        | ABS
        | FLOOR
        | FRACT
        | AFRACT
        | PHASE_FLOAT..=PHASE_TRI
        | EXP2
        | NOT
        | TO_INT
        | TO_FLOAT
        | PROJECT_STORE
        | PROJECT_INDEX
        | INDEX => 1,
        ADD | SUB | MUL | DIV | MIN | MAX | LT | LE | GT | GE | EQ | NE | AND | OR | SET_INDEX
        | PROJECT_SET_INDEX | PHASE_ADD => 2,
        op if (MEMORY + ADD..=MEMORY + DIV).contains(&op) => 1,
        _ => return false,
    };
    let extra = usize::from(inst.op == OUT && inst.arg == 2);
    inst.depth >= below + operands && inst.depth + extra < 8
}

pub(super) fn plan(nodes: &mut [Vec<Inst>], active: &[u8]) -> usize {
    let mut slots: [Slot; 256] = std::array::from_fn(|_| Slot::default());
    for &id in active {
        slots[id as usize].blocked = true;
    }
    let mut code = Vec::new();
    for (node, body) in nodes.iter_mut().enumerate() {
        // A forward jump can bypass instructions up to (excluding) its
        // destination. Decline all links through a node containing a loop.
        let looping = body
            .iter()
            .enumerate()
            .any(|(pc, i)| i.op == NEXT || (matches!(i.op, JZ | JMP) && i.target <= pc));
        let mut until = 0;
        for (pc, inst) in body.iter_mut().enumerate() {
            if matches!(inst.op, JZ | JMP) {
                until = until.max(inst.target);
            }
            if matches!(inst.op, STORE | LOAD | NEXT) {
                let slot = &mut slots[inst.arg as usize];
                slot.blocked |= inst.int || looping || pc < until;
                let pos = (node, code.len());
                slot.blocked |= match inst.op {
                    STORE => slot.store.replace(pos).is_some() || inst.depth != 1,
                    LOAD => slot.load.replace(pos).is_some(),
                    _ => true,
                };
            }
            code.push((inst, looping));
        }
    }

    // Visit consumers in execution order. Each rewrite raises the stack
    // by one only between its endpoints, including the skipped LOAD.
    let mut count = 0;
    for load in 0..code.len() {
        let inst = &*code[load].0;
        if inst.op != LOAD {
            continue;
        }
        let slot = &slots[inst.arg as usize];
        let (Some((from, store)), Some((to, _))) = (slot.store, slot.load) else {
            continue;
        };
        let below = inst.depth;
        if slot.blocked
            || from >= to
            || code[store].0.depth != below + 1
            || code[store + 1..load]
                .iter()
                .any(|(i, looping)| *looping || !fits(i, below))
        {
            continue;
        }
        // A removed binding must not produce an instance operand.
        for pc in [store, load] {
            code[pc].0.op = SKIP;
            code[pc].0.arg = 0;
        }
        code[store].0.op = FORWARD;
        for (inst, _) in &mut code[store + 1..=load] {
            inst.depth += 1;
        }
        count += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ins(op: u8, arg: u32, depth: usize) -> Inst {
        Inst {
            op,
            arg,
            depth,
            ..Inst::default()
        }
    }

    // SPEC.md §7 – Återanvändning av DSP-kod
    #[test]
    fn paired_results_and_following_chain_stay_on_stack() {
        let mut nodes = [
            vec![ins(NOTE, 0, 0), ins(STORE, 0, 1)],
            vec![ins(GATE, 0, 0), ins(SIN, 0, 1), ins(STORE, 1, 1)],
            vec![
                ins(LOAD, 0, 0),
                ins(LOAD, 1, 1),
                ins(MUL, 0, 2),
                ins(STORE, 2, 1),
            ],
            vec![ins(LOAD, 2, 0), ins(OUT, 2, 1)],
        ];
        assert_eq!(plan(&mut nodes, &[]), 3);
        assert_eq!(nodes[1][1].depth, 2);
        assert_eq!(nodes[2][2].depth, 2);
        assert_eq!(
            nodes
                .iter()
                .flatten()
                .filter(|i| matches!(i.op, SKIP | FORWARD))
                .count(),
            6
        );
    }

    // SPEC.md §7 – Återanvändning av DSP-kod
    #[test]
    fn preserve_memory_for_unsafe_links() {
        let source = vec![ins(NOTE, 0, 0), ins(STORE, 0, 1)];
        let sink = vec![ins(LOAD, 0, 0), ins(OUT, 2, 1)];
        let mut pair = [source.clone(), sink.clone()];
        assert_eq!(plan(&mut pair, &[0]), 0);
        pair.swap(0, 1);
        assert_eq!(plan(&mut pair, &[]), 0);
        let mut branch = ins(JZ, 0, 1);
        branch.target = 4;
        let mut conditional = vec![ins(GATE, 0, 0), branch];
        conditional.extend(sink.clone());
        assert_eq!(plan(&mut [source.clone(), conditional], &[]), 0);
        let mut shared = [source.clone(), sink.clone(), sink.clone()];
        assert_eq!(plan(&mut shared, &[]), 0);
        let mut deep = (0..8).map(|d| ins(NOTE, 0, d)).collect::<Vec<_>>();
        deep.extend((1..=8).rev().map(|d| ins(DROP, 0, d)));
        assert_eq!(plan(&mut [source, deep, sink], &[]), 0);
    }
}
