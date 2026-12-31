use super::*;
use crate::vm::{Frame, Graph};

// SPEC.md §83.1 – Representationer och pass, §83.4 – Verifiering
#[test]
fn shared_script_passes_and_jit_match_unoptimized_reference() {
    let source = "fn mix(x) { return x + (0.25 * 0.5); }
        gtin gate,trigger; audioout l,r; float state;
        if gate { state = mix(random()); } else { state += 1.0 / 4.0; }
        l = state; r = random();";
    let raw = crate::dsp::compile(source).unwrap();
    let mut optimized = Graph::default();
    optimized.add(source).unwrap();
    let program = &optimized.nodes[0].program;
    assert!(program.ops.len() < raw.ops.len());
    assert!(program.functions[0].ops.len() < raw.functions[0].ops.len());
    let mut reference = Graph::default();
    reference.nodes.push(Node::new(raw).unwrap());
    let reference = reference.compile(48000).unwrap();
    let optimized = optimized.compile(48000).unwrap();
    assert_native(&optimized);
    let mut vm = reference.voice_with_seed(3);
    let mut jit = optimized.voice_with_seed(3);
    for gate in [true, false, false, true] {
        let frame = Frame {
            gate,
            ..Frame::default()
        };
        let expected = scoped(0, || vm.process(&mut frame.clone()));
        let actual = with_native_buffer(|| jit.process(&mut frame.clone()));
        assert_eq!(
            actual.audio.map(f32::to_bits),
            expected.audio.map(f32::to_bits)
        );
    }
}

// SPEC.md §49.1 – Konstantarrayer i Project DSP
#[test]
fn project_table_reads_unsigned_in_vm_and_jit_after_cache_reuse() {
    let compile = |last| {
        let mut graph = Graph::default();
        graph
            .add_project(
                &format!(
                    "const uint16 a[]={{1116,59684,{last}}}; fn lookup(x){{return a[int(x)];}}"
                ),
                "int pos; audioout l,r; l=lookup(pos-1); r=float(a[pos-1]+1); pos+=1;",
            )
            .unwrap();
        graph.compile(48000).unwrap()
    };
    let original = compile(65535);
    let cached = compile(65535);
    let edited = compile(32768);
    assert_native(&original);
    drop(original);
    for (patch, last) in [(cached, 65535.), (edited, 32768.)] {
        assert_native(&patch);
        let mut reference = patch.voice();
        let mut native = patch.voice();
        for x in [0., 1116., 59684., last, 0.] {
            let expected = [x, x + 1.];
            assert_eq!(
                scoped(0, || reference.process(&mut Frame::default())).audio,
                expected
            );
            assert_eq!(
                with_native_buffer(|| native.process(&mut Frame::default())).audio,
                expected
            );
        }
    }
}

