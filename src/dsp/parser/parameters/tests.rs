// SPEC.md §73 – Typade parametrar och kontextberoende presentation
use super::*;

// SPEC.md §74.1 – Enumetiketter och deklarationsordning
#[test]
fn named_choices_resolve_later_selectors_and_keep_their_code_names() {
    let p = compile(
        r#"
        enum Wave { Sine, Hold label "S&H" };
        param i8 transpose { when wave == Wave.Hold { default -12 } };
        uparam level default 128 { when wave == Wave.Hold { default 32 } };
        param Wave wave default Wave.Hold;
        out y;
        y = wave == Wave.Hold;
    "#,
    )
    .unwrap();
    assert_eq!(p.bindings[0].integer, Some(-12));
    assert_eq!(p.bindings[0].initial, -12.);
    assert_eq!(p.bindings[1].initial, 0.25);
    let wave = p.bindings[2].control.as_ref().unwrap();
    assert_eq!(wave.display(0.), "Sine");
    assert_eq!(wave.display(1.), "S&H");
}

// SPEC.md §74.1 – Enumetiketter och deklarationsordning
#[test]
fn invalid_member_labels_and_late_selectors_are_rejected() {
    for code in [
        r#"enum W { Hold label " " };"#,
        r#"enum W { Hold label "A", Hold label "B" };"#,
        r#"enum W { Hold label "A" }; param W w default W.A;"#,
        "uparam x { when m == E.A {} }; param i8 m;",
        "uparam x { when m == E.A {} }; param F m;",
        "uparam x { when x == E.A {} };",
        "uparam x { when m == E.A {} when m == F.B {} }; param E m;",
        "uparam x { when m == E.A {} when n == E.B {} }; param E m; param E n;",
        "uparam x { when m == E.A {} when m == E.A {} }; param E m;",
        "uparam x { when m != E.A {} when m == E.B {} }; param E m;",
        "uparam x { when m == E.A {} when m != E.B {} }; param E m;",
        "uparam x { when m == U.A {} }; enum U { A }; param U m;",
        "uparam x { when m == E.A {} };",
        "uparam x { when m == ",
    ] {
        assert!(
            compile(&format!("enum E {{A,B}}; enum F {{A,B}}; {code}")).is_err(),
            "{code}"
        );
    }
}

// SPEC.md §74.1 – Enumetiketter och deklarationsordning
#[test]
fn negated_selector_matches_all_but_one_member() {
    let p = compile(
        "enum Wave { Sine, Pulse, Saw };
        uparam width default 50 { when wave != Wave.Pulse { visible false default 0 } };
        param Wave wave default Wave.Saw;",
    )
    .unwrap();
    assert_eq!(p.bindings[0].initial, 0.);
    let width = p.bindings[0].control.as_ref().unwrap();
    assert!(!width.resolve(|_| 0.).unwrap().2);
    assert!(width.resolve(|_| 1.).is_none());
    assert!(!width.resolve(|_| 2.).unwrap().2);
}

#[test]
fn typed_parameters_have_raw_defaults_and_dsp_types() {
    let p = compile(
        r#"
        param i8 transpose default -48 range -48, 48;
        param u8 level default 255;
        param i16 low default -32768;
        param u16 high default 65535;
        param f32 rate log range .1, 10 default 1;
        nparam cents range -63, 63 default -63;
        uparam gain label "Gain" default 128;
        nparam offset;
        param f32 mix;
    "#,
    )
    .unwrap();
    let expected = [
        (Storage::I8, -48., Type::Int),
        (Storage::U8, 255., Type::Int),
        (Storage::I16, -32768., Type::Int),
        (Storage::U16, 65535., Type::Int),
        (Storage::F32, 1., Type::Float),
        (Storage::I8, -63. / 64., Type::Float),
        (Storage::U8, 1., Type::Float),
        (Storage::I8, 0., Type::Float),
        (Storage::F32, 0., Type::Float),
    ];
    assert_eq!(p.bindings.len(), expected.len());
    for (binding, (storage, initial, ty)) in p.bindings.iter().zip(expected) {
        assert_eq!(binding.control.as_ref().unwrap().storage(), Ok(storage));
        assert_eq!((binding.initial, binding.ty()), (initial, ty));
    }
    assert_eq!(p.bindings[5].display_name(), "cents");
    assert_eq!(p.bindings[6].display_name(), "Gain");
    assert_eq!(p.bindings[7].control.as_ref().unwrap().range(), (-1., 1.));
    assert_eq!(p.bindings[8].control.as_ref().unwrap().range(), (0., 1.));
}

