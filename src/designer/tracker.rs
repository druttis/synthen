#[cfg(test)]
mod benchmark;
#[cfg(test)]
mod label_tests;
mod labels;
pub(super) mod settings;
mod timing;
mod toolbar;
mod tracks;
mod view;
pub(super) use view::SIDE;
mod export;
mod export_dialog;
mod patches;
pub use export::export_cli;
mod signals;
mod song;
use super::*;
use crate::keyboard::Keyboard;

use synthen::{
    cell::Cell,
    project::{Label, MASTER, Project, Track},
};

pub(super) struct Tracker {
    open: bool,
    pub(in crate::designer) project: Project,
    // The active graph lives in Designer.model, leaving its slot empty here.
    pub(super) instruments: Vec<Option<Model>>,
    pub(super) active: usize,
    label_editor: Option<labels::Editor>,
    shortening: Option<timing::Shortening>,
    label_click: Option<labels::Click>,
    search: Option<String>,
    rename: Option<String>,
    last_patch_click: Option<(usize, i32, std::time::Instant)>,
    patch_scroll: usize,
    track_scroll: usize,
    export_requested: bool,
    export_dialog: Option<export_dialog::Dialog>,
    track_menu: Option<tracks::Menu>,
    position: usize,
    browse: Option<usize>,
    row: usize,
    col: usize,
    jump: usize,
    edit: bool,
    remove_patch: Option<usize>,
    pub(in crate::designer) editing_fx: bool,
    playing: Option<usize>,
    octave: u8,
    voices: usize,
}

