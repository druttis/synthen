use super::*;
use crate::screen::*;
use synthen::project::TrackMix;

const TOP: i32 = 180;
const LEFT: i32 = 160;
const RED: u32 = 0xff849c;

#[derive(Default)]
pub(super) struct Mixer {
    pub(super) open: bool,
    drag: Option<(usize, Control)>,
    peaks: [[f32; 2]; 4],
    last: Option<std::time::Instant>,
}
#[derive(Clone, Copy)]
enum Control {
    Volume,
    Pan,
}

impl Mixer {
    pub(super) fn toggle(&mut self) {
        self.open = !self.open;
        self.drag = None;
    }
    pub(super) fn update(&mut self, bus: &Bus, playing: bool) {
        let now = std::time::Instant::now();
        let elapsed = self
            .last
            .replace(now)
            .map_or(0., |last| now.duration_since(last).as_secs_f32());
        let decay = (-3. * elapsed).exp();
        for (level, peak) in self
            .peaks
            .iter_mut()
            .flatten()
            .zip(bus.take_peaks().into_iter().flatten())
        {
            *level = if playing {
                (*level * decay).max(peak)
            } else {
                0.
            };
        }
    }
}

struct Strip {
    x: i32,
    w: i32,
    bottom: i32,
}
impl Strip {
    fn new(width: i32, bottom: i32, i: usize) -> Self {
        let edge = |n: usize| LEFT + (width - SIDE - LEFT) * n as i32 / 4;
        Self {
            x: edge(i),
            w: edge(i + 1) - edge(i),
            bottom,
        }
    }
    fn mid(&self) -> i32 {
        self.x + self.w / 2
    }
    fn base(&self) -> i32 {
        self.bottom - 126
    }
    fn pan(&self) -> i32 {
        self.bottom - 74
    }
    fn span(&self) -> i32 {
        self.w / 2 - 22
    }
    fn fader(&self) -> i32 {
        self.mid() - 46
    }
}

impl Designer {
    pub(in crate::designer) fn cancel_mix_drag(&mut self) {
        self.tracker.mixer.drag = None;
    }

    pub(in crate::designer) fn mix_input(
        &mut self,
        click: bool,
        right: bool,
        bus: &Bus,
        rate: u32,
    ) -> Result<bool, String> {
        let [x, y] = self.mouse.map(|v| v as i32);
        let bottom = self.canvas.bottom as i32;
        let width = self.canvas.width as i32;
        let t = &mut self.tracker;
        let drag = if self.left {
            t.mixer.drag
        } else {
            t.mixer.drag.take().filter(|_| !right)
        };
        let tab = (6..152).contains(&x) && (bottom + 2..bottom + 26).contains(&y);
        let inside = t.mixer.open && (LEFT..width - SIDE).contains(&x) && (64..bottom).contains(&y);
        if (click || right) && (tab || inside) {
            t.rename = None;
            t.search = None;
            t.label_click = None;
            t.last_patch_click = None;
            self.message.clear();
            if tab {
                if click {
                    t.routing.open = false;
                    t.mixer.toggle();
                }
                return Ok(true);
            }
        }
        if !inside && drag.is_none() {
            return Ok(false);
        }
        let strip = |i| Strip::new(width, bottom, i);
        let (i, control) = if let Some((i, c)) = drag {
            (i, Some(c))
        } else {
            if !click && !right {
                return Ok(true);
            }
            let i = (0..4).rev().find(|&i| x >= strip(i).x).unwrap();
            let s = strip(i);
            if y < 144 && click {
                self.select_column(i * 3, bus, rate)?;
                return Ok(true);
            }
            let control = if (y - s.pan()).abs() <= 14 {
                Some(Control::Pan)
            } else if (x - s.fader()).abs() <= 26 && (TOP - 12..=s.base() + 12).contains(&y) {
                Some(Control::Volume)
            } else {
                None
            };
            if click {
                t.mixer.drag = control.map(|c| (i, c));
            }
            (i, control)
        };
        let s = strip(i);
        let mut mix = t.project.track_mix(i).unwrap();
        let reset = right && !self.left;
        match control {
            Some(Control::Volume) => {
                mix.volume = if reset {
                    128
                } else {
                    (128. * (s.base() - y) as f32 / (s.base() - TOP) as f32)
                        .round()
                        .clamp(0., 128.) as u8
                }
            }
            Some(Control::Pan) => {
                mix.pan = if reset {
                    0
                } else {
                    (128. * (x - s.mid()) as f32 / s.span() as f32)
                        .round()
                        .clamp(-128., 128.) as i16
                }
            }
            None if click && (bottom - 46..bottom - 12).contains(&y) => {
                let offset = x - s.mid();
                if (-s.span() - 6..-3).contains(&offset) {
                    mix.mute = !mix.mute;
                } else if (3..s.span() + 6).contains(&offset) {
                    mix.solo = !mix.solo;
                }
            }
            None => return Ok(true),
        }
        if t.project.track_mix(i) != Some(mix) {
            t.project.set_track_mix(i, mix).unwrap();
            bus.set_mix(t.mix_settings());
        }
        Ok(true)
    }
}

