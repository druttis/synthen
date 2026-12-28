use super::*;
use crate::{designer::draw::button, screen::*};
use synthen::project::{TRACKER_ROWS, TRACKER_RPB};

pub(super) struct Shortening {
    rows: usize,
    cells: usize,
}

const LEFT: i32 = 130;
const STRIDE: i32 = 150;
const PLUS: i32 = 106;
const BUTTON: i32 = 26;
const END: i32 = PLUS + BUTTON;

impl Tracker {
    pub(super) fn max_jump(&self) -> usize {
        (self.project.rows() - 1).min(63)
    }
    pub(super) fn clamp_cursor(&mut self) {
        self.row = self.row.min(self.project.rows() - 1);
        self.jump = self.jump.min(self.max_jump());
    }

    fn resize(&mut self, rows: usize) {
        self.project
            .resize_patterns(rows)
            .expect("validated tracker length");
        self.clamp_cursor();
    }

    pub(super) fn click_timing(&mut self, x: i32, bus: &Bus, keys: &mut Keyboard) {
        let offset = x - LEFT;
        if !(0..5 * STRIDE).contains(&offset) {
            return;
        }
        let delta = match offset % STRIDE {
            0..BUTTON => -1,
            PLUS..END => 1,
            _ => return,
        };
        let field = offset / STRIDE;
        if field == 4 {
            keys.set_octave(keys.octave().saturating_add_signed(delta as i8));
            self.octave = keys.octave();
            return;
        }
        if field == 3 {
            self.jump = self.jump.saturating_add_signed(delta).min(self.max_jump());
            return;
        }
        if bus.playing_row().is_some() {
            return;
        }
        match field {
            0 => {
                self.project
                    .set_bpm((self.project.bpm() as i32 + delta as i32).clamp(30, 300) as u32);
                bus.set_bpm(self.project.bpm());
            }
            1 => {
                let i = TRACKER_RPB
                    .binary_search(&self.project.rows_per_beat())
                    .unwrap();
                if let Some(&next) = TRACKER_RPB.get(i.saturating_add_signed(delta)) {
                    self.project.set_rows_per_beat(next).unwrap();
                }
            }
            2 => {
                let current = self.project.rows();
                let i = TRACKER_ROWS.binary_search(&current).unwrap();
                let Some(&rows) = TRACKER_ROWS.get(i.saturating_add_signed(delta)) else {
                    return;
                };
                if rows == current {
                    return;
                }
                let cells = self.project.truncated_cells(rows);
                if cells != 0 {
                    self.shortening = Some(Shortening { rows, cells });
                } else {
                    self.resize(rows);
                }
            }
            _ => {}
        }
    }

