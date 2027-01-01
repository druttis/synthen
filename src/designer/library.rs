mod details;
mod thumbnail;
mod view;

use super::*;
use crate::keyboard::{Input, Keyboard};
use model::Unit;
use std::{
    cell::OnceCell,
    path::{Path, PathBuf},
    sync::Arc,
};
use thumbnail::Thumbnail;

#[derive(Clone, PartialEq)]
enum Source {
    Factory(Unit),
    File(PathBuf),
    Project,
}

struct Entry {
    source: Source,
    name: String,
    category: Option<Arc<str>>,
    search: String,
    model: Model,
    picture: OnceCell<Thumbnail>,
    estimate: OnceCell<String>,
    favorite: bool,
    recent: u64,
    instances: usize,
    custom_metadata: bool,
}

impl Entry {
    fn new(source: Source, name: String, model: Model) -> Self {
        let (category, tags) = match source {
            Source::Factory(Unit::Oscillator) => (
                "Oscillator",
                "factory osc lfo waveform sine saw square triangle pulse pwm noise sample hold hz sync ratio phasemod ratiomod modulation semitones cents offset",
            ),
            Source::Factory(Unit::Envelope) => {
                ("Envelope", "factory attack decay sustain release adsr ar")
            }
            Source::Factory(Unit::Lfo) => ("Modulation", "factory osc rate"),
            Source::Factory(Unit::Delay) => (
                "FX",
                "factory stereo delay feedback room damp ensemble modulation",
            ),
            Source::Factory(Unit::Distortion) => (
                "FX",
                "factory stereo distort drive clip hard soft asymmetric foldback rectify",
            ),
            Source::Factory(Unit::BitReducer) => (
                "FX",
                "factory stereo bitcrusher bit crusher crush bits depth quantize",
            ),
            Source::Factory(Unit::Decimator) => (
                "FX",
                "factory stereo decimate downsample sample rate reduction hold",
            ),
            Source::Factory(Unit::Wavefolder) => {
                ("FX", "factory stereo wave folder folding bias drive")
            }
            Source::Factory(Unit::Saturator) => ("FX", "factory stereo saturation warmth drive"),
            Source::Factory(Unit::DcBlocker) => ("FX", "factory stereo dcblock dc offset removal"),
            Source::Factory(Unit::CombFilter) => ("FX", "factory stereo delay feedback resonance"),
            Source::Factory(Unit::Eq) => ("FX", "factory stereo equalizer bass mid treble"),
            Source::Factory(Unit::Compressor) => (
                "Dynamics",
                "factory fx stereo threshold ratio attack release",
            ),
            Source::Factory(Unit::Limiter) => {
                ("Dynamics", "factory fx stereo ceiling peak release")
            }
            Source::Factory(Unit::WhiteNoise | Unit::PinkNoise | Unit::BrownNoise) => {
                ("Source", "factory noise random")
            }
            Source::Factory(Unit::FmOperator) => ("Oscillator", "factory fm phase modulation"),
            Source::Factory(Unit::Supersaw) => ("Oscillator", "factory super saw detune spread"),
            Source::Factory(Unit::KarplusStrong) => {
                ("Source", "factory karplus strong string pluck feedback")
            }
            Source::Factory(Unit::Ad | Unit::Decay | Unit::PitchEnvelope) => {
                ("Envelope", "factory modulation decay")
            }
            Source::Factory(Unit::SampleHold) => ("Modulation", "factory sample hold s&h clock"),
            Source::Factory(Unit::Slew) => ("Modulation", "factory glide lag"),
            Source::Factory(Unit::Note | Unit::Velocity | Unit::Gate) => {
                ("Input", "factory control voice")
            }
            Source::Factory(Unit::Pan | Unit::StereoWidth) => ("Stereo", "factory stereo balance"),
            Source::Factory(Unit::Mixer | Unit::Crossfade) => ("Mixer", "factory mix blend"),
            Source::Factory(
                Unit::Constant | Unit::Clamp | Unit::Abs | Unit::Invert | Unit::Min | Unit::Max,
            ) => ("Math", "factory utility signal"),
            Source::Factory(Unit::Filter) => (
                "Filter",
                "factory svf modulation fm rm cutoff lowpass highpass bandpass notch lp hp bp resonance",
            ),
            Source::Factory(Unit::Mul) => ("Math", "factory math multiply signal"),
            Source::Factory(Unit::Add) => ("Math", "factory math add signal"),
            Source::Factory(Unit::Output) => ("Output", "factory audio mono"),
            Source::Factory(Unit::FxMono) => ("Input", "factory fx mono track input"),
            Source::Factory(Unit::FxStereo) => (
                "Input",
                "factory fx audioin stereo track input lane left right",
            ),
            Source::Factory(Unit::TrackInput) => ("Input", "factory value track signal control"),
            Source::Factory(Unit::TrackOutput) => {
                ("Output", "factory publish value track signal control")
            }
            Source::Factory(Unit::Read) => ("Input", "factory project global accum float variable"),
            Source::Factory(Unit::Accumulate) => {
                ("Output", "factory project global accum float variable send")
            }
            Source::Factory(Unit::LastVoice | Unit::LastTrack | Unit::LastFx) => {
                ("Input", "factory stereo return feedback previous sample")
            }
            Source::Factory(Unit::AudioOutput) => {
                ("Output", "factory audioout stereo lane left right")
            }
            Source::Factory(Unit::Code) => ("Code", "factory dsp script"),
            Source::File(_) => ("User", "node module file"),
            Source::Project => ("Project", "node type"),
        };
        let mut search = format!("{name} {category} {tags}").to_lowercase();
        let category: Option<Arc<str>> = match source {
            Source::Factory(_) => Some(Arc::from(category)),
            _ => synthen::dsp::compile_project(&model.project_code, &model.nodes[0].source())
                .ok()
                .and_then(|p| p.group)
                .map(Arc::from),
        };
        if let Some(group) = &category {
            search.push(' ');
            search.push_str(&group.to_lowercase());
        }
        for n in &model.nodes {
            search.push(' ');
            search.push_str(&n.unit.title().to_lowercase());
            for preset in n.presets() {
                search.push(' ');
                search.push_str(&preset.name.to_lowercase());
            }
        }
        Self {
            source,
            name,
            category,
            search,
            model,
            picture: OnceCell::new(),
            estimate: OnceCell::new(),
            favorite: false,
            recent: 0,
            instances: 0,
            custom_metadata: false,
        }
    }
    fn category_name(&self) -> &str {
        self.category
            .as_deref()
            .unwrap_or(if self.source == Source::Project {
                "Project"
            } else {
                "User"
            })
    }

    fn thumbnail(&self) -> &Thumbnail {
        self.picture.get_or_init(|| Thumbnail::new(&self.model))
    }
}

#[derive(Clone, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Favorites,
    Recent,
    User,
    Project,
    Category(Arc<str>),
}

struct Browse {
    hits: Vec<usize>,
    query: String,
    filter: Filter,
    cursor: usize,
    first: usize,
}

#[derive(Default)]
pub(super) struct Library {
    pub(super) open: bool,
    // While quick search owns input, remember the sidebar selection.
    quick: Option<Browse>,
    ready: bool,
    fx: bool,
    value: bool,
    first: usize,
    anchor: Point,
    pub(super) bounds: Point,
    query: String,
    entries: Vec<Entry>,
    hits: Vec<usize>,
    cursor: usize,
    clock: u64,
    filter: Filter,
    categories: Vec<Arc<str>>,
    first_category: usize,
    pub(super) notice: String,
    details: Option<details::Details>,
}

