//! SPEC.md §125 – Separata opkoder och operandkolumner
use super::*;

fn fixture() -> nodes::Countdown {
    let mut body = AsmBlock::new(Policy::Full);
    body.label("CODE_A_node");
    let mut store = AsmBlock::new(Policy::Frozen);
    store.label("VMOP_FSTO_node");
    nodes::Countdown {
        rows: vec![
            vec![
                (1, vec![2, 3]),
                (0, vec![]),
                (2, vec![253]),
                (1, vec![5, 7]),
                (0, vec![]),
            ],
            vec![(1, vec![9, 11]), (0, vec![])],
        ],
        names: vec!["VMOP_END".into(), "CODE_A".into(), "VMOP_FSTO".into()],
        handlers: vec![
            nodes::Handler {
                id: 1,
                shared: false,
                block: body,
            },
            nodes::Handler {
                id: 2,
                shared: false,
                block: store,
            },
        ],
        fixed: 1,
        flags: AsmBlock::new(Policy::Frozen),
        constants: AsmBlock::new(Policy::Frozen),
        saved: 0,
        mirror: None,
    }
}

#[test]
fn global_prefix_and_implicit_255_keep_distinct_entry_points() {
    let vm = fixture();
    let mut base = Wire::implicit(&vm, &[0, 0], "VMOP_FSTO").unwrap();
    let expected: &[(u8, &[u8])] = &[
        (1, &[2, 3]),
        (0, &[]),
        (255, &[]),
        (1, &[5, 7]),
        (0, &[]),
        (1, &[9, 11]),
        (0, &[]),
    ];
    assert_eq!(records(&base, &vm).unwrap(), expected);
    for (_, wire) in variants(&base, &vm).unwrap() {
        if wire.width == 0 {
            assert_eq!(wire.sizes, [(9, 4), (4, 0)]);
        } else {
            assert_eq!(wire.sizes, [(6, 3), (3, 0)]);
            assert_eq!(wire.stored_bytes, 16);
        }
    }
    let short = direct(&base, expected, true, false).unwrap();
    let mut p = AsmProgram::default();
    p.push(short.data);
    let s = p.render();
    // Global, other patch, voice. The latter starts at opcode offset 4.
    assert!(s.contains("db 1, 0, 1, 0, 255, 1, 0"));
    assert!(s.contains("patch_0:\n    db 0\n    db 2, 3\n    db 4\n    db 5, 7"));
    assert!(s.contains("patch_1:\n    db 2\n    db 9, 11"));
    base.sizes[0].1 = 3;
    assert!(records(&base, &vm).is_none());
}

#[test]
fn split_offsets_widen_before_encoding_or_decline() {
    for (count, width) in [
        (255, Some(1)),
        (256, Some(2)),
        (65535, Some(2)),
        (65536, None),
    ] {
        let mut vm = fixture();
        vm.rows = vec![vec![(1, vec![]); count - 1], vec![(0, vec![])]];
        vm.rows[0].push((0, vec![]));
        let base = Wire::new(&vm, &[0, 0], false).unwrap();
        let data = records(&base, &vm).unwrap();
        assert_eq!(direct(&base, &data, false, false).map(|w| w.width), width);
        assert_eq!(direct(&base, &data, true, false).unwrap().width, 1);
    }
}
