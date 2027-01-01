//! Patch-local window placement and pointer capture. The last window is frontmost.
use super::*;

impl Layout {
    fn place(&mut self, position: Point, width: i32, bottom: i32) {
        self.x = (position[0] as i32).clamp(2, (width - self.width - 6).max(2));
        self.y = (position[1] as i32).clamp(
            TOP as i32 + 2,
            (bottom - self.height - 2).max(TOP as i32 + 2),
        );
    }

    fn contains(&self, [x, y]: Point) -> bool {
        (self.x - 1..=self.x + self.width).contains(&(x as i32))
            && (self.y - 1..=self.y + self.height).contains(&(y as i32))
    }
}

impl Dialog {
    pub(super) fn bounds(&self, width: i32, bottom: i32, node: &model::Node) -> Layout {
        let mut layout = Layout::new(width, bottom, node);
        if self.minimized {
            layout.height = 52;
        }
        layout.place(self.position, width, bottom);
        layout
    }

    pub(super) fn layout(&self, designer: &Designer) -> Layout {
        self.bounds(
            designer.canvas.width as i32,
            designer.canvas.bottom as i32,
            &designer.model.nodes[self.id],
        )
    }

    pub(super) fn title_input(
        &mut self,
        layout: &Layout,
        mouse: Point,
        clicked: bool,
        held: bool,
    ) -> bool {
        if !held || clicked {
            self.moving = None;
        }
        if clicked {
            let previous = self.title_click.take();
            if layout.contains(mouse)
                && mouse[1] < (layout.y + 52) as f32
                && !layout.buttons().any(|(_, rect, _)| rect.contains(mouse))
            {
                let now = Instant::now();
                if previous.is_some_and(|(point, time)| {
                    !moved(point, mouse) && now.duration_since(time) < Duration::from_millis(400)
                }) {
                    self.minimized = !self.minimized;
                    self.edit = None;
                    self.error.clear();
                    return true;
                }
                self.title_click = Some((mouse, now));
                self.moving = Some((mouse, [layout.x as f32, layout.y as f32]));
            }
        } else if let Some((start, origin)) = self.moving
            && (self.title_click.is_none() || moved(start, mouse))
        {
            self.edit = None;
            self.title_click = None;
            self.position = [
                origin[0] + mouse[0] - start[0],
                origin[1] + mouse[1] - start[1],
            ];
            return true;
        }
        false
    }
}

impl Designer {
    pub(in crate::designer) fn blur_dialogs(&mut self) {
        for d in &mut self.dialogs {
            d.cancel_drag();
            if d.edit.take().is_some() {
                d.error.clear();
            }
        }
    }

    pub(in crate::designer) fn dragging_control(&self) -> bool {
        self.dialogs.last().is_some_and(|d| d.drag.is_some())
    }

    pub(in crate::designer) fn dialog_at(&self, mouse: Point) -> Option<usize> {
        self.dialogs
            .iter()
            .rposition(|d| d.layout(self).contains(mouse))
    }

    pub(super) fn place_dialog(&self, id: usize) -> Point {
        let width = self.canvas.width as i32;
        let bottom = self.canvas.bottom as i32;
        let mut l = Layout::new(width, bottom, &self.model.nodes[id]);
        let mut best = [l.x as f32, l.y as f32];
        let mut least = i64::MAX;
        // Prefer the upper right, then empty space alongside or below an
        // existing window. On a crowded canvas keep title bars reachable.
        let others: Vec<_> = self.dialogs.iter().map(|d| d.layout(self)).collect();
        let mut xs = vec![l.x, 10];
        let mut ys = vec![l.y, bottom - l.height - 8];
        for other in &others {
            xs.extend([
                other.x - l.width - 10,
                other.x + other.width + 10,
                other.x - 26,
            ]);
            ys.extend([
                other.y + other.height + 10,
                other.y - l.height - 10,
                other.y + 34,
            ]);
        }
        for y in ys {
            for &x in &xs {
                l.place([x as f32, y as f32], width, bottom);
                let cost = others
                    .iter()
                    .map(|o| {
                        let w = ((l.x + l.width).min(o.x + o.width) - l.x.max(o.x)).max(0);
                        let h = ((l.y + l.height).min(o.y + o.height) - l.y.max(o.y)).max(0);
                        i64::from(w * h)
                            + if w > 0 && (l.y - o.y).abs() < 24 {
                                250_000
                            } else {
                                0
                            }
                    })
                    .sum();
                if cost < least {
                    best = [l.x as f32, l.y as f32];
                    if cost == 0 {
                        return best;
                    }
                    least = cost;
                }
            }
        }
        best
    }

