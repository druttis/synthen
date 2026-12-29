use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

const THROUGH: &str = "audioin a,b; audioout l,r; l=a; r=b;";
const SEED: u64 = 0x9821_2014_8910_ace0;

fn graph(nodes: &[&str], wires: &[(usize, &str, usize, &str)]) -> Graph {
    let mut graph = Graph::default();
    for source in nodes {
        graph.add(source).unwrap();
    }
    for &(from, output, to, input) in wires {
        graph.connect(from, output, to, input).unwrap();
    }
    graph
}

// SPEC.md §10 – Voice och Global, §7 – Grafkopplingar i stackspelaren
#[test]
fn global_prefix_runs_through_silence_and_fans_out_to_reused_voices() {
    use synthen::live::{Event, Pool};

    let make = || {
        let mut g = graph(
            &[
                "in a; in b; gtin g,t; audioout l,r; if g { for i in 0..2 { l+=a; } r=b; }",
                "in x; out twice; twice=2*x;",
                "in previous; out count; count=previous; for i in 0..2 { count+=0.5; }",
            ],
            &[
                (2, "count", 2, "previous"),
                (2, "count", 1, "x"),
                (2, "count", 0, "a"),
                (2, "count", 0, "b"),
                (1, "twice", 0, "b"),
            ],
        );
        g.set_global(2, true).unwrap();
        g.set_global(1, true).unwrap();
        g
    };
    for patch in [
        Patch::compile_graph(make(), 48000).unwrap(),
        Patch::compile_fixed_graph(make(), 48000, &[]).unwrap(),
    ] {
        assert!(patch.has_globals());
        let mut pool = Pool::from_stack(&patch, 2).unwrap();
        let on = |key| Event::On {
            key,
            note: 49,
            velocity: 128,
        };
        assert_eq!(pool.sample(), [0., 0.]);
        assert_eq!(pool.active(), 0);
        pool.event(on(1));
        assert_eq!(pool.sample(), [4., 6.]);
        pool.event(on(2));
        assert_eq!(pool.sample(), [12., 18.]);
        pool.event(Event::Off { key: 1 });
        assert_eq!(pool.sample(), [8., 12.]);
        pool.event(Event::Off { key: 2 });
        assert_eq!(pool.sample(), [0., 0.]);
        assert_eq!(pool.sample(), [0., 0.]);
        pool.event(on(3));
        assert_eq!(pool.sample(), [14., 21.]);
        let mut other = Pool::from_stack(&patch, 2).unwrap();
        other.event(on(4));
        assert_eq!(other.sample(), [2., 3.]);
    }
}

// SPEC.md §10 – Voice och Global, §6 – DSP-språk
#[test]
fn global_draw_precedes_local_draws_even_on_an_independent_node() {
    use synthen::{
        live::{Event, Pool},
        random::Random,
    };
    let mut g = graph(
        &[
            "audioout l,r; l=random();",
            "in x; audioout l,r; r=x;",
            "out y; y=random();",
        ],
        &[(2, "y", 1, "x")],
    );
    g.set_global(2, true).unwrap();
    let patch = Patch::compile_fixed_graph(g, 48000, &[]).unwrap();
    let mut rng = Random::new(SEED);
    let mut pool = Pool::from_stack_with_seed(&patch, 2, SEED).unwrap();
    let mut alone = patch.voice_with_seed(SEED);
    let global = rng.sample();
    assert_eq!(pool.sample(), [0.; 2]);
    for key in [1, 2] {
        pool.event(Event::On {
            key,
            note: 49,
            velocity: 128,
        });
    }
    let shared = rng.sample();
    assert_eq!(alone.process(&mut Frame::default()), [shared, global]);
    assert_eq!(
        pool.sample(),
        [rng.sample() + rng.sample(), shared + shared]
    );
}

// SPEC.md §10 – Kompilering och verifiering
#[test]
fn fixed_global_without_live_outputs_needs_no_prefix() {
    let mut g = graph(
        &["out c; c=0.25;", "in x; audioout l,r; l=x; r=x;"],
        &[(0, "c", 1, "x")],
    );
    g.set_global(0, true).unwrap();
    let patch = Patch::compile_fixed_graph(g, 48000, &[]).unwrap();
    assert!(!patch.has_globals());
    assert_eq!(patch.voice().process(&mut Frame::default()), [0.25; 2]);
}

// SPEC.md §5 – Oscillator och kompakt ADSR, §7 – Storleksoptimering av Win32-exporten
#[test]
fn fixed_adsr_rounds_stage_lengths_to_the_nearest_sample() {
    let source = include_str!("../src/designer/model/adsr.dsp");
    let mut g = graph(
        &[source, "in x; audioout l,r; l=x; r=x;"],
        &[(0, "value", 1, "x")],
    );
    g.select_active(0, true).unwrap();
    let patch = Patch::compile_fixed_graph(
        g,
        1024,
        &[
            (0, "attack", 1.5 / 1024.),
            (0, "decay", 2.25 / 1024.),
            (0, "sustain", 0.5),
            (0, "release", 0.25 / 1024.),
        ],
    )
    .unwrap();
    let mut voice = patch.voice();
    for (i, level) in [0.5, 1., 0.75, 0.5, 0.].into_iter().enumerate() {
        let mut frame = Frame {
            gate: i < 4,
            trigger: i == 0 || i == 4,
            velocity: 1.,
            ..Default::default()
        };
        assert_eq!(voice.process(&mut frame), [level; 2]);
        assert_eq!(voice.active(), i < 4);
    }
}