impl Default for Tracker {
    fn default() -> Self {
        let mut project = Project::new(48000, 125, 4, 64).unwrap();
        let patch = project.add_patch("Patch 01");
        project
            .add_track(Track {
                label: Label {
                    name: "Track 01".into(),
                    rgb: [92, 233, 188],
                },
                patch,
                destination: MASTER,
            })
            .unwrap();
        let pattern = project.add_pattern(Label {
            name: "Pattern 01".into(),
            rgb: [92, 233, 188],
        });
        project.append(pattern).unwrap();
        let master = project.add_patch("Master");
        project.configure_lane(MASTER, Some(master), None).unwrap();
        project.enable_shared_fx();
        Self {
            project,
            open: false,
            instruments: vec![None, Some(Model::new_fx().expect("valid FX template"))],
            active: 0,
            label_editor: None,
            shortening: None,
            label_click: None,
            search: None,
            rename: None,
            last_patch_click: None,
            patch_scroll: 0,
            track_scroll: 0,
            export_requested: false,
            export_dialog: None,
            track_menu: None,
            position: 0,
            browse: None,
            row: 0,
            col: 0,
            jump: 1,
            edit: false,
            remove_patch: None,
            editing_fx: false,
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
    // The last patch slot is reserved for the song's FX graph.
    pub(in crate::designer) fn fx_patch(&self) -> usize {
        self.project.lanes()[MASTER.index()]
            .patch
            .expect("song FX")
            .index()
    }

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
                        rgb: p.tracks()[(number - 1) % p.tracks().len()].label.rgb,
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
        self.write_cell(cell, bus)?;
        self.step(self.jump as i32);
        Ok(())
    }

    fn write_cell(&mut self, cell: Cell, bus: &Bus) -> Result<(), String> {
        let track = self.col / 3;
        if !cell.matches_track(self.project.is_value(track)) {
            return Err("Cell does not match track type".into());
        }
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
        Ok(())
    }

    pub(super) fn active_index(&self) -> usize {
        self.active
    }
    pub(super) fn active_is_fx(&self) -> bool {
        self.project
            .routing_patches()
            .flatten()
            .any(|id| id.index() == self.active)
    }
    pub(super) fn active_is_instrument(&self) -> bool {
        self.project.tracks()[self.col / 3].patch.index() == self.active
    }

    fn fx_voices(
        &self,
        model: &Model,
        rate: u32,
    ) -> Result<Vec<Option<synthen::vm::Voice>>, String> {
        self.fx_voices_with(model, rate, &[])
    }

    fn fx_voices_with(
        &self,
        model: &Model,
        rate: u32,
        replacements: &[(usize, Model)],
    ) -> Result<Vec<Option<synthen::vm::Voice>>, String> {
        let mut lanes = Vec::new();
        let mut by_patch = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for (i, patch) in self.project.routing_patches().enumerate() {
            lanes.push(None);
            if let Some(id) = patch {
                by_patch.entry(id.index()).or_default().push(i);
            }
        }
        for (index, targets) in by_patch {
            let fx = replacements
                .iter()
                .find(|(id, _)| *id == index)
                .map(|(_, m)| m)
                .or(self.instruments[index].as_ref())
                .unwrap_or(model);
            fx.graph_for_fx()?.validate_fx()?;
            let voices = fx.build_lanes(rate, targets.len())?;
            for (lane, voice) in targets.into_iter().zip(voices) {
                lanes[lane] = Some(voice);
            }
        }
        Ok(lanes)
    }

    pub(super) fn sync_transport(&mut self, bus: &Bus) {
        self.playing = bus.playing_row();
    }
    pub(super) fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    fn voices_per_track(&self) -> usize {
        if self.project.voice_management() {
            model::PREVIEW_VOICES
        } else {
            1
        }
    }

    fn patch_voices(&self, index: usize, model: &Model) -> Result<usize, String> {
        let mut value = None;
        for (i, track) in self.project.tracks().iter().enumerate() {
            if track.patch.index() == index {
                let mode = self.project.is_value(i);
                if value.is_some_and(|v| v != mode) {
                    return Err("Note and Value tracks need separate patches".into());
                }
                value = Some(mode);
            }
        }
        let value = value.unwrap_or(false);
        model.validate_track(value)?;
        Ok(if value { 1 } else { self.voices_per_track() })
    }

    fn build_replacement(
        &self,
        index: usize,
        model: &Model,
        rate: u32,
    ) -> Result<(Vec<synthen::live::Pool>, Vec<synthen::vm::Voice>), String> {
        let id = self.project.patch_id(index).ok_or("Missing patch")?;
        let tracks = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.patch == id)
            .count();
        let lanes = self
            .project
            .routing_patches()
            .filter(|&patch| patch == Some(id))
            .count();
        let pools = if tracks == 0 {
            Vec::new()
        } else {
            model.build_pools(rate, tracks, self.patch_voices(index, model)?)?
        };
        let fx = if lanes == 0 {
            Vec::new()
        } else {
            model.graph_for_fx()?.validate_fx()?;
            model.build_lanes(rate, lanes)?
        };
        Ok((pools, fx))
    }

