use super::*;
use crate::screen::*;
use model::{ControlKind, Unit};

const EDGE: u32 = 0x304254;
const BLUE: u32 = 0x81b9ff;

fn short_title(unit: Unit) -> &'static str {
    match unit {
        Unit::Oscillator => "OSC",
        Unit::Envelope => "ADSR",
        _ => unit.title(),
    }
}

fn color(unit: Unit) -> u32 {
    match unit {
        Unit::Oscillator => GREEN,
        Unit::Envelope | Unit::Lfo => GOLD,
        Unit::Output => 0xed90af,
        Unit::Code => 0xc6a0fa,
        _ => BLUE,
    }
}

fn cable(s: &mut Screen, a: Point, b: Point, tint: u32) {
    let bend = ((b[0] - a[0]).abs() * 0.55).clamp(60., 220.);
    let steps = ((b[0] - a[0]).abs() + (b[1] - a[1]).abs() + bend * 2.).min(3200.) as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let f = t * t * (3. - 2. * t);
        let x = a[0] + (b[0] - a[0]) * f + 3. * t * (1. - t) * (1. - 2. * t) * bend;
        let y = a[1] + (b[1] - a[1]) * f;
        if (0. ..s.width as f32).contains(&x) && (0. ..s.height as f32).contains(&y) {
            s.dot(x as i32, y as i32, 1, tint);
        }
    }
}

pub(super) fn button(s: &mut Screen, x: i32, y: i32, w: i32, text: &str, active: bool) {
    s.rect(x, y, w, 32, if active { GREEN } else { 0x233141 });
    s.text(
        x + (w - text.len() as i32 * 8) / 2,
        y + 12,
        text,
        1,
        if active { BG } else { TEXT },
    );
}

