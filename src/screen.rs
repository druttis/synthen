use crate::{keyboard::Keyboard, preview::Bus};
use font8x8::{BASIC_FONTS, UnicodeFonts};
use std::sync::atomic::Ordering::Relaxed;

pub const W: usize = 960;
pub const H: usize = 504;
const BG: u32 = 0x10151e;
const PANEL: u32 = 0x192331;
const TEXT: u32 = 0xe6edf3;
const DIM: u32 = 0x93a7bd;
const GREEN: u32 = 0x5ce9bc;
const GOLD: u32 = 0xffbc68;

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
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: u32) {
        for line in self
            .pixels
            .as_chunks_mut::<W>()
            .0
            .iter_mut()
            .skip(y)
            .take(h)
        {
            line[x..(x + w).min(W)].fill(c);
        }
    }
    fn text(&mut self, x: usize, y: usize, s: &str, size: usize, c: u32) {
        for (i, ch) in s.chars().enumerate() {
            let x = x + i * size * 8;
            if x + size * 8 > W {
                break;
            }
            if let Some(glyph) = BASIC_FONTS.get(ch) {
                for (row, bits) in glyph.iter().enumerate() {
                    for col in 0..8 {
                        if bits & (1 << col) != 0 {
                            self.rect(x + col * size, y + row * size, size, size, c);
                        }
                    }
                }
            }
        }
    }
    pub fn draw(&mut self, keys: &Keyboard, bus: &Bus, rate: Option<u32>, midi: &str) {
        self.pixels.fill(BG);
        self.text(32, 26, "SYNTHEN", 3, GREEN);
        self.text(236, 31, "INSTRUMENT PREVIEW", 2, DIM);
        let status = rate.map_or_else(|| "SILENT PREVIEW".into(), |r| format!("AUDIO  {r} Hz"));
        self.text(
            666,
            31,
            &status,
            2,
            if rate.is_some() { GREEN } else { GOLD },
        );
        self.rect(32, 76, 640, 206, PANEL);
        for x in (32..672).step_by(40) {
            self.rect(x, 112, 1, 160, 0x243041);
        }
        for y in (112..273).step_by(40) {
            self.rect(32, y, 640, 1, 0x2b394b);
        }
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
        self.text(
            46,
            90,
            if self.played {
                "OSCILLOSCOPE   /   LIVE"
            } else {
                "OSCILLOSCOPE   /   A-4 TEST TRACE"
            },
            1,
            DIM,
        );
        let mut last = None;
        for x in 0..640 {
            let v = self.trace[(self.cursor + x) % 640];
            let y = (192.0 - (v * 600.).clamp(-78., 78.)) as usize;
            let prev = last.unwrap_or(y);
            self.rect(32 + x, y.min(prev), 1, y.abs_diff(prev) + 2, GREEN);
            last = Some(y);
        }
        self.rect(688, 76, 240, 206, PANEL);
        self.text(706, 94, "PATCH  /  01", 1, DIM);
        self.text(706, 117, "SINE  >  AR", 2, TEXT);
        self.text(
            706,
            160,
            &format!("VOICES {:02}/16", bus.voices.load(Relaxed)),
            2,
            GREEN,
        );
        self.text(706, 195, &format!("OCTAVE  {}", keys.octave()), 2, TEXT);
        self.text(706, 235, "MIDI IN", 1, DIM);
        self.text(
            706,
            252,
            &midi.chars().take(25).collect::<String>(),
            1,
            TEXT,
        );
        self.text(32, 306, "Z S X D C V G B H N J M", 2, TEXT);
        self.text(508, 306, "Q 2 W 3 E R 5 T 6 Y 7 U", 2, TEXT);
        let first = keys.octave().saturating_sub(1).min(6);
        for black in [false, true] {
            let mut white = 0;
            for n in 0..48u8 {
                let note = first * 12 + n + 1;
                let sharp = matches!(n % 12, 1 | 3 | 6 | 8 | 10);
                let x = 32 + white * 32;
                if sharp == black {
                    let color = if keys.held(note) {
                        GREEN
                    } else if sharp {
                        BG
                    } else {
                        TEXT
                    };
                    if sharp {
                        self.rect(x - 10, 340, 19, 65, color);
                    } else {
                        self.rect(x, 340, 30, 106, color);
                        if n % 12 == 0 {
                            self.text(x + 6, 426, &format!("C{}", (note - 1) / 12), 1, BG);
                        }
                    }
                }
                if !sharp {
                    white += 1;
                }
            }
        }
        self.text(
            32,
            470,
            "NUM / *  OCTAVE      SPACE  PANIC      ESC  EXIT",
            2,
            DIM,
        );
    }
}