// SPEC.md §18.3 – Språk och tillstånd, §18.4 – Körordning,
// §18.5 – Realtidsbyte, §18.7 – Verifiering
#[test]
fn active_voice_changes_backend_and_controls_without_losing_delay_or_project_memory() {
    if std::env::var("SYNTHEN_VM").as_deref() == Ok("1") {
        return;
    }
    let compile = || {
        let mut graph = Graph::default();
        let project = "global float shared[3]; global int seed=13;";
        graph
            .add_project(
                project,
                "param gain=1; gtin g,t; audioout l,r; aout active;
 int pos; float ring[3]; float tmp; int count;
 tmp = ring[pos]; ring[pos] = gain+random();
 for i in 0..5 {
    count = i-1;
    if g {shared[count] = shared[count]+tmp;} else { shared[count]=0; }
    ring[count] += shared[count]*0.001;
 }
 for j in 0..0 { seed = 0; }
 seed += 1;
 pos += 1;
 if pos==3 {pos=0;}
 l = tmp+float(seed)*DT; r=shared[pos]+BPM;
 active = g;",
            )
            .unwrap();
        graph.compile(48000).unwrap()
    };
    let patch = compile();
    let second = compile();
    let ticket = |p: &crate::vm::Patch| p.graph.nodes[0].native.as_ref().unwrap().0.clone();
    let code = ticket(&patch);
    assert!(Arc::ptr_eq(&code, &ticket(&second)));
    let mut a = patch.voice_with_seed(987);
    let mut b = second.voice_with_seed(987);
    scoped(0, || {
        // Simulate publication while the first buffer is still being processed.
        assert_native(&patch);
        assert!(matches!(code.get(), Some(Ok(_))));
        assert_eq!(LIMIT.get(), 0);
        for voice in [&mut a, &mut b] {
            voice.process(&mut Frame {
                gate: true,
                trigger: true,
                ..Frame::default()
            });
        }
    });
    for i in 1..160 {
        let v = (i % 9) as f32 / 8.;
        for voice in [&mut a, &mut b] {
            voice.set_port(0, 0, v);
            voice.set_bpm(90 + i);
        }
        let frame = Frame {
            gate: i < 150,
            ..Frame::default()
        };
        let expected = scoped(0, || a.process(&mut frame.clone()));
        let got = with_native_buffer(|| {
            assert!(LIMIT.get() >= code.get().unwrap().as_ref().unwrap().version);
            b.process(&mut frame.clone())
        });
        assert_eq!(
            expected.audio.map(f32::to_bits),
            got.audio.map(f32::to_bits)
        );
        assert_eq!(expected.active, got.active);
        assert_eq!(a.memory[0].slots.data, b.memory[0].slots.data);
    }
    assert!(Arc::ptr_eq(&code, &ticket(&patch)));
}

// SPEC.md §18.2 – Inbyggd JIT, §18.7 – Verifiering
#[test]
fn failed_compile_keeps_running_reference_state() {
    let mut graph = Graph::default();
    graph
        .add("float x; audioout l,r; x+=0.125; l=x; r=-x;")
        .unwrap();
    let mut patch = graph.compile(48000).unwrap();
    let failed = Arc::new(OnceLock::from(Err("compile error".into())));
    Arc::get_mut(&mut patch.graph).unwrap().nodes[0].native = Some(Ticket(failed));
    let mut voice = patch.voice();
    for i in 1..=4 {
        let y = i as f32 * 0.125;
        assert_eq!(voice.process(&mut Frame::default()).audio, [y, -y]);
    }
}

// SPEC.md §18.2 – Inbyggd JIT, §18.7 – Verifiering
#[test]
fn large_live_set_preserves_intermediates_across_random_calls() {
    use std::fmt::Write;
    let mut source = String::from("audioout l,r;");
    for i in 0..700 {
        write!(source, "float x{i};").unwrap();
    }
    for i in 0..700 {
        write!(source, "x{i}=random();").unwrap();
    }
    for i in 0..700 {
        write!(source, "l+=x{i};").unwrap();
    }
    let mut graph = Graph::default();
    graph.add(&source).unwrap();
    let patch = graph.compile(48000).unwrap();
    assert_native(&patch);
    let sample = || {
        patch
            .voice_with_seed(91)
            .process(&mut Frame::default())
            .audio
    };
    assert_eq!(scoped(0, sample), sample());
}

// SPEC.md §18.4 – Körordning, §18.7 – Verifiering
#[test]
fn pre_voice_post_exchange_project_state() {
    let project = "global float energy; global int count; global float motion; fn pre_sample() { motion=energy; count+=1; }";
    let stages = [
        "",
        "audioout l,r; energy=motion*0.5+random(); l=energy; r=float(count);",
        "audioin a,b; audioout l,r; energy+=b*0.01; l=a; r=energy;",
    ]
    .map(|src| {
        let mut graph = Graph::default();
        if src.is_empty() {
            graph
                .add_program(crate::dsp::compile_pre_sample(project).unwrap().unwrap())
                .unwrap();
        } else {
            graph.add_project(project, src).unwrap();
        }
        let patch = graph.compile(48000).unwrap();
        assert_native(&patch);
        patch
    });
    let render = || {
        let mut player = Random::new(73);
        let [mut pre, mut voice, mut post] = stages.each_ref().map(|p| p.voice());
        let mut frame = Frame::default();
        std::array::from_fn::<_, 128, _>(|_| {
            player.begin_sample();
            pre.process_with_random(&mut frame, &mut player);
            frame.audio = voice.process_with_random(&mut frame, &mut player).audio;
            post.process_with_random(&mut frame, &mut player)
                .audio
                .map(f32::to_bits)
        })
    };
    assert_eq!(scoped(0, render), render());
}

