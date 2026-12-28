use synthen::{
    dsp::{self, Op, STANDARD_LIBRARY, compile_project, validate_project},
    stack::Patch,
    vm::{Frame, Graph},
};

// SPEC.md §36.2 – Kompatibilitet och öppna frågor
#[test]
fn retired_global_signal_declarations_are_rejected() {
    for source in ["globalin tick;", "globalout tick; tick=1;"] {
        assert!(dsp::compile(source).is_err());
    }
}

// SPEC.md §36.4 – Automatisk pre_sample i projektkod
#[test]
fn pre_sample_is_a_separate_entry_point_with_project_side_effects() {
    assert_eq!(dsp::compile_pre_sample("global float g;").unwrap(), None);
    for body in [
        "send=next();",
        "send=next(); return send;",
        "return next();",
    ] {
        let project = format!(
            "global int n; accum float send;
             fn next() {{ n+=1; return n; }}
             fn pre_sample() {{ {body} }}"
        );
        validate_project(&project).unwrap();
        let hook = dsp::compile_pre_sample(&project).unwrap().unwrap();
        let writes: Vec<_> = hook
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Write(slot, _) => hook.bindings[slot.0].project_offset(),
                _ => None,
            })
            .collect();
        assert_eq!(
            writes,
            if body.starts_with("send") {
                vec![0, 1]
            } else {
                vec![0]
            }
        );
        let node = "audioout l,r; l=1;";
        assert_eq!(
            compile_project(&project, node).unwrap(),
            dsp::compile(node).unwrap()
        );
    }
}

// SPEC.md §36.4 – Automatisk pre_sample i projektkod
#[test]
fn pre_sample_is_reserved_and_validated_without_nodes() {
    for source in [
        "fn pre_sample(x) { return x; }",
        "fn pre_sample() {} fn pre_sample() {}",
        "fn pre_sample() { missing=1; }",
        "fn pre_sample() { pre_sample(); }",
        "fn pre_sample() {} fn bad() { return pre_sample(); }",
    ] {
        assert!(validate_project(source).is_err(), "{source}");
    }
    let project = "fn pre_sample() {}";
    validate_project(project).unwrap();
    for node in [
        "pre_sample();",
        "out y; y=pre_sample();",
        "fn pre_sample() { return 1; }",
    ] {
        assert!(compile_project(project, node).is_err(), "{node}");
    }
}

// SPEC.md §17.1 – Projektkod, §17.5 – Ersättning
#[test]
fn rejects_bad_project_declarations_recursion_and_wrong_arity() {
    for source in [
        "global float x; global int x;",
        "global int x; const float x=1;",
        "fn f(){return 1;} fn f(x){return x;}",
        "fn sin(){return 1;}",
        "fn random(x){return x;}",
        "fn f(){return f();}",
        "fn sin(x){return sin(x);}",
        "fn f(){return g();} fn g(){return 1;}",
        "fn f(x){return x;} fn g(){return f();}",
        "out x; x=1;",
        "const float x=1; fn f(){x=2; return x;}",
        "fn f(x){x=1;return x;}",
    ] {
        assert!(validate_project(source).is_err(), "{source}");
    }
    assert!(compile_project("fn f(x){return x;}", "out a; a=f();").is_err());
    assert!(compile_project("const int c=4;", "c=1;").is_err());
}

// SPEC.md §17.2 – Projektminne, §17.7 – Gemensam optimering
#[test]
fn enforces_word_budget_and_prunes_unused_symbols_without_shifting_addresses() {
    let source = "global float buf[1023]; global int seed=-4; const float k=3; fn a(){return k;}";
    validate_project(source).unwrap();
    assert!(validate_project(&format!("{source} global int overflow;")).is_err());
    assert!(validate_project("global int a[0];").is_err());
    assert!(validate_project("global float a[4]=1;").is_err());
    assert!(compile_project(source, "out y; y=buf[1023];").is_err());
    let ir = compile_project(source, "out y; y=seed;").unwrap();
    assert_eq!(ir.bindings[0].name, "y");
    let used: Vec<_> = ir
        .bindings
        .iter()
        .filter_map(|b| b.project_offset())
        .collect();
    assert_eq!(used, [1023]);
    assert!(ir.functions.is_empty());
    let node = "out y; y=random();";
    assert_eq!(
        compile_project(source, node).unwrap(),
        dsp::compile(node).unwrap()
    );
}

