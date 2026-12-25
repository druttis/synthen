use super::*;
use model::ControlKind;

pub(super) const TYPE_X: f32 = WIDTH - 84.;

impl Designer {
    pub(super) fn press_control(
        &mut self,
        id: usize,
        index: usize,
        [dx, dy]: Point,
        bus: &Bus,
    ) -> Result<(), String> {
        self.selected = Some(id);
        self.drag = None;
        let node = &self.model.nodes[id];
        let c = node.layout(self.scope).controls[index];
        if !c.kind.single() {
            if dy < 36. {
                self.drag = Some(Drag::Control(id, index, [dx, dy]));
            } else if matches!(c.kind, ControlKind::Xy(_)) {
                self.drag = Some(Drag::Xy(id, index));
                self.set_xy(id, index, bus)?;
            }
            return Ok(());
        }
        if dy < 36. {
            if dx >= TYPE_X {
                self.model.nodes[id].layout_mut(self.scope).controls[index].kind = c.kind.next();
                self.model.sync_layout(id, self.scope);
            } else {
                self.drag = Some(Drag::Control(id, index, [dx, dy]));
            }
            return Ok(());
        }
        let i = c.input;
        if self.wired(id, i) {
            return Ok(());
        }
        let input = &node.inputs()[i];
        let value = node.values[i];
        match c.kind {
            ControlKind::Slider => {
                self.drag = Some(Drag::Slider(id, i, c.pos[0]));
                self.parameter(id, i, dx, bus)?;
            }
            ControlKind::Knob => {
                self.drag = Some(Drag::Knob(
                    id,
                    i,
                    self.canvas.physical_y(self.mouse[1]),
                    value,
                ))
            }
            ControlKind::Button => {
                let endpoint = if value >= input.min.midpoint(input.max) {
                    input.min
                } else {
                    input.max
                };
                self.set_value(id, i, endpoint, bus)?;
            }
            ControlKind::Select => {
                let step = (5. * dx / WIDTH).floor().clamp(0., 4.);
                self.parameter(id, i, 14. + step * (WIDTH - 28.) / 4., bus)?;
            }
            ControlKind::Display | ControlKind::Xy(_) | ControlKind::Scope => {}
        }
        Ok(())
    }

    pub(super) fn turn_knob(
        &mut self,
        id: usize,
        i: usize,
        start: f32,
        initial: f32,
        bus: &Bus,
    ) -> Result<(), String> {
        if self.wired(id, i) {
            return Ok(());
        }
        let p = &self.model.nodes[id].inputs()[i];
        let delta = ((start - self.canvas.physical_y(self.mouse[1])) / 120.).clamp(-1., 1.);
        let value = if delta >= 1. {
            p.max
        } else if delta <= -1. {
            p.min
        } else {
            (initial + delta * (p.max - p.min)).clamp(p.min, p.max)
        };
        self.set_value(id, i, value, bus)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keyboard::Keyboard, screen::Screen};

    fn click(d: &mut Designer, bus: &Bus, id: usize, x: f32, y: f32) {
        let [a, b] = d.model.nodes[id].layout(d.scope).controls[0].pos;
        d.mouse = d.view().screen([a + x, b + y]);
        d.press(bus, 48000, &mut Keyboard::default()).unwrap();
    }

    // SPEC.md §5 – Kontrolltyper på frontpanelen
    #[test]
    fn cycle_controls_and_edit_bipolar_pitch() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.switch();
        d.toggle_control(0, 0);
        let mut screen = Screen::new(vec![0.; 640]);
        let original = d.model.clone();
        let mut cycle = |d: &mut Designer, kind| {
            let value = d.model.nodes[0].values[0];
            click(d, &bus, 0, 145., 15.);
            let c = d.model.nodes[0].layout(None).controls[0];
            assert_eq!(c.kind, kind);
            assert_eq!(c.pos, original.nodes[0].layout(None).controls[0].pos);
            assert_eq!(d.model.nodes[0].values[0], value);
            assert!(!d.editing());
            d.draw(&mut screen);
        };
        cycle(&mut d, ControlKind::Knob);
        for zoom in [0.8, 1.8] {
            d.views[1].zoom = zoom;
            let [x, y] = d.model.nodes[0].layout(None).controls[0].pos;
            d.views[1].offset = [300. - x * zoom, 180. - y * zoom];
            click(&mut d, &bus, 0, 24., 56.);
            let Some(Drag::Knob(id, i, start, value)) = d.drag else {
                panic!()
            };
            for (travel, expected) in [(0., 0.), (30., 12.), (120., 24.), (-120., -24.), (0., 0.)] {
                d.mouse[1] = start - travel;
                d.turn_knob(id, i, start, value, &bus).unwrap();
                assert_eq!(d.model.nodes[0].values[0], expected);
            }
        }
        cycle(&mut d, ControlKind::Button);
        for expected in [-24., 24.] {
            click(&mut d, &bus, 0, 80., 52.);
            assert_eq!(d.model.nodes[0].values[0], expected);
        }
        cycle(&mut d, ControlKind::Select);
        for (i, expected) in [-24., -12., 0., 12., 24.].into_iter().enumerate() {
            click(&mut d, &bus, 0, (i as f32 + 0.5) * WIDTH / 5., 60.);
            assert_eq!(d.model.nodes[0].values[0], expected);
        }
        cycle(&mut d, ControlKind::Display);
        click(&mut d, &bus, 0, 25., 48.);
        assert_eq!(d.model.nodes[0].values[0], 24.);
        assert!(d.drag.is_none());
        cycle(&mut d, ControlKind::Slider);
    }

    // SPEC.md §5 – Kontrolltyper på frontpanelen, Delade instanser i Patch
    #[test]
    fn knob_uses_physical_pixels_in_a_half_size_window() {
        let mut d = Designer::default();
        d.viewport(1120, 690, [2., 2.], [0., 50.]);
        let bus = Bus::new();
        d.switch();
        d.toggle_control(0, 1);
        click(&mut d, &bus, 0, 145., 15.);
        click(&mut d, &bus, 0, 25., 56.);
        d.mouse[1] += 120.;
        d.release_drag(&bus, 48000).unwrap();
        assert_eq!(d.model.nodes[0].values[1], 0.5);
    }

    // SPEC.md §5 – Kontrolltyper på frontpanelen
    #[test]
    fn quick_knob_drag_uses_the_release_position() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.switch();
        d.toggle_control(0, 1);
        click(&mut d, &bus, 0, 145., 15.);
        click(&mut d, &bus, 0, 25., 56.);
        d.mouse[1] += 120.;
        d.release_drag(&bus, 48000).unwrap();
        assert_eq!(d.model.nodes[0].values[1], 0.);
        assert!(d.drag.is_none());
    }

    // SPEC.md §5 – Kontrolltyper på frontpanelen, Delade instanser i Patch
    #[test]
    fn types_are_shared_and_wired_inputs_stay_locked() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let a = d.model.group(&[0, 2], &[]).unwrap();
        let b = d.model.instance(a, 200., 0.).unwrap();
        let other = d.model.members(b).0[1];
        d.scope = Some(a);
        d.switch();
        d.toggle_control(2, 0);
        for _ in 0..5 {
            click(&mut d, &bus, 2, 145., 15.);
            assert_eq!(
                d.model.nodes[2].layout(Some(a)),
                d.model.nodes[other].layout(Some(b))
            );
            let before = d.model.clone();
            click(&mut d, &bus, 2, 15., 60.);
            assert!(d.drag.is_none());
            assert_eq!(d.model, before);
        }
    }
}
