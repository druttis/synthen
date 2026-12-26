//! SPEC.md §10 – Audio Input och föregående utgång
use synthen::{
    dsp,
    live::{Event, Pool},
    stack::Patch,
    vm::{Frame, Graph},
};

const RATE: u32 = 48_000;

fn graph(source: &str) -> Graph {
    let mut g = Graph::default();
    g.add(source).unwrap();
    g
}

#[test]
fn history_sources_are_read_only_pairs_and_only_voice_requires_local_scope() {
    for source in ["lastvoice", "lasttrack", "lastfx"] {
        assert!(dsp::compile(&format!("{source} l;")).is_err());
        assert!(dsp::compile(&format!("{source} l,r; r=1;")).is_err());
        let mut g = graph(&format!("{source} l,r; out v; v=l-r;"));
        assert_eq!(g.set_global(0, true).is_ok(), source != "lastvoice");
    }
    // Older programs can use the new source names as ordinary identifiers.
    dsp::compile(
        "float lastvoice; float lasttrack; float lastfx;
         lastvoice=1; lasttrack=lastvoice; lastfx=lasttrack;",
    )
    .unwrap();
}

#[test]
fn impulse_returns_one_sample_later_and_only_the_tap_is_limited() {
    let source = "audioin x,y; lastvoice a,b; lastvoice c,d; audioout l,r;
                  l=x+(a+c)*0.25; r=y+(b+d)*0.25;";
    let mut vm = graph(source).compile(RATE).unwrap().voice();
    let live = Patch::compile_graph(graph(source), RATE).unwrap();
    let frozen = Patch::compile_fixed_graph(graph(source), RATE, &[]).unwrap();
    let mut editable = live.voice();
    let mut fixed = frozen.voice();
    for (audio, expected) in [
        ([0., 0.], [0., 0.]),
        ([1., 0.], [1., 0.]),
        ([0., 0.], [0.5, 0.]),
        ([0., 0.], [0.25, 0.]),
        ([0., -3.], [0.125, -3.]),
        ([0., 0.], [0.0625, -0.5]),
        ([f32::NAN, f32::INFINITY], [f32::NAN, f32::INFINITY]),
        ([0., 0.], [0., 0.]),
    ] {
        let f = Frame {
            audio,
            ..Default::default()
        };
        for out in [
            vm.process(&mut { f }).audio,
            editable.process(&mut { f }),
            fixed.process(&mut { f }),
        ] {
            for (x, y) in out.into_iter().zip(expected) {
                assert!(x == y || (x.is_nan() && y.is_nan()));
            }
        }
    }
}

fn on(key: u16, velocity: u8) -> Event {
    Event::On {
        key,
        note: 49,
        velocity,
    }
}

#[test]
fn local_histories_survive_release_but_never_leak_into_a_stolen_voice() {
    let source = "gtin g,t; vin v; lastvoice a,b; lasttrack x,y; audioout l,r; aout active;
                  l=a*0.5; if g && t { l=v; } r=x; active=1;";
    let mut vm = Pool::new(&graph(source).compile(RATE).unwrap(), 2).unwrap();
    let live = Patch::compile_graph(graph(source), RATE).unwrap();
    let frozen = Patch::compile_fixed_graph(graph(source), RATE, &[]).unwrap();
    let mut editable = Pool::from_stack(&live, 2).unwrap();
    let mut fixed = Pool::from_stack(&frozen, 2).unwrap();
    for (events, expected) in [
        (&[on(1, 128)][..], [1., 0.]),
        (&[on(2, 96)], [1.25, 2.]),
        (&[Event::Off { key: 1 }], [0.625, 2.]),
        // Voice 1 is reused and released between samples. No new impulse.
        (&[on(3, 32), Event::Off { key: 3 }], [0.1875, 1.25]),
        (&[Event::Panic, on(4, 32)], [0.25, 0.]),
    ] {
        for &event in events {
            vm.event(event);
            editable.event(event);
            fixed.event(event);
        }
        for actual in [vm.sample(), editable.sample(), fixed.sample()] {
            assert_eq!(actual, expected);
        }
    }
}

#[test]
fn new_attack_resets_only_its_voice_and_a_silent_track_publishes_zero() {
    let source = "lastvoice a,b; lasttrack x,y; audioout l,r; l=0.25+a*0.5; r=x;";
    let mut vm = Pool::new(&graph(source).compile(RATE).unwrap(), 1).unwrap();
    let patch = Patch::compile_song_graph(graph(source), RATE, &[], false).unwrap();
    let mut stack = Pool::from_stack(&patch, 1).unwrap();
    for (event, expected) in [
        (Some(on(1, 128)), [0.25, 0.]),
        (None, [0.375, 0.25]),
        (Some(on(2, 128)), [0.25, 0.375]),
        (Some(Event::Off { key: 2 }), [0.375, 0.25]),
        (None, [0., 0.]),
        (Some(on(3, 128)), [0.25, 0.]),
    ] {
        if let Some(event) = event {
            vm.event(event);
            stack.event(event);
        }
        assert_eq!(vm.sample(), expected);
        assert_eq!(stack.sample(), expected);
    }
}

#[test]
fn global_and_local_readers_see_identical_track_and_fx_snapshots() {
    let setup = || {
        let mut g = graph("lasttrack a,b; lastfx x,y; out v; v=b+x;");
        g.set_global(0, true).unwrap();
        let sink = g
            .add(
                "lasttrack a,b; lastfx x,y; in v; audioout l,r;
                          l=v-(b+x); r=x+y+b;",
            )
            .unwrap();
        g.connect(0, "v", sink, "v").unwrap();
        g
    };
    let mut vm = Pool::new(&setup().compile(RATE).unwrap(), 2).unwrap();
    let patch = Patch::compile_fixed_graph(setup(), RATE, &[]).unwrap();
    let mut fixed = Pool::from_stack(&patch, 2).unwrap();
    for key in [1, 2] {
        vm.event(on(key, 128));
        fixed.event(on(key, 128));
    }
    for (fx, expected) in [
        ([0.125, 0.125], [0., 0.5]),
        ([0., 0.], [0., 1.]),
        ([f32::NAN, -2.], [0., 0.]),
        ([0., 0.5], [0., 1.]),
    ] {
        vm.set_last_fx(fx);
        fixed.set_last_fx(fx);
        assert_eq!(vm.sample(), expected);
        assert_eq!(fixed.sample(), expected);
    }
    vm.clear_history();
    fixed.clear_history();
    assert_eq!(vm.sample(), [0., 0.]);
    assert_eq!(fixed.sample(), [0., 0.]);
}
