use synthen::{
    dsp::{project_float_names, validate_project},
    live::{Event, Pool},
    random::PlayerState,
    vm::{Frame, Graph},
};

// SPEC.md §34.1 – Projektminne per sample, §34.2 – READ och ACCUMULATE, §17.2 – Projektminne
#[test]
fn scalar_selection_and_memory_budget() {
    let code = "global float BPM; global float saved=1; accum float bus; const float c=1; global float a[4]; global int seed;";
    let names = project_float_names(code).unwrap();
    assert_eq!(names, ["saved", "bus"]);
    for bad in [
        "accum int x;",
        "accum float BPM;",
        "accum float x[1];",
        "accum float x = 0;",
        "global float x; accum float x;",
        "global float a[1024]; accum float x;",
    ] {
        assert!(validate_project(bad).is_err(), "{bad}");
    }
    validate_project("global float a[1023]; accum float x;").unwrap();
}

// SPEC.md §34.1 – Projektminne per sample, §34.4 – Verifiering
#[test]
fn pool_resets_once_even_with_multiple_notes_and_silent_frames() {
    let mut graph = Graph::default();
    graph
        .add_project(
            "accum float send;",
            "vin v; audioout l,r; l=send; send+=v; r=send;",
        )
        .unwrap();
    let patch = graph.compile_with_capacity(48000, 2).unwrap();
    let mut pool = Pool::new(&patch, 2).unwrap();
    let note = |key, velocity| Event::On {
        key,
        velocity,
        note: 49,
    };
    pool.event(note(1, 32));
    assert_eq!(pool.sample(), [0., 0.25]);
    pool.event(note(2, 64));
    // The second voice sees the first voice's contribution in the same frame.
    for _ in 0..2 {
        assert_eq!(pool.sample(), [0.25, 1.]);
    }
    pool.event(Event::Panic);
    assert_eq!(pool.sample(), [0.; 2]);
    pool.event(note(3, 64));
    assert_eq!(pool.sample(), [0., 0.5]);
}

// SPEC.md §34.1 – Projektminne per sample, §34.4 – Verifiering
#[test]
fn distant_words_reset_independently_of_persistent_neighbors_and_other_players() {
    let code = "accum float low; global float keep; global float pad[1021]; accum float high;";
    let stage = |src| {
        let mut graph = Graph::default();
        graph.add_project(code, src).unwrap();
        graph.compile(48000).unwrap().voice().into_shared()
    };
    let mut add = stage("low+=0.25; high=low+0.25; keep+=0.25;");
    let mut read = stage("audioout l,r; l=low+high; r=keep;");
    let mut a = PlayerState::new(1);
    let mut b = PlayerState::new(1);
    let mut f = Frame::default();
    add.process_with_random(&mut f, &mut a);
    add.process_with_random(&mut f, &mut b);
    assert_eq!(read.process_with_random(&mut f, &mut a).audio, [0.75, 0.25]);
    a.begin_sample();
    assert_eq!(
        read.process_with_random(&mut f, &mut a)
            .audio
            .map(f32::to_bits),
        [0, 0.25f32.to_bits()]
    );
    assert_eq!(read.process_with_random(&mut f, &mut b).audio, [0.75, 0.25]);
    a.reset_project();
    let mut replace = Graph::default();
    replace
        .add_project("global float saved;", "audioout l,r; saved+=0.5; l=saved;")
        .unwrap();
    let mut v = replace.compile(48000).unwrap().voice().into_shared();
    for x in [0.5, 1.] {
        a.begin_sample();
        assert_eq!(v.process_with_random(&mut f, &mut a).audio[0], x);
    }
}
