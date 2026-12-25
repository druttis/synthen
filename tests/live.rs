use synthen::cell::Cell;
use synthen::live::{Event, Pool};
use synthen::vm::Graph;

fn pool(source: &str, capacity: usize) -> Pool {
    let mut graph = Graph::default();
    graph.add(source).unwrap();
    Pool::new(&graph.compile(48000).unwrap(), capacity).unwrap()
}

const HELD: &str = "gtin g, t; nin n; vin v; audioout l, r; l = g * n / 128; r = g * v;";

// SPEC.md §3 – Liveförhandslyssning
#[test]
fn midi_zero_velocity_releases_only_the_matching_channel_and_pitch() {
    let mut p = pool(HELD, 16);
    p.event(Event::midi(&[0x90, 60, 64]).unwrap());
    assert_eq!(p.sample(), [49.0 / 128.0, 0.5]);
    p.event(Event::midi(&[0x91, 60, 32]).unwrap());
    assert_eq!(p.sample(), [98.0 / 128.0, 0.75]);
    p.event(Event::midi(&[0x90, 60, 0]).unwrap());
    assert_eq!(p.sample(), [49.0 / 128.0, 0.25]);
    p.event(Event::midi(&[0x81, 60, 21]).unwrap());
    assert_eq!(p.sample(), [0.0; 2]);
    assert_eq!(p.active(), 0);
}

// SPEC.md §3 – Liveförhandslyssning
#[test]
fn focus_loss_releases_computer_keys_but_panic_silences_everything() {
    let mut p = pool(HELD, 16);
    p.event(Event::On {
        key: 10,
        note: 49,
        velocity: 128,
    });
    assert_eq!(p.sample(), [49.0 / 128.0, 1.0]);
    p.event(Event::midi(&[0x90, 60, 127]).unwrap());
    p.event(Event::ReleaseKeyboard);
    assert_eq!(p.sample(), [49.0 / 128.0, 127.0 / 128.0]);
    assert_eq!(p.active(), 1);
    p.event(Event::On {
        key: 10,
        note: 49,
        velocity: 128,
    });
    p.event(Event::Panic);
    assert_eq!(p.sample(), [0.0; 2]);
    assert_eq!(p.active(), 0);
}

// SPEC.md §3 – Liveförhandslyssning
#[test]
fn stale_key_up_cannot_release_a_stolen_slot() {
    let mut p = pool(HELD, 16);
    for key in 0..17 {
        p.event(Event::On {
            key,
            note: 1,
            velocity: 1,
        });
    }
    p.event(Event::Off { key: 0 });
    assert_eq!(p.sample(), [16.0 / 128.0; 2]);
    p.event(Event::Off { key: 16 });
    assert_eq!(p.sample(), [15.0 / 128.0; 2]);
}

// SPEC.md §8 – Verifieringsfall för första prototypen, §3 – Voice management
#[test]
fn tracker_switch_triggers_old_and_new_voices_on_the_same_sample() {
    let mut p = pool(
        "gtin g, t; nin n; vin v; audioout l, r;
         if t { if g { l = n / 128; } else { r = v; } }",
        2,
    );
    p.row(Cell::note(49, 64).unwrap());
    assert_eq!(p.sample(), [49.0 / 128.0, 0.0]);
    p.row(Cell::default());
    assert_eq!(p.sample(), [0.0; 2]);
    assert_eq!(p.active(), 1);
    p.row(Cell::note(53, 0).unwrap());
    assert_eq!(p.sample(), [53.0 / 128.0, 0.5]);
    assert_eq!(p.sample(), [0.0; 2]);
    p.row(Cell::OFF);
    assert_eq!(p.sample(), [0.0, 1.0]);
    p.row(Cell::OFF);
    assert_eq!(p.sample(), [0.0; 2]);
}

// SPEC.md §3 – Gemensam kapacitet och round-robin
#[test]
fn round_robin_preserves_private_state_and_off_does_not_advance_it() {
    let mut p = pool(
        "gtin g, t; state int count; audioout l, r;
         if g && t { count += 1; l = count / 4.0; }",
        2,
    );
    for expected in [0.25, 0.25, 0.5, 0.5] {
        p.row(Cell::note(49, 0).unwrap());
        assert_eq!(p.sample()[0], expected);
        p.row(Cell::OFF);
        assert_eq!(p.sample()[0], 0.0);
    }
}

// SPEC.md §3 – Gemensam kapacitet och round-robin
#[test]
fn note_on_wins_when_the_only_slot_is_reused() {
    let mut p = pool(
        "gtin g, t; nin n; audioout l, r; l = g * n / 128; r = t;",
        1,
    );
    for note in [49, 53, 53] {
        p.row(Cell::note(note, 0).unwrap());
        assert_eq!(p.sample(), [f32::from(note) / 128.0, 1.0]);
        assert_eq!(p.sample(), [f32::from(note) / 128.0, 0.0]);
    }
}
