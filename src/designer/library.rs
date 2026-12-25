mod details;
mod thumbnail;
mod view;

use super::*;
use crate::keyboard::{Input, Keyboard};
use model::Unit;
use std::{
    cell::OnceCell,
    path::{Path, PathBuf},
};
use thumbnail::Thumbnail;

#[derive(Clone, PartialEq)]
enum Source {
    Factory(Unit),
    Project(usize),
    File(PathBuf),
}

struct Entry {
    source: Source,
    name: String,
    category: &'static str,
    search: String,
    metadata: model::Metadata,
    model: Model,
    picture: OnceCell<Thumbnail>,
    estimate: OnceCell<String>,
    favorite: bool,
    recent: u64,
}

impl Entry {
    fn new(source: Source, name: String, model: Model) -> Self {
        let (category, tags) = match source {
            Source::Factory(Unit::Oscillator) => (
                "Oscillator",
                "factory osc waveform sine saw ratio phasemod semitones cents offset",
            ),
            Source::Factory(Unit::Envelope) => {
                ("Envelope", "factory attack decay sustain release adsr ar")
            }
            Source::Factory(Unit::Lfo) => ("Modulation", "factory osc rate"),
            Source::Factory(Unit::Filter) => (
                "Filter",
                "factory svf cutoff lowpass highpass bandpass notch lp hp bp resonance",
            ),
            Source::Factory(Unit::Gain | Unit::Add) => ("Math", "factory math level signal"),
            Source::Factory(Unit::Output) => ("Output", "factory audio stereo"),
            Source::Factory(Unit::Code) => ("Code", "factory dsp script"),
            Source::Project(_) => ("Project", "group patch"),
            Source::File(_) => ("User", "module file"),
        };
        let mut search = format!("{name} {category} {tags}").to_lowercase();
        for n in &model.nodes {
            search.push(' ');
            search.push_str(&n.unit.title().to_lowercase());
        }
        Self {
            source,
            name,
            category,
            metadata: model
                .groups
                .first()
                .map(|g| g.metadata.clone())
                .unwrap_or_default(),
            search,
            model,
            picture: OnceCell::new(),
            estimate: OnceCell::new(),
            favorite: false,
            recent: 0,
        }
    }
    fn thumbnail(&self) -> &Thumbnail {
        self.picture.get_or_init(|| Thumbnail::new(&self.model))
    }
}

#[derive(Default)]
pub(super) struct Library {
    pub(super) open: bool,
    pub(super) quick: bool,
    list: bool,
    anchor: Point,
    pub(super) bounds: Point,
    query: String,
    entries: Vec<Entry>,
    histories: std::collections::HashMap<usize, Vec<(usize, bool, u64)>>,
    hits: Vec<usize>,
    cursor: usize,
    clock: u64,
    filter: usize,
    notice: String,
    details: Option<details::Details>,
}

impl Library {
    fn put(&mut self, mut e: Entry) {
        if let Some(old) = self.entries.iter_mut().find(|old| old.source == e.source) {
            if old.model != e.model || old.name != e.name {
                e.favorite = old.favorite;
                e.recent = old.recent;
                *old = e;
            }
        } else {
            self.entries.push(e);
        }
    }

