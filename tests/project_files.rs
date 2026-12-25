use serde_json::{Value, json};
use std::fs;
use synthen::cell::Cell;
use synthen::project::{Label, MASTER, Project, Track};
use tempfile::tempdir;

fn project() -> Project {
    let mut p = Project::new(48000, 127, 8, 4).unwrap();
    let patch = p.add_patch("Såg");
    let effect = p.add_patch("Eko");
    let lane = p.add_lane();
    p.configure_lane(lane, Some(effect), Some(MASTER)).unwrap();
    for (name, destination) in [("Vänster", MASTER), ("Höger", lane)] {
        p.add_track(Track {
            label: Label {
                name: name.into(),
                rgb: [20, 40, 60],
            },
            patch,
            destination,
        })
        .unwrap();
    }
    let id = p.add_pattern(Label {
        name: "Vers".into(),
        rgb: [10, 30, 50],
    });
    *p.cell_mut(id, 0, 0).unwrap() = Cell::note(120, 127).unwrap();
    *p.cell_mut(id, 1, 3).unwrap() = Cell::OFF;
    for _ in 0..3 {
        p.append(id).unwrap();
    }
    p
}

// SPEC.md §1 – Projektfiler, §8 – Verifiering av gränssnittet
#[test]
fn round_trip_preserves_shared_patterns_and_independent_copy() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("låt.json");
    let mut p = project();
    p.save(&path).unwrap();
    let copy = p.make_unique(1).unwrap();
    p.pattern_label_mut(copy).unwrap().name = "Refräng".into();
    p.save(&path).unwrap();

    let mut loaded = Project::open(&path).unwrap();
    assert_eq!(loaded.sample_at_row(127 * 8), Some(48000 * 60));
    let tracks = loaded.tracks();
    assert_eq!(tracks[0].label.name, "Vänster");
    assert_eq!(tracks[1].label.rgb, [20, 40, 60]);
    assert_eq!(tracks[0].patch, tracks[1].patch);
    assert_eq!(loaded.patch(tracks[0].patch).unwrap().name, "Såg");
    assert_eq!(tracks[0].destination, MASTER);
    assert_eq!(tracks[1].destination, p.tracks()[1].destination);
    let lane = &loaded.lanes()[1];
    assert_eq!(lane.destination, Some(MASTER));
    assert_eq!(loaded.patch(lane.patch.unwrap()).unwrap().name, "Eko");

    let original = p.sequence()[0];
    assert_eq!(loaded.sequence(), &[original, copy, original]);
    let pattern = loaded.pattern(copy).unwrap();
    assert_eq!(pattern.label.name, "Refräng");
    assert_eq!(pattern.label.rgb, [10, 30, 50]);
    assert_eq!(pattern.column(1).unwrap()[3], Cell::OFF);
    *loaded.cell_mut(copy, 0, 0).unwrap() = Cell::default();
    let source = loaded.pattern(original).unwrap();
    assert_eq!(source.label.name, "Vers");
    assert_eq!(source.column(0).unwrap()[0], Cell::note(120, 127).unwrap());
}

// SPEC.md §1 – Projektfiler, §2 – Noter och velocity
#[test]
fn rejects_invalid_project_data() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("project.json");
    project().save(&path).unwrap();
    let valid: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(valid["version"], 1);
    for (field, invalid) in [
        ("/version", json!(2)),
        ("/project/sample_rate", json!(0)),
        ("/project/bpm", json!(0)),
        ("/project/rows_per_beat", json!(3)),
        ("/project/rows", json!(3)),
        ("/project/patterns/0/columns", json!([])),
        ("/project/patterns/0/columns/0", json!([])),
        ("/project/patterns/0/columns/0/0/code", json!(122)),
        ("/project/patterns/0/columns/0/0/velocity", json!(128)),
        ("/project/patterns/0/columns/1/3/velocity", json!(1)),
        ("/project/patterns/0/columns/0/1/velocity", json!(1)),
        ("/project/lanes", json!([])),
        ("/project/lanes/0/destination", json!(1)),
        ("/project/lanes/1/destination", json!(99)),
        ("/project/lanes/1/patch", json!(99)),
        ("/project/tracks/0/patch", json!(99)),
        ("/project/tracks/0/destination", json!(99)),
        ("/project/sequence/0", json!(99)),
    ] {
        let mut data = valid.clone();
        *data.pointer_mut(field).unwrap() = invalid;
        fs::write(&path, data.to_string()).unwrap();
        assert!(Project::open(&path).is_err(), "accepted invalid {field}");
    }
}
