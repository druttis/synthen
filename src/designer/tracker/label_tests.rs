use super::*;
use crate::keyboard::Input;

const TRACK: [f32; 2] = [245., 80.];
const PATTERN: [f32; 2] = [50., 135.];
const GOLD: [f32; 2] = [544., 320.];
const RGB: [u8; 3] = [246, 196, 97];

struct Ui {
    d: Designer,
    keys: Keyboard,
    bus: std::sync::Arc<Bus>,
}

impl Ui {
    fn new() -> Self {
        let mut d = Designer::with_four_tracks();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.viewport(1280, 800, [1.; 2], [0.; 2]);
        Self {
            d,
            keys: Keyboard::default(),
            bus,
        }
    }

    fn click(&mut self, xy: [f32; 2]) {
        self.d.mouse = xy;
        self.d
            .tracker_click(&self.bus, 48000, &mut self.keys)
            .unwrap();
    }

    fn open(&mut self, xy: [f32; 2]) {
        self.click(xy);
        assert!(self.d.tracker.label_editor.is_none());
        self.click(xy);
        assert!(self.d.tracker.label_editor.is_some());
    }

    fn key(&mut self, key: Key) {
        self.keys
            .inject(&[Input::Key(key, true), Input::Key(key, false)]);
        self.d.tracker_keys(&mut self.keys, true, &self.bus, 48000);
    }

    fn type_name(&mut self) {
        self.keys.inject(&[
            Input::Key(Key::Z, true),
            Input::Character('z'),
            Input::Character('å'),
        ]);
        self.d.tracker_keys(&mut self.keys, true, &self.bus, 48000);
        assert!(!self.keys.held(49));
        self.keys.inject(&[Input::Key(Key::Z, false)]);
    }

    fn reload(&self) -> Project {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("labels.json");
        self.d.tracker.save(&path, &self.d.model).unwrap();
        Tracker::load(&path).unwrap().0
    }
}

// SPEC.md §2 – Namn och färger i trackern
#[test]
fn track_label_is_local_and_typing_never_plays_or_writes_notes() {
    let mut ui = Ui::new();
    let patch = ui.d.tracker.project.patches()[0].name.clone();
    let other = ui.d.tracker.project.tracks()[1].label.clone();
    ui.key(Key::Escape);
    assert!(ui.d.tracker.edit);
    ui.open(TRACK);
    ui.type_name();
    let mut live = ui.d.model.build(48000).unwrap();
    ui.bus.render(&mut live, &mut [0f32; 128], 2);
    assert_eq!(live.active(), 0);
    assert_eq!(ui.d.tracker.cell(0, 0), Cell::default());
    assert_eq!(ui.d.tracker.row, 0);
    ui.click(GOLD);
    ui.key(Key::Enter);
    assert!(ui.d.tracker.label_editor.is_none());
    let p = ui.reload();
    assert_eq!(p.tracks()[0].label.name, "zå");
    assert_eq!(p.tracks()[0].label.rgb, RGB);
    assert_eq!(p.tracks()[1].label.name, other.name);
    assert_eq!(p.tracks()[1].label.rgb, other.rgb);
    assert_eq!(p.patches()[0].name, patch);
}

// SPEC.md §2 – Namn och färger i trackern
#[test]
fn cancel_discards_both_fields_during_playback() {
    let mut ui = Ui::new();
    let original = ui.d.tracker.project.tracks()[0].label.clone();
    ui.key(Key::Space);
    assert!(ui.bus.playing_row().is_some());
    ui.open(TRACK);
    ui.type_name();
    ui.click(GOLD);
    ui.key(Key::Escape);
    assert!(ui.d.tracker.label_editor.is_none());
    assert!(ui.bus.playing_row().is_some());
    let label = &ui.d.tracker.project.tracks()[0].label;
    assert_eq!(label.name, original.name);
    assert_eq!(label.rgb, original.rgb);
}

// SPEC.md §2 – Namn och färger i trackern
#[test]
fn shared_pattern_color_survives_unique_and_independent_rename() {
    let mut ui = Ui::new();
    ui.d.tracker.arrange(Action::Duplicate);
    let id = ui.d.tracker.project.sequence()[1];
    ui.open(PATTERN);
    ui.keys.inject(&[Input::Character('A')]);
    ui.key(Key::Enter);
    ui.open(PATTERN);
    ui.click(GOLD);
    ui.key(Key::Enter);
    assert_eq!(ui.d.tracker.project.pattern(id).unwrap().label.rgb, RGB);
    ui.d.tracker.arrange(Action::Unique);
    let copy_id = ui.d.tracker.project.sequence()[0];
    assert_eq!(
        ui.d.tracker.project.pattern(copy_id).unwrap().label.name,
        "A"
    );
    ui.open(PATTERN);
    ui.type_name();
    ui.key(Key::Enter);
    let p = ui.reload();
    assert_ne!(p.sequence()[0], id);
    assert_eq!(p.sequence()[1], id);
    let copy = &p.pattern(p.sequence()[0]).unwrap().label;
    assert_eq!(copy.name, "zå");
    assert_eq!(copy.rgb, RGB);
    let shared = &p.pattern(id).unwrap().label;
    assert_eq!(shared.name, "A");
    assert_eq!(shared.rgb, RGB);
}

// SPEC.md §2 – Namn och färger i trackern
#[test]
fn color_only_edit_keeps_original_name_on_unique_and_empty_input_cannot_apply() {
    let mut ui = Ui::new();
    ui.d.tracker.arrange(Action::Duplicate);
    let id = ui.d.tracker.project.sequence()[0];
    let name = ui.d.tracker.project.pattern(id).unwrap().label.name.clone();
    ui.open(PATTERN);
    ui.click(GOLD);
    ui.click([785., 378.]);
    assert!(ui.d.tracker.label_editor.is_none());
    ui.d.tracker.arrange(Action::Unique);
    let p = &ui.d.tracker.project;
    let copy = &p.pattern(p.sequence()[0]).unwrap().label;
    assert_eq!(copy.name, name);
    assert_eq!(copy.rgb, RGB);
    ui.open(PATTERN);
    ui.key(Key::Backspace);
    ui.key(Key::Enter);
    assert!(ui.d.tracker.label_editor.is_some());
    ui.click([660., 375.]);
    assert!(ui.d.tracker.label_editor.is_none());
    let p = &ui.d.tracker.project;
    assert_eq!(p.pattern(p.sequence()[0]).unwrap().label.name, name);
}

// SPEC.md §2 – Namn och färger i trackern
#[test]
fn double_click_follows_first_hit_when_sequence_scrolls() {
    let mut ui = Ui::new();
    for _ in 0..20 {
        ui.d.tracker.arrange(Action::New);
    }
    ui.click(PATTERN);
    let first = ui.d.tracker.position;
    assert!(first > 0 && first < 20);
    ui.click(PATTERN);
    ui.type_name();
    ui.key(Key::Enter);
    let p = &ui.d.tracker.project;
    assert_eq!(p.pattern(p.sequence()[first]).unwrap().label.name, "zå");
}
