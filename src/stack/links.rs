use super::{
    nodes::{FORWARD, Inst, MEMORY, PICK, RESTORE, SKIP, SPILL, SWAP},
    op::*,
};

use crate::export::Precision;

#[derive(Default)]
struct Slot {
    store: Option<(usize, usize)>,
    loads: Vec<(usize, usize)>,
    blocked: bool,
    conditional_last: bool,
}

// Contracts describe actual x87 occupancy, including helper calls. Values
// below the inputs are never changed. 'peak' is extra space above entry.
struct Contract {
    inputs: usize,
    delta: isize,
    peak: usize,
}

fn contract(i: &Inst, depth: usize) -> Option<Contract> {
    let (inputs, delta, peak) = match i.op {
        SKIP | JMP | NEXT => (0, 0, 0),
        SPILL => (2, -1, 0),
        RESTORE => (1, 1, 1),
        FORWARD => (1, 0, 0),
        SWAP => (2, 0, 0),
        NOTE
        | VELOCITY
        | GATE
        | TRIGGER
        | LEFT
        | RIGHT
        | RANDOM
        | FX_READ
        | TRANSPORT
        | PROJECT_LOAD
        | LOAD
        | CONST
        | ZERO
        | ONE
        | NCONST
        | INTEGER
        | LAST_VOICE_L..=LAST_FX_R => (0, 1, 1),
        PICK if i.arg < 8 => (i.arg as usize + 1, 1, 1),
        OUT => (1, -1, usize::from(i.arg == 2)),
        STORE | DROP | JZ | PROJECT_STORE => (1, -1, 0),
        // The full-stack helpers spill and restore ST1 as an exact tword.
        SIN | EXP2 | FRACT => (1, 0, usize::from(depth < 8)),
        NEG
        | ABS
        | FLOOR
        | CEIL
        | ROUND
        | AFRACT
        | PHASE_FLOAT..=PHASE_TRI
        | NOT
        | TO_INT
        | TO_FLOAT
        | PROJECT_INDEX
        | INDEX => (1, 0, 0),
        ADD..=MAX | LT..=NE | AND | OR | PHASE_ADD => (2, -1, 0),
        SET_INDEX | PROJECT_SET_INDEX => (2, -2, 0),
        op if (MEMORY + ADD..=MEMORY + DIV).contains(&op) => (1, 0, 0),
        _ => return None,
    };
    Some(Contract {
        inputs,
        delta,
        peak,
    })
}

pub(super) fn stack_effect(i: &Inst) -> Option<(usize, usize)> {
    let c = contract(i, i.depth)?;
    Some((c.inputs, c.inputs.checked_add_signed(c.delta)?))
}

// A carried signal must never turn a short transcendental into a
// full-stack helper in only one invocation of a shared routine.
pub(super) fn peak(i: &Inst) -> Option<usize> {
    Some(i.depth + contract(i, i.depth)?.peak)
}

// Only expressions can cross eight values. Branches join at statement
// boundaries, so no expression spill can be live at a branch or its target.
// Keep the bottom six registers and the two operands needed by a binary op.
// A push at capacity saves ST1, retaining ST0 as the next left operand.
// A reduction then opens a register for the most recently saved left operand.
pub(super) fn lower_spills(body: &mut Vec<Inst>) -> usize {
    if !body.iter().any(|i| i.depth > 8) {
        return 0;
    }
    let mut starts = Vec::with_capacity(body.len() + 1);
    let mut peak = 0;
    let mut types = Vec::new();
    for mut inst in std::mem::take(body) {
        starts.push(body.len());
        let d = inst.depth;
        debug_assert_eq!(d, types.len());
        let c = contract(&inst, d).expect("decoded instruction");
        inst.depth = d.min(8);
        if d >= 8 && c.delta == 1 {
            body.push(Inst {
                op: SPILL,
                arg: (d - 8) as u32,
                depth: 8,
                int: types[d - 2],
                ..Inst::default()
            });
            peak = peak.max(d - 7);
            inst.depth = 7;
        }
        types.truncate(d - c.inputs);
        types.resize(
            d.checked_add_signed(c.delta).unwrap(),
            inst.integer_result(),
        );
        body.push(inst);
        if d > 8 && c.delta == -1 {
            let int = types[d - 3];
            body.push(Inst {
                op: RESTORE,
                arg: (d - 9) as u32,
                depth: 7,
                int,
                ..Inst::default()
            });
        }
    }
    starts.push(body.len());
    for inst in body.iter_mut() {
        if matches!(inst.op, JZ | JMP | NEXT) {
            inst.target = starts[inst.target];
        }
    }
    assert!(balanced(std::slice::from_ref(body)));
    peak
}

