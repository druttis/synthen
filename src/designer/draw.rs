use super::*;
use crate::screen::*;
use model::Unit;

const EDGE: u32 = 0x304254;
const BLUE: u32 = 0x81b9ff;

fn color(unit: Unit) -> u32 {
    match unit {
        Unit::Sine | Unit::Saw => GREEN,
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
        if (0. ..W as f32).contains(&x) && (0. ..H as f32).contains(&y) {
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
        if let Some(editor) = &self.draft {
            editor.draw(s);
            return;
        }
        let v = self.view();
        let step = 24. * v.zoom;
        for i in 0..=(W as f32 / step) as i32 {
            for j in 0..=(H as f32 / step) as i32 {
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
        s.rect(0, 0, LEFT as i32, 510, PANEL);
        s.rect(0, 0, 1120, 62, 0x141d2a);
        s.text(16, 21, "SYNTHEN", 3, GREEN);
        button(s, 200, 15, 100, "PATCH", !self.panel);
        button(s, 306, 15, 100, "PANEL", self.panel);
        if let Some(id) = self.single_group() {
            s.text(425, 26, &format!("GROUP #{}", id + 1), 1, GREEN);
            button(s, 548, 15, 108, "INSTANCE", false);
            if self.model.groups[id].definition.is_some() {
                button(s, 660, 15, 132, "MAKE UNIQUE", false);
            }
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
            s.text(18, 119, "EXPOSE CONTROLS", 1, DIM);
            if let Some(id) = self.selected {
                let node = &self.model.nodes[id];
                s.text(
                    18,
                    149,
                    &format!("{} #{}", node.unit.title(), id + 1),
                    1,
                    TEXT,
                );
                for (i, input) in node.inputs().iter().enumerate() {
                    let active = node
                        .layout(self.scope)
                        .controls
                        .iter()
                        .any(|c| c.input == i);
                    let action = if active { "-" } else { "+" };
                    button(
                        s,
                        12,
                        184 + i as i32 * 40,
                        160,
                        &format!("{action} {:.16}", input.name),
                        active,
                    );
                }
            } else {
                s.text(18, 149, "Select a module", 1, TEXT);
                s.text(18, 169, "in Patch or Panel", 1, TEXT);
            }
            s.text(18, 440, "Drag headers to", 1, DIM);
            s.text(18, 460, "move controls.", 1, DIM);
        } else {
            s.text(18, 85, "MODULES  /  ADD", 1, DIM);
            for (i, unit) in UNITS.iter().enumerate() {
                let y = 110 + i as i32 * 36;
                let hover =
                    self.mouse[0] < LEFT && (y as f32..(y + 36) as f32).contains(&self.mouse[1]);
                s.rect(12, y, 160, 34, if hover { EDGE } else { 0x202c3b });
                s.rect(12, y, 3, 34, color(*unit));
                s.text(26, y + 10, unit.title(), 2, TEXT);
                s.text(151, y + 13, "+", 1, color(*unit));
            }
            button(s, 12, 444, 160, "REMOVE SELECTED", false);
        }
        s.rect(184, 482, 936, 28, PANEL);
        let hint = if !self.message.is_empty() {
            &self.message
        } else if self.panel {
            "Select modules with < > including hidden panels   /   Drag headers to arrange   /   Tab returns to patch"
        } else {
            "Shift+click select   Ctrl+G group   Ctrl+Shift+G ungroup   /   Drag to wire   Right-click input to unplug"
        };
        s.text(
            200,
            492,
            hint,
            1,
            if self.message.is_empty() { DIM } else { GOLD },
        );
    }

    fn group_card(&self, s: &mut Screen, id: usize, g: &model::Group) {
        let v = self.view();
        let [a, b] = v.screen([g.x, g.y]);
        let h = groups::height(g) * v.zoom;
        if a < -400. || a > 1120. || b + h < 0. || b > 510. {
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
            if !(0. ..510.).contains(&b) {
                return;
            }
            let tint = if out { GREEN } else { BLUE };
            s.dot(a as i32, b as i32, 6, tint);
            s.text(x + 14, b as i32 - 4, &format!("{label:.16}"), 1, tint);
        };
        for (i, &(n, j)) in g.inputs.iter().enumerate() {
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

    fn card(&self, s: &mut Screen, id: usize, control: Option<&model::Control>) {
        let node = &self.model.nodes[id];
        let v = self.view();
        let pos = control.map_or_else(|| self.pos(id), |c| c.pos);
        let [fx, fy] = v.screen(pos);
        if !(-400. ..1120.).contains(&fx) || !(-460. ..510.).contains(&fy) {
            return;
        }
        let (x, y) = (fx as i32, fy as i32);
        let w = (WIDTH * v.zoom) as i32;
        let height = if control.is_some() {
            80.
        } else {
            60. + ROW * node.values.len() as f32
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
        let title_size = if w < 180 || control.is_some() { 1 } else { 2 };
        let title = control.map(|_| format!("{} #{}", node.unit.title(), id + 1));
        s.text(
            x + 12,
            y + (17. * v.zoom) as i32 - 4 * title_size,
            title.as_deref().unwrap_or(node.unit.title()),
            title_size,
            TEXT,
        );
        if !self.panel && node.unit == Unit::Code {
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
            let row = if control.is_some() { 0 } else { i };
            let cy = v.screen([pos[0], pos[1] + 52. + row as f32 * ROW])[1] as i32;
            let wired = self.wired(id, i);
            let val = node.values[i];
            let margin = (14. * v.zoom) as i32;
            let width = w - 2 * margin;
            let fill =
                (width as f64 * (val as f64 - p.min as f64) / (p.max as f64 - p.min as f64)) as i32;
            s.text(x + margin, cy - 8, &format!("{:.9}", p.name), 1, TEXT);
            let label = if wired {
                "CABLE".into()
            } else if val.abs() >= 100000. {
                format!("{val:.1e}")
            } else if val.abs() >= 100. {
                format!("{val:.0}")
            } else {
                format!("{val:.3}")
            };
            s.text(
                x + w - margin - label.len() as i32 * 8,
                cy - 8,
                &label,
                1,
                if wired { DIM } else { tint },
            );
            s.rect(x + margin, cy + 6, width, 4, EDGE);
            if !wired {
                s.rect(x + margin, cy + 6, fill, 4, tint);
                s.rect(x + margin + fill - 2, cy + 4, 4, 8, TEXT);
            }
            if !self.panel {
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
