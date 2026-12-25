use super::*;
use crate::{designer::draw::button, screen::*};

const GRID: i32 = 212;
const TOP_ROW: i32 = 120;
const LINE: i32 = 22;
const SIDE: i32 = 198;
const BLUE: u32 = 0x81b9ff;
const RED: u32 = 0xff849c;

fn note(cell: Cell) -> String {
    match cell.code() {
        0 => "...".into(),
        121 => "OFF".into(),
        n => format!(
            "{}{}",
            [
                "C-", "C#", "D-", "D#", "E-", "F-", "F#", "G-", "G#", "A-", "A#", "B-"
            ][(n as usize - 1) % 12],
            (n - 1) / 12
        ),
    }
}

struct Grid {
    first: usize,
    lines: usize,
    width: i32,
}
impl Grid {
    fn new(t: &Tracker, width: i32, bottom: i32) -> Self {
        let lines = ((bottom - TOP_ROW) / LINE).clamp(1, 64) as usize;
        let focus = if t.edit {
            t.row
        } else {
            t.visible_play_row().unwrap_or(t.row)
        };
        Self {
            first: focus.saturating_sub(lines / 2).min(64 - lines),
            lines,
            width: (width - GRID - SIDE) / 4,
        }
    }
    fn hit(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        if x < GRID || x >= GRID + self.width * 4 || y < TOP_ROW {
            return None;
        }
        let line = ((y - TOP_ROW) / LINE) as usize;
        if line >= self.lines {
            return None;
        }
        let track = (x - GRID) / self.width;
        let offset = (x - GRID) % self.width - self.width / 2;
        let field = if offset < 4 {
            0
        } else if offset < 23 {
            1
        } else {
            2
        };
        Some((self.first + line, track as usize * 3 + field))
    }
}

// SPEC.md §2 – Velocity i patterneditorn
#[test]
fn first_pixel_of_low_digit_selects_low_nibble() {
    let g = Grid::new(&Tracker::default(), 1280, 700);
    let x = GRID + g.width / 2;
    assert_eq!(g.hit(x + 22, TOP_ROW), Some((0, 1)));
    assert_eq!(g.hit(x + 23, TOP_ROW), Some((0, 2)));
}

const ACTIONS: [(Action, &str); 6] = [
    (Action::New, "New"),
    (Action::Duplicate, "Duplicate"),
    (Action::Unique, "Unique"),
    (Action::Remove, "Remove"),
    (Action::Up, "Up"),
    (Action::Down, "Down"),
];
fn controls(bottom: i32) -> impl Iterator<Item = (Action, &'static str, i32, i32)> {
    ACTIONS.into_iter().enumerate().map(move |(i, (a, name))| {
        (
            a,
            name,
            4 + (i % 2) as i32 * 76,
            bottom - 164 + (i / 2) as i32 * 36,
        )
    })
}
fn positions(t: &Tracker, bottom: i32) -> impl Iterator<Item = (usize, i32)> + use<> {
    let len = t.project.sequence().len();
    let count = ((bottom - 164 - TOP_ROW) / 38).max(1) as usize;
    let first = t
        .position
        .saturating_sub(count / 2)
        .min(len.saturating_sub(count));
    (first..len)
        .take(count)
        .enumerate()
        .map(|(i, pos)| (pos, TOP_ROW + i as i32 * 38))
}

