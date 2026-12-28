use synthen::dsp::{Binary, Kind, Op, Type, compile};

// SPEC.md §32 – Visningsnamn för DSP-portar
#[test]
fn display_names_are_optional_and_leave_dsp_identifiers_intact() {
    let names = ["raw_In", "driveMod", "out_Y"];
    let plain =
        compile("in raw_In; modin driveMod = 0.25; out out_Y; out_Y = raw_In + driveMod;").unwrap();
    let labeled = compile(
        r#"in raw_In "In L"; modin driveMod "Driver" = 0.25; out out_Y "Ut höger";
           out_Y = raw_In + driveMod;"#,
    )
    .unwrap();
    for (i, label) in ["In L", "Driver", "Ut höger"].into_iter().enumerate() {
        assert_eq!(plain.bindings[i].display_name(), names[i]);
        assert_eq!(labeled.bindings[i].name, names[i]);
        assert_eq!(labeled.bindings[i].display_name(), label);
    }
    assert_eq!(labeled.into_node_identity(), plain.into_node_identity());
    for invalid in [
        r#"in a "Alias"; out y; y = Alias;"#,
        r#"audioin l "Left", r;"#,
        r#"audioout l, r "Right";"#,
    ] {
        assert!(compile(invalid).is_err(), "{invalid}");
    }
}

// SPEC.md §30 – Explicit typ för lokala DSP-variabler
#[test]
fn state_is_an_identifier_but_never_a_declaration_prefix() {
    for source in [
        "state z;",
        "state float z;",
        "state int n;",
        "state float a[2];",
        "state int a[2] = 4;",
        "float state; state z;",
    ] {
        assert!(compile(source).is_err(), "{source}");
    }
    for source in ["int state; state += 1;", "float state[2]; state[1] = 4;"] {
        let p = compile(source).unwrap();
        assert_eq!(p.bindings[0].name, "state");
        assert_eq!(p.bindings[0].kind, Kind::Local);
    }
}

