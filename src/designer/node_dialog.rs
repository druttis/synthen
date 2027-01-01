use super::*;
use crate::{
    keyboard::{Input, Keyboard},
    screen::*,
};
use std::time::{Duration, Instant};

mod dial;
mod presets;
mod windows;

const DRAG_SPAN: f32 = 160.;

struct KnobDrag {
    input: usize,
    y: f32,
    fraction: f64,
}

pub(super) struct Dialog {
    pub(super) id: usize,
    drag: Option<KnobDrag>,
    previous: Option<(usize, Option<usize>, Point, Instant)>,
    error: String,
    pub(super) name: String,
    pub(super) instances: usize,
    pub(super) shared: usize,
    pub(super) position: Point,
    pub(super) minimized: bool,
    moving: Option<(Point, Point)>,
    title_click: Option<(Point, Instant)>,
    edit: Option<NameEdit>,
    preset_page: Option<usize>,
}

struct NameEdit {
    text: Vec<char>,
    cursor: usize,
    selected: bool,
}

impl NameEdit {
    fn new(name: &str) -> Self {
        let text: Vec<_> = name.chars().collect();
        Self {
            cursor: text.len(),
            text,
            selected: true,
        }
    }

    fn first(&self, field: Slot) -> usize {
        self.cursor.saturating_sub((field.w as usize - 24) / 8)
    }

    fn input(&mut self, event: Input) -> bool {
        match event {
            Input::Key(Key::Home, true) => self.cursor = 0,
            Input::Key(Key::End, true) => self.cursor = self.text.len(),
            Input::Key(Key::Left, true) => {
                self.cursor = if self.selected {
                    0
                } else {
                    self.cursor.saturating_sub(1)
                };
            }
            Input::Key(Key::Right, true) => self.cursor = (self.cursor + 1).min(self.text.len()),
            Input::Character(ch) if ch.is_control() => return false,
            Input::Key(Key::Backspace | Key::Delete, true) | Input::Character(_) => {
                if self.selected {
                    self.text.clear();
                    self.cursor = 0;
                }
                match event {
                    Input::Character(ch) => {
                        self.text.insert(self.cursor, ch);
                        self.cursor += 1;
                    }
                    Input::Key(Key::Backspace, _) if self.cursor > 0 => {
                        self.cursor -= 1;
                        self.text.remove(self.cursor);
                    }
                    Input::Key(Key::Delete, _) if self.cursor < self.text.len() => {
                        self.text.remove(self.cursor);
                    }
                    _ => {}
                }
            }
            _ => return false,
        }
        self.selected = false;
        true
    }

    fn draw(&self, s: &mut Screen, field: Slot, accent: u32) {
        let first = self.first(field);
        let x = field.x + 10;
        let y = field.y + 12;
        let visible: String = self
            .text
            .iter()
            .skip(first)
            .take((field.w as usize - 20) / 8)
            .collect();
        if self.selected {
            s.rect(
                x - 2,
                y - 5,
                visible.chars().count() as i32 * 8 + 4,
                18,
                0x354e6a,
            );
        }
        s.text(x, y, &visible, 1, TEXT);
        s.rect(x + (self.cursor - first) as i32 * 8, y - 4, 2, 16, accent);
    }
}

struct Layout {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    step: i32,
    columns: i32,
    preset_height: i32,
}

#[derive(Clone, Copy)]
struct Slot {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Slot {
    fn contains(self, [x, y]: Point) -> bool {
        (self.x..self.x + self.w).contains(&(x as i32))
            && (self.y..self.y + self.h).contains(&(y as i32))
    }
    // Fit within this parameter's own cell, including padding between
    // buttons. Keep drawing and hit testing on exactly the same geometry.
    fn choices(self, input: &model::Input) -> Option<impl Iterator<Item = (Slot, &str)>> {
        let options = match input.control.as_ref().map(|c| &c.kind) {
            Some(synthen::dsp::ControlKind::Choices(v)) => (v.len(), Some(v)),
            _ => (input.legacy_choices()?.len(), None),
        };
        let (count, declared) = options;
        if count < 3 {
            return None;
        }
        let label = move |i: usize| match declared {
            Some(v) => v[i].as_str(),
            None => input.legacy_choices().unwrap()[i],
        };
        let width = |s: &str| (s.chars().count() as i32 * 8 + 6).max(22);
        let total = (0..count).map(|i| width(label(i)) + 2).sum::<i32>() - 2;
        if total > self.w - 6 {
            return None;
        }
        let mut x = self.x + (self.w - total) / 2;
        Some((0..count).map(move |i| {
            let text = label(i);
            let button = Slot {
                x,
                y: self.y + self.h / 2 - 13,
                w: width(text),
                h: 26,
            };
            x += button.w + 2;
            (button, text)
        }))
    }

    fn caption(self, s: &mut Screen, y: i32, text: &str, color: u32) {
        let limit = ((self.w - 16) / 8) as usize;
        let len = text.chars().count();
        let short;
        let label = if len > limit {
            short = format!("{:.*}...", limit - 3, text);
            &short
        } else {
            text
        };
        s.text(
            self.x + (self.w - label.chars().count() as i32 * 8) / 2,
            y,
            label,
            1,
            color,
        );
    }
}

#[derive(Clone, Copy)]
enum Action {
    Dsp,
    Unique,
    Close,
}

impl Layout {
    fn new(width: i32, bottom: i32, node: &model::Node) -> Self {
        let count = node.inputs().iter().filter(|p| !p.signal_only()).count();
        let columns = count.clamp(1, 4);
        let rows = count.div_ceil(columns).max(1);
        let preset_height = if node.presets().is_empty() { 0 } else { 32 };
        let step = if preset_height > 0 && rows == 4 {
            74
        } else {
            82
        };
        let height = 88 + preset_height + rows as i32 * step;
        let w = (columns as i32 * 132 + 16).max(424);
        Self {
            x: width - w - 12,
            y: TOP as i32 + 6.min(bottom - TOP as i32 - height - 2),
            width: w,
            height,
            step,
            columns: columns as i32,
            preset_height,
        }
    }

    fn variable_field(&self) -> Slot {
        Slot {
            x: self.x + 18,
            y: self.y + 52 + self.preset_height,
            w: self.width - 36,
            h: self.step - 4,
        }
    }

    fn name_field(&self) -> Slot {
        Slot {
            x: self.x + 10,
            y: self.y + 5,
            w: self.width - 282,
            h: 32,
        }
    }

    fn buttons(&self) -> impl Iterator<Item = (Action, Slot, &'static str)> {
        let right = self.x + self.width - 10;
        [
            (Action::Dsp, right - 254, 78, "EDIT DSP"),
            (Action::Unique, right - 170, 102, "MAKE UNIQUE"),
            (Action::Close, right - 62, 62, "CLOSE"),
        ]
        .into_iter()
        .map(move |(action, x, w, label)| {
            (
                action,
                Slot {
                    x,
                    y: self.y + 5,
                    w,
                    h: 32,
                },
                label,
            )
        })
    }

