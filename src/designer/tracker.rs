#[cfg(test)]
mod label_tests;
mod labels;
mod mixer;
mod routing;
mod timing;
mod view;
pub(super) use view::SIDE;
mod patches;
mod song;
use super::*;
use crate::keyboard::Keyboard;

use synthen::{
    cell::Cell,
    project::{Label, MASTER, Project, Track},
};

pub(super) struct Tracker {
    open: bool,
    project: Project,
    // The active graph lives in Designer.model, leaving its slot empty here.
    instruments: Vec<Option<Model>>,
    active: usize,
    label_editor: Option<labels::Editor>,
    shortening: Option<timing::Shortening>,
    label_click: Option<labels::Click>,
    search: Option<String>,
    rename: Option<String>,
    last_patch_click: Option<(usize, i32, std::time::Instant)>,
    patch_scroll: usize,
    position: usize,
    browse: Option<usize>,
    row: usize,
    col: usize,
    jump: usize,
    edit: bool,
    routing: routing::Routing,
    mixer: mixer::Mixer,
    playing: Option<usize>,
    octave: u8,
    voices: usize,
}

impl Default for Tracker {
    fn default() -> Self {
        let mut project = Project::new(48000, 125, 4, 64).unwrap();
        let patch = project.add_patch("Patch 01");
        for (i, rgb) in [
            [92, 233, 188],
            [129, 185, 255],
            [246, 196, 97],
            [202, 159, 255],
        ]
        .into_iter()
        .enumerate()
        {
            project
                .add_track(Track {
                    label: Label {
                        name: format!("Track {:02}", i + 1),
                        rgb,
                    },
                    patch,
                    destination: MASTER,
                })
                .unwrap();
        }
        let pattern = project.add_pattern(Label {
            name: "Pattern 01".into(),
            rgb: [92, 233, 188],
        });
        project.append(pattern).unwrap();
        Self {
            project,
            open: false,
            instruments: vec![None],
            active: 0,
            label_editor: None,
            shortening: None,
            label_click: None,
            search: None,
            rename: None,
            last_patch_click: None,
            patch_scroll: 0,
            position: 0,
            browse: None,
            row: 0,
            col: 0,
            jump: 1,
            edit: false,
            routing: Default::default(),
            mixer: Default::default(),
            playing: None,
            voices: 0,
            octave: 4,
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    New,
    Duplicate,
    Unique,
    Remove,
    Up,
    Down,
}

impl Tracker {
    fn arrange(&mut self, action: Action) {
        let p = &mut self.project;
        let pos = self.position;
        let id = p.sequence()[pos];
        let len = p.sequence().len();
        let number = p.patterns().len() + 1;
        match action {
            Action::New | Action::Duplicate => {
                let next = if matches!(action, Action::New) {
                    p.add_pattern(Label {
                        name: format!("Pattern {number:02}"),
                        rgb: p.tracks()[(number - 1) % 4].label.rgb,
                    })
                } else {
                    id
                };
                p.insert_position(pos + 1, next).unwrap();
                self.position += 1;
            }
            Action::Unique => {
                if p.sequence().iter().filter(|&&other| other == id).count() > 1 {
                    p.make_unique(pos).unwrap();
                }
            }
            Action::Remove => {
                p.remove_position(pos);
                self.position = pos.min(p.sequence().len() - 1);
            }
            Action::Up | Action::Down => {
                let target = if matches!(action, Action::Up) {
                    pos.saturating_sub(1)
                } else {
                    (pos + 1).min(len - 1)
                };
                p.swap_positions(pos, target);
                self.position = target;
            }
        }
    }
    fn visible_play_row(&self) -> Option<usize> {
        let row = self.playing?;
        let seq = self.project.sequence();
        (seq[row / self.project.rows()] == seq[self.position]).then_some(row % self.project.rows())
    }
    pub(super) fn select_relative(&mut self, delta: isize) {
        self.label_click = None;
        let position = if self.playing.is_some() && !self.edit {
            self.browse.get_or_insert(self.position)
        } else {
            &mut self.position
        };
        let sections = self.project.sections();
        let next = sections.partition_point(|s| s.start <= *position);
        let last = self.project.sequence().len() - 1;
        if delta > 0 && next > 0 && sections[next - 1].collapsed {
            if let Some(section) = sections.get(next) {
                *position = section.start;
            }
        } else {
            *position = position.saturating_add_signed(delta).min(last);
            let next = sections.partition_point(|s| s.start <= *position);
            if next > 0 && sections[next - 1].collapsed {
                *position = sections[next - 1].start;
            }
        }
    }

    fn cell(&self, track: usize, row: usize) -> Cell {
        self.project
            .pattern(self.project.sequence()[self.position])
            .unwrap()
            .column(track)
            .unwrap()[row]
    }

    pub(super) fn step(&mut self, by: i32) {
        self.row = (self.row as i32 + by).rem_euclid(self.project.rows() as i32) as usize;
    }
    fn write(&mut self, cell: Cell, bus: &Bus) -> Result<(), String> {
        let track = self.col / 3;
        if bus.playing_row().is_some() {
            bus.change(
                self.project.sequence()[self.position].index(),
                track,
                self.row,
                cell,
            )?;
        }
        let id = self.project.sequence()[self.position];
        *self.project.cell_mut(id, track, self.row).unwrap() = cell;
        self.step(self.jump as i32);
        Ok(())
    }

    fn play(&self, model: &Model, bus: &Bus, rate: u32) -> Result<(), String> {
        if bus.playing_row().is_some() {
            bus.stop();
            return Ok(());
        }
        let columns = self
            .project
            .patterns()
            .iter()
            .map(|pattern| std::array::from_fn(|t| pattern.column(t).unwrap().to_vec()))
            .collect();
        let sequence = self
            .project
            .sequence()
            .iter()
            .map(|id| id.index())
            .collect();
        let mut compiled = std::collections::HashMap::new();
        let mut pools = Vec::with_capacity(self.project.tracks().len());
        for track in self.project.tracks() {
            let i = track.patch.index();
            let pending = match compiled.entry(i) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let instrument = self.instruments[i].as_ref().unwrap_or(model);
                    let count = self
                        .project
                        .tracks()
                        .iter()
                        .filter(|t| t.patch == track.patch)
                        .count();
                    e.insert(instrument.build_pools(rate, count)?)
                }
            };
            pools.push(pending.pop().unwrap());
        }
        let mut lanes: Vec<_> = self.project.lanes().iter().map(|_| None).collect();
        let mut by_patch = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for (i, lane) in self.project.lanes().iter().enumerate() {
            if let Some(id) = lane.patch {
                by_patch.entry(id.index()).or_default().push(i);
            }
        }
        for (index, targets) in by_patch {
            let fx = self.instruments[index].as_ref().unwrap_or(model);
            let voices = fx.build_lanes(rate, targets.len())?;
            for (lane, voice) in targets.into_iter().zip(voices) {
                lanes[lane] = Some(voice);
            }
        }
        bus.set_mix(self.mix_settings());
        bus.play_routed(
            pools,
            columns,
            sequence,
            rate,
            self.project.bpm(),
            self.project.rows_per_beat(),
            &self.project,
            lanes,
        )
    }