// SPEC.md §6 – Heltalsfas
#[test]
fn phase_functions_require_integer_phase_and_cast_only_delta() {
    let program = compile("int p; p=phaseadd(p,1);").unwrap();
    let (index, delta) = program
        .ops
        .iter()
        .enumerate()
        .find_map(|(i, op)| match op {
            Op::Binary(Binary::PhaseAdd, _, d) => Some((i, d.0)),
            _ => None,
        })
        .unwrap();
    assert_eq!(program.types[index], Some(Type::Int));
    assert_eq!(program.types[delta], Some(Type::Float));
    assert!(compile("int p; p=phaseadd(0.0,1);").is_err());
    for name in [
        "phasefloat",
        "phasesin",
        "phasesaw",
        "phasesquare",
        "phasetri",
    ] {
        assert!(compile(&format!("out x; x={name}(0.0);")).is_err());
        let p = compile(&format!("out x; x={name}(phaseadd(0,0.5));")).unwrap();
        let i = p
            .ops
            .iter()
            .position(|op| matches!(op, Op::Unary(..)))
            .unwrap();
        assert_eq!(p.types[i], Some(Type::Float));
    }
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner
#[test]
fn integer_state_and_literals_preserve_all_bits() {
    let p = compile("int n = 16777217; n = 2147483647 - n;").unwrap();
    assert_eq!(p.bindings[0].integer, Some(16_777_217));
    assert!(p.ops.contains(&Op::Integer(i32::MAX)));
    assert!(p.types.iter().flatten().all(|ty| *ty == Type::Int));
    for magnitude in ["2147483648", "02147483648"] {
        let p = compile(&format!("int n = -{magnitude}; n = -{magnitude};")).unwrap();
        assert_eq!(p.bindings[0].integer, Some(i32::MIN));
        assert!(p.ops.contains(&Op::Integer(i32::MIN)));
    }
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner
#[test]
fn expression_types_distinguish_integer_and_mixed_arithmetic() {
    for (expr, expected) in [
        ("-7 / 2", Type::Int),
        ("7 / 2.0", Type::Float),
        ("2e2 + 1", Type::Float),
        ("min(2, abs(-3))", Type::Int),
        ("max(2, 0.5)", Type::Float),
        ("sin(1)", Type::Float),
        ("int(-2.5)", Type::Int),
        ("float(3)", Type::Float),
        ("2.0 > 1", Type::Int),
        ("1.0 && !0", Type::Int),
    ] {
        let p = compile(&format!("out y; if {expr} {{ y = 1; }}")).unwrap();
        let condition = p
            .ops
            .iter()
            .find_map(|op| match op {
                Op::If(value) => Some(*value),
                _ => None,
            })
            .unwrap();
        assert_eq!(p.types[condition.0], Some(expected), "{expr}");
    }
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner
#[test]
fn typed_arrays_keep_distinct_storage() {
    let p = compile(
        "float buf[4] = .25; int scratch[2] = 3; int pos;
         buf[pos] = float(scratch[1]); scratch[0] = int(buf[pos]);",
    )
    .unwrap();
    let buf = &p.bindings[0];
    assert_eq!(
        (buf.kind, buf.length, buf.initial),
        (Kind::Local, Some(4), 0.25)
    );
    let scratch = &p.bindings[1];
    assert_eq!(
        (scratch.kind, scratch.length, scratch.integer),
        (Kind::Local, Some(2), Some(3))
    );
    assert!(p.ops.iter().any(|op| matches!(op, Op::SetIndex(..))));
    assert!(p.ops.iter().any(|op| matches!(op, Op::Index(..))));
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner
#[test]
fn fixed_loops_keep_one_body_even_for_large_bounds() {
    for bound in [0, 4, 100000] {
        let p = compile(&format!("int sum; for i in 0..{bound} {{ sum += i; }}")).unwrap();
        let counter = p
            .ops
            .iter()
            .find_map(|op| match op {
                Op::Loop(slot, count) if *count == bound => Some(&p.bindings[slot.0]),
                _ => None,
            })
            .unwrap();
        assert_eq!((counter.kind, counter.ty()), (Kind::Counter, Type::Int));
        assert_eq!(
            p.ops
                .iter()
                .filter(|op| matches!(op, Op::Binary(Binary::Add, ..)))
                .count(),
            1
        );
        assert!(p.ops.contains(&Op::EndLoop));
    }
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner
#[test]
fn pure_functions_call_earlier_definitions_with_float_arguments_and_results() {
    let p = compile(
        "fn one() { return 1; }
         fn scale(x, y) { return x * y + one() * sin(PI); }
         out value; value = scale(3, 0.5);",
    )
    .unwrap();
    for f in &p.functions {
        assert_eq!(f.types[f.result.0], Some(Type::Float));
    }
    let scale = &p.functions[1];
    assert_eq!(scale.parameters, ["x", "y"]);
    assert!(scale.ops.contains(&Op::Call(0, vec![])));
    let args = p
        .ops
        .iter()
        .find_map(|op| match op {
            Op::Call(1, args) => Some(args),
            _ => None,
        })
        .unwrap();
    assert_eq!(args.len(), 2);
    for arg in args {
        assert_eq!(p.types[arg.0], Some(Type::Float));
    }
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner
#[test]
fn rejects_invalid_types_indices_loops_and_function_scopes() {
    for source in [
        "int n; n = 1.5;",
        "int n; n += .5;",
        "int n; n = 2147483648;",
        "int n; n = -2147483649;",
        "int n; n = float(1);",
        "in x[4];",
        "out x[4];",
        "float a[0];",
        "int a[1.5];",
        "float a[2]; a[1.0] = 1;",
        "float a[2]; a[2] = 1;",
        "float a[2]; out y; y = a[-1];",
        "for i in 1..4 {}",
        "int n; for i in 0..n {}",
        "for i in 0..4 { i = 0; }",
        "int n; for i in 0..4 {} n = i;",
        "fn f(x, x) { return x; }",
        "fn f(x) { return f(x); }",
        "fn f(x) { return g(x); } fn g(x) { return x; }",
        "float n; fn f(x) { return x + n; }",
        "in n; fn f() { return n; }",
        "fn f(x) { return x; } out y; y = f();",
        "fn f() { return 1; } int n; n = f();",
    ] {
        assert!(compile(source).is_err(), "accepted {source}");
    }
}
