use synthen::vm::{Frame, Graph};

// SPEC.md §10 – Voice och Global, §3 – Liveförhandslyssning
#[test]
fn global_counter_survives_silence_retrigger_and_slot_reuse() {
    use synthen::live::{Event, Pool};
    let mut g = Graph::default();
    let sink = g
        .add("in x; gtin gate,t; audioout l,r; l=x*gate; r=t*gate;")
        .unwrap();
    let scale = g.add("in x; param gain=1; out y; y=x*gain;").unwrap();
    let clock = g.add("in old; out ticks; ticks=old+1;").unwrap();
    g.set_global(clock, true).unwrap();
    g.set_global(scale, true).unwrap();
    g.connect(clock, "ticks", clock, "old").unwrap();
    g.connect(clock, "ticks", scale, "x").unwrap();
    g.connect(scale, "y", sink, "x").unwrap();
    let patch = g.compile_with_capacity(48000, 3).unwrap();
    let mut pool = Pool::new(&patch, 3).unwrap();
    let mut other = Pool::new(&patch, 3).unwrap();
    let on = |key| Event::On {
        key,
        note: 49,
        velocity: 128,
    };
    assert_eq!(pool.sample(), [0.; 2]);
    for (key, sum) in [(1, 2.), (2, 6.), (3, 12.)] {
        pool.event(on(key));
        assert_eq!(pool.sample(), [sum, 1.]);
    }
    pool.event(Event::Off { key: 1 });
    pool.set_port(scale, 1, 0.5);
    assert_eq!(pool.sample(), [5., 0.]);
    pool.set_input(scale, "gain", 1.).unwrap();
    assert_eq!(pool.sample(), [12., 0.]);
    pool.event(on(4));
    assert_eq!(pool.sample(), [21., 1.]);
    other.event(on(1));
    assert_eq!(other.sample(), [1., 1.]);
}

// SPEC.md §10 – Voice och Global
#[test]
fn scope_validation_rejects_both_invalid_wires_and_invalid_scope_changes() {
    for source in [
        "nin n;",
        "vin v;",
        "gtin g,t;",
        "aout active;",
        "audioin l,r;",
        "audioout l,r;",
    ] {
        let mut g = Graph::default();
        let id = g.add(source).unwrap();
        assert!(g.set_global(id, true).unwrap_err().contains("#1"));
    }
    let mut g = Graph::default();
    let a = g.add("out y; y=1;").unwrap();
    let b = g.add("in x; out y; y=x;").unwrap();
    g.set_global(b, true).unwrap();
    assert!(g.connect(a, "y", b, "x").is_err());
    g.set_global(b, false).unwrap();
    g.connect(a, "y", b, "x").unwrap();
    assert!(g.set_global(b, true).is_err());
    g.set_global(a, true).unwrap();
    g.set_global(b, true).unwrap();
    assert!(g.set_global(a, false).is_err());
    let mut v = g.compile(48000).unwrap().voice();
    v.process(&mut Frame::default());
    assert_eq!(v.output(b, "y"), Some(1.));
}

// SPEC.md §37.4 – Signalingångar med konstant standardvärde, §8 – Verifieringsfall för första prototypen
#[test]
fn modulation_depth_is_independent_of_the_signal_and_per_voice() {
    let source = r#"
        nparam base "Base" [0,1] = 0.5;
        in fm "Frequency modulation"; nparam depth "Depth" [-1,1] = 0.5;
        audioout l,r;
        l = base + fm*depth; r = fm*depth;
    "#;
    let mut g = Graph::default();
    let effect = g.add(source).unwrap();
    let mut unconnected = g.compile(48000).unwrap().voice();
    unconnected.set_input(effect, "depth", -0.5).unwrap();
    assert_eq!(unconnected.process(&mut Frame::default()).audio, [0.5, 0.]);

    let mut g = Graph::default();
    let effect = g.add(source).unwrap();
    let source = g.add("out a; out b; a=0.75; b=-0.25;").unwrap();
    g.connect(source, "a", effect, "fm").unwrap();
    g.connect(source, "b", effect, "fm").unwrap();
    let patch = g.compile(48000).unwrap();
    let mut a = patch.voice();
    let mut b = patch.voice();
    assert_eq!(a.process(&mut Frame::default()).audio, [0.75, 0.25]);
    a.set_input(effect, "depth", -0.5).unwrap();
    for _ in 0..3 {
        assert_eq!(a.process(&mut Frame::default()).audio, [0.25, -0.25]);
        assert_eq!(b.process(&mut Frame::default()).audio, [0.75, 0.25]);
    }
}