    fn key(
        &mut self,
        key: Key,
        note: Option<u8>,
        model: &Model,
        bus: &Bus,
        rate: u32,
    ) -> Result<bool, String> {
        match key {
            Key::Space => self.play(model, bus, rate)?,
            Key::Escape => self.edit = !self.edit,
            Key::Up => self.step(-1),
            Key::Down => self.step(1),
            Key::PageUp | Key::PageDown => {
                let page = self.project.rows_per_beat() as usize * 4;
                self.row = if key == Key::PageUp {
                    self.row.saturating_sub(page)
                } else {
                    (self.row + page).min(self.project.rows() - 1)
                };
            }

            Key::NumPadMinus => self.jump = self.jump.saturating_sub(1),
            Key::NumPadPlus => self.jump = (self.jump + 1).min(self.max_jump()),
            Key::CapsLock if self.edit => self.write(Cell::OFF, bus)?,
            Key::Delete if self.edit => self.write(Cell::default(), bus)?,
            _ => {
                let mut cell = self.cell(self.col / 3, self.row);
                if self.edit
                    && !self.col.is_multiple_of(3)
                    && let Some(n) = hex(key)
                {
                    if cell.edit_nibble(self.col % 3 == 1, n) {
                        self.write(cell, bus)?;
                    }
                    return Ok(true);
                }
                if self.edit
                    && self.col.is_multiple_of(3)
                    && let Some(n) = note
                {
                    self.write(Cell::note(n, cell.velocity()).unwrap(), bus)?;
                }
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn hex(key: Key) -> Option<u8> {
    use Key::*;
    [
        Key0, Key1, Key2, Key3, Key4, Key5, Key6, Key7, Key8, Key9, A, B, C, D, E, F,
    ]
    .iter()
    .position(|k| *k == key)
    .map(|i| i as u8)
}

impl Designer {
    pub(super) fn tracker_dialog_open(&self) -> bool {
        self.tracker.label_editor.is_some() || self.tracker.shortening.is_some()
    }

    pub fn tracking(&self) -> bool {
        self.tracker.open
    }
    pub(in crate::designer) fn switch_view(&mut self, bus: &Bus, rate: u32) {
        if !self.tracking() {
            let index = self.tracker.project.tracks()[self.tracker.col / 3]
                .patch
                .index();
            if index != self.tracker.active
                && let Err(error) = self.activate_patch(index, bus, rate)
            {
                self.message = error;
                return;
            }
        }
        self.toggle_tracker(bus);
    }

    pub fn toggle_tracker(&mut self, bus: &Bus) {
        if self.tracking() {
            bus.stop();
        }
        self.tracker.search = None;
        self.tracker.rename = None;
        self.tracker.last_patch_click = None;
        self.tracker.label_click = None;
        self.tracker.label_editor = None;
        self.tracker.shortening = None;
        self.tracker.open = !self.tracker.open;
        self.cancel_mix_drag();
        self.tracker.playing = None;
        self.tracker.browse = None;
        self.drag = None;
        self.message.clear();
    }
    pub fn tracker_keys(&mut self, keys: &mut Keyboard, focused: bool, bus: &Bus, rate: u32) {
        let dialog = self.tracker_dialog_open();
        if focused && self.tracker.shortening.is_some() {
            if keys.pressed(Key::Escape) {
                self.tracker.shortening = None;
            }
        } else if focused && dialog {
            self.tracker.label_keys(keys);
        }
        let searching = self.tracker.search.is_some() || self.tracker.rename.is_some();
        if focused && searching {
            if self.tracker.rename.is_some() {
                self.tracker.rename_keys(keys);
            } else {
                self.search_keys(keys, bus, rate);
            }
        }
        keys.route(
            focused,
            |event| bus.send(event),
            |k, n| {
                if searching || dialog {
                    return true;
                }
                if k == Key::F2 {
                    self.switch_view(bus, rate);
                    return true;
                }
                if !self.tracking() {
                    return false;
                }
                self.message.clear();
                if k == Key::F4 {
                    self.toggle_routing();
                    return true;
                }
                if k == Key::F3 {
                    self.tracker.routing.open = false;
                    self.tracker.mixer.toggle();
                    return true;
                }
                if matches!(k, Key::Left | Key::Right) {
                    let col = (self.tracker.col + if k == Key::Left { 11 } else { 1 }) % 12;
                    if let Err(e) = self.select_column(col, bus, rate) {
                        self.message = e;
                    }
                    return true;
                }
                self.tracker
                    .key(k, n, &self.model, bus, rate)
                    .unwrap_or_else(|e| {
                        self.message = e;
                        true
                    })
            },
        );
        self.tracker.octave = keys.octave();
        self.tracker.playing = bus.playing_row();
        self.tracker
            .mixer
            .update(bus, self.tracker.playing.is_some());
        if !self.tracker.edit
            && let Some(row) = self.tracker.playing
        {
            self.tracker.position = row / self.tracker.project.rows();
        } else {
            self.tracker.browse = None;
        }
        self.tracker.voices = bus.track_voices.load(std::sync::atomic::Ordering::Relaxed);
    }
    fn song_file(&mut self, save: bool, bus: &Bus, rate: u32) -> Result<(), String> {
        let dialog = rfd::FileDialog::new().add_filter("Synthen song", &["json"]);
        bus.send(Event::ReleaseKeyboard);
        if save {
            if let Some(path) = dialog.set_file_name("song.json").save_file() {
                self.tracker.save(&path, &self.model)?;
                self.message = format!("Saved {}", path.display());
            }
        } else if let Some(path) = dialog.pick_file() {
            let (project, models) = Tracker::load(&path)?;
            self.install_song(project, models, bus, rate)?;
            self.message = format!("Opened {}", path.display());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keyboard::Input, preview::Transport, screen::Screen};
    use Key::*;

    // SPEC.md §2 – Första spelbara trackervyn
    #[test]
    fn switch_view_in_key_order() {
        let mut d = Designer::default();
        let mut k = Keyboard::default();
        let bus = Bus::new();
        press(&mut d, &mut k, &bus, &[F2, Escape, Z, F2]);
        assert!(!d.tracking());
        assert_eq!(d.tracker.cell(0, 0), Cell::note(49, 128).unwrap());
        press(&mut d, &mut k, &bus, &[F2, Escape]);
        assert!(d.tracking() && !d.tracker.edit);
    }
    // SPEC.md §2 – Redigerbar låtsekvens, Projektvyn
    #[test]
    fn arrange_shared_patterns_and_reload() {
        let mut t = Tracker::default();
        let bus = Bus::new();
        t.arrange(Action::Remove);
        let first = t.project.sequence()[0];
        t.arrange(Action::Duplicate);
        assert_eq!(t.position, 1);
        t.write(Cell::OFF, &bus).unwrap();
        assert_eq!(
            t.project.pattern(first).unwrap().column(0).unwrap()[0],
            Cell::OFF
        );
        t.arrange(Action::Unique);
        let second = t.project.sequence()[1];
        assert_ne!(first, second);
        assert_eq!(t.cell(0, 0), Cell::OFF);
        t.row = 0;
        t.write(Cell::default(), &bus).unwrap();
        t.arrange(Action::Up);
        assert_eq!(t.position, 0);
        assert_eq!(t.project.sequence(), &[second, first]);
        t.arrange(Action::New);
        assert_eq!(t.cell(0, 0), Cell::default());
        t.arrange(Action::Down);
        assert_eq!(t.position, 2);
        t.arrange(Action::Remove);
        assert_eq!(t.position, 1);
        t.arrange(Action::Duplicate);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sequence.json");
        t.save(&path, &Designer::default().model).unwrap();
        let (p, _) = Tracker::load(&path).unwrap();
        assert_eq!(p.sequence(), &[second, first, first]);
        assert_eq!(p.pattern(first).unwrap().column(0).unwrap()[0], Cell::OFF);
        assert_eq!(
            p.pattern(second).unwrap().column(0).unwrap()[0],
            Cell::default()
        );
    }
    // SPEC.md §2 – Redigerbar låtsekvens
    #[test]
    fn sequence_clicks_and_playback_follow() {
        let mut d = Designer::default();
        let mut k = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.viewport(1280, 800, [1.; 2], [0.; 2]);
        let click = |d: &mut Designer, k: &mut Keyboard, x, y| {
            d.mouse = [x, y];
            d.tracker_click(&bus, 48000, k).unwrap();
        };
        click(&mut d, &mut k, 20., 440.);
        click(&mut d, &mut k, 105., 440.);
        assert_eq!(d.tracker.position, 2);
        press(&mut d, &mut k, &bus, &[Space]);
        assert_eq!(d.tracker.position, 0);
        click(&mut d, &mut k, 20., 440.);
        assert_eq!(d.tracker.project.sequence().len(), 3);
        press(&mut d, &mut k, &bus, &[Escape]);
        click(&mut d, &mut k, 20., 170.);
        assert_eq!(d.tracker.position, 1);
        assert_eq!(bus.playing_row(), Some(0));
        assert_eq!(d.tracker.visible_play_row(), None);
        d.tracker.playing = Some(133);
        assert_eq!(d.tracker.visible_play_row(), Some(5));
    }

    // SPEC.md §2 – Patchpool i trackern
    #[test]
    fn copied_instruments_are_independent_and_play_in_track_order() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.model.nodes[0].values[1] = 0.3;
        d.create_patch(true, &bus, 48000).unwrap();
        assert_eq!(d.model.nodes[0].values[1], 0.3);
        d.model.nodes[0].values[2] = 1.;
        let saw = d.model.clone();
        d.select_column(3, &bus, 48000).unwrap();
        let sine = d.model.clone();
        assert_eq!(sine.nodes[0].values[2], 0.);
        d.select_column(6, &bus, 48000).unwrap();
        d.choose_patch(1, &bus, 48000).unwrap();
        assert_eq!(d.model, saw);
        let id = d.tracker.project.sequence()[0];
        let mut reference = Vec::new();
        for (i, m) in [&saw, &sine, &saw, &sine].into_iter().enumerate() {
            let cell = Cell::note(49 + i as u8 * 3, 64).unwrap();
            *d.tracker.project.cell_mut(id, i, 0).unwrap() = cell;
            let mut voice = m.build(48000).unwrap();
            voice.row(cell);
            reference.push(voice);
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pool.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        d.install_song(p, models, &bus, 48000).unwrap();
        assert_eq!(d.model, saw);
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        let mut live = d.model.build(48000).unwrap();
        let mut stereo = [0f32; 512];
        bus.render_with_transport(&mut live, &mut stereo, 2, &mut Transport::default());
        for frame in stereo.as_chunks::<2>().0 {
            let mut expected = [0.; 2];
            for v in &mut reference {
                let [l, r] = v.sample();
                expected[0] += l;
                expected[1] += r;
            }
            assert_eq!(frame, &expected);
        }
    }

    // SPEC.md §2 – Patchpool i trackern
    #[test]
    fn switching_preview_discards_old_notes_and_targets_keyboard_track() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        d.toggle_tracker(&bus);
        let mut live = d.model.build(48000).unwrap();
        let mut stereo = [0f32; 64];
        press(&mut d, &mut keys, &bus, &[Z]);
        d.create_patch(false, &bus, 48000).unwrap();
        bus.render(&mut live, &mut stereo, 2);
        assert_eq!(live.active(), 0);
        press(&mut d, &mut keys, &bus, &[Right, Right, Right, Z]);
        assert_eq!(d.tracker.active, 0);
        bus.render(&mut live, &mut stereo, 2);
        assert!(stereo.iter().any(|&v| v != 0.));
        d.select_column(0, &bus, 48000).unwrap();
        bus.render(&mut live, &mut stereo, 2);
        assert_eq!(live.active(), 0);
    }

    // SPEC.md §4 – Routing i trackern och Renderingsordning per sample
    #[test]
    fn fx_edit_returns_to_track_and_plays_the_edited_master() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut k = Keyboard::default();
        d.viewport(1120, 690, [1.; 2], [0.; 2]);
        d.toggle_tracker(&bus);
        press(&mut d, &mut k, &bus, &[Key::F4]);
        let click = |d: &mut Designer, x: f32, y: f32, right: bool| {
            d.mouse = [x, y];
            assert!(d.routing_input(!right, right, &bus, 48000));
        };
        let instrument = d.tracker.project.tracks()[0].patch;
        click(&mut d, 650., 132., false);
        let fx = d.tracker.project.lanes()[0].patch.unwrap();
        assert_ne!(fx, instrument);
        click(&mut d, 590., 440., false);
        click(&mut d, 575., 210., true);
        click(&mut d, 800., 192., false);
        assert_eq!(d.tracker.project.lanes()[1].patch, Some(fx));
        click(&mut d, 575., 210., false);
        assert_eq!(d.tracker.project.lanes()[1].patch, None);
        click(&mut d, 700., 132., false);
        assert!(!d.tracking());
        assert_eq!(d.tracker.active, fx.index());
        d.model
            .set_code(
                0,
                "in l; in r; out left; out right; left=0.25; right=-0.125;",
            )
            .unwrap();
        press(&mut d, &mut k, &bus, &[Key::F2]);
        assert!(d.tracking() && d.tracker.routing.open);
        assert_eq!(d.tracker.active, instrument.index());
        assert_eq!(d.tracker.project.tracks()[0].patch, instrument);
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        click(&mut d, 575., 155., false);
        assert_eq!(d.tracker.project.lanes()[0].patch, Some(fx));
        let mut audio = [0f32; 4];
        bus.render(&mut d.model.build(48000).unwrap(), &mut audio, 2);
        assert_eq!(audio, [0.25, -0.125, 0.25, -0.125]);
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn routing_clicks_wrap_lock_during_playback_and_return_to_mixer() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut k = Keyboard::default();
        d.viewport(1120, 690, [1.; 2], [0.; 2]);
        d.toggle_tracker(&bus);
        press(&mut d, &mut k, &bus, &[Key::F3, Key::F4]);
        assert!(d.tracker.routing.open);
        let hit = |d: &mut Designer, x: f32, y: f32, right: bool| {
            d.mouse = [x, y];
            assert!(d.routing_input(!right, right, &bus, 48000));
        };
        hit(&mut d, 590., 440., false);
        hit(&mut d, 590., 440., false);
        hit(&mut d, 420., 140., true);
        assert_eq!(d.tracker.project.tracks()[0].destination.index(), 2);
        hit(&mut d, 420., 140., false);
        assert_eq!(d.tracker.project.tracks()[0].destination, MASTER);
        hit(&mut d, 800., 245., false);
        assert_eq!(d.tracker.project.lanes()[2].destination.unwrap().index(), 1);
        hit(&mut d, 800., 140., true);
        assert_eq!(d.tracker.project.lanes()[0].destination, None);
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        hit(&mut d, 590., 440., false);
        hit(&mut d, 420., 140., false);
        assert_eq!(d.tracker.project.lanes().len(), 3);
        assert_eq!(d.tracker.project.tracks()[0].destination, MASTER);
        press(&mut d, &mut k, &bus, &[Key::F4]);
        assert!(!d.tracker.routing.open && d.tracker.mixer.open);
        assert_eq!(bus.playing_row(), Some(0));
    }

    // SPEC.md §4 – Routing i trackern och §2 – Spårmixer
    #[test]
    fn routing_tabs_release_drags_and_page_destinations() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.viewport(1120, 690, [1.; 2], [0.; 2]);
        d.toggle_tracker(&bus);
        let input = |d: &mut Designer, x: f32, y: f32, left: bool| {
            d.mouse = [x, y];
            d.left = left;
            assert!(
                d.routing_input(left, false, &bus, 48000)
                    || d.mix_input(left, false, &bus, 48000).unwrap()
            );
        };
        input(&mut d, 202., 492., true);
        for _ in 0..6 {
            input(&mut d, 590., 440., true);
        }
        input(&mut d, 800., 356., true);
        assert_eq!(d.tracker.project.lanes()[6].destination.unwrap().index(), 1);
        input(&mut d, 42., 492., true);
        assert!(d.tracker.mixer.open && !d.tracker.routing.open);
        input(&mut d, 209., 268., true);
        input(&mut d, 209., 492., false);
        input(&mut d, 209., 180., false);
        assert_eq!(d.tracker.project.track_mix(0).unwrap().volume, 0);
    }

    // SPEC.md §2 – Spårmixer
    #[test]
    fn mixer_switch_and_drag_preserve_cursor_and_transport() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut k = Keyboard::default();
        d.viewport(1120, 690, [1.; 2], [0.; 2]);
        d.toggle_tracker(&bus);
        d.tracker.row = 7;
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        press(&mut d, &mut k, &bus, &[Key::F3]);
        assert!(d.tracker.mixer.open);
        let mut mouse = |x: f32, y: f32, click: bool, left: bool, right: bool| {
            d.mouse = [x, y];
            d.left = left;
            assert!(d.mix_input(click, right, &bus, 48000).unwrap());
            d.tracker.project.track_mix(0).unwrap()
        };
        assert_eq!(mouse(209., 268., true, true, false).volume, 64);
        assert_eq!(mouse(209., 430., false, false, false).volume, 0);
        assert_eq!(mouse(209., 268., false, false, true).volume, 128);
        assert_eq!(mouse(182., 408., true, true, false).pan, -128);
        assert_eq!(mouse(328., 408., false, true, false).pan, 128);
        assert_eq!(mouse(328., 408., false, false, true).pan, 0);
        assert!(mouse(204., 451., true, true, false).mute);
        mouse(204., 451., false, false, false);
        assert!(mouse(290., 451., true, true, false).solo);
        mouse(290., 451., false, false, false);
        mouse(52., 493., true, true, false);
        assert!(!d.tracker.mixer.open);
        assert_eq!(d.tracker.row, 7);
        assert_eq!(bus.playing_row(), Some(0));
        assert_eq!(d.tracker.project.track_mix(1).unwrap(), Default::default());
    }

    fn press(d: &mut Designer, k: &mut Keyboard, bus: &Bus, keys: &[Key]) {
        for &key in keys {
            k.inject(&[Input::Key(key, true), Input::Key(key, false)]);
        }
        d.tracker_keys(k, true, bus, 48000);
    }

    // SPEC.md §2 – Navigering och edit mode
    #[test]
    fn page_navigation_clamps_without_changing_pattern_or_column() {
        let mut d = Designer::default();
        let mut keys = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.tracker.arrange(Action::New);
        for edit in [false, true] {
            d.tracker.edit = edit;
            d.tracker.col = 4;
            for (from, key, to) in [
                (0, PageUp, 0),
                (7, PageUp, 0),
                (28, PageUp, 12),
                (12, PageDown, 28),
                (58, PageDown, 63),
                (63, PageDown, 63),
                (63, Down, 0),
                (0, Up, 63),
            ] {
                d.tracker.row = from;
                press(&mut d, &mut keys, &bus, &[key]);
                assert_eq!(
                    (d.tracker.position, d.tracker.col, d.tracker.row),
                    (1, 4, to)
                );
            }
        }
    }

    // SPEC.md §2 – Velocity i patterneditorn, Navigering och edit mode
    #[test]
    fn edit_and_preview_follow_cursor_not_keyboard_repeats() {
        let mut d = Designer::default();
        let mut k = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        press(&mut d, &mut k, &bus, &[Z, PageDown, PageUp, Left, Right]);
        assert_eq!(d.tracker.row, 0);
        assert_eq!(d.tracker.cell(0, 0), Cell::default());
        press(&mut d, &mut k, &bus, &[Escape, Up, Z]);
        assert_eq!(d.tracker.row, 0);
        assert_eq!(d.tracker.cell(0, 63), Cell::note(49, 128).unwrap());
        press(&mut d, &mut k, &bus, &[Up, NumPadMinus, Right, Key8]);
        assert_eq!(d.tracker.cell(0, 63).velocity(), 0);
        press(
            &mut d,
            &mut k,
            &bus,
            &[Key2, Right, F, Left, NumPadPlus, Key8],
        );
        assert_eq!(d.tracker.cell(0, 63).velocity(), 0x2f);
        assert_eq!(d.tracker.row, 63);
        press(&mut d, &mut k, &bus, &[Key4]);
        assert_eq!(d.tracker.cell(0, 63).velocity(), 0x4f);
        assert_eq!((d.tracker.row, d.tracker.col), (0, 1));
        press(&mut d, &mut k, &bus, &[Left, CapsLock]);
        assert_eq!(d.tracker.cell(0, 0), Cell::OFF);
        k.inject(&[Input::Key(Key::X, true), Input::Key(Key::X, true)]);
        d.tracker_keys(&mut k, true, &bus, 48000);
        assert_eq!(d.tracker.row, 2);
        assert!(k.held(51));
        press(&mut d, &mut k, &bus, &[Up, Delete]);
        assert_eq!(d.tracker.cell(0, 1), Cell::default());
    }

    // SPEC.md §2 – Första spelbara trackervyn, Velocity i patterneditorn
    #[test]
    fn tracker_click_and_velocity_take_precedence_over_piano() {
        let mut d = Designer::default();
        let mut keys = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.viewport(1280, 800, [1.; 2], [0.; 2]);
        d.mouse = [212. + 217. + 108. - 48., 120. + 3. * 22. + 6.];
        d.tracker_click(&bus, 48000, &mut keys).unwrap();
        press(
            &mut d,
            &mut keys,
            &bus,
            &[Escape, NumPadMinus, Z, Right, Right],
        );
        keys.inject(&[Input::Key(Key::C, true)]);
        d.tracker_keys(&mut keys, true, &bus, 48000);
        assert_eq!(d.tracker.cell(1, 3), Cell::note(49, 12).unwrap());
        assert!(!keys.held(53));
    }

    // SPEC.md §2 – Första spelbara trackervyn, Noter och velocity
    #[test]
    fn four_columns_play_the_open_patch_and_survive_song_reload() {
        let mut d = Designer::default();
        let mut keys = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.model.nodes[0].values[1] = 0.5;
        d.tracker.project.set_bpm(137);
        let id = d.tracker.project.sequence()[0];
        for track in 0..4 {
            *d.tracker.project.cell_mut(id, track, 0).unwrap() =
                Cell::note(49 + track as u8, 64).unwrap();
            *d.tracker.project.cell_mut(id, track, 1).unwrap() = Cell::OFF;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (p, mut models) = Tracker::load(&path).unwrap();
        let m = models.remove(0);
        assert_eq!(m, d.model);
        assert_eq!(p.bpm(), 137);
        assert_eq!(
            p.pattern(p.sequence()[0]).unwrap().column(3).unwrap()[0],
            Cell::note(52, 64).unwrap()
        );
        let mut live = m.build(48000).unwrap();
        let mut player = Transport::default();
        press(&mut d, &mut keys, &bus, &[Space]);
        let mut stereo = [0f32; 256];
        bus.render_with_transport(&mut live, &mut stereo, 2, &mut player);
        let mut reference = m.build_pools(48000, 4).unwrap();
        for (i, pool) in reference.iter_mut().enumerate() {
            pool.row(d.tracker.cell(i, 0));
        }
        for &frame in stereo.as_chunks::<2>().0 {
            let mut sum = [0.; 2];
            for pool in &mut reference {
                let [l, r] = pool.sample();
                sum[0] += l;
                sum[1] += r;
            }
            assert_eq!(frame, sum);
        }
        assert!(stereo.iter().any(|&v| v != 0.));
        d.draw(&mut Screen::new(vec![0.; 640]));
        d.toggle_tracker(&bus);
        assert!(bus.playing_row().is_none());
        bus.render_with_transport(&mut live, &mut stereo, 2, &mut player);
        assert_eq!(stereo, [0.; 256]);
    }
}
