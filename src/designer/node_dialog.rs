use super::*;
use crate::{keyboard::Keyboard, screen::*};
use std::time::{Duration, Instant};

pub(super) struct Dialog {
    pub(super) id: usize,
    pub(super) slider: Option<usize>,
    error: String,
}

struct Layout {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    rows: usize,
    step: i32,
    columns: i32,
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
    fn fraction(self, x: f32) -> f32 {
        ((x - (self.x + 12) as f32) / (self.w - 24) as f32).clamp(0., 1.)
    }
}

#[derive(Clone, Copy)]
enum Action {
    Dsp,
    Rename,
    Close,
}

impl Layout {
    fn new(width: i32, bottom: i32, node: &model::Node) -> Self {
        let count = node.inputs().iter().filter(|p| !p.signal_only()).count();
        let columns = if count > 8 { 2 } else { 1 };
        let rows = count.div_ceil(columns).max(1);
        let step = ((bottom - 136) / rows as i32).clamp(42, 56);
        let height = 106 + rows as i32 * step;
        let w = if columns == 2 { 856 } else { 624 };
        Self {
            x: (width - w) / 2,
            y: (bottom - height) / 2,
            width: w,
            height,
            rows,
            step,
            columns: columns as i32,
        }
    }

    fn buttons(&self) -> impl Iterator<Item = (Action, Slot, &'static str)> {
        let right = self.x + self.width - 18;
        [
            (Action::Dsp, right - 280, 100, "EDIT DSP"),
            (Action::Rename, right - 172, 88, "RENAME"),
            (Action::Close, right - 76, 76, "ESC  X"),
        ]
        .into_iter()
        .map(move |(action, x, w, label)| {
            (
                action,
                Slot {
                    x,
                    y: self.y + 16,
                    w,
                    h: 32,
                },
                label,
            )
        })
    }