#[test]
fn qualified_constants_and_initial_mode() {
    let p = compile(
        r#"
        enum Mode { MS, SYNC, OFF };
        param Mode mode default Mode.SYNC;
        uparam duration label "Time" default 50 format "{raw} ms" {
            when mode == Mode.SYNC { label "Division" range 1, 16 default 4 format "1/{raw}" }
            when mode == Mode.OFF { visible false }
        };
        out y;
        switch (mode) { case Mode.SYNC { y = duration + Mode.OFF; } }
    "#,
    )
    .unwrap();
    assert_eq!(p.bindings[0].integer, Some(1));
    assert!(p.ops.iter().any(|op| matches!(op, Op::Integer(2))));
    let duration = &p.bindings[1];
    assert_eq!(duration.initial, 4. / 128.);
    let base = duration.control.as_ref().unwrap();
    assert_eq!(base.base_default(), Some(50. / 128.));
    assert!(base.resolve(|_| 0.).is_none());
    let (sync, default, visible) = base.resolve(|_| 1.).unwrap();
    assert!(visible);
    assert_eq!(sync.label, "Division");
    assert_eq!(sync.range(), (1. / 128., 16. / 128.));
    assert_eq!(sync.display(default), "1/4");
    let (off, default, visible) = base.resolve(|_| 2.).unwrap();
    assert!(!visible);
    assert_eq!(off.label, "Time");
    assert_eq!(off.display(default), "50 ms");
}

#[test]
fn enum_has_exactly_one_byte_of_choices() {
    let labels = (0..256)
        .map(|i| format!("A{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let p = compile(&format!("enum E {{ {labels} }}; param E e default E.A255;")).unwrap();
    assert_eq!(p.bindings[0].integer, Some(255));
    assert_eq!(
        p.bindings[0].control.as_ref().unwrap().storage(),
        Ok(Storage::U8)
    );
    assert!(compile(&format!("enum E {{ {labels}, X }};")).is_err());
}

#[test]
fn invalid_declarations_fail_even_in_inactive_modes() {
    for source in [
        "enum E {};",
        "enum E {A,A};",
        "enum E {A}; enum E {B};",
        "enum i16 {A};",
        "param Bad x;",
        "param i8 x range -129, 10;",
        "param u8 x range 0, 256;",
        "param i16 x range -32769, 0;",
        "param u16 x range -1, 1;",
        "param f32 x log;",
        "param f32 x range 1, 2;",
        "param i8 x default 1.5;",
        "uparam x range -1, 99;",
        "nparam x range 0, 101;",
        "nparam x range 2, 1;",
        "nparam x default 1.5;",
        "uparam x label \" \";",
        "uparam x default 1 default 2;",
        "param E x default F.A;",
        "param E x default E.none;",
        "param E x default 1;",
        "param E x range 0, 1;",
        "param E x format \"{raw}\";",
        "out x; x = E.none;",
        "uparam x { when unknown == E.A {} };",
        "uparam x { when mode == E.A {} when mode == E.A {} };",
        "uparam x { when mode == F.A {} };",
        "uparam x { when mode == E.A {} when other == E.B {} };",
        "uparam x { when mode == E.B { range 1, 10 } };",
        "nparam x range -5, 5 { when mode == E.B { range -6, 5 } };",
        "param i8 x { when mode == E.B { default 7 default 8 } };",
    ] {
        let prefix = "enum E {A, B}; enum F {A}; param E mode; param E other;";
        let code = if source.starts_with("enum") {
            source.to_owned()
        } else {
            format!("{prefix} {source}")
        };
        assert!(compile(&code).is_err(), "{source}");
    }
}
