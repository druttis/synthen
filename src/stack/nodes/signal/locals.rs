//! Keep short, private Float32 lifetimes on the evaluation stack.
//! Run before inter-node contracts so the usual stack budget includes them.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Once,
    Twice,
    Right,
}

type Plan = BTreeMap<usize, Use>;

fn plan(code: &[Inst], private: &[u8], uses: &[usize; 256]) -> Plan {
    let mut entries = vec![false; code.len() + 1];
    for i in code {
        if matches!(i.op, JZ | JMP | NEXT) {
            entries[i.target] = true;
        }
    }
    let mut result = Plan::new();
    for (pc, store) in code.iter().enumerate() {
        if store.op != STORE
            || store.int
            || store.phase_store.is_some()
            || store.depth != 1
            || !private.contains(&(store.arg as u8))
            || pc == 0
            || entries[pc]
        {
            continue;
        }
        let producer = &code[pc - 1];
        // Without a consuming store, Strict rounds the arithmetic result
        // explicitly and Compact keeps the register precision.
        if producer.int || !matches!(producer.op, LOAD | CONST | ADD..=DIV) {
            continue;
        }
        let read = |i: &Inst| i.op == LOAD && !i.int && i.arg == store.arg;
        let (kind, len) = match (uses[store.arg as usize], &code[pc + 1..]) {
            (2, [a, ..]) if read(a) => (Use::Once, 1),
            (3, [a, b, ..]) if read(a) && read(b) => (Use::Twice, 2),
            (2, [a, b, ..]) if matches!(a.op, LOAD | CONST) && !a.int && read(b) => (Use::Right, 2),
            _ => continue,
        };
        if !entries[pc + 1..=pc + len].contains(&true) {
            result.insert(pc, kind);
        }
    }
    result
}

fn apply(code: &mut [Inst], plan: &Plan) {
    // Leave instruction indices intact for jumps and shared operands.
    let op = |op, depth| Inst {
        op,
        depth,
        ..Default::default()
    };
    for (&pc, kind) in plan {
        code[pc] = op(SKIP, 1);
        if *kind == Use::Right {
            code[pc + 1].depth = 1;
            code[pc + 2] = op(SWAP, 2);
        } else {
            code[pc + 1] = op(SKIP, 1);
            if *kind == Use::Twice {
                code[pc + 2] = op(PICK, 1);
            }
        }
    }
}

pub(super) fn promote(
    patches: &[&Patch],
    batches: &[Bodies<'_>],
    bodies: &mut [Vec<Vec<Inst>>],
) -> Result<(), String> {
    let mut common = BTreeMap::<usize, Plan>::new();
    for ((patch, batch), nodes) in patches.iter().zip(batches).zip(bodies.iter()) {
        let mut uses = [0; 256];
        for i in nodes.iter().flatten() {
            if matches!(i.op, LOAD | STORE | NEXT) {
                uses[i.arg as usize] += 1;
            }
        }
        for &slot in patch
            .global_slots
            .iter()
            .chain(&patch.active_slots)
            .chain(patch.outputs.iter().map(|(_, _, s)| s))
        {
            uses[slot as usize] = 0;
        }
        let mut private = patch
            .bodies
            .iter()
            .zip(&patch.routing_ends)
            .zip(&patch.private_slots)
            .filter_map(|(((end, _), start), slots)| (end > start).then_some(slots.as_slice()));
        for (code, &(_, owner)) in nodes.iter().zip(&batch.names) {
            let Some(id) = owner else { continue };
            let local = plan(code, private.next().ok_or("missing private slots")?, &uses);
            common
                .entry(id)
                .and_modify(|p| p.retain(|pc, k| local.get(pc) == Some(k)))
                .or_insert(local);
        }
    }
    for (batch, nodes) in batches.iter().zip(bodies) {
        for (code, &(_, owner)) in nodes.iter_mut().zip(&batch.names) {
            if let Some(id) = owner {
                apply(code, &common[&id]);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ins(op: u8, arg: u32, depth: usize) -> Inst {
        Inst {
            op,
            arg,
            depth,
            ..Default::default()
        }
    }

    // SPEC.md §84.1 – Livslängd och kodgenerering
    #[test]
    fn only_dominated_private_reads_can_use_the_stack() {
        let mut code = vec![
            ins(CONST, 0, 0),
            ins(STORE, 1, 1),
            ins(LOAD, 1, 0),
            ins(OUT, 0, 1),
        ];
        let mut uses = [0; 256];
        uses[1] = 2;
        assert_eq!(plan(&code, &[1], &uses).len(), 1);
        assert!(plan(&code, &[], &uses).is_empty());
        uses[1] = 3;
        assert!(plan(&code, &[1], &uses).is_empty());
        uses[1] = 2;
        code[1].int = true;
        assert!(plan(&code, &[1], &uses).is_empty());
        code[1].int = false;
        for target in [1, 2] {
            code.push(Inst {
                op: JMP,
                target,
                ..Default::default()
            });
            assert!(plan(&code, &[1], &uses).is_empty());
            code.pop();
        }
    }

    // SPEC.md §84.2 – Verifiering
    #[test]
    fn right_divisor_keeps_the_same_stack_budget() {
        let mut code = vec![
            ins(CONST, 0, 0),
            ins(STORE, 1, 1),
            ins(CONST, 1, 0),
            ins(LOAD, 1, 1),
            ins(DIV, 0, 2),
            ins(OUT, 0, 1),
        ];
        let mut uses = [0; 256];
        uses[1] = 2;
        let p = plan(&code, &[1], &uses);
        apply(&mut code, &p);
        assert_eq!(code[3], ins(SWAP, 0, 2));
        assert!(links::balanced(&[code]));
    }
}