// At a branch both the next instruction and the target must agree with
// the post-instruction depth. Each call inherits the prior node's exit.
pub(super) fn balanced(nodes: &[Vec<Inst>]) -> bool {
    let mut depth = 0;
    for body in nodes {
        let mut end = None;
        let mut live = 0usize;
        for i in body {
            let Some(c) = contract(i, depth) else {
                return false;
            };
            if i.depth != depth || depth < c.inputs || depth + c.peak > 8 {
                return false;
            }
            match i.op {
                SPILL if i.arg as usize == live => live += 1,
                RESTORE if i.arg as usize + 1 == live => live -= 1,
                SPILL | RESTORE => return false,
                JZ | JMP | NEXT if live != 0 => return false,
                _ => {}
            }
            depth = depth.checked_add_signed(c.delta).unwrap();
            if matches!(i.op, JZ | JMP | NEXT) {
                if i.target == body.len() {
                    if end.replace(depth).is_some_and(|other| other != depth) {
                        return false;
                    }
                } else if body.get(i.target).is_none_or(|dst| dst.depth != depth) {
                    return false;
                }
            }
        }
        if live != 0 || end.is_some_and(|d| d != depth) {
            return false;
        }
    }
    depth == 0
}

// Inserting a value below an existing PICK must not change its source.
// Reserve the temporary register for stereo output and x87 math as well.
fn fits(inst: &Inst, below: usize) -> bool {
    let raised = inst.depth + 1;
    contract(inst, raised).is_some_and(|c| inst.depth >= below + c.inputs && raised + c.peak <= 8)
}

pub(super) fn plan(
    nodes: &mut [Vec<Inst>],
    active: &[u8],
    precision: Precision,
    swap: bool,
) -> usize {
    if !balanced(nodes) {
        return 0;
    }
    let mut trial = nodes.to_vec();
    let count = promote(
        &mut trial,
        active,
        precision,
        swap && precision == Precision::Float32,
    );
    if count == 0 || !balanced(&trial) {
        return 0;
    }
    nodes.swap_with_slice(&mut trial);
    count
}

// Keep dynamic bodies intact, including their join checks. For a body
// with one proven path, plan only the executed instructions. A JZ still
// consumes its condition, even if a later emitter can omit the push/pop.
pub(super) fn plan_paths(
    nodes: &mut [Vec<Inst>],
    paths: &[Vec<bool>],
    active: &[u8],
    precision: Precision,
    swap: bool,
) -> usize {
    if precision != Precision::Float32 || !paths.iter().any(|path| path.contains(&false)) {
        return plan(nodes, active, precision, swap);
    }
    let mut projected = nodes.to_vec();
    for (body, path) in projected.iter_mut().zip(paths) {
        if !path.contains(&false) {
            continue;
        }
        let mut pc = 0;
        body.retain_mut(|i| {
            let keep = path[pc];
            pc += 1;
            match i.op {
                JZ => i.op = DROP,
                JMP => i.op = SKIP,
                _ => {}
            }
            keep
        });
    }
    // A selected arm may consume the producer as its right operand.
    // FXCH restores the original order even for subtraction and division.
    let count = plan(&mut projected, active, precision, true);
    let mut ordinary = nodes.to_vec();
    let old = plan(&mut ordinary, active, precision, swap);
    if count <= old {
        nodes.swap_with_slice(&mut ordinary);
        return old;
    }
    for ((body, path), code) in nodes.iter_mut().zip(paths).zip(projected) {
        for (i, chosen) in body
            .iter_mut()
            .zip(path)
            .filter_map(|(i, &live)| live.then_some(i))
            .zip(code)
        {
            if matches!(i.op, JZ | JMP) {
                i.depth = chosen.depth;
            } else {
                *i = chosen;
            }
        }
    }
    count
}