// SPEC.md §17.4 – Standard Library, §17.5 – Ersättning
#[test]
fn standard_library_can_be_copied_and_uses_primitive_operations() {
    validate_project(STANDARD_LIBRARY).unwrap();
    let node = "out y; y=sin(fract(random())) + exp2(floor(abs(-1.25)));";
    let p = compile_project(STANDARD_LIBRARY, node).unwrap();
    assert_eq!(p, dsp::compile(node).unwrap());
    compile_project(STANDARD_LIBRARY, "int i; i=abs(-3);").unwrap();
    let mut a = Graph::default();
    let mut b = Graph::default();
    a.add(node).unwrap();
    b.add_project(STANDARD_LIBRARY, node).unwrap();
    let a = a.compile(48000).unwrap();
    let b = b.compile(48000).unwrap();
    let mut a = a.voice_with_seed(777);
    let mut b = b.voice_with_seed(777);
    for _ in 0..12 {
        a.process(&mut Frame::default());
        b.process(&mut Frame::default());
        assert_eq!(a.output(0, "y"), b.output(0, "y"));
    }
}

fn compare(project: &str, node: &str, frames: &[[f32; 2]]) {
    let mut g = Graph::default();
    g.add_project(project, node).unwrap();
    let p = g.compile(48000).unwrap();
    let mut g = Graph::default();
    g.add_project(project, node).unwrap();
    let s = Patch::compile_graph(g, 48000).unwrap();
    let mut vm = p.voice_with_seed(1);
    let mut stack = s.voice_with_seed(1);
    for &expected in frames {
        assert_eq!(vm.process(&mut Frame::default()).audio, expected, "vm");
        assert_eq!(stack.process(&mut Frame::default()), expected, "stack");
    }
}

// SPEC.md §17.3 – Sidoeffekter, §17.5 – Ersättning
#[test]
fn local_then_project_then_library_primitive() {
    let library = "global int seed=2;
        fn random(){seed+=1;return seed;}
        fn fract(x){return x+1;}
        fn sin(x){return x+2;}";
    let node = "audioout l,r; l=random(); r=sin(fract(4));";
    let p = compile_project(library, node).unwrap();
    assert!(!p.ops.contains(&Op::Random));
    compare(library, node, &[[3., 7.], [4., 7.]]);
    compare(
        "fn abs(x){ return x-1; } fn floor(x){ return x+2; }
             fn exp2(x){return x*4;}",
        "audioout l,r; l=abs(-1); r=exp2(floor(1));",
        &[[-2., 12.]],
    );
    compare(
        library,
        &format!("fn random(){{return 0.25;}} fn sin(x){{return x-3;}} {node}"),
        &[[0.25, 2.]],
    );
}

// SPEC.md §17.3 – Sidoeffekter
#[test]
fn snapshot_reads_across_nested_calls_and_evaluate_unused_arguments() {
    compare(
        "global int n=1;
             fn next(){n+=1; return n;}
             fn f(a,b,c){return a+a+c;}",
        "audioout l,r; l=f(n,next(),next()); next(); r=n;",
        &[[5., 4.], [14., 7.]],
    );
    compare(
        "global int high=16777217;
             fn tick(){high+=1; return 0;}",
        "audioout l,r; l=float(high-16777216)+tick(); r=float(high-16777216);",
        &[[1., 2.], [2., 3.]],
    );
}

// SPEC.md §17.2 – Projektminne, §17.3 – Sidoeffekter
#[test]
fn project_array_and_const_are_visible_inside_and_outside_functions() {
    compare(
        "const int idx=1; const float k=0.25;
             global float y[2];
             fn push(x){ y[idx]+=x*k; return y[idx]; }",
        "audioout l,r; l=y[1]+push(2); r=y[1];",
        &[[0.5, 0.5], [1.5, 1.]],
    );
}