impl Designer {
    pub fn draw(&self, s: &mut Screen) {
        s.pixels.fill(BG);
        if self.tracking() {
            self.draw_tracker(s);
            return;
        }
        if let Some(editor) = &self.draft {
            editor.draw(s);
            return;
        }
        if self.library.open && !self.library.quick {
            self.library
                .draw(s, self.mouse, self.single_group().is_some());
            return;
        }
        let v = self.view();
        let step = 24. * v.zoom;
        for i in 0..=(s.width as f32 / step) as i32 {
            for j in 0..=(s.height as f32 / step) as i32 {
                let [x, y] = v.offset;
                s.rect(
                    (x.rem_euclid(step) + i as f32 * step) as i32,
                    (y.rem_euclid(step) + j as f32 * step) as i32,
                    2,
                    2,
                    0x263344,
                );
            }
        }
        if !self.panel {
            for w in &self.model.wires {
                let Some((a, b)) = self.route(w) else {
                    continue;
                };
                cable(
                    s,
                    v.screen(a),
                    v.screen(b),
                    color(self.model.nodes[w.from].unit),
                );
            }
            if let Some(Drag::Cable(id)) = self.drag
                && let Some(a) = self.source(id)
            {
                cable(s, v.screen(a), self.mouse, TEXT);
            }
        }
        for id in 0..self.model.nodes.len() {
            if self.visible(id) {
                self.card(s, id, None);
            }
        }
        if self.panel {
            for (id, node) in self.model.nodes.iter().enumerate() {
                if !self.panel_member(id) {
                    continue;
                }
                for control in &node.layout(self.scope).controls {
                    self.card(s, id, Some(control));
                }
            }
        } else {
            for (id, g) in self.model.groups.iter().enumerate() {
                if g.parent == self.scope {
                    self.group_card(s, id, g);
                }
            }
        }
        s.rect(0, 0, LEFT as i32, s.height as i32 - 180, PANEL);
        s.rect(0, 0, s.width as i32, 62, 0x141d2a);
        button(s, 12, 15, 164, "F2   TRACKER", false);
        button(s, 200, 15, 100, "PATCH", !self.panel);
        button(s, 306, 15, 100, "PANEL", self.panel);
        if let Some(id) = self.single_group() {
            s.text(425, 26, &format!("GROUP #{}", id + 1), 1, GREEN);
            button(s, 548, 15, 108, "INSTANCE", false);
            if self.model.groups[id].definition.is_some() {
                button(s, 660, 15, 132, "MAKE UNIQUE", false);
            }
        } else if !self.panel
            && let Some(id) = self.selected
        {
            let location = self
                .scope
                .map_or_else(|| format!("#{}", id + 1), |g| format!("G{} ESC", g + 1));
            s.text(420, 26, &location, 1, GREEN);
            button(
                s,
                494,
                15,
                154,
                &format!("{}  >", self.mode(id).label()),
                false,
            );
        } else if let Some(id) = self.scope {
            s.text(
                434,
                26,
                &format!("GROUP #{}   /   ESC BACK", id + 1),
                1,
                GREEN,
            );
        } else {
            s.text(
                434,
                26,
                &format!(
                    "{:02} MODULES   /   {:02} CABLES",
                    self.model.nodes.len(),
                    self.model.wires.len()
                ),
                1,
                DIM,
            );
        }
        if let Some(id) = self.selected {
            let label = if self.model.nodes[id].layout(self.scope).panel_hidden {
                "SHOW PANEL"
            } else {
                "HIDE PANEL"
            };
            button(s, 660, 15, 132, label, false);
        }
        button(
            s,
            804,
            15,
            86,
            &format!("{}% HOME", (100. * v.zoom).round()),
            false,
        );
        button(s, 902, 15, 92, "OPEN", false);
        button(s, 1004, 15, 92, "SAVE AS", false);
        if self.panel {
            s.text(14, 85, "FRONT PANEL", 1, GREEN);
            button(s, 108, 72, 30, "<", false);
            button(s, 142, 72, 30, ">", false);
            s.text(
                18,
                119,
                match self.pick {
                    None => "EXPOSE CONTROLS",
                    Some(instruments::Pick::X) => "PICK X INPUT",
                    Some(instruments::Pick::Y(_)) => "PICK Y INPUT",
                },
                1,
                if self.picking() { GOLD } else { DIM },
            );
            if let Some(id) = self.selected {
                let node = &self.model.nodes[id];
                s.text(
                    18,
                    149,
                    &format!("{} #{}", node.unit.title(), id + 1),
                    1,
                    TEXT,
                );
                let controls = &node.layout(self.scope).controls;
                if node.values.len() >= 2 {
                    let active = controls
                        .iter()
                        .any(|c| matches!(c.kind, ControlKind::Xy(_)));
                    button(
                        s,
                        12,
                        432,
                        76,
                        if self.picking() {
                            "CANCEL"
                        } else if active {
                            "- XY"
                        } else {
                            "+ XY"
                        },
                        active,
                    );
                }
                if node.output().is_some() {
                    let active = controls.iter().any(|c| c.kind == ControlKind::Scope);
                    button(
                        s,
                        94,
                        432,
                        78,
                        if active { "- SCOPE" } else { "+ SCOPE" },
                        active,
                    );
                }
                for (i, input) in node.inputs().iter().enumerate() {
                    let active = node
                        .layout(self.scope)
                        .controls
                        .iter()
                        .any(|c| c.kind.single() && c.input == i);
                    let active = match self.pick {
                        Some(instruments::Pick::Y(x)) => x == i,
                        Some(_) => false,
                        None => active,
                    };
                    let action = if active { "-" } else { "+" };
                    button(
                        s,
                        12,
                        184 + i as i32 * node.expose_step(),
                        160,
                        &format!("{action} {:.16}", input.label()),
                        active,
                    );
                }
            } else {
                s.text(18, 149, "Select a module", 1, TEXT);
                s.text(18, 169, "in Patch or Panel", 1, TEXT);
            }
        } else {
            button(s, 12, 71, 160, "LIBRARY   SPACE", false);
            for (i, unit) in UNITS.iter().enumerate() {
                let y = 110 + i as i32 * 36;
                let hover =
                    self.mouse[0] < LEFT && (y as f32..(y + 36) as f32).contains(&self.mouse[1]);
                s.rect(12, y, 160, 34, if hover { EDGE } else { 0x202c3b });
                s.rect(12, y, 3, 34, color(*unit));
                s.text(26, y + 10, short_title(*unit), 2, TEXT);
                s.text(151, y + 13, "+", 1, color(*unit));
            }
            button(s, 12, 444, 160, "REMOVE SELECTED", false);
        }
        let bottom = s.height as i32 - 208;
        s.rect(184, bottom, s.width as i32 - 184, 28, PANEL);
        let hint = if !self.message.is_empty() {
            &self.message
        } else if self.panel {
            "Click type to cycle   /   Drag knobs up or down   /   < > selects hidden modules too   /   Tab to patch"
        } else {
            "Shift+click select   Ctrl+G group   Ctrl+Shift+G ungroup   /   Drag to wire   Right-click input to unplug"
        };
        s.text(
            200,
            bottom + 10,
            hint,
            1,
            if self.message.is_empty() { DIM } else { GOLD },
        );
        if self.library.open {
            self.library.draw(s, self.mouse, false);
        }
    }