fn promote(nodes: &mut [Vec<Inst>], active: &[u8], precision: Precision, swap: bool) -> usize {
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
                // A conditional reader may copy a live value without
                // consuming it. Its producer and final reader must still
                // be mandatory on every path through this interval.
                let conditional = pc < until;
                slot.blocked |= inst.int
                    || looping
                    || (conditional && (inst.op != LOAD || precision != Precision::Float32));
                let pos = (node, code.len());
                slot.blocked |= match inst.op {
                    STORE => slot.store.replace(pos).is_some() || inst.depth != 1,
                    LOAD => {
                        slot.conditional_last = conditional;
                        slot.loads.push(pos);
                        false
                    }
                    _ => true,
                };
            }
            code.push((inst, looping, pc < until));
        }
    }

    // Finish lifetimes in consumption order. In Extended, preserve the
    // old single-use forwarding decisions first: a new fan-out must never
    // displace one and accidentally reintroduce a float32 rounding point.
    let mut candidates = slots
        .iter()
        .filter_map(|s| {
            let (from, store) = s.store?;
            let (first, _) = *s.loads.first()?;
            (!s.blocked && !s.conditional_last && from < first)
                .then_some((store, s.loads.as_slice()))
        })
        .collect::<Vec<_>>();
    candidates.sort_unstable_by_key(|(_, loads)| {
        (
            precision == Precision::Extended && loads.len() > 1,
            loads.last().unwrap().1,
        )
    });

    let mut count = 0;
    for (store, loads) in candidates {
        let (&(to, last), copies) = loads.split_last().unwrap();
        // x + x can consume the original first and duplicate its top.
        // Never skip a load across a node boundary for this shortcut.
        let pair = copies.last().is_some_and(|&(node, pc)| {
            node == to && pc + 1 == last && !code[pc].2 && code[store].0.depth == code[last].0.depth
        });
        let (consume, earlier) = if pair {
            (last - 1, &copies[..copies.len() - 1])
        } else {
            (last, copies)
        };
        // A producer can also supply the right operand. Carry it under
        // the expression for the left operand, then exchange the two at
        // the original load. No order changes even for SUB and DIV.
        let below = code[store].0.depth - 1;
        let exchange = swap && code[consume].0.depth == below + 1;
        if (!exchange && code[consume].0.depth != below)
            || code[store + 1..consume]
                .iter()
                .any(|(i, looping, _)| *looping || !fits(i, below))
        {
            continue;
        }
        // Removing the original memory write must not remove a narrowing
        // conversion. Only known f32 sources may gain new links in Extended.
        if !copies.is_empty()
            && precision == Precision::Extended
            && (store == 0
                || !matches!(
                    code[store - 1].0.op,
                    LOAD | CONST
                        | LEFT
                        | RIGHT
                        | VELOCITY
                        | GATE
                        | TRIGGER
                        | NOTE
                        | FX_READ
                        | TRANSPORT
                        | PROJECT_LOAD
                        | LAST_VOICE_L..=LAST_FX_R
                ))
        {
            continue;
        }
        code[store].0.op = FORWARD;
        code[store].0.arg = 0;
        for &(_, pc) in earlier {
            let i = &mut *code[pc].0;
            i.op = PICK;
            i.arg = (i.depth - below) as u32;
        }
        code[consume].0.op = if exchange { SWAP } else { SKIP };
        code[consume].0.arg = 0;
        if pair {
            code[last].0.op = PICK;
            code[last].0.arg = 0;
        }
        for (inst, _, _) in &mut code[store + 1..=consume] {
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

    // SPEC.md §37.6 – Register och temporär lagring
    #[test]
    fn exact_spills_reuse_slots_and_remap_branch_targets() {
        for depth in [7, 8, 9, 12, 31] {
            let mut body = vec![ins(GATE, 0, 0), ins(JZ, 0, 1)];
            for _ in 0..2 {
                body.extend((0..depth).map(|d| ins(LEFT, 0, d)));
                body.push(ins(EXP2, 0, depth));
                body.extend((2..=depth).rev().map(|d| ins(SUB, 0, d)));
                body.push(ins(OUT, 2, 1));
            }
            body[1].target = body.len();
            assert_eq!(lower_spills(&mut body), depth.saturating_sub(8));
            assert_eq!(body[1].target, body.len());
            assert!(balanced(std::slice::from_ref(&body)));
            assert_eq!(
                body.iter().filter(|i| i.op == SPILL).count(),
                depth.saturating_sub(8) * 2
            );
            if let Some(i) = body.iter_mut().find(|i| i.op == RESTORE) {
                i.arg += 1;
                assert!(!balanced(std::slice::from_ref(&body)));
            }
        }
    }

    // SPEC.md §42.3 – Signalrouting på x87-stacken
    #[test]
    fn right_input_is_copied_then_exchanged_without_reordering_the_subtraction() {
        let producer = vec![ins(LEFT, 0, 0), ins(STORE, 4, 1)];
        let sink = vec![
            ins(RIGHT, 0, 0),
            ins(LOAD, 4, 1),
            ins(SUB, 0, 2),
            ins(OUT, 1, 1),
        ];
        let mut nodes = [producer, sink.clone(), sink];
        let original = nodes.clone();
        assert_eq!(plan(&mut nodes, &[], Precision::Extended, true), 0);
        assert_eq!(plan(&mut nodes, &[4], Precision::Float32, true), 0);
        assert_eq!(nodes, original);
        assert_eq!(plan(&mut nodes, &[], Precision::Float32, true), 1);
        assert_eq!(nodes[0][1], ins(FORWARD, 0, 1));
        assert_eq!(nodes[1][1], ins(PICK, 1, 2));
        assert_eq!(nodes[2][1], ins(SWAP, 0, 2));
        assert_eq!(nodes[2][2], ins(SUB, 0, 2));
        assert!(balanced(&nodes));
        assert!(!balanced(&[vec![
            ins(LEFT, 0, 0),
            ins(SWAP, 0, 1),
            ins(DROP, 0, 1)
        ]]));
    }

    // SPEC.md §42.3 – Signalrouting på x87-stacken, §35.5 – Stackbudget och minne
    #[test]
    fn right_operand_keeps_memory_across_feedback_loops_and_overflow() {
        let source = vec![ins(LEFT, 0, 0), ins(STORE, 4, 1)];
        let sink = vec![
            ins(RIGHT, 0, 0),
            ins(LOAD, 4, 1),
            ins(DIV, 0, 2),
            ins(OUT, 2, 1),
        ];
        let mut deep = (0..8).map(|d| ins(NOTE, 0, d)).collect::<Vec<_>>();
        deep.extend((1..=8).rev().map(|d| ins(DROP, 0, d)));
        let mut branch = ins(JZ, 0, 1);
        branch.target = 4;
        let mut conditional = vec![ins(GATE, 0, 0), branch];
        conditional.extend(source.clone());
        for mut nodes in [
            vec![sink.clone(), source.clone(), sink.clone()],
            vec![source.clone(), vec![ins(NEXT, 3, 0)], sink.clone()],
            vec![source, deep, sink.clone()],
            vec![conditional, sink],
        ] {
            let original = nodes.clone();
            assert!(balanced(&nodes));
            assert_eq!(plan(&mut nodes, &[], Precision::Float32, true), 0);
            assert_eq!(nodes, original);
        }
    }

    // SPEC.md §42.3 – Signalrouting på x87-stacken, §35.8 – Verifiering
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn swap_right_operand_renders_both_readers_bit_exactly() {
        use crate::{
            cell::Cell,
            export,
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(32, 60, 1, 4).unwrap();
        let patch = p.add_patch("Difference");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        let build = |_, keep| {
            let mut graph = Graph::default();
            let src = graph.add("float t; out x; t+=0.001; x=t*1.1;")?;
            let dst = graph.add("in x; audioout l,r; l=0.75-x; r=0.5-x;")?;
            graph.connect(src, "x", dst, "x")?;
            Patch::compile_song_graph(graph, 32, &[], keep)
        };
        let reference = export::compile_with_precision(&p, build, Precision::Float32).unwrap();
        let trials =
            export::compile_stack_trials(&p, build, Precision::Float32, |_| false, None).unwrap();
        assert_eq!(trials.len(), 3);
        assert!(
            trials[0].source.matches("fxch st1").count()
                > reference.source.matches("fxch st1").count()
        );
        let pcm = |s: &str| {
            export::win32::render(s)
                .into_iter()
                .map(|f| f.map(f32::to_bits))
                .collect::<Vec<_>>()
        };
        let expected = pcm(&reference.source);
        assert_ne!(expected[0], expected[1]);
        for trial in trials {
            assert_eq!(pcm(&trial.source), expected);
            let extra = trial.routine_trials(true, &false.into()).unwrap();
            assert!(
                extra
                    .iter()
                    .any(|(name, s)| name == "dsp-swap-native" && s == &trial.source)
            );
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
        assert_eq!(plan(&mut nodes, &[], Precision::Float32, false), 3);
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
        assert_eq!(plan(&mut pair, &[0], Precision::Float32, false), 0);
        pair.swap(0, 1);
        assert_eq!(plan(&mut pair, &[], Precision::Float32, false), 0);
        let mut branch = ins(JZ, 0, 1);
        branch.target = 4;
        let mut conditional = vec![ins(GATE, 0, 0), branch];
        conditional.extend(sink.clone());
        assert_eq!(
            plan(
                &mut [source.clone(), conditional],
                &[],
                Precision::Float32,
                false
            ),
            0
        );
        let mut shared = [source.clone(), sink.clone(), source.clone(), sink.clone()];
        assert_eq!(plan(&mut shared, &[], Precision::Float32, false), 0);
        let mut deep = (0..8).map(|d| ins(NOTE, 0, d)).collect::<Vec<_>>();
        deep.extend((1..=8).rev().map(|d| ins(DROP, 0, d)));
        assert_eq!(
            plan(&mut [source, deep, sink], &[], Precision::Float32, false),
            0
        );
    }

    // SPEC.md §35.4 – Livslängd över nodgränser
    #[test]
    fn early_readers_pick_the_live_source_under_other_operands() {
        for precision in [Precision::Float32, Precision::Extended] {
            let mut nodes = [
                vec![ins(LEFT, 0, 0), ins(STORE, 5, 1)],
                vec![
                    ins(RIGHT, 0, 0),
                    ins(LOAD, 5, 1),
                    ins(SUB, 0, 2),
                    ins(OUT, 0, 1),
                ],
                vec![ins(LOAD, 5, 0), ins(OUT, 1, 1)],
                vec![ins(LOAD, 5, 0), ins(DROP, 0, 1)],
            ];
            assert_eq!(plan(&mut nodes, &[], precision, false), 1);
            assert_eq!(nodes[0][1], ins(FORWARD, 0, 1));
            assert_eq!(nodes[1][1], ins(PICK, 1, 2));
            assert_eq!(nodes[2][0], ins(PICK, 0, 1));
            assert_eq!(nodes[3][0], ins(SKIP, 0, 1));
            assert!(balanced(&nodes));
        }
    }

    // SPEC.md §35.2 – Stackkontrakt, §35.4 – Livslängd över nodgränser
    #[test]
    fn duplicate_for_sum_preserves_extended_precision_at_original_store() {
        let mut nodes = [
            vec![
                ins(LEFT, 0, 0),
                ins(RIGHT, 0, 1),
                ins(MUL, 0, 2),
                ins(STORE, 3, 1),
            ],
            vec![
                ins(LOAD, 3, 0),
                ins(LOAD, 3, 1),
                ins(ADD, 0, 2),
                ins(OUT, 2, 1),
            ],
        ];
        let original = nodes.clone();
        assert_eq!(plan(&mut nodes, &[], Precision::Extended, false), 0);
        assert_eq!(nodes, original);
        assert_eq!(plan(&mut nodes, &[], Precision::Float32, false), 1);
        assert_eq!(nodes[1][0], ins(SKIP, 0, 1));
        assert_eq!(nodes[1][1], ins(PICK, 0, 1));
    }

    // SPEC.md §35.2 – Stackkontrakt, §35.5 – Stackbudget och minne
    #[test]
    fn check_branch_joins_and_spill_or_decline_at_eight() {
        let mut branch = ins(JZ, 0, 1);
        branch.target = 3;
        let mut invalid = [vec![
            ins(GATE, 0, 0),
            branch,
            ins(NOTE, 0, 0),
            ins(DROP, 0, 1),
        ]];
        assert!(!balanced(&invalid));
        invalid[0][1].target = 4;
        assert!(balanced(&invalid));
        assert!(!balanced(&[vec![ins(LEFT, 0, 0)]]));
        assert!(!balanced(&[vec![ins(PICK, 0, 0), ins(DROP, 0, 1)]]));
        let source = vec![ins(LEFT, 0, 0), ins(STORE, 2, 1)];
        let sink = vec![ins(LOAD, 2, 0), ins(OUT, 1, 1)];
        let mut body = (0..7).map(|d| ins(NOTE, 0, d)).collect::<Vec<_>>();
        body.push(ins(SIN, 0, 7));
        body.push(ins(OUT, 2, 7));
        body.extend((1..=6).rev().map(|d| ins(DROP, 0, d)));
        let mut nodes = [source, sink.clone(), body, sink];
        assert!(balanced(&nodes));
        assert_eq!(plan(&mut nodes, &[], Precision::Float32, false), 0);
        nodes[2][8].arg = 0;
        assert_eq!(plan(&mut nodes, &[], Precision::Float32, false), 1);
        assert_eq!(nodes[2][7].depth, 8);
        assert!(balanced(&nodes));
    }

    // SPEC.md §35.5 – Stackbudget och minne
    #[test]
    fn pinned_conditional_and_looping_fan_out_keep_memory() {
        let source = vec![ins(LEFT, 0, 0), ins(STORE, 2, 1)];
        let sink = vec![ins(LOAD, 2, 0), ins(OUT, 1, 1)];
        let mut branch = ins(JZ, 0, 1);
        branch.target = 4;
        let mut conditional = vec![ins(GATE, 0, 0), branch];
        conditional.extend(source.clone());
        let looping = vec![ins(NEXT, 7, 0)];
        for (mut nodes, pins) in [
            (vec![source.clone(), sink.clone(), sink.clone()], vec![2]),
            (vec![conditional, sink.clone(), sink.clone()], vec![]),
            (vec![source, sink.clone(), looping, sink], vec![]),
        ] {
            let original = nodes.clone();
            assert!(balanced(&nodes));
            assert_eq!(plan(&mut nodes, &pins, Precision::Float32, false), 0);
            assert_eq!(nodes, original);
        }
    }
}
