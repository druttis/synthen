mod draw;
mod editor;
mod geometry;
mod library;
pub mod model;
mod node_dialog;
mod node_pool;
mod tracker;
pub use tracker::export_cli;

use crate::preview::{Bus, Edit};
use minifb::{Key, MouseButton, MouseMode, Window};
use model::Model;
use synthen::live::Event;

const LEFT: f32 = 336.;
const TOP: f32 = 62.;

const WIDTH: f32 = 196.;
const COMPACT_WIDTH: f32 = 164.;
const ROW: f32 = 32.;
type Point = [f32; 2];

#[derive(Clone, Copy)]
enum Drag {
    Move(usize, Point),
    Cable((usize, usize)),
    Press(usize, Point, Point),
    Pan(Point),
}

#[derive(Clone, Copy)]
struct View {
    offset: Point,
    zoom: f32,
}
impl Default for View {
    fn default() -> Self {
        Self {
            offset: [LEFT, TOP],
            zoom: 1.,
        }
    }
}
impl View {
    fn home(width: f32) -> Self {
        // Leave room for the default patch's output and connector at minimum width.
        Self {
            zoom: if width - LEFT < 864. { 0.9 } else { 1. },
            ..Self::default()
        }
    }

    fn world(self, [x, y]: Point) -> Point {
        [
            (x - self.offset[0]) / self.zoom,
            (y - self.offset[1]) / self.zoom,
        ]
    }
    fn screen(self, [x, y]: Point) -> Point {
        [
            x * self.zoom + self.offset[0],
            y * self.zoom + self.offset[1],
        ]
    }
}

#[derive(Default)]
pub struct Designer {
    model: Model,
    tracker: tracker::Tracker,
    settings: tracker::settings::Settings,
    canvas: geometry::Canvas,
    viewport_view: View,
    code_metadata: model::Metadata,
    selected: Option<usize>,
    drag: Option<Drag>,
    mouse: Point,
    left: bool,
    right: bool,
    message: String,
    draft: Option<editor::Editor>,
    paused_dsp: Option<editor::Editor>,
    library: library::Library,
    code_at: Option<Point>,
    last_node_click: Option<(usize, Point, std::time::Instant)>,
    dialogs: Vec<node_dialog::Dialog>,
    parked: std::collections::BTreeMap<usize, Vec<node_dialog::Dialog>>,
}

impl Designer {
    pub fn code_open(&self) -> bool {
        self.draft.is_some()
    }

    fn dsp_open(&self) -> bool {
        self.draft.as_ref().is_some_and(editor::Editor::is_project)
    }

    fn open_dsp(&mut self) {
        if self.draft.is_none() {
            self.drag = None;
            self.last_node_click = None;
            self.draft = Some(
                self.paused_dsp
                    .take()
                    .unwrap_or_else(|| editor::Editor::project(&self.model.project_code)),
            );
        }
    }

    fn leave_dsp(&mut self) {
        if self.dsp_open() {
            self.paused_dsp = self.draft.take();
        }
    }

    fn clear_dsp(&mut self) {
        self.paused_dsp = None;
        if self.dsp_open() {
            self.draft = None;
        }
    }

    pub fn editing(&self) -> bool {
        self.draft.is_some()
            || self.editing_node_name()
            || self.library.open
            || self.tracker_dialog_open()
    }

    fn apply_code(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        let draft = self.draft.as_ref().ok_or("No code selected")?;
        if draft.is_project() {
            return self.apply_project_code(draft.source(), bus, rate);
        }
        if let Some((name, _)) = draft.group.clone() {
            return self.apply_group(&name, &draft.source(), bus, rate);
        }
        if let Some(id) = draft.id {
            let (name, _) = self.node_type_info(id)?;
            return self.apply_group(&name, &draft.source(), bus, rate);
        }
        let mut next = self.model.clone();
        let [x, y] = self
            .code_at
            .unwrap_or_else(|| self.view().world([LEFT + 160., 205.]));
        let id = next.add(model::Unit::Code, x, y);
        next.set_code(id, &draft.source())?;
        self.assign_name(&mut next, id)?;
        next.nodes[id].metadata = self.code_metadata.clone();
        self.replace(next, bus, rate)?;
        self.selected = Some(id);
        self.draft = None;
        Ok(())
    }

    fn view(&self) -> View {
        self.viewport_view
    }

    fn pos(&self, id: usize) -> Point {
        let n = &self.model.nodes[id];
        [n.x, n.y]
    }

