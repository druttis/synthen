//! The picker stays inside the window, including at the minimum viewport.
use super::*;

struct Picker {
    back: Slot,
    title: Slot,
    next: Slot,
    rows: usize,
}

impl Picker {
    fn new(l: &Layout) -> Self {
        let back = Slot {
            x: l.x + 10,
            y: l.y + 52,
            w: 32,
            h: 28,
        };
        let next = Slot {
            x: l.x + l.width - 42,
            ..back
        };
        let title = Slot {
            x: back.x + 36,
            w: l.width - 92,
            ..back
        };
        Self {
            back,
            title,
            next,
            rows: ((l.height - 120) / 26) as usize,
        }
    }

    // Give short lists one-click selection. Never truncate a button label.
    fn buttons(&self, n: &model::Node) -> Option<impl Iterator<Item = Slot>> {
        let count = n.presets().len();
        let start = self.back.x + 80;
        let stride = (self.next.x + self.next.w + 4 - start) / count as i32;
        if stride < 56
            || n.presets()
                .iter()
                .any(|p| p.name.chars().count() as i32 * 8 + 20 > stride)
        {
            return None;
        }
        let first = Slot {
            x: start,
            w: stride - 4,
            ..self.back
        };
        Some((0..count).map(move |i| Slot {
            x: first.x + i as i32 * stride,
            ..first
        }))
    }

    fn row(&self, i: usize) -> Slot {
        Slot {
            x: self.back.x,
            y: self.back.y + 32 + 26 * i as i32,
            w: self.next.x + self.next.w - self.back.x,
            h: 25,
        }
    }
}

impl Designer {
    pub(super) fn preset_click(&mut self, d: &mut Dialog, l: &Layout, bus: &Bus) -> bool {
        let open = d.preset_page.take();
        if d.minimized || l.preset_height == 0 {
            return false;
        }
        let picker = Picker::new(l);
        let node = &self.model.nodes[d.id];
        let count = node.presets().len();
        let current = node.matching_preset();
        let back = picker.back.contains(self.mouse);
        let next = picker.next.contains(self.mouse);
        let title = picker.title.contains(self.mouse);
        let on_bar =
            (picker.back.y..picker.back.y + picker.back.h).contains(&(self.mouse[1] as i32));
        if !on_bar && (open.is_none() || self.mouse[1] < picker.back.y as f32) {
            return false;
        }
        d.edit = None;
        d.error.clear();
        d.title_click = None;
        d.moving = None;
        let choice = if let Some(mut buttons) = picker.buttons(node) {
            buttons.position(|slot| slot.contains(self.mouse))
        } else if title {
            if open.is_none() {
                d.preset_page = Some(current.unwrap_or(0) / picker.rows);
            }
            None
        } else if back || next {
            let advance = |i: usize, n: usize| if back { (i + n - 1) % n } else { (i + 1) % n };
            if let Some(page) = open {
                d.preset_page = Some(advance(page, count.div_ceil(picker.rows)));
                None
            } else {
                Some(advance(
                    current.unwrap_or(if back { 0 } else { count - 1 }),
                    count,
                ))
            }
        } else {
            let Some(page) = open else {
                return true;
            };
            (0..picker.rows)
                .find(|&i| picker.row(i).contains(self.mouse))
                .map(|i| page * picker.rows + i)
                .filter(|&i| i < count)
        };
        if let Some(index) = choice {
            d.error = self
                .apply_preset(d.id, index, bus)
                .err()
                .unwrap_or_default();
        }
        true
    }
}

