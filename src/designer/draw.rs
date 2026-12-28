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

pub(super) fn color(node: &model::Node) -> u32 {
    let inputs = node.inputs();
    let base = match (
        inputs.iter().any(model::Input::signal_only),
        node.output_count() > 0,
    ) {
        (false, true) => GREEN,
        (true, true) => GOLD,
        (true, false) => 0xed90af,
        (false, false) => BLUE,
    };
    if inputs.iter().any(model::Input::modulation) {
        return base;
    }
    // Mix in one quarter neutral gray, rounding each channel separately.
    let channel = |shift: u32| (((base >> shift & 255) * 3 + 128 + 2) / 4) << shift;
    channel(16) | channel(8) | channel(0)
}

fn input_port(s: &mut Screen, x: i32, y: i32, port: &model::Input, tint: u32, wired: bool) {
    if port.modulation() {
        let mut diamond = |radius: i32, color| {
            for dy in -radius..=radius {
                let half = radius - dy.abs();
                s.rect(x - half, y + dy, 2 * half + 1, 1, color);
            }
        };
        diamond(7, tint);
        if !wired {
            diamond(3, BG);
        }
    } else {
        s.dot(x, y, 6, tint);
        if !wired {
            s.dot(x, y, 3, BG);
        }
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
        if self.library.draw_details(s) {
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
                color(&self.model.nodes[wire.from]),
            );
        }
        if let Some(Drag::Cable((id, output))) = self.drag {
            cable(s, v.screen(self.output(id, output)), self.mouse, TEXT);
        }
        for id in 0..self.model.nodes.len() {
            self.card(s, id);
        }
        self.draw_toolbar(s);
        let bottom = s.height as i32 - 208;
        s.rect(0, bottom, s.width as i32, 28, PANEL);
        self.library.draw(
            s,
            self.mouse,
            self.selected.is_some(),
            self.drag.is_none() && self.node_dialog.is_none() && self.rename_node.is_none(),
        );
        let fx = self.tracker.fx_preview_hint();
        let hint = if !self.library.notice.is_empty() {
            &self.library.notice
        } else if !self.message.is_empty() {
            &self.message
        } else if let Some(hint) = &fx {
            hint
        } else {
            "Double-click node to edit   /   Space quick search   /   Right-click input to unplug   /   Shift + right-click title for Voice/Global"
        };
        s.text(
            12,
            bottom + 10,
            hint,
            1,
            if self.message.is_empty() && self.library.notice.is_empty() {
                DIM
            } else {
                GOLD
            },
        );
        if let Some(dialog) = &self.node_dialog {
            dialog.draw(s, &self.model.nodes[dialog.id], self.mouse);
        }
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
    }

    fn scope_badge(&self, s: &mut Screen, id: usize, x: i32, center: i32) {
        if self.model.nodes[id].global {
            s.rect(x + 7, center - 7, 13, 14, GOLD);
            s.text(x + 10, center - 4, "G", 1, BG);
        }
    }

    pub(super) fn card(&self, s: &mut Screen, id: usize) {
        let n = &self.model.nodes[id];
        let v = self.view();
        let [fx, fy] = v.screen(self.pos(id));
        let w = (COMPACT_WIDTH * v.zoom) as i32;
        let h = (n.compact_height() * v.zoom) as i32;
        if fx + w as f32 + 8. < 0.
            || fx > s.width as f32 + 8.
            || fy + h as f32 + 8. < 0.
            || fy > s.height as f32 + 8.
        {
            return;
        }
        let (x, y) = (fx as i32, fy as i32);
        let tint = color(n);
        let selected = self.selected == Some(id);
        s.rect(
            x - 1,
            y - 1,
            w + 2,
            h + 2,
            if selected { tint } else { EDGE },
        );
        s.rect(x, y, w, h, PANEL);
        let header = (30. * v.zoom) as i32;
        s.rect(x, y, w, header, 0x243447);
        s.rect(x, y, 3, header, tint);
        let title = n.type_title();
        self.scope_badge(s, id, x, y + header / 2);
        let margin = if n.global { 24 } else { 12 };
        let available = ((w - margin - 12) / 8) as usize;
        let title_chars = if n.output_count() == 1 {
            let reserve = n.output_at(0).unwrap().chars().count().min(available / 3);
            available - reserve - 1
        } else {
            available
        };
        s.text(
            x + margin,
            y + header / 2 - 4,
            &format!("{title:.title_chars$}"),
            1,
            TEXT,
        );
        for i in 0..n.output_count() {
            let name = n.output_at(i).unwrap();
            let [a, b] = v.screen(self.output(id, i));
            let len = if n.output_count() == 1 {
                available - title.chars().count().min(title_chars) - 1
            } else {
                available
            };
            let label = format!("{name:.len$}");
            s.text(
                a as i32 - 12 - label.chars().count() as i32 * 8,
                b as i32 - 4,
                &label,
                1,
                tint,
            );
            s.dot(a as i32, b as i32, 6, tint);
        }
        for (i, p) in n.inputs().iter().enumerate() {
            if !n.connectable(i) {
                continue;
            }
            let [a, b] = v.screen(self.input(id, i));
            s.text(x + 12, b as i32 - 4, &format!("{:.13}", p.name), 1, TEXT);
            let hot = matches!(self.drag, Some(Drag::Cable(_)))
                && near(v.world(self.mouse), self.input(id, i));
            input_port(
                s,
                a as i32,
                b as i32,
                p,
                if hot { TEXT } else { tint },
                self.wired(id, i),
            );
        }
    }

    pub(super) fn expanded_card(&self, s: &mut Screen, id: usize) {
        let node = &self.model.nodes[id];
        let v = self.view();
        let [fx, fy] = v.screen(self.pos(id));
        let height = node.expanded_height();
        let (x, y) = (fx as i32, fy as i32);
        let w = (WIDTH * v.zoom) as i32;
        let h = (height * v.zoom) as i32;
        let tint = color(node);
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
        s.text(
            x + 24,
            y + (17. * v.zoom) as i32 - 4,
            &format!("{name:.14}"),
            1,
            TEXT,
        );
        for i in 0..node.output_count() {
            let dy = if node.output_count() == 1 {
                20.
            } else {
                49. + node.row_height() * node.values.len() as f32 + 26. * i as f32
            };
            let [ox, oy] = v.screen([node.x + WIDTH, node.y + dy]);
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
            let cy =
                v.screen([node.x, node.y + 36. + node.row_height() * (i as f32 + 0.5)])[1] as i32;
            if node.connectable(i) {
                input_port(s, x, cy, p, tint, false);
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

            let label = node.value_label(i, 8);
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
        assert_eq!(s.pixels[y as usize * s.width + x as usize], 0x65cfad);
    }
}

impl model::Node {
    pub(super) fn value_label(&self, i: usize, max_chars: usize) -> String {
        let p = &self.inputs()[i];
        let val = self.values[i];
        if let Some(param) = &p.control {
            let display = param.display(val);
            // Keep the exponent visible even in narrow node controls.
            if display.len() > max_chars
                && let synthen::dsp::ControlKind::Normalized { max, .. } = param.kind
            {
                format!("{:.1e}", val * max)
            } else {
                display
            }
        } else if let Some(options) = self.factory_selector(i) {
            options[(val.round() as usize).min(options.len() - 1)].into()
        } else if self.unit == Unit::Oscillator && p.name == "semitones" {
            format!("{val:+.0}")
        } else if self.unit == Unit::Envelope && p.name == "sustain" {
            format!("{:.1}%", val * 100.)
        } else if self.unit == Unit::Envelope
            && matches!(p.name.as_ref(), "attack" | "decay" | "release")
        {
            format!("{:.0} ms", val * 1000.)
        } else if val.abs() >= 100000. {
            format!("{val:.1e}")
        } else if val.abs() >= 100. {
            format!("{val:.0}")
        } else {
            format!("{val:.3}")
        }
    }
}

// SPEC.md §28 – Nodfärg och portform
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_patch_ports_and_modulation_choose_the_palette() {
        let mut model = Model::default();
        let id = model.add(Unit::Code, 0., 0.);
        for (ports, muted, full) in [
            ("out y;", 0x65cfad, 0x5ce9bc),
            ("in a; in b; out y; out z;", 0xdfad6e, 0xffbc68),
            ("in a;", 0xd28ca3, 0xed90af),
            ("", 0x81abdf, 0x81b9ff),
        ] {
            for (extra, expected) in [("", muted), ("modin depth;", full)] {
                let code = format!(
                    r#"param level; nparam gain "Gain" [0,2]; audioin left,right; audioout l,r; {ports}{extra} l=left; r=right;"#
                );
                model.set_code(id, &code).unwrap();
                assert_eq!(color(&model.nodes[id]), expected, "{code}");
            }
        }
    }

    #[test]
    fn factory_nodes_match_new_code_with_the_same_ports() {
        let mut model = Model::default();
        let id = model.add(Unit::Code, 0., 0.);
        for unit in model::factory_units() {
            let other = model.add(unit, 0., 0.);
            let source = model.nodes[other].source();
            model.set_code(id, &source).unwrap();
            assert_eq!(
                color(&model.nodes[other]),
                color(&model.nodes[id]),
                "{unit:?}"
            );
        }
    }

    #[test]
    fn changing_ports_on_apply_updates_colors_without_rewiring() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let wires = d.model.wires.clone();
        let id = 1;
        assert_eq!(color(&d.model.nodes[id]), 0x65cfad);
        d.draft = Some(editor::Editor::new(
            Some(id),
            "in signal; modin depth; out value; value = signal + depth;".into(),
        ));
        d.apply_code(&bus, 48000).unwrap();
        assert_eq!(color(&d.model.nodes[id]), 0xffbc68);
        assert_eq!(d.model.wires, wires);
    }

    #[test]
    fn ordinary_ports_are_round_and_only_modulation_is_diamond_shaped() {
        let mut d = Designer::default();
        d.model.wires.clear();
        let id = d.model.add(Unit::Code, 380., 56.);
        d.model
            .set_code(id, "in direct; modin depth; out value; value=direct+depth;")
            .unwrap();
        let mut s = Screen::new(vec![0.; 640]);
        let pixel = |s: &Screen, x: i32, y: i32| s.pixels[y as usize * s.width + x as usize];
        for expanded in [false, true] {
            s.pixels.fill(BG);
            if expanded {
                d.expanded_card(&mut s, id);
            } else {
                d.card(&mut s, id);
            }
            for i in [0, 1] {
                let pt = if expanded {
                    [380., 56. + 36. + 32. * (i as f32 + 0.5)]
                } else {
                    d.input(id, i)
                };
                let [x, y] = d.view().screen(pt).map(|p| p as i32);
                assert_eq!(pixel(&s, x, y), BG);
                assert_eq!(pixel(&s, x + 5, y), GOLD);
                assert_eq!(pixel(&s, x + 4, y + 4) == GOLD, i == 0);
                assert_eq!(pixel(&s, x + 7, y) == GOLD, i == 1);
            }
            let point = if expanded {
                [380. + WIDTH, 76.]
            } else {
                d.output(id, 0)
            };
            let [x, y] = d.view().screen(point).map(|p| p as i32);
            assert_eq!(pixel(&s, x + 3, y + 4), GOLD);
        }
        let source = color(&d.model.nodes[0]);
        for i in [0, 1] {
            assert!(d.model.connect(0, id, i));
            assert_eq!(color(&d.model.nodes[id]), GOLD);
            assert_eq!(color(&d.model.nodes[0]), source);
            let p = d.input(id, i);
            assert_eq!(d.hit_input([p[0] - 11., p[1]]), Some((id, i)));
            let [x, y] = d.view().screen(p).map(|p| p as i32);
            d.card(&mut s, id);
            assert_eq!(pixel(&s, x, y), GOLD);
        }
        d.draw(&mut s);
        let [sx, sy] = d.view().screen(d.output(0, 0));
        let [tx, ty] = d.view().screen(d.input(id, 1));
        let x = (sx + tx) as i32 / 2;
        assert!((sy as i32..ty as i32).any(|y| pixel(&s, x, y) == GREEN));
        d.mouse = d.view().screen(d.input(id, 1));
        d.drag = Some(Drag::Cable((0, 0)));
        d.card(&mut s, id);
        let [x, y] = d.mouse.map(|p| p as i32);
        assert_eq!(pixel(&s, x, y), TEXT);
    }
}