    fn input(&self, id: usize, i: usize) -> Point {
        let [x, y] = self.pos(id);
        [x, y + self.model.nodes[id].input_y(i)]
    }

    fn output(&self, id: usize, output: usize) -> Point {
        let [x, y] = self.pos(id);
        [x + COMPACT_WIDTH, y + self.model.nodes[id].output_y(output)]
    }

    fn hit_input(&self, p: Point) -> Option<(usize, usize)> {
        for id in (0..self.model.nodes.len()).rev() {
            for i in 0..self.model.nodes[id].values.len() {
                if self.model.nodes[id].connectable(i) && near(p, self.input(id, i)) {
                    return Some((id, i));
                }
            }
            if self.node_contains(id, p) {
                return None;
            }
        }
        None
    }
    fn wired(&self, to: usize, input: usize) -> bool {
        self.model
            .wires
            .iter()
            .any(|w| w.to == to && w.input == input)
    }

    fn replace(&mut self, new: Model, bus: &Bus, rate: u32) -> Result<(), String> {
        self.replace_models(vec![(self.tracker.active_index(), new)], bus, rate)?;
        self.last_node_click = None;
        self.sync_node_names();
        self.message.clear();
        Ok(())
    }

    fn apply_preset(&mut self, id: usize, index: usize, bus: &Bus) -> Result<(), String> {
        let node = self.model.nodes.get(id).ok_or("Unknown node")?;
        let next = node.preset_change(id, index)?;
        self.apply_control_batch(id, next, bus)
    }

