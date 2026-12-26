mod draw;
mod editor;
mod geometry;
mod library;
pub mod model;
mod node_pool;
mod tracker;
pub use tracker::export_cli;

use crate::preview::{Bus, Edit};
use minifb::{Key, MouseButton, MouseMode, Window};
use model::{Model, UNITS};
use synthen::live::Event;

const LEFT: f32 = 184.;
const TOP: f32 = 62.;

const WIDTH: f32 = 196.;
const UNIT_ROW: i32 = 30;
const ROW: f32 = 32.;
type Point = [f32; 2];

#[derive(Clone, Copy)]
enum Drag {
    Move(usize, Point),
    Cable((usize, usize)),
    Slider(usize, usize, f32),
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
    exporting: Option<std::thread::JoinHandle<Result<String, String>>>,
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
    library: library::Library,
    code_at: Option<Point>,
    title_click: Option<(usize, std::time::Instant)>,
    rename_node: Option<node_pool::Rename>,
}

impl Designer {
    pub fn code_open(&self) -> bool {
        self.draft.is_some() && !self.tracking()
    }

    pub fn editing(&self) -> bool {
        self.draft.is_some()
            || self.rename_node.is_some()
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
        let mut next = self.model.clone();
        let id = draft.id.unwrap_or_else(|| {
            let [x, y] = self
                .code_at
                .unwrap_or_else(|| self.view().world([464., 305.]));
            next.add(model::Unit::Code, x, y)
        });
        next.set_code(id, &draft.source())?;
        let (rename, same_program) = self.assign_name(&mut next, id, draft.id)?;
        if draft.id.is_none() {
            next.nodes[id].metadata = self.code_metadata.clone();
        }
        if same_program && self.model.nodes[id].values == next.nodes[id].values {
            self.model = next;
            self.sync_node_names();
        } else {
            self.replace(next, bus, rate)?;
        }
        if let Some(name) = rename {
            self.set_type_title(id, name);
        }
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
        [x, y + self.mode(id).input_y(&self.model.nodes[id], i)]
    }

    fn output(&self, id: usize, output: usize) -> Point {
        let [x, y] = self.pos(id);
        [
            x + self.mode(id).width(),
            y + self.mode(id).output_y(&self.model.nodes[id], output),
        ]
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
        if !self.tracker.active_is_instrument() && !self.tracker.active_is_fx() {
            new.graph()?;
        }
        bus.check_patch_queues(
            self.tracker.active_is_instrument(),
            self.tracker.active_is_fx(),
        )?;
        self.tracker.replace_playing_patch(&new, bus, rate)?;
        if self.tracker.active_is_fx() {
            self.preview_with_model(&new, bus, rate)?;
        }
        if self.tracker.active_is_instrument() {
            bus.edit(Edit::Replace(new.build(rate)?))?;
        }
        self.model = new;
        self.sync_node_names();
        self.message.clear();
        Ok(())
    }

    fn parameter(&mut self, id: usize, i: usize, x: f32, bus: &Bus) -> Result<(), String> {
        if self.model.nodes[id].inputs()[i].signal_only() {
            return Ok(());
        }
        let fraction = ((x - 14.) / (WIDTH - 28.)).clamp(0., 1.);
        let node = &mut self.model.nodes[id];
        let input = &node.inputs()[i];
        let value = input.slider_value(fraction);
        self.set_value(id, i, value, bus)
    }

    fn set_value(&mut self, id: usize, i: usize, value: f32, bus: &Bus) -> Result<(), String> {
        let node = &mut self.model.nodes[id];
        let value = node.control_value(i, value);
        node.check_setting(id, i, value)?;
        if node.values[i] != value {
            bus.check_patch_queues(
                self.tracker.active_is_instrument(),
                self.tracker.active_is_fx(),
            )?;
            if bus.playing_row().is_some() {
                bus.song_control(self.tracker.active_index(), id, i, value)?;
            }
            if self.tracker.active_is_fx() {
                bus.set_preview_control(self.tracker.active_index(), id, i, value)?;
            }
            if self.tracker.active_is_instrument() {
                bus.edit(Edit::Set(id, i, value))?;
            }
            node.values[i] = value;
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
            self.replace(
                Model::load_in(&path, self.model.project_code.clone())?,
                bus,
                rate,
            )?;
            self.selected = None;
            self.drag = None;
            self.viewport_view = Default::default();
            self.message = format!("Opened {}", path.display());
        }
        Ok(())
    }

