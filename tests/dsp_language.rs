use synthen::dsp::{Binary, Kind, Op, Type, compile};

// SPEC.md §32 – Visningsnamn för DSP-portar
#[test]
fn display_names_are_optional_and_leave_dsp_identifiers_intact() {
    let names = ["raw_In", "driveMod", "out_Y"];
    let plain =
        compile("in raw_In; in driveMod = 0.25; out out_Y; out_Y = raw_In + driveMod;").unwrap();
    let labeled = compile(
        r#"in raw_In "In L"; in driveMod "Driver" = 0.25; out out_Y "Ut höger";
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

// SPEC.md §115 – Floatfas i hela DSP-språket
#[test]
fn old_phase_names_require_an_explicit_definition() {
    for name in [
        "phaseadd",
        "phasefloat",
        "phasesin",
        "phasesaw",
        "phasesquare",
        "phasetri",
        "afract",
    ] {
        let (args, params) = if name == "phaseadd" {
            ("0,1", "x,y")
        } else {
            ("0", "x")
        };
        let call = format!("out v; v={name}({args});");
        let err = compile(&call).unwrap_err().to_string();
        assert!(
            err.contains("unknown function") && err.contains(name),
            "{err}"
        );
        compile(&format!("fn {name}({params}) {{ return x; }} {call}")).unwrap();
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

// SPEC.md §122 – Variabla heltalsloopar i DSP
#[test]
fn range_types_scope_and_zero_step_are_checked_before_playback() {
    synthen::dsp::compile_pre_sample(
        "global int x; fn pre_sample() { for BPM in 0..3 { x += BPM; } }",
    )
    .unwrap();
    assert!(
        synthen::dsp::compile_project(
            "global int x; fn f(i) { for i in 0..3 { x += int(i); } return 0; }",
            "out y; y = f(5);",
        )
        .is_err()
    );
    for source in [
        "for i in 0.0..5 {}",
        "for i in 0..5.0 {}",
        "for i in 0..5 step 1.5 {}",
        "for i in 0..5 step 0 {}",
        "for i in 0..5 step (2 - 2) {}",
        "for i in 0..5 step int(floor(0.5)) {}",
        "for i in 0..5 step int(ceil(-0.4)) {}",
        "for i in -2147483647..1 {}",
        "for i in i..5 {}",
        "for i in 0..i {}",
        "for i in 0..5 step i {}",
        "int n; for i in 0..n { i += 1; }",
        "int n; for i in 1..n step -1 {} n = i;",
    ] {
        assert!(compile(source).is_err(), "accepted {source}");
    }
}

// SPEC.md §122 – Variabla heltalsloopar i DSP
#[test]
fn static_trip_counts_and_dynamic_bounds_include_enclosing_counters() {
    for (source, expected) in [
        ("for i in 1..4 {}", vec![3]),
        ("for i in 5..0 step -2 {}", vec![3]),
        ("for i in 0..5 step -2 {}", vec![0]),
        ("for i in 0..int(floor(5000.0)) {}", vec![5000]),
        ("int n; for i in 0..n {}", vec![4096]),
        ("param u8 n range 1,8 default 4; for i in 0..n {}", vec![8]),
        ("for i in 0..64 { for j in 0..i {} }", vec![64, 63]),
    ] {
        let p = compile(source).unwrap();
        let bounds: Vec<_> = p
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Loop(_, count) => Some(*count),
                _ => None,
            })
            .collect();
        assert_eq!(bounds, expected, "{source}");
    }
}
