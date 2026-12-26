use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

pub fn graph(source: &str) -> Graph {
    let mut g = Graph::default();
    let input = g.add("audioin a,b; out x; out y; x=a; y=b;").unwrap();
    let fx = g.add(source).unwrap();
    let output = g.add("in x; in y; audioout a,b; a=x; b=y;").unwrap();
    for (name, port, result) in [("x", "l", "left"), ("y", "r", "right")] {
        g.connect(input, name, fx, port).unwrap();
        g.connect(fx, result, output, name).unwrap();
    }
    g
}

pub fn check(
    source: &str,
    rate: u32,
    settings: &[(&str, f32)],
    cases: impl IntoIterator<Item = ([f32; 2], [f32; 2])>,
    tolerance: f32,
    ceiling: Option<f32>,
) {
    let mut vm = graph(source).compile(rate).unwrap().voice();
    let live = Patch::compile_graph(graph(source), rate).unwrap();
    let mut editable = live.voice();
    let mut controls = vec![];
    for &(name, value) in settings {
        vm.set_input(1, name, value).unwrap();
        editable.set_node_input(1, name, value).unwrap();
        controls.push((1, name, value));
    }
    let frozen = Patch::compile_fixed_graph(graph(source), rate, &controls).unwrap();
    let mut fixed = frozen.voice();
    for (i, (audio, expected)) in cases.into_iter().enumerate() {
        let frame = Frame {
            audio,
            ..Default::default()
        };
        for (engine, actual) in [
            ("VM", vm.process(&mut { frame }).audio),
            ("live", editable.process(&mut { frame })),
            ("fixed", fixed.process(&mut { frame })),
        ] {
            for (a, e) in actual.into_iter().zip(expected) {
                assert!(
                    (a - e).abs() <= tolerance,
                    "{engine} sample {i} {settings:?} input {audio:?}: {actual:?} expected {expected:?}"
                );
                if let Some(limit) = ceiling {
                    assert!(a.abs() <= limit, "{engine} sample {i} exceeds ceiling");
                }
            }
        }
    }
}
