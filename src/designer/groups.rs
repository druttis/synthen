use super::*;
use model::Group;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Selection {
    pub nodes: BTreeSet<usize>,
    pub groups: BTreeSet<usize>,
}

pub(super) fn port(g: &Group, i: usize, out: bool) -> Point {
    [
        g.x + if out { WIDTH } else { 0. },
        g.y + 52. + ROW * (i + if out { g.inputs.len() } else { 0 }) as f32,
    ]
}

pub(super) fn height(g: &Group) -> f32 {
    60. + ROW * (g.inputs.len() + g.outputs.len()) as f32
}

impl Designer {
    pub(super) fn drag_group(&mut self, id: usize, start: Point, origin: Point, p: Point) {
        let g = &self.model.groups[id];
        let [dx, dy] = snap([p[0] - start[0], p[1] - start[1]]);
        let (x, y) = (origin[0] + dx - g.x, origin[1] + dy - g.y);
        if x != 0. || y != 0. {
            self.model.shift_group(id, x, y);
        }
    }

    pub(super) fn home_view(&self) -> View {
        if self.panel || self.scope.is_none() {
            return View::default();
        }
        let nodes = self
            .model
            .nodes
            .iter()
            .filter(|n| n.group == self.scope)
            .map(|n| [n.x, n.y]);
        let groups = self
            .model
            .groups
            .iter()
            .filter(|g| g.parent == self.scope)
            .map(|g| [g.x, g.y]);
        let Some([x, y]) = nodes
            .chain(groups)
            .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])
        else {
            return View::default();
        };
        View {
            offset: [LEFT + 40. - x, TOP + 40. - y],
            zoom: 1.,
        }
    }

    pub fn inside_group(&self) -> bool {
        self.scope.is_some()
    }

    pub(super) fn single_group(&self) -> Option<usize> {
        if self.panel || self.marked.groups.len() != 1 || !self.marked.nodes.is_empty() {
            return None;
        }
        self.marked.groups.first().copied()
    }

    fn clear_selection(&mut self) {
        self.selected = None;
        self.marked = Selection::default();
        self.drag = None;
        self.message.clear();
    }

    pub(super) fn regroup(&mut self, split: bool) -> Result<(), String> {
        if split {
            if self.marked.groups.len() != 1 || !self.marked.nodes.is_empty() {
                return Err("Select one group to ungroup".into());
            }
            let id = *self.marked.groups.first().unwrap();
            let (parent, removed) = self.model.dissolve(id)?;
            self.scope = parent;
            self.library.remap_projects(&removed);
            self.clear_selection();
        } else {
            let nodes = Vec::from_iter(self.marked.nodes.iter().copied());
            let groups = Vec::from_iter(self.marked.groups.iter().copied());
            let id = self.model.group_in(self.scope, &nodes, &groups)?;
            self.clear_selection();
            self.marked.groups.insert(id);
        }
        Ok(())
    }

    pub(super) fn leave_group(&mut self) {
        if let Some(id) = self.scope {
            self.scope = self.model.groups[id].parent;
            self.views = self.parents.pop().unwrap_or_default();
            self.panel = false;
            self.clear_selection();
            self.marked.groups.insert(id);
        }
    }

    pub(super) fn group_at(&self, p: Point) -> Option<usize> {
        self.model.groups.iter().rposition(|g| {
            g.parent == self.scope
                && ((g.x..g.x + WIDTH).contains(&p[0]) && (g.y..g.y + height(g)).contains(&p[1])
                    || (0..g.inputs.len()).any(|i| near(p, port(g, i, false)))
                    || (0..g.outputs.len()).any(|i| near(p, port(g, i, true))))
        })
    }

    pub(super) fn press_group(&mut self, p: Point, shift: bool) -> bool {
        let hit = self.group_at(p);
        if shift {
            if let Some(n) = self.selected.take() {
                self.marked.nodes.insert(n);
            }
            let (set, id) = if let Some(id) = hit {
                (&mut self.marked.groups, id)
            } else if let Some(id) = self.model.nodes.iter().rposition(|n| {
                n.group == self.scope
                    && (n.x..n.x + WIDTH).contains(&p[0])
                    && (n.y..n.y + 60. + ROW * n.values.len() as f32).contains(&p[1])
            }) {
                (&mut self.marked.nodes, id)
            } else {
                return true;
            };
            if !set.insert(id) {
                set.remove(&id);
            }
            return true;
        }
        self.clear_selection();
        let Some(id) = hit else {
            return false;
        };
        let g = &self.model.groups[id];
        let delta = [p[0] - g.x, p[1] - g.y];
        if delta[0] >= 126. && delta[1] < 34. {
            self.parents.push(self.views);
            self.views[1] = View::default();
            self.scope = Some(id);
            self.views[0] = self.home_view();
        } else {
            self.marked.groups.insert(id);
            if let Some(i) = (0..g.outputs.len()).find(|&i| near(p, port(g, i, true))) {
                self.drag = Some(Drag::Cable(g.outputs[i]));
            } else {
                self.drag = Some(Drag::Group(id, p, [g.x, g.y]));
            }
        }
        true
    }

    pub(super) fn source(&self, id: usize) -> Option<Point> {
        if self.visible(id) {
            return Some(self.output(id));
        }
        let g = &self.model.groups[self.model.ancestor(id, self.scope)?];
        Some(port(g, g.outputs.iter().position(|&n| n == id)?, true))
    }

    pub(super) fn route(&self, w: &model::Wire) -> Option<(Point, Point)> {
        let to = if self.visible(w.to) {
            self.input(w.to, w.input)
        } else {
            let id = self.model.ancestor(w.to, self.scope)?;
            if self.model.ancestor(w.from, self.scope) == Some(id) {
                return None;
            }
            let g = &self.model.groups[id];
            port(
                g,
                g.inputs.iter().position(|&a| a == (w.to, w.input))?,
                false,
            )
        };
        Some((self.source(w.from)?, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        keyboard::{Input, Keyboard},
        screen::Screen,
    };

    // SPEC.md §5 – Delade instanser i Patch
    #[test]
    fn toolbar_links_layout_then_detaches_without_resetting_audio() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        let mut pool = d.model.build(48000).unwrap();
        let id = d.model.group(&[0, 2], &[]).unwrap();
        d.marked.groups.insert(id);
        d.mouse = [590., 30.];
        d.press(&bus, 48000, &mut keys).unwrap();
        let peer = d.single_group().unwrap();
        assert_ne!(peer, id);
        let osc = d.model.members(peer).0[0];
        let g = &d.model.groups[peer];
        assert!(d.press_group([g.x + 155., g.y + 16.], false));
        d.switch();
        d.selected = Some(osc);
        d.mouse = [45., 235.];
        d.press(&bus, 48000, &mut keys).unwrap();
        assert_eq!(d.model.nodes[0].layout(Some(id)).controls.len(), 1);
        d.parameter(osc, 1, WIDTH / 2., &bus).unwrap();
        assert_ne!(d.model.nodes[0].values[1], d.model.nodes[osc].values[1]);
        d.leave_group();
        d.draw(&mut Screen::new(vec![0.; 640]));
        let mut reference = d.model.build(48000).unwrap();
        let on = Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        };
        bus.send(on);
        reference.event(on);
        let mut frames = [0f32; 256];
        bus.render(&mut pool, &mut frames, 2);
        for _ in 0..128 {
            reference.sample();
        }
        d.mouse = [710., 30.];
        d.press(&bus, 48000, &mut keys).unwrap();
        assert!(d.model.groups[peer].definition.is_none());
        bus.render(&mut pool, &mut frames, 2);
        for &pair in frames.as_chunks::<2>().0 {
            assert_eq!(pair, reference.sample());
        }
    }

    // SPEC.md §5 – Återanvändbara frontpaneler
    #[test]
    fn nested_panel_uses_local_layout_and_shared_parameters() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        let inner = d.model.group(&[1, 2], &[]).unwrap();
        let outer = d.model.group(&[3], &[inner]).unwrap();
        d.model.nodes[1].layout_mut(None).panel = Some([672., 32.]);
        d.model.nodes[0]
            .layout_mut(None)
            .controls
            .push(model::Control {
                kind: Default::default(),
                input: 1,
                pos: [32., 40.],
            });
        d.views[1].zoom = 1.5;
        let g = &d.model.groups[outer];
        assert!(d.press_group([g.x + 150., g.y + 16.], false));
        d.switch();
        assert_eq!(d.scope, Some(outer));
        assert_eq!(d.view().zoom, 1.);
        assert!(!d.visible(0));
        assert_eq!(d.pos(1), [32., 40.]);
        d.mouse = d.view().screen([42., 52.]);
        d.press(&bus, 48000, &mut keys).unwrap();
        assert_eq!(d.selected, Some(1));
        d.mouse = [700., 32.];
        d.press(&bus, 48000, &mut keys).unwrap();
        assert!(!d.visible(1));
        for (x, id) in [(116., 3), (158., 1)] {
            d.mouse = [x, 88.];
            d.press(&bus, 48000, &mut keys).unwrap();
            assert_eq!(d.selected, Some(id));
        }
        d.mouse = [48., 196.];
        d.press(&bus, 48000, &mut keys).unwrap();
        let [x, y] = d.model.nodes[1].layout(Some(outer)).controls[0].pos;
        let previous = d.model.nodes[1].values[0];
        d.mouse = d.view().screen([x + 100., y + 52.]);
        d.press(&bus, 48000, &mut keys).unwrap();
        let changed = d.model.nodes[1].values[0];
        assert_ne!(previous, changed);
        d.draw(&mut Screen::new(vec![0.; 640]));
        d.leave_group();
        assert!(!d.panel);
        d.switch();
        assert_eq!(d.view().zoom, 1.5);
        assert!(d.visible(1));
        assert_eq!(d.pos(1), [672., 32.]);
        assert!(d.model.nodes[1].layout(None).controls.is_empty());
        assert_eq!(d.model.nodes[1].values[0], changed);
    }

    // SPEC.md §5 – Gruppering i Patch
    #[test]
    fn selecting_off_grid_group_preserves_member_positions() {
        let mut d = Designer::default();
        let original = d.model.clone();
        let id = d.model.group(&[2, 3], &[]).unwrap();
        let p = [d.model.groups[id].x + 10., d.model.groups[id].y + 10.];
        assert!(d.press_group(p, false));
        let Some(Drag::Group(_, start, origin)) = d.drag else {
            panic!()
        };
        d.drag_group(id, start, origin, p);
        assert_eq!(d.pos(2), [original.nodes[2].x, original.nodes[2].y]);
        let halfway = [p[0] + 4., p[1] - 4.];
        d.drag_group(id, start, origin, halfway);
        let moved = d.model.clone();
        d.drag_group(id, start, origin, halfway);
        assert_eq!(d.model, moved);
        d.drag_group(id, start, origin, p);
        d.regroup(true).unwrap();
        assert_eq!(d.model, original);
    }

    // SPEC.md §5 – Gruppering i Patch
    #[test]
    fn group_routes_and_navigation_preserve_held_audio() {
        let mut d = Designer::default();
        let original = d.model.clone();
        let mut pool = d.model.build(48000).unwrap();
        let mut reference = original.build(48000).unwrap();
        let bus = Bus::new();
        let on = Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        };
        bus.send(on);
        reference.event(on);
        let mut check = || {
            let mut frames = [0f32; 256];
            bus.render(&mut pool, &mut frames, 2);
            assert!(frames.iter().any(|&v| v != 0.));
            for &pair in frames.as_chunks::<2>().0 {
                assert_eq!(pair, reference.sample());
            }
        };
        check();
        let mut keys = Keyboard::default();
        keys.inject(&[Input::Key(Key::LeftShift, true)]);
        for id in [0, 2] {
            let [x, y] = d.pos(id);
            d.mouse = d.view().screen([x + 20., y + 15.]);
            d.press(&bus, 48000, &mut keys).unwrap();
        }
        keys.inject(&[Input::Key(Key::LeftShift, false)]);
        d.regroup(false).unwrap();
        check();
        let mut screen = Screen::new(vec![0.; 640]);
        d.draw(&mut screen);
        let g = &d.model.groups[0];
        let input = port(g, 0, false);
        assert_eq!(d.hit_input(input), Some((2, 1)));
        assert_eq!(d.route(&original.wires[1]), Some((d.output(1), input)));
        assert_eq!(d.route(&original.wires[0]), None);
        d.mouse = d.view().screen(port(g, 0, true));
        d.press(&bus, 48000, &mut keys).unwrap();
        assert!(matches!(d.drag, Some(Drag::Cable(2))));
        let g = &d.model.groups[0];
        let start = [g.x + 12., g.y + 20.];
        d.drag_group(0, start, [g.x, g.y], [start[0] + 32., start[1] + 24.]);
        let g = &d.model.groups[0];
        d.mouse = d.view().screen([g.x + 155., g.y + 16.]);
        d.press(&bus, 48000, &mut keys).unwrap();
        assert!(d.inside_group());
        d.draw(&mut screen);
        assert!(d.route(&original.wires[0]).is_some());
        assert!(d.route(&original.wires[1]).is_none());
        check();
        d.leave_group();
        d.regroup(true).unwrap();
        assert_eq!(d.model.wires, original.wires);
        assert_eq!(
            d.pos(0),
            [original.nodes[0].x + 32., original.nodes[0].y + 24.]
        );
        check();
    }
}