    pub(super) fn switch_projects(&mut self, old: usize, new: usize, model: &Model) {
        let history: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| match entry.source {
                Source::Project(i) if entry.favorite || entry.recent != 0 => {
                    Some((i, entry.favorite, entry.recent))
                }
                _ => None,
            })
            .collect();
        if !history.is_empty() {
            self.histories.insert(old, history);
        }
        self.clear_projects();
        if let Some(history) = self.histories.remove(&new) {
            for (id, favorite, recent) in history {
                if let Ok(module) = model.module(id) {
                    let mut e =
                        Entry::new(Source::Project(id), format!("Group #{}", id + 1), module);
                    e.favorite = favorite;
                    e.recent = recent;
                    self.put(e);
                }
            }
        }
    }

    pub(super) fn reset_song(&mut self) {
        self.histories.clear();
        self.clear_projects();
    }

    pub(super) fn clear_projects(&mut self) {
        self.entries
            .retain(|e| !matches!(e.source, Source::Project(_)));
    }

    pub(super) fn remap_projects(&mut self, removed: &[usize]) {
        self.entries.retain_mut(|e| {
            if let Source::Project(id) = &mut e.source {
                match removed.binary_search(id) {
                    Ok(_) => return false,
                    Err(before) => *id -= before,
                }
            }
            true
        });
    }

    fn refresh(&mut self, m: &Model) {
        if self.entries.is_empty() {
            for u in UNITS {
                let mut model = Model {
                    nodes: vec![],
                    groups: vec![],
                    wires: vec![],
                };
                model.add(u, 0., 0.);
                self.put(Entry::new(Source::Factory(u), u.title().into(), model));
            }
        }
        self.entries
            .retain(|e| !matches!(e.source,Source::Project(i) if i>=m.groups.len()));
        for i in 0..m.groups.len() {
            if let Ok(module) = m.module(i) {
                self.put(Entry::new(
                    Source::Project(i),
                    format!("Group #{}", i + 1),
                    module,
                ));
            }
        }
        self.search();
    }

    fn search(&mut self) {
        let query = self.query.to_lowercase();
        self.hits = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let show = match self.filter {
                    1 => e.favorite,
                    2 => e.recent > 0,
                    3 => matches!(e.source, Source::Project(_)),
                    4 => matches!(e.source, Source::File(_)),
                    _ => true,
                };
                show && query.split_whitespace().all(|q| {
                    e.search.contains(q)
                        || e.metadata
                            .tags
                            .iter()
                            .any(|tag| tag.to_lowercase().contains(q))
                })
            })
            .map(|(i, _)| i)
            .collect();
        if self.filter == 2 {
            self.hits
                .sort_by_key(|&i| std::cmp::Reverse(self.entries[i].recent));
        }
        self.cursor = 0;
    }

    fn add_file(&mut self, path: &Path) -> Result<(), String> {
        let module = Model::load(path)?;
        module.validate_module()?;
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.put(Entry::new(Source::File(path.into()), name, module));
        Ok(())
    }
}

impl Designer {
    pub(super) fn open_library(&mut self, quick: bool) {
        self.drag = None;
        let l = &mut self.library;
        l.open = true;
        l.bounds = [self.canvas.width, self.canvas.bottom];
        l.quick = quick;
        l.query.clear();
        l.notice.clear();
        l.filter = 0;
        l.anchor = if quick {
            [
                self.mouse[0].clamp(LEFT + 12., l.bounds[0] - 40.),
                self.mouse[1].clamp(TOP + 12., l.bounds[1] - 32.),
            ]
        } else {
            [480., 190.]
        };
        l.refresh(&self.model);
    }

    fn insert_entry(
        &mut self,
        index: usize,
        drag: bool,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let entry = &self.library.entries[index];
        let placement = if drag {
            [
                self.mouse[0].max(LEFT + 14.),
                self.mouse[1].min(self.canvas.bottom - 72.),
            ]
        } else {
            self.library.anchor
        };
        let [x, y] = self.view().world(placement);
        let mut next = self.model.clone();
        let mut selection = groups::Selection::default();
        let mut selected = None;
        let mut movement = None;
        match entry.source {
            Source::Factory(unit) => {
                let id = next.add_in(self.scope, unit, x, y);
                if unit == Unit::Code {
                    self.code_at = Some([x, y]);
                    self.draft = Some(editor::Editor::new(None, next.nodes[id].source()));
                } else {
                    self.replace(next, bus, rate)?;
                    selected = Some(id);
                    movement = drag.then_some(Drag::Move(id, [0., 0.]));
                }
            }
            _ => {
                let id = next.insert_module(&entry.model, self.scope, x, y)?;
                self.replace(next, bus, rate)?;
                selection.groups.insert(id);
                movement = drag.then_some(Drag::Group(id, [x, y], [x, y]));
            }
        }
        self.selected = selected;
        self.marked = selection;
        self.drag = movement;
        self.library.clock += 1;
        self.library.entries[index].recent = self.library.clock;
        self.library.open = false;
        Ok(())
    }