    fn controls<'a>(&'a self, node: &'a model::Node) -> impl Iterator<Item = (usize, Slot)> + 'a {
        // Keep the original input index even when a signal port precedes a parameter.
        let stride = (self.width - 16) / self.columns;
        node.inputs()
            .iter()
            .enumerate()
            .filter(|(_, port)| !port.signal_only())
            .enumerate()
            .filter(move |(_, (i, _))| !node.hidden(*i))
            .map(move |(pos, (i, _))| {
                (
                    i,
                    Slot {
                        x: self.x + 10 + (pos as i32 % self.columns) * stride,
                        y: self.y
                            + 52
                            + self.preset_height
                            + (pos as i32 / self.columns) * self.step,
                        w: stride - 4,
                        h: self.step - 4,
                    },
                )
            })
    }
}

pub(super) fn moved(a: Point, b: Point) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) > 4.
}

impl Designer {
    pub fn node_dialog_open(&self) -> bool {
        !self.dialogs.is_empty()
            && !self.tracking()
            && self.draft.is_none()
            && !self.settings.open
            && !self.tracker_dialog_open()
            && !self.library.overlay()
    }

    pub(super) fn node_click(&mut self, id: usize, start: Point) {
        let prev = self.last_node_click.take();
        if moved(start, self.mouse) {
            return;
        }
        let now = Instant::now();
        if let Some((other, point, time)) = prev
            && id == other
            && !moved(point, start)
            && now.duration_since(time) < Duration::from_millis(400)
        {
            self.open_node_dialog(id);
        } else {
            self.last_node_click = Some((id, start, now));
        }
    }

    pub(super) fn editing_node_name(&self) -> bool {
        self.dialogs.last().is_some_and(|d| d.edit.is_some())
    }

    pub(super) fn open_node_dialog(&mut self, id: usize) {
        self.blur_dialogs();
        self.selected = Some(id);
        if let Some(index) = self.dialogs.iter().position(|d| d.id == id) {
            let mut d = self.dialogs.remove(index);
            d.minimized = false;
            self.dialogs.push(d);
            return;
        }
        match self.node_type_stats(id) {
            Ok((name, instances, shared)) => {
                let position = self.place_dialog(id);
                self.dialogs.push(Dialog {
                    position,
                    minimized: false,
                    moving: None,
                    title_click: None,
                    id,
                    name,
                    instances,
                    shared,
                    edit: None,
                    preset_page: None,
                    drag: None,
                    previous: None,
                    error: String::new(),
                })
            }
            Err(error) => self.message = error,
        }
    }

    fn refresh_dialog_type(&mut self, d: &mut Dialog) -> Result<(), String> {
        (d.name, d.instances, d.shared) = self.node_type_stats(d.id)?;
        self.refresh_panel();
        Ok(())
    }

    pub(in crate::designer) fn rename_node(&mut self, id: usize, text: &str) -> Result<(), String> {
        if self.model.nodes[id].unit == model::Unit::TrackOutput {
            let name = text.trim();
            if name.is_empty() || name.chars().any(char::is_control) {
                return Err("Enter a signal name".into());
            }
            if self.model.nodes.iter().enumerate().any(|(i, n)| {
                i != id
                    && n.unit == model::Unit::TrackOutput
                    && n.display_title().trim().to_lowercase() == name.to_lowercase()
            }) {
                return Err("Signal name already in use".into());
            }
            self.model.nodes[id].signal_name = Some(name.to_owned());
            self.library.invalidate();
            return Ok(());
        }
        let Some(input) = self.model.nodes[id].fx_input.as_ref() else {
            return self.rename_type(id, text);
        };
        let mut inputs = self.model.fx_inputs();
        let name = text.trim().to_owned();
        inputs
            .iter_mut()
            .find(|other| other.id == input.id)
            .ok_or("Unknown FX input")?
            .name = name.clone();
        // Renaming a destination must not restart any active voice or
        // change its shared DSP definition. Validate before mutating the node.
        self.tracker.project.set_fx_inputs(inputs)?;
        self.model.nodes[id].fx_input.as_mut().unwrap().name = name;
        self.library.invalidate();
        Ok(())
    }

    fn name_input(&mut self, d: &mut Dialog, keys: &Keyboard) {
        let Some(mut edit) = d.edit.take() else {
            return;
        };
        for event in keys.library_events() {
            d.title_click = None;
            d.moving = None;
            match event {
                Input::Key(Key::Enter, true) => {
                    let text: String = edit.text.iter().collect();
                    match self
                        .rename_node(d.id, &text)
                        .and_then(|_| self.refresh_dialog_type(d))
                    {
                        Ok(()) => {
                            d.error.clear();
                            return;
                        }
                        Err(error) => {
                            d.minimized = false;
                            d.error = error;
                            edit.selected = true;
                            edit.cursor = edit.text.len();
                            break;
                        }
                    }
                }
                _ => {
                    if edit.input(event) {
                        d.error.clear();
                    }
                }
            }
        }
        d.edit = Some(edit);
    }

    fn cycle_signal(
        &mut self,
        id: usize,
        previous: bool,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let choices = self.tracker.signals(&self.model);
        let current = self.model.nodes[id].signal;
        let index = choices
            .iter()
            .position(|(slot, _)| Some(*slot) == current)
            .map_or(0, |i| i + 1);
        // Keep a disconnected option even when sources exist.
        let selected = (index + if previous { choices.len() } else { 1 }) % (choices.len() + 1);
        let mut next = self.model.clone();
        next.nodes[id].signal = selected.checked_sub(1).map(|i| choices[i].0);
        self.replace(next, bus, rate)
    }

    fn cycle_variable(
        &mut self,
        d: &mut Dialog,
        previous: bool,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let project = &self.model.project_code;
        let names = synthen::dsp::project_float_names(project)?;
        let current = self.model.nodes[d.id].project_variable.as_ref();
        let index = names
            .iter()
            .position(|name| Some(name) == current)
            .ok_or("Unknown project variable")?;
        if names.len() < 2 {
            return Ok(());
        }
        let selected = if previous {
            index + names.len() - 1
        } else {
            index + 1
        };
        let mut next = self.model.clone();
        let node = &mut next.nodes[d.id];
        // Detach only this instance when changing the generated program. A file's
        // identity must remain available for its original template on re-insertion.
        if d.instances > 1
            || node
                .type_id
                .as_deref()
                .is_some_and(|id| id.starts_with("file:"))
        {
            node.type_id = None;
            node.type_name = None;
        }
        node.bind_variable(project, names[selected % names.len()].clone())?;
        self.replace(next, bus, rate)?;
        self.refresh_dialog_type(d)
    }