impl Library {
    pub(super) fn invalidate(&mut self) {
        self.ready = false;
    }

    pub(super) fn uninitialized(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn overlay(&self) -> bool {
        self.quick.is_some() || self.details.is_some()
    }

    pub(super) fn blur(&mut self) {
        self.open = false;
        self.notice.clear();
        if let Some(browse) = self.quick.take() {
            self.filter = browse.filter;
            self.query = browse.query;
            self.hits = browse.hits;
            self.cursor = browse.cursor;
            self.first = browse.first;
            self.reveal();
        }
    }

    fn scroll(&mut self, step: isize) {
        self.cursor = self.cursor.saturating_add_signed(step);
        self.reveal();
    }

    fn reveal(&mut self) {
        let n = if self.quick.is_some() { 6 } else { self.rows() };
        self.cursor = self.cursor.min(self.hits.len().saturating_sub(1));
        self.first = self
            .first
            .min(self.hits.len().saturating_sub(n))
            .clamp((self.cursor + 1).saturating_sub(n), self.cursor);
    }

    pub(super) fn resize(&mut self, bounds: Point) {
        if bounds != self.bounds {
            self.bounds = bounds;
            self.reveal_category();
            self.reveal();
        }
    }

    fn put(&mut self, mut e: Entry) {
        if let Some(old) = self.entries.iter_mut().find(|old| {
            old.source == e.source && (e.source != Source::Project || old.name == e.name)
        }) {
            old.instances = e.instances;
            if old.source == Source::Project && old.custom_metadata {
                e.model.nodes[0].metadata = old.model.nodes[0].metadata.clone();
                e.custom_metadata = true;
            }
            if old.model != e.model || old.name != e.name {
                e.favorite = old.favorite;
                e.recent = old.recent;
                *old = e;
            }
        } else {
            self.entries.push(e);
        }
    }

    fn refresh(&mut self, project: Vec<(String, usize, Model)>) {
        if self.entries.is_empty() {
            for u in
                model::factory_units().chain([Unit::FxMono, Unit::TrackInput, Unit::TrackOutput])
            {
                let mut model = Model {
                    project_code: Default::default(),
                    nodes: vec![],
                    wires: vec![],
                };
                model.add(u, 0., 0.);
                let entry = Entry::new(Source::Factory(u), u.title().into(), model);
                self.put(entry);
            }
        }
        self.entries.retain(|entry| {
            entry.source != Source::Project
                || project.iter().any(|(name, _, _)| *name == entry.name)
        });
        for (name, instances, model) in project {
            let mut entry = Entry::new(Source::Project, name, model);
            entry.instances = instances;
            self.put(entry);
        }
        self.refresh_categories();
        self.search();
    }

    fn refresh_categories(&mut self) {
        self.categories = self
            .entries
            .iter()
            .filter_map(|e| e.category.clone())
            .collect();
        self.categories.sort_unstable();
        self.categories.dedup();
        if let Filter::Category(name) = &self.filter
            && !self.categories.contains(name)
        {
            self.filter = Filter::All;
        }
        self.reveal_category();
    }

    fn cycle_category(&mut self, step: isize) {
        // Include All at both ends of a full traversal.
        let current = self
            .categories
            .iter()
            .position(|name| matches!(&self.filter, Filter::Category(active) if active == name))
            .map_or(0, |i| i + 1);
        let next = (current as isize + step).rem_euclid(self.categories.len() as isize + 1);
        self.filter = if next == 0 {
            Filter::All
        } else {
            Filter::Category(self.categories[next as usize - 1].clone())
        };
        self.reveal_category();
        self.search();
    }

    fn search(&mut self) {
        self.first = 0;
        let query = self.query.to_lowercase();
        self.hits = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if e.model.nodes[0].unit == Unit::TrackOutput && !self.value {
                    return false;
                }
                if matches!(e.model.nodes[0].unit, Unit::FxMono | Unit::FxStereo) && !self.fx {
                    return false;
                }
                let show = match &self.filter {
                    Filter::All => true,
                    Filter::Favorites => e.favorite,
                    Filter::Recent => e.recent > 0,
                    Filter::User => matches!(e.source, Source::File(_)),
                    Filter::Project => e.source == Source::Project,
                    Filter::Category(name) => e.category.as_ref() == Some(name),
                };
                show && query.split_whitespace().all(|q| {
                    e.search.contains(q)
                        || e.model.nodes[0]
                            .metadata
                            .tags
                            .iter()
                            .any(|tag| tag.to_lowercase().contains(q))
                })
            })
            .map(|(i, _)| i)
            .collect();
        if self.filter == Filter::Recent {
            self.hits
                .sort_by_key(|&i| std::cmp::Reverse(self.entries[i].recent));
        }
        self.cursor = 0;
    }

    #[cfg(test)]
    fn add_file(&mut self, path: &Path) -> Result<(), String> {
        self.add_file_in(path, Default::default())
    }

    fn add_file_in(&mut self, path: &Path, code: std::sync::Arc<str>) -> Result<(), String> {
        let mut model = Model::load_in(path, code)?;
        if model.nodes.len() != 1 || !model.wires.is_empty() {
            return Err("Expected one standalone node without cables".into());
        }
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let node = &mut model.nodes[0];
        if matches!(node.unit, Unit::FxMono | Unit::FxStereo) && !self.fx {
            return Err("Open FX input nodes in the FX tab".into());
        }
        let source = node.source();
        node.type_name = synthen::dsp::compile_project(&model.project_code, &source)
            .map_err(|error| error.to_string())?
            .label
            .or_else(|| node.type_name.clone())
            .or(Some(name.clone()));
        // Namespace the template independently of local song IDs. Retain the
        // original type distinction even for two files with identical DSP.
        let identity = node.type_id.as_deref().unwrap_or_default();
        let key = [name.as_str(), identity, source.as_str()]
            .into_iter()
            .flat_map(|part| part.bytes().chain([0xff]))
            .fold(0xcbf29ce484222325_u64, |h, byte| {
                (h ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
        node.type_id = Some(format!("file:{key:016x}"));
        self.put(Entry::new(Source::File(path.into()), name, model));
        self.refresh_categories();
        Ok(())
    }
}

impl Designer {
    fn editing_value(&self) -> bool {
        let p = &self.tracker.project;
        let mut assigned = p
            .tracks()
            .iter()
            .enumerate()
            .filter(|(_, track)| track.patch.index() == self.tracker.active_index());
        assigned.next().is_some_and(|(i, _)| p.is_value(i)) && assigned.next().is_none()
    }

    pub(super) fn refresh_panel(&mut self) {
        let value = self.editing_value();
        if self.tracking()
            || (self.library.ready
                && self.tracker.editing_fx == self.library.fx
                && value == self.library.value)
            || self.library.details.is_some()
            || self.dragging_control()
            || self.draft.is_some()
        {
            return;
        }
        let project = self.project_nodes();
        let l = &mut self.library;
        let cursor = l.cursor;
        let first = l.first;
        l.resize([self.canvas.width, self.canvas.bottom]);
        l.fx = self.tracker.editing_fx;
        l.value = value;
        l.refresh(project);
        l.cursor = cursor;
        l.first = first;
        l.reveal();
        for entry in &mut l.entries {
            if entry.model.project_code != self.model.project_code {
                entry.model.project_code = self.model.project_code.clone();
                entry.estimate.take();
            }
        }
        l.ready = true;
    }

    pub(super) fn open_library(&mut self, quick: bool) {
        self.drag = None;
        self.refresh_panel();
        let l = &mut self.library;
        l.open = true;
        l.notice.clear();
        l.quick = quick.then(|| Browse {
            hits: std::mem::take(&mut l.hits),
            query: std::mem::take(&mut l.query),
            filter: l.filter.clone(),
            cursor: l.cursor,
            first: l.first,
        });
        l.anchor = if quick {
            [
                self.mouse[0].clamp(LEFT + 12., l.bounds[0] - 40.),
                self.mouse[1].clamp(TOP + 12., l.bounds[1] - 32.),
            ]
        } else {
            [LEFT + 120., TOP + 84.]
        };
        l.query.clear();
        l.filter = Filter::All;
        l.search();
    }

    pub(super) fn panel_click(
        &mut self,
        bus: &Bus,
        rate: u32,
        keys: &mut Keyboard,
    ) -> Result<(), String> {
        self.refresh_panel();
        if !self.library.open {
            self.library.anchor = [LEFT + 120., TOP + 84.];
            self.library.open = true;
        }
        self.library_input(keys, true, 0., bus, rate)
    }

    pub(super) fn library_event(
        &mut self,
        keys: &mut Keyboard,
        clicked: bool,
        context: bool,
        wheel: f32,
        bus: &Bus,
        rate: u32,
    ) -> Result<bool, String> {
        let [x, y] = self.mouse;
        let panel = (0. ..LEFT).contains(&x) && (TOP..self.canvas.bottom).contains(&y);
        if self.library.quick.is_some() || self.library.details.is_some() {
            self.library_input(keys, clicked, wheel, bus, rate)?;
            return Ok(true);
        }
        if !panel && (clicked || context || wheel != 0.) {
            self.library.blur();
            return Ok(false);
        }
        if panel && self.drag.is_none() {
            if context && self.library.begin_details(self.mouse) {
                self.library.open = true;
                return Ok(true);
            }
            if clicked {
                self.panel_click(bus, rate, keys)?;
                return Ok(true);
            }
            if wheel != 0. && !self.library.open {
                self.library.scroll_panel(self.mouse, wheel);
                return Ok(true);
            }
        }
        if self.library.open {
            self.library_input(keys, false, wheel, bus, rate)?;
            return Ok(true);
        }
        Ok(false)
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
        let mut node = entry.model.nodes[0].clone();
        node.x = x;
        node.y = y;
        if entry.source == Source::Factory(Unit::Code) {
            self.code_at = Some([x, y]);
            self.draft = Some(editor::Editor::new(None, node.source()));
            self.code_metadata = node.metadata;
            self.selected = None;
            self.drag = None;
        } else {
            if matches!(entry.source, Source::Factory(Unit::Read | Unit::Accumulate)) {
                let project = &self.model.project_code;
                let name = synthen::dsp::project_float_names(project)?
                    .into_iter()
                    .next()
                    .ok_or("Declare a global float or accum float in DSP first")?;
                node.bind_variable(project, name)?;
            } else if entry.source != Source::Project {
                self.resolve_factory(&mut node)?;
            }
            let mut next = self.model.clone();
            let id = next.nodes.len();
            if matches!(node.unit, Unit::FxMono | Unit::FxStereo) {
                if !self.tracker.editing_fx {
                    return Err("Use track inputs in FX".into());
                }
                node.fx_input = next.new_input(node.unit);
            }
            if node.unit == Unit::TrackOutput {
                if !self.editing_value() {
                    return Err("Track Output requires a Value track".into());
                }
                node.signal = Some(self.tracker.free_signal(&self.model)?);
                node.signal_name = (1..).map(|i| format!("Signal {i}")).find(|name| {
                    !next.nodes.iter().any(|n| {
                        n.unit == Unit::TrackOutput && n.display_title().eq_ignore_ascii_case(name)
                    })
                });
            } else if node.unit == Unit::TrackInput {
                node.signal = self
                    .tracker
                    .signals(&self.model)
                    .first()
                    .map(|(slot, _)| *slot);
            }
            next.nodes.push(node);
            self.replace(next, bus, rate)?;
            self.selected = Some(id);
            self.drag = drag.then_some(Drag::Move(id, [0., 0.]));
        }
        self.library.clock += 1;
        self.library.entries[index].recent = self.library.clock;
        self.library.blur();
        self.library.invalidate();
        Ok(())
    }

    fn save_node(&self, path: &Path) -> Result<(), String> {
        let mut node = self
            .selected
            .and_then(|id| self.model.nodes.get(id))
            .ok_or("Select a node first")?
            .clone();
        node.x = 0.;
        node.y = 0.;
        Model {
            project_code: self.model.project_code.clone(),
            nodes: vec![node],
            wires: vec![],
        }
        .save(path)
    }

    fn library_files(&mut self, save: bool) -> Result<(), String> {
        let dialog = rfd::FileDialog::new().add_filter("Synthen node", &["json"]);
        if save {
            if let Some(path) = dialog.set_file_name("node.json").save_file() {
                self.save_node(&path)?;
                self.library
                    .add_file_in(&path, self.model.project_code.clone())?;
            } else {
                return Ok(());
            }
        } else if let Some(paths) = dialog.pick_files() {
            for path in paths {
                self.library
                    .add_file_in(&path, self.model.project_code.clone())?;
            }
        } else {
            return Ok(());
        }
        self.library.filter = Filter::User;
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
        let can_save = self.selected.is_some();
        let l = &mut self.library;
        let mut apply = None;
        let mut files = None;
        for event in events {
            match event {
                Input::Key(Key::Escape, true) => {
                    l.blur();
                    return Ok(());
                }
                Input::Key(Key::Enter, true) => {
                    apply = l.hits.get(l.cursor).copied();
                    break;
                }
                Input::Key(Key::Down, true) => l.scroll(1),
                Input::Key(Key::Up, true) => l.scroll(-1),
                Input::Key(Key::Left, true) if l.quick.is_none() => l.cycle_category(-1),
                Input::Key(Key::Right, true) if l.quick.is_none() => l.cycle_category(1),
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
            l.scroll_panel(self.mouse, wheel);
        }
        let mut drag = false;
        if clicked {
            l.notice.clear();
            if let Some(hit) = l.hit(self.mouse) {
                let index = l.hits[hit];
                if l.quick.is_none() && l.star(self.mouse) {
                    l.entries[index].favorite ^= true;
                    if l.filter == Filter::Favorites {
                        l.search();
                    }
                } else {
                    apply = Some(index);
                    drag = l.quick.is_none();
                }
            } else if l.quick.is_some() {
                l.blur();
            } else if let Some(filter) = l.filter_hit(self.mouse) {
                l.filter = filter;
                l.search();
            } else {
                match l.action(self.mouse) {
                    Some(view::Action::Load) => files = Some(false),
                    Some(view::Action::Save) if can_save => files = Some(true),
                    Some(view::Action::Remove) if can_save => {
                        l.blur();
                        return self.delete(bus, rate);
                    }
                    Some(view::Action::Clear) => {
                        l.query.clear();
                        l.search();
                    }
                    _ => {}
                }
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

    // SPEC.md §112 – Publicerade styrsignaler och Track Input
    #[test]
    fn published_signals_get_distinct_slots_and_individual_names() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.open_library(false);
        let output = d
            .library
            .entries
            .iter()
            .position(|e| e.source == Source::Factory(Unit::TrackOutput))
            .unwrap();
        assert!(!d.library.hits.contains(&output));
        assert!(d.insert_entry(output, false, &bus, 48000).is_err());
        d.tracker.project.set_value_track(0, true).unwrap();
        d.model = Model::new_value().unwrap();
        d.open_library(false);
        assert!(d.library.hits.contains(&output));
        let track = d.tracker.project.tracks()[0].clone();
        d.tracker.project.add_track(track).unwrap();
        d.tracker.project.set_value_track(1, true).unwrap();
        assert!(d.insert_entry(output, false, &bus, 48000).is_err());
        d.tracker.project.remove_track(1).unwrap();
        d.insert_entry(output, false, &bus, 48000).unwrap();
        let first = d.selected.unwrap();
        d.insert_entry(output, false, &bus, 48000).unwrap();
        let second = d.selected.unwrap();
        let slot = d.model.nodes[first].signal.unwrap();
        assert_ne!(d.model.nodes[second].signal.unwrap(), slot);
        let other = d.model.nodes[second].display_title().to_owned();
        d.rename_node(first, "Cutoff").unwrap();
        assert_eq!(d.model.nodes[first].signal, Some(slot));
        assert_eq!(d.model.nodes[first].display_title(), "Cutoff");
        assert_eq!(d.model.nodes[second].display_title(), other);
        assert!(d.rename_node(second, "cutoff").is_err());
    }

    fn grouped_node(group: &str) -> Model {
        let mut model = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let id = model.add(Unit::Code, 0., 0.);
        model
            .set_code(id, &format!(r#"group "{group}"; out y; y = 1;"#))
            .unwrap();
        model
    }

    // SPEC.md §76.4 – Publicerad nodgrupp
    #[test]
    fn published_groups_update_for_both_project_and_saved_nodes() {
        let mut library = Library::default();
        library.resize([1120., 482.]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Tone.json");
        let model = grouped_node(" Generator ");
        model.save(&path).unwrap();
        library.refresh(vec![("My tone".into(), 1, model)]);
        library.add_file(&path).unwrap();
        library.filter = Filter::Category("Generator".into());
        library.search();
        assert_eq!(library.hits.len(), 2);
        library.query = "GENERATOR".into();
        for filter in [Filter::Project, Filter::User] {
            library.filter = filter;
            library.search();
            assert_eq!(library.hits.len(), 1);
        }
        library.filter = Filter::Category("Generator".into());
        library.refresh(vec![("My tone".into(), 1, grouped_node("Instrument"))]);
        assert_eq!(library.hits.len(), 1);
        assert!(matches!(
            library.entries[library.hits[0]].source,
            Source::File(_)
        ));
        grouped_node("Instrument").save(&path).unwrap();
        library.add_file(&path).unwrap();
        assert!(library.filter == Filter::All);
        assert!(
            !library
                .categories
                .iter()
                .any(|name| name.as_ref() == "Generator")
        );
        library.query.clear();
        library.filter = Filter::Category("Instrument".into());
        library.search();
        assert_eq!(library.hits.len(), 2);
    }

    // SPEC.md §76.4 – Publicerad nodgrupp
    #[test]
    fn overflowing_group_list_scrolls_and_follows_key_selection() {
        let mut library = Library::default();
        library.resize([1120., 482.]);
        library.refresh(
            (0..32)
                .map(|i| (format!("Voice{i}"), 1, grouped_node(&format!("Z{i:02}"))))
                .collect(),
        );
        assert_eq!(library.first_category, 0);
        for _ in 0..library.categories.len() {
            library.scroll_panel([30., 160.], -1.);
        }
        let (x, y, name) = library.category_buttons().last().unwrap();
        assert_eq!(name.as_ref(), "Z31");
        assert!(y + 20 <= 482 - 40);
        library.filter = library
            .filter_hit([(x + 5) as f32, (y + 5) as f32])
            .unwrap();
        library.search();
        assert_eq!(library.hits.len(), 1);
        assert_eq!(library.entries[library.hits[0]].name, "Voice31");
        library.cycle_category(1);
        assert!(library.filter == Filter::All);
        library.cycle_category(1);
        assert_eq!(library.first_category, 0);
    }

    fn input(d: &mut Designer, events: &[Input], bus: &Bus) {
        let mut keys = Keyboard::default();
        keys.inject(events);
        d.library_input(&mut keys, false, 0., bus, 48000).unwrap();
    }

    fn click(d: &mut Designer, point: Point, bus: &Bus) {
        d.mouse = point;
        d.library_input(&mut Keyboard::default(), true, 0., bus, 48000)
            .unwrap();
    }

    // SPEC.md §38.2 – Spårbindningar, §80 – Gemensam Stereo In
    #[test]
    fn fx_only_inputs_copy_and_rename_independently_of_shared_dsp() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.refresh_panel();
        let entry = |d: &Designer, unit| {
            d.library
                .entries
                .iter()
                .position(|entry| entry.source == Source::Factory(unit))
                .unwrap()
        };
        assert!(!d.library.hits.contains(&entry(&d, Unit::FxMono)));
        assert!(!d.library.hits.contains(&entry(&d, Unit::FxStereo)));
        d.mouse = [375., 16.];
        d.toolbar_click(&bus, 48000, &mut Keyboard::default())
            .unwrap();
        assert!(d.tracker.editing_fx);
        for unit in [Unit::FxMono, Unit::FxMono, Unit::FxStereo] {
            d.open_library(false);
            let index = entry(&d, unit);
            assert!(d.library.hits.contains(&index));
            d.insert_entry(index, false, &bus, 48000).unwrap();
        }
        let inputs = d.model.fx_inputs();
        assert_eq!(inputs, d.tracker.project.fx_inputs());
        assert_eq!(inputs.len(), 3);
        assert!(inputs[0].mono && inputs[1].mono && !inputs[2].mono);
        assert_ne!(inputs[0].id, inputs[1].id);
        d.tracker.project.set_track_input(0, inputs[0].id).unwrap();
        let ty = d.model.nodes[2].type_title().to_owned();
        d.rename_node(2, " Room ").unwrap();
        assert_eq!(d.model.nodes[2].type_title(), ty);
        assert_eq!(d.model.nodes[2].display_title(), "Room");
        assert_eq!(d.model.nodes[3].display_title(), inputs[1].name);
        assert!(d.rename_node(3, "rOoM").is_err());
        assert!(d.rename_node(2, "stereo in").is_err());
        assert_eq!(d.tracker.project.track_input(0), inputs[0].id);
        assert_eq!(d.tracker.project.fx_inputs(), d.model.fx_inputs());
        let mut next = d.model.clone();
        next.remove(2);
        d.replace(next, &bus, 48000).unwrap();
        assert_eq!(d.tracker.project.track_input(0), 0);
        assert_eq!(d.tracker.project.fx_inputs(), &inputs[1..]);
    }

    // SPEC.md §80 – Gemensam Stereo In, §38.2 – Spårbindningar
    #[test]
    fn stereo_in_copies_use_the_destination_graph_for_identity() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.mouse = [375., 16.];
        d.toolbar_click(&bus, 48000, &mut Keyboard::default())
            .unwrap();
        d.open_library(false);
        d.library.query = "audioin".into();
        d.library.search();
        let found: Vec<_> = d
            .library
            .hits
            .iter()
            .filter_map(|&id| match d.library.entries[id].source {
                Source::Factory(unit) => Some(unit),
                _ => None,
            })
            .collect();
        assert_eq!(found, [Unit::FxStereo]);
        assert_eq!(d.model.nodes[0].unit, Unit::FxStereo);
        assert!(d.model.nodes[0].fx_input.is_none());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Stereo.json");
        d.selected = Some(0);
        d.save_node(&path).unwrap();
        assert!(Library::default().add_file(&path).is_err());

        let insert = |d: &mut Designer, source: Source| {
            d.open_library(false);
            let id = d
                .library
                .hits
                .iter()
                .copied()
                .find(|&id| {
                    let e = &d.library.entries[id];
                    e.source == source && e.model.nodes[0].unit == Unit::FxStereo
                })
                .unwrap();
            d.insert_entry(id, false, &bus, 48000).unwrap();
            d.selected.unwrap()
        };
        let extra = insert(&mut d, Source::Project);
        let destination = d.model.nodes[extra].fx_input.clone().unwrap();
        assert_ne!(destination.id, 0);
        d.tracker
            .project
            .set_track_input(0, destination.id)
            .unwrap();
        d.save_node(&path).unwrap();
        assert!(Library::default().add_file(&path).is_err());
        d.library.add_file(&path).unwrap();

        let mut next = d.model.clone();
        next.remove(0);
        d.replace(next, &bus, 48000).unwrap();
        let restored = insert(&mut d, Source::File(path.clone()));
        assert!(d.model.nodes[restored].fx_input.is_none());
        assert_eq!(d.model.nodes[restored].display_title(), "Stereo In");
        assert_eq!(d.model.fx_inputs(), [destination.clone()]);
        let copy = insert(&mut d, Source::File(path));
        let other = d.model.nodes[copy].fx_input.as_ref().unwrap();
        assert_ne!(other.id, destination.id);
        assert_ne!(other.name, destination.name);
        assert_eq!(d.tracker.project.track_input(0), destination.id);
        assert_eq!(d.tracker.project.fx_inputs(), d.model.fx_inputs());
    }

    // SPEC.md §34.2 – READ och ACCUMULATE, §17.6 – Project DSP-editor
    #[test]
    fn project_float_factories_bind_in_declaration_order_and_validate_the_saved_name() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let insert = |d: &mut Designer, unit| {
            d.open_library(false);
            let index = d
                .library
                .entries
                .iter()
                .position(|e| e.source == Source::Factory(unit))
                .unwrap();
            d.insert_entry(index, false, &bus, 48000)
        };
        let empty = "global int i; global float buf[2]; const float gain = 1;";
        d.apply_project_code(empty.into(), &bus, 48000).unwrap();
        let before = d.model.clone();
        for unit in [Unit::Read, Unit::Accumulate] {
            assert!(insert(&mut d, unit).unwrap_err().contains("DSP"));
            assert_eq!(d.model, before);
        }
        let code = format!("{empty} accum float port; global float other;");
        d.apply_project_code(code.clone(), &bus, 48000).unwrap();
        d.model.nodes.clear();
        d.model.wires.clear();
        let input = d.model.add(Unit::FxStereo, 0., 0.);
        insert(&mut d, Unit::Accumulate).unwrap();
        let add = d.selected.unwrap();
        insert(&mut d, Unit::Read).unwrap();
        let read = d.selected.unwrap();
        let output = d.model.add(Unit::AudioOutput, 0., 0.);
        assert_eq!(d.model.nodes[add].inputs()[0].label(), "port");
        assert_eq!(d.model.nodes[read].output_label(0), Some("port"));
        assert!(d.model.connect(input, add, 0));
        assert!(d.model.connect(read, output, 0));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("send.json");
        d.model.save(&path).unwrap();
        for id in [read, add] {
            d.selected = Some(id);
            let standalone = dir.path().join(format!("node{id}.json"));
            d.save_node(&standalone).unwrap();
            d.library
                .add_file_in(&standalone, code.clone().into())
                .unwrap();
            let entry = d
                .library
                .entries
                .iter()
                .find(|e| e.source == Source::File(standalone.clone()))
                .unwrap();
            let saved = &entry.model.nodes[0];
            assert_eq!(saved.project_variable.as_deref(), Some("port"));
            assert_eq!(saved.source(), d.model.nodes[id].source());
        }
        let restored = Model::load_in(&path, code.clone().into()).unwrap();
        assert_eq!(d.model, restored);
        let mut voice = restored.build_lanes(48000, 1).unwrap().pop().unwrap();
        let mut frame = synthen::vm::Frame::default();
        for level in [0.25, 0.5, 0.] {
            frame.audio = [level, 0.];
            assert_eq!(voice.process(&mut frame).audio, [level, 0.]);
        }
        let persistent = Model::load_in(&path, "global float port = 0.125;".into()).unwrap();
        let mut voice = persistent.build_lanes(48000, 1).unwrap().pop().unwrap();
        for (level, expected) in [(0.25, 0.375), (0.5, 0.875), (0., 0.875)] {
            frame.audio = [level, 0.];
            assert_eq!(voice.process(&mut frame).audio, [expected, 0.]);
        }
        for incompatible in [
            "",
            "global int port;",
            "global float port[2];",
            "const float port = 1;",
        ] {
            assert!(Model::load_in(&path, incompatible.into()).is_err());
            assert!(
                d.apply_project_code(incompatible.into(), &bus, 48000)
                    .is_err()
            );
            assert_eq!(d.model, restored);
        }
    }

    // SPEC.md §10 – Bibliotekskategorier och fabriksbank, §5 – Modulbibliotek och miniatyrbilder, §80 – Gemensam Stereo In
    #[test]
    fn factory_categories_reach_each_template_once_with_keys_and_mouse() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.open_library(false);
        let all = d.library.hits.clone();
        let buttons: Vec<_> = d.library.category_buttons().collect();
        let mut seen = Vec::new();
        let mut screen = Screen::new(vec![0.; 640]);
        for (x, y, category) in buttons {
            input(&mut d, &[Input::Key(Key::Right, true)], &bus);
            assert!(d.library.filter == Filter::Category(category.clone()));
            let keyboard = d.library.hits.clone();
            assert!(!keyboard.is_empty());
            click(&mut d, [30., 117.], &bus);
            assert_eq!(d.library.hits, all);
            d.draw(&mut screen);
            assert!(x + 94 <= LEFT as i32 && y + 20 <= screen.height as i32 - 248);
            click(&mut d, [(x + 20) as f32, (y + 15) as f32], &bus);
            assert_eq!(d.library.hits, keyboard);
            for id in keyboard {
                let entry = &d.library.entries[id];
                assert_eq!(entry.category.as_ref(), Some(&category));
                let Source::Factory(unit) = entry.source else {
                    panic!("expected a factory node")
                };
                assert!(!seen.contains(&unit));
                seen.push(unit);
            }
        }
        assert_eq!(
            seen.len(),
            model::factory_units()
                .chain([Unit::TrackInput])
                .filter(|&u| u != Unit::FxStereo)
                .count()
        );
        click(&mut d, [30., 117.], &bus);
        assert_eq!(d.library.hits, all);
        input(&mut d, &[Input::Key(Key::Left, true)], &bus);
        assert!(matches!(d.library.filter, Filter::Category(_)));
        input(&mut d, &[Input::Key(Key::Right, true)], &bus);
        assert_eq!(d.library.hits, all);
    }

    // SPEC.md §10 – Bibliotekskategorier och fabriksbank, §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn category_combines_with_search_and_never_masks_other_tabs() {
        let mut d = Designer {
            selected: Some(0),
            ..Designer::default()
        };
        let bus = Bus::new();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Saved.json");
        d.save_node(&path).unwrap();
        d.open_library(false);
        d.library.add_file(&path).unwrap();
        let osc = d
            .library
            .entries
            .iter_mut()
            .find(|e| e.source == Source::Factory(Unit::Oscillator))
            .unwrap();
        osc.favorite = true;
        osc.recent = 1;
        for (tab, source) in [
            (152, Source::Factory(Unit::Oscillator)),
            (219, Source::Factory(Unit::Oscillator)),
            (295, Source::File(path)),
            (82, Source::Project),
        ] {
            click(&mut d, [33., 148.], &bus);
            assert!(matches!(d.library.filter, Filter::Category(_)));
            click(&mut d, [tab as f32, 117.], &bus);
            assert!(d.library.entries[d.library.hits[0]].source == source);
        }
        let (x, y, _) = d
            .library
            .category_buttons()
            .find(|(_, _, category)| category.as_ref() == "Source")
            .unwrap();
        click(&mut d, [(x + 20) as f32, (y + 15) as f32], &bus);
        let events: Vec<_> = "nOiSe".chars().map(Input::Character).collect();
        input(&mut d, &events, &bus);
        assert_eq!(d.library.hits.len(), 3);
        assert!(
            d.library
                .hits
                .iter()
                .all(|&id| d.library.entries[id].name.ends_with("Noise"))
        );
        let expected = d.library.entries[d.library.hits[1]].model.nodes[0].unit;
        input(
            &mut d,
            &[Input::Key(Key::Down, true), Input::Key(Key::Enter, true)],
            &bus,
        );
        assert_eq!(d.model.nodes[d.selected.unwrap()].unit, expected);
        d.open_library(true);
        assert!(d.library.filter == Filter::All);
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
            ("audioout", Unit::AudioOutput),
            ("mono", Unit::Output),
        ] {
            d.library.query = query.into();
            d.library.search();
            let factory = d
                .library
                .hits
                .iter()
                .filter_map(|&id| match d.library.entries[id].source {
                    Source::Factory(unit) => Some(unit),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if query == "Filter" {
                assert_eq!(factory.len(), 2);
                assert!(factory.contains(&expected) && factory.contains(&Unit::CombFilter));
            } else if query == "Saw" {
                assert_eq!(factory.len(), 2);
                assert!(factory.contains(&expected) && factory.contains(&Unit::Supersaw));
            } else {
                assert_eq!(factory, [expected]);
            }
        }
    }

    // SPEC.md §79.3 – Bibliotek och export
    #[test]
    fn preset_search_follows_saved_and_edited_definitions() {
        let mut library = Library::default();
        library.resize([1120., 482.]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Tone.json");
        let mut model = grouped_node("Generator");
        model.set_code(0, r#"group "Generator"; uparam mix; preset "Moon Dust" { mix = 31; } out y; y = mix;"#).unwrap();
        model.save(&path).unwrap();
        library.refresh(vec![("My tone".into(), 1, model.clone())]);
        library.add_file(&path).unwrap();
        library.filter = Filter::Category("Generator".into());
        library.query = "MOON DUST".into();
        library.search();
        assert_eq!(library.hits.len(), 2);
        model
            .set_code(0, &model.nodes[0].source().replace("Moon Dust", "Sunburst"))
            .unwrap();
        library.refresh(vec![("My tone".into(), 1, model)]);
        assert_eq!(library.hits.len(), 1);
        assert!(matches!(
            library.entries[library.hits[0]].source,
            Source::File(_)
        ));
        library.query = "sunburst".into();
        library.search();
        assert_eq!(library.hits.len(), 1);
        assert!(matches!(
            library.entries[library.hits[0]].source,
            Source::Project
        ));
    }

    // SPEC.md §77.1 – Fabriksbibliotek, §79.3 – Bibliotek och export
    #[test]
    fn delay_presets_find_a_single_fx_template() {
        let mut d = Designer::default();
        d.open_library(false);
        d.library.filter = Filter::Category(Arc::from("FX"));
        for query in ["delay", "echo", "reverb", "chorus", "flanger", "phaser"] {
            d.library.query = query.into();
            d.library.search();
            let names: Vec<_> = d
                .library
                .hits
                .iter()
                .map(|&i| &d.library.entries[i])
                .filter(|entry| matches!(entry.source, Source::Factory(_)))
                .map(|entry| entry.name.as_str())
                .collect();
            match query {
                "phaser" => assert!(names.is_empty()),
                "delay" => {
                    assert_eq!(names.iter().filter(|&&name| name == "Delay").count(), 1);
                    assert!(names.contains(&"Comb Filter"));
                }
                _ => assert_eq!(names, ["Delay"], "{query}"),
            }
        }
    }

    // SPEC.md §10 – Verktyg, ljudkällor och modulation, Audio Input och föregående utgång
    #[test]
    fn synthesis_templates_are_searchable_by_title() {
        let mut d = Designer::default();
        d.open_library(false);
        for unit in model::SYNTHESIS_UNITS {
            d.library.query = unit.title().to_owned();
            d.library.search();
            let entry = d
                .library
                .hits
                .iter()
                .map(|&id| &d.library.entries[id])
                .find(|e| e.source == Source::Factory(unit))
                .unwrap_or_else(|| panic!("Missing {unit:?}"));
            entry.thumbnail();
            assert_eq!(entry.model.nodes[0].source(), unit.source());
        }
    }

    // SPEC.md §10 – Distortion och digitala effekter samt Stereo, filter och dynamik
    // SPEC.md §77.1 – Fabriksbibliotek
    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn stereo_effects_are_searchable_editable_and_reopen_with_stereo_wires() {
        let mut d = Designer::default();
        d.open_library(false);
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "Distortion",
            "Bit Reducer",
            "Decimator",
            "Wavefolder",
            "Saturator",
            "DC Blocker",
            "Delay",
            "Comb Filter",
            "EQ",
            "Compressor",
            "Limiter",
        ] {
            d.library.query = name.to_owned();
            d.library.search();
            let entry = d
                .library
                .hits
                .iter()
                .map(|&id| &d.library.entries[id])
                .find(|e| e.name == name && matches!(e.source, Source::Factory(_)))
                .unwrap();
            entry.thumbnail();
            let mut m = entry.model.clone();
            let input = m.add(Unit::FxStereo, 0., 0.);
            let output = m.add(Unit::AudioOutput, 600., 0.);
            for (channel, (port, signal)) in [("l", "left"), ("r", "right")].into_iter().enumerate()
            {
                assert_eq!(m.nodes[0].inputs()[channel].name, port);
                assert_eq!(m.nodes[0].output_at(channel), Some(signal));
                assert!(m.connect_output(input, channel, 0, channel));
                assert!(m.connect_output(0, channel, output, channel));
            }
            let code = format!("{}\nleft = left * 0.5;", m.nodes[0].source());
            m.set_code(0, &code).unwrap();
            let first = m.nodes[0]
                .inputs()
                .iter()
                .position(|p| p.control.is_some())
                .unwrap();
            let max = m.nodes[0].inputs()[first].max;
            if let Some(changed) = m.nodes[0].mode_change(first, max) {
                m.nodes[0] = changed;
            } else {
                m.nodes[0].values[first] = max;
            }
            let path = dir.path().join(format!("{name}.json"));
            m.save(&path).unwrap();
            let restored = Model::load(&path).unwrap();
            assert_eq!(restored, m);
            restored.build_lanes(48000, 1).unwrap();
            restored.build_stack(48000).unwrap();
        }
    }

    // SPEC.md §5 – Projektets nodtyper, Modulbibliotek och miniatyrbilder
    #[test]
    fn project_filter_inserts_a_copy_and_refreshes_counts_before_group_edit() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let find = |d: &mut Designer| {
            d.open_library(false);
            d.mouse = [84., 118.];
            d.library_input(&mut Keyboard::default(), true, 0., &bus, 48000)
                .unwrap();
            input(
                d,
                &"OsC".chars().map(Input::Character).collect::<Vec<_>>(),
                &bus,
            );
            let entry = &d.library.entries[d.library.hits[0]];
            assert!(entry.source == Source::Project);
            assert_eq!(entry.model.nodes[0].unit, Unit::Oscillator);
            entry.instances
        };
        let initial = find(&mut d);
        assert!(initial > 0);
        let old = d.model.nodes[0].values.clone();
        input(&mut d, &[Input::Key(Key::Enter, true)], &bus);
        let id = d.selected.unwrap();
        assert_ne!(id, 0);
        d.model.nodes[id].values[1] = 0.375;
        assert_eq!(d.model.nodes[0].values, old);
        assert_eq!(find(&mut d), initial + 1);
        assert!(d.library.begin_details([161., 164.]));
        d.mouse = [650., 346.];
        d.library_input(&mut Keyboard::default(), true, 0., &bus, 48000)
            .unwrap();
        assert!(!d.library.open);
        assert!(d.draft.is_some());
    }

    // SPEC.md §5 – Projektets nodtyper, Modulbibliotek och miniatyrbilder
    #[test]
    fn imported_type_prefers_label_then_saved_name_then_file_stem() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Patchlet.json");
        let mut model = Model {
            project_code: Default::default(),
            nodes: vec![],
            wires: vec![],
        };
        let id = model.add(Unit::Code, 0., 0.);
        let mut library = Library::default();
        for (prefix, saved, expected) in [
            ("", None, "Patchlet"),
            ("", Some("Saved"), "Saved"),
            ("label \"Declared\";", Some("Saved"), "Declared"),
        ] {
            model
                .set_code(id, &format!("{prefix} out y; y=1;"))
                .unwrap();
            model.nodes[id].type_name = saved.map(str::to_owned);
            model.save(&path).unwrap();
            library.add_file(&path).unwrap();
            let entry = &library.entries[0];
            assert_eq!(entry.name, "Patchlet");
            assert_eq!(entry.model.nodes[0].type_name.as_deref(), Some(expected));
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
    fn search_filters_by_tags_and_inserts_at_pointer_or_cancels() {
        let mut d = Designer::default();
        let bus = Bus::new();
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
        d.open_library(true);
        let mut events: Vec<_> = "OSC WaVe".chars().map(Input::Character).collect();
        events.extend([Input::Key(Key::Down, true), Input::Key(Key::Enter, true)]);
        input(&mut d, &events, &bus);
        let id = d.selected.unwrap();
        assert_eq!(d.model.nodes[id].unit, Unit::Oscillator);
        assert_eq!(d.pos(id), pos);
        assert!(!d.editing());
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn factory_and_project_insertions_follow_their_own_definitions_across_reloads() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let insert = |d: &mut Designer, source: Source, name: &str| {
            d.open_library(false);
            let index = d
                .library
                .entries
                .iter()
                .position(|e| e.source == source && e.name == name)
                .unwrap();
            d.insert_entry(index, false, &bus, 48000).unwrap();
            d.selected.unwrap()
        };
        let factory = Source::Factory(Unit::Oscillator);
        let other = insert(&mut d, factory.clone(), "Oscillator");
        d.make_unique(other).unwrap();
        let separate = d.model.nodes[other].source();
        let name = d.node_type_info(other).unwrap().0;
        let changed = "out value; value = 0.125;";
        d.apply_group("Osc", changed, &bus, 48000).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instrument.json");
        d.model.save(&path).unwrap();
        let mut d = Designer::default();
        d.open_patch(&path, &bus, 48000).unwrap();
        let fresh = insert(&mut d, factory, "Oscillator");
        assert_eq!(d.model.nodes[fresh].source(), changed);
        assert_eq!(d.node_type_info(fresh).unwrap(), ("Osc".into(), 2));
        let copy = insert(&mut d, Source::Project, &name);
        assert_eq!(d.model.nodes[copy].source(), separate);
        assert_eq!(d.node_type_info(copy).unwrap(), (name, 2));
        d.create_patch(false, &bus, 48000).unwrap();
        assert_eq!(d.model.nodes[0].source(), changed);
        assert_eq!(d.node_type_info(0).unwrap(), ("Osc".into(), 3));
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn file_template_reuses_project_dsp_without_modifying_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("voice.json");
        let bus = Bus::new();
        let mut d = Designer {
            selected: Some(0),
            ..Designer::default()
        };
        let other_path = dir.path().join("detached.json");
        let other = d.model.add(Unit::Oscillator, 500., 200.);
        d.make_unique(other).unwrap();
        d.save_node(&path).unwrap();
        d.selected = Some(other);
        d.save_node(&other_path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let insert = |d: &mut Designer, path: &Path| {
            d.open_library(false);
            d.library.add_file(path).unwrap();
            let index = d
                .library
                .entries
                .iter()
                .position(|e| e.source == Source::File(path.into()))
                .unwrap();
            d.insert_entry(index, false, &bus, 48000).unwrap();
            d.selected.unwrap()
        };
        let first = insert(&mut d, &path);
        let name = d.node_type_info(first).unwrap().0;
        let changed = "out value; value = 0.25;";
        d.apply_group(&name, changed, &bus, 48000).unwrap();
        let detached = insert(&mut d, &other_path);
        assert_eq!(
            d.model.nodes[detached].source(),
            d.model.nodes[other].source()
        );
        assert_ne!(
            d.model.nodes[detached].type_id,
            d.model.nodes[first].type_id
        );
        let next = insert(&mut d, &path);
        assert_eq!(d.model.nodes[next].source(), changed);
        assert_eq!(d.node_type_info(next).unwrap(), (name.clone(), 2));
        let patch = dir.path().join("instrument.json");
        d.model.save(&patch).unwrap();
        let mut reopened = Designer::default();
        reopened.open_patch(&patch, &bus, 48000).unwrap();
        let again = insert(&mut reopened, &path);
        assert_eq!(reopened.model.nodes[again].source(), changed);
        assert_eq!(reopened.node_type_info(again).unwrap(), (name, 3));
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder, §10 – Voice och Global
    #[test]
    fn saved_node_inserts_independent_copies_and_needs_no_original_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("My voice.json");
        let mut d = Designer {
            selected: Some(0),
            ..Designer::default()
        };
        d.model.nodes[0].values[1] = 0.375;
        d.set_value(0, 8, 1., &Bus::new()).unwrap();
        d.model.nodes[0].global = true;
        d.save_node(&path).unwrap();
        let file = Model::load(&path).unwrap();
        assert_eq!(file.nodes.len(), 1);
        assert!(file.nodes[0].global);
        assert!(file.wires.is_empty());
        d.open_library(false);
        d.library.add_file(&path).unwrap();
        let mut events: Vec<_> = "MY voice".chars().map(Input::Character).collect();
        events.push(Input::Key(Key::Enter, true));
        input(&mut d, &events, &Bus::new());
        let first = d.selected.unwrap();
        assert_eq!(d.model.nodes[first].values, file.nodes[0].values);
        d.model.nodes[first].global = false;
        d.model.nodes[first].values[1] = 0.25;
        d.open_library(false);
        input(&mut d, &events, &Bus::new());
        assert_eq!(d.model.nodes[d.selected.unwrap()].values[1], 0.375);
        assert!(d.model.nodes[d.selected.unwrap()].global);
        assert!(!d.model.nodes[first].global);
        let patch = tmp.path().join("patch.json");
        d.model.save(&patch).unwrap();
        assert!(d.library.add_file(&patch).is_err());
        std::fs::remove_file(path).unwrap();
        let restored = Model::load(&patch).unwrap();
        assert_eq!(restored, d.model);
        restored.build(48000).unwrap();
    }

    // SPEC.md §5 – Platt patchdesigner, Modulbibliotek och miniatyrbilder
    #[test]
    fn reloading_a_node_refreshes_preview_but_keeps_favorites_and_history() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Voice.json");
        let mut d = Designer {
            selected: Some(0),
            ..Designer::default()
        };
        d.save_node(&path).unwrap();
        d.open_library(false);
        d.library.add_file(&path).unwrap();
        d.library.filter = Filter::User;
        d.library.search();
        d.draw(&mut Screen::new(vec![0.; 640]));
        let e = d.library.entries.last_mut().unwrap();
        assert!(e.picture.get().is_some());
        e.favorite = true;
        e.recent = 4;
        d.open_library(false);
        assert!(d.library.entries.last().unwrap().picture.get().is_some());
        d.model.nodes[0].values[0] = 2. / 16.;
        d.save_node(&path).unwrap();
        d.library.add_file(&path).unwrap();
        let e = d.library.entries.last().unwrap();
        assert!(e.picture.get().is_none());
        assert!(e.favorite);
        assert_eq!(e.recent, 4);
    }

    // SPEC.md §26 – Nodbibliotek i instrumentpanelen
    #[test]
    fn sidebar_scroll_favorite_search_drag_and_focus_share_the_visible_rows() {
        let bus = Bus::new();
        let mut screen = Screen::new(vec![0.; 640]);
        for (width, height) in [(1120, 690), (1600, 960)] {
            let mut d = Designer::default();
            d.toggle_tracker(&bus);
            d.viewport(width, height, [1.; 2], [0.; 2]);
            d.toggle_tracker(&bus);
            screen.resize(width, height);
            d.draw(&mut screen);
            let top = screen.pixels[..TOP as usize * width].to_vec();
            d.mouse = [165., 170.];
            d.draw(&mut screen);
            assert!(screen.pixels[..TOP as usize * width] == top);
            assert!(d.library.entries[0].estimate.get().is_some());
            assert!(!d.editing());
            let mut keys = Keyboard::default();
            let event = |d: &mut Designer, keys: &mut Keyboard, point: Point, click, wheel| {
                d.mouse = point;
                d.library_event(keys, click, false, wheel, &bus, 48000)
                    .unwrap()
            };
            let zoom = d.view().zoom;
            assert!(event(&mut d, &mut keys, [150., 165.], false, -1.));
            assert_eq!(d.view().zoom, zoom);
            assert!(!d.editing());
            assert_eq!(d.library.hit([150., 165.]), Some(1));
            let hit = d.library.hits[1];
            let before = d.model.clone();
            assert!(event(&mut d, &mut keys, [313., 151.], true, 0.));
            assert!(d.library.entries[hit].favorite);
            assert_eq!(d.model, before);
            assert!(event(&mut d, &mut keys, [158., 118.], true, 0.));
            assert_eq!(d.library.hits, [hit]);
            assert!(event(&mut d, &mut keys, [150., 165.], true, 0.));
            assert_eq!(d.model.nodes.len(), before.nodes.len() + 1);
            assert!(matches!(d.drag, Some(Drag::Move(..))));
            assert!(!event(&mut d, &mut keys, [150., 165.], false, 0.));
            d.release_drag(&bus, 48000).unwrap();
            assert!(d.drag.is_none());
            assert!(event(&mut d, &mut keys, [22., 118.], true, 0.));
            assert!(event(&mut d, &mut keys, [44., 80.], true, 0.));
            input(
                &mut d,
                &"chorus".chars().map(Input::Character).collect::<Vec<_>>(),
                &bus,
            );
            assert_eq!(d.library.hits.len(), 1);
            assert!(d.editing());
            assert!(!event(&mut d, &mut keys, [670., 248.], true, 0.));
            assert!(!d.editing());
            input(
                &mut d,
                &[
                    Input::Key(Key::Space, true),
                    Input::Character(' '),
                    Input::Character('x'),
                ],
                &bus,
            );
            assert_eq!(d.library.query, "x");
            input(&mut d, &[Input::Key(Key::Escape, true)], &bus);
            assert!(!d.editing());
            assert_eq!(d.library.query, "chorus");
            assert!(d.library.hit([170., 50.]).is_none());
            assert!(d.library.hit([170., d.canvas.bottom]).is_none());
        }
    }

    // SPEC.md §26 – Nodbibliotek i instrumentpanelen, §5 – Projektets nodtyper
    #[test]
    fn project_sidebar_drops_deleted_inactive_patch_types_and_counts() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let press = |d: &mut Designer, x, y| {
            d.mouse = [x, y];
            d.tracker_click(&bus, 48000, &mut Keyboard::default())
                .unwrap();
        };
        let initial = d.model.nodes.len();
        d.toggle_tracker(&bus);
        d.create_patch(true, &bus, 48000).unwrap();
        let mut copied = d.model.clone();
        copied.add(Unit::Delay, 0., 0.);
        d.replace(copied, &bus, 48000).unwrap();
        press(&mut d, 950., 150.);
        assert_eq!(d.tracker.active, 0);
        d.toggle_tracker(&bus);
        d.library.filter = Filter::Project;
        d.library.search();
        let total = |d: &Designer| {
            d.library
                .hits
                .iter()
                .map(|&i| d.library.entries[i].instances)
                .sum::<usize>()
        };
        // SPEC.md §80 – Gemensam Stereo In. Only Audio Output is visible here.
        let fx_nodes = d.tracker.instruments[d.tracker.fx_patch()]
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .filter(|node| node.unit == Unit::AudioOutput)
            .count();
        assert_eq!(total(&d), 2 * initial + 1 + fx_nodes);
        let delay = |d: &Designer| {
            d.library
                .hits
                .iter()
                .any(|&i| d.library.entries[i].model.nodes[0].unit == Unit::Delay)
        };
        assert!(delay(&d));
        d.toggle_tracker(&bus);
        press(&mut d, 1100., 176.);
        assert!(d.tracker_dialog_open());
        press(&mut d, 625., 277.);
        assert_eq!(d.tracker.instruments.len(), 2);
        d.toggle_tracker(&bus);
        assert!(!delay(&d));
        assert_eq!(total(&d), initial + fx_nodes);
    }

    // SPEC.md §26 – Nodbibliotek i instrumentpanelen
    #[test]
    fn quick_scroll_preserves_sidebar_and_stays_above_the_footer() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let (width, height) = (1280, 960);
        d.viewport(width, height, [1.; 2], [0.; 2]);
        let mut screen = Screen::new(vec![0.; 640]);
        screen.resize(width, height);
        d.mouse = [1160., 700.];
        d.draw(&mut screen);
        let before = screen.pixels.clone();
        d.open_library(true);
        input(
            &mut d,
            &[Input::Character('f'), Input::Character('x')],
            &bus,
        );
        assert!(d.library.hits.len() > d.library.rows());
        for _ in 0..d.library.hits.len() {
            input(&mut d, &[Input::Key(Key::Down, true)], &bus);
        }
        assert_eq!(d.library.cursor + 1, d.library.hits.len());
        d.draw(&mut screen);
        for (i, (a, b)) in before.iter().zip(&screen.pixels).enumerate() {
            if i % width < LEFT as usize || i / width >= height - 208 {
                assert_eq!(a, b, "unexpected pixel at {i}");
            }
        }
    }
}