    pub(super) fn draw_timing(&self, s: &mut Screen) {
        for (i, (name, value, min, max)) in [
            ("BPM", self.project.bpm() as usize, 30, 300),
            ("RPB", self.project.rows_per_beat() as usize, 1, 32),
            ("ROWS", self.project.rows(), 1, 256),
            ("JUMP", self.jump, 0, self.max_jump()),
            (
                "OCT",
                self.octave as usize,
                0,
                Keyboard::MAX_OCTAVE as usize,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = LEFT + i as i32 * STRIDE;
            let enabled = i >= 3 || self.playing.is_none();
            let text = value.to_string();
            s.text(x + 34, 43, name, 1, DIM);
            s.text(
                x + PLUS - 8 - text.len() as i32 * 8,
                43,
                &text,
                1,
                if enabled { TEXT } else { DIM },
            );
            for (dx, label, allowed) in [(0, "-", value > min), (PLUS, "+", value < max)] {
                toolbar::local_button(s, x + dx..x + dx + BUTTON, label, allowed && enabled);
            }
        }
    }

    pub(super) fn click_shortening(&mut self, x: i32, y: i32, width: i32, bottom: i32, bus: &Bus) {
        let (left, top) = Shortening::origin(width, bottom);
        if !(top + 120..top + 152).contains(&y) {
            return;
        }
        match x - left {
            22..190 => self.shortening = None,
            226..458 if bus.playing_row().is_none() => {
                if let Some(dialog) = self.shortening.take() {
                    self.resize(dialog.rows);
                }
            }
            _ => {}
        }
    }
}

impl Shortening {
    fn origin(width: i32, bottom: i32) -> (i32, i32) {
        ((width - 480) / 2, (bottom - 174) / 2)
    }
    pub(super) fn draw(&self, s: &mut Screen, bottom: i32) {
        let (x, y) = Self::origin(s.width as i32, bottom);
        s.rect(x - 4, y - 4, 488, 182, BG);
        s.rect(x, y, 480, 174, PANEL);
        s.rect(x, y, 480, 3, GOLD);
        s.text(x + 22, y + 20, "SHORTEN ALL PATTERNS?", 2, GOLD);
        s.text(
            x + 22,
            y + 56,
            &format!(
                "Keep 00-{:02X} in all patterns, including unused ones.",
                self.rows - 1
            ),
            1,
            TEXT,
        );
        s.text(
            x + 22,
            y + 78,
            &format!("Notes and OFF cells to delete: {}", self.cells),
            1,
            TEXT,
        );
        button(s, x + 22, y + 120, 168, "Cancel", false);
        s.rect(x + 226, y + 120, 232, 32, GOLD);
        s.text(
            x + 246,
            y + 132,
            &format!("Shorten to {} rows", self.rows),
            1,
            BG,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::Input;

    // SPEC.md §33 – Flikverktyg och hjälprader
    #[test]
    fn octave_buttons_change_keyboard_octave_within_piano_limits() {
        let mut tracker = Tracker::default();
        let mut keys = Keyboard::default();
        let bus = Bus::new();
        let left = LEFT + 4 * STRIDE;
        for (x, expected) in [(left, 3), (left + PLUS, 4)] {
            tracker.click_timing(x, &bus, &mut keys);
            assert_eq!(keys.octave(), expected);
            assert_eq!(tracker.octave, expected);
        }
        for (x, expected) in [(left, 0), (left + PLUS, 9)] {
            for _ in 0..12 {
                tracker.click_timing(x, &bus, &mut keys);
            }
            assert_eq!(keys.octave(), expected);
            assert_eq!(tracker.octave, expected);
        }
    }

    fn click(d: &mut Designer, bus: &Bus, x: i32, y: i32) {
        d.mouse = [x as f32, y as f32];
        d.tracker_click(bus, 48000, &mut Keyboard::default())
            .unwrap();
    }
    fn press(d: &mut Designer, bus: &Bus, key: Key) {
        let mut keys = Keyboard::default();
        keys.inject(&[Input::Key(key, true), Input::Key(key, false)]);
        d.tracker_keys(&mut keys, true, bus, 48000);
    }

    // SPEC.md §6 – DSP-språk, §2 – Projekt och tid
    #[test]
    fn bpm_change_keeps_preview_and_fx_state_and_reaches_song() {
        use crate::preview::Transport;
        use synthen::live::Event;
        let patch = |src| {
            let mut m = Model {
                project_code: Default::default(),
                nodes: vec![],
                wires: vec![],
            };
            m.add(model::Unit::Code, 0., 0.);
            m.set_code(0, src).unwrap();
            m
        };
        let mut d = Designer::default();
        let mut p = d.tracker.project.clone();
        p.set_bpm(153);
        let pattern = p.sequence()[0];
        *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        let fx = p.add_patch("Master");
        p.configure_lane(MASTER, Some(fx), None).unwrap();
        let models = vec![
            patch("float i; audioout l,r; i+=1; l=(BPM+i)/512;"),
            patch("float i; audioin a,b; audioout l,r; i+=1; l=a; r=(BPM+i*2)/512;"),
        ];
        let bus = Bus::new();
        let mut live = models[0].build(48000).unwrap();
        d.install_song(p, models, &bus, 48000).unwrap();
        let mut transport = Transport::default();
        let mut sample = || {
            let mut out = [0f32; 2];
            bus.render_with_transport(&mut live, &mut out, 2, &mut transport);
            out.map(|x| x * 512.)
        };
        bus.send(Event::On {
            key: 1,
            note: 49,
            velocity: 128,
        });
        assert_eq!(sample(), [154., 155.]);
        click(&mut d, &bus, LEFT + PLUS + 1, 46);
        assert_eq!(sample(), [156., 158.]);
        bus.send(Event::Panic);
        sample();
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        assert_eq!(sample(), [155., 156.]);
    }

    // SPEC.md §2 – Tidsinställningar i trackern
    #[test]
    fn shortening_is_atomic_until_click_and_counts_unused_events() {
        let mut d = Designer::with_four_tracks();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.viewport(1280, 800, [1.; 2], [0.; 2]);
        let t = &mut d.tracker;
        t.arrange(Action::Duplicate);
        let id = t.project.sequence()[0];
        let unused = t.project.add_pattern(Label::default());
        *t.project.cell_mut(id, 1, 32).unwrap() = Cell::OFF;
        *t.project.cell_mut(unused, 2, 63).unwrap() = Cell::note(1, 64).unwrap();
        t.row = 55;
        t.jump = 42;
        click(&mut d, &bus, LEFT + 2 * STRIDE + 5, 46);
        assert_eq!(d.tracker.shortening.as_ref().unwrap().cells, 2);
        press(&mut d, &bus, Key::Enter);
        press(&mut d, &bus, Key::Space);
        assert!(bus.playing_row().is_none());
        press(&mut d, &bus, Key::Escape);
        assert!(d.tracker.shortening.is_none());
        assert_eq!(d.tracker.project.rows(), 64);
        assert_eq!(d.tracker.cell(1, 32), Cell::OFF);
        assert_eq!((d.tracker.row, d.tracker.jump), (55, 42));
        click(&mut d, &bus, LEFT + 2 * STRIDE + 5, 46);
        click(&mut d, &bus, 705, 345);
        assert_eq!(d.tracker.project.rows(), 32);
        assert_eq!((d.tracker.row, d.tracker.jump), (31, 31));
        click(&mut d, &bus, LEFT + 2 * STRIDE + PLUS + 5, 46);
        assert_eq!(d.tracker.cell(1, 32), Cell::default());
        assert_eq!(d.tracker.project.truncated_cells(32), 0);
    }

    // SPEC.md §2 – Tidsinställningar i trackern, Navigering och edit mode
    #[test]
    fn controls_follow_project_dimensions_and_lock_while_playing() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        click(&mut d, &bus, LEFT + STRIDE + PLUS + 5, 46);
        click(&mut d, &bus, LEFT + 2 * STRIDE + PLUS + 5, 46);
        click(&mut d, &bus, LEFT + 2 * STRIDE + PLUS + 5, 46);
        assert_eq!(d.tracker.project.rows(), 256);
        assert_eq!(d.tracker.project.rows_per_beat(), 8);
        press(&mut d, &bus, Key::PageDown);
        assert_eq!(d.tracker.row, 32);
        press(&mut d, &bus, Key::Up);
        press(&mut d, &bus, Key::PageUp);
        assert_eq!(d.tracker.row, 0);
        press(&mut d, &bus, Key::Up);
        assert_eq!(d.tracker.row, 255);
        press(&mut d, &bus, Key::Space);
        click(&mut d, &bus, LEFT + STRIDE + 5, 46);
        click(&mut d, &bus, LEFT + 2 * STRIDE + 5, 46);
        assert_eq!(d.tracker.project.rows(), 256);
        assert_eq!(d.tracker.project.rows_per_beat(), 8);
        press(&mut d, &bus, Key::Space);
        for _ in 0..8 {
            click(&mut d, &bus, LEFT + 2 * STRIDE + 5, 46);
        }
        press(&mut d, &bus, Key::NumPadPlus);
        assert_eq!(
            (d.tracker.project.rows(), d.tracker.jump, d.tracker.row),
            (1, 0, 0)
        );
        d.draw(&mut Screen::new(vec![0.; 640]));
    }
}