    fn controls<'a>(&'a self, node: &'a model::Node) -> impl Iterator<Item = (usize, Slot)> + 'a {
        // Keep the original input index even when a signal port precedes a modin.
        let stride = (self.width - 24) / self.columns;
        node.inputs()
            .iter()
            .enumerate()
            .filter(|(_, port)| !port.signal_only())
            .enumerate()
            .map(move |(pos, (i, _))| {
                (
                    i,
                    Slot {
                        x: self.x + 18 + (pos / self.rows) as i32 * stride,
                        y: self.y + 66 + (pos % self.rows) as i32 * self.step,
                        w: stride - 12,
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
        self.node_dialog.is_some()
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
            self.node_dialog = Some(Dialog::new(id));
        } else {
            self.last_node_click = Some((id, start, now));
        }
    }

    pub(super) fn dialog_input(&mut self, keys: &Keyboard, clicked: bool, held: bool, bus: &Bus) {
        let mut d = self.node_dialog.take().unwrap();
        if keys.pressed(Key::Escape) {
            return;
        }
        let id = d.id;
        let n = &self.model.nodes[id];
        let layout = Layout::new(self.canvas.width as i32, self.canvas.bottom as i32, n);
        if clicked
            && let Some((action, _, _)) = layout
                .buttons()
                .find(|(_, slot, _)| slot.contains(self.mouse))
        {
            match action {
                Action::Dsp => self.draft = Some(editor::Editor::new(Some(id), n.source())),
                Action::Rename => self.begin_rename(id),
                Action::Close => {}
            }
            return;
        }
        if !held {
            d.slider = None;
        }
        let hit = layout.controls(n).find(|&(i, slot)| {
            if clicked {
                slot.contains(self.mouse)
            } else {
                d.slider == Some(i)
            }
        });
        if let Some((i, slot)) = hit {
            let value = if let Some(count) = n.selector_len(i) {
                let step = if self.mouse[0] < (slot.x + 30) as f32 {
                    -1.
                } else {
                    1.
                };
                let mut next = (n.values[i].round() + step).rem_euclid(count as f32);
                if i == model::Node::OSC_MODE && n.global_osc() && next == 0. {
                    next = if step > 0. { 1. } else { count as f32 - 1. };
                }
                next
            } else {
                d.slider = Some(i);
                n.inputs()[i].slider_value(slot.fraction(self.mouse[0]))
            };
            d.error = self.set_value(id, i, value, bus).err().unwrap_or_default();
        }
        self.node_dialog = Some(d);
    }
}

impl Dialog {
    fn new(id: usize) -> Self {
        Self {
            id,
            slider: None,
            error: String::new(),
        }
    }

    pub(super) fn draw(&self, s: &mut Screen, n: &model::Node, mouse: Point) {
        let bottom = s.height as i32 - 208;
        let l = Layout::new(s.width as i32, bottom, n);
        for p in &mut s.pixels[..s.width * (bottom + 28) as usize] {
            *p = (*p >> 1) & 0x7f7f7f;
        }
        let (x, y, w, h) = (l.x, l.y, l.width, l.height);
        let accent = draw::color(n.unit);
        s.rect(x + 5, y + 6, w, h, 0x080e15);
        s.rect(x - 1, y - 1, w + 2, h + 2, 0x405266);
        s.rect(x, y, w, h, 0x141d2a);
        s.rect(x, y, w, 3, accent);
        let title = n.type_title();
        let scale = if title.chars().count() * 16 <= (w - 332) as usize {
            2
        } else {
            1
        };
        let limit = ((w - 332) / (8 * scale)) as usize;
        s.text(x + 20, y + 14, &format!("{title:.limit$}"), scale, TEXT);
        s.text(
            x + 20,
            y + 39,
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
            draw::button(
                s,
                slot.x,
                slot.y,
                slot.w,
                text,
                matches!(action, Action::Dsp),
            );
        }
        if l.controls(n).next().is_none() {
            s.rect(x + 18, y + 66, w - 36, l.step - 4, PANEL);
            s.text(
                x + 32,
                y + 62 + l.step / 2,
                "No editable parameters",
                1,
                DIM,
            );
        }
        for (i, slot) in l.controls(n) {
            let Slot { x, y, w, h } = slot;
            let p = &n.inputs()[i];
            let hot = slot.contains(mouse) || self.slider == Some(i);
            s.rect(x, y, w, h, if hot { 0x26374a } else { PANEL });
            let middle = y + h / 2;
            let choice = n.selector_len(i).is_some();
            let margin = if choice { 36 } else { 12 };
            let line = if choice { middle - 4 } else { middle - 11 };
            let chars = ((w - 2 * margin) / 8) as usize;
            let value_chars = (chars / 2).max(12);
            let value = format!("{:.value_chars$}", n.value_label(i, value_chars));
            let value_w = value.chars().count();
            let name = format!("{:.*}", chars - value_w - 1, p.label());
            s.text(x + margin, line, &name, 1, TEXT);
            s.text(x + w - margin - value_w as i32 * 8, line, &value, 1, accent);
            if choice {
                s.text(x + 12, line, "<", 1, DIM);
                s.text(x + w - 20, line, ">", 1, DIM);
            } else {
                let range = w - 24;
                let fill = (range as f32 * p.fraction(n.values[i]).clamp(0., 1.)).round() as i32;
                let base = x + 12;
                s.rect(base, middle + 6, range, 4, 0x394b60);
                let center = if p.min < 0. && p.max > 0. {
                    let center = (range as f32 * p.fraction(0.)).round() as i32;
                    s.rect(base + center, middle + 4, 1, 8, DIM);
                    center
                } else {
                    0
                };
                s.rect(
                    base + center.min(fill),
                    middle + 6,
                    (fill - center).abs(),
                    4,
                    accent,
                );
                s.rect(base + fill - 2, middle + 3, 4, 10, TEXT);
            }
        }
        if !self.error.is_empty() {
            let max_chars = ((w - 40) / 8) as usize;
            s.text(
                x + 20,
                y + h - 30,
                &format!("{:.*}", max_chars, self.error),
                1,
                GOLD,
            );
            s.text(
                x + 20,
                y + h - 16,
                &self
                    .error
                    .chars()
                    .skip(max_chars)
                    .take(max_chars)
                    .collect::<String>(),
                1,
                GOLD,
            );
        } else {
            s.text(
                x + 20,
                y + h - 24,
                "Live changes   /   Drag sliders or click choices   /   Esc closes",
                1,
                DIM,
            );
        }
    }
}

#[cfg(test)]
impl Designer {
    fn test_dialog_slot(&self, id: usize, i: usize) -> Slot {
        let n = &self.model.nodes[id];
        Layout::new(self.canvas.width as i32, self.canvas.bottom as i32, n)
            .controls(n)
            .find(|&(index, _)| index == i)
            .unwrap()
            .1
    }
    pub(super) fn click_control(&mut self, id: usize, i: usize, at: f32, bus: &Bus) {
        self.node_dialog = Some(Dialog::new(id));
        let slot = self.test_dialog_slot(id, i);
        self.mouse = [
            (slot.x + 12) as f32 + at * (slot.w - 24) as f32,
            (slot.y + slot.h / 2) as f32,
        ];
        self.dialog_input(&Keyboard::default(), true, true, bus);
        assert!(self.node_dialog.as_ref().unwrap().error.is_empty());
        self.dialog_input(&Keyboard::default(), false, false, bus);
        self.node_dialog = None;
    }
    pub(super) fn double_click_dsp(&mut self, id: usize, bus: &Bus) {
        let mut keys = Keyboard::default();
        for _ in 0..2 {
            self.press(bus, 48000, &mut keys).unwrap();
            self.release_drag(bus, 48000).unwrap();
        }
        assert_eq!(self.node_dialog.as_ref().unwrap().id, id);
        let n = &self.model.nodes[id];
        let l = Layout::new(self.canvas.width as i32, self.canvas.bottom as i32, n);
        self.mouse = [(l.x + l.width - 240) as f32, (l.y + 30) as f32];
        self.dialog_input(&keys, true, true, bus);
    }
}

// SPEC.md §27 – Kompakta noder och noddialog
#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::Input;
    use model::Unit;

    fn click(d: &mut Designer, pos: Point, bus: &Bus) {
        d.mouse = d.view().screen(pos);
        d.press(bus, 48000, &mut Keyboard::default()).unwrap();
        d.release_drag(bus, 48000).unwrap();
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
        d.dialog_input(&keys, true, true, &bus);
        assert!(d.node_dialog_open());
        keys.inject(&[Input::Key(Key::Escape, true)]);
        d.dialog_input(&keys, false, false, &bus);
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
        d.mouse = [(l.x + l.width - 140) as f32, (l.y + 28) as f32];
        d.dialog_input(&Keyboard::default(), true, true, &bus);
        assert!(!d.node_dialog_open());
        assert_eq!(d.rename_node.as_ref().unwrap().id, 0);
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
            d.dialog_input(&Keyboard::default(), true, true, &bus);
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
            d.node_dialog = Some(Dialog::new(id));
            d.draw(&mut s);
            let l = Layout::new(width as i32, height as i32 - 208, &d.model.nodes[id]);
            for i in 0..16 {
                let slot = d.test_dialog_slot(id, i);
                assert!(slot.x > 0 && slot.x + slot.w < width as i32);
                assert!(slot.y > 0 && slot.y + slot.h < height as i32 - 208);
                assert!(slot.y > l.y + 48);
                d.click_control(id, i, 0.75, &bus);
                assert_eq!(d.model.nodes[id].values[i], 0.5);
            }
        }
        d.model.set_code(id, "in a; in b; out y; y=a+b;").unwrap();
        let n = &d.model.nodes[id];
        assert_eq!(Layout::new(1120, 482, n).controls(n).count(), 0);
    }

    // SPEC.md §2 – Tangentbord, MIDI och fokus, §27 – Kompakta noder och noddialog
    #[test]
    fn preview_keys_and_panic_still_work_but_space_and_f2_leave_the_dialog_open() {
        let bus = Bus::new();
        let mut d = Designer {
            node_dialog: Some(Dialog::new(0)),
            ..Designer::default()
        };
        let mut keys = Keyboard::default();
        let mut events = Vec::new();
        for (key, down) in [
            (Key::Z, true),
            (Key::Space, true),
            (Key::F2, true),
            (Key::Z, false),
            (Key::F12, true),
        ] {
            keys.inject(&[Input::Key(key, down)]);
            d.dialog_input(&keys, false, false, &bus);
            keys.node_dialog(true, |e| events.push(e));
        }
        assert!(d.node_dialog_open() && !d.tracking());
        assert!(matches!(
            events.as_slice(),
            [Event::On { .. }, Event::Off { .. }, Event::Panic]
        ));
    }

    #[test]
    fn losing_focus_cancels_the_slider_and_rejected_updates_preserve_the_value() {
        let bus = Bus::new();
        let mut d = Designer {
            node_dialog: Some(Dialog::new(0)),
            ..Designer::default()
        };
        let slot = d.test_dialog_slot(0, 1);
        let keys = Keyboard::default();
        d.mouse = [(slot.x + 12) as f32, (slot.y + 12) as f32];
        d.dialog_input(&keys, true, true, &bus);
        let value = d.model.nodes[0].values[1];
        d.cancel_drag();
        d.mouse[0] += 120.;
        d.dialog_input(&keys, false, true, &bus);
        assert_eq!(d.model.nodes[0].values[1], value);
        while bus.edit(Edit::Set(0, 1, value)).is_ok() {}
        d.dialog_input(&keys, true, true, &bus);
        assert_eq!(d.model.nodes[0].values[1], value);
        assert!(!d.node_dialog.as_ref().unwrap().error.is_empty());
    }
}