impl Tracker {
    pub(super) fn mix_settings(&self) -> [TrackMix; 4] {
        std::array::from_fn(|i| self.project.track_mix(i).unwrap())
    }

    pub(super) fn draw_mixer(&self, s: &mut Screen, bottom: i32) {
        let mixes = self.mix_settings();
        let solo = mixes.iter().any(|m| m.solo);
        for (i, track) in self.project.tracks().iter().enumerate() {
            let strip = Strip::new(s.width as i32, bottom, i);
            let Strip { x, w, .. } = strip;
            let mix = mixes[i];
            let mid = strip.mid();
            let base = strip.base();
            let [r, g, b] = track.label.rgb;
            let color = u32::from_be_bytes([0, r, g, b]);
            let accent = if mix.mute || solo && !mix.solo {
                DIM
            } else {
                color
            };
            s.rect(x, 65, w - 3, bottom - 66, PANEL);
            s.rect(
                x,
                65,
                w - 3,
                78,
                if i == self.col / 3 {
                    0x293950
                } else {
                    0x1e2b3c
                },
            );
            s.rect(x, 65, w - 3, 4, color);
            s.text(
                x + 14,
                81,
                &format!("{:02}  {:.14}", i + 1, track.label.name),
                1,
                color,
            );
            let patch = self.project.patch(track.patch).unwrap();
            s.text(
                x + 14,
                103,
                &format!("#{:02} {:.14}", track.patch.index() + 1, patch.name),
                1,
                TEXT,
            );
            s.text(
                x + 14,
                123,
                &format!("> {}", super::routing::name(track.destination.index())),
                1,
                DIM,
            );
            let f = strip.fader();
            let db = if mix.volume == 0 {
                "-inf dB".into()
            } else {
                format!("{:.1} dB", 20. * (mix.volume as f32 / 128.).log10())
            };
            s.text(f - 28, 155, &db, 1, accent);
            s.text(mid + 31, 155, "L  R", 1, DIM);
            s.rect(f - 3, TOP, 6, base - TOP + 2, BG);
            for n in 0..=16 {
                let y = TOP + (base - TOP) * n / 16;
                let len = if n % 4 == 0 { 14 } else { 7 };
                s.rect(f - 10 - len, y, len, 1, DIM);
                s.rect(f + 10, y, len, 1, DIM);
            }
            let y = base - (base - TOP) * mix.volume as i32 / 128;
            s.rect(f - 1, y, 2, base - y, accent);
            s.rect(f - 20, y - 8, 40, 17, 0x40516a);
            s.rect(f - 20, y - 1, 40, 3, accent);
            let scale = |db: f32| TOP + ((base - TOP) as f32 * (-db / 48.).clamp(0., 1.)) as i32;
            for db in [0, -6, -12, -24, -36, -48] {
                s.text(mid - 10, scale(db as f32) - 3, &format!("{db:3}"), 1, DIM);
            }
            for (ch, peak) in self.mixer.peaks[i].iter().enumerate() {
                let left = mid + 26 + ch as i32 * 24;
                let top = scale(20. * peak.log10());
                for y in (TOP..base).step_by(5) {
                    let ink = if y < top {
                        0x26374a
                    } else if y == TOP && *peak >= 1.0 {
                        RED
                    } else if y < scale(-6.) {
                        GOLD
                    } else {
                        GREEN
                    };
                    s.rect(left, y, 18, 4, ink);
                }
            }
            let p = strip.pan();
            let span = strip.span();
            s.text(mid - span, p - 26, "L", 1, DIM);
            s.text(mid + span - 8, p - 26, "R", 1, DIM);
            s.text(mid - 32, p - 26, &format!("PAN {:+4}", mix.pan), 1, TEXT);
            s.rect(mid - span, p - 2, span * 2, 5, BG);
            s.rect(mid, p - 8, 1, 17, DIM);
            let knob = span * mix.pan as i32 / 128;
            s.rect(mid + knob.min(0), p - 1, knob.abs(), 3, accent);
            s.rect(mid + knob - 4, p - 8, 9, 17, accent);
            for (offset, label, on, c) in [
                (-span - 6, "MUTE", mix.mute, RED),
                (3, "SOLO", mix.solo, GOLD),
            ] {
                s.rect(
                    mid + offset,
                    bottom - 46,
                    span + 3,
                    34,
                    if on { c } else { 0x293950 },
                );
                s.text(
                    mid + offset + (span + 3) / 2 - 16,
                    bottom - 33,
                    label,
                    1,
                    if on { BG } else { TEXT },
                );
            }
        }
    }
}