    pub(super) fn play(&self, model: &Model, bus: &Bus) -> Result<(), String> {
        let rate = self.project.sample_rate();
        if bus.playing_row().is_some() {
            bus.stop();
            return Ok(());
        }
        let columns = self
            .project
            .patterns()
            .iter()
            .map(|pattern| {
                (0..self.project.tracks().len())
                    .map(|t| pattern.column(t).unwrap().to_vec())
                    .collect()
            })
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
                    e.insert(instrument.build_pools(
                        rate,
                        count,
                        self.patch_voices(i, instrument)?,
                    )?)
                }
            };
            pools.push(pending.pop().unwrap());
        }
        let lanes = self.fx_voices(model, rate)?;
        if self.project.needs_preview_routing() {
            bus.set_preview_fx_at_rate(
                &self.project,
                self.col / 3,
                self.fx_voices(model, rate)?,
                rate,
            )?;
        }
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
    ) -> Result<bool, String> {
        match key {
            Key::Space => self.play(model, bus)?,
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
                if self.project.is_value(self.col / 3) {
                    if self.edit
                        && let Some(digit) = hex(key).filter(|&n| n < 10)
                    {
                        let position = self.col % 3;
                        let base = match cell.code() {
                            1..=129 => cell.code() - 1,
                            _ => 0,
                        };
                        let scale = [100u16, 10, 1][position];
                        let old = u16::from(base);
                        let next = old - (old / scale % 10) * scale + u16::from(digit) * scale;
                        if next > 128 {
                            return Err("Value must be 000 to 128".into());
                        }
                        self.write_cell(Cell::value(next as u8).unwrap(), bus)?;
                        if position == 2 {
                            self.col -= 2;
                            self.step(self.jump as i32);
                        } else {
                            self.col += 1;
                        }
                        return Ok(true);
                    }
                    return Ok(note.is_some());
                }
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
    pub fn fallback(&mut self, bus: &Bus) -> Result<(), String> {
        let t = &self.tracker;
        let instrument = t.project.tracks()[t.col / 3].patch.index();
        let model = t.instruments[instrument].as_ref().unwrap_or(&self.model);
        let rate = self.song_rate();
        bus.edit(Edit::Replace(model.build(rate)?))?;
        self.refresh_preview_fx(bus, rate)
    }

    pub(crate) fn refresh_preview_fx(&self, bus: &Bus, rate: u32) -> Result<(), String> {
        let t = &self.tracker;
        bus.select_preview_track(t.col / 3);
        if !t.project.needs_preview_routing() {
            return bus.clear_preview_fx();
        }
        bus.set_preview_fx_at_rate(&t.project, t.col / 3, t.fx_voices(&self.model, rate)?, rate)
    }

    pub(super) fn tracker_dialog_open(&self) -> bool {
        self.tracker.export_dialog.is_some()
            || self.tracker.track_menu.is_some()
            || self.tracker.remove_patch.is_some()
            || self.tracker.label_editor.is_some()
            || self.tracker.shortening.is_some()
    }

    pub fn tracking(&self) -> bool {
        self.tracker.open
    }
    pub(in crate::designer) fn switch_view(&mut self, bus: &Bus, rate: u32) {
        if !self.tracking() {
            let index = self.tracker.project.tracks()[self.tracker.col / 3]
                .patch
                .index();
            if self.tracker.editing_fx {
                self.swap_graph(index);
                self.tracker.editing_fx = false;
            } else if index != self.tracker.active
                && let Err(error) = self.activate_patch(index, bus, rate)
            {
                self.message = error;
                return;
            }
        }
        self.toggle_tracker(bus);
    }

    pub fn toggle_tracker(&mut self, bus: &Bus) {
        self.blur_dialogs();
        self.last_node_click = None;
        self.tracker.search = None;
        self.tracker.rename = None;
        self.tracker.last_patch_click = None;
        self.tracker.label_click = None;
        self.tracker.label_editor = None;
        self.tracker.shortening = None;
        self.tracker.open = !self.tracker.open;
        if !self.tracking() {
            if self.library.uninitialized() {
                self.viewport_view = View::home(self.canvas.width);
            }
            self.refresh_panel();
        }

        self.tracker.sync_transport(bus);
        self.tracker.browse = None;
        self.drag = None;
        self.message.clear();
    }
    pub fn tracker_keys(&mut self, keys: &mut Keyboard, focused: bool, bus: &Bus, rate: u32) {
        self.route_tracker_keys(keys, focused, bus, rate, Self::export_dialog);
    }

    fn route_tracker_keys(
        &mut self,
        keys: &mut Keyboard,
        focused: bool,
        bus: &Bus,
        rate: u32,
        export: impl FnOnce(&mut Self) -> Result<(), String>,
    ) {
        let dialog = self.tracker_dialog_open();
        if focused && self.tracker.export_dialog.is_some() {
            self.export_keys(keys);
        } else if focused && self.tracker.track_menu.is_some() {
            if let Err(e) = self.track_menu_keys(keys, bus, rate) {
                self.message = e;
            }
        } else if focused && let Some(id) = self.tracker.remove_patch {
            if keys.pressed(Key::Escape) {
                self.tracker.remove_patch = None;
            } else if keys.pressed(Key::Enter) {
                self.tracker.remove_patch = None;
                if let Err(e) = self.delete_patch(id, bus, rate) {
                    self.message = e;
                }
            }
        } else if focused && self.tracker.shortening.is_some() {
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
        let mut export_requested = std::mem::take(&mut self.tracker.export_requested);
        keys.route(
            focused,
            |event| bus.send(event),
            |k, n, ctrl, shift| {
                if searching || dialog || export_requested || self.tracker.track_menu.is_some() {
                    return true;
                }
                if k == Key::F2 {
                    if self.settings.open {
                        self.settings.open = false;
                        self.message.clear();
                    } else {
                        self.switch_view(bus, rate);
                    }
                    return true;
                }
                if k == Key::F4 {
                    self.open_fx(bus, rate);
                    return true;
                }
                if k == Key::F5 {
                    self.message.clear();
                    if let Err(e) = self.tracker.play(&self.model, bus) {
                        self.message = e;
                    }
                    return true;
                }
                if self.settings.open || !self.tracking() {
                    return false;
                }
                self.message.clear();
                if ctrl && k == Key::T {
                    if let Err(e) = self.track_command(shift, bus, rate) {
                        self.message = e;
                    }
                    return true;
                }
                if k == Key::F6 {
                    export_requested = true;
                    return true;
                }
                let tab = k == Key::Tab && !ctrl;
                if tab || matches!(k, Key::Left | Key::Right) {
                    let cols = self.tracker.project.tracks().len() * 3;
                    let step = if tab { 3 } else { 1 };
                    let back = k == Key::Left || (tab && shift);
                    let col = (self.tracker.col + if back { cols - step } else { step }) % cols;
                    if let Err(e) = self.select_column(col, bus, rate) {
                        self.message = e;
                    }
                    return true;
                }
                self.tracker
                    .key(k, n, &self.model, bus)
                    .unwrap_or_else(|e| {
                        self.message = e;
                        true
                    })
            },
        );
        // Native dialogs pump window messages. Let route release its borrow
        // before a keyboard callback can run, then discard dialog keystrokes.
        if export_requested {
            bus.send(Event::ReleaseKeyboard);
            if let Err(error) = export(self) {
                self.message = error;
            }
            keys.reset();
        }
        self.tracker.octave = keys.octave();
        self.tracker.playing = bus.playing_row();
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
        } else if let Some(path) = dialog.pick_file()
            && self.open_song(&path, bus, rate)?
        {
            self.message = format!("Opened {}", path.display());
        }
        Ok(())
    }
}

#[cfg(test)]
impl Tracker {
    fn with_four_tracks() -> Self {
        let mut tracker = Self::default();
        for rgb in [[129, 185, 255], [246, 196, 97], [202, 159, 255]] {
            let mut track = tracker.project.tracks()[0].clone();
            track.label = Label {
                name: format!("Track {:02}", tracker.project.tracks().len() + 1),
                rgb,
            };
            tracker.project.add_track(track).unwrap();
        }
        tracker
    }
}

#[cfg(test)]
impl Designer {
    fn with_four_tracks() -> Self {
        Self {
            tracker: Tracker::with_four_tracks(),
            ..Self::default()
        }
    }
}

// SPEC.md §33 – Flikverktyg och hjälprader
#[test]
fn startup_has_one_track_with_the_start_patch() {
    let d = Designer::default();
    let tracks = d.tracker.project.tracks();
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].patch.index(), d.tracker.active);
    // SPEC.md §38.1 – FX-fliken och startgrafen
    assert_eq!(view::filtered(&d.tracker), [0]);
    let fx = d.tracker.fx_patch();
    assert_ne!(fx, d.tracker.active);
    assert_eq!(d.tracker.instruments[fx], Some(Model::new_fx().unwrap()));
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
        let mut d = Designer::with_four_tracks();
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
        d.tracker.play(&d.model, &bus).unwrap();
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
        let mut d = Designer::with_four_tracks();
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

    // SPEC.md §38.1 – FX-fliken och startgrafen
    #[test]
    fn fx_audition_does_not_edit_hidden_pattern() {
        let mut d = Designer::default();
        let mut k = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.tracker.edit = true;
        press(&mut d, &mut k, &bus, &[F4, Z, CapsLock, Delete]);
        assert!(d.tracker.editing_fx);
        assert!(!d.tracking());
        assert_eq!(d.tracker.active, d.tracker.fx_patch());
        assert_eq!(d.tracker.cell(0, 0), Cell::default());
        assert_eq!(d.tracker.row, 0);
    }

    // SPEC.md §2 – Första spelbara trackervyn, §27 – Kompakta noder och noddialog
    #[test]
    fn song_keeps_playing_through_patch_edits_and_f5_stops_it() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        d.toggle_tracker(&bus);
        let id = d.tracker.project.sequence()[0];
        *d.tracker.project.cell_mut(id, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        let mut pool = d.model.build(48000).unwrap();
        let mut transport = Transport::default();
        let mut render = |frames: usize| {
            let mut audio = vec![0f32; frames * 2];
            bus.render_with_transport(&mut pool, &mut audio, 2, &mut transport);
            audio.iter().any(|&v| v != 0.)
        };
        press(&mut d, &mut keys, &bus, &[F5]);
        assert!(render(6000));
        let pos = bus.playing_row();
        assert_eq!(pos, Some(1));
        press(&mut d, &mut keys, &bus, &[F2]);
        assert!(!d.tracking());
        d.drag_control(0, 1, 0., &bus);
        assert!(!render(128));
        d.drag_control(0, 1, 0.5, &bus);
        assert!(render(128));
        let mut graph = d.model.clone();
        graph.set_code(0, "out value; value = 0.125;").unwrap();
        d.replace(graph, &bus, 48000).unwrap();
        assert!(render(128));
        // SPEC.md §76.2 – Inmatning
        d.open_node_dialog(0);
        d.open_node_dialog(1);
        assert_eq!(bus.playing_row(), pos);
        press(&mut d, &mut keys, &bus, &[F5]);
        assert_eq!(d.dialogs.len(), 2);
        assert!(bus.playing_row().is_none());
        assert!(!render(128));
    }

    // SPEC.md §5 – Projektets nodtyper
    #[test]
    fn project_edit_validates_all_graphs_before_replacing_playing_instruments() {
        let mut d = Designer::with_four_tracks();
        let bus = Bus::new();
        d.create_patch(true, &bus, 48000).unwrap();
        let id = d.tracker.project.sequence()[0];
        for track in 0..2 {
            *d.tracker.project.cell_mut(id, track, 0).unwrap() = Cell::note(49, 128).unwrap();
        }
        d.tracker.play(&d.model, &bus).unwrap();
        let mut pool = d.model.build(48000).unwrap();
        let mut transport = Transport::default();
        let mut audible = || {
            let mut audio = [0f32; 256];
            bus.render_with_transport(&mut pool, &mut audio, 2, &mut transport);
            audio.iter().any(|&v| v != 0.)
        };
        assert!(audible());
        let original = d.model.clone();
        let mut silent = original.clone();
        silent.set_code(0, "out value; value = 0;").unwrap();
        let mut broken = silent.clone();
        broken.wires[0].to = broken.nodes.len();
        assert!(
            d.replace_models(vec![(1, silent.clone()), (0, broken)], &bus, 48000)
                .is_err()
        );
        assert_eq!(d.model, original);
        assert_eq!(d.tracker.instruments[0].as_ref(), Some(&original));
        assert!(audible());
        d.replace_models(vec![(1, silent.clone()), (0, silent.clone())], &bus, 48000)
            .unwrap();
        assert_eq!(d.model, silent);
        assert_eq!(d.tracker.instruments[0].as_ref(), Some(&silent));
        assert!(!audible());
        assert_eq!(bus.playing_row(), Some(0));
    }

    fn press(d: &mut Designer, k: &mut Keyboard, bus: &Bus, keys: &[Key]) {
        for &key in keys {
            k.inject(&[Input::Key(key, true), Input::Key(key, false)]);
        }
        d.tracker_keys(k, true, bus, 48000);
    }

    // SPEC.md §12 – Rösthantering per låt
    #[test]
    fn voice_management_applies_to_playback_and_live_replacement_only() {
        for managed in [true, false] {
            let mut d = Designer::default();
            let bus = Bus::new();
            let mut keys = Keyboard::default();
            d.toggle_tracker(&bus);
            d.viewport(1280, 800, [1.; 2], [0.; 2]);
            assert!(d.tracker.project.voice_management());
            d.tracker.project.set_voice_management(managed);
            let p = &mut d.tracker.project;
            p.set_bpm(120);
            p.set_rows_per_beat(4).unwrap();
            let id = p.sequence()[0];
            for row in 0..4 {
                *p.cell_mut(id, 0, row).unwrap() = Cell::note(49 + row as u8, 128).unwrap();
            }
            *p.cell_mut(id, 0, 4).unwrap() = Cell::OFF;
            // Each active voice contributes a fixed left signal even during
            // release. The right signal distinguishes trigger, hold and OFF.
            let instrument = |level: f32| {
                let mut m = Model {
                    project_code: Default::default(),
                    nodes: vec![],
                    wires: vec![],
                };
                let node = m.add(model::Unit::Code, 0., 0.);
                m.set_code(
                    node,
                    &format!(
                        "gtin g,t; audioout l,r; aout active;
                    active=1; l={level}; r=g*(0.25+t*0.125);"
                    ),
                )
                .unwrap();
                m
            };
            d.model = instrument(0.125);
            let mut live = d.model.build(48000).unwrap();
            let mut transport = Transport::default();
            press(&mut d, &mut keys, &bus, &[F5]);
            assert_eq!(d.tracker.project.voice_management(), managed);
            let mut render_row = |left, off| {
                let mut row = vec![0f32; 6000 * 2];
                bus.render_with_transport(&mut live, &mut row, 2, &mut transport);
                assert_eq!(&row[..2], &[left, if off { 0. } else { 0.375 }]);
                assert_eq!(&row[2..4], &[left, if off { 0. } else { 0.25 }]);
            };
            let overlap = if managed { 2. } else { 1. };
            render_row(0.125, false);
            render_row(0.125 * overlap, false);
            press(&mut d, &mut keys, &bus, &[F2]);
            assert!(!d.tracking());
            d.replace(instrument(0.25), &bus, 48000).unwrap();
            // The replacement resumes the held key before the next row.
            render_row(0.25 * overlap, false);
            let sustained = if managed { 0.75 } else { 0.25 };
            render_row(sustained, false);
            render_row(sustained, true);
            for key in [20, 300] {
                live.event(Event::On {
                    key,
                    note: 49,
                    velocity: 128,
                });
            }
            assert_eq!(live.active(), 2);
        }
    }

    // SPEC.md §2 – Navigering och edit mode
    #[test]
    fn tab_preserves_row_and_relative_column_across_tracks() {
        let mut d = Designer::with_four_tracks();
        let mut keys = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.tracker.row = 17;
        for edit in [false, true] {
            d.tracker.edit = edit;
            for col in 0..12 {
                d.tracker.col = col;
                press(&mut d, &mut keys, &bus, &[Tab]);
                assert_eq!((d.tracker.row, d.tracker.col), (17, (col + 3) % 12));
                keys.inject(&[Input::Key(LeftShift, true)]);
                press(&mut d, &mut keys, &bus, &[Tab]);
                keys.inject(&[Input::Key(LeftShift, false)]);
                assert_eq!((d.tracker.row, d.tracker.col), (17, col));
            }
        }
    }

    // SPEC.md §2 – Navigering och edit mode
    #[test]
    fn page_navigation_clamps_without_changing_pattern_or_column() {
        let mut d = Designer::with_four_tracks();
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
        let mut d = Designer::with_four_tracks();
        let mut keys = Keyboard::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.viewport(1280, 800, [1.; 2], [0.; 2]);
        d.mouse = [212. + 160. + 80. - 48., 120. + 3. * 22. + 6.];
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
        let mut d = Designer::with_four_tracks();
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
        let mut reference = m.build_pools(48000, 4, model::PREVIEW_VOICES).unwrap();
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
        assert!(bus.playing_row().is_some());
        d.tracker.play(&d.model, &bus).unwrap();
        assert!(bus.playing_row().is_none());
        bus.render_with_transport(&mut live, &mut stereo, 2, &mut player);
        assert_eq!(stereo, [0.; 256]);
    }
}