// SPEC.md §7 – ADSR och röstlivslängd i stackspelaren
#[test]
fn selected_active_outputs_reset_and_keep_the_final_sample() {
    for mask in 0..4 {
        let build = || {
            let mut g = graph(
                &[
                    "gtin g,t; aout a; audioout l,r; if t { a=-1; } l=a+2;",
                    "gtin g,t; aout a; audioout l,r; a=1; if !g { a=0; } r=a+3;",
                ],
                &[],
            );
            for i in 0..2 {
                g.select_active(i, mask & (1 << i) != 0).unwrap();
            }
            g
        };
        let patch = Patch::compile_graph(build(), 48000).unwrap();
        let mut player = patch.voice();
        let mut reference = build().compile(48000).unwrap().voice();
        for (gate, trigger) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut frame = Frame {
                gate,
                trigger,
                ..Default::default()
            };
            let mut other = frame;
            let expected = reference.process(&mut other);
            assert_eq!(player.process(&mut frame), expected.audio);
            assert_eq!(player.active(), expected.active);
            assert_eq!(
                player.active(),
                if mask == 0 {
                    gate
                } else {
                    (mask & 1 != 0 && trigger) || (mask & 2 != 0 && gate)
                }
            );
        }
    }
}

// SPEC.md §7 – ADSR och röstlivslängd i stackspelaren, §6 – DSP-språk
#[test]
fn integer_state_and_conversions_keep_signed_precision() {
    compare(
        &[
            "int n=2147483647; audioin a,b; audioout l,r;
        n+=1; l=float(n+2147483647); r=float(n/int(a));",
            "int n=16777217; audioout l,r; l=n-16777216; r=int(l*1e30)-2147483647;",
        ],
        48000,
    );
}

// SPEC.md §7 – ADSR och röstlivslängd i stackspelaren, §5 – Oscillator och kompakt ADSR
#[test]
fn factory_adsr_releases_during_attack_decay_and_sustain() {
    let source = include_str!("../src/designer/model/adsr.dsp");
    for rate in [44100, 48000] {
        let patch = Patch::compile_node(source, rate).unwrap();
        let mut voice = patch.voice();
        let mut reference = graph(&[source], &[]).compile(rate).unwrap().voice();
        for held in [31, 800, 6000] {
            let release = rate / 4;
            for i in 0..held + release {
                let mut frame = Frame {
                    velocity: 0.625,
                    gate: i < held,
                    trigger: i == 0 || i == held,
                    ..Default::default()
                };
                let mut other = frame;
                let expected = reference.process(&mut other);
                voice.process(&mut frame);
                assert_eq!(voice.output("value"), reference.output(0, "value"));
                assert_eq!(voice.active(), expected.active);
                assert_eq!(voice.active(), i + 1 < held + release);
            }
        }
    }
}