    fn apply_control_batch(
        &mut self,
        id: usize,
        next: model::Node,
        bus: &Bus,
    ) -> Result<(), String> {
        let node = &mut self.model.nodes[id];
        let mut batch = crate::preview::ControlBatch::default();
        let mut changed = false;
        for (index, (&old, &new)) in node.values.iter().zip(&next.values).enumerate() {
            if old.to_bits() != new.to_bits() {
                batch.insert(index, new);
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        // One slot per destination, with the designer as the only producer.
        let instrument = self.tracker.active_is_instrument();
        let fx = self.tracker.active_is_fx();
        bus.check_patch_queues(instrument, fx)?;
        let patch = self.tracker.active_index();
        if bus.playing_row().is_some() {
            bus.song_controls(patch, id, batch)?;
        }
        if fx {
            bus.set_preview_controls(patch, id, batch)?;
        }
        if instrument {
            bus.edit(Edit::SetBatch(id, batch))?;
        }
        *node = next;
        self.library.invalidate();
        Ok(())
    }

    fn set_value(&mut self, id: usize, i: usize, value: f32, bus: &Bus) -> Result<(), String> {
        let node = &mut self.model.nodes[id];
        let value = node.inputs()[i].control_value(value);
        node.check_setting(id, i, value)?;
        if node.values[i] != value {
            if let Some(next) = node.mode_change(i, value) {
                return self.apply_control_batch(id, next, bus);
            }
            bus.check_patch_queues(
                self.tracker.active_is_instrument(),
                self.tracker.active_is_fx(),
            )?;
            let patch = self.tracker.active_index();
            if bus.playing_row().is_some() {
                bus.song_control(patch, id, i, value)?;
            }
            if self.tracker.active_is_fx() {
                bus.set_preview_control(patch, id, i, value)?;
            }
            if self.tracker.active_is_instrument() {
                bus.edit(Edit::Set(id, i, value))?;
            }
            node.values[i] = value;
            self.library.invalidate();
        }
        Ok(())
    }

    fn file(&mut self, save: bool, bus: &Bus, rate: u32) -> Result<(), String> {
        bus.send(Event::ReleaseKeyboard);
        let dialog = rfd::FileDialog::new().add_filter("Synthen patch", &["json"]);
        if save {
            if let Some(path) = dialog.set_file_name("instrument.json").save_file() {
                self.model.save(&path)?;
                self.message = format!("Saved {}", path.display());
            }
        } else if let Some(path) = dialog.pick_file() {
            self.open_patch(&path, bus, rate)?;
        }
        Ok(())
    }

    fn open_patch(&mut self, path: &std::path::Path, bus: &Bus, rate: u32) -> Result<(), String> {
        let mut imported = Model::load_in(path, self.model.project_code.clone())?;
        node_pool::validate_type_ids(std::slice::from_ref(&imported))?;
        self.remap_import(&mut imported);
        self.replace(imported, bus, rate)?;
        self.dialogs.clear();
        self.selected = None;
        self.drag = None;
        self.viewport_view = View::home(self.canvas.width);
        self.message = format!("Opened {}", path.display());
        Ok(())
    }

    fn delete(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        if let Some(id) = self.selected {
            let mut next = self.model.clone();
            next.remove(id);
            self.replace(next, bus, rate)?;
            self.dialogs.retain_mut(|d| {
                if d.id == id {
                    return false;
                }
                d.id -= usize::from(d.id > id);
                true
            });
            self.refresh_dialog_stats();
            self.selected = None;
            self.drag = None;
        }
        Ok(())
    }

    fn press(
        &mut self,
        bus: &Bus,
        rate: u32,
        keys: &mut crate::keyboard::Keyboard,
    ) -> Result<(), String> {
        let [x, y] = self.mouse;
        self.message.clear();
        if y < TOP {
            self.last_node_click = None;
            return self.toolbar_click(bus, rate, keys);
        }
        if y >= self.canvas.bottom {
            return Ok(());
        }
        if x < LEFT {
            return self.panel_click(bus, rate, keys);
        }
        let p = self.view().world(self.mouse);
        for id in (0..self.model.nodes.len()).rev() {
            let n = &self.model.nodes[id];
            if let Some(output) = (0..n.output_count()).find(|&i| near(p, self.output(id, i))) {
                self.last_node_click = None;
                self.drag = Some(Drag::Cable((id, output)));
                return Ok(());
            }
            let [nx, ny] = self.pos(id);
            let (dx, dy) = (p[0] - nx, p[1] - ny);
            if !self.node_contains(id, p) {
                continue;
            }
            self.selected = Some(id);
            self.drag = Some(Drag::Press(id, [dx, dy], self.mouse));
            return Ok(());
        }
        self.last_node_click = None;
        self.selected = None;
        let [ox, oy] = self.view().offset;
        self.drag = Some(Drag::Pan([x - ox, y - oy]));
        Ok(())
    }

    fn release_drag(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        let [x, y] = self.mouse;
        let p = self.view().world(self.mouse);
        let drag = self.drag.take();
        if let Some(Drag::Press(id, _, start)) = drag {
            self.node_click(id, start);
        }
        if let Some(Drag::Cable((from, output))) = drag
            && self.dialog_at(self.mouse).is_none()
            && (LEFT..self.canvas.width).contains(&x)
            && (TOP..self.canvas.bottom).contains(&y)
            && let Some((to, i)) = self.hit_input(p)
        {
            let mut next = self.model.clone();
            if next.connect_output(from, output, to, i) {
                self.replace(next, bus, rate)?;
            }
        }
        Ok(())
    }
    fn patch_context(&mut self, p: Point, shift: bool, bus: &Bus, rate: u32) -> Result<(), String> {
        if let Some((id, i)) = self.hit_input(p) {
            if let Some(w) = self
                .model
                .wires
                .iter()
                .rposition(|w| w.to == id && w.input == i)
            {
                let mut next = self.model.clone();
                next.wires.remove(w);
                self.replace(next, bus, rate)?;
            }
        } else if shift
            && let Some(id) = (0..self.model.nodes.len())
                .rev()
                .find(|&id| self.node_contains(id, p))
            && p[1] - self.pos(id)[1] < 30.
        {
            let mut next = self.model.clone();
            next.nodes[id].global = !next.nodes[id].global;
            self.replace(next, bus, rate)?;
            self.selected = Some(id);
        }
        Ok(())
    }

    fn interact(
        &mut self,
        window: &mut Window,
        bus: &Bus,
        rate: u32,
        keys: &mut crate::keyboard::Keyboard,
    ) -> Result<(), String> {
        if !window.is_active() {
            self.cancel_drag();
            return Ok(());
        }
        let (x, y) = window.get_mouse_pos(MouseMode::Pass).unwrap_or((-1., -1.));
        self.mouse = self.canvas.logical([x, y]);
        let [x, y] = self.mouse;
        let left = window.get_mouse_down(MouseButton::Left);
        let right = window.get_mouse_down(MouseButton::Right);
        let inside =
            (0. ..self.canvas.width).contains(&x) && (0. ..self.canvas.bottom + 208.).contains(&y);
        let clicked = inside && left && !self.left;
        let context = inside && right && !self.right;
        self.left = left;
        self.right = right;

        if context
            || (clicked && (x < LEFT || y < TOP || y >= self.canvas.bottom))
            || keys.pressed(Key::Space)
            || window.get_scroll_wheel().is_some_and(|(_, y)| y != 0.)
        {
            self.last_node_click = None;
        }
        if let Some(editor) = &mut self.draft {
            let size = (
                self.canvas.width as usize,
                self.canvas.bottom as usize + 208,
            );
            let toolbar_click = clicked && y < 32. && editor.shows_toolbar();
            match editor.update(keys, self.mouse, clicked, size) {
                editor::Action::Cancel => self.draft = None,
                editor::Action::Apply => {
                    if let Err(error) = self.apply_code(bus, rate)
                        && let Some(editor) = &mut self.draft
                    {
                        editor.error = error;
                    }
                }
                editor::Action::Stay => {
                    if toolbar_click && editor.shows_toolbar() {
                        return self.toolbar_click(bus, rate, keys);
                    }
                }
            }
            return Ok(());
        }
        if self.settings.open || self.tracker_dialog_open() {
            if clicked {
                self.tracker_click(bus, rate, keys)?;
            }
            return Ok(());
        }
        if self.route_dialogs(keys, clicked, left, context, bus, rate) {
            return Ok(());
        }
        let wheel = if self.node_dialog_open() && self.dialog_at(self.mouse).is_some() {
            0.
        } else {
            window.get_scroll_wheel().map_or(0., |(_, y)| y)
        };
        if !self.tracking() && self.library_event(keys, clicked, context, wheel, bus, rate)? {
            return Ok(());
        }
        if keys.pressed(Key::F2) {
            return Ok(());
        }
        if self.tracking() {
            if context && self.open_track_menu(bus, rate)? {
                return Ok(());
            }
            if clicked {
                self.tracker_click(bus, rate, keys)?;
            }
            if let Some((_, wheel)) = window.get_scroll_wheel()
                && wheel != 0.
            {
                if x < 158. {
                    self.tracker
                        .select_relative(if wheel > 0. { -1 } else { 1 });
                } else if x >= self.canvas.width - tracker::SIDE as f32 {
                    self.tracker
                        .scroll_patches(if wheel > 0. { -1 } else { 1 }, self.canvas.bottom as i32);
                } else {
                    self.tracker.step(if wheel > 0. { -1 } else { 1 });
                }
            }
            return Ok(());
        }
        if keys.pressed(Key::Space) {
            return self.library_input(keys, false, 0., bus, rate);
        }
        if keys.pressed(Key::Delete) {
            self.delete(bus, rate)?;
        }
        if clicked {
            return self.press(bus, rate, keys);
        }
        let p = self.view().world(self.mouse);
        if (LEFT..self.canvas.width).contains(&x) && (TOP..self.canvas.bottom).contains(&y) {
            if context && self.drag.is_none() {
                self.patch_context(
                    p,
                    window.is_key_down(Key::LeftShift) || window.is_key_down(Key::RightShift),
                    bus,
                    rate,
                )?;
            }
            if self.drag.is_none() && wheel != 0. {
                let v = &mut self.viewport_view;
                v.zoom = (v.zoom * 1.12f32.powf(wheel)).clamp(0.8, 1.8);
                v.offset = [x - p[0] * v.zoom, y - p[1] * v.zoom];
            }
        }
        if !left {
            return self.release_drag(bus, rate);
        }
        if let Some(Drag::Press(id, offset, start)) = self.drag
            && node_dialog::moved(start, self.mouse)
        {
            self.last_node_click = None;
            self.drag = Some(Drag::Move(id, offset));
        }
        match self.drag {
            Some(Drag::Move(id, [dx, dy]))
                if (LEFT..self.canvas.width).contains(&x)
                    && (TOP..self.canvas.bottom).contains(&y) =>
            {
                let node = &mut self.model.nodes[id];
                let target = snap([p[0] - dx, p[1] - dy]);
                [node.x, node.y] = target;
            }
            Some(Drag::Pan([dx, dy])) => self.viewport_view.offset = [x - dx, y - dy],
            _ => {}
        }
        Ok(())
    }

    pub fn update(
        &mut self,
        window: &mut Window,
        bus: &Bus,
        rate: u32,
        keys: &mut crate::keyboard::Keyboard,
    ) {
        bus.collect();
        self.tracker.sync_transport(bus);
        self.poll_export();
        if let Err(e) = self.interact(window, bus, rate, keys) {
            self.message = e;
            self.drag = None;
        }
        self.refresh_panel();
    }
}

fn snap(p: Point) -> Point {
    p.map(|n| (n / 8.).round() * 8.)
}

fn near(a: Point, b: Point) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= 12.
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §79.1 – Deklaration och värden, §79.2 – Nodfönster och ljud
    // SPEC.md §107 – Gemensam normalisering
    #[test]
    fn presets_resolve_hidden_defaults_per_instance_and_survive_source_edits() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let source = r#"
            enum Mode { Ms, Sync };
            in signal;
            param u16 time range 1, 1000 default 250 {
                when mode == Mode.Sync { label "Division" range 1, 64 default 8 }
            };
            param Mode mode;
            nparam trim default -16 {
                when mode == Mode.Sync { visible false default 32 }
            };
            preset "Original" {}
            preset "Same values" {}
            preset "Tempo" { mode = Mode.Sync; }
            out y;
            y = signal * trim;
        "#;
        let [a, b] = std::array::from_fn(|_| {
            let id = d.model.add(model::Unit::Code, 0., 0.);
            d.model.set_code(id, source).unwrap();
            id
        });
        assert!(d.model.connect(0, a, 0));
        let wires = d.model.wires.clone();
        let other = d.model.nodes[b].clone();
        assert_eq!(other.matching_preset(), Some(0));
        d.set_value(a, 1, 12., &bus).unwrap();
        d.set_value(a, 3, 0.75, &bus).unwrap();
        assert_eq!(d.model.nodes[a].matching_preset(), None);
        d.apply_preset(a, 2, &bus).unwrap();
        let node = &d.model.nodes[a];
        assert_eq!(node.matching_preset(), Some(2));
        assert_eq!(node.values, [0., 8., 1., 0.5]);
        assert!(node.hidden(3));
        assert_eq!(node.inputs()[1].label(), "Division");
        assert_eq!(node.inputs()[1].max, 64.);
        assert_eq!(d.model.nodes[b], other);
        assert_eq!(d.model.wires, wires);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("presets.json");
        d.model.save(&path).unwrap();
        d.model = Model::load(&path).unwrap();
        assert_eq!(d.model.nodes[a].source(), source);
        assert_eq!(d.model.nodes[a].matching_preset(), Some(2));
        let changed = source.replace("mode = Mode.Sync;", "mode = Mode.Sync; time = 16;");
        d.model.set_code(a, &changed).unwrap();
        assert_eq!(d.model.nodes[a].values, [0., 8., 1., 0.5]);
        assert_eq!(d.model.nodes[a].matching_preset(), None);
        d.apply_preset(a, 2, &bus).unwrap();
        assert_eq!(d.model.nodes[a].values[1], 16.);
        d.apply_preset(a, 1, &bus).unwrap();
        assert_eq!(d.model.nodes[a].matching_preset(), Some(0));
        assert!(!d.model.nodes[a].hidden(3));
        assert_eq!(d.model.nodes[a].values, other.values);
    }