// SPEC.md §37.4 – Signalingångar med konstant standardvärde, §7 – Grafkopplingar i stackspelaren
#[test]
fn live_modulation_depth_is_quantized_and_applies_to_previous_feedback() {
    use synthen::{cell::Cell, live::Pool};
    let mut g = Graph::default();
    let node = g
        .add(
            r#"
        gtin gate,trigger; param base = 1;
        nparam depth "Depth" [-1,1]; param level = 1; in fb "Feedback";
        out y; audioout l,r;
        y = base + fb * depth; l = y; r = fb * depth * level;
    "#,
        )
        .unwrap();
    g.connect(node, "y", node, "fb").unwrap();
    let mut pool = Pool::new(&g.compile(48000).unwrap(), 1).unwrap();
    pool.row(Cell::note(49, 128).unwrap());
    assert_eq!(pool.sample(), [1., 0.]);
    pool.set_port(node, 1, 0.501);
    pool.set_port(node, 2, 0.25);
    assert_eq!(pool.sample(), [1.5, 0.125]);
    pool.set_port(node, 1, -2.);
    assert_eq!(pool.sample(), [-0.5, -0.375]);
}

// SPEC.md §6 – DSP-språk
#[test]
fn parameters_are_read_only_controls_without_cable_inputs() {
    let mut g = Graph::default();
    assert!(g.add("param amount; amount = 2;").is_err());
    let source = g.add("out x; x = 1;").unwrap();
    let node = g
        .add(
            "param gain = -0.5; in x; param shift; audioout l,r;
                      l = x * gain; r = shift;",
        )
        .unwrap();
    assert!(g.connect(source, "x", node, "gain").is_err());
    g.connect(source, "x", node, "x").unwrap();
    let mut v = g.compile(48000).unwrap().voice();
    assert_eq!(v.process(&mut Frame::default()).audio, [-0.5, 0.]);
    v.set_input(node, "gain", 0.25).unwrap();
    v.set_input(node, "shift", 0.75).unwrap();
    assert_eq!(v.process(&mut Frame::default()).audio, [0.25, 0.75]);
}

// SPEC.md §6 – DSP-språk
#[test]
fn live_control_indices_follow_mixed_input_and_parameter_declarations() {
    use synthen::{cell::Cell, live::Pool};
    let mut g = Graph::default();
    let node = g
        .add(
            "in x; gtin g,t; param gain; in y; audioout l,r;
                      l = x * gain; r = y + gain;",
        )
        .unwrap();
    let mut pool = Pool::new(&g.compile(48000).unwrap(), 2).unwrap();
    pool.row(Cell::note(49, 128).unwrap());
    pool.set_port(node, 0, 0.5);
    pool.set_port(node, 1, 0.25);
    pool.set_port(node, 2, 0.125);
    assert_eq!(pool.sample(), [0., 0.25]);
    pool.set_port(node, 1, 0.75);
    assert_eq!(pool.sample(), [0., 0.75]);
}