    fn group_card(&self, s: &mut Screen, id: usize, g: &model::Group) {
        let v = self.view();
        let [a, b] = v.screen([g.x, g.y]);
        let h = groups::height(g) * v.zoom;
        if a < -400. || a > s.width as f32 || b + h < 0. || b > s.height as f32 - 180. {
            return;
        }
        let (x, y, w, h) = (a as i32, b as i32, (WIDTH * v.zoom) as i32, h as i32);
        let edge = if self.marked.groups.contains(&id) {
            GREEN
        } else {
            BLUE
        };
        s.rect(x, y, w, h, edge);
        s.rect(x + 2, y + 2, w - 4, h - 4, PANEL);
        s.rect(x + 2, y + 2, w - 4, (32. * v.zoom) as i32, EDGE);
        let label = match g.definition {
            Some(def) => format!("#{} / DEF {}", id + 1, def),
            None => format!("GROUP #{}", id + 1),
        };
        s.text(x + 10, y + 10, &label, 1, edge);
        s.text(x + w - 46, y + 10, "OPEN", 1, GREEN);
        let socket = |s: &mut Screen, i, out, label: String| {
            let [a, b] = v.screen(groups::port(g, i, out));
            if !(0. ..s.height as f32 - 180.).contains(&b) {
                return;
            }
            let tint = if out { GREEN } else { BLUE };
            s.dot(a as i32, b as i32, 6, tint);
            s.text(x + 14, b as i32 - 4, &format!("{label:.16}"), 1, tint);
        };
        for (i, &(n, j)) in g.inputs.iter().enumerate() {
            if !self.model.nodes[n].connectable(j) {
                continue;
            }
            socket(
                s,
                i,
                false,
                format!("IN  #{} {}", n + 1, self.model.nodes[n].inputs()[j].name),
            );
        }
        for (i, &n) in g.outputs.iter().enumerate() {
            socket(
                s,
                i,
                true,
                format!(
                    "OUT #{} {}",
                    n + 1,
                    self.model.nodes[n].output().unwrap_or_default()
                ),
            );
        }
    }