    // SPEC.md §79.2 – Nodfönster och ljud, §70.1 – Stämning och migrering
    #[test]
    fn invalid_global_preset_and_full_queue_leave_all_controls_unchanged() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let source = format!(
            r#"preset "Voice" {{ level = 0.25; mode = Mode.Note; }}
               preset "Global" {{ mode = Mode.Sync; level = 0.5; }}
               {}"#,
            d.model.nodes[0].source()
        );
        d.model.set_code(0, &source).unwrap();
        d.set_value(0, model::Node::OSC_MODE, 1., &bus).unwrap();
        d.model.nodes[0].global = true;
        let before = d.model.clone();
        assert!(d.apply_preset(0, 0, &bus).unwrap_err().contains("Global"));
        assert_eq!(d.model, before);
        assert!(d.apply_preset(0, 2, &bus).is_err());
        while bus.edit(Edit::Set(0, 1, 1.)).is_ok() {}
        assert!(d.apply_preset(0, 1, &bus).is_err());
        assert_eq!(d.model, before);
    }

    // SPEC.md §79.2 – Nodfönster och ljud
    // SPEC.md §107 – Gemensam normalisering
    #[test]
    fn live_preset_updates_both_channels_without_restarting_state() {
        let mut d = Designer::default();
        d.model.nodes.clear();
        d.model.wires.clear();
        let source = d.model.add(model::Unit::Code, 0., 0.);
        d.model.set_code(source, "out x; x = 0.5;").unwrap();
        let id = d.model.add(model::Unit::Code, 0., 0.);
        d.model
            .set_code(
                id,
                r#"
            param f32 gain default 0.5;
            in signal;
            uparam level default 32;
            preset "Hot" { gain = 1; level = 96; }
            float state;
            audioout l,r;
            state += 0.125;
            l = state * gain;
            r = signal * level;
        "#,
            )
            .unwrap();
        assert!(d.model.connect(source, id, 1));
        let mut pool = d.model.build(48000).unwrap();
        let bus = Bus::new();
        bus.send(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        let mut frame = [0f32; 2];
        bus.render(&mut pool, &mut frame, 2);
        assert_eq!(frame, [0.0625, 0.125]);
        d.apply_preset(id, 0, &bus).unwrap();
        bus.render(&mut pool, &mut frame, 2);
        assert_eq!(frame, [0.25, 0.375]);
        d.set_value(id, 2, 0.5, &bus).unwrap();
        assert_eq!(d.model.nodes[id].matching_preset(), None);
        bus.render(&mut pool, &mut frame, 2);
        assert_eq!(frame, [0.375, 0.25]);
    }

    // SPEC.md §5 – Redigering av kodnoder, §8 – Verifiering av gränssnittet
    #[test]
    fn add_edit_and_reopen_code_with_control() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = crate::keyboard::Keyboard::default();
        let mut screen = crate::screen::Screen::new(vec![0.; 640]);
        d.open_library(false);
        keys.inject(
            &"dsp script"
                .chars()
                .map(crate::keyboard::Input::Character)
                .collect::<Vec<_>>(),
        );
        d.library_input(&mut keys, false, 0., &bus, 48000).unwrap();
        keys.reset();
        d.mouse = [166., 168.];
        d.press(&bus, 48000, &mut keys).unwrap();
        d.draw(&mut screen);
        assert!(d.editing());
        d.apply_code(&bus, 48000).unwrap();
        let id = d.selected.unwrap();
        let [x, y] = d.pos(id);
        d.mouse = d.view().screen([x + 100., y + 17.]);
        d.double_click_dsp(id, &bus);
        assert_eq!(d.draft.as_ref().unwrap().id, Some(id));
        d.draft = Some(editor::Editor::new(
            Some(id),
            "param amount; out y; y = amount;".into(),
        ));
        d.apply_code(&bus, 48000).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instrument.json");
        d.model.save(&path).unwrap();
        let mut reopened = Designer::default();
        reopened
            .replace(Model::load(&path).unwrap(), &bus, 48000)
            .unwrap();
        reopened.draw(&mut screen);
        reopened.drag_control(id, 0, 0.75, &bus);
        assert_eq!(reopened.model.nodes[id].values, [0.5]);
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn compile_errors_and_resource_limits_keep_draft_and_playing_graph() {
        let mut editor = Designer::default();
        let initial = editor.model.clone();
        let bus = Bus::new();
        for source in ["out a;\na = missing;", "float huge[4000000];"] {
            editor.draft = Some(editor::Editor::new(None, source.into()));
            let error = editor.apply_code(&bus, 48000).unwrap_err();
            if source.contains("missing") {
                assert!(error.starts_with("2:5:"), "{error}");
            }
            assert_eq!(editor.draft.as_ref().unwrap().source(), source);
            assert_eq!(editor.model, initial);
        }
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn live_code_knob_targets_visible_port_after_implicit_bindings() {
        let bus = Bus::new();
        let mut designer = Designer::default();
        let mut pool = designer.model.build(48000).unwrap();
        designer.draft = Some(editor::Editor::new(
            None,
            "gtin g,t; float z; param amount; audioout l,r; l=amount; r=amount;".into(),
        ));
        designer.apply_code(&bus, 48000).unwrap();
        designer.drag_control(designer.selected.unwrap(), 0, 0.75, &bus);
        bus.send(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        let mut frame = [0f32; 2];
        bus.render(&mut pool, &mut frame, 2);
        assert!((frame[0] - 0.5).abs() < 0.001);
        assert_eq!(frame[0], frame[1]);
    }

    // SPEC.md §5 – Visuell patchning
    #[test]
    fn covered_ports_cannot_be_connected_through_another_node() {
        let mut editor = Designer::default();
        let port = editor.input(2, 0);
        assert_eq!(editor.hit_input(port), Some((2, 0)));
        editor
            .model
            .add(model::Unit::Oscillator, port[0] - 60., port[1] - 30.);
        assert_eq!(editor.hit_input(port), None);
    }
}