impl Dialog {
    pub(super) fn draw_presets(
        &self,
        s: &mut Screen,
        l: &Layout,
        node: &model::Node,
        mouse: Point,
        accent: u32,
    ) {
        if l.preset_height == 0 {
            return;
        }
        let picker = Picker::new(l);
        let presets = node.presets();
        let current = node.matching_preset();
        let buttons = picker.buttons(node);
        if buttons.is_some() {
            s.text(
                picker.back.x + 6,
                picker.back.y + 10,
                if current.is_some() {
                    "PRESET"
                } else {
                    "Custom"
                },
                1,
                DIM,
            );
        } else if self.preset_page.is_some() {
            s.rect(l.x + 8, l.y + 84, l.width - 16, l.height - 120, BG);
        }
        let mut button = |slot: Slot, text: &str, selected: bool| {
            let hot = slot.contains(mouse);
            let bg = if selected {
                accent
            } else if hot {
                0x405266
            } else {
                0x253447
            };
            s.rect(slot.x, slot.y, slot.w, slot.h, bg);
            slot.caption(
                s,
                slot.y + (slot.h - 8) / 2,
                text,
                if selected { BG } else { TEXT },
            );
        };
        if let Some(buttons) = buttons {
            for (i, slot) in buttons.enumerate() {
                button(slot, &presets[i].name, current == Some(i));
            }
            return;
        }
        button(picker.back, "<", false);
        button(picker.next, ">", false);
        if let Some(page) = self.preset_page {
            let pages = presets.len().div_ceil(picker.rows);
            button(
                picker.title,
                &format!("PRESETS   {}/{}     ^", page + 1, pages),
                false,
            );
            for i in 0..picker.rows {
                let index = page * picker.rows + i;
                let slot = picker.row(i);
                if let Some(preset) = presets.get(index) {
                    button(slot, &preset.name, current == Some(index));
                }
            }
        } else {
            let name = current.map_or("Custom", |i| presets[i].name.as_str());
            button(picker.title, &format!("PRESET    {name}    v"), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::Unit;

    fn click(d: &mut Designer, bus: &Bus, slot: Slot) {
        d.mouse = [(slot.x + slot.w / 2) as f32, (slot.y + slot.h / 2) as f32];
        let k = Keyboard::default();
        assert!(d.route_dialogs(&k, true, true, false, bus, 48000));
        d.route_dialogs(&k, false, false, false, bus, 48000);
    }

    // SPEC.md §79.2 – Nodfönster och ljud, §79.3 – Bibliotek och export
    #[test]
    fn delay_picker_selects_tweaks_and_resets_the_instance() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.open_node_dialog(0);
        assert_eq!(d.dialogs[0].layout(&d).preset_height, 0);
        let id = d.model.add(Unit::Delay, 0., 0.);
        d.open_node_dialog(id);
        let picker = Picker::new(&d.dialogs[1].layout(&d));
        let n = &d.model.nodes[id];
        assert_eq!(
            n.presets()
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["Echo", "Chorus", "Flanger", "Reverb"]
        );
        assert_eq!(n.matching_preset(), Some(0));
        let buttons: Vec<_> = picker.buttons(n).unwrap().collect();
        click(&mut d, &bus, buttons[3]);
        assert_eq!(d.model.nodes[id].values[9], 8.);
        click(&mut d, &bus, buttons[1]);
        assert_eq!(d.model.nodes[id].matching_preset(), Some(1));
        assert_eq!(
            &d.model.nodes[id].values[7..],
            &[0., 20., 1., 0.65, 1., 0.1, 0.2, 0.32, 0.6]
        );
        d.set_value(id, 8, 90., &bus).unwrap();
        assert_eq!(d.model.nodes[id].matching_preset(), None);
        click(&mut d, &bus, buttons[0]);
        assert_eq!(d.model.nodes[id].matching_preset(), Some(0));
        assert_eq!(d.dialogs.len(), 2);
    }

    // SPEC.md §79.2 – Nodfönster och ljud, §76.1 – Öppning, ordning och placering
    #[test]
    fn sixteen_controls_fit_and_all_pages_are_reachable() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.viewport(W, H, [1.; 2], [0.; 2]);
        let id = d.model.add(Unit::Code, 0., 0.);
        let mut code = String::new();
        for i in 0..16 {
            code.push_str(&format!("param u8 p{i}; "));
        }
        for i in 0..20 {
            code.push_str(&format!(r#"preset "Choice {i}" {{ p15 = {i}; }} "#));
        }
        d.model.set_code(id, &code).unwrap();
        d.open_node_dialog(id);
        let l = d.dialogs[0].layout(&d);
        let picker = Picker::new(&l);
        assert!(l.y + l.height <= d.canvas.bottom as i32);
        assert_eq!(l.controls(&d.model.nodes[id]).count(), 16);
        assert!(
            l.controls(&d.model.nodes[id])
                .all(|(_, slot)| slot.y >= picker.title.y + picker.title.h
                    && slot.y + slot.h <= l.y + l.height - 33)
        );
        click(&mut d, &bus, picker.title);
        let k = Keyboard::default();
        k.inject(&[Input::Key(Key::Escape, true)]);
        assert!(d.route_dialogs(&k, false, false, false, &bus, 48000));
        assert!(d.dialogs[0].preset_page.is_none());
        click(&mut d, &bus, picker.title);
        click(&mut d, &bus, picker.next);
        click(&mut d, &bus, picker.row(19 - picker.rows));
        assert_eq!(d.model.nodes[id].values[15], 19.);
        assert_eq!(d.model.nodes[id].matching_preset(), Some(19));
    }
}
