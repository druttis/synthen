mod controls;
mod draw;
mod editor;
mod geometry;
mod groups;
mod instruments;
mod library;
pub mod model;
mod tracker;

use crate::preview::{Bus, Edit};
use minifb::{Key, MouseButton, MouseMode, Window};
use model::{Model, UNITS};
use synthen::live::Event;

const LEFT: f32 = 184.;
const TOP: f32 = 62.;

const WIDTH: f32 = 196.;
const ROW: f32 = 32.;
type Point = [f32; 2];

#[derive(Clone, Copy)]
enum Drag {
    Group(usize, Point, Point),
    Move(usize, Point),
    Cable(usize),
    Xy(usize, usize),
    Knob(usize, usize, f32, f32),
    Slider(usize, usize, f32),
    Control(usize, usize, Point),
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
    canvas: geometry::Canvas,
    pick: Option<instruments::Pick>,
    monitors: instruments::Monitors,
    example: bool,
    panel: bool,
    views: [View; 2],
    selected: Option<usize>,
    marked: groups::Selection,
    scope: Option<usize>,
    parents: Vec<[View; 2]>,
    drag: Option<Drag>,
    mouse: Point,
    left: bool,
    right: bool,
    message: String,
    draft: Option<editor::Editor>,
    library: library::Library,
    code_at: Option<Point>,
}

impl Designer {
    pub fn editing(&self) -> bool {
        self.draft.is_some() || self.library.open || self.tracker_dialog_open()
    }

    fn apply_code(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        let draft = self.draft.as_ref().ok_or("No code selected")?;
        let mut next = self.model.clone();
        let id = draft.id.unwrap_or_else(|| {
            let [x, y] = self
                .code_at
                .unwrap_or_else(|| self.view().world([464., 305.]));
            next.add_in(self.scope, model::Unit::Code, x, y)
        });
        next.set_code(id, &draft.source())?;
        self.replace(next, bus, rate)?;
        self.selected = Some(id);
        self.draft = None;
        Ok(())
    }

    fn view(&self) -> View {
        self.views[self.panel as usize]
    }
    fn panel_member(&self, id: usize) -> bool {
        self.scope.is_none()
            || self.model.nodes[id].group == self.scope
            || self.model.ancestor(id, self.scope).is_some()
    }

    fn cycle_panel(&mut self, forward: bool) {
        let count = self.model.nodes.len();
        if count == 0 {
            return;
        }
        let start = self.selected.unwrap_or(if forward { count - 1 } else { 0 });
        self.selected = (1..=count)
            .map(|step| (start + if forward { step } else { count - step }) % count)
            .find(|&id| self.panel_member(id));
        self.drag = None;
    }

    fn visible(&self, id: usize) -> bool {
        if self.panel {
            self.panel_member(id) && !self.model.nodes[id].layout(self.scope).panel_hidden
        } else {
            self.model.nodes[id].group == self.scope
        }
    }

    fn pos(&self, id: usize) -> Point {
        let n = &self.model.nodes[id];
        if self.panel {
            n.layout(self.scope).panel.unwrap_or_else(|| {
                let mut top = 40.;
                let mut row_height = 190f32;
                let mut col = 0;
                for i in (0..id).filter(|&i| self.panel_member(i)) {
                    row_height = row_height.max(16. + self.model.nodes[i].expanded_height());
                    col += 1;
                    if col == 4 {
                        top += row_height;
                        row_height = 190.;
                        col = 0;
                    }
                }
                [32. + col as f32 * 222., top]
            })
        } else {
            [n.x, n.y]
        }
    }

    fn input(&self, id: usize, i: usize) -> Point {
        let [x, y] = self.pos(id);
        [x, y + self.mode(id).input_y(&self.model.nodes[id], i)]
    }

    fn output(&self, id: usize) -> Point {
        let [x, y] = self.pos(id);
        [x + self.mode(id).width(), y + self.mode(id).output_y()]
    }

