use crate::{keyboard::Keyboard, preview::Bus};
use font8x8::{BASIC_FONTS, UnicodeFonts};
use std::sync::atomic::Ordering::Relaxed;

pub const W: usize = 1120;
pub const H: usize = 690;
pub const BG: u32 = 0x10151e;
pub const PANEL: u32 = 0x192331;
pub const TEXT: u32 = 0xe6edf3;
pub const DIM: u32 = 0x97abc1;
pub const GREEN: u32 = 0x5ce9bc;
pub const GOLD: u32 = 0xffbc68;

pub struct Screen {
    pub pixels: Vec<u32>,
    trace: Vec<f32>,
    cursor: usize,
    played: bool,
}

impl Screen {
    pub fn new(trace: Vec<f32>) -> Self {
        Self {
            pixels: vec![BG; W * H],
            trace,
            cursor: 0,
            played: false,
        }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let start = x.clamp(0, W as i32) as usize;
        let end = (x + w).clamp(0, W as i32) as usize;
        if end <= start {
            return;
        }
        for row in y.max(0)..(y + h).min(H as i32) {
            let base = row as usize * W;
            self.pixels[base + start..base + end].fill(c);
        }
    }
    pub fn dot(&mut self, x: i32, y: i32, r: i32, c: u32) {
        for dy in -r..=r {
            let width = ((r * r - dy * dy) as f32).sqrt() as i32;
            self.rect(x - width, y + dy, width * 2 + 1, 1, c);
        }
    }
    pub fn text(&mut self, x: i32, y: i32, s: &str, size: i32, c: u32) {
        for (i, ch) in s.chars().enumerate() {
            let x = x + i as i32 * size * 8;
            if x >= W as i32 {
                break;
            }
            if let Some(glyph) = BASIC_FONTS.get(ch).or_else(|| font8x8::LATIN_FONTS.get(ch)) {
                for (row, bits) in glyph.iter().enumerate() {
                    for col in 0..8 {
                        if bits & (1 << col) != 0 {
                            self.rect(x + col * size, y + row as i32 * size, size, size, c);
                        }
                    }
                }
            }
        }
    }
    pub fn footer(&mut self, keys: &Keyboard, bus: &Bus, rate: Option<u32>, midi: &str) {
        self.rect(0, 510, 1120, 180, BG);
        self.rect(0, 510, 1120, 1, 0x354253);
        for _ in 0..bus.scope.capacity() {
            let Some(v) = bus.scope.pop() else { break };
            if v != 0.0 {
                self.played = true;
            }
            if self.played {
                self.trace[self.cursor] = v;
                self.cursor = (self.cursor + 1) % self.trace.len();
            }
        }
        self.rect(16, 531, 152, 91, PANEL);
        self.text(
            26,
            541,
            if self.played {
                "SCOPE / LIVE"
            } else {
                "SCOPE / A-4 TEST"
            },
            1,
            DIM,
        );
        self.rect(20, 582, 144, 1, 0x364255);
        let mut last = None;
        for x in 0..144 {
            let v = self.trace[(self.cursor + x * 3) % 640];
            let y = (582.0 - (v * 245.).clamp(-29., 29.)) as i32;
            let prev = last.unwrap_or(y);
            self.rect(
                20 + x as i32,
                y.min(prev),
                1,
                y.abs_diff(prev) as i32 + 1,
                GREEN,
            );
            last = Some(y);
        }
        self.text(
            20,
            635,
            &format!("VOICES  {:02}/16", bus.voices.load(Relaxed)),
            1,
            TEXT,
        );
        self.text(20, 658, &format!("OCTAVE  {}", keys.octave()), 1, GREEN);
        let first = keys.octave().saturating_sub(1).min(6);
        for black in [false, true] {
            let mut white = 0;
            for n in 0..48u8 {
                let note = first * 12 + n + 1;
                let sharp = matches!(n % 12, 1 | 3 | 6 | 8 | 10);
                let x = 200 + white * 32;
                if sharp == black {
                    let color = if keys.held(note) {
                        GREEN
                    } else if sharp {
                        BG
                    } else {
                        TEXT
                    };
                    if sharp {
                        self.rect(x - 10, 531, 19, 59, color);
                    } else {
                        self.rect(x, 531, 30, 94, color);
                        if n % 12 == 0 {
                            self.text(x + 6, 606, &format!("C{}", (note - 1) / 12), 1, BG);
                        }
                    }
                }
                if !sharp {
                    white += 1;
                }
            }
        }
        self.text(
            200,
            640,
            "Z S X D C V G B H N J M     /     Q 2 W 3 E R 5 T 6 Y 7 U",
            1,
            TEXT,
        );
        self.text(
            200,
            660,
            "NUM / *  OCTAVE     F12    PANIC     TAB  VIEW     DEL  REMOVE",
            1,
            DIM,
        );
        let status = rate.map_or_else(|| "SILENT".into(), |r| format!("{r} Hz"));
        self.text(
            815,
            640,
            &format!("AUDIO   {status}"),
            1,
            if rate.is_some() { GREEN } else { GOLD },
        );
        self.text(
            815,
            660,
            &format!("MIDI    {}", midi.chars().take(26).collect::<String>()),
            1,
            DIM,
        );
    }
}
