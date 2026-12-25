use super::*;
use crate::screen::{BG, DIM, GOLD, GREEN, Screen, TEXT};
use model::ControlKind::{Scope, Xy};

#[derive(Clone, Copy)]
pub(super) enum Pick {
    X,
    Y(usize),
}

const HISTORY: usize = 256;
#[derive(Default)]
pub(super) struct Monitors {
    generation: u64,
    nodes: [Option<usize>; 4],
    history: std::collections::VecDeque<[f32; 4]>,
}

impl Monitors {
    pub(super) fn reset(&mut self) {
        self.nodes = [None; 4];
        self.generation = self.generation.wrapping_add(1);
        self.history.clear();
    }
}

impl Designer {
    pub fn picking(&self) -> bool {
        self.pick.is_some()
    }

    pub(super) fn update_monitors(&mut self, bus: &Bus) {
        let mut nodes = [None; 4];
        if self.panel && !self.tracking() {
            let ids = (0..self.model.nodes.len()).filter(|&id| {
                self.panel_member(id)
                    && self.model.nodes[id]
                        .layout(self.scope)
                        .controls
                        .iter()
                        .any(|c| c.kind == Scope)
            });
            for (slot, id) in nodes.iter_mut().zip(ids) {
                *slot = Some(id);
            }
        }
        let m = &mut self.monitors;
        if m.nodes != nodes {
            let next = m.generation.wrapping_add(1);
            if bus.edit(Edit::Monitor(next, nodes)).is_ok() {
                m.reset();
                m.nodes = nodes;
            } else {
                return;
            }
        }
        for _ in 0..bus.monitors.len() {
            if let Some((generation, samples)) = bus.monitors.pop()
                && generation == m.generation
            {
                if m.history.len() == HISTORY {
                    m.history.pop_front();
                }
                m.history.push_back(samples);
            }
        }
    }

    pub(super) fn panel_action(&mut self, id: usize, x: f32, y: f32) {
        let n = &self.model.nodes[id];
        if (432. ..464.).contains(&y) {
            let xy = x < 92.;
            if (xy && n.values.len() < 2) || (!xy && n.output().is_none()) {
                return;
            }
            let controls = &n.layout(self.scope).controls;
            if let Some(index) = controls.iter().position(|c| {
                if xy {
                    matches!(c.kind, Xy(_))
                } else {
                    c.kind == Scope
                }
            }) {
                self.model.nodes[id]
                    .layout_mut(self.scope)
                    .controls
                    .remove(index);
                self.model.sync_layout(id, self.scope);
                self.pick = None;
            } else if xy {
                self.pick = if self.pick.is_none() {
                    Some(Pick::X)
                } else {
                    None
                };
            } else {
                self.pick = None;
                self.add_control(id, 0, Scope);
            }
            return;
        }
        let step = n.expose_step() as f32;
        let i = ((y - 184.) / step) as usize;
        if i >= n.values.len() || (y - 184.) % step >= 32. {
            return;
        }
        match self.pick {
            None => self.toggle_control(id, i),
            Some(Pick::X) => self.pick = Some(Pick::Y(i)),
            Some(Pick::Y(a)) if a != i => {
                self.add_control(id, a, Xy(i));
                self.pick = None;
            }
            _ => self.message = "Choose a different input for Y".into(),
        }
    }