    fn hit_input(&self, p: Point) -> Option<(usize, usize)> {
        if let Some(id) = self.group_at(p) {
            let g = &self.model.groups[id];
            return g
                .inputs
                .iter()
                .enumerate()
                .find(|(i, port)| {
                    self.model.nodes[port.0].connectable(port.1)
                        && near(p, groups::port(g, *i, false))
                })
                .map(|(_, port)| *port);
        }
        for id in (0..self.model.nodes.len()).rev() {
            if !self.visible(id) {
                continue;
            }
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
        bus.edit(Edit::Replace(new.build(rate)?))?;
        self.monitors.reset();
        self.pick = None;
        self.model = new;
        self.message.clear();
        Ok(())
    }

    pub fn fallback(&mut self, bus: &Bus) -> Result<(), String> {
        self.monitors.reset();
        bus.edit(Edit::Replace(self.model.build(48000)?))
    }

    fn parameter(&mut self, id: usize, i: usize, x: f32, bus: &Bus) -> Result<(), String> {
        if self.wired(id, i) {
            return Ok(());
        }
        let fraction = ((x - 14.) / (WIDTH - 28.)).clamp(0., 1.);
        let node = &mut self.model.nodes[id];
        let input = &node.inputs()[i];
        let value =
            (input.min * (1. - fraction) + input.max * fraction).clamp(input.min, input.max);
        self.set_value(id, i, value, bus)
    }

    fn set_value(&mut self, id: usize, i: usize, value: f32, bus: &Bus) -> Result<(), String> {
        let node = &mut self.model.nodes[id];
        let value = node.control_value(i, value);
        if node.values[i] != value {
            bus.edit(Edit::Set(id, i, value))?;
            node.values[i] = value;
        }
        Ok(())
    }

    fn switch(&mut self) {
        self.pick = None;
        self.panel = !self.panel;
        self.marked = Default::default();
        if !self.panel && self.selected.is_some_and(|id| !self.visible(id)) {
            self.selected = None;
        }
        self.drag = None;
        self.message.clear();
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
            self.replace(Model::load(&path)?, bus, rate)?;
            self.library.clear_projects();
            self.selected = None;
            self.scope = None;
            self.parents.clear();
            self.marked = Default::default();
            self.drag = None;
            self.views = Default::default();
            self.message = format!("Opened {}", path.display());
        }
        Ok(())
    }

    fn delete(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        if let Some(id) = self.selected {
            let mut next = self.model.clone();
            next.remove_shared(id);
            self.replace(next, bus, rate)?;
            self.selected = None;
            self.drag = None;
        }
        Ok(())
    }

    fn toggle_control(&mut self, id: usize, input: usize) {
        let controls = &mut self.model.nodes[id].layout_mut(self.scope).controls;
        if let Some(index) = controls
            .iter()
            .position(|c| c.kind.single() && c.input == input)
        {
            controls.remove(index);
            self.model.sync_layout(id, self.scope);
            return;
        }
        self.add_control(id, input, model::ControlKind::Slider);
    }

    fn add_control(&mut self, id: usize, input: usize, kind: model::ControlKind) {
        let height = kind.height();
        let stride = height + 8.;
        let v = self.view();
        let [left, top] = v.world([LEFT + 12., TOP + 12.]);
        let [right, bottom] = v.world([self.canvas.width - 12., self.canvas.bottom - 12.]);
        let mut best = snap([left, bottom - height]);
        let mut fewest = usize::MAX;
        let rows = ((bottom - top - height) / stride) as usize + 1;
        let cols = ((right - left - WIDTH) / 208.) as usize + 1;
        let visible = (0..rows).map(|row| bottom - height - row as f32 * stride);
        let below = (1..).map(|row| bottom - height + row as f32 * stride);
        for (row, y) in visible.chain(below).enumerate() {
            for col in 0..cols {
                let x = left + col as f32 * 208.;
                let pos = snap([x, y]);
                let overlaps = |[a, b]: Point, h: f32| {
                    (pos[0] - a).abs() < WIDTH + 4.
                        && pos[1] < b + h + 4.
                        && b < pos[1] + height + 4.
                };
                let mut count = 0;
                for (i, n) in self.model.nodes.iter().enumerate() {
                    if self.visible(i) && overlaps(self.pos(i), n.expanded_height()) {
                        count += 1;
                    }
                    if self.panel_member(i)
                        && n.layout(self.scope)
                            .controls
                            .iter()
                            .any(|c| overlaps(c.pos, c.kind.height()))
                    {
                        count += self.model.nodes.len() + 1;
                    }
                }
                if count < fewest {
                    best = pos;
                    fewest = count;
                }
            }
            if fewest == 0 || (row + 1 >= rows && fewest <= self.model.nodes.len()) {
                break;
            }
        }
        if best[1] > bottom - height + 4. {
            self.views[1].offset[1] -= (best[1] + height - bottom) * v.zoom;
        }
        self.model.nodes[id]
            .layout_mut(self.scope)
            .controls
            .push(model::Control {
                input,
                pos: best,
                kind,
            });
        self.model.sync_layout(id, self.scope);
    }