impl Designer {
    pub(in crate::designer) fn tracker_click(
        &mut self,
        bus: &Bus,
        rate: u32,
        keys: &mut Keyboard,
    ) -> Result<(), String> {
        let [x, y] = self.mouse.map(|a| a as i32);
        self.message.clear();
        let t = &mut self.tracker;
        if (15..47).contains(&y) {
            match x {
                190..292 => t.play(&self.model, bus, rate)?,
                304..406 => t.edit = !t.edit,
                420..452 | 542..574 if bus.playing_row().is_none() => {
                    let bpm = t.project.bpm();
                    t.project.set_bpm(
                        if x < 452 {
                            bpm.saturating_sub(1)
                        } else {
                            bpm + 1
                        }
                        .clamp(30, 300),
                    );
                }
                690..722 => t.jump = t.jump.saturating_sub(1),
                808..840 => t.jump = (t.jump + 1).min(63),
                864..972 | 984..1104 => {
                    keys.reset();
                    self.song_file(x >= 984, bus, rate)?;
                }
                _ => {}
            }
        } else if (0..158).contains(&x) {
            let bottom = self.canvas.bottom as i32;
            if let Some((pos, _)) =
                positions(t, bottom).find(|&(_, top)| (top..top + 36).contains(&y))
            {
                t.position = pos;
            } else if let Some((action, _, _, _)) = controls(bottom).find(|&(_, _, left, top)| {
                (left..left + 74).contains(&x) && (top..top + 32).contains(&y)
            }) {
                if bus.playing_row().is_some() {
                    self.message = "Stop playback to rearrange".into();
                } else {
                    t.arrange(action);
                }
            }
        } else if let Some((row, col)) =
            Grid::new(t, self.canvas.width as i32, self.canvas.bottom as i32).hit(x, y)
        {
            t.row = row;
            t.col = col;
        }
        Ok(())
    }