// SPEC.md §6 – DSP-språk, Typer, arrayer, loopar och funktioner
#[test]
fn executed_random_calls_advance_and_standalone_players_get_distinct_seeds() {
    let mut g = Graph::default();
    for bad in ["out a; a=random(1);", "fn f() { return random(); }"] {
        assert!(synthen::dsp::compile(bad).is_err());
    }
    let source = "out a; out b; a=random(); b=random();";
    let first = g.add(source).unwrap();
    let second = g.add(source).unwrap();
    let patch = g.compile(48000).unwrap();
    let mut x = patch.voice();
    let mut y = patch.voice();
    let samples: Vec<_> = (0..256)
        .map(|_| {
            x.process(&mut Frame::default());
            y.process(&mut Frame::default());
            [
                x.output(first, "a").unwrap(),
                x.output(first, "b").unwrap(),
                x.output(second, "a").unwrap(),
                y.output(first, "a").unwrap(),
            ]
        })
        .collect();
    assert!(samples.iter().flatten().all(|v| (-1.0..=1.0).contains(v)));
    for i in 1..4 {
        assert!(samples.iter().any(|row| row[0] != row[i]));
    }
}

// SPEC.md §6 – DSP-språk, §7 – Slump och OSC i stackspelaren
// SPEC.md §16 – Kort random i x87
#[test]
fn signed_random_wraps_and_zero_seeds_restart_at_one() {
    use synthen::random::Random;
    assert_eq!(std::mem::size_of::<Random>(), 4);
    // Signed upper words after mixing seed 1 and advancing modulo 2^32.
    let words = [
        16_662, -14_348, -23_983, 16_832, 6_852, 4_548, -21_302, 24_259,
    ];
    for seed in [1, 0, 0x0000_0003_0000_0002, u64::MAX] {
        let mut rng = Random::new(seed);
        for word in words {
            assert_eq!(rng.sample(), word as f32 / 32_768.0);
        }
    }
    // First states 0x80000000, 0x7fffffff and 0x00000000 respectively.
    for (seed, expected) in [
        (0xb515_ea03, -1.0),
        (0xea2b_d406, 32_767.0 / 32_768.0),
        (0x3515_ea03, 0.0),
    ] {
        assert_eq!(Random::new(seed).sample(), expected);
    }
}

// SPEC.md §6 – DSP-språk, §7 – Slump och OSC i stackspelaren
#[test]
fn both_pools_draw_from_one_sequence_across_active_voices() {
    use synthen::{
        live::{Event, Pool},
        random::Random,
        stack,
    };
    let source = "nin n; audioout l,r; if (n == 49) { l=random(); } else { r=random(); }";
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    let patch = graph.compile(48000).unwrap();
    let bytecode = stack::Patch::compile_node(source, 48000).unwrap();
    let seed = 0x1234_5678_9abc_def0;
    let mut expected = Random::new(seed);
    let mut reference = Pool::with_seed(&patch, 4, seed).unwrap();
    let mut player = Pool::from_stack_with_seed(&bytecode, 4, seed).unwrap();
    for note in [49, 50] {
        let event = Event::On {
            key: u16::from(note),
            note,
            velocity: 128,
        };
        reference.event(event);
        player.event(event);
    }
    for _ in 0..32 {
        let frame = [expected.sample(), expected.sample()];
        assert_eq!(reference.sample(), frame);
        assert_eq!(player.sample(), frame);
    }
}

// SPEC.md §6 – DSP-språk, §5 – Oscillator och kompakt ADSR
#[test]
fn random_phase_is_held_until_the_single_voice_is_retriggered() {
    use synthen::{cell::Cell, live::Pool};
    let mut g = Graph::default();
    g.add(
        "gtin g,t; audioout l,r; float phase; aout live;
           if (g && t) {phase=random();} l=phase; live=g;",
    )
    .unwrap();
    let mut pool = Pool::new(&g.compile(48000).unwrap(), 1).unwrap();
    let mut phases = Vec::new();
    for _ in 0..8 {
        pool.row(Cell::note(49, 128).unwrap());
        let phase = pool.sample()[0];
        phases.push(phase);
        assert_eq!(pool.sample()[0], phase);
        pool.row(Cell::OFF);
        pool.sample();
        assert_eq!(pool.active(), 0);
    }
    assert!(phases.iter().any(|&p| p != phases[0]));
}

