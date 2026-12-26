use synthen::{
    stack::Patch,
    vm::{Frame, Graph},
};

// SPEC.md §6 – Heltalsfas
#[test]
fn phase_waveforms_and_wrapping_match_the_vm() {
    compare(
        "int p; int q; audioin a,b; audioout l,r; gtin g,t;
        if g && t { p=phaseadd(0,random()); }
        p=phaseadd(p,a-0.75); q=phaseadd(p,b+a);
        l=phasesin(q)+phasetri(p); r=phasesaw(q)+phasesquare(p)+phasefloat(q);",
    );
    let plain = compare("int p; audioout l,r; p+=1; l=phasefloat(p); r=l;");
    let wrapped = compare("int p; audioout l,r; p+=1; l=phasefloat(phaseadd(p,-2.0)); r=l;");
    assert_eq!(plain.bytes(), wrapped.bytes());
}

fn compare(source: &str) -> Patch {
    let patch = Patch::compile(&[source], 48000).unwrap();
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    let mut reference = graph.compile(48000).unwrap().voice_with_seed(345);
    let mut voice = patch.voice_with_seed(345);
    for i in 0..64 {
        let mut frame = Frame {
            gate: i % 8 < 5,
            trigger: i % 8 == 0,
            audio: [i as f32 / 64., -1.],
            ..Frame::default()
        };
        let mut input = frame;
        let expected = reference.process(&mut input);
        assert_eq!(voice.process(&mut frame), expected.audio);
        assert_eq!(voice.active(), expected.active);
        assert!(!frame.trigger);
    }
    patch
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn fixed_wave_and_zero_offset_match_hand_specialized_oscillator() {
    let source = r#"
        param wave "Wave" ["SINE", "SAW"];
        nparam offset "Offset" [0, 1] = 0;
        gtin g,t; audioout l,r; float phase;
        if g && t { phase = offset * random(); }
        phase = fract(phase + 440 / SR);
        if wave == 0 {
            l = sin(TAU * phase); r = l;
        } else {
            l = 2 * phase - 1; r = l;
        }
    "#;
    let hand = "gtin g,t; audioout l,r; float phase;
        if g && t { phase = 0; }
        phase = fract(phase + 440 / SR);
        l = sin(TAU * phase); r = l;";
    let patch = compare(source);
    assert_eq!(patch.random_streams(), 0);
    assert_eq!(patch.bytes(), compare(hand).bytes());
    let live = Patch::compile_node(source, 48000).unwrap();
    assert!(patch.bytes().len() < live.bytes().len());
    let mut voice = live.voice();
    voice.set_input("wave", 1.).unwrap();
    let sample = voice.process(&mut Frame::default());
    assert_eq!(sample, [2. * (440. / 48000.) - 1.; 2]);
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn constant_arms_around_dynamic_tests_preserve_array_and_loop_operands() {
    let fixed = "param mode = 2; gtin g,t; audioin a,b; audioout l,r; float buf[2];
        if mode < 1 { if g { l = random(); } else { l = b; } }
        else {
            for i in 0..2 {
                if g { if mode * 3 == 6 { buf[i] += a; } }
                else { buf[i] = -b; }
            }
        }
        if mode == 0 { r = random(); }
        l = buf[0]; r = buf[1];";
    let patch = compare(fixed);
    assert_eq!(patch.random_streams(), 0);
    let hand = "gtin g,t; audioin a,b; audioout l,r; float buf[2];
        for i in 0..2 { if g { buf[i] += a; } else { buf[i] = -b; } }
        l = buf[0]; r = buf[1];";
    assert_eq!(patch.bytes(), compare(hand).bytes());
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn another_observable_random_draw_keeps_the_sequence() {
    let patch = compare("param gain = 0; audioout l,r; l=random()*gain; r=random();");
    assert_eq!(patch.random_streams(), 1);
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn folding_preserves_signed_zero_and_does_not_assume_finite_input() {
    let patch = compare("audioout l,r; l=1.0 / (random() * -0.0); r=1.0 / (0.0 * 2.0);");
    assert_eq!(patch.random_streams(), 1);
    let mut voice = patch.voice_with_seed(1);
    // SPEC.md §6 – DSP-språk. Signed high words from seed 1.
    for high in [16662, -14348, -23983, 16832] {
        let left = if high < 0 {
            f32::INFINITY
        } else {
            f32::NEG_INFINITY
        };
        assert_eq!(voice.process(&mut Frame::default()), [left, f32::INFINITY]);
    }
    let patch = Patch::compile(&["audioin a,b; audioout l,r; l=a*0.0; r=b*0.0;"], 48000).unwrap();
    let mut frame = Frame {
        audio: [f32::NAN, f32::INFINITY],
        ..Frame::default()
    };
    assert!(patch.voice().process(&mut frame).iter().all(|v| v.is_nan()));
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn zero_product_still_advances_a_shared_generator_for_later_nodes() {
    let sources = ["audioout l,r; l=random()*0.0;", "audioout l,r; r=random();"];
    let patch = Patch::compile(&sources, 48000).unwrap();
    let mut voice = patch.voice_with_seed(345);
    let mut graph = Graph::default();
    for source in sources {
        graph.add(source).unwrap();
    }
    let mut reference = graph.compile(48000).unwrap().voice_with_seed(345);
    for _ in 0..16 {
        let expected = reference.process(&mut Frame::default());
        assert_eq!(voice.process(&mut Frame::default()), expected.audio);
    }
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn unused_state_and_parameter_chains_disappear_even_with_functions() {
    let source = r#"
        fn twice(x) { return x * 2; }
        param mode "Wave" ["Sine", "Saw"];
        nparam offset "Offset" [0,1];
        float ring[2048]; float unused;
        audioin a,b; audioout l,r;
        unused += twice(b);
        for i in 0..4 { ring[i] = unused; }
        if mode { l = ring[1]; } else { l = a; }
        r = random() * offset;
    "#;
    let patch = compare(source);
    assert_eq!(patch.slots(), 0);
    assert_eq!(patch.array_elements(), 0);
    assert_eq!(patch.random_streams(), 0);
    assert_eq!(
        patch.bytes(),
        compare("audioin a,b; audioout l,r; l=a; r=0;").bytes()
    );
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn pruning_keeps_implicit_activity_and_random_side_effects() {
    compare("aout live; float unused; audioout l,r; unused=random(); l=random();");
    compare("param mode = 0; aout live; if mode { live=1; }");
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn all_fixed_factory_oscillators_can_drop_the_shared_generator() {
    let osc = include_str!("../src/designer/model/osc.dsp");
    let fixed = osc.replace("offset * random()", "0");
    let patch = Patch::compile(&[osc; 4], 48000).unwrap();
    assert_eq!(patch.random_streams(), 0);
    assert_eq!(
        patch.bytes(),
        Patch::compile(&[fixed.as_str(); 4], 48000).unwrap().bytes()
    );
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn pruning_keeps_stereo_sum_order_with_only_right_channels() {
    compare(
        "audioout l0,r0; audioout l1,r1; audioout l2,r2;
             r0=1e20; r2=-1e20; r1=1;",
    );
}