    pub(in crate::designer) fn draw_dialogs(&self, screen: &mut Screen) {
        if !self.node_dialog_open() {
            return;
        }
        let hit = self.dialog_at(self.mouse);
        let signals = std::cell::OnceCell::new();
        for (i, d) in self.dialogs.iter().enumerate() {
            let mouse = if Some(i) == hit {
                self.mouse
            } else {
                [-1., -1.]
            };
            let node = &self.model.nodes[d.id];
            let signal = (node.unit == model::Unit::TrackInput).then(|| match node.signal {
                None => "Disconnected",
                Some(slot) => signals
                    .get_or_init(|| self.tracker.signals(&self.model))
                    .iter()
                    .find(|(id, _)| *id == slot)
                    .map_or("Missing source", |(_, name)| name.as_str()),
            });
            d.draw(screen, node, mouse, signal);
        }
    }

    pub(in crate::designer) fn route_dialogs(
        &mut self,
        keys: &Keyboard,
        clicked: bool,
        held: bool,
        context: bool,
        bus: &Bus,
        rate: u32,
    ) -> bool {
        if !self.node_dialog_open() || self.drag.is_some() {
            return false;
        }
        let hit = self.dialog_at(self.mouse);
        let captured = self
            .dialogs
            .last()
            .is_some_and(|d| d.drag.is_some() || d.moving.is_some());
        if clicked || (context && !captured) {
            let Some(index) = hit else {
                self.blur_dialogs();
                return false;
            };
            self.last_node_click = None;
            self.library.blur();
            if index + 1 != self.dialogs.len() {
                self.blur_dialogs();
                let d = self.dialogs.remove(index);
                self.dialogs.push(d);
            }
            self.selected = self.dialogs.last().map(|d| d.id);
        }
        if self.library.open {
            return false;
        }
        if clicked || captured || self.editing_node_name() || keys.pressed(Key::Escape) {
            self.dialog_input(keys, clicked, held, bus, rate);
            return true;
        }
        // Hover blocks wheel/context actions, not graph keyboard commands.
        hit.is_some() && (context || (!keys.pressed(Key::Delete) && !keys.pressed(Key::Space)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::Input;

    fn click(d: &mut Designer, bus: &Bus, point: Point) {
        d.mouse = point;
        let k = Keyboard::default();
        assert!(d.route_dialogs(&k, true, true, false, bus, 48000));
        d.route_dialogs(&k, false, false, false, bus, 48000);
    }

    // SPEC.md §76.1 – Öppning, ordning och placering
    #[test]
    fn raise_restore_and_clamp_after_move_and_resize() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.viewport(1600, 1000, [1.; 2], [0.; 2]);
        let original = d.model.clone();
        d.open_node_dialog(0);
        d.open_node_dialog(1);
        assert_ne!(d.dialogs[0].position, d.dialogs[1].position);
        d.dialogs[0].position = [400., 100.];
        d.dialogs[1].position = [450., 100.];
        click(&mut d, &bus, [490., 145.]);
        assert_eq!(d.selected, Some(1));
        click(&mut d, &bus, [420., 145.]);
        assert_eq!(d.selected, Some(0));
        click(&mut d, &bus, [420., 145.]);
        assert!(d.dialogs[1].minimized);
        assert_eq!(d.dialog_at([420., 180.]), None);
        d.open_node_dialog(0);
        assert_eq!(d.dialogs.len(), 2);
        assert!(!d.dialogs[1].minimized);
        let k = Keyboard::default();
        d.mouse = [420., 145.];
        assert!(d.route_dialogs(&k, true, true, false, &bus, 48000));
        d.mouse = [1050., 400.];
        assert!(d.route_dialogs(&k, false, true, false, &bus, 48000));
        d.route_dialogs(&k, false, false, false, &bus, 48000);
        assert_eq!(d.dialogs[1].position, [1030., 355.]);
        d.viewport(W, H, [1.; 2], [0.; 2]);
        let l = d.dialogs[1].layout(&d);
        assert!(
            l.x + l.width <= W as i32
                && l.y >= TOP as i32
                && l.y + l.height <= d.canvas.bottom as i32
        );
        assert_eq!(d.model, original);
    }

    // SPEC.md §76.2 – Inmatning
    #[test]
    fn overlapping_controls_keep_capture_and_escape_closes_in_order() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.open_node_dialog(1);
        d.open_node_dialog(0);
        for w in &mut d.dialogs {
            w.position = [400., 100.];
        }
        let before = d.model.clone();
        let slot = d.test_dialog_slot(0, 1);
        let k = Keyboard::default();
        d.mouse = [(slot.x + 40) as f32, (slot.y + 35) as f32];
        assert!(d.route_dialogs(&k, true, true, false, &bus, 48000));
        assert!(d.dragging_control());
        d.mouse = [350., 470.];
        assert!(d.route_dialogs(&k, false, true, true, &bus, 48000));
        assert_ne!(before.nodes[0].values, d.model.nodes[0].values);
        assert_eq!(before.nodes[1].values, d.model.nodes[1].values);
        d.cancel_drag();
        assert!(!d.dragging_control());
        assert!(!d.route_dialogs(&k, true, true, false, &bus, 48000));
        assert_eq!(d.dialogs.len(), 2);
        k.inject(&[Input::Key(Key::Escape, true)]);
        assert!(d.route_dialogs(&k, false, false, false, &bus, 48000));
        assert_eq!(d.dialogs.len(), 1);
        assert_eq!(d.dialogs[0].id, 1);
        d.open_node_dialog(0);
        k.inject(&[
            Input::Key(Key::LeftShift, true),
            Input::Key(Key::Escape, true),
        ]);
        assert!(d.route_dialogs(&k, false, false, false, &bus, 48000));
        assert!(d.dialogs.is_empty());
    }

    // SPEC.md §76.2 – Inmatning
    #[test]
    fn invalid_name_reveals_error_even_when_minimized() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.open_node_dialog(0);
        d.dialogs[0].minimized = true;
        let field = d.dialogs[0].layout(&d).name_field();
        d.mouse = [(field.x + 12) as f32, (field.y + 12) as f32];
        let k = Keyboard::default();
        k.inject(&[
            Input::Key(Key::Backspace, true),
            Input::Key(Key::Enter, true),
        ]);
        assert!(d.route_dialogs(&k, true, true, false, &bus, 48000));
        assert!(d.route_dialogs(&Keyboard::default(), false, true, false, &bus, 48000));
        assert!(d.editing_node_name());
        assert!(!d.dialogs[0].minimized);
        assert!(!d.dialogs[0].error.is_empty());
    }

    // SPEC.md §76.3 – Livslängd och verifiering
    #[test]
    fn deleting_a_node_remaps_the_remaining_window() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.open_node_dialog(1);
        let name = d.dialogs[0].name.clone();
        d.open_node_dialog(0);
        d.delete(&bus, 48000).unwrap();
        assert_eq!(d.dialogs.len(), 1);
        assert_eq!(d.dialogs[0].id, 0);
        assert_eq!(d.dialogs[0].name, name);
    }
}