// SPEC.md §6 – Referens-VM
#[test]
fn empty_nodes_still_use_the_per_sample_budget() {
    let near_limit = || {
        let mut graph = Graph::default();
        graph.add("for i in 0..999997 {}").unwrap();
        graph
    };
    assert!(near_limit().compile(44100).is_ok());
    let mut graph = near_limit();
    graph.add("// empty").unwrap();
    graph.add("").unwrap();
    assert!(graph.compile(44100).is_err());
}

// SPEC.md §8 – Samma DSP som graf och kodnod, §6 – Referens-VM
#[test]
fn two_node_feedback_matches_a_single_stateful_node_sample_for_sample() {
    let mut graph = Graph::default();
    let a = graph
        .add("audioin x, y; in feedback; out sum; sum = x + feedback;")
        .unwrap();
    let b = graph
        .add("in sum; out half; audioout l, r; half = sum * 0.5; l = sum; r = half;")
        .unwrap();
    graph.connect(a, "sum", b, "sum").unwrap();
    graph.connect(b, "half", a, "feedback").unwrap();
    let mut single = Graph::default();
    single
        .add("audioin x, y; float last; audioout l, r; l = last; r = last * 0.5; last = x + r;")
        .unwrap();
    let split = graph.compile(48000).unwrap();
    let joined = single.compile(48000).unwrap();
    let (mut split, mut joined) = (split.voice(), joined.voice());
    for input in [1.0, 0.0, 0.0, -0.5, 0.5, 0.0] {
        let mut frame = Frame {
            audio: [input, 0.0],
            ..Frame::default()
        };
        assert_eq!(
            split.process(&mut frame).audio,
            joined.process(&mut frame).audio
        );
    }
}

// SPEC.md §6 – Referens-VM
#[test]
fn excessive_memory_and_nested_work_are_rejected_before_rendering() {
    for source in [
        "float buf[2147483647];",
        "for i in 0..65536 { for j in 0..65536 {} }",
        "fn f(x) { return x * x; } out y; for i in 0..999999 { y = f(i); }",
    ] {
        let mut graph = Graph::default();
        graph.add(source).unwrap();
        assert!(graph.compile(44100).is_err());
    }
}

// SPEC.md §3 – Livslängd, §6 – Referens-VM
#[test]
fn envelope_state_is_per_voice_and_outlives_gate() {
    let source = include_str!("../SPEC.md")
        .split_once("Exempel på en AR-envelope")
        .unwrap()
        .1
        .split_once("~~~rust")
        .unwrap()
        .1
        .split_once("~~~")
        .unwrap()
        .0;
    let mut g = Graph::default();
    let env = g.add(source).unwrap();
    let patch = g.compile(48000).unwrap();
    let mut a = patch.voice();
    let mut b = patch.voice();
    let mut frame = Frame {
        gate: true,
        trigger: true,
        ..Default::default()
    };
    a.set_input(env, "attack", 0.5).unwrap();
    a.set_input(env, "release", 0.25).unwrap();
    assert!(a.process(&mut frame).active);
    assert_eq!(a.output(env, "value"), Some(0.5));
    frame.trigger = true;
    b.process(&mut frame);
    assert_eq!(b.output(env, "value"), Some(0.001));
    frame.gate = false;
    frame.trigger = true;
    assert!(a.process(&mut frame).active);
    assert_eq!(a.output(env, "value"), Some(0.25));
    assert!(!a.process(&mut frame).active);
    assert_eq!(a.output(env, "value"), Some(0.0));
}