    fn draw_control(
        &self,
        s: &mut Screen,
        id: usize,
        c: &model::Control,
        label: &str,
        wired: bool,
    ) {
        let node = &self.model.nodes[id];
        let val = node.values[c.input];
        let p = &node.inputs()[c.input];
        let kind = c.kind;
        let tint = color(node.unit);
        let v = self.view();
        let [a, b] = v.screen(c.pos);
        let (x, y, w, margin) = (
            a as i32,
            b as i32,
            (WIDTH * v.zoom) as i32,
            (14. * v.zoom) as i32,
        );
        let center = y + (56. * v.zoom) as i32;
        let ink = if wired { DIM } else { tint };
        let fraction = p.fraction(val);
        let mut left = x + margin;
        let mut right = x + w - margin;
        if kind == ControlKind::Knob {
            let r = (17. * v.zoom) as i32;
            let cx = x + r + 7;
            s.dot(cx, center, r, EDGE);
            s.dot(cx, center, r - 2, BG);
            if !wired {
                for step in 0..=32 {
                    let angle = (step as f32 / 32. - 0.5) * std::f32::consts::PI * 1.5;
                    let point = |len: f32| {
                        (
                            cx + (len * angle.sin()).round() as i32,
                            center - (len * angle.cos()).round() as i32,
                        )
                    };
                    let (a, b) = point(r as f32);
                    s.dot(
                        a,
                        b,
                        1,
                        if step as f32 <= fraction * 32. {
                            ink
                        } else {
                            EDGE
                        },
                    );
                }
                let angle = (fraction - 0.5) * std::f32::consts::PI * 1.5;
                for length in 2..r - 2 {
                    s.dot(
                        cx + (angle.sin() * length as f32).round() as i32,
                        center - (angle.cos() * length as f32).round() as i32,
                        1,
                        ink,
                    );
                }
            }
            left = cx + r + 8;
        }
        let line = center - (12. * v.zoom) as i32;
        if kind == ControlKind::Button {
            let high = !wired && val >= p.min.midpoint(p.max);
            right -= 42;
            s.rect(
                right + 6,
                center - 10,
                40,
                20,
                if high { ink } else { EDGE },
            );
            s.text(
                right + 14,
                center - 4,
                if wired {
                    " - "
                } else if high {
                    "MAX"
                } else {
                    "MIN"
                },
                1,
                if high { BG } else { TEXT },
            );
        }
        let available = ((right - left) / 8).max(3) as usize;
        let limit = if kind == ControlKind::Select {
            available / 2
        } else {
            available
        };
        let label = &format!("{label:.limit$}");
        let reserve = if kind == ControlKind::Select {
            8 * (label.chars().count() as i32 + 1)
        } else {
            0
        };
        let count = ((right - left - reserve) / 8).clamp(1, 18) as usize;
        s.text(left, line, &format!("{:.count$}", p.label()), 1, TEXT);
        if kind == ControlKind::Select {
            for j in 0..5 {
                let a = x + w * j / 5;
                let b = x + w * (j + 1) / 5;
                let active = !wired && (fraction * 4.).round() as i32 == j;
                s.rect(
                    a + 2,
                    center + 3,
                    b - a - 4,
                    (14. * v.zoom) as i32,
                    if active { ink } else { EDGE },
                );
            }
            s.text(
                right - label.chars().count() as i32 * 8,
                line,
                label,
                1,
                ink,
            );
        } else {
            s.text(left, center + 3, label, 1, ink);
        }
    }

    fn small_card(&self, s: &mut Screen, id: usize, x: i32, y: i32) {
        let n = &self.model.nodes[id];
        let mode = self.mode(id);
        let compact = mode == model::NodeMode::Compact;
        let v = self.view();
        let w = (mode.width() * v.zoom) as i32;
        let h = (mode.height(n) * v.zoom) as i32;
        let tint = color(n.unit);
        let selected = self.selected == Some(id) || self.marked.nodes.contains(&id);
        s.rect(
            x - 1,
            y - 1,
            w + 2,
            h + 2,
            if selected { tint } else { EDGE },
        );
        s.rect(x, y, w, h, PANEL);
        let header = if compact { (30. * v.zoom) as i32 } else { h };
        s.rect(x, y, w, header, 0x243447);
        s.rect(x, y, 3, header, tint);
        let title = short_title(n.unit);
        let len = if compact { 8 } else { 5 };
        s.text(
            x + 12,
            y + header / 2 - 4,
            &format!("{title:.len$}"),
            1,
            TEXT,
        );
        if let Some(name) = n.output() {
            let [a, b] = v.screen(self.output(id));
            if compact {
                let len = ((w - 94) / 8).clamp(2, 10) as usize;
                let label = format!("{name:.len$}");
                s.text(
                    a as i32 - 12 - label.chars().count() as i32 * 8,
                    b as i32 - 4,
                    &label,
                    1,
                    tint,
                );
            }
            s.dot(a as i32, b as i32, 6, tint);
        }
        for (i, p) in n.inputs().iter().enumerate() {
            if !n.connectable(i) {
                continue;
            }
            let [a, b] = v.screen(self.input(id, i));
            if compact {
                s.text(x + 12, b as i32 - 4, &format!("{:.13}", p.name), 1, TEXT);
            }
            let hot = matches!(self.drag, Some(Drag::Cable(_)))
                && near(v.world(self.mouse), self.input(id, i));
            s.dot(a as i32, b as i32, 6, if hot { TEXT } else { tint });
            if !self.wired(id, i) {
                s.dot(a as i32, b as i32, 3, BG);
            }
        }
    }