    pub(super) fn set_xy(&mut self, id: usize, index: usize, bus: &Bus) -> Result<(), String> {
        let node = &self.model.nodes[id];
        let c = node.layout(self.scope).controls[index];
        let Xy(y) = c.kind else {
            return Ok(());
        };
        let x = c.input;
        let [a, b] = self.view().world(self.mouse);
        let change = |i: usize, t: f32| {
            let p = &node.inputs()[i];
            let f = t.clamp(0., 1.);
            let v = node.control_value(i, (p.min * (1. - f) + p.max * f).clamp(p.min, p.max));
            (!self.wired(id, i) && node.values[i] != v).then_some((i, v))
        };
        let horizontal = change(x, (a - c.pos[0] - 12.) / (WIDTH - 24.));
        let vertical = change(y, (c.pos[1] + 148. - b) / 104.);
        match (horizontal, vertical) {
            (Some(a), Some(b)) => {
                bus.edit(Edit::Pair(id, a, b))?;
                self.model.nodes[id].values[x] = a.1;
                self.model.nodes[id].values[y] = b.1;
            }
            (Some((i, v)), _) | (_, Some((i, v))) => self.set_value(id, i, v, bus)?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn instrument_card(&self, s: &mut Screen, id: usize, c: &model::Control) {
        let v = self.view();
        let loc = |a: f32, b: f32| {
            let [x, y] = v.screen([c.pos[0] + a, c.pos[1] + b]);
            (x as i32, y as i32)
        };
        let (x, y) = loc(12., 44.);
        let xy = matches!(c.kind, Xy(_));
        let (right, bottom) = loc(WIDTH - 12., if xy { 148. } else { 116. });
        let (w, h) = (right - x, bottom - y);
        s.rect(x, y, w + 1, h + 1, BG);
        for i in 1..4 {
            s.rect(x + w * i / 4, y, 1, h, 0x263646);
            s.rect(x, y + h * i / 4, w, 1, 0x263646);
        }
        if let Xy(second) = c.kind {
            let n = &self.model.nodes[id];
            let axis = |i: usize| {
                let p = &n.inputs()[i];
                let t = (n.values[i] - p.min) / (p.max - p.min);
                let name = if self.wired(id, i) {
                    "CABLE".to_owned()
                } else {
                    format!("{:.6}", p.name)
                };
                (t, name)
            };
            let (a, na) = axis(c.input);
            let (b, nb) = axis(second);
            let px = x + (w as f32 * a).round() as i32;
            let py = bottom - (h as f32 * b).round() as i32;
            let (show_x, show_y) = (!self.wired(id, c.input), !self.wired(id, second));
            if show_x {
                s.rect(px, y, 1, h, GREEN);
            }
            if show_y {
                s.rect(x, py, w, 1, GOLD);
            }
            if show_x && show_y {
                s.dot(px, py, 5, GREEN);
                s.dot(px, py, 2, BG);
            }
            let label = loc(12., 161.).1 - 4;
            s.text(
                x,
                label,
                &format!("X {na}"),
                1,
                if show_x { GREEN } else { DIM },
            );
            s.text(
                x + w / 2,
                label,
                &format!("Y {nb}"),
                1,
                if show_y { GOLD } else { DIM },
            );
        } else {
            let slot = self.monitors.nodes.iter().position(|&n| n == Some(id));
            if slot.is_none() && !self.example {
                s.text(x + 8, y + h / 2 - 4, "PAUSED", 1, DIM);
                return;
            }
            let mut last = None;
            for i in 0..=w {
                let t = i as f32 / w as f32;
                let sample = if self.example {
                    (t * std::f32::consts::TAU * 2.).sin() * 0.72
                } else {
                    let data = &self.monitors.history;
                    let j = (data.len().saturating_sub(1) as f32 * t) as usize;
                    data.get(j).map_or(0., |frame| frame[slot.unwrap()])
                };
                let py = y + ((1. - sample.clamp(-1., 1.)) * 0.5 * h as f32) as i32;
                let prev = last.unwrap_or(py);
                s.rect(
                    x + i,
                    py.min(prev),
                    1,
                    (py - prev).abs() + 1,
                    if self.example { TEXT } else { GREEN },
                );
                last = Some(py);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::Keyboard;
    use model::{Control, Unit};

    fn click(d: &mut Designer, bus: &Bus, p: Point) {
        d.mouse = p;
        d.press(bus, 48000, &mut Keyboard::default()).unwrap();
    }

    // SPEC.md §5 – XY och oscilloskop i Panel
    #[test]
    fn xy_selects_distinct_ports_and_clamps_the_final_drag() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.switch();
        d.selected = Some(0);
        for p in [[40., 450.], [40., 198.], [40., 198.]] {
            click(&mut d, &bus, p);
        }
        assert!(d.picking());
        click(&mut d, &bus, [40., 235.]);
        assert!(!d.picking());
        let c = d.model.nodes[0].layout(None).controls[0];
        assert_eq!(c.kind, Xy(1));
        let [x, y] = c.pos;
        let p = d.view().screen([x + 12., y + 148.]);
        click(&mut d, &bus, p);
        assert_eq!(&d.model.nodes[0].values[..2], &[0., 0.]);
        d.mouse = d.view().screen([x + 250., y - 20.]);
        d.release_drag(&bus, 48000).unwrap();
        assert_eq!(&d.model.nodes[0].values[..2], &[16., 1.]);
        click(&mut d, &bus, [40., 450.]);
        assert!(d.model.nodes[0].layout(None).controls.is_empty());
    }

    // SPEC.md §5 – XY och oscilloskop i Panel
    #[test]
    fn a_cable_only_locks_its_own_axis() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.switch();
        d.model.wires.retain(|w| w.to != 2 || w.input == 0);
        d.add_control(2, 0, Xy(1));
        let [x, y] = d.model.nodes[2].layout(None).controls[0].pos;
        let p = d.view().screen([x + 12., y + 148.]);
        click(&mut d, &bus, p);
        assert_eq!(d.model.nodes[2].values, [0., -2.]);
    }

    // SPEC.md §5 – XY och oscilloskop i Panel
    #[test]
    fn linked_hidden_panels_remap_axes_and_reject_invalid_bindings() {
        let mut d = Designer::default();
        let code = d.model.add(Unit::Code, 0., 0.);
        d.model.set_code(code, "in a; in b; out v; v=a+b;").unwrap();
        let a = d.model.group(&[0, code], &[]).unwrap();
        let b = d.model.instance(a, 240., 0.).unwrap();
        let other = d.model.members(b).0[1];
        d.scope = Some(a);
        d.switch();
        d.model.nodes[code].layout_mut(Some(a)).panel_hidden = true;
        d.add_control(code, 0, Xy(1));
        d.add_control(code, 0, Scope);
        d.model.set_code(code, "in b; in a; out v; v=a+b;").unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("panel.json");
        d.model.save(&path).unwrap();
        let mut m = Model::load(&path).unwrap();
        let layout = m.nodes[other].layout(Some(b));
        assert!(layout.panel_hidden);
        assert_eq!(layout.controls[0].kind, Xy(0));
        assert_eq!(layout.controls[0].input, 1);
        assert_eq!(layout.controls[1].kind, Scope);
        assert!(m.set_code(code, "in b; out v; v=b;").is_err());
        assert!(
            m.set_code(code, "in b; in a; audioout l,r; l=a;r=b;")
                .is_err()
        );
        m.make_unique(a);
        for kind in [Xy(1), Xy(7), Scope] {
            let controls = &mut m.nodes[code].layout_mut(Some(a)).controls;
            controls.push(Control {
                input: if kind == Scope { 0 } else { 1 },
                kind,
                pos: [0., 0.],
            });
            assert!(m.save(&path).is_err());
            m.nodes[code].layout_mut(Some(a)).controls.pop();
        }
    }

    // SPEC.md §5 – XY och oscilloskop i Panel
    #[test]
    fn live_scope_follows_the_selected_output_without_changing_audio() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut pool = d.model.build(48000).unwrap();
        let mut reference = d.model.build(48000).unwrap();
        d.switch();
        d.selected = Some(0);
        click(&mut d, &bus, [120., 446.]);
        d.update_monitors(&bus);
        let on = Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        };
        bus.send(on);
        reference.event(on);
        let mut stereo = [0f32; 512];
        bus.render(&mut pool, &mut stereo, 2);
        d.update_monitors(&bus);
        for &pair in stereo.as_chunks::<2>().0 {
            assert_eq!(pair, reference.sample());
        }
        assert!(d.monitors.history.iter().any(|frame| frame[0].abs() > 0.9));
        assert!(stereo.iter().all(|v| v.abs() < 0.2));
        let mut s = Screen::new(vec![0.; 640]);
        d.draw(&mut s);
        click(&mut d, &bus, [120., 446.]);
        d.update_monitors(&bus);
        assert!(d.monitors.history.is_empty());
    }

    // SPEC.md §5 – XY och oscilloskop i Panel
    #[test]
    fn scope_subscription_rejects_stale_frames_and_promotes_waiting_node() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.switch();
        for _ in 0..2 {
            d.model.add(Unit::Oscillator, 0., 0.);
        }
        for id in [0, 1, 2, 4, 5] {
            d.panel_action(id, 120., 446.);
        }
        d.update_monitors(&bus);
        assert_eq!(d.monitors.nodes, [Some(0), Some(1), Some(2), Some(4)]);
        bus.monitors.push((d.monitors.generation, [0.25; 4]));
        d.panel_action(0, 120., 446.);
        d.update_monitors(&bus);
        assert_eq!(d.monitors.nodes, [Some(1), Some(2), Some(4), Some(5)]);
        assert!(d.monitors.history.is_empty());
        d.switch();
        d.update_monitors(&bus);
        assert_eq!(d.monitors.nodes, [None; 4]);
    }
}