// SPEC.md §8 – Verifieringsfall för första prototypen, §6 – Referens-VM
#[test]
fn trigger_is_shared_for_one_sample_and_active_outputs_are_ored() {
    let mut g = Graph::default();
    for (channel, active) in [("l", "pulse"), ("r", "held")] {
        g.add(&format!(
            "gtin held, pulse; audioout l, r; aout live;
             live = {active}; if pulse {{ {channel} = 2; }}"
        ))
        .unwrap();
    }
    let patch = g.compile(48000).unwrap();
    let mut voice = patch.voice();
    let mut frame = Frame {
        trigger: true,
        ..Default::default()
    };
    let first = voice.process(&mut frame);
    assert_eq!(first.audio, [2.0, 2.0]);
    assert!(first.active);
    assert!(!frame.trigger);
    let second = voice.process(&mut frame);
    assert_eq!(second.audio, [0.0, 0.0]);
    assert!(!second.active);
    frame.gate = true;
    assert!(voice.process(&mut frame).active);
}

// SPEC.md §5 – Visuell patchning, §6 – Referens-VM
#[test]
fn feedback_is_delayed_but_fan_in_and_fan_out_are_current() {
    let mut g = Graph::default();
    let sink = g.add("in x; audioout l, r; l = x;").unwrap();
    let count = g.add("float n; out y; n += 1; y = n;").unwrap();
    let feedback = g.add("in x; out y; y = x + 2;").unwrap();
    let other = g.add("in x; audioout l, r; r = x; l = 1;").unwrap();
    g.connect(feedback, "y", feedback, "x").unwrap();
    g.connect(feedback, "y", sink, "x").unwrap();
    g.connect(count, "y", sink, "x").unwrap();
    g.connect(count, "y", other, "x").unwrap();
    let patch = g.compile(44100).unwrap();
    let mut voice = patch.voice();
    for n in [1.0, 2.0, 3.0] {
        let out = voice.process(&mut Frame::default());
        assert_eq!(out.audio, [3.0 * n + 1.0, n]);
    }
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner, §6 – Referens-VM
#[test]
fn arrays_loops_and_pure_functions_allow_explicit_per_sample_reset() {
    let mut g = Graph::default();
    g.add(
        "fn square(x) { return x * x; }
         fn bias(x) { return square(x) + 1; }
         float sum; int buf[3] = 1; int scratch[3]; audioout l, r;
         sum = 0;
         for i in 0..3 {
             scratch[i] = 0;
             scratch[i] += i;
             buf[i] += scratch[i];
             sum += bias(buf[i]);
         }
         for j in 0..0 { sum = 0; }
         l = sum; r = buf[2];",
    )
    .unwrap();
    let patch = g.compile(48000).unwrap();
    let mut voice = patch.voice();
    assert_eq!(voice.process(&mut Frame::default()).audio, [17.0, 3.0]);
    assert_eq!(voice.process(&mut Frame::default()).audio, [38.0, 5.0]);
}

// SPEC.md §6 – Referens-VM
#[test]
fn conditional_trigger_starts_decay_in_output_and_float_memory() {
    let mut g = Graph::default();
    let direct = g
        .add("gtin g,t; out o; if (g && t) { o = 1000; } o = o * 0.9995;")
        .unwrap();
    let scaled = g
        .add("gtin g,t; out o; float s; if (g && t) { s = 1; } s = s * 0.9995; o = s * 1000;")
        .unwrap();
    let patch = g.compile(48000).unwrap();
    let mut voice = patch.voice();
    let mut frame = Frame {
        gate: true,
        trigger: true,
        ..Default::default()
    };
    let (mut value, mut gain) = (1000f32, 1f32);
    for _ in 0..256 {
        voice.process(&mut frame);
        value *= 0.9995;
        gain *= 0.9995;
        assert_eq!(voice.output(direct, "o"), Some(value));
        assert_eq!(voice.output(scaled, "o"), Some(gain * 1000.));
    }
    let mut other = patch.voice();
    other.process(&mut frame);
    assert_eq!(other.output(direct, "o"), Some(0.));
    assert_eq!(other.output(scaled, "o"), Some(0.));
}

// SPEC.md §6 – Referens-VM, Typer, arrayer, loopar och funktioner
#[test]
fn typed_memory_and_visible_output_persist_but_implicit_outputs_clear() {
    let mut g = Graph::default();
    let id = g
        .add(
            "gtin g,t; out held; out sum; audioout l,r; aout active;
        int n = 2; float a[2] = 0.5; int b[2] = 1; int alias = 2;
        if t { held = 4; active = 1; l = held; r = held; }
        n += 1; alias += 1; a[1] += 0.25; b[0] += 1;
        sum = n + alias + a[1] + b[0];",
        )
        .unwrap();
    let patch = g.compile(48000).unwrap();
    let mut voice = patch.voice();
    let mut frame = Frame {
        gate: true,
        trigger: true,
        ..Default::default()
    };
    let first = voice.process(&mut frame);
    assert!(first.active);
    assert_eq!(first.audio, [4.; 2]);
    assert_eq!(voice.output(id, "sum"), Some(8.75));
    let second = voice.process(&mut frame);
    assert!(!second.active);
    assert_eq!(second.audio, [0.; 2]);
    assert_eq!(voice.output(id, "held"), Some(4.));
    assert_eq!(voice.output(id, "sum"), Some(12.));
}

// SPEC.md §6 – Referens-VM
#[test]
fn scratch_values_survive_branches_and_zero_iteration_loops_do_not_erase_memory() {
    let mut g = Graph::default();
    g.add(
        "gtin g,t; int count = 7; float x; audioout l,r;
           for i in 0..0 { count = 0; }
           x = count;
           if g { x += 2; }
           for j in 0..3 { x += j; }
           count += 1;
           l = x; r = count;",
    )
    .unwrap();
    let mut voice = g.compile(48000).unwrap().voice();
    let mut frame = Frame {
        gate: true,
        ..Default::default()
    };
    assert_eq!(voice.process(&mut frame).audio, [12., 8.]);
    frame.gate = false;
    assert_eq!(voice.process(&mut frame).audio, [11., 9.]);
}

// SPEC.md §6 – Typer, arrayer, loopar och funktioner
#[test]
fn invalid_dynamic_indices_read_zero_and_do_not_mutate_memory() {
    let mut g = Graph::default();
    let node = g
        .add(
            "param index; int a[2] = 16777217; audioout l, r;
         a[int(index)] = 99; l = a[int(index)]; r = a[0] - 16777216 + a[1] - 16777216;",
        )
        .unwrap();
    let patch = g.compile(44100).unwrap();
    let mut voice = patch.voice();
    for index in [-1.0, 2.0, 1e20] {
        voice.set_input(node, "index", index).unwrap();
        assert_eq!(voice.process(&mut Frame::default()).audio, [0.0, 2.0]);
    }
}

// SPEC.md §6 – Referens-VM, §3 – Livslängd
#[test]
fn frame_and_globals_feed_unclipped_audio_and_gate_is_the_fallback() {
    let mut g = Graph::default();
    let disabled = g.add("aout live; live = 1;").unwrap();
    g.select_active(disabled, false).unwrap();
    g.add(
        "nin note; vin vel; audioin a, b; audioout l, r;
         l = a + note * vel + SR / 32768; r = b + DT * 32768 + TAU / PI;",
    )
    .unwrap();
    let patch = g.compile(32768).unwrap();
    let mut voice = patch.voice();
    let mut frame = Frame {
        gate: true,
        note: 12,
        velocity: 0.5,
        audio: [-1.0, 2.0],
        ..Default::default()
    };
    let out = voice.process(&mut frame);
    assert!(out.active);
    assert_eq!(out.audio, [6.0, 5.0]);
    frame.gate = false;
    assert!(!voice.process(&mut frame).active);
}
