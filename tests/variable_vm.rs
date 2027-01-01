//! SPEC.md §122 – Variabla heltalsloopar i DSP
//! SPEC.md §6 – DSP-språk, §18.7 – Verifiering
use synthen::{
    random::Random,
    vm::{self, Frame, Graph, Voice},
};

fn check(source: &str, run: impl Fn(&mut Voice)) {
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    check_graph(graph, run);
}

fn check_graph(graph: Graph, run: impl Fn(&mut Voice)) {
    // Freeze the code version before submitting this graph to the JIT.
    let patch = vm::with_native_buffer(|| {
        let patch = graph.compile(48000).unwrap();
        run(&mut patch.voice_with_seed(1));
        patch
    });
    #[cfg(all(windows, target_arch = "x86_64"))]
    assert!(vm::native_ready().unwrap() > 0);
    vm::with_native_buffer(|| run(&mut patch.voice_with_seed(1)));
}

#[test]
fn shared_program_uses_each_instances_limit_and_persistent_state() {
    let mut graph = Graph::default();
    let source = "param u8 count; out v; for i in 0..count { v += float(i + 1); }";
    let a = graph.add(source).unwrap();
    let b = graph.add(source).unwrap();
    check_graph(graph, |voice| {
        for (x, y, left, right) in [(2., 4., 3., 10.), (0., 1., 3., 11.), (3., 0., 9., 11.)] {
            voice.set_input(a, "count", x).unwrap();
            voice.set_input(b, "count", y).unwrap();
            voice.process(&mut Frame::default());
            assert_eq!(voice.output(a, "v"), Some(left));
            assert_eq!(voice.output(b, "v"), Some(right));
        }
    });
}

#[test]
fn live_controls_change_direction_and_can_skip_the_body() {
    check(
        "param i8 a; param i8 b; param i8 step; audioout l,r;
         for i in a..b step step { l += float(i); r += 1; }",
        |voice| {
            for (a, b, step, expected) in [
                (-2., 6., 3., [3., 3.]),
                (7., -1., -2., [16., 4.]),
                (7., -1., 2., [0., 0.]),
                (-1., 7., -2., [0., 0.]),
                (7., 7., -1., [0., 0.]),
                (0., 9., 0., [0., 0.]),
            ] {
                for (name, value) in [("a", a), ("b", b), ("step", step)] {
                    voice.set_input(0, name, value).unwrap();
                }
                assert_eq!(voice.process(&mut Frame::default()).audio, expected);
            }
        },
    );
}

#[test]
fn range_expressions_consume_one_draw_each_in_order_even_for_empty_ranges() {
    check(
        "audioout l,r;
         for i in int(random()*8)..int(random()*8) step int(random()*4) {
             l = 2*l + float(i);
         }
         r = random();",
        |voice| {
            let mut rng = Random::new(1);
            for _ in 0..64 {
                let mut i = (rng.sample() * 8.) as i32;
                let stop = (rng.sample() * 8.) as i32;
                let step = (rng.sample() * 4.) as i32;
                let mut sum = 0.;
                while (step > 0 && i < stop) || (step < 0 && i > stop) {
                    sum = 2. * sum + i as f32;
                    i += step;
                }
                assert_eq!(
                    voice.process(&mut Frame::default()).audio,
                    [sum, rng.sample()]
                );
            }
        },
    );
}

#[test]
fn inner_exit_preserves_outer_counter_and_saved_operands() {
    check(
        "audioout l,r; int start; int stop; int step;
         start = 1; stop = 5; step = 1;
         for i in start..stop step step {
             start = 9; stop = 0; step = 0;
             r += float(i);
         }
         for k in 1..5 {
             if k > 0 {
                 for j in 1..k { l += float(j); }
                 l += float(k);
             }
         }",
        |voice| assert_eq!(voice.process(&mut Frame::default()).audio, [20., 10.]),
    );
}

#[test]
fn full_width_counters_exit_before_wrapping_either_way() {
    check(
        "audioout l,r; int step; step = 3;
         for i in 2147483643..2147483647 step step { l += float(2147483647 - i); }
         for j in -2147483644..(-2147483647-1) step -step { r += float(j + 2147483647 + 1); }",
        |voice| assert_eq!(voice.process(&mut Frame::default()).audio, [5., 5.]),
    );
}

#[test]
fn minimum_stride_preserves_every_observed_integer() {
    check(
        "audioout l,r; int step; step = -2147483647 - 1;
         for i in 2147483647..(-2147483647-1) step (-2147483647-1) {
             l = 2*l + float(i == 2147483647) + 3*float(i == -1);
         }
         for j in 2147483647..(-2147483647-1) step step {
             r = 2*r + float(j == 2147483647) + 3*float(j == -1);
         }",
        |voice| assert_eq!(voice.process(&mut Frame::default()).audio, [5., 5.]),
    );
}

#[test]
fn dynamic_cap_applies_per_entry_and_counts_towards_the_work_budget() {
    check(
        "audioout l,r; for i in 0..64 { for j in 0..i { l+=1; } }",
        |voice| assert_eq!(voice.process(&mut Frame::default()).audio, [2016., 0.]),
    );
    check(
        "param u8 count range 0, 3; int limit; audioout l,r; limit = 5000;
         for i in 0..count {
             for j in 0..limit { l += 1; }
             r += 1;
         }",
        |voice| {
            voice.set_input(0, "count", 3.).unwrap();
            assert_eq!(voice.process(&mut Frame::default()).audio, [12288., 3.]);
        },
    );
    let mut graph = Graph::default();
    graph
        .add(
            "int n; audioout l,r;
         for i in 0..n { for j in 0..n { l += 1; } }",
        )
        .unwrap();
    assert!(graph.compile(48000).is_err());
}