// SPEC.md §34.1 – Projektminne per sample, §34.4 – Verifiering
#[test]
fn accumulator_reads_and_assignments_match_in_vm_and_jit() {
    let mut graph = Graph::default();
    graph
        .add_project(
            "global float keep; accum float send; fn push(x){ send+=x; return send; }",
            "audioout l,r; l=send; send=0.25; keep+=push(0.5); r=keep;",
        )
        .unwrap();
    let patch = graph.compile(48000).unwrap();
    assert_native(&patch);
    let check = || {
        let mut voice = patch.voice();
        for x in [0.75f32, 1.5, 2.25] {
            assert_eq!(
                voice.process(&mut Frame::default()).audio.map(f32::to_bits),
                [0, x.to_bits()]
            );
        }
    };
    scoped(0, check);
    check();
}

// SPEC.md §34.4 – Verifiering
#[test]
fn shared_send_reaches_fx_and_clears_during_silence_in_vm_and_jit() {
    let patches = [
        "send += 0.25;",
        "send += 0.5;",
        "audioout l,r; l=send; r=send;",
    ]
    .map(|src| {
        let mut graph = Graph::default();
        graph.add_project("accum float send;", src).unwrap();
        let patch = graph.compile(48000).unwrap();
        assert_native(&patch);
        patch
    });
    let check = || {
        let [mut a, mut b, mut fx] = patches.each_ref().map(|p| p.voice());
        let mut state = Random::new(1);
        let mut frame = Frame::default();
        state.begin_sample();
        a.process_with_random(&mut frame, &mut state);
        b.process_with_random(&mut frame, &mut state);
        assert_eq!(
            fx.process_with_random(&mut frame, &mut state).audio,
            [0.75; 2]
        );
        state.begin_sample();
        assert_eq!(
            fx.process_with_random(&mut frame, &mut state)
                .audio
                .map(f32::to_bits),
            [0; 2]
        );
    };
    scoped(0, check);
    check();
}

// SPEC.md §38.3 – Ljudväg och export
#[test]
fn shared_fx_sources_follow_each_player_in_vm_and_jit() {
    let mut graph = Graph::default();
    let node = graph
        .add("audioin l,r; audioout a,b; a=l+r; b=l-r;")
        .unwrap();
    graph.set_fx_input(node, 2, false).unwrap();
    let patch = graph.compile_for_editor(48000, 1).unwrap();
    assert_native(&patch);
    let render = || {
        let mut voice = patch.voice();
        let mut state = Random::new(1);
        state.set_fx_words(&[0., 0., 0.25, 0.125]);
        let mut frame = Frame::default();
        let first = voice.process_with_random(&mut frame, &mut state).audio;
        state.fx_mix()[2] = -0.5;
        let second = voice.process_with_random(&mut frame, &mut state).audio;
        [first, second]
    };
    let expected = [[0.375, 0.125], [-0.375, -0.625]];
    assert_eq!(scoped(0, render), expected);
    assert_eq!(render(), expected);
}