    pub(in crate::designer) fn draw_tracker(&self, s: &mut Screen) {
        let t = &self.tracker;
        let w = s.width as i32;
        let bottom = s.height as i32 - 208;
        let g = Grid::new(t, w, bottom);
        let side = w - SIDE;
        let playing = t.playing.is_some();
        let accent = if t.edit { RED } else { GREEN };
        s.rect(0, 0, w, 62, 0x141d2a);
        button(s, 12, 15, 164, "F2   INSTRUMENT", false);
        button(
            s,
            190,
            15,
            102,
            if playing { "STOP" } else { "PLAY" },
            playing,
        );
        button(
            s,
            304,
            15,
            102,
            if t.edit { "EDIT ON" } else { "EDIT OFF" },
            t.edit,
        );
        button(s, 420, 15, 32, "-", false);
        s.text(
            463,
            27,
            &format!("BPM  {:03}", t.project.bpm()),
            1,
            if playing { DIM } else { TEXT },
        );
        button(s, 542, 15, 32, "+", false);
        s.text(600, 27, &format!("OCT  {}", t.octave), 1, BLUE);
        button(s, 690, 15, 32, "-", false);
        s.text(732, 27, &format!("JUMP {:02}", t.jump), 1, TEXT);
        button(s, 808, 15, 32, "+", false);
        button(s, 864, 15, 108, "OPEN SONG", false);
        button(s, 984, 15, 120, "SAVE SONG", false);
        s.rect(0, 64, 158, bottom - 64, PANEL);
        s.text(15, 86, "SEQUENCE", 1, DIM);
        let seq = t.project.sequence();
        s.text(101, 86, &format!("{:03}", seq.len()), 1, TEXT);
        let mut counts = vec![0; t.project.patterns().len()];
        for id in seq {
            counts[id.index()] += 1;
        }
        for (pos, y) in positions(t, bottom) {
            let id = seq[pos];
            let label = &t.project.pattern(id).unwrap().label;
            let [r, g, b] = label.rgb;
            let color = u32::from_be_bytes([0, r, g, b]);
            let live = t.playing.is_some_and(|row| row / 64 == pos);
            s.rect(
                6,
                y,
                146,
                36,
                if pos == t.position {
                    0x30445a
                } else {
                    0x131e2b
                },
            );
            s.rect(6, y, 3, 36, color);
            s.text(
                15,
                y + 6,
                &format!("{pos:02X}  P{:02}  x{}", id.index() + 1, counts[id.index()]),
                1,
                if live { GREEN } else { DIM },
            );
            if live {
                s.text(138, y + 6, ">", 1, GREEN);
            }
            s.text(15, y + 21, &format!("{:.16}", label.name), 1, color);
        }
        for (_, label, x, y) in controls(bottom) {
            if playing {
                s.text(x + 37 - label.len() as i32 * 4, y + 12, label, 1, DIM);
            } else {
                button(s, x, y, 74, label, false);
            }
        }
        s.text(
            10,
            bottom - 43,
            &t.playing.map_or("STOPPED".into(), |r| {
                format!("PLAY {:02X} : {:02X}", r / 64, r % 64)
            }),
            1,
            GREEN,
        );
        s.text(
            10,
            bottom - 22,
            &format!("VOICES {:02}/64", t.voices),
            1,
            DIM,
        );
        s.rect(side, 64, SIDE, bottom - 64, PANEL);
        let x = side + 16;
        s.text(x, 86, "INSTRUMENT", 1, DIM);
        s.text(x, 124, "Patch 01", 2, GREEN);
        s.text(x, 155, "Shared by 4 tracks", 1, TEXT);
        s.text(
            x,
            181,
            &format!("{} modules", self.model.nodes.len()),
            1,
            DIM,
        );
        s.text(
            x,
            201,
            &format!("{} cables", self.model.wires.len()),
            1,
            DIM,
        );
        s.text(x, 234, "F2   Edit patch", 1, BLUE);
        for (i, key) in [
            "SPACE  Play / stop",
            "ESC    Edit mode",
            "CAPS   Note off",
            "DEL    Clear cell",
            "0-F    Velocity",
            "-/+    Line jump",
        ]
        .iter()
        .enumerate()
        {
            s.text(x, bottom - 153 + i as i32 * 23, key, 1, DIM);
        }
        s.text(172, 87, "ROW", 1, DIM);
        for (i, track) in t.project.tracks().iter().enumerate() {
            let [r, gc, b] = track.label.rgb;
            let color = u32::from_be_bytes([0, r, gc, b]);
            let x = GRID + i as i32 * g.width;
            s.rect(
                x,
                65,
                g.width - 2,
                50,
                if i == t.col / 3 { 0x28394d } else { PANEL },
            );
            s.rect(x, 65, g.width - 2, 3, color);
            s.text(x + 12, 77, &format!("{:.14}", track.label.name), 1, color);
            s.text(x + g.width / 2 - 56, 98, "NOTE    VEL", 1, DIM);
        }
        for j in 0..g.lines {
            let row = g.first + j;
            let y = TOP_ROW + j as i32 * LINE;
            let live = t.visible_play_row() == Some(row);
            let current = t.row == row;
            let beat = row.is_multiple_of(4);
            let fill = if live {
                0x205048
            } else if current {
                0x293950
            } else if beat {
                0x1b2a3c
            } else {
                0x131e2b
            };
            s.rect(160, y, side - 160, LINE - 1, fill);
            if live {
                s.rect(160, y, 4, LINE, GREEN);
            }
            s.text(
                173,
                y + 7,
                &format!("{row:02X}"),
                1,
                if live {
                    GREEN
                } else if current {
                    accent
                } else if beat {
                    TEXT
                } else {
                    DIM
                },
            );
            for i in 0..4 {
                let cell = t.cell(i, row);
                let x = GRID + i as i32 * g.width;
                let mid = x + g.width / 2;
                s.rect(x, y, 2, LINE, BG);
                let selected = current && i == t.col / 3;
                let field = t.col % 3;
                if selected {
                    let (left, width) = match field {
                        0 => (mid - 58, 52),
                        1 => (mid + 6, 17),
                        _ => (mid + 23, 17),
                    };
                    s.rect(left, y, width, LINE - 1, accent);
                }
                let ink = if selected && field == 0 {
                    BG
                } else {
                    match cell.code() {
                        0 => 0x536579,
                        121 => RED,
                        _ => TEXT,
                    }
                };
                s.text(mid - 56, y + 3, &note(cell), 2, ink);
                let velocity = if cell.runtime_velocity() == 0 {
                    "..".into()
                } else {
                    format!("{:02X}", cell.velocity())
                };
                for (n, ch) in velocity.chars().enumerate() {
                    let color = if selected && field == n + 1 {
                        BG
                    } else if ch == '.' {
                        0x536579
                    } else {
                        GOLD
                    };
                    s.text(mid + 7 + 16 * n as i32, y + 3, &ch.to_string(), 2, color);
                }
            }
        }
        s.rect(0, bottom, w, 28, PANEL);
        let hint = if self.message.is_empty() {
            "Arrows move   /   PgUp PgDn 16 rows   /   ESC edit   /   Space loop   /   F2 instrument   /   F12 panic"
        } else {
            &self.message
        };
        s.text(
            16,
            bottom + 10,
            hint,
            1,
            if self.message.is_empty() { DIM } else { GOLD },
        );
    }
}
