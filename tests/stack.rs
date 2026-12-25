use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

const THROUGH: &str = "audioin a,b; audioout l,r; l=a; r=b;";

fn compare(sources: &[&str], rate: u32) {
    let mut graph = Graph::default();
    for source in sources {
        graph.add(source).unwrap();
    }
    let mut reference = graph.compile(rate).unwrap().voice();
    let patch = Patch::compile(sources, rate).unwrap();
    let mut player = patch.voice();
    for i in 0..256 {
        let mut frame = Frame {
            gate: i % 64 < 40,
            trigger: matches!(i % 64, 0 | 40),
            note: 49 + (i / 64) as u8,
            velocity: (i % 128 + 1) as f32 / 128.,
            audio: [(i as f32 - 128.) / 64., (27. - i as f32) / 128.],
        };
        let mut input = frame;
        let expected = reference.process(&mut input).audio;
        assert_eq!(player.process(&mut frame), expected, "sample {i}");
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
fn input_defaults_builtins_and_voice_events_match_reference() {
    let source = "
        nin n; vin v; gtin g,t; in ratio=1.12345; param gain=-0.42;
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
    let source = "state x=0.5; audioout l,r; x=x+1; l=x; r=l;";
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

// SPEC.md §7 – Första stackspelaren
#[test]
fn stack_limit_is_eight_simultaneous_values() {
    let source = |depth| {
        let expression = (1..depth).fold("b".to_string(), |rhs, _| format!("a-({rhs})"));
        format!("audioin a,b; audioout l,r; l={expression}; r=b;")
    };
    let patch = Patch::compile(&[&source(8)], 48000).unwrap();
    assert_eq!(patch.stack_depth(), 8);
    compare(&[&source(8)], 48000);
    assert!(Patch::compile(&[&source(9)], 48000).is_err());
}

// SPEC.md §7 – Första stackspelaren
#[test]
fn invalid_rate_or_unsupported_node_rejects_the_whole_patch() {
    assert!(Patch::compile(&[], 48000).is_err());
    assert!(Patch::compile(&[THROUGH], 0).is_err());
    for source in [
        "aout active; audioout l,r; active=1; l=1;",
        "audioout l,r; int x; x=x+1; l=x;",
        "audioout l,r; gtin g,t; if(g){ l=1; }",
        "audioout l,r; l=random();",
        "audioout l,r; float a[2]; l=a[0];",
        "audioout l,r; for i in 0..2 { l=l+1; }",
        "fn f(x){return x*x;} audioout l,r; l=f(2);",
    ] {
        synthen::dsp::compile(source).unwrap();
        assert!(
            Patch::compile(&[THROUGH, source], 48000).is_err(),
            "{source}"
        );
    }
}