// SPEC.md §7 – ADSR och röstlivslängd i stackspelaren, §3 – Voice management
#[test]
fn stack_pool_reuses_state_and_mixes_the_final_sample() {
    use synthen::{cell::Cell, live::Pool};
    let patch = Patch::compile(
        &["gtin g,t; aout active; float n;
        audioout l,r; n+=1; l=n; r=t; active=g;"],
        48000,
    )
    .unwrap();
    let mut pool = Pool::from_stack(&patch, 1).unwrap();
    for start in [1., 3.] {
        pool.row(Cell::note(58, 128).unwrap());
        assert_eq!(pool.sample(), [start, 1.]);
        pool.row(Cell::OFF);
        assert_eq!(pool.sample(), [start + 1., 1.]);
        assert_eq!(pool.active(), 0);
        assert_eq!(pool.sample(), [0.; 2]);
    }
}

// SPEC.md §5 – Visuell patchning, §7 – Grafkopplingar i stackspelaren
#[test]
fn signal_inputs_are_read_only_and_unwired_inputs_are_slot_free_zeroes() {
    let source = "in x; audioout l,r; l=x;";
    for connected in [false, true] {
        let build = || {
            if connected {
                graph(&[source, "out y; y=3;"], &[(1, "y", 0, "x")])
            } else {
                graph(&[source], &[])
            }
        };
        let mut vm = build().compile(48000).unwrap().voice();
        let mut patch = Patch::compile_graph(build(), 48000).unwrap();
        if !connected {
            assert_eq!(patch.slots(), 0);
        }
        assert!(patch.set_default(0, "x", 9.).is_err());
        let mut player = patch.voice();
        assert!(vm.set_input(0, "x", 9.).is_err());
        assert!(player.set_input("x", 9.).is_err());
        let expected = [if connected { 3. } else { 0. }, 0.];
        assert_eq!(vm.process(&mut Frame::default()).audio, expected);
        assert_eq!(player.process(&mut Frame::default()), expected);
    }
}

// SPEC.md §7 – Grafkopplingar i stackspelaren
#[test]
fn fan_in_uses_reference_order_and_fan_out_runs_the_source_only_once() {
    let build = || {
        let mut g = graph(
            &[
                "in x; audioout l,r; l=x;",
                "in x; audioout l,r; r=x;",
                "out y; y=1e20;",
                "out y; y=-1e20;",
                "out y; y=y+1;",
            ],
            &[
                (4, "y", 0, "x"),
                (4, "y", 1, "x"),
                (2, "y", 0, "x"),
                (3, "y", 0, "x"),
            ],
        );
        // More cables than stack slots, with zero contributions after the sum.
        for _ in 0..10 {
            let source = g.add("out y; y=0;").unwrap();
            g.connect(source, "y", 0, "x").unwrap();
        }
        g
    };
    let mut reference = build().compile(48000).unwrap().voice();
    let patch = Patch::compile_graph(build(), 48000).unwrap();
    let mut player = patch.voice();
    for sample in 1..=16 {
        let expected = reference.process(&mut Frame::default()).audio;
        assert_eq!(expected, [sample as f32; 2]);
        assert_eq!(player.process(&mut Frame::default()), expected);
        assert_eq!(player.node_output(4, "y"), Some(sample as f32));
    }
}

// SPEC.md §7 – Grafkopplingar i stackspelaren
#[test]
fn feedback_inputs_are_captured_before_the_nodes_first_write() {
    let build = || {
        graph(
            &[
                "in x; out y; audioout l,r; y=y+1; l=x;",
                "in x; out y; audioout l,r; y=x+1; r=y;",
                "in x; out y; y=x*0.5;",
            ],
            &[(0, "y", 0, "x"), (2, "y", 1, "x"), (1, "y", 2, "x")],
        )
    };
    let mut reference = build().compile(44100).unwrap().voice();
    let patch = Patch::compile_graph(build(), 44100).unwrap();
    let mut player = patch.voice();
    for sample in 0..64 {
        let expected = reference.process(&mut Frame::default()).audio;
        assert_eq!(expected[0], sample as f32);
        if sample == 0 {
            assert_eq!(expected[1], 1.);
        }
        assert_eq!(player.process(&mut Frame::default()), expected);
        for node in 0..3 {
            assert_eq!(player.node_output(node, "y"), reference.output(node, "y"));
        }
    }
    assert_eq!(patch.voice().process(&mut Frame::default()), [0., 1.]);
}

// SPEC.md §7 – Grafkopplingar i stackspelaren, Slump och OSC i stackspelaren
#[test]
fn reordered_nodes_keep_original_ports_and_share_random_and_trigger() {
    let build = || {
        graph(
            &[
                "in x; param gain=0.25; gtin g,t; out y; audioout l,r;
             if t { y=random(); } l=x*gain; r=y;",
                "param x=1; param gain=0.5; gtin g,t; out y;
             if t { y=x*gain+random(); }",
            ],
            &[(1, "y", 0, "x")],
        )
    };
    let mut reference = build().compile(48000).unwrap().voice_with_seed(SEED);
    let patch = Patch::compile_graph(build(), 48000).unwrap();
    let mut player = patch.voice_with_seed(SEED);
    let mut other = patch.voice_with_seed(SEED);
    for (node, name) in [(0, "x"), (1, "y"), (0, "missing"), (usize::MAX, "x")] {
        assert!(player.set_node_input(node, name, 5.).is_err());
    }
    for (node, name) in [(0, "x"), (1, "gain"), (1, "missing"), (usize::MAX, "y")] {
        assert_eq!(player.node_output(node, name), None);
    }
    for sample in 0..128 {
        let x = sample as f32 / 64.;
        for (node, name, value) in [(0, "gain", x), (1, "x", 1. + x), (1, "gain", 2. - x)] {
            player.set_node_input(node, name, value).unwrap();
            reference.set_input(node, name, value).unwrap();
        }
        let mut frame = Frame {
            gate: sample % 8 < 4,
            trigger: sample % 4 == 0,
            ..Frame::default()
        };
        let mut input = frame;
        let expected = reference.process(&mut input).audio;
        assert_eq!(player.process(&mut frame), expected, "sample {sample}");
        assert!(!frame.trigger);
        for node in 0..2 {
            assert_eq!(player.node_output(node, "y"), reference.output(node, "y"));
        }
    }
    let mut original = build().compile(48000).unwrap().voice_with_seed(SEED);
    let mut frame = Frame {
        trigger: true,
        ..Frame::default()
    };
    let mut input = frame;
    assert_eq!(
        other.process(&mut frame),
        original.process(&mut input).audio
    );
}

// SPEC.md §7 – Grafkopplingar i stackspelaren, Första stackspelaren
#[test]
fn graph_defaults_initialize_each_new_voice_without_overriding_connections() {
    let g = graph(
        &[
            "in x; in y; param gain; audioout l,r; l=x*gain; r=y*gain;",
            "param x; out a; out b; a=x; b=-x;",
        ],
        &[(1, "b", 0, "x"), (1, "a", 0, "y")],
    );
    let mut patch = Patch::compile_graph(g, 44100).unwrap();
    patch.set_default(1, "x", 0.75).unwrap();
    patch.set_default(0, "gain", 0.5).unwrap();
    for (node, name) in [(0, "x"), (0, "y"), (1, "unknown"), (2, "x")] {
        assert!(patch.set_default(node, name, 5.).is_err());
    }
    let mut first = patch.voice();
    first.set_node_input(0, "gain", 1.).unwrap();
    assert_eq!(first.process(&mut Frame::default()), [-0.75, 0.75]);
    assert_eq!(
        patch.voice().process(&mut Frame::default()),
        [-0.375, 0.375]
    );
}

// SPEC.md §7 – Grafkopplingar i stackspelaren, Första stackspelaren
#[test]
fn whole_graph_rejects_empty_and_over_budget_programs() {
    assert!(Patch::compile_graph(Graph::default(), 48000).is_err());
    assert!(Patch::compile_graph(graph(&[THROUGH], &[]), 0).is_err());
    for source in [
        "float buf[2147483647];",
        "for i in 0..65536 { for j in 0..65536 {} }",
    ] {
        let g = graph(&[THROUGH, source], &[]);
        assert!(Patch::compile_graph(g, 44100).is_err());
    }
    // SPEC.md §37.6 – Register och temporär lagring
    let deep = "audioin a,b; audioout l,r; l=a-(a-(a-(a-(a-(a-(a-(a-b)))))));";
    let p = Patch::compile_graph(graph(&[THROUGH, deep], &[]), 44100).unwrap();
    assert_eq!(p.stack_depth(), 9);
    assert_eq!(
        p.voice().process(&mut Frame {
            audio: [1., 0.25],
            ..Frame::default()
        }),
        [1.25, 0.25]
    );
    let node = "out y; y=y+1;";
    let patch = Patch::compile_graph(graph(&[node; 256], &[]), 44100).unwrap();
    assert_eq!(patch.slots(), 256);
    let mut player = patch.voice();
    player.process(&mut Frame::default());
    assert_eq!(player.node_output(255, "y"), Some(1.));
    assert!(Patch::compile_graph(graph(&[node; 257], &[]), 44100).is_err());
}

fn compare(sources: &[&str], rate: u32) {
    let mut graph = Graph::default();
    for source in sources {
        graph.add(source).unwrap();
    }
    let mut reference = graph.compile(rate).unwrap().voice_with_seed(SEED);
    let patch = Patch::compile(sources, rate).unwrap();
    let mut player = patch.voice_with_seed(SEED);
    for i in 0..256 {
        let mut frame = Frame {
            gate: i % 64 < 40,
            trigger: matches!(i % 64, 0 | 40),
            note: 49 + (i / 64) as u8,
            velocity: (i % 128 + 1) as f32 / 128.,
            audio: [(i as f32 - 128.) / 64., (27. - i as f32) / 128.],
        };
        let mut input = frame;
        let expected = reference.process(&mut input);
        assert_eq!(player.process(&mut frame), expected.audio, "sample {i}");
        assert_eq!(player.active(), expected.active, "active at sample {i}");
        assert!(!frame.trigger);
        assert_eq!(frame.gate, input.gate);
    }
}

// SPEC.md §7 – Första stackspelaren, §4 – OUT och sektionsrouting
#[test]
fn stereo_through_and_additive_outputs_preserve_channels_and_level() {
    let patch = Patch::compile(&[THROUGH], 48000).unwrap();
    assert!(patch.bytes().len() <= 7);
    assert_eq!(patch.stack_depth(), 1);
    compare(&[THROUGH], 48000);
    compare(
        &[
            THROUGH,
            "audioin a,b; audioout l,r; l=b; r=l;",
            "audioin a,b; audioout l,r; l=9; r=l+a; l=b-a;",
            "audioout l,r; l=l+0.12345678;",
        ],
        44100,
    );
}

// SPEC.md §7 – Första stackspelaren, §4 – OUT och sektionsrouting
#[test]
fn multiple_stereo_pairs_accumulate_in_reference_order() {
    compare(
        &["audioout l0,r0; audioout l1,r1; audioout l2,r2;
           r2=-1; l2=1; r1=1e20; l1=-1e20; r0=-1e20; l0=1e20;"],
        48000,
    );
}

// SPEC.md §7 – Första stackspelaren, §4 – OUT och sektionsrouting
#[test]
fn copying_left_to_right_replaces_earlier_writes_even_when_read_back() {
    for source in [
        "audioin a,b; audioout l,r; r=b; l=a; r=l;",
        "audioin a,b; audioout l,r; r=b; l=a+r; r=l;",
    ] {
        compare(&[source], 48000);
    }
}

// SPEC.md §7 – Första stackspelaren, §6 – DSP-språk
#[test]
fn parameter_defaults_builtins_and_voice_events_match_reference() {
    let source = "
        nin n; vin v; gtin g,t; param ratio=1.12345; param gain=-0.42;
        audioin a,b; audioout l,r; float phase=0.25;
        phase = fract(phase + ratio * exp2((n - 58) / 12) * DT);
        l = sin(phase * TAU) * gain * v + g - t;
        r = max(-0.2, min(abs(b) + floor(a), fract(a))) + PI / SR;";
    for rate in [44100, 48000] {
        compare(&[source, "gtin g,t; audioout l,r; l=t; r=g+t;"], rate);
    }
}

// SPEC.md §7 – Första stackspelaren, §6 – DSP-språk
#[test]
fn constant_integers_use_integer_arithmetic_before_float_conversion() {
    compare(
        &["audioout l,r; l=-7/3 + 0.125 + 1/0; r=(16777217 - 16777216) + abs(-5)/2;"],
        48000,
    );
}

// SPEC.md §7 – Första stackspelaren
#[test]
fn node_instances_and_voices_have_independent_initialized_memory() {
    let source = "float x=0.5; audioout l,r; x=x+1; l=x; r=l;";
    let patch = Patch::compile(&[source, source], 44100).unwrap();
    let mut first = patch.voice();
    assert_eq!(first.process(&mut Frame::default()), [3.; 2]);
    assert_eq!(first.process(&mut Frame::default()), [5.; 2]);
    assert_eq!(patch.voice().process(&mut Frame::default()), [3.; 2]);
    assert_eq!(first.process(&mut Frame::default()), [7.; 2]);
}

// SPEC.md §7 – Första stackspelaren
#[test]
fn all_slot_operand_bytes_are_valid_but_a_257th_slot_is_rejected() {
    let source = "float x; audioout l,r; x=x+1; l=x; r=l;";
    let patch = Patch::compile(&[source; 256], 48000).unwrap();
    assert_eq!(patch.slots(), 256);
    let mut player = patch.voice();
    assert_eq!(player.process(&mut Frame::default()), [256.; 2]);
    assert_eq!(player.process(&mut Frame::default()), [512.; 2]);
    assert!(Patch::compile(&[source; 257], 48000).is_err());
}

// SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
#[test]
fn logical_stack_depth_can_exceed_eight_simultaneous_values() {
    let source = |depth| {
        let expression = (1..depth).fold("b".to_string(), |rhs, _| format!("a-({rhs})"));
        format!("audioin a,b; audioout l,r; l={expression}; r=b;")
    };
    for depth in [7, 8, 9, 23] {
        let src = source(depth);
        let patch = Patch::compile(&[&src], 48000).unwrap();
        assert_eq!(patch.stack_depth(), depth);
        compare(&[&src], 48000);
    }
}

// SPEC.md §7 – Första stackspelaren
#[test]
fn empty_patch_or_invalid_rate_is_rejected() {
    assert!(Patch::compile(&[], 48000).is_err());
    assert!(Patch::compile(&[THROUGH], 0).is_err());
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn oversized_arrays_and_nested_iterations_reject_the_whole_patch() {
    for source in [
        "float buf[2147483647];",
        "for i in 0..65536 { for j in 0..65536 {} }",
    ] {
        synthen::dsp::compile(source).unwrap();
        assert!(
            Patch::compile(&[THROUGH, source], 48000).is_err(),
            "{source}"
        );
    }
    let node = "float buf[2500000];";
    for nodes in [&[node][..], &[node, node]] {
        assert_eq!(
            Patch::compile(nodes, 48000).is_ok(),
            graph(nodes, &[]).estimate().is_ok()
        );
    }
}

// SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
#[test]
fn pending_array_index_counts_towards_peak_stack_depth() {
    let source = |depth| {
        let rhs = (1..depth).fold("b".to_string(), |rhs, _| format!("a-({rhs})"));
        format!("audioin a,b; audioout l,r; float buf[2]; buf[int(b)]={rhs}; l=buf[0];")
    };
    for depth in [6, 7, 8, 21] {
        let src = source(depth);
        let patch = Patch::compile(&[&src], 48000).unwrap();
        assert_eq!(patch.stack_depth(), depth + 1);
        compare(&[&src], 48000);
    }
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn array_ids_are_independent_of_scalar_slots_and_storage_is_per_node_and_voice() {
    let node = "float x; float buf[2]=0.5; audioout l,r;
                x+=1; buf[1]+=x; l=buf[0]; r=buf[1];";
    let patch = Patch::compile(&[node; 256], 48000).unwrap();
    assert_eq!(patch.array_elements(), 512);
    let mut first = patch.voice();
    assert_eq!(first.process(&mut Frame::default()), [128., 384.]);
    assert_eq!(first.process(&mut Frame::default()), [128., 896.]);
    assert_eq!(patch.voice().process(&mut Frame::default()), [128., 384.]);
    let array = "float buf[1]; audioout l,r; l=buf[0];";
    assert!(Patch::compile(&[array; 257], 48000).is_err());
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn connected_nodes_share_samples_but_keep_distinct_buffers() {
    let node = "in x; out y; float buf[2]; y=buf[1];
                for i in 0..1 { buf[i+1]=buf[i]; } buf[0]=x;";
    let source = "audioin a,b; out y; y=a;";
    let sink = "in x; audioout l,r; l=x;";
    let nodes = [sink, node, node, source];
    let wires = [(3, "y", 2, "x"), (2, "y", 1, "x"), (1, "y", 0, "x")];
    let patch = Patch::compile_graph(graph(&nodes, &wires), 48000).unwrap();
    let mut voice = patch.voice();
    for i in 1..16 {
        let mut frame = Frame {
            audio: [i as f32, 0.],
            ..Frame::default()
        };
        assert_eq!(voice.process(&mut frame), [(i - 4).max(0) as f32, 0.]);
    }
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn dynamic_indices_preserve_integer_precision_and_ignore_out_of_range_writes() {
    compare(
        &["audioin a,b; audioout l,r; int buf[2]=16777217; int ix;
           ix=int(a*3); buf[ix]+=1;
           l=(buf[ix]+3)/2; r=buf[0]-16777216+buf[1]-16777216;"],
        48000,
    );
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn compound_index_consumes_random_once_before_rhs_inside_nested_loops() {
    compare(
        &["audioout l,r; float buf[4]=0.25;
           for skip in 0..0 { buf[0]=random(); }
           for i in 0..2 {
               for j in 0..2 {
                   if i==j { buf[int(random()*4)]+=random(); }
                   l+=buf[i*2+j];
               }
           }
           r=random();"],
        48000,
    );
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn loop_code_size_is_bounded_by_body_not_trip_count() {
    let source = |n| format!("audioout l,r; for i in 0..{n} {{ l+=i; }}");
    let short = Patch::compile(&[&source(2)], 48000).unwrap();
    let long = Patch::compile(&[&source(1024)], 48000).unwrap();
    assert_eq!(short.bytes().len(), long.bytes().len());
    assert_eq!(long.voice().process(&mut Frame::default()), [523776., 0.]);
    let body = "l+=a;".repeat(11000);
    let huge = format!("audioin a,b; audioout l,r; for i in 0..2 {{ {body} }}");
    synthen::dsp::compile(&huge).unwrap();
    assert!(Patch::compile(&[&huge], 48000).is_err());
}

// SPEC.md §7 – Slump och OSC i stackspelaren
#[test]
fn random_calls_follow_expression_order_even_when_the_output_is_overwritten() {
    let source = "audioout l,r; l=random(); l=random()-random(); r=random();";
    compare(&[source], 44100);
    let patch = Patch::compile(&[source], 44100).unwrap();
    assert_eq!(patch.random_streams(), 1);
    let single = Patch::compile(&["audioout l,r; l=random();"], 44100).unwrap();
    for seed in [0, SEED, u64::MAX] {
        let mut player = patch.voice_with_seed(seed);
        let mut one = single.voice_with_seed(seed);
        let mut next = || one.process(&mut Frame::default())[0];
        for _ in 0..32 {
            let _discarded = next();
            let expected = [next() - next(), next()];
            assert_eq!(player.process(&mut Frame::default()), expected);
        }
    }
}

// SPEC.md §7 – Slump och OSC i stackspelaren
#[test]
fn skipped_branches_do_not_advance_the_stream_and_retrigger_does_not_reset_it() {
    let source = "gtin g,t; audioout l,r;
                  if g { if t { l=random(); r=l; } }";
    compare(&[source], 48000);
    let patch = Patch::compile(&[source], 48000).unwrap();
    let mut player = patch.voice_with_seed(SEED);
    let mut continuous = patch.voice_with_seed(SEED);
    let mut sequence = Vec::new();
    for i in 0..64 {
        let mut frame = Frame {
            gate: i % 4 < 2,
            trigger: i % 2 == 0,
            ..Frame::default()
        };
        if frame.gate && frame.trigger {
            let mut input = frame;
            let expected = continuous.process(&mut input);
            sequence.push(expected);
            assert_eq!(player.process(&mut frame), expected);
        } else {
            assert_eq!(player.process(&mut frame), [0.; 2]);
        }
    }
    assert!(sequence.iter().any(|sample| *sample != sequence[0]));
}

// SPEC.md §7 – Slump och OSC i stackspelaren, §6 – DSP-språk
#[test]
fn players_share_draws_between_nodes_and_use_the_full_seed() {
    let sources = [
        "audioout l,r; l=random();",
        "audioout l,r; l=0;",
        "audioout l,r; r=random();",
    ];
    compare(&sources, 44100);
    let patch = Patch::compile(&sources, 44100).unwrap();
    assert_eq!(patch.random_streams(), 1);
    let render = |seed: Option<u64>| {
        let mut voice = seed.map_or_else(|| patch.voice(), |s| patch.voice_with_seed(s));
        std::array::from_fn::<_, 32, _>(|_| voice.process(&mut Frame::default()))
    };
    let samples = render(Some(SEED));
    assert_eq!(samples, render(Some(SEED)));
    assert_ne!(samples, render(Some(SEED ^ (1 << 63))));
    assert_ne!(render(None), render(None));
    assert!(samples.iter().any(|[l, r]| l != r));
    assert!(samples.iter().flatten().all(|v| (-1.0..=1.0).contains(v)));

    // A second draw in the first node shifts the next node by one.
    let mut extra = sources;
    extra[0] = "audioout l,r; l=random()+random();";
    let changed = Patch::compile(&extra, 44100).unwrap();
    let mut voice = changed.voice_with_seed(SEED);
    assert_eq!(voice.process(&mut Frame::default())[1], samples[1][0]);

    let mut graph = Graph::default();
    for source in sources {
        graph.add(source).unwrap();
    }
    let reference = graph.compile(44100).unwrap();
    let mut a = reference.voice();
    let mut b = reference.voice();
    assert!(
        (0..32)
            .any(|_| a.process(&mut Frame::default()).audio
                != b.process(&mut Frame::default()).audio)
    );
}

// SPEC.md §7 – Slump och OSC i stackspelaren
#[test]
fn one_random_stream_supports_more_than_256_nodes() {
    let source = "audioout l,r; l=random();";
    let mut sources = vec![THROUGH];
    sources.extend([source; 256]);
    let patch = Patch::compile(&sources, 44100).unwrap();
    assert_eq!(patch.random_streams(), 1);
    assert_eq!(patch.slots(), 0);
    compare(&sources, 44100);
    sources.push(source);
    compare(&sources, 44100);
}

fn modulated_svf(source: &str) -> Graph {
    let mut g = modulated_factory(source, "fm", "rm");
    let driver = g.add("param sample; out x; x=sample;").unwrap();
    g.connect(driver, "x", 0, "signal").unwrap();
    g
}

fn modulated_factory(source: &str, first: &str, second: &str) -> Graph {
    graph(
        &[
            source,
            "audioin a,b; param depth_x; param depth_y; out x; out y; x=a*depth_x; y=b*depth_y;",
        ],
        &[(1, "x", 0, first), (1, "y", 0, second)],
    )
}

// SPEC.md §5 – Oscillator och kompakt ADSR, §6 – DSP-språk
#[test]
fn oscillator_quarters_pwm_noise_and_hold_follow_the_base_clock() {
    let src = include_str!("../src/designer/model/osc.dsp");
    let render = |wave: f32, mode: f32, pwm: f32| {
        let g = graph(
            &[src, "audioin l,r; out x; x=l*0.5;"],
            &[(1, "x", 0, "pwm")],
        )
        .with_bpm(120);
        let mut v = g.compile(16).unwrap().voice_with_seed(1);
        for (port, val) in [
            ("wave", wave),
            ("mode", mode),
            ("hz", 4.),
            ("semitones", 12.),
        ] {
            v.set_input(0, port, val).unwrap();
        }
        std::array::from_fn::<_, 8, _>(|i| {
            let mut f = Frame {
                gate: true,
                trigger: i == 0,
                note: 45,
                audio: [pwm, 0.],
                ..Default::default()
            };
            v.process(&mut f);
            v.output(0, "value").unwrap()
        })
    };
    for mode in [1., 2.] {
        assert_eq!(render(2., mode, 0.), [1., -1., -1., 1., 1., -1., -1., 1.]);
        assert_eq!(render(3., mode, 0.), [0., 1., 0., -1., 0., 1., 0., -1.]);
        assert_eq!(render(4., mode, 0.5), [1., 1., -1., 1., 1., 1., -1., 1.]);
        assert_eq!(render(4., mode, -2.), [-1.; 8]);
        assert_eq!(render(4., mode, 2.), [1.; 8]);
    }
    let noise = render(5., 1., 0.);
    assert!(noise.windows(2).all(|pair| pair[0] != pair[1]));
    let [a, b, c, ..] = noise;
    assert_eq!(render(6., 1., 0.), [a, a, a, b, b, b, b, c]);
}

// SPEC.md §7 – Slump och OSC i stackspelaren, §5 – Oscillator och kompakt ADSR
#[test]
fn factory_oscillator_matches_seeded_vm_across_live_edits_and_retrigger() {
    let source = include_str!("../src/designer/model/osc.dsp");
    let build = || modulated_factory(source, "phasemod", "ratiomod");
    for (rate, seed) in [(44100, 0), (48000, SEED)] {
        let id = 0;
        let mut reference = build().compile(rate).unwrap().voice_with_seed(seed);
        let patch = Patch::compile_graph(build(), rate).unwrap();
        assert_eq!(patch.random_streams(), 1);
        let mut player = patch.voice_with_seed(seed);
        for i in 0..1024 {
            for (name, value) in [
                ("wave", ((i / 35) % 7) as f32),
                ("mode", ((i / 83) % 3) as f32),
                ("hz", 342.75),
                ("width", 0.375),
                ("start", 0.25),
                ("ratio", [0., 0.5, 1., 15.875][(i / 41) % 4] / 16.),
                ("level", [1., 0.7, 0.1][(i / 79) % 3]),
                ("semitones", [-24., 0., 7., 24.][(i / 83) % 4]),
                ("cents", [-100., -1., 0., 100.][(i / 57) % 4]),
                ("depth_x", [-0.5, 0., 0.25][(i / 73) % 3]),
                ("depth_y", [0., -1., 0.75][(i / 55) % 3]),
                ("offset", [0., 0.3, 1.][(i / 64) % 3]),
            ] {
                let node = if name.starts_with("depth_") { 1 } else { id };
                reference.set_input(node, name, value).unwrap();
                player.set_node_input(node, name, value).unwrap();
            }
            let mut frame = Frame {
                audio: [(i as f32 * 0.17).sin(), (i as f32 * 0.1).cos()],
                note: [1, 58, 70, 120][(i / 128) % 4],
                gate: i % 64 < 48,
                trigger: matches!(i % 64, 0 | 30 | 48),
                ..Frame::default()
            };
            let mut input = frame;
            reference.process(&mut input);
            player.process(&mut frame);
            assert_eq!(
                player.output("value").unwrap(),
                reference.output(id, "value").unwrap(),
                "rate {rate}, sample {i}"
            );
        }
    }
}

// SPEC.md §7 – Villkor och SVF i stackspelaren
#[test]
fn nested_branches_only_update_selected_state_and_clear_audio_each_sample() {
    compare(
        &[
            THROUGH,
            "audioin a,b; gtin g,t; audioout l,r; float x=1; float y=-1;
             if g {
                 if t { x=a; } else { x=x+1; }
                 l=x;
                 if a { r=l+b; }
             } else {
                 if !t { y=y-1; r=y; }
             }",
            "audioin a,b; audioout l,r;
             if a<0 { l=b; }
             if b>0 { r=l+a; } else { l=l+0.125; r=l; }",
        ],
        48000,
    );
}

// SPEC.md §7 – Villkor och SVF i stackspelaren, §6 – DSP-språk
#[test]
fn comparisons_and_logic_produce_zero_or_one_for_both_conditions_and_values() {
    for expr in [
        "a < 0",
        "a <= 0",
        "a > 0",
        "a >= 0",
        "a == 0",
        "a != 0",
        "!a",
        "a && b",
        "a || b",
        "a || !b",
        "!(a >= 0 && b) || a == 0",
    ] {
        compare(
            &[&format!(
                "audioin a,b; audioout l,r; l=float({expr});
                 if {expr} {{ r=-1; }} else {{ r=2; }}"
            )],
            44100,
        );
    }
    let dynamic = "audioin a,b; audioout l,r; l=((a<0)+16777216)-16777216;";
    synthen::dsp::compile(dynamic).unwrap();
    compare(&[dynamic], 44100);
}

// SPEC.md §7 – Villkor och SVF i stackspelaren
#[test]
fn node_ports_are_named_per_voice_and_outputs_hold_the_last_write() {
    let source = "param x=0.25; param gain=2; out held; audioout l,r;
                  if x { held=x*gain; l=held; } r=held;";
    let patch = Patch::compile_node(source, 48000).unwrap();
    let mut voice = patch.voice();
    let mut other = patch.voice();
    for name in ["held", "l", "unknown"] {
        assert!(voice.set_input(name, 0.).is_err());
    }
    for name in ["x", "gain", "r", "unknown"] {
        assert_eq!(voice.output(name), None);
    }
    voice.set_input("gain", -0.5).unwrap();
    voice.set_input("x", 1.5).unwrap();
    assert_eq!(voice.process(&mut Frame::default()), [-0.75; 2]);
    voice.set_input("x", 0.).unwrap();
    assert_eq!(voice.process(&mut Frame::default()), [0., -0.75]);
    assert_eq!(other.process(&mut Frame::default()), [0.5; 2]);
    assert_eq!(other.output("held"), Some(0.5));
    assert_eq!(voice.output("held"), Some(-0.75));
}

// SPEC.md §7 – Villkor och SVF i stackspelaren, §5 – Oscillator och kompakt ADSR
#[test]
fn factory_svf_preserves_integrators_across_live_mode_cutoff_and_q_changes() {
    let source = include_str!("../src/designer/model/svf.dsp");
    let build = || modulated_svf(source);
    for rate in [32000, 48000] {
        let id = 0;
        let mut reference = build().compile(rate).unwrap().voice();
        let patch = Patch::compile_graph(build(), rate).unwrap();
        let mut player = patch.voice();
        for i in 0..1024 {
            let mode = ((i / 17) % 4) as f32;
            let sample = (i as f32 * 0.13).sin();
            reference.set_input(2, "sample", sample).unwrap();
            player.set_node_input(2, "sample", sample).unwrap();
            for (name, value) in [
                ("mode", mode),
                ("cutoff", [20., 1250., 20000., 4400.][(i / 97) % 4]),
                ("q", [0., 12. / 128., 36. / 128., 127. / 128.][(i / 67) % 4]),
                ("depth_x", [0., -0.5, 0.5][(i / 83) % 3]),
                ("depth_y", [-0.125, 0., 0.25][(i / 71) % 3]),
            ] {
                let node = if name.starts_with("depth_") { 1 } else { id };
                reference.set_input(node, name, value).unwrap();
                player.set_node_input(node, name, value).unwrap();
            }
            let frame = Frame {
                audio: [(i as f32 * 0.03).sin(), (i as f32 * 0.05).cos()],
                ..Frame::default()
            };
            let mut input = frame;
            reference.process(&mut input);
            let mut input = frame;
            player.process(&mut input);
            let expected = reference.output(id, "value").unwrap();
            assert!(expected.is_finite());
            assert_eq!(
                player.output("value"),
                Some(expected),
                "rate {rate}, mode {mode}, sample {i}"
            );
        }
    }
}

// SPEC.md §5 – Oscillator och kompakt ADSR, §37.5 – Fabriksnoder, editor och äldre patchar
#[test]
fn factory_ratio_changes_the_phase_step_but_phase_modulation_only_changes_readout() {
    let build = || {
        modulated_factory(
            include_str!("../src/designer/model/osc.dsp"),
            "phasemod",
            "ratiomod",
        )
    };
    let patch = Patch::compile_graph(build(), 44000).unwrap();
    let mut vm = build().compile(44000).unwrap().voice();
    let mut stack = patch.voice();
    for (name, value) in [("wave", 1.), ("depth_x", -0.5), ("depth_y", 0.5)] {
        let node = usize::from(name.starts_with("depth_"));
        vm.set_input(node, name, value).unwrap();
        stack.set_node_input(node, name, value).unwrap();
    }
    // At A-4 the default ratio advances by 0.01 periods per sample.
    for (audio, phase) in [
        ([0., 0.], 0.01),
        ([0.5, 2.], 0.78),
        ([0., -2.], 0.035),
        ([0., 0.], 0.045),
    ] {
        let frame = Frame {
            note: 58,
            gate: true,
            audio,
            ..Default::default()
        };
        let mut input = frame;
        vm.process(&mut input);
        let mut input = frame;
        stack.process(&mut input);
        let actual = vm.output(0, "value").unwrap();
        assert_eq!(stack.output("value"), Some(actual));
        assert!((actual - (phase * 2. - 1.)).abs() < 1e-6);
    }
}

// SPEC.md §5 – Oscillator och kompakt ADSR, §37.5 – Fabriksnoder, editor och äldre patchar
#[test]
fn factory_svf_modulation_matches_equivalent_cutoff_and_resonance() {
    let source = include_str!("../src/designer/model/svf.dsp");
    let build = || modulated_svf(source);
    let patch = Patch::compile_graph(build(), 48000).unwrap();
    let fixed = Patch::compile_graph(
        graph(
            &[source, "audioin a,b; out x; x=a;"],
            &[(1, "x", 0, "signal")],
        ),
        48000,
    )
    .unwrap();
    let reference = build().compile(48000).unwrap();
    for (audio, hz, steps) in [
        ([0.5, 0.375], 4800., 36.),
        ([-0.5, -0.375], 1200., 0.),
        ([-f32::MAX, -f32::MAX], 20., 0.),
    ] {
        let mut vm = reference.voice();
        let mut stack = patch.voice();
        let mut direct = fixed.voice();
        direct.set_input("cutoff", hz).unwrap();
        direct.set_input("q", steps / 128.).unwrap();
        for name in ["depth_x", "depth_y"] {
            vm.set_input(1, name, 0.5).unwrap();
            stack.set_node_input(1, name, 0.5).unwrap();
        }
        for i in 0..64 {
            let impulse = if i == 0 { 1. } else { 0. };
            vm.set_input(2, "sample", impulse).unwrap();
            stack.set_node_input(2, "sample", impulse).unwrap();
            let mut frame = Frame {
                audio,
                ..Frame::default()
            };
            vm.process(&mut frame);
            stack.process(&mut frame);
            direct.process(&mut Frame {
                audio: [impulse, 0.],
                ..Frame::default()
            });
            assert_eq!(stack.output("value"), vm.output(0, "value"));
            assert_eq!(stack.output("value"), direct.output("value"));
        }
    }
}

// SPEC.md §7 – Villkor och SVF i stackspelaren, Första stackspelaren
#[test]
fn relative_branch_distance_is_limited_to_an_unsigned_word() {
    // Audio input + STORE takes three bytes. Each LOAD, input, ADD, STORE takes six.
    let source = |sign: &str, count| {
        let body = "x=x+a;".repeat(count);
        format!("audioin a,b; audioout l,r; float x; if b {{ x={sign}a; {body} }} l=x;")
    };
    let short = Patch::compile(&[&source("", 50)], 44100).unwrap();
    assert!(short.bytes().windows(2).any(|w| w == 303u16.to_le_bytes()));
    let patch = Patch::compile(&[&source("", 10922)], 44100).unwrap();
    let mut voice = patch.voice();
    let mut frame = Frame {
        audio: [1., 1.],
        ..Frame::default()
    };
    assert_eq!(voice.process(&mut frame), [10923., 0.]);
    frame.audio = [2., 0.];
    assert_eq!(voice.process(&mut frame), [10923., 0.]);
    assert!(Patch::compile(&[&source("-", 10922)], 44100).is_err());
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn stack_pool_checks_total_storage_and_work_before_creating_voices() {
    use synthen::live::Pool;
    for source in ["float buf[300000];", "for i in 0..80000 {}"] {
        let patch = Patch::compile_node(source, 48000).unwrap();
        assert!(Pool::from_stack(&patch, 1).is_some());
        assert!(Pool::from_stack(&patch, 16).is_none());
    }
}

// SPEC.md §70.1 – Stämning och migrering
#[test]
fn sync_tunes_the_beat_independently_of_note_and_ratio() {
    let src = include_str!("../src/designer/model/osc.dsp");
    for (semi, cents, hz) in [
        (-12., 0., 1.),
        (0., 0., 2.),
        (12., 0., 4.),
        (35., 100., 16.),
        (0., 50., 2. * 2f32.powf(0.5 / 12.)),
    ] {
        let mut voice = graph(&[src], &[])
            .with_bpm(120)
            .compile(64)
            .unwrap()
            .voice();
        for (key, value) in [
            ("mode", 2.),
            ("wave", 1.),
            ("ratio", 0.),
            ("semitones", semi),
            ("cents", cents),
        ] {
            voice.set_input(0, key, value).unwrap();
        }
        let mut frame = Frame {
            gate: true,
            trigger: true,
            note: 83,
            ..Default::default()
        };
        voice.process(&mut frame);
        assert!((voice.output(0, "value").unwrap() - (2. * hz / 64. - 1.)).abs() < 1e-6);
    }
}