    fn library_files(&mut self, save: bool) -> Result<(), String> {
        let dialog = rfd::FileDialog::new().add_filter("Synthen module", &["json"]);
        if save {
            let id = self.single_group().ok_or("Select a group first")?;
            if let Some(path) = dialog.set_file_name("module.json").save_file() {
                self.model.module(id)?.save(&path)?;
                self.library.add_file(&path)?;
            } else {
                return Ok(());
            }
        } else if let Some(paths) = dialog.pick_files() {
            for path in paths {
                self.library.add_file(&path)?;
            }
        } else {
            return Ok(());
        }
        self.library.filter = 4;
        self.library.query.clear();
        self.library.search();
        Ok(())
    }

    pub(super) fn library_input(
        &mut self,
        keys: &mut Keyboard,
        clicked: bool,
        wheel: f32,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        if self.library.details.is_some() {
            return self.edit_details(keys, clicked, bus);
        }
        let mut events = keys.library_events().into_iter().peekable();
        if !self.library.open {
            keys.editing = true;
            self.open_library(true);
            events.find(|event| matches!(event, Input::Key(Key::Space, true)));
            if matches!(events.peek(), Some(Input::Character(' '))) {
                events.next();
            }
        }
        let can_save = self.single_group().is_some();
        let l = &mut self.library;
        let mut apply = None;
        let mut files = None;
        for event in events {
            match event {
                Input::Key(Key::Escape, true) => {
                    l.open = false;
                    return Ok(());
                }
                Input::Key(Key::Enter, true) => {
                    apply = l.hits.get(l.cursor).copied();
                    break;
                }
                Input::Key(Key::Down, true) => {
                    l.cursor = (l.cursor + 1).min(l.hits.len().saturating_sub(1))
                }
                Input::Key(Key::Up, true) => l.cursor = l.cursor.saturating_sub(1),
                Input::Key(Key::Backspace, true) => {
                    l.query.pop();
                    l.search();
                }
                Input::Character(ch) if l.query.len() < 56 => {
                    l.query.push(ch);
                    l.search();
                }
                _ => {}
            }
        }
        if wheel != 0. {
            l.cursor = l
                .cursor
                .saturating_add_signed(if wheel > 0. { -1 } else { 1 })
                .min(l.hits.len().saturating_sub(1));
        }
        let mut drag = false;
        if clicked {
            let [x, y] = self.mouse;
            if let Some(hit) = l.hit(self.mouse) {
                let index = l.hits[hit];
                if !l.quick && l.star(self.mouse) {
                    l.entries[index].favorite ^= true;
                    l.search();
                } else {
                    apply = Some(index);
                    drag = !l.quick;
                }
            } else if l.quick {
                l.open = false;
            } else if (12. ..48.).contains(&y) {
                match x as i32 {
                    510..=603 => l.list = !l.list,
                    612..=743 => files = Some(false),
                    752..=911 if can_save => files = Some(true),
                    996..=1104 => l.open = false,
                    _ => {}
                }
            } else if (60. ..92.).contains(&y) && (16. ..716.).contains(&x) {
                l.filter = ((x - 16.) / 140.) as usize;
                l.search();
            }
        }
        if let Some(save) = files {
            bus.send(Event::ReleaseKeyboard);
            keys.reset();
            self.library.notice = self.library_files(save).err().unwrap_or_default();
            self.left = false;
            self.right = false;
        }
        if let Some(index) = apply
            && let Err(error) = self.insert_entry(index, drag, bus, rate)
        {
            self.library.notice = error;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Screen;

    fn input(d: &mut Designer, events: &[Input], bus: &Bus) {
        let mut keys = Keyboard::default();
        keys.inject(events);
        d.library_input(&mut keys, false, 0., bus, 48000).unwrap();
    }

    // SPEC.md §5 – Oscillator och kompakt ADSR, Modulbibliotek och miniatyrbilder
    #[test]
    fn factory_search_matches_wave_names_envelope_and_filter_modes() {
        let mut d = Designer::default();
        d.open_library(false);
        for (query, expected) in [
            ("Sine", Unit::Oscillator),
            ("Saw", Unit::Oscillator),
            ("ADSR", Unit::Envelope),
            ("Filter", Unit::Filter),
            ("SVF", Unit::Filter),
            ("notch", Unit::Filter),
        ] {
            d.library.query = query.into();
            d.library.search();
            assert_eq!(d.library.hits.len(), 1);
            assert!(d.library.entries[d.library.hits[0]].source == Source::Factory(expected));
        }
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn opening_frame_preserves_characters_after_space() {
        let mut d = Designer::default();
        input(
            &mut d,
            &[
                Input::Key(Key::Space, true),
                Input::Character(' '),
                Input::Character('s'),
            ],
            &Bus::new(),
        );
        assert_eq!(d.library.query, "s");
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn project_history_is_scoped_to_patch() {
        let mut d = Designer::default();
        d.model.group(&[0, 2], &[]).unwrap();
        d.library.refresh(&d.model);
        let entry = d.library.entries.last_mut().unwrap();
        entry.favorite = true;
        entry.recent = 4;
        d.library.switch_projects(0, 1, &d.model);
        d.library.refresh(&d.model);
        let entry = d.library.entries.last().unwrap();
        assert!(!entry.favorite);
        assert_eq!(entry.recent, 0);
        d.library.switch_projects(1, 0, &d.model);
        d.library.refresh(&d.model);
        let entry = d.library.entries.last().unwrap();
        assert!(entry.favorite);
        assert_eq!(entry.recent, 4);
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn favorites_follow_edited_groups_across_removal() {
        let mut d = Designer::default();
        let a = d.model.group(&[0, 2], &[]).unwrap();
        let b = d.model.group(&[1, 3], &[]).unwrap();
        d.open_library(false);
        let e = d.library.entries.last_mut().unwrap();
        e.favorite = true;
        e.recent = 1;
        d.model.move_group(b, 25., 20.);
        d.marked.groups.insert(a);
        d.regroup(true).unwrap();
        d.open_library(false);
        let e = d.library.entries.last().unwrap();
        assert!(e.favorite);
        assert_eq!(e.recent, 1);
        assert_eq!(e.name, "Group #1");
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn search_filters_by_tags_and_inserts_at_pointer_or_cancels() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.scope = Some(d.model.group(&[0, 2], &[]).unwrap());
        d.mouse = [547., 218.];
        let pos = d.view().world(d.mouse);
        d.open_library(true);
        assert!(d.editing());
        input(
            &mut d,
            &[Input::Character('A'), Input::Key(Key::Escape, true)],
            &bus,
        );
        assert!(!d.editing());
        assert_eq!(d.scope, Some(0));
        d.open_library(true);
        let mut events: Vec<_> = "OSC WaVe".chars().map(Input::Character).collect();
        events.extend([Input::Key(Key::Down, true), Input::Key(Key::Enter, true)]);
        input(&mut d, &events, &bus);
        let id = d.selected.unwrap();
        assert_eq!(d.model.nodes[id].unit, Unit::Oscillator);
        assert_eq!(d.model.nodes[id].group, d.scope);
        assert_eq!(d.pos(id), pos);
        assert!(!d.editing());
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn imported_module_survives_without_library_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("My voice.json");
        let mut m = Model::default();
        let root = m.group(&[0, 1, 2], &[]).unwrap();
        m.module(root).unwrap().save(&path).unwrap();
        let mut d = Designer::default();
        d.open_library(false);
        d.library.add_file(&path).unwrap();
        let mut events: Vec<_> = "MY voice".chars().map(Input::Character).collect();
        events.push(Input::Key(Key::Enter, true));
        input(&mut d, &events, &Bus::new());
        assert_eq!(d.model.groups.len(), 1);
        let patch = tmp.path().join("patch.json");
        d.model.save(&patch).unwrap();
        std::fs::remove_file(path).unwrap();
        let restored = Model::load(&patch).unwrap();
        assert_eq!(restored, d.model);
        restored.build(48000).unwrap();
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn grid_reuses_previews_and_refreshes_edited_groups() {
        let mut d = Designer::default();
        let id = d.model.group(&[0, 2], &[]).unwrap();
        let mut s = Screen::new(vec![0.; 640]);
        d.mouse = [55., 150.];
        d.open_library(false);
        d.draw(&mut s);
        let e = d.library.entries.last().unwrap();
        e.thumbnail();
        let mut pool = d.model.build(48000).unwrap();
        pool.event(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        pool.sample();
        d.open_library(false);
        assert!(d.library.entries.last().unwrap().picture.get().is_some());
        d.model.nodes[0].layout_mut(Some(id)).panel_hidden = true;
        d.open_library(false);
        assert!(d.library.entries.last().unwrap().picture.get().is_none());
        assert!(d.library.entries[0].picture.get().is_some());
    }
}
