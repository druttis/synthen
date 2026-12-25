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
    pub width: usize,
    pub height: usize,
    trace: Vec<f32>,
    cursor: usize,
    played: bool,
}

// SPEC.md §5 – Fönster och arbetsyta
#[test]
fn keyboard_follows_bottom_and_screen_uses_current_stride() {
    let mut s = Screen::new(vec![0.; 640]);
    let bus = Bus::new();
    for (width, height) in [(1280, 800), (1920, 1080), (W, H)] {
        s.resize(width, height);
        s.pixels.fill(BG);
        s.footer(&Keyboard::default(), &bus, None, "");
        assert_eq!(s.pixels.len(), width * height);
        assert_eq!(s.pixels[(height - 180) * width + width - 1], 0x354253);
        assert_eq!(s.pixels[(height - 181) * width + width - 1], BG);
        assert_eq!(s.pixels[(height - 100) * width + width - 30], TEXT);
    }
}

impl Screen {
    pub fn new(trace: Vec<f32>) -> Self {
        Self {
            pixels: vec![BG; W * H],
            width: W,
            height: H,
            trace,
            cursor: 0,
            played: false,
        }
    }
    pub fn resize(&mut self, width: usize, height: usize) {
        self.width = width;
        self.height = height;
        self.pixels.resize(width * height, BG);
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let start = x.clamp(0, self.width as i32) as usize;
        let end = x.saturating_add(w).clamp(0, self.width as i32) as usize;
        if end <= start {
            return;
        }
        for row in y.max(0)..y.saturating_add(h).min(self.height as i32) {
            let base = row as usize * self.width;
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
            if x >= self.width as i32 {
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
        let top = self.height as i32 - 180;
        let width = self.width as i32;
        self.rect(0, top, width, 180, BG);
        self.rect(0, top, width, 1, 0x354253);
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
        self.rect(16, top + 21, 152, 91, PANEL);
        self.text(
            26,
            top + 31,
            if self.played {
                "SCOPE / LIVE"
            } else {
                "SCOPE / A-4 TEST"
            },
            1,
            DIM,
        );
        self.rect(20, top + 72, 144, 1, 0x364255);
        let mut last = None;
        for x in 0..144 {
            let v = self.trace[(self.cursor + x * 3) % 640];
            let y = top + (72.0 - (v * 245.).clamp(-29., 29.)) as i32;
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
            top + 125,
            &format!("VOICES  {:02}/16", bus.voices.load(Relaxed)),
            1,
            TEXT,
        );
        self.text(
            20,
            top + 148,
            &format!("OCTAVE  {}", keys.octave()),
            1,
            GREEN,
        );
        let first = keys.octave().saturating_sub(1).min(6);
        for black in [false, true] {
            let mut white = 0;
            for n in 0..48u8 {
                let note = first * 12 + n + 1;
                let sharp = matches!(n % 12, 1 | 3 | 6 | 8 | 10);
                let x = 200 + white * (width - 224) / 28;
                let next = 200 + (white + 1) * (width - 224) / 28;
                if sharp == black {
                    let color = if keys.held(note) {
                        GREEN
                    } else if sharp {
                        BG
                    } else {
                        TEXT
                    };
                    if sharp {
                        let r = (next - x) * 5 / 16;
                        self.rect(x - r, top + 21, 2 * r - 1, 59, color);
                    } else {
                        self.rect(x, top + 21, next - x - 2, 94, color);
                        if n % 12 == 0 {
                            self.text(x + 6, top + 96, &format!("C{}", (note - 1) / 12), 1, BG);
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
            top + 130,
            "Z S X D C V G B H N J M     /     Q 2 W 3 E R 5 T 6 Y 7 U",
            1,
            TEXT,
        );
        self.text(
            200,
            top + 150,
            "NUM / *  OCTAVE     F12    PANIC     TAB  VIEW     DEL  REMOVE",
            1,
            DIM,
        );
        let status = rate.map_or_else(|| "SILENT".into(), |r| format!("{r} Hz"));
        self.text(
            width - 305,
            top + 130,
            &format!("AUDIO   {status}"),
            1,
            if rate.is_some() { GREEN } else { GOLD },
        );
        self.text(
            width - 305,
            top + 150,
            &format!("MIDI    {}", midi.chars().take(26).collect::<String>()),
            1,
            DIM,
        );
    }
}