// SPEC.md §37.4 – Signalingångar med konstant standardvärde
// SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
#[test]
fn signal_defaults_match_the_vm_after_last_wire_removal() {
    for (count, expected) in [(2, 0.), (1, 0.5), (0, -0.25)] {
        let mut graph = Graph::default();
        let a = graph.add("vin v; out y; y=v;").unwrap();
        let b = graph.add("vin v; out y; y=-v;").unwrap();
        let sink = graph
            .add("in x=-0.25; in one=1; in zero; audioout l,r; l=x; r=one+zero;")
            .unwrap();
        graph.connect(a, "y", sink, "x").unwrap();
        graph.connect(b, "y", sink, "x").unwrap();
        // The editor recompiles a graph with only the surviving connections.
        graph.nodes[sink].inputs.retain(|_, wires| {
            wires.truncate(count);
            !wires.is_empty()
        });
        let patch = graph.compile_for_editor(48000, 1).unwrap();
        assert_native(&patch);
        let mut vm = patch.voice();
        let mut jit = patch.voice();
        for voice in [&mut vm, &mut jit] {
            voice.set_port(sink, 0, 0.875);
            assert!(voice.set_input(sink, "x", 0.875).is_err());
        }
        let frame = Frame {
            velocity: 0.5,
            ..Frame::default()
        };
        for _ in 0..3 {
            let reference = scoped(0, || vm.process(&mut frame.clone()));
            let native = with_native_buffer(|| jit.process(&mut frame.clone()));
            assert_eq!(reference.audio, [expected, 1.]);
            assert_eq!(
                native.audio.map(f32::to_bits),
                reference.audio.map(f32::to_bits)
            );
        }
    }
}

// SPEC.md §37.6 – Register och temporär lagring
// SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
#[test]
fn nested_math_and_live_array_index_preserve_all_values_across_calls() {
    if std::env::var("SYNTHEN_VM").as_deref() == Ok("1") {
        return;
    }
    for depth in [7, 8, 9, 24] {
        // The array index stays live across each RHS. The random values
        // must survive all subsequent draws in their original order.
        let rhs = (2..depth).fold("sin(phase)".to_owned(), |expr, _| {
            format!("random()-({expr})")
        });
        let src = format!(
            "gtin g,t; float buf[3]; float phase; out y;
        for i in 0..3 {{
            if g {{ buf[i]={rhs}; }} else {{ buf[i]=buf[i]*0.5; }}
            phase+=0.125;
        }}
        y=buf[0]+buf[1]-buf[2];"
        );
        let graph = || {
            let mut graph = Graph::default();
            let producer = graph.add(&src).unwrap();
            let a = graph.add("in x; audioout l,r; l=x;").unwrap();
            let b = graph.add("in x; audioout l,r; r=0.25-x;").unwrap();
            graph.connect(producer, "y", a, "x").unwrap();
            graph.connect(producer, "y", b, "x").unwrap();
            graph
        };
        let patch = graph().compile(48000).unwrap();
        assert_native(&patch);
        let code = patch.graph.nodes[0]
            .native
            .as_ref()
            .unwrap()
            .0
            .get()
            .unwrap()
            .as_ref()
            .unwrap();
        let bytecode = crate::stack::Patch::compile_graph(graph(), 48000).unwrap();
        assert_eq!(bytecode.stack_depth(), depth);
        // Includes saved registers and ABI storage, not only spills.
        eprintln!(
            "logical depth {depth}, Cranelift frame to FP {} bytes",
            code.frame_to_fp_offset
        );
        let mut vm = patch.voice_with_seed(91);
        let mut jit = patch.voice_with_seed(91);
        let mut stack = bytecode.voice_with_seed(91);
        for i in 0..50 {
            let frame = Frame {
                gate: i % 3 != 1,
                ..Default::default()
            };
            let expected = scoped(0, || vm.process(&mut frame.clone()))
                .audio
                .map(f32::to_bits);
            let actual = with_native_buffer(|| jit.process(&mut frame.clone())).audio;
            assert_eq!(actual.map(f32::to_bits), expected);
            assert_eq!(
                stack.process(&mut frame.clone()).map(f32::to_bits),
                expected
            );
        }
    }
}
