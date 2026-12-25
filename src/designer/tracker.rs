mod view;
use super::*;
use crate::keyboard::Keyboard;
use std::path::Path;
use synthen::{
    cell::Cell,
    project::{Label, MASTER, Project, Track},
};

pub(super) struct Tracker {
    open: bool,
    project: Project,
    position: usize,
    row: usize,
    col: usize,
    jump: usize,
    edit: bool,
    playing: Option<usize>,
    octave: u8,
    voices: usize,
}

impl Default for Tracker {
    fn default() -> Self {
        let mut project = Project::new(48000, 125, 4, 64).unwrap();
        let patch = project.add_patch("Current patch");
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
            position: 0,
            row: 0,
            col: 0,
            jump: 1,
            edit: false,
            playing: None,
            voices: 0,
            octave: 4,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Song<P, M> {
    version: u32,
    project: P,
    instrument: M,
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
                    let copy = p.make_unique(pos).unwrap();
                    let label = p.pattern_label_mut(copy).unwrap();
                    if label.name == format!("Pattern {:02}", id.index() + 1) {
                        label.name = format!("Pattern {number:02}");
                    }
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
        (seq[row / 64] == seq[self.position]).then_some(row % 64)
    }
    pub(super) fn select_relative(&mut self, delta: isize) {
        self.position = self
            .position
            .saturating_add_signed(delta)
            .min(self.project.sequence().len() - 1);
    }

    fn save(&self, path: &Path, model: &Model) -> Result<(), String> {
        let data = serde_json::to_vec_pretty(&Song {
            version: 1,
            project: &self.project,
            instrument: model,
        })
        .map_err(|e| e.to_string())?;
        Model::write_document(path, &data)
    }

    fn load(path: &Path) -> Result<(Project, Model), String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let song: Song<Project, Model> =
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let p = song.project;
        if song.version != 1
            || p.rows_per_beat() != 4
            || !(30..=300).contains(&p.bpm())
            || p.sequence().is_empty()
            || p.tracks().len() != 4
            || p.pattern(p.sequence()[0]).unwrap().column(0).unwrap().len() != 64
            || !p
                .tracks()
                .iter()
                .all(|t| t.patch == p.tracks()[0].patch && t.destination == MASTER)
        {
            return Err("Unsupported tracker layout".into());
        }
        Ok((p, song.instrument.restore()?))
    }

    fn cell(&self, track: usize, row: usize) -> Cell {
        self.project
            .pattern(self.project.sequence()[self.position])
            .unwrap()
            .column(track)
            .unwrap()[row]
    }

    pub(super) fn step(&mut self, by: i32) {
        self.row = (self.row as i32 + by).rem_euclid(64) as usize;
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
            .map(|pattern| std::array::from_fn(|t| pattern.column(t).unwrap().try_into().unwrap()))
            .collect();
        let sequence = self
            .project
            .sequence()
            .iter()
            .map(|id| id.index())
            .collect();
        let pools = model.build_pools(rate, 4)?;
        bus.play(pools, columns, sequence, rate, self.project.bpm())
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
            Key::PageUp => self.step(-16),
            Key::PageDown => self.step(16),
            Key::Left => self.col = (self.col + 11) % 12,
            Key::Right => self.col = (self.col + 1) % 12,
            Key::NumPadMinus => self.jump = self.jump.saturating_sub(1),
            Key::NumPadPlus => self.jump = (self.jump + 1).min(63),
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
    pub fn tracking(&self) -> bool {
        self.tracker.open
    }
    pub fn toggle_tracker(&mut self, bus: &Bus) {
        if self.tracking() {
            bus.stop();
        }
        self.tracker.open = !self.tracker.open;
        self.tracker.playing = None;
        self.drag = None;
        self.pick = None;
        self.message.clear();
    }
    pub fn tracker_keys(&mut self, keys: &mut Keyboard, focused: bool, bus: &Bus, rate: u32) {
        keys.route(
            focused,
            |event| bus.send(event),
            |k, n| {
                if k == Key::F2 {
                    self.toggle_tracker(bus);
                    return true;
                }
                if !self.tracking() {
                    return false;
                }
                self.message.clear();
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
        if !self.tracker.edit
            && let Some(row) = self.tracker.playing
        {
            self.tracker.position = row / 64;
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
            let (project, model) = Tracker::load(&path)?;
            self.replace(model, bus, rate)?;
            bus.stop();
            self.tracker = Tracker {
                open: true,
                project,
                ..Default::default()
            };
            self.scope = None;
            self.panel = false;
            self.parents.clear();
            self.views = Default::default();
            self.library.clear_projects();
            self.marked = Default::default();
            self.selected = None;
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

    fn press(d: &mut Designer, k: &mut Keyboard, bus: &Bus, keys: &[Key]) {
        for &key in keys {
            k.inject(&[Input::Key(key, true), Input::Key(key, false)]);
        }
        d.tracker_keys(k, true, bus, 48000);
    }

    // SPEC.md §2 – Velocity i patterneditorn, Navigering och edit mode
    #[test]
    fn edit_and_preview_follow_cursor_not_keyboard_repeats() {
        let mut d = Designer::default();
        let mut k = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        press(&mut d, &mut k, &bus, &[Z, PageUp, PageDown, Left, Right]);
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
        let (p, m) = Tracker::load(&path).unwrap();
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