    fn press(
        &mut self,
        bus: &Bus,
        rate: u32,
        keys: &mut crate::keyboard::Keyboard,
    ) -> Result<(), String> {
        let [x, y] = self.mouse;
        self.message.clear();
        if self.panel
            && x < LEFT
            && (184. ..476.).contains(&y)
            && (12. ..172.).contains(&x)
            && let Some(id) = self.selected
        {
            self.panel_action(id, x, y);
            return Ok(());
        }
        self.pick = None;
        if y < TOP {
            if !self.panel
                && (494. ..648.).contains(&x)
                && (15. ..47.).contains(&y)
                && let Some(id) = self.selected
            {
                self.model.set_mode(id, self.mode(id).next());
                self.drag = None;
                return Ok(());
            }
            if let Some(id) = self.single_group()
                && (15. ..47.).contains(&y)
            {
                if (548. ..656.).contains(&x) {
                    let mut next = self.model.clone();
                    let new = next.instance(id, 224., 32.)?;
                    self.replace(next, bus, rate)?;
                    self.marked.groups.clear();
                    self.marked.groups.insert(new);
                    let g = &self.model.groups[new];
                    let [a, b] = self.view().screen([g.x, g.y]);
                    let v = &mut self.views[0];
                    v.offset[0] +=
                        a.clamp(LEFT + 16., self.canvas.width - 16. - WIDTH * v.zoom) - a;
                    v.offset[1] += b.clamp(TOP + 16., self.canvas.bottom - 80.) - b;
                    return Ok(());
                }
                if (660. ..792.).contains(&x) && self.model.groups[id].definition.is_some() {
                    self.model.make_unique(id);
                    return Ok(());
                }
            }
            if (200. ..412.).contains(&x) && self.panel != (x >= 306.) {
                self.switch();
            }
            if (660. ..792.).contains(&x)
                && (15. ..49.).contains(&y)
                && let Some(id) = self.selected
            {
                self.model.nodes[id].layout_mut(self.scope).panel_hidden ^= true;
                self.model.sync_layout(id, self.scope);
                self.drag = None;
            }
            if (804. ..890.).contains(&x) {
                self.views[self.panel as usize] = self.home_view();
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
            if self.panel {
                if (72. ..104.).contains(&y) && (108. ..172.).contains(&x) {
                    self.cycle_panel(x >= 140.);
                    return Ok(());
                }

                return Ok(());
            }
            if (70. ..104.).contains(&y) {
                self.open_library(false);
                return Ok(());
            }
            if (110. ..110. + 36. * UNITS.len() as f32).contains(&y) {
                let unit = UNITS[((y - 110.) / 36.) as usize];
                let mut next = self.model.clone();
                let [wx, wy] = self.view().world([510., 205.]);
                let id = next.add_in(self.scope, unit, wx, wy);
                self.marked = Default::default();
                if unit == model::Unit::Code {
                    self.code_at = None;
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
        if !self.panel && self.press_group(p, keys.shift()) {
            return Ok(());
        }
        if self.panel {
            for (id, node) in self.model.nodes.iter().enumerate().rev() {
                if !self.panel_member(id) {
                    continue;
                }
                for (index, c) in node.layout(self.scope).controls.iter().enumerate().rev() {
                    let dx = p[0] - c.pos[0];
                    let dy = p[1] - c.pos[1];
                    if (0. ..WIDTH).contains(&dx) && (0. ..c.kind.height()).contains(&dy) {
                        return self.press_control(id, index, [dx, dy], bus);
                    }
                }
            }
        }
        for id in (0..self.model.nodes.len()).rev() {
            if !self.visible(id) {
                continue;
            }
            let n = &self.model.nodes[id];
            if !self.panel && n.output().is_some() && near(p, self.output(id)) {
                self.drag = Some(Drag::Cable(id));
                return Ok(());
            }
            let [nx, ny] = self.pos(id);
            let (dx, dy) = (p[0] - nx, p[1] - ny);
            if !self.node_contains(id, p) {
                continue;
            }
            self.selected = Some(id);
            if self.mode(id) != model::NodeMode::Expanded {
                self.drag = Some(Drag::Move(id, [dx, dy]));
                return Ok(());
            }
            if !self.panel && dy < 34. && (77. ..139.).contains(&dx) {
                self.draft = Some(editor::Editor::new(Some(id), n.source()));
                return Ok(());
            }
            let i = ((dy - 36.) / n.row_height()) as usize;
            if dy >= 36. && i < n.values.len() {
                if !self.wired(id, i) {
                    if let Some(options) = n.selector(i) {
                        let next = (n.values[i].round() + 1.).rem_euclid(options.len() as f32);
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
        if let Some(Drag::Xy(id, index)) = drag {
            return self.set_xy(id, index, bus);
        }
        if let Some(Drag::Knob(id, i, start, value)) = drag {
            return self.turn_knob(id, i, start, value, bus);
        }
        if let Some(Drag::Cable(from)) = drag
            && (LEFT..self.canvas.width).contains(&x)
            && (TOP..self.canvas.bottom).contains(&y)
            && let Some((to, i)) = self.hit_input(p)
        {
            let mut next = self.model.clone();
            let source = self.model.ancestor(from, self.scope);
            if source.is_some() && source == self.model.ancestor(to, self.scope) {
                return Err("Open the group to connect internal ports".into());
            }
            if next.edit_wire(self.scope, model::Wire { from, to, input: i }, true) {
                self.replace(next, bus, rate)?;
            }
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
        if let Some(editor) = &mut self.draft {
            match editor.update(keys, self.mouse, clicked) {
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
            if self.routing_input(clicked, context, bus, rate)
                || self.mix_input(clicked, context, bus, rate)?
            {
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
        if !self.panel && keys.pressed(Key::Space) {
            return self.library_input(keys, false, 0., bus, rate);
        }
        if keys.pressed(Key::Escape) && self.pick.take().is_some() {
            return Ok(());
        }
        if keys.pressed(Key::Escape) && self.inside_group() {
            self.leave_group();
            return Ok(());
        }
        if !self.panel
            && let Some(split) = keys.group_shortcut()
        {
            return self.regroup(split);
        }
        if keys.pressed(Key::Tab) {
            self.switch();
        }
        if !self.panel && keys.pressed(Key::Delete) {
            self.delete(bus, rate)?;
        }
        if clicked {
            return self.press(bus, rate, keys);
        }
        let p = self.view().world(self.mouse);
        if (LEFT..self.canvas.width).contains(&x) && (TOP..self.canvas.bottom).contains(&y) {
            if context
                && !self.panel
                && let Some((id, i)) = self.hit_input(p)
                && let Some(w) = self
                    .model
                    .wires
                    .iter()
                    .rposition(|w| w.to == id && w.input == i && self.route(w).is_some())
            {
                let mut next = self.model.clone();
                next.edit_wire(self.scope, next.wires[w], false);
                self.replace(next, bus, rate)?;
            }
            if self.drag.is_none()
                && let Some((_, wheel)) = window.get_scroll_wheel()
            {
                let v = &mut self.views[self.panel as usize];
                v.zoom = (v.zoom * 1.12f32.powf(wheel)).clamp(0.8, 1.8);
                v.offset = [x - p[0] * v.zoom, y - p[1] * v.zoom];
            }
        }
        if !left {
            return self.release_drag(bus, rate);
        }
        match self.drag {
            Some(Drag::Group(id, start, origin))
                if (LEFT..self.canvas.width).contains(&x)
                    && (TOP..self.canvas.bottom).contains(&y) =>
            {
                self.drag_group(id, start, origin, p);
            }
            Some(Drag::Move(id, [dx, dy]))
                if (LEFT..self.canvas.width).contains(&x)
                    && (TOP..self.canvas.bottom).contains(&y) =>
            {
                let node = &mut self.model.nodes[id];
                let target = snap([p[0] - dx, p[1] - dy]);
                if self.panel {
                    node.layout_mut(self.scope).panel = Some(target);
                    self.model.sync_layout(id, self.scope);
                } else {
                    self.model.place_node(id, target);
                }
            }
            Some(Drag::Control(id, index, [dx, dy]))
                if (LEFT..self.canvas.width).contains(&x)
                    && (TOP..self.canvas.bottom).contains(&y) =>
            {
                self.model.nodes[id].layout_mut(self.scope).controls[index].pos =
                    snap([p[0] - dx, p[1] - dy]);
                self.model.sync_layout(id, self.scope);
            }
            Some(Drag::Xy(id, index)) => self.set_xy(id, index, bus)?,
            Some(Drag::Knob(id, i, start, value)) => self.turn_knob(id, i, start, value, bus)?,
            Some(Drag::Slider(id, i, origin)) => self.parameter(id, i, p[0] - origin, bus)?,
            Some(Drag::Pan([dx, dy])) => self.views[self.panel as usize].offset = [x - dx, y - dy],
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
        if let Err(e) = self.interact(window, bus, rate, keys) {
            self.message = e;
            self.drag = None;
        }
        self.update_monitors(bus);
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
    fn add_edit_hide_and_reopen_code_with_exposed_control() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = crate::keyboard::Keyboard::default();
        let mut screen = crate::screen::Screen::new(vec![0.; 640]);
        d.mouse = [80., 378.];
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
            "in amount; out y; y = amount;".into(),
        ));
        d.apply_code(&bus, 48000).unwrap();
        d.switch();
        for click in [[700., 30.], [70., 196.]] {
            d.mouse = click;
            d.press(&bus, 48000, &mut keys).unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instrument.json");
        d.model.save(&path).unwrap();
        let mut reopened = Designer::default();
        reopened
            .replace(Model::load(&path).unwrap(), &bus, 48000)
            .unwrap();
        reopened.switch();
        reopened.draw(&mut screen);
        assert!(!reopened.visible(id));
        let [x, y] = reopened.model.nodes[id].layout(None).controls[0].pos;
        reopened.mouse = reopened.view().screen([x + 140., y + 52.]);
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
            "gtin g,t; state z; in amount; audioout l,r; l=amount; r=amount;".into(),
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

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn tall_code_panel_leaves_last_slider_accessible() {
        let mut d = Designer::default();
        let code = d.model.add(model::Unit::Code, 0., 0.);
        d.model
            .set_code(
                code,
                "in a; in b; in c; in d; in e; in f; out value; value = f;",
            )
            .unwrap();
        let mut members = vec![code];
        for _ in 0..4 {
            members.push(d.model.add(model::Unit::Oscillator, 0., 0.));
        }
        d.scope = Some(d.model.group(&members, &[]).unwrap());
        d.switch();
        let [x, y] = d.input(code, 5);
        assert!(d.pos(members[4])[1] > y);
        d.mouse = d.view().screen([x + 60., y]);
        d.press(
            &Bus::new(),
            48000,
            &mut crate::keyboard::Keyboard::default(),
        )
        .unwrap();
        assert_eq!(d.selected, Some(code));
    }

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn new_control_remains_accessible_on_a_full_panel() {
        let mut editor = Designer::default();
        editor.switch();
        editor.views[1].zoom = 1.8;
        for id in [1, 2] {
            editor.toggle_control(id, 0);
            editor.toggle_control(id, 1);
        }
        editor.toggle_control(0, 0);
        let [x, y] = editor.model.nodes[0].layout(None).controls[0].pos;
        editor.mouse = editor.view().screen([x + 20., y + 15.]);
        editor
            .press(
                &Bus::new(),
                48000,
                &mut crate::keyboard::Keyboard::default(),
            )
            .unwrap();
        assert!(matches!(editor.drag, Some(Drag::Control(0, 0, _))));
    }

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn exposed_level_edits_only_its_hidden_oscillator() {
        let mut editor = Designer::default();
        let other = editor.model.add(model::Unit::Oscillator, 0., 0.);
        let untouched = editor.model.nodes[other].clone();
        let bus = Bus::new();
        let mut keys = crate::keyboard::Keyboard::default();
        editor.switch();
        editor.selected = Some(0);
        editor.model.nodes[0].layout_mut(None).panel_hidden = true;
        editor.mouse = [60., 235.];
        editor.press(&bus, 48000, &mut keys).unwrap();
        let [x, y] = editor.model.nodes[0].layout(None).controls[0].pos;
        editor.mouse = editor.view().screen([x + WIDTH / 2., y + 52.]);
        editor.press(&bus, 48000, &mut keys).unwrap();
        assert_eq!(editor.model.nodes[0].values[1], 0.5);
        assert_eq!(editor.model.nodes[other], untouched);
        editor.drag = None;
        editor.mouse = [60., 235.];
        editor.press(&bus, 48000, &mut keys).unwrap();
        assert!(editor.model.nodes[0].layout(None).controls.is_empty());
        editor.switch();
        assert_eq!(editor.model.nodes[0].values[1], 0.5);
    }

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn exposed_wired_input_stays_locked() {
        let mut editor = Designer::default();
        editor.switch();
        editor.toggle_control(2, 0);
        let before = editor.model.clone();
        let [x, y] = before.nodes[2].layout(None).controls[0].pos;
        editor.mouse = editor.view().screen([x + 25., y + 52.]);
        editor
            .press(
                &Bus::new(),
                48000,
                &mut crate::keyboard::Keyboard::default(),
            )
            .unwrap();
        assert_eq!(editor.selected, Some(2));
        assert!(editor.drag.is_none());
        assert_eq!(editor.model, before);
    }

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn hidden_panel_passes_clicks_through_and_restores_its_layout() {
        let mut editor = Designer::default();
        let bus = Bus::new();
        let mut keys = crate::keyboard::Keyboard::default();
        editor.switch();
        editor.model.nodes[0].layout_mut(None).panel = Some([40., 40.]);
        let before = editor.model.clone();
        editor.selected = Some(0);
        editor.mouse = [700., 30.];
        editor.press(&bus, 48000, &mut keys).unwrap();
        assert!(!editor.visible(0));
        editor.mouse = editor.view().screen([55., 55.]);
        editor.press(&bus, 48000, &mut keys).unwrap();
        assert_eq!(editor.selected, None);
        editor.switch();
        assert!(editor.visible(0));
        editor.selected = Some(0);
        editor.mouse = [700., 30.];
        editor.press(&bus, 48000, &mut keys).unwrap();
        assert_eq!(editor.model, before);
    }

    // SPEC.md §5 – Moduler och återanvändbara frontpaneler
    #[test]
    fn panel_uses_the_same_parameter_without_moving_the_node() {
        let mut editor = Designer::default();
        let bus = Bus::new();
        let original = editor.pos(0);
        editor.switch();
        editor.model.nodes[0].layout_mut(None).panel = Some([96., 80.]);
        editor.parameter(0, 1, WIDTH / 2., &bus).unwrap();
        editor.switch();
        assert_eq!(editor.pos(0), original);
        assert_eq!(editor.model.nodes[0].values[1], 0.5);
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
