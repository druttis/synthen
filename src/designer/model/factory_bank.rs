//! SPEC.md §10 – Bibliotekskategorier och fabriksbank

use super::{Model, Unit};
use std::path::Path;
use synthen::{
    live::{Event, Pool},
    random::PlayerState as Random,
    vm::Frame,
};

const RATE: u32 = 48_000;

fn load(directory: &str, name: &str) -> Model {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("demos")
        .join(directory)
        .join(format!("{name}.json"));
    Model::load(&path).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn check_audio(name: &str, frames: impl Iterator<Item = [[f32; 2]; 3]>) {
    let mut peaks = [0f32; 2];
    for (i, [vm, live, fixed]) in frames.enumerate() {
        for channel in 0..2 {
            let sample = vm[channel];
            assert!(sample.is_finite(), "{name} sample {i}: {vm:?}");
            let common = sample
                .abs()
                .min(live[channel].abs())
                .min(fixed[channel].abs());
            peaks[channel] = peaks[channel].max(common);
            for other in [live[channel], fixed[channel]] {
                assert!(
                    (other - sample).abs() < 1e-5,
                    "{name} sample {i}: VM {vm:?}, live {live:?}, fixed {fixed:?}"
                );
            }
        }
    }
    assert!(peaks.iter().all(|&p| p > 0.), "{name} peaks {peaks:?}");
}

// SPEC.md §10 – Bibliotekskategorier och fabriksbank
#[test]
fn instruments_play_a_note_through_release() {
    for (name, note) in [
        ("Copper-Bass", 34),
        ("Glass-Lead", 58),
        ("Dusk-Pad", 49),
        ("Reed-Pluck", 53),
        ("Ember-Kick", 25),
        ("Wire-Snare", 49),
        ("Foil-Hat", 58),
    ] {
        let model = load("factory", name);
        check_instrument(name, note, &model);
    }
}

// SPEC.md §5 – Visuell patchning, §10 – Kompilering och verifiering
#[test]
fn older_demo_instruments_round_trip_and_play_in_all_engines() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("instrument.json");
    for (name, note) in [
        ("01 Deep Kick", 49),
        ("02 Snap Snare", 49),
        ("03 Closed Hat", 49),
        ("04 Open Hat", 49),
        ("05 Alley Clap", 49),
        ("06 Rubber Tom", 49),
        ("07 Velvet Sub", 25),
        ("08 Acid Reed", 25),
        ("09 Neon Lead", 56),
        ("10 Glass Flute", 56),
        ("11 Copper Pluck", 49),
        ("12 Hollow Keys", 49),
        ("13 Slow Tide", 42),
        ("14 Polar Air", 42),
    ] {
        let model = load("patches", name);
        assert!(model.nodes.iter().all(|node| !node.global), "{name}");
        model.save(&path).unwrap();
        let restored = Model::load(&path).unwrap();
        assert_eq!(restored, model, "{name}");
        check_instrument(name, note, &restored);
    }
}

fn check_instrument(name: &str, note: u8, model: &Model) {
    let mut vm = model.build(RATE).unwrap();
    let mut random = Random::new(1);
    let editable = model.build_stack(RATE).unwrap();
    let frozen = model.build_fixed_stack(RATE).unwrap();
    let mut live = Pool::from_stack_with_seed(&editable, 16, 1).unwrap();
    let mut fixed = Pool::from_stack_with_seed(&frozen, 16, 1).unwrap();
    check_audio(
        name,
        (0..RATE / 2).map(|i| {
            if i == 0 || i == RATE / 4 {
                let event = if i == 0 {
                    Event::On {
                        key: 1,
                        note,
                        velocity: 100,
                    }
                } else {
                    Event::Off { key: 1 }
                };
                vm.event(event);
                live.event(event);
                fixed.event(event);
            }
            [
                vm.sample_with_random(&mut random),
                live.sample(),
                fixed.sample(),
            ]
        }),
    );
}

// SPEC.md §10 – Bibliotekskategorier och fabriksbank, §4 – Effect lanes och sends
#[test]
fn stereo_effects_process_both_inputs() {
    for name in ["Wide-Tape", "Peak-Guard"] {
        let model = load("factory", name);
        for unit in [Unit::AudioInput, Unit::AudioOutput] {
            assert!(
                model.nodes.iter().any(|n| n.unit == unit),
                "{name} {unit:?}"
            );
        }
        let mut vm = model.build_lanes(RATE, 1).unwrap().pop().unwrap();
        let editable = model.build_stack(RATE).unwrap();
        let frozen = model.build_fixed_stack(RATE).unwrap();
        let mut live = editable.voice();
        let mut fixed = frozen.voice();
        check_audio(
            name,
            (0..RATE / 4).map(|i| {
                let frame = Frame {
                    audio: match i {
                        0 => [1.25, 0.],
                        512 => [0., -0.75],
                        _ => [0.; 2],
                    },
                    gate: true,
                    velocity: 1.,
                    ..Default::default()
                };
                [
                    vm.process(&mut { frame }).audio,
                    live.process(&mut { frame }),
                    fixed.process(&mut { frame }),
                ]
            }),
        );
    }
}