    pub(super) fn dialog_input(
        &mut self,
        keys: &Keyboard,
        clicked: bool,
        held: bool,
        bus: &Bus,
        rate: u32,
    ) {
        let mut d = self.dialogs.pop().unwrap();
        let previous = if clicked { d.previous.take() } else { None };
        if clicked || !held {
            d.drag = None;
        }
        if keys.pressed(Key::Escape) {
            if keys.shift_now() {
                self.dialogs.clear();
            } else if d.preset_page.take().is_some() || d.edit.take().is_some() {
                d.error.clear();
                self.dialogs.push(d);
            }
            return;
        }
        let id = d.id;
        let layout = d.layout(self);
        if clicked && self.preset_click(&mut d, &layout, bus) {
            self.dialogs.push(d);
            return;
        }
        if d.title_input(&layout, self.mouse, clicked, held) {
            self.dialogs.push(d);
            return;
        }
        let field = layout.name_field();
        if clicked
            && field.contains(self.mouse)
            && !self.model.nodes[id].is_default_stereo()
            && self.model.nodes[id].unit != model::Unit::TrackInput
        {
            if let Some(edit) = &mut d.edit {
                let col = ((self.mouse[0] as i32 - field.x - 6).max(0) / 8) as usize;
                edit.cursor = (edit.first(field) + col).min(edit.text.len());
                edit.selected = false;
            } else {
                let node = &self.model.nodes[id];
                let name = if node.unit == model::Unit::TrackOutput || node.fx_input.is_some() {
                    node.display_title()
                } else {
                    &d.name
                };
                d.edit = Some(NameEdit::new(name));
                d.error.clear();
            }
        } else if clicked && d.edit.take().is_some() {
            d.error.clear();
        }
        if d.edit.is_some() {
            self.name_input(&mut d, keys);
            self.dialogs.push(d);
            return;
        }
        if clicked
            && let Some((action, _, _)) = layout
                .buttons()
                .find(|(_, slot, _)| slot.contains(self.mouse))
        {
            if matches!(
                self.model.nodes[id].unit,
                model::Unit::TrackInput | model::Unit::TrackOutput
            ) && !matches!(action, Action::Close)
            {
                self.dialogs.push(d);
                return;
            }
            match action {
                Action::Dsp => match self.edit_all_instances(&d.name) {
                    Ok(()) => {
                        if let Some(editor) = &mut self.draft {
                            editor.id = Some(id);
                        }
                        d.cancel_drag();
                        self.dialogs.push(d);
                        return;
                    }
                    Err(error) => d.error = error,
                },
                Action::Unique if d.instances > 1 => {
                    d.error = self
                        .make_unique(id)
                        .and_then(|_| self.refresh_dialog_type(&mut d))
                        .err()
                        .unwrap_or_default();
                }
                Action::Unique => {}
                Action::Close => return,
            }
            self.dialogs.push(d);
            return;
        }
        if d.minimized {
            self.dialogs.push(d);
            return;
        }
        let n = &self.model.nodes[id];
        let field = layout.variable_field();
        if clicked && n.unit == model::Unit::TrackInput && field.contains(self.mouse) {
            let previous = self.mouse[0] < (field.x + field.w / 2) as f32;
            d.error = self
                .cycle_signal(id, previous, bus, rate)
                .err()
                .unwrap_or_default();
            self.dialogs.push(d);
            return;
        }
        if clicked && n.project_variable.is_some() && field.contains(self.mouse) {
            let previous = self.mouse[0] < (field.x + field.w / 2) as f32;
            d.error = self
                .cycle_variable(&mut d, previous, bus, rate)
                .err()
                .unwrap_or_default();
            self.dialogs.push(d);
            return;
        }
        let change = if clicked {
            layout
                .controls(n)
                .find(|(_, slot)| slot.contains(self.mouse))
                .and_then(|(i, slot)| {
                    let p = &n.inputs()[i];
                    let now = Instant::now();
                    let choices = slot.choices(p);
                    let button = if let Some(mut choices) = choices {
                        Some(choices.position(|(button, _)| button.contains(self.mouse))?)
                    } else {
                        None
                    };
                    if previous.is_some_and(|(other, option, point, time)| {
                        other == i
                            && option == button
                            && !moved(point, self.mouse)
                            && now.duration_since(time) < Duration::from_millis(400)
                    }) {
                        return n
                            .check_setting(id, i, p.default)
                            .is_ok()
                            .then_some((i, p.default));
                    }
                    d.previous = Some((i, button, self.mouse, now));
                    if let Some(index) = button {
                        return n
                            .check_setting(id, i, index as f32)
                            .is_ok()
                            .then_some((i, index as f32));
                    }
                    match n.selector_len(i) {
                        Some(1) => None,
                        Some(2) => Some((i, 1. - n.values[i])),
                        _ => {
                            d.drag = Some(KnobDrag {
                                input: i,
                                y: self.mouse[1],
                                fraction: p.fraction(n.values[i]) as f64,
                            });
                            None
                        }
                    }
                })
        } else if let Some(drag) = &mut d.drag {
            let i = drag.input;
            let p = &n.inputs()[i];
            let dy = drag.y - self.mouse[1];
            drag.y = self.mouse[1];
            if dy == 0. {
                None
            } else {
                d.previous = None;
                // Keep sub-step movement between frames. Changing modifiers
                // only affects subsequent motion, never the existing value.
                let fine = keys.shift_now();
                let span = if fine {
                    let steps = if p.control.as_ref().is_some_and(|c| c.is_integer()) {
                        p.max - p.min
                    } else {
                        0.
                    };
                    (DRAG_SPAN * 10.).max(steps)
                } else {
                    DRAG_SPAN
                };
                drag.fraction = (drag.fraction + f64::from(dy) / f64::from(span)).clamp(0., 1.);
                let value = p.slider_value(drag.fraction as f32);
                n.check_setting(id, i, p.control_value(value))
                    .is_ok()
                    .then_some((i, value))
            }
        } else {
            None
        };
        if let Some((i, value)) = change {
            d.error = self.set_value(id, i, value, bus).err().unwrap_or_default();
        }
        self.dialogs.push(d);
    }
}

impl Dialog {
    pub(super) fn cancel_drag(&mut self) {
        self.preset_page = None;
        self.moving = None;
        self.title_click = None;
        self.drag = None;
        self.previous = None;
    }