    fn delete(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        if let Some(id) = self.selected {
            let mut next = self.model.clone();
            next.remove(id);
            self.replace(next, bus, rate)?;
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
            if (188. ..318.).contains(&x) && (15. ..47.).contains(&y) {
                self.drag = None;
                self.draft = Some(editor::Editor::project(&self.model.project_code));
                return Ok(());
            }
            if (494. ..648.).contains(&x)
                && (15. ..47.).contains(&y)
                && let Some(id) = self.selected
            {
                self.model.set_mode(id, self.mode(id).next());
                self.drag = None;
                return Ok(());
            }
            if (804. ..890.).contains(&x) {
                self.viewport_view = View::default();
            }
            if (902. ..994.).contains(&x) {
                keys.reset();
                self.file(false, bus, rate)?;
            }
            if (1004. ..1096.).contains(&x) {
                keys.reset();
                self.file(true, bus, rate)?;
            }
            return Ok(());
        }
        if y >= self.canvas.bottom {
            return Ok(());
        }
        if x < LEFT {
            if (70. ..104.).contains(&y) {
                self.open_library(false);
                return Ok(());
            }
            if (110. ..110. + UNIT_ROW as f32 * UNITS.len() as f32).contains(&y) {
                let unit = UNITS[((y - 110.) / UNIT_ROW as f32) as usize];
                let mut next = self.model.clone();
                let [wx, wy] = self.view().world([510., 205.]);
                let id = next.add(unit, wx, wy);
                if unit == model::Unit::Code {
                    self.code_at = None;
                    self.code_metadata = Default::default();
                    self.draft = Some(editor::Editor::new(None, next.nodes[id].source()));
                    return Ok(());
                }
                self.replace(next, bus, rate)?;
                self.selected = Some(id);
                self.drag = Some(Drag::Move(id, [WIDTH / 2., 20.]));
            } else if (444. ..480.).contains(&y) {
                self.delete(bus, rate)?;
            }
            return Ok(());
        }
        let p = self.view().world(self.mouse);
        for id in (0..self.model.nodes.len()).rev() {
            let n = &self.model.nodes[id];
            if let Some(output) = (0..n.output_count()).find(|&i| near(p, self.output(id, i))) {
                self.drag = Some(Drag::Cable((id, output)));
                return Ok(());
            }
            let [nx, ny] = self.pos(id);
            let (dx, dy) = (p[0] - nx, p[1] - ny);
            if !self.node_contains(id, p) {
                continue;
            }
            self.selected = Some(id);
            if dy < 30. && dx < 77. && self.title_press(id) {
                return Ok(());
            }
            let n = &self.model.nodes[id];
            if self.mode(id) != model::NodeMode::Expanded {
                self.drag = Some(Drag::Move(id, [dx, dy]));
                return Ok(());
            }
            if dy < 34. && (77. ..139.).contains(&dx) {
                self.draft = Some(editor::Editor::new(Some(id), n.source()));
                return Ok(());
            }
            let i = ((dy - 36.) / n.row_height()) as usize;
            if dy >= 36. && i < n.values.len() {
                if !n.inputs()[i].signal_only() {
                    if let Some(count) = n.selector_len(i) {
                        let mut next = (n.values[i].round() + 1.).rem_euclid(count as f32);
                        if i == model::Node::OSC_MODE && n.global_osc() && next == 0. {
                            next = 1.;
                        }
                        return self.set_value(id, i, next, bus);
                    }
                    self.drag = Some(Drag::Slider(id, i, nx));
                    self.parameter(id, i, dx, bus)?;
                }
            } else {
                self.drag = Some(Drag::Move(id, [dx, dy]));
            }
            return Ok(());
        }
        self.selected = None;
        let [ox, oy] = self.view().offset;
        self.drag = Some(Drag::Pan([x - ox, y - oy]));
        Ok(())
    }

