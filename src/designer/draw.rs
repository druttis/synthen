use super::*;
use crate::screen::*;
use model::Unit;

const EDGE: u32 = 0x304254;
const BLUE: u32 = 0x81b9ff;

pub(super) fn short_title(unit: Unit) -> &'static str {
    match unit {
        Unit::Oscillator => "Osc",
        Unit::Envelope => "ADSR",
        Unit::AudioInput => "Audio In",
        Unit::AudioOutput => "Audio Out",
        Unit::Output => "Mono Out",
        _ => unit.title(),
    }
}

fn color(unit: Unit) -> u32 {
    match unit {
        Unit::Oscillator => GREEN,
        Unit::Envelope | Unit::Lfo => GOLD,
        Unit::Output | Unit::AudioOutput => 0xed90af,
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
            self.library.draw(s, self.mouse, self.selected.is_some());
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
        for wire in &self.model.wires {
            cable(
                s,
                v.screen(self.output(wire.from, wire.output)),
                v.screen(self.input(wire.to, wire.input)),
                color(self.model.nodes[wire.from].unit),
            );
        }
        if let Some(Drag::Cable((id, output))) = self.drag {
            cable(s, v.screen(self.output(id, output)), self.mouse, TEXT);
        }
        for id in 0..self.model.nodes.len() {
            self.card(s, id);
        }
        s.rect(0, 0, LEFT as i32, s.height as i32 - 180, PANEL);
        s.rect(0, 0, s.width as i32, 62, 0x141d2a);
        button(s, 12, 15, 164, "F2   TRACKER", false);
        button(
            s,
            188,
            15,
            130,
            "PROJECT DSP",
            !self.model.project_code.is_empty(),
        );
        if let Some(id) = self.selected {
            s.text(
                328,
                26,
                &format!(
                    "#{} {:.*}",
                    id + 1,
                    if self.model.nodes[id].global { 7 } else { 14 },
                    self.model.nodes[id].type_title()
                ),
                1,
                TEXT,
            );
            if self.model.nodes[id].global {
                s.text(432, 26, "LOCAL G", 1, GOLD);
            }
            button(
                s,
                494,
                15,
                154,
                &format!("{}  >", self.mode(id).label()),
                false,
            );
        } else {
            s.text(
                434,
                26,
                &format!(
                    "{:02} NODES   /   {:02} CABLES",
                    self.model.nodes.len(),
                    self.model.wires.len()
                ),
                1,
                DIM,
            );
        }
        button(
            s,
            804,
            15,
            86,
            &format!("{}% HOME", (100. * v.zoom).round()),
            false,
        );
        let playing = self.tracker.is_playing();
        button(
            s,
            660,
            15,
            132,
            if playing { "F5  STOP" } else { "F5  PLAY" },
            playing,
        );
        button(s, 902, 15, 92, "OPEN", false);
        button(s, 1004, 15, 92, "SAVE AS", false);
        button(s, 12, 71, 160, "LIBRARY   SPACE", false);
        for (i, unit) in UNITS.iter().enumerate() {
            let y = 110 + i as i32 * UNIT_ROW;
            let hover =
                self.mouse[0] < LEFT && (y as f32..(y + UNIT_ROW) as f32).contains(&self.mouse[1]);
            s.rect(
                12,
                y,
                160,
                UNIT_ROW - 2,
                if hover { EDGE } else { 0x202c3b },
            );
            s.rect(12, y, 3, UNIT_ROW - 2, color(*unit));
            let title = short_title(*unit);
            let scale = if title.len() > 7 { 1 } else { 2 };
            s.text(26, y + 16 - scale * 4, title, scale, TEXT);
            s.text(151, y + 13, "+", 1, color(*unit));
        }
        button(s, 12, 444, 160, "REMOVE SELECTED", false);
        let bottom = s.height as i32 - 208;
        s.rect(184, bottom, s.width as i32 - 184, 28, PANEL);
        let fx = self.tracker.fx_preview_hint();
        let hint = if !self.message.is_empty() {
            &self.message
        } else if let Some(hint) = &fx {
            hint
        } else {
            "Space: library   /   Drag output to input   /   Right-click input: unplug   /   Right-click title: Voice/Global"
        };
        s.text(
            200,
            bottom + 10,
            hint,
            1,
            if self.message.is_empty() { DIM } else { GOLD },
        );
        if let Some(rename) = &self.rename_node {
            let x = (s.width as i32 - 460) / 2;
            let y = 110;
            s.rect(x, y, 460, 124, EDGE);
            s.rect(x + 1, y + 1, 458, 122, PANEL);
            s.text(
                x + 18,
                y + 15,
                "RENAME NODE TYPE    /    ALL INSTANCES",
                1,
                GREEN,
            );
            s.rect(x + 16, y + 38, 428, 32, BG);
            s.text(x + 24, y + 50, &format!("{}_", rename.text), 1, TEXT);
            let hint = if rename.error.is_empty() {
                "ENTER  Save     ESC  Cancel"
            } else {
                &rename.error
            };
            s.text(x + 18, y + 88, &format!("{hint:.51}"), 1, GOLD);
        }
        if self.library.open {
            self.library.draw(s, self.mouse, false);
        }
    }

    fn scope_badge(&self, s: &mut Screen, id: usize, x: i32, center: i32) {
        if self.model.nodes[id].global {
            s.rect(x + 7, center - 7, 13, 14, GOLD);
            s.text(x + 10, center - 4, "G", 1, BG);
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
        let selected = self.selected == Some(id);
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
        let title = n.type_title();
        self.scope_badge(s, id, x, y + header / 2);
        let len = if compact { 8 } else { 4 };
        s.text(
            x + 24,
            y + header / 2 - 4,
            &format!("{title:.len$}"),
            1,
            TEXT,
        );
        for i in 0..n.output_count() {
            let name = n.output_at(i).unwrap();
            let [a, b] = v.screen(self.output(id, i));
            if compact || n.output_count() > 1 {
                let len = if !compact {
                    1
                } else if n.output_count() > 1 {
                    ((w - 28) / 8).max(1) as usize
                } else {
                    ((w - 94) / 8).clamp(2, 10) as usize
                };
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

    pub(super) fn card(&self, s: &mut Screen, id: usize) {
        let node = &self.model.nodes[id];
        let v = self.view();
        let [fx, fy] = v.screen(self.pos(id));
        let mode = self.mode(id);
        let height = mode.height(node);
        if fx + mode.width() * v.zoom + 8. < 0.
            || fx > s.width as f32 + 8.
            || fy + height * v.zoom + 8. < 0.
            || fy > s.height as f32 + 8.
        {
            return;
        }
        if mode != model::NodeMode::Expanded {
            self.small_card(s, id, fx as i32, fy as i32);
            return;
        }
        let (x, y) = (fx as i32, fy as i32);
        let w = (WIDTH * v.zoom) as i32;
        let h = (height * v.zoom) as i32;
        let tint = color(node.unit);
        s.rect(x + 4, y + 5, w, h, 0x090d14);
        s.rect(
            x - 1,
            y - 1,
            w + 2,
            h + 2,
            if self.selected == Some(id) {
                tint
            } else {
                EDGE
            },
        );
        s.rect(x, y, w, h, PANEL);
        s.rect(x, y, w, (34. * v.zoom) as i32, 0x243447);
        s.rect(x, y, 4, (34. * v.zoom) as i32, tint);
        let name = node.type_title();
        self.scope_badge(s, id, x, y + (17. * v.zoom) as i32);
        let title_size = if w < 180 || name.len() * 16 + 24 > (77. * v.zoom) as usize {
            1
        } else {
            2
        };
        s.text(
            x + 24,
            y + (17. * v.zoom) as i32 - 4 * title_size,
            &format!(
                "{name:.width$}",
                width = ((77. * v.zoom - 24.).max(8.) as usize) / (8 * title_size as usize)
            ),
            title_size,
            TEXT,
        );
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
        for i in 0..node.output_count() {
            let [ox, oy] = v.screen(self.output(id, i));
            let label = if node.output_count() == 1 {
                "OUT".to_string()
            } else {
                node.output_at(i)
                    .unwrap()
                    .chars()
                    .take(((w - 28) / 8).max(1) as usize)
                    .collect()
            };
            s.text(
                ox as i32 - 12 - 8 * label.chars().count() as i32,
                oy as i32 - 4,
                &label,
                1,
                tint,
            );
            s.dot(ox as i32, oy as i32, 7, BG);
            s.dot(ox as i32, oy as i32, 5, tint);
        }
        for (i, p) in node.inputs().iter().enumerate() {
            let cy = v.screen(self.input(id, i))[1] as i32;
            let wired = self.wired(id, i);
            if node.connectable(i) {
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
            if p.signal_only() {
                s.text(
                    x + (14. * v.zoom) as i32,
                    cy - 4,
                    &format!("{:.12}", p.label()),
                    1,
                    TEXT,
                );
                continue;
            }
            let val = node.values[i];
            let margin = (14. * v.zoom) as i32;
            let width = w - 2 * margin;
            let fill = (width as f32 * p.fraction(val)) as i32;

            let label = if let Some(param) = &p.control {
                let display = param.display(val);
                // Keep the exponent visible even in narrow node controls.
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
            } else if node.unit == Unit::Envelope && p.name == "sustain" {
                format!("{:.1}%", val * 100.)
            } else if node.unit == Unit::Envelope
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
            let choice = node.selector_len(i).is_some();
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
                s.rect(x + margin, cy - 10, width, 20, EDGE);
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
                tint,
            );
            if choice && p.control.is_some() {
                s.rect(x + margin, cy + 8, fill, 2, tint);
            } else if choice && p.name == "wave" {
                for step in 0..28 {
                    let phase = step as f32 / 14.;
                    let sample = if val < 0.5 {
                        (phase * std::f32::consts::TAU).sin()
                    } else {
                        2. * phase.fract() - 1.
                    };
                    s.rect(x + w / 2 - 14 + step, cy - (sample * 5.) as i32, 1, 2, tint);
                }
            } else if choice {
                for step in 0..4 {
                    s.rect(
                        x + w / 2 - 14 + step * 8,
                        cy - 3,
                        6,
                        6,
                        if step == val.round() as i32 { tint } else { BG },
                    );
                }
            } else {
                s.rect(x + margin, cy + 6, width, 4, EDGE);

                s.rect(x + margin, cy + 6, fill, 4, tint);
                s.rect(x + margin + fill - 2, cy + 4, 4, 8, TEXT);
            }
        }
    }
}

// SPEC.md §5 – Redigering av kodnoder, Fönster och arbetsyta
#[test]
fn lower_output_ports_remain_visible_when_node_header_is_scrolled_offscreen() {
    let mut d = Designer::default();
    let [x, y] = d.view().world([280., -500.]);
    let id = d.model.add(Unit::Code, x, y);
    let source: String = (0..26).map(|i| format!("out port{i};\n")).collect();
    d.model.set_code(id, &source).unwrap();
    let mut s = Screen::new(vec![]);
    d.card(&mut s, id);
    for port in [24, 25] {
        let [x, y] = d.view().screen(d.output(id, port));
        assert_eq!(
            s.pixels[y as usize * s.width + x as usize],
            color(Unit::Code)
        );
    }
}