    pub(super) fn card(&self, s: &mut Screen, id: usize, control: Option<&model::Control>) {
        let node = &self.model.nodes[id];
        let v = self.view();
        let pos = control.map_or_else(|| self.pos(id), |c| c.pos);
        let [fx, fy] = v.screen(pos);
        if !(-400. ..s.width as f32).contains(&fx)
            || !(-460. ..s.height as f32 - 180.).contains(&fy)
        {
            return;
        }
        if self.mode(id) != model::NodeMode::Expanded {
            self.small_card(s, id, fx as i32, fy as i32);
            return;
        }
        let (x, y) = (fx as i32, fy as i32);
        let w = (WIDTH * v.zoom) as i32;
        let height = if let Some(c) = control {
            c.kind.height()
        } else {
            node.expanded_height()
        };
        let h = (height * v.zoom) as i32;
        let tint = color(node.unit);
        s.rect(x + 4, y + 5, w, h, 0x090d14);
        s.rect(
            x - 1,
            y - 1,
            w + 2,
            h + 2,
            if self.selected == Some(id) || self.marked.nodes.contains(&id) {
                tint
            } else {
                EDGE
            },
        );
        s.rect(x, y, w, h, PANEL);
        s.rect(x, y, w, (34. * v.zoom) as i32, 0x243447);
        s.rect(x, y, 4, (34. * v.zoom) as i32, tint);
        let name = short_title(node.unit);
        let title_size = if w < 180
            || control.is_some()
            || (!self.panel && name.len() * 16 + 12 > (77. * v.zoom) as usize)
        {
            1
        } else {
            2
        };
        let title = control.map(|_| format!("{} #{}", name, id + 1));
        s.text(
            x + 12,
            y + (17. * v.zoom) as i32 - 4 * title_size,
            title.as_deref().unwrap_or(name),
            title_size,
            TEXT,
        );
        if let Some(c) = control {
            let left = x + (controls::TYPE_X * v.zoom) as i32;
            let mid = y + (17. * v.zoom) as i32;
            s.rect(left, y + 4, x + w - left - 4, (34. * v.zoom) as i32 - 8, BG);
            let name = c.kind.label();
            s.text(
                (left + x + w - 4) / 2 - name.len() as i32 * 4,
                mid - 4,
                name,
                1,
                tint,
            );
        }
        if let Some(c) = control
            && !c.kind.single()
        {
            self.instrument_card(s, id, c);
            return;
        }
        if !self.panel {
            let bx = x + (77. * v.zoom) as i32;
            s.rect(
                bx,
                y + 5,
                (62. * v.zoom) as i32,
                (34. * v.zoom) as i32 - 10,
                BG,
            );
            s.text(
                x + (108. * v.zoom) as i32 - 16,
                y + (17. * v.zoom) as i32 - 4,
                "EDIT",
                1,
                tint,
            );
        }
        if !self.panel && node.output().is_some() {
            let [ox, oy] = v.screen(self.output(id));
            s.text(ox as i32 - 34, oy as i32 - 4, "OUT", 1, tint);
            s.dot(ox as i32, oy as i32, 7, BG);
            s.dot(ox as i32, oy as i32, 5, tint);
        }
        for (i, p) in node.inputs().iter().enumerate() {
            if control.is_some_and(|c| c.input != i) {
                continue;
            }
            let cy = if control.is_some() {
                v.screen([pos[0], pos[1] + 52.])[1]
            } else {
                v.screen(self.input(id, i))[1]
            } as i32;
            let wired = self.wired(id, i);
            let val = node.values[i];
            let margin = (14. * v.zoom) as i32;
            let width = w - 2 * margin;
            let fill = (width as f32 * p.fraction(val)) as i32;

            let label = if wired {
                "CABLE".into()
            } else if let Some(param) = &p.control {
                let display = param.display(val);
                // Keep the exponent visible even in narrow front panel controls.
                if display.len() > 8
                    && let synthen::dsp::ControlKind::Normalized { max, .. } = param.kind
                {
                    format!("{:.1e}", val * max)
                } else {
                    display
                }
            } else if let Some(options) = node.factory_selector(i) {
                options[(val.round() as usize).min(options.len() - 1)].into()
            } else if node.unit == Unit::Oscillator && p.name == "semitones" {
                format!("{val:+.0}")
            } else if node.unit == Unit::Envelope && control.is_none() && p.name == "sustain" {
                format!("{:.1}%", val * 100.)
            } else if node.unit == Unit::Envelope
                && control.is_none()
                && matches!(p.name.as_ref(), "attack" | "decay" | "release")
            {
                format!("{:.0} ms", val * 1000.)
            } else if val.abs() >= 100000. {
                format!("{val:.1e}")
            } else if val.abs() >= 100. {
                format!("{val:.0}")
            } else {
                format!("{val:.3}")
            };
            if let Some(c) = control
                && c.kind != ControlKind::Slider
            {
                self.draw_control(s, id, c, &label, wired);
                continue;
            }
            let choice = node.selector_len(i).is_some() && control.is_none();
            let available = ((width - if choice { 12 } else { 0 }) / 8).max(3) as usize;
            let mut label = label;
            if p.control.is_some() {
                let limit = available - (available / 3).max(1) - 1;
                label = format!("{label:.limit$}");
            }
            let value_width = label.chars().count();
            let name_limit = if p.control.is_some() {
                available - value_width - 1
            } else {
                9
            };
            let text_y = if choice { cy - 4 } else { cy - 8 };
            if choice {
                s.rect(
                    x + margin,
                    cy - 10,
                    width,
                    20,
                    if wired { BG } else { EDGE },
                );
            }
            s.text(
                x + margin + if choice { 6 } else { 0 },
                text_y,
                &format!("{:.name_limit$}", p.label()),
                1,
                TEXT,
            );
            s.text(
                x + w - margin - value_width as i32 * 8 - if choice { 6 } else { 0 },
                text_y,
                &label,
                1,
                if wired { DIM } else { tint },
            );
            if choice && !wired && p.control.is_some() {
                s.rect(x + margin, cy + 8, fill, 2, tint);
            } else if choice && !wired && p.name == "wave" {
                for step in 0..28 {
                    let phase = step as f32 / 14.;
                    let sample = if val < 0.5 {
                        (phase * std::f32::consts::TAU).sin()
                    } else {
                        2. * phase.fract() - 1.
                    };
                    s.rect(x + w / 2 - 14 + step, cy - (sample * 5.) as i32, 1, 2, tint);
                }
            } else if choice && !wired {
                for step in 0..4 {
                    s.rect(
                        x + w / 2 - 14 + step * 8,
                        cy - 3,
                        6,
                        6,
                        if step == val.round() as i32 { tint } else { BG },
                    );
                }
            } else if !choice {
                s.rect(x + margin, cy + 6, width, 4, EDGE);
                if !wired {
                    s.rect(x + margin, cy + 6, fill, 4, tint);
                    s.rect(x + margin + fill - 2, cy + 4, 4, 8, TEXT);
                }
            }
            if !self.panel && node.connectable(i) {
                s.dot(x, cy, 7, BG);
                let highlight = matches!(self.drag, Some(Drag::Cable(_)))
                    && near(v.world(self.mouse), self.input(id, i));
                s.dot(
                    x,
                    cy,
                    5,
                    if highlight {
                        TEXT
                    } else if wired {
                        tint
                    } else {
                        DIM
                    },
                );
                if !wired {
                    s.dot(x, cy, 3, BG);
                }
            }
        }
    }
}