    pub(super) fn draw(&self, s: &mut Screen, n: &model::Node, mouse: Point, signal: Option<&str>) {
        let l = self.bounds(s.width as i32, s.height as i32 - 208, n);
        let (x, y, w, h) = (l.x, l.y, l.width, l.height);
        let accent = draw::color(n);
        s.rect(x + 5, y + 6, w, h, 0x080e15);
        s.rect(x - 1, y - 1, w + 2, h + 2, 0x405266);
        s.rect(x, y, w, h, 0x141d2a);
        s.rect(x, y, w, 3, accent);
        let field = l.name_field();
        let active = self.edit.is_some();
        let border = if active {
            accent
        } else if field.contains(mouse) {
            DIM
        } else {
            0x374a5f
        };
        s.rect(field.x, field.y, field.w, field.h, border);
        s.rect(field.x + 1, field.y + 1, field.w - 2, field.h - 2, BG);
        if let Some(edit) = &self.edit {
            edit.draw(s, field, accent);
        } else {
            let title = n.display_title();
            let scale = if title.chars().count() * 16 <= (field.w - 20) as usize {
                2
            } else {
                1
            };
            let limit = ((field.w - 20) / (8 * scale)) as usize;
            s.text(
                field.x + 10,
                field.y + 16 - 4 * scale,
                &format!("{title:.limit$}"),
                scale,
                TEXT,
            );
        }
        s.text(
            x + 12,
            y + 40,
            &format!(
                "NODE {:02}  /  {}  /  {:.16}",
                self.id + 1,
                if n.global { "GLOBAL" } else { "VOICE" },
                n.unit.title()
            ),
            1,
            DIM,
        );
        for (action, slot, text) in l.buttons() {
            if matches!(n.unit, model::Unit::TrackInput | model::Unit::TrackOutput)
                && !matches!(action, Action::Close)
            {
                continue;
            }
            if matches!(action, Action::Unique) && self.instances == 1 {
                s.rect(slot.x, slot.y, slot.w, slot.h, PANEL);
                s.text(
                    slot.x + (slot.w - text.len() as i32 * 8) / 2,
                    slot.y + 12,
                    text,
                    1,
                    0x75849a,
                );
            } else {
                draw::button(
                    s,
                    slot.x,
                    slot.y,
                    slot.w,
                    text,
                    matches!(action, Action::Dsp),
                );
            }
        }
        for dy in [41, 44, 47] {
            s.rect(x + w - 90, y + dy, 78, 1, 0x405266);
        }
        if self.minimized {
            return;
        }
        if let Some(name) = signal.or(n.project_variable.as_deref()) {
            let slot = l.variable_field();
            let Slot { x, y, w, h } = slot;
            s.rect(
                x,
                y,
                w,
                h,
                if slot.contains(mouse) {
                    0x26374a
                } else {
                    PANEL
                },
            );
            let line = y + h / 2 - 4;
            s.text(x + 12, line, "<", 1, DIM);
            if signal.is_some() {
                let chars = ((w - 72) / 8) as usize;
                if let Some((track, output)) = name.split_once(" / ") {
                    s.text(x + 36, line - 10, &format!("{track:.chars$}"), 1, TEXT);
                    s.text(x + 36, line + 10, &format!("{output:.chars$}"), 1, accent);
                } else {
                    s.text(x + 36, line, &format!("{name:.chars$}"), 1, DIM);
                }
            } else {
                s.text(x + 36, line, "Project variable", 1, TEXT);
                let chars = ((w - 216) / 8) as usize;
                let name = format!("{name:.chars$}");
                s.text(
                    x + w - 36 - name.chars().count() as i32 * 8,
                    line,
                    &name,
                    1,
                    accent,
                );
            }
            s.text(x + w - 20, line, ">", 1, DIM);
        } else if l.controls(n).next().is_none() {
            s.rect(x + 18, y + 52 + l.preset_height, w - 36, l.step - 4, PANEL);
            s.text(
                x + 32,
                y + 48 + l.preset_height + l.step / 2,
                if n.is_default_stereo() {
                    "Default stereo input"
                } else if n.unit == model::Unit::TrackOutput {
                    "Click title to rename this signal"
                } else if n.fx_input.is_some() {
                    "Click title to rename this FX input"
                } else {
                    "No editable parameters"
                },
                1,
                DIM,
            );
        }
        for (i, slot) in l.controls(n) {
            let Slot { x, y, w, h } = slot;
            let p = &n.inputs()[i];
            let hot =
                slot.contains(mouse) || self.drag.as_ref().is_some_and(|drag| drag.input == i);
            s.rect(x, y, w, h, if hot { 0x26374a } else { PANEL });
            let middle = y + h / 2;
            slot.caption(s, y + 3, p.label(), TEXT);
            if let Some(choices) = slot.choices(p) {
                for (index, (button, label)) in choices.enumerate() {
                    let (bg, fg) = if n.check_setting(self.id, i, index as f32).is_err() {
                        (BG, 0x617084)
                    } else if n.values[i] == index as f32 {
                        (accent, BG)
                    } else if button.contains(mouse) {
                        (0x405266, TEXT)
                    } else {
                        (0x253447, TEXT)
                    };
                    s.rect(button.x, button.y, button.w, button.h, bg);
                    let left = button.x + (button.w - label.chars().count() as i32 * 8) / 2;
                    s.text(left, middle - 4, label, 1, fg);
                }
                continue;
            }
            let center = x + w / 2;
            match n.selector_len(i) {
                Some(1) => {}
                Some(2) => dial::toggle(s, center, middle, n.values[i] == 1., accent),
                _ => {
                    let zero = (p.min < 0. && p.max > 0.).then(|| p.fraction(0.));
                    dial::knob(
                        s,
                        center,
                        middle,
                        p.fraction(n.values[i]).clamp(0., 1.),
                        zero,
                        accent,
                    );
                }
            }
            let value = n.value_label(i, ((w - 16) / 8) as usize);
            slot.caption(
                s,
                if n.selector_len(i) == Some(1) {
                    middle - 4
                } else {
                    y + h - 12
                },
                &value,
                accent,
            );
        }
        self.draw_presets(s, &l, n, mouse, accent);
        let count = if self.instances == 1 {
            "1 instance".into()
        } else {
            format!("{} instances", self.instances)
        };
        let badge_w = count.len() as i32 * 8 + 22;
        let mut badge_x = x + w - 18 - badge_w;
        s.rect(badge_x, y + h - 33, badge_w, 24, 0x223447);
        s.text(badge_x + 11, y + h - 25, &count, 1, accent);
        if self.shared > 0 {
            let code = format!("{} x Shared code", self.shared);
            let width = code.len() as i32 * 8 + 22;
            badge_x -= width + 8;
            s.rect(badge_x, y + h - 33, width, 24, 0x332c28);
            s.text(badge_x + 11, y + h - 25, &code, 1, GOLD);
        }
        if !self.error.is_empty() {
            let max_chars = ((badge_x - x - 32) / 8).max(0) as usize;
            for line in 0..2 {
                let text: String = self
                    .error
                    .chars()
                    .skip(line * max_chars)
                    .take(max_chars)
                    .collect();
                s.text(x + 20, y + h - 31 + line as i32 * 14, &text, 1, GOLD);
            }
        } else {
            let limit = ((badge_x - x - 32) / 8).max(0) as usize;
            let hint = if active {
                "Type name"
            } else {
                "Shift: fine   Double-click: reset"
            };
            s.text(x + 20, y + h - 25, &format!("{hint:.limit$}"), 1, DIM);
        }
    }
}

#[cfg(test)]
impl Designer {
    fn test_dialog_slot(&self, id: usize, i: usize) -> Slot {
        let n = &self.model.nodes[id];
        self.dialogs
            .iter()
            .find(|d| d.id == id)
            .map(|d| d.layout(self))
            .unwrap_or_else(|| Layout::new(self.canvas.width as i32, self.canvas.bottom as i32, n))
            .controls(n)
            .find(|&(index, _)| index == i)
            .unwrap()
            .1
    }
    pub(super) fn drag_control(&mut self, id: usize, i: usize, at: f32, bus: &Bus) {
        self.open_node_dialog(id);
        let slot = self.test_dialog_slot(id, i);
        let n = &self.model.nodes[id];
        let from = n.inputs()[i].fraction(n.values[i]);
        self.mouse = [(slot.x + slot.w / 2) as f32, (slot.y + slot.h / 2) as f32];
        let keys = Keyboard::default();
        self.dialog_input(&keys, true, true, bus, 48000);
        assert!(self.dialogs.last().unwrap().drag.is_some());
        // Drag past either end stop, as a user would with a continuous dial.
        let target = if at == 1. {
            1.01
        } else if at == 0. {
            -0.01
        } else {
            at
        };
        self.mouse[1] += (from - target) * DRAG_SPAN;
        self.dialog_input(&keys, false, true, bus, 48000);
        assert!(self.dialogs.last().unwrap().error.is_empty());
        self.dialog_input(&keys, false, false, bus, 48000);
        self.dialogs.clear();
    }
    pub(super) fn click_choice(&mut self, id: usize, i: usize, index: usize, bus: &Bus) {
        self.open_node_dialog(id);
        let slot = self.test_dialog_slot(id, i);
        let (button, _) = slot
            .choices(&self.model.nodes[id].inputs()[i])
            .unwrap()
            .nth(index)
            .unwrap();
        self.mouse = [
            (button.x + button.w / 2) as f32,
            (button.y + button.h / 2) as f32,
        ];
        let keys = Keyboard::default();
        self.dialog_input(&keys, true, true, bus, 48000);
        self.dialog_input(&keys, false, false, bus, 48000);
        self.dialogs.clear();
    }
    pub(super) fn double_click_dsp(&mut self, id: usize, bus: &Bus) {
        let mut keys = Keyboard::default();
        for _ in 0..2 {
            self.press(bus, 48000, &mut keys).unwrap();
            self.release_drag(bus, 48000).unwrap();
        }
        assert_eq!(self.dialogs.last().unwrap().id, id);
        let l = self.dialogs.last().unwrap().layout(self);
        let (_, slot, _) = l.buttons().next().unwrap();
        self.mouse = [(slot.x + 10) as f32, (slot.y + 10) as f32];
        self.dialog_input(&keys, true, true, bus, 48000);
    }
}

