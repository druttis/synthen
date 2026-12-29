use super::*;
use crate::stack::nodes::{FORWARD, SKIP};

fn op(op: u8, arg: u32, depth: usize) -> Inst {
    Inst {
        op,
        arg,
        depth,
        ..Inst::default()
    }
}

fn caller(condition: u8, value: u32) -> Bodies<'static> {
    let mut chooser = vec![
        op(condition, value, 0),
        op(JZ, 0, 1),
        op(LOAD, 0, 0),
        op(LOAD, 1, 1),
        op(MUL, 0, 2),
        op(OUT, 0, 1),
        op(JMP, 0, 0),
        op(LOAD, 0, 0),
        op(OUT, 0, 1),
    ];
    chooser[1].target = 7;
    chooser[6].target = 9;
    Bodies {
        nodes: vec![
            vec![op(GATE, 0, 0), op(STORE, 0, 1)],
            vec![op(VELOCITY, 0, 0), op(STORE, 1, 1)],
            chooser,
        ],
        names: vec![(None, Some(0)), (None, Some(1)), (None, Some(2))],
        ..Bodies::default()
    }
}

// SPEC.md §56.3 – Stack genom statiska grenar
#[test]
fn shared_body_can_consume_one_or_two_values_by_path() {
    let patch = Patch::compile_node("audioout l,r; l=0; r=0;", 48000).unwrap();
    let mut calls = [caller(INTEGER, 1), caller(INTEGER, 0)];
    uniform(
        &[&patch, &patch],
        &mut calls,
        Precision::Float32,
        false,
        false,
    )
    .unwrap();
    assert_eq!((calls[0].links, calls[1].links), (2, 1));
    for batch in &calls {
        let body = &batch.nodes[2];
        assert_eq!(body[0].depth, batch.links);
        assert_eq!(body[1].op, JZ);
        assert_eq!(body[6].op, JMP);
        assert_eq!(batch.nodes[0][1].op, FORWARD);
        for pc in [2, 3, 7] {
            assert_eq!(body[pc].op, SKIP);
        }
    }
    assert_eq!(calls[1].nodes[1][1].op, STORE);
}

// SPEC.md §56.3 – Stack genom statiska grenar
#[test]
fn dynamic_conditions_and_pinned_slots_stay_in_memory() {
    let mut patch = Patch::compile_node("audioout l,r; l=0; r=0;", 48000).unwrap();
    let mut dynamic = [caller(GATE, 0)];
    uniform(&[&patch], &mut dynamic, Precision::Float32, false, false).unwrap();
    assert_eq!(dynamic[0].links, 0);
    patch.active_slots.push(1);
    let mut pinned = [caller(CONST, 1f32.to_bits())];
    uniform(&[&patch], &mut pinned, Precision::Float32, false, false).unwrap();
    assert_eq!(pinned[0].links, 1);
    assert_eq!(pinned[0].nodes[2][3].op, LOAD);
    assert_eq!(pinned[0].nodes[2][2].op, SKIP);
}