    fn release_drag(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        let [x, y] = self.mouse;
        let p = self.view().world(self.mouse);
        let drag = self.drag.take();
        if let Some(Drag::Cable((from, output))) = drag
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
            && (self.mode(id) == model::NodeMode::Minimal || p[1] - self.pos(id)[1] < 30.)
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
        if self.rename_node.is_some() {
            self.rename_input(keys);
            return Ok(());
        }
        if let Some(editor) = &mut self.draft {
            let size = (
                self.canvas.width as usize,
                self.canvas.bottom as usize + 208,
            );
            match editor.update(keys, self.mouse, clicked, size) {
                editor::Action::Cancel => self.draft = None,
                editor::Action::Apply => {
                    if let Err(error) = self.apply_code(bus, rate)
                        && let Some(editor) = &mut self.draft
                    {
                        editor.error = error;
                    }
                }
                editor::Action::Stay => {}
            }
            return Ok(());
        }
        if self.library.open {
            if context && self.library.begin_details(self.mouse) {
                return Ok(());
            }
            return self.library_input(
                keys,
                clicked,
                window.get_scroll_wheel().map_or(0., |(_, y)| y),
                bus,
                rate,
            );
        }
        if self.tracker_dialog_open() {
            if clicked {
                self.tracker_click(bus, rate, keys)?;
            }
            return Ok(());
        }
        if keys.pressed(Key::F2) {
            return Ok(());
        }
        if clicked && (12. ..178.).contains(&x) && (12. ..50.).contains(&y) {
            self.switch_view(bus, rate);
            return Ok(());
        }
        if self.tracking() {
            if context && self.open_track_menu(bus, rate)? {
                return Ok(());
            }
            if self.routing_input(clicked, context, bus, rate) {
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
        if clicked && (660. ..792.).contains(&x) && (15. ..47.).contains(&y) {
            return self.tracker.play(&self.model, bus, rate);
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
            if self.drag.is_none()
                && let Some((_, wheel)) = window.get_scroll_wheel()
            {
                let v = &mut self.viewport_view;
                v.zoom = (v.zoom * 1.12f32.powf(wheel)).clamp(0.8, 1.8);
                v.offset = [x - p[0] * v.zoom, y - p[1] * v.zoom];
            }
        }
        if !left {
            return self.release_drag(bus, rate);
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
            Some(Drag::Slider(id, i, origin)) => self.parameter(id, i, p[0] - origin, bus)?,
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
        if self.exporting.as_ref().is_some_and(|job| job.is_finished()) {
            let job = self.exporting.take().unwrap();
            self.message = job
                .join()
                .unwrap_or_else(|_| Err("Export failed".into()))
                .unwrap_or_else(|e| e);
        }
        if let Err(e) = self.interact(window, bus, rate, keys) {
            self.message = e;
            self.drag = None;
        }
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

    // SPEC.md §5 – Redigering av kodnoder, §8 – Verifiering av gränssnittet
    #[test]
    fn add_edit_and_reopen_code_with_control() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = crate::keyboard::Keyboard::default();
        let mut screen = crate::screen::Screen::new(vec![0.; 640]);
        let code = UNITS.iter().position(|&u| u == model::Unit::Code).unwrap();
        d.mouse = [80., 126. + code as f32 * UNIT_ROW as f32];
        d.press(&bus, 48000, &mut keys).unwrap();
        d.draw(&mut screen);
        assert!(d.editing());
        d.apply_code(&bus, 48000).unwrap();
        let id = d.selected.unwrap();
        let [x, y] = d.pos(id);
        d.mouse = d.view().screen([x + 100., y + 17.]);
        d.press(&bus, 48000, &mut keys).unwrap();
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
        let [x, y] = reopened.input(id, 0);
        reopened.mouse = reopened.view().screen([x + 140., y]);
        reopened.press(&bus, 48000, &mut keys).unwrap();
        assert_eq!(reopened.model.nodes[id].values, [0.5]);
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn compile_errors_and_resource_limits_keep_draft_and_playing_graph() {
        let mut editor = Designer::default();
        let initial = editor.model.clone();
        let bus = Bus::new();
        for source in ["out a;\na = missing;", "state float huge[4000000];"] {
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
    fn live_code_slider_targets_visible_port_after_implicit_bindings() {
        let bus = Bus::new();
        let mut designer = Designer::default();
        let mut pool = designer.model.build(48000).unwrap();
        designer.draft = Some(editor::Editor::new(
            None,
            "gtin g,t; state z; param amount; audioout l,r; l=amount; r=amount;".into(),
        ));
        designer.apply_code(&bus, 48000).unwrap();
        designer
            .parameter(designer.selected.unwrap(), 0, 140., &bus)
            .unwrap();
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