// SPEC.md §27 – Kompakta noder och noddialog
#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::Input;
    use model::Unit;

    // SPEC.md §78.1 – Tid och tonhöjd, §78.3 – Verifiering, §73.3 – Lägen
    #[test]
    fn delay_modes_reuse_time_and_preserve_legal_values() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let id = d.model.add(Unit::Delay, 0., 0.);
        let check = |d: &Designer, mode: &str, label: &str, max, default, display: &str| {
            let node = &d.model.nodes[id];
            assert_eq!(node.value_label(7, 16), mode);
            let time = &node.inputs()[8];
            assert_eq!(time.label(), label);
            assert_eq!((time.min, time.max, time.default), (1., max, default));
            assert_eq!(node.value_label(8, 16), display);
        };
        check(&d, "Ms", "Time ms", 1000., 250., "250");
        d.click_choice(id, 7, 1, &bus);
        check(&d, "Sync", "Division", 64., 8., "1/8");
        d.set_value(id, 8, 32., &bus).unwrap();
        d.click_choice(id, 7, 2, &bus);
        check(&d, "Note", "Key", 120., 58., "32");
        d.click_choice(id, 7, 0, &bus);
        check(&d, "Ms", "Time ms", 1000., 250., "32");
        d.set_value(id, 8, 121., &bus).unwrap();
        d.click_choice(id, 7, 2, &bus);
        check(&d, "Note", "Key", 120., 58., "58");
    }

    // SPEC.md §74.2 – Oscillator och ADSR, §74.4 – Verifiering
    // SPEC.md §107 – Gemensam normalisering
    #[test]
    fn factory_modes_keep_tuning_and_cables_while_changing_visible_controls() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let lfo = d.model.add(Unit::Lfo, 0., 0.);
        let visible = |n: &model::Node| {
            Layout::new(1120, 482, n)
                .controls(n)
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        };
        assert_eq!(visible(&d.model.nodes[0]), [0, 1, 2, 4, 5, 6, 8, 12]);
        assert_eq!(visible(&d.model.nodes[lfo]), [1, 2, 6, 8, 9, 12]);
        assert_eq!(d.model.nodes[0].value_label(0, 16), "1.000");
        assert!(d.model.connect(lfo, 0, 11));
        d.set_value(0, 4, -12., &bus).unwrap();
        d.set_value(0, 2, 4., &bus).unwrap();
        d.set_value(0, 10, 0.374, &bus).unwrap();
        assert_eq!(d.model.nodes[0].value_label(10, 16), "37.5%");
        d.set_value(0, 8, 1., &bus).unwrap();
        assert_eq!(visible(&d.model.nodes[0]), [1, 2, 6, 8, 9, 10, 12]);
        d.set_value(0, 8, 2., &bus).unwrap();
        d.set_value(0, 2, 6., &bus).unwrap();
        assert_eq!(visible(&d.model.nodes[0]), [1, 2, 4, 5, 6, 8, 12]);
        assert_eq!(d.model.nodes[0].values[4], -12.);
        assert_eq!(d.model.nodes[0].value_label(2, 16), "S&H");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("osc.json");
        d.model.save(&path).unwrap();
        let loaded = model::Model::load(&path).unwrap();
        assert_eq!(loaded, d.model);
        assert_eq!(loaded.nodes[0].values[10], 0.375);
        assert!(
            loaded
                .wires
                .iter()
                .any(|w| w.from == lfo && w.to == 0 && w.input == 11)
        );
    }

    // SPEC.md §73.3 – Lägen
    // SPEC.md §107 – Gemensam normalisering
    #[test]
    fn new_controls_use_the_existing_instances_mode() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let selector = "enum Mode { A, B }; param Mode mode;";
        let expanded =
            format!("{selector} uparam time default 5 {{ when mode == Mode.B {{ default 7 }} }};");
        for mode in [0., 1.] {
            let id = d.model.add(Unit::Code, 0., 0.);
            d.model.set_code(id, selector).unwrap();
            d.set_value(id, 0, mode, &bus).unwrap();
            d.model.set_code(id, &expanded).unwrap();
            let expected = if mode == 0. { 5. / 128. } else { 7. / 128. };
            assert_eq!(d.model.nodes[id].values[1], expected);
            assert_eq!(d.model.nodes[id].inputs()[1].default, expected);
        }
    }

    // SPEC.md §73.3 – Lägen, §73.4 – Verifiering
    // SPEC.md §107 – Gemensam normalisering
    #[test]
    fn conditional_controls_follow_each_instance_and_reload() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let source = r#"
            enum Mode { MS, SYNC };
            in signal;
            param Mode mode;
            uparam duration label "Time" default 50 format "{raw} ms" {
                when mode == Mode.SYNC { label "Division" range 1, 16 default 4 format "1/{raw}" }
            };
            nparam trim default -25 {
                when mode == Mode.SYNC { visible false }
            };
            out y; y = signal * duration + trim;
        "#;
        let [a, b] = std::array::from_fn(|_| {
            let id = d.model.add(Unit::Code, 0., 0.);
            d.model.set_code(id, source).unwrap();
            id
        });
        d.set_value(a, 1, 1., &bus).unwrap();
        let node = &d.model.nodes[a];
        assert_eq!(node.inputs()[2].label(), "Division");
        assert_eq!(node.value_label(2, 20), "1/4");
        assert_eq!(node.inputs()[2].default, 4. / 128.);
        assert_eq!(node.values, [0., 1., 4. / 128., -25. / 64.]);
        let layout = Layout::new(1120, 482, node);
        assert_eq!(
            layout.controls(node).map(|(i, _)| i).collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(d.model.nodes[b].value_label(2, 20), "50 ms");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("modes.json");
        d.model.save(&path).unwrap();
        d.model = model::Model::load(&path).unwrap();
        assert!(d.model.nodes[a].hidden(3));
        assert_eq!(d.model.nodes[a].value_label(2, 20), "1/4");
        d.set_value(a, 2, 8. / 128., &bus).unwrap();
        d.set_value(a, 1, 0., &bus).unwrap();
        assert_eq!(d.model.nodes[a].value_label(2, 20), "8 ms");
        assert_eq!(d.model.nodes[a].inputs()[2].default, 50. / 128.);
        assert!(!d.model.nodes[a].hidden(3));
        d.set_value(a, 1, 1., &bus).unwrap();
        assert_eq!(d.model.nodes[a].value_label(2, 20), "1/8");
    }

    fn click(d: &mut Designer, pos: Point, bus: &Bus) {
        d.mouse = d.view().screen(pos);
        d.press(bus, 48000, &mut Keyboard::default()).unwrap();
        d.release_drag(bus, 48000).unwrap();
    }

    // SPEC.md §72.1 – Val och layout, §72.2 – Interaktion
    #[test]
    fn switch_resets_to_its_declared_default_and_knobs_drag_relatively() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let id = d.model.add(Unit::Code, 0., 0.);
        d.model
            .set_code(
                id,
                r#"param enable "Enabled" ["Off","On"]=1; param a "Amount" [0,1600]=800;"#,
            )
            .unwrap();
        d.open_node_dialog(id);
        let toggle = d.test_dialog_slot(id, 0);
        header_click(&mut d, &bus, toggle);
        assert_eq!(d.model.nodes[id].values[0], 0.);
        header_click(&mut d, &bus, toggle);
        assert_eq!(d.model.nodes[id].values[0], 1.);
        let slot = d.test_dialog_slot(id, 1);
        let keys = Keyboard::default();
        d.mouse = [(slot.x + 20) as f32, (slot.y + 40) as f32];
        d.dialog_input(&keys, true, true, &bus, 48000);
        assert_eq!(d.model.nodes[id].values[1], 800.);
        d.mouse[1] -= 10.;
        d.dialog_input(&keys, false, true, &bus, 48000);
        assert_eq!(d.model.nodes[id].values[1], 900.);
        keys.inject(&[Input::Key(Key::LeftShift, true)]);
        d.dialog_input(&keys, false, true, &bus, 48000);
        assert_eq!(d.model.nodes[id].values[1], 900.);
        d.mouse[1] -= 10.;
        d.dialog_input(&keys, false, true, &bus, 48000);
        assert_eq!(d.model.nodes[id].values[1], 910.);
        d.dialog_input(&keys, false, false, &bus, 48000);
        header_click(&mut d, &bus, slot);
        assert_eq!(d.model.nodes[id].values[1], 910.);
        header_click(&mut d, &bus, slot);
        assert_eq!(d.model.nodes[id].values[1], 800.);
    }

    // SPEC.md §72.1 – Val och layout, §72.2 – Interaktion
    #[test]
    fn fine_motion_can_reach_every_index_in_a_long_list() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let id = d.model.add(Unit::Code, 0., 0.);
        let labels = (0..256)
            .map(|i| format!("\"Option {i}\""))
            .collect::<Vec<_>>()
            .join(",");
        d.model
            .set_code(id, &format!("param shape \"Shape\" [{labels}];"))
            .unwrap();
        d.open_node_dialog(id);
        let slot = d.test_dialog_slot(id, 0);
        let keys = Keyboard::default();
        keys.inject(&[Input::Key(Key::RightShift, true)]);
        d.mouse = [(slot.x + 25) as f32, (slot.y + 35) as f32];
        let y = d.mouse[1];
        let mut pool = d.model.build(48000).unwrap();
        // Re-grab after each drag to cover the full range in a small window.
        for start in (0..255).step_by(15) {
            d.mouse[1] = y;
            d.dialog_input(&keys, true, true, &bus, 48000);
            for offset in 1..=15 {
                d.mouse[1] = y - (offset as f32 * 1600. / 255.).round();
                d.dialog_input(&keys, false, true, &bus, 48000);
                assert!(d.dialogs.last().unwrap().error.is_empty());
                assert_eq!(d.model.nodes[id].values[0], (start + offset) as f32);
                bus.render(&mut pool, &mut [0f32; 2], 2);
            }
            d.dialog_input(&keys, false, false, &bus, 48000);
        }
    }

    // SPEC.md §72.1 – Val och layout, §72.2 – Interaktion
    #[test]
    fn declared_choices_are_directly_selectable_and_highlighted_after_a_signal_port() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let id = d.model.add(Unit::Code, 0., 0.);
        d.model
            .set_code(
                id,
                r#"in source; param shape "Shape" ["A", "B", "Wide"]; out y; y = source * shape;"#,
            )
            .unwrap();
        d.open_node_dialog(id);
        let buttons: Vec<_> = d
            .test_dialog_slot(id, 1)
            .choices(&d.model.nodes[id].inputs()[1])
            .unwrap()
            .map(|(slot, _)| slot)
            .collect();
        for (index, expected) in [(1, 1.), (2, 2.), (2, 0.), (2, 2.)] {
            header_click(&mut d, &bus, buttons[index]);
            assert_eq!(d.model.nodes[id].values[1], expected);
        }
        let n = &d.model.nodes[id];
        let slot = d.test_dialog_slot(id, 1);
        let mut screen = Screen::new(vec![]);
        d.dialogs
            .last()
            .unwrap()
            .draw(&mut screen, n, [0., 0.], None);
        let mut left = slot.x;
        for (index, (button, label)) in slot.choices(&n.inputs()[1]).unwrap().enumerate() {
            assert_eq!(label, ["A", "B", "Wide"][index]);
            assert!(button.x >= left && button.x + button.w <= slot.x + slot.w);
            left = button.x + button.w;
            let pixel = screen.pixels[button.y as usize * screen.width + button.x as usize];
            assert_eq!(pixel == draw::color(n), index == 2);
        }
    }

    // SPEC.md §72.1 – Val och layout, §72.2 – Interaktion
    #[test]
    fn global_mode_disables_note_and_long_wave_list_uses_a_stepped_knob() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.model.nodes[0].global = true;
        d.model.nodes[0].values[8] = 1.;
        for (index, expected) in [(2, 2.), (0, 2.), (1, 1.)] {
            d.click_choice(0, 8, index, &bus);
            assert_eq!(d.model.nodes[0].values[8], expected);
        }
        let wave = d.test_dialog_slot(0, 2);
        assert!(wave.choices(&d.model.nodes[0].inputs()[2]).is_none());
        for (at, label) in [(1., "S&H"), (0., "Sine")] {
            d.drag_control(0, 2, at, &bus);
            assert_eq!(d.model.nodes[0].value_label(2, 20), label);
        }
    }

    // SPEC.md §112 – Publicerade styrsignaler och Track Input
    #[test]
    fn track_input_selector_binds_by_slot_and_allows_disconnect() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let mut source = Model::new_value().unwrap();
        for (slot, title) in [(7, "Pitch"), (2, "Gain")] {
            let id = source.add(Unit::TrackOutput, 0., 0.);
            source.nodes[id].signal = Some(slot);
            source.nodes[id].signal_name = Some(title.into());
        }
        let p = &mut d.tracker.project;
        let mut track = p.tracks()[0].clone();
        track.label.name = "Ramp".into();
        track.patch = p.insert_patch_before_master("Controls");
        d.tracker
            .instruments
            .insert(track.patch.index(), Some(source));
        let index = p.add_track(track).unwrap();
        p.set_value_track(index, true).unwrap();
        let id = d.model.add(Unit::TrackInput, 0., 0.);
        d.model.nodes[id].signal = Some(7);
        assert_eq!(d.tracker.signals(&d.model)[1].1, "Ramp / Gain");
        d.open_node_dialog(id);
        let field = d.dialogs.last().unwrap().layout(&d).variable_field();
        d.mouse = [(field.x + field.w - 10) as f32, (field.y + 16) as f32];
        for expected in [Some(2), None, Some(7)] {
            d.dialog_input(&Keyboard::default(), true, true, &bus, 48000);
            assert_eq!(d.model.nodes[id].signal, expected);
            d.dialog_input(&Keyboard::default(), false, false, &bus, 48000);
        }
    }

    // SPEC.md §34.2 – READ och ACCUMULATE
    #[test]
    fn project_variable_selector_changes_one_instance_and_keeps_cables() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let code = "global float port_; global int i; accum float port;";
        d.apply_project_code(code.into(), &bus, 48000).unwrap();
        for unit in [Unit::Accumulate, Unit::Read] {
            let pair = [0., 100.].map(|x| {
                let id = d.model.add(unit, x, 0.);
                d.model.nodes[id]
                    .bind_variable(code, "port_".into())
                    .unwrap();
                id
            });
            let [id, other] = pair;
            if unit == Unit::Read {
                assert!(d.model.connect(id, 3, 0));
            } else {
                assert!(d.model.connect(0, id, 0));
            }
            let wires = d.model.wires.clone();
            d.open_node_dialog(id);
            let field = Layout::new(W as i32, H as i32 - 208, &d.model.nodes[id]).variable_field();
            for (x, expected) in [(field.x + field.w - 12, "port"), (field.x + 12, "port_")] {
                d.mouse = [x as f32, (field.y + 16) as f32];
                d.dialog_input(&Keyboard::default(), true, true, &bus, 48000);
                let error = &d.dialogs.last().unwrap().error;
                assert!(error.is_empty(), "{error}");
                assert_eq!(
                    d.model.nodes[id].project_variable.as_deref(),
                    Some(expected)
                );
                assert_eq!(
                    d.model.nodes[other].project_variable.as_deref(),
                    Some("port_")
                );
                assert_eq!(d.model.wires, wires);
            }
            d.dialogs.clear();
            let source = format!("{}\nport_ = 1;", d.model.nodes[id].source());
            d.model.set_code(id, &source).unwrap();
            assert!(d.model.nodes[id].project_variable.is_none());
            assert_eq!(d.model.nodes[id].source(), source);
        }
    }

    #[test]
    fn double_click_requires_two_stationary_clicks_on_the_same_node() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let original = d.model.clone();
        let title = [80., 21.];
        let body = [80., 58.];
        for point in [title, [401., 150.], title, body] {
            click(&mut d, point, &bus);
            assert!(!d.node_dialog_open());
        }
        click(&mut d, body, &bus);
        assert!(d.node_dialog_open());
        assert_eq!(d.selected, Some(0));
        let keys = Keyboard::default();
        d.mouse = [45., 16.];
        d.dialog_input(&keys, true, true, &bus, 48000);
        assert!(d.node_dialog_open());
        keys.inject(&[Input::Key(Key::Escape, true)]);
        d.dialog_input(&keys, false, false, &bus, 48000);
        assert!(!d.node_dialog_open());
        assert_eq!(original, d.model);
        click(&mut d, title, &bus);
        d.mouse = d.view().screen(title);
        d.press(&bus, 48000, &mut Keyboard::default()).unwrap();
        d.mouse[0] += 18.;
        d.release_drag(&bus, 48000).unwrap();
        assert!(!d.node_dialog_open());
        click(&mut d, title, &bus);
        assert!(!d.node_dialog_open());
        let port = d.output(0, 0);
        click(&mut d, port, &bus);
        click(&mut d, title, &bus);
        assert!(!d.node_dialog_open());
        click(&mut d, title, &bus);
        let l = Layout::new(W as i32, H as i32 - 208, &d.model.nodes[0]);
        d.mouse = [(l.x + 52) as f32, (l.y + 28) as f32];
        d.dialog_input(&Keyboard::default(), true, true, &bus, 48000);
        assert!(d.editing_node_name());
    }

    // SPEC.md §37.5 – Fabriksnoder, editor och äldre patchar
    #[test]
    fn factory_modulation_inputs_are_cable_ports_without_controls() {
        let mut d = Designer::default();
        for (unit, names) in [
            (Unit::Oscillator, &["phasemod", "ratiomod", "pwm"][..]),
            (Unit::Lfo, &["phasemod", "ratiomod", "pwm"]),
            (Unit::Filter, &["fm", "rm"]),
            (Unit::Distortion, &["drivemod"]),
            (Unit::Wavefolder, &["drivemod"]),
            (Unit::Saturator, &["drivemod"]),
            (Unit::BitReducer, &["bitsmod"]),
            (Unit::Decimator, &["ratemod"]),
        ] {
            let id = d.model.add(unit, 0., 0.);
            let node = &d.model.nodes[id];
            let layout = Layout::new(W as i32, H as i32, node);
            for &name in names {
                let i = node.inputs().iter().position(|p| p.name == name).unwrap();
                assert!(node.connectable(i), "{unit:?} {name}");
                assert!(layout.controls(node).all(|(index, _)| index != i));
            }
        }
    }

    #[test]
    fn sixteen_parameters_are_accessible_and_signal_only_nodes_have_no_controls() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.toggle_tracker(&bus);
        d.viewport(W, H, [1.; 2], [0.; 2]);
        d.toggle_tracker(&bus);
        let mut s = Screen::new(vec![0.; 640]);
        for (width, height) in [(W, H), (1600, 960)] {
            d.viewport(width, height, [1.; 2], [0.; 2]);
            s.resize(width, height);
            d.draw(&mut s);
            for _ in 0..2 {
                click(&mut d, [66., 17.], &bus);
            }
            assert!(d.node_dialog_open());
            d.draw(&mut s);
            let l = Layout::new(width as i32, height as i32 - 208, &d.model.nodes[0]);
            d.mouse = [(l.x + l.width - 60) as f32, (l.y + 30) as f32];
            d.dialog_input(&Keyboard::default(), true, true, &bus, 48000);
            assert!(!d.node_dialog_open());
        }
        let id = d.model.add(Unit::Code, 340., 25.);
        let source = (0..16)
            .map(|i| format!("param amount{i};"))
            .collect::<String>();
        d.model.set_code(id, &source).unwrap();
        for (width, height) in [(W, H), (1600, 960)] {
            d.viewport(width, height, [1.; 2], [0.; 2]);
            s.resize(width, height);
            d.open_node_dialog(id);
            d.draw(&mut s);
            let l = Layout::new(width as i32, height as i32 - 208, &d.model.nodes[id]);
            for i in 0..16 {
                let slot = d.test_dialog_slot(id, i);
                assert!(slot.x > 0 && slot.x + slot.w < width as i32);
                assert!(slot.y > 0 && slot.y + slot.h < height as i32 - 208);
                assert!(slot.y > l.y + 48);
                d.drag_control(id, i, 0.75, &bus);
                assert_eq!(d.model.nodes[id].values[i], 0.5);
            }
        }
        d.model.set_code(id, "in a; in b; out y; y=a+b;").unwrap();
        let n = &d.model.nodes[id];
        assert_eq!(Layout::new(1120, 482, n).controls(n).count(), 0);
    }

    // SPEC.md §2 – Tangentbord, MIDI och fokus, §27 – Kompakta noder och noddialog
    #[test]
    fn preview_keys_and_panic_still_work_with_windows_open() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.open_node_dialog(0);
        let mut keys = Keyboard::default();
        let mut events = Vec::new();
        for (key, down) in [(Key::Z, true), (Key::Z, false), (Key::F12, true)] {
            keys.inject(&[Input::Key(key, down)]);
            d.dialog_input(&keys, false, false, &bus, 48000);
            keys.route(true, |e| events.push(e), |_, _, _, _| false);
        }
        assert!(d.node_dialog_open() && !d.tracking());
        assert!(matches!(
            events.as_slice(),
            [Event::On { .. }, Event::Off { .. }, Event::Panic]
        ));
    }

    // SPEC.md §72.2 – Interaktion
    #[test]
    fn losing_focus_cancels_the_knob_drag_and_rejected_updates_preserve_the_value() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.open_node_dialog(0);
        let slot = d.test_dialog_slot(0, 1);
        let keys = Keyboard::default();
        d.mouse = [(slot.x + 12) as f32, (slot.y + 12) as f32];
        d.dialog_input(&keys, true, true, &bus, 48000);
        let value = d.model.nodes[0].values[1];
        d.left = true;
        d.cancel_drag();
        d.dialog_input(&keys, !d.left, true, &bus, 48000);
        d.mouse[1] += 20.;
        d.dialog_input(&keys, false, true, &bus, 48000);
        assert_eq!(d.model.nodes[0].values[1], value);
        d.dialog_input(&keys, false, false, &bus, 48000);
        while bus.edit(Edit::Set(0, 1, value)).is_ok() {}
        d.dialog_input(&keys, true, true, &bus, 48000);
        d.mouse[1] += 40.;
        d.dialog_input(&keys, false, true, &bus, 48000);
        assert_eq!(d.model.nodes[0].values[1], value);
        assert!(!d.dialogs.last().unwrap().error.is_empty());
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    fn pair() -> Designer {
        let mut d = Designer::default();
        let mut other = d.model.nodes[0].clone();
        other.y = 165.;
        d.model.nodes.push(other);
        d.sync_node_names();
        d.viewport(W, H, [1.; 2], [0.; 2]);
        d.open_node_dialog(0);
        d
    }

    fn header_click(d: &mut Designer, bus: &Bus, slot: Slot) {
        d.mouse = [(slot.x + slot.w / 2) as f32, (slot.y + slot.h / 2) as f32];
        d.dialog_input(&Keyboard::default(), true, true, bus, 48000);
        if d.node_dialog_open() {
            d.dialog_input(&Keyboard::default(), false, false, bus, 48000);
        }
    }

    fn assert_badges(d: &Designer, s: &mut Screen, label: &str, shared: Option<&str>) {
        d.draw(s);
        let layout = Layout::new(s.width as i32, s.height as i32 - 208, &d.model.nodes[0]);
        let x = layout.x + layout.width - 29 - label.len() as i32 * 8;
        let y = layout.y + layout.height - 25;
        let area = y as usize * s.width..(y as usize + 8) * s.width;
        let pixels = s.pixels[area.clone()].to_vec();
        s.text(x, y, label, 1, draw::color(&d.model.nodes[0]));
        if let Some(code) = shared {
            s.text(x - 30 - code.len() as i32 * 8, y, code, 1, GOLD);
        }
        assert!(pixels == s.pixels[area], "expected footer text {label}");
    }

    #[test]
    fn inline_name_field_keeps_count_on_error_and_unique_updates_only_selected_instance() {
        let bus = Bus::new();
        let mut d = pair();
        let mut s = Screen::new(vec![0.; 640]);
        let original = d.model.clone();
        let l = Layout::new(W as i32, H as i32 - 208, &d.model.nodes[0]);
        let mut buttons = l.buttons();
        let (_, dsp, _) = buttons.next().unwrap();
        let (_, unique, _) = buttons.next().unwrap();
        let (_, close, _) = buttons.next().unwrap();
        assert!(
            l.name_field().x + l.name_field().w <= dsp.x
                && dsp.x + dsp.w <= unique.x
                && unique.x + unique.w <= close.x
        );
        assert_badges(&d, &mut s, "2 instances", None);
        header_click(&mut d, &bus, l.name_field());
        assert!(d.editing());
        let type_name = |d: &mut Designer, value: &str| {
            let keys = Keyboard::default();
            keys.inject(&value.chars().map(Input::Character).collect::<Vec<_>>());
            keys.inject(&[Input::Key(Key::Enter, true)]);
            d.dialog_input(&keys, false, false, &bus, 48000);
        };
        for invalid in ["Mul", " "] {
            type_name(&mut d, invalid);
            let dialog = d.dialogs.last().unwrap();
            assert!(d.editing() && !dialog.error.is_empty());
            assert_eq!(d.model, original);
            assert_badges(&d, &mut s, "2 instances", None);
        }
        type_name(&mut d, "Warm oscillator");
        assert!(!d.editing());
        assert_eq!(d.node_type_info(4).unwrap(), ("Warm oscillator".into(), 2));
        header_click(&mut d, &bus, unique);
        assert_badges(&d, &mut s, "1 instance", Some("1 x Shared code"));
        assert_eq!(
            d.node_type_info(0).unwrap(),
            ("Warm oscillator#2".into(), 1)
        );
        assert_eq!(d.node_type_info(4).unwrap(), ("Warm oscillator".into(), 1));
        let detached = d.model.clone();
        header_click(&mut d, &bus, l.name_field());
        type_name(&mut d, "Mul");
        assert!(!d.dialogs.last().unwrap().error.is_empty());
        assert_badges(&d, &mut s, "1 instance", Some("1 x Shared code"));
        let keys = Keyboard::default();
        keys.inject(&[Input::Key(Key::Escape, true)]);
        d.dialog_input(&keys, false, false, &bus, 48000);
        header_click(&mut d, &bus, unique);
        assert_eq!(d.model, detached);
        header_click(&mut d, &bus, dsp);
        assert!(!d.node_dialog_open());
        let editor = d.draft.as_ref().unwrap();
        assert_eq!(editor.id, Some(0));
        assert_eq!(editor.group, Some(("Warm oscillator#2".into(), 1)));
    }

    // SPEC.md §2 – Tangentbord, MIDI och fokus, §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn name_focus_suppresses_notes_but_keeps_release_and_panic_then_escape_only_cancels_edit() {
        let mut d = pair();
        let bus = Bus::new();
        let original = d.model.clone();
        let mut keys = Keyboard::default();
        let mut events = Vec::new();
        keys.inject(&[Input::Key(Key::Z, true)]);
        keys.route(true, |e| events.push(e), |_, _, _, _| false);
        let field = Layout::new(W as i32, H as i32 - 208, &d.model.nodes[0]).name_field();
        d.mouse = [(field.x + 20) as f32, (field.y + 15) as f32];
        keys.inject(&[
            Input::Key(Key::X, true),
            Input::Character('x'),
            Input::Key(Key::Z, false),
            Input::Key(Key::F12, true),
        ]);
        d.dialog_input(&keys, true, true, &bus, 48000);
        keys.editing |= d.editing();
        keys.route(true, |e| events.push(e), |_, _, _, _| false);
        assert!(matches!(
            events.as_slice(),
            [Event::On { .. }, Event::Off { .. }, Event::Panic]
        ));
        keys.inject(&[Input::Key(Key::Escape, true)]);
        d.dialog_input(&keys, false, false, &bus, 48000);
        assert!(!d.editing() && d.node_dialog_open());
        assert_eq!(d.model, original);
        keys.route(true, |_| panic!(), |_, _, _, _| false);
        keys.inject(&[Input::Key(Key::Escape, true)]);
        d.dialog_input(&keys, false, false, &bus, 48000);
        assert!(d.node_dialog_open());
        let edit = Layout::new(W as i32, H as i32 - 208, &d.model.nodes[0])
            .buttons()
            .next()
            .unwrap()
            .1;
        header_click(&mut d, &bus, edit);
        assert_eq!(d.draft.as_ref().unwrap().group.as_ref().unwrap().1, 2);
    }
}
