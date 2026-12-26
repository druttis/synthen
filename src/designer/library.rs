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
    File(PathBuf),
    Project,
}

struct Entry {
    source: Source,
    name: String,
    category: &'static str,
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
            Source::Factory(Unit::DelayReverb) => {
                ("FX", "factory stereo delay echo feedback reverb room damp")
            }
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
            Source::Factory(Unit::Chorus) => ("FX", "factory stereo modulation delay ensemble"),
            Source::Factory(Unit::Flanger) => ("FX", "factory stereo modulation delay feedback"),
            Source::Factory(Unit::Phaser) => ("FX", "factory stereo modulation allpass phase"),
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
            Source::Factory(Unit::AudioInput) => {
                ("Input", "factory audioin stereo lane left right")
            }
            Source::Factory(Unit::GlobalInput) => {
                ("Input", "factory globalin shared bus modulation vibrato")
            }
            Source::Factory(Unit::GlobalOutput) => {
                ("Output", "factory globalout shared bus modulation vibrato")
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
        for n in &model.nodes {
            search.push(' ');
            search.push_str(&n.unit.title().to_lowercase());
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
    fn thumbnail(&self) -> &Thumbnail {
        self.picture.get_or_init(|| Thumbnail::new(&self.model))
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Favorites,
    Recent,
    User,
    Project,
    Factory(&'static str),
}

const TABS: [(Filter, &str); 5] = [
    (Filter::All, "ALL"),
    (Filter::Favorites, "FAVORITES"),
    (Filter::Recent, "RECENT"),
    (Filter::User, "USER"),
    (Filter::Project, "PROJECT"),
];

#[derive(Default)]
pub(super) struct Library {
    pub(super) open: bool,
    pub(super) quick: bool,
    list: bool,
    anchor: Point,
    pub(super) bounds: Point,
    query: String,
    entries: Vec<Entry>,
    hits: Vec<usize>,
    cursor: usize,
    clock: u64,
    filter: Filter,
    categories: Vec<&'static str>,
    category_menu: bool,
    notice: String,
    details: Option<details::Details>,
}

impl Library {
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
            for u in model::factory_units() {
                let mut model = Model {
                    project_code: Default::default(),
                    nodes: vec![],
                    wires: vec![],
                };
                model.add(u, 0., 0.);
                let entry = Entry::new(Source::Factory(u), u.title().into(), model);
                self.categories.push(entry.category);
                self.put(entry);
            }
            self.categories.sort_unstable();
            self.categories.dedup();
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
        self.search();
    }

    fn cycle_category(&mut self, step: isize) {
        // Include All at both ends of a full traversal.
        let current = self
            .categories
            .iter()
            .position(|&name| self.filter == Filter::Factory(name))
            .map_or(0, |i| i + 1);
        let next = (current as isize + step).rem_euclid(self.categories.len() as isize + 1);
        self.filter = if next == 0 {
            Filter::All
        } else {
            Filter::Factory(self.categories[next as usize - 1])
        };
        self.search();
    }

    fn search(&mut self) {
        self.category_menu = false;
        let query = self.query.to_lowercase();
        self.hits = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let show = match self.filter {
                    Filter::All => true,
                    Filter::Favorites => e.favorite,
                    Filter::Recent => e.recent > 0,
                    Filter::User => matches!(e.source, Source::File(_)),
                    Filter::Project => e.source == Source::Project,
                    Filter::Factory(name) => {
                        matches!(e.source, Source::Factory(_)) && e.category == name
                    }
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
        node.type_name = synthen::dsp::compile_project(&model.project_code, &node.source())
            .map_err(|error| error.to_string())?
            .label
            .or_else(|| node.type_name.clone())
            .or(Some(name.clone()));
        self.put(Entry::new(Source::File(path.into()), name, model));
        Ok(())
    }
}

impl Designer {
    pub(super) fn open_library(&mut self, quick: bool) {
        self.drag = None;
        let project = self.project_nodes();
        let l = &mut self.library;
        l.open = true;
        l.bounds = [self.canvas.width, self.canvas.bottom];
        l.quick = quick;
        l.query.clear();
        l.notice.clear();
        l.filter = Filter::All;
        l.anchor = if quick {
            [
                self.mouse[0].clamp(LEFT + 12., l.bounds[0] - 40.),
                self.mouse[1].clamp(TOP + 12., l.bounds[1] - 32.),
            ]
        } else {
            [480., 190.]
        };
        l.refresh(project);
        for entry in &mut l.entries {
            if entry.model.project_code != self.model.project_code {
                entry.model.project_code = self.model.project_code.clone();
                entry.estimate.take();
            }
        }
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
            let mut next = self.model.clone();
            let id = next.nodes.len();
            next.nodes.push(node);
            self.replace(next, bus, rate)?;
            self.selected = Some(id);
            self.drag = drag.then_some(Drag::Move(id, [0., 0.]));
        }
        self.library.clock += 1;
        self.library.entries[index].recent = self.library.clock;
        self.library.open = false;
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
                    l.open = false;
                    return Ok(());
                }
                Input::Key(Key::Enter, true) => {
                    apply = l.hits.get(l.cursor).copied();
                    break;
                }
                Input::Key(Key::Down, true) => {
                    l.category_menu = false;
                    l.cursor = (l.cursor + 1).min(l.hits.len().saturating_sub(1))
                }
                Input::Key(Key::Left, true) if !l.quick => l.cycle_category(-1),
                Input::Key(Key::Right, true) if !l.quick => l.cycle_category(1),
                Input::Key(Key::Up, true) => {
                    l.category_menu = false;
                    l.cursor = l.cursor.saturating_sub(1);
                }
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
            l.category_menu = false;
            l.cursor = l
                .cursor
                .saturating_add_signed(if wheel > 0. { -1 } else { 1 })
                .min(l.hits.len().saturating_sub(1));
        }
        let mut drag = false;
        if clicked {
            let [x, y] = self.mouse;
            let menu = std::mem::take(&mut l.category_menu);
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
                l.filter = TABS[((x - 16.) / 140.) as usize].0;
                l.search();
            } else if (60. ..92.).contains(&y) {
                match x as i32 {
                    750..=793 => l.cycle_category(-1),
                    800..=1053 => l.category_menu = !menu,
                    1060..=1103 => l.cycle_category(1),
                    _ => {}
                }
            } else if menu && let Some(category) = l.category_hit(self.mouse) {
                l.filter = Filter::Factory(category);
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

    fn click(d: &mut Designer, point: Point, bus: &Bus) {
        d.mouse = point;
        d.library_input(&mut Keyboard::default(), true, 0., bus, 48000)
            .unwrap();
    }

    // SPEC.md §10 – Bibliotekskategorier och fabriksbank, §5 – Modulbibliotek och miniatyrbilder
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
            assert!(d.library.filter == Filter::Factory(category));
            let keyboard = d.library.hits.clone();
            assert!(!keyboard.is_empty());
            click(&mut d, [30., 75.], &bus);
            assert_eq!(d.library.hits, all);
            click(&mut d, [903., 75.], &bus);
            assert!(d.library.category_menu);
            d.draw(&mut screen);
            assert!(x + 174 <= screen.width as i32 && y + 32 <= screen.height as i32 - 180);
            click(&mut d, [(x + 20) as f32, (y + 15) as f32], &bus);
            assert!(!d.library.category_menu);
            assert_eq!(d.library.hits, keyboard);
            for id in keyboard {
                let entry = &d.library.entries[id];
                assert_eq!(entry.category, category);
                let Source::Factory(unit) = entry.source else {
                    panic!("expected a factory node")
                };
                assert!(!seen.contains(&unit));
                seen.push(unit);
            }
        }
        assert_eq!(seen.len(), model::factory_units().count());
        click(&mut d, [1082., 75.], &bus);
        assert_eq!(d.library.hits, all);
        input(&mut d, &[Input::Key(Key::Left, true)], &bus);
        assert!(matches!(d.library.filter, Filter::Factory(_)));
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
            (1, Source::Factory(Unit::Oscillator)),
            (2, Source::Factory(Unit::Oscillator)),
            (3, Source::File(path)),
            (4, Source::Project),
        ] {
            click(&mut d, [772., 75.], &bus);
            assert!(matches!(d.library.filter, Filter::Factory(_)));
            click(&mut d, [40. + tab as f32 * 140., 75.], &bus);
            assert!(d.library.entries[d.library.hits[0]].source == source);
        }
        let (x, y, _) = d
            .library
            .category_buttons()
            .find(|&(_, _, category)| category == "Source")
            .unwrap();
        click(&mut d, [903., 75.], &bus);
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
            ("reverb", Unit::DelayReverb),
            ("notch", Unit::Filter),
            ("audioin", Unit::AudioInput),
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
            "Chorus",
            "Flanger",
            "Phaser",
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
            let input = m.add(Unit::AudioInput, 0., 0.);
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
            m.nodes[0].values[2] = m.nodes[0].inputs()[2].max;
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
            d.mouse = [625., 76.];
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
        assert!(d.library.begin_details([60., 144.]));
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
        d.model.nodes[0].values[8] = 1.;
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
}
