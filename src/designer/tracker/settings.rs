use super::{Bus, Designer, Keyboard, TOP};
use crate::{device::OutputRates, screen::*};

const WIDTH: i32 = 1040;
const START: i32 = 230;
const RATE_COLUMNS: usize = 6;
const PER_PAGE: usize = RATE_COLUMNS * 3;
const RANGE_PAGE: usize = 3;

#[derive(Default)]
pub(in crate::designer) struct Settings {
    pub(in crate::designer) open: bool,
    output: OutputRates,
    query: Option<fn() -> OutputRates>,
    stream: Option<u32>,
    page: usize,
    range_page: usize,
}

#[derive(Clone, Copy)]
enum Action {
    Voices(bool),
    Rate(u32),
    Page(usize),
    Ranges(usize),
}

struct Control {
    x: i32,
    y: i32,
    width: i32,
    action: Action,
}
impl Control {
    fn hit(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + 32).contains(&y)
    }
}

fn arrows(
    y: i32,
    page: usize,
    pages: usize,
    action: fn(usize) -> Action,
) -> impl Iterator<Item = Control> {
    [
        page.checked_sub(1).map(|p| Control {
            x: WIDTH - 100,
            y,
            width: 36,
            action: action(p),
        }),
        (page + 1 < pages).then(|| Control {
            x: WIDTH - 56,
            y,
            width: 36,
            action: action(page + 1),
        }),
    ]
    .into_iter()
    .flatten()
}

impl Settings {
    fn range_pages(&self) -> usize {
        if self.output.ranges.iter().any(|(lo, hi)| lo != hi) {
            self.output.ranges.len().div_ceil(RANGE_PAGE)
        } else {
            0
        }
    }
    fn controls(&self, choices: &[u32]) -> impl Iterator<Item = Control> {
        let voices = [true, false]
            .into_iter()
            .enumerate()
            .map(|(i, on)| Control {
                x: START + 84 * i as i32,
                y: 96,
                width: 76,
                action: Action::Voices(on),
            });
        let rates = choices
            .iter()
            .skip(self.page * PER_PAGE)
            .take(PER_PAGE)
            .enumerate()
            .map(|(i, &rate)| Control {
                x: START + 116 * (i % RATE_COLUMNS) as i32,
                y: 186 + 40 * (i / RATE_COLUMNS) as i32,
                width: 108,
                action: Action::Rate(rate),
            });
        voices
            .chain(rates)
            .chain(arrows(
                226,
                self.page,
                choices.len().div_ceil(PER_PAGE),
                Action::Page,
            ))
            .chain(arrows(
                408,
                self.range_page,
                self.range_pages(),
                Action::Ranges,
            ))
    }
}

impl Designer {
    pub(crate) fn set_output_rate(&mut self, rate: Option<u32>) {
        self.settings.stream = rate;
    }

    pub(crate) fn output_rates(&self) -> &OutputRates {
        &self.settings.output
    }

    pub(crate) fn follow_output(&mut self, query: fn() -> OutputRates) {
        self.settings.query = Some(query);
        self.refresh_output();
    }

    pub(super) fn refresh_output(&mut self) {
        if let Some(query) = self.settings.query {
            self.set_output_rates(query());
        }
    }

    pub(crate) fn set_output_rates(&mut self, rates: OutputRates) {
        self.settings.output = rates;
        self.focus_current_rate();
    }

    fn focus_current_rate(&mut self) {
        let rates = self.output_rates();
        let hz = self.song_rate();
        let choices = rates.choices();
        let page = choices.iter().position(|&n| n == hz).unwrap_or(0) / PER_PAGE;
        self.settings.range_page = if self.settings.range_pages() == 0 {
            0
        } else {
            rates
                .ranges
                .iter()
                .position(|&(a, b)| (a..=b).contains(&hz))
                .unwrap_or(0)
                / RANGE_PAGE
        };
        self.settings.page = page;
    }

    pub(super) fn open_settings(&mut self) {
        self.refresh_output();
        self.settings.open = true;
        self.focus_current_rate();
        self.message.clear();
    }

    pub(super) fn settings_click(
        &mut self,
        bus: &Bus,
        rate: u32,
        keys: &mut Keyboard,
    ) -> Result<(), String> {
        let [x, y] = self.mouse.map(|n| n as i32);
        if y < TOP as i32 {
            return self.toolbar_click(bus, rate, keys);
        }
        let x = x - (self.canvas.width as i32 - WIDTH) / 2;
        let choices = self.output_rates().choices();
        let hit = self.settings.controls(&choices).find(|c| c.hit(x, y));
        let Some(control) = hit else {
            return Ok(());
        };
        self.message.clear();
        match control.action {
            Action::Page(p) => self.settings.page = p,
            Action::Ranges(p) => self.settings.range_page = p,
            _ if bus.playing_row().is_some() => {}
            Action::Voices(on) => self.tracker.project.set_voice_management(on),
            Action::Rate(hz) => self.change_sample_rate(hz, bus)?,
        }
        Ok(())
    }

    pub(in crate::designer) fn draw_settings(&self, s: &mut Screen) {
        let w = s.width as i32;
        let x = (w - WIDTH) / 2;
        let bottom = s.height as i32 - 208;
        let settings = &self.settings;
        let rates = &settings.output;
        let choices = rates.choices();
        let hz = self.song_rate();
        let managed = self.tracker.project.voice_management();
        let locked = self.tracker.is_playing();
        self.draw_toolbar(s);
        s.text(16, 43, "SONG SETTINGS", 1, GREEN);
        if locked {
            s.text(176, 43, "Stop playback to change settings", 1, GOLD);
        }

        s.rect(x, 76, WIDTH, 78, PANEL);
        s.text(x + 20, 108, "VOICE MANAGEMENT", 1, TEXT);
        s.text(
            x + START + 190,
            98,
            if managed {
                "New notes can overlap release tails."
            } else {
                "One voice per track."
            },
            1,
            TEXT,
        );
        s.text(
            x + START + 190,
            120,
            "Keyboard and MIDI preview stay polyphonic.",
            1,
            DIM,
        );

        s.rect(x, 166, WIDTH, 152, PANEL);
        s.text(x + 20, 198, "SAMPLE RATE", 1, TEXT);
        s.text(x + 20, 222, "Song and export", 1, DIM);
        if !choices
            .iter()
            .skip(settings.page * PER_PAGE)
            .take(PER_PAGE)
            .any(|&v| v == hz)
        {
            s.text(x + 20, 246, &format!("{hz} Hz"), 1, GREEN);
        }
        if choices.is_empty() {
            s.text(
                x + START,
                198,
                "No supported audio formats reported.",
                1,
                GOLD,
            );
        } else if choices.len() == 1 {
            s.text(
                x + START + 128,
                198,
                "Only rate reported by this device.",
                1,
                DIM,
            );
        }
        let pages = choices.len().div_ceil(PER_PAGE);
        if pages > 1 {
            s.text(
                x + WIDTH - 100,
                202,
                &format!("{} / {pages}", settings.page + 1),
                1,
                DIM,
            );
        }

        s.rect(x, 330, WIDTH, 128, PANEL);
        s.text(x + 20, 350, "OUTPUT DEVICE", 1, DIM);
        s.text(
            x + START,
            350,
            &format!(
                "{:.95}",
                if rates.name.is_empty() {
                    "No device"
                } else {
                    rates.name.as_str()
                }
            ),
            1,
            TEXT,
        );
        s.text(x + 20, 378, "AUDIO STREAM", 1, DIM);
        if let Some(rate) = settings.stream {
            s.text(x + START, 378, &format!("{rate} Hz"), 1, GREEN);
        } else {
            s.text(x + START, 378, "No audio", 1, GOLD);
        }
        if settings.range_pages() > 0 {
            s.text(x + 20, 420, "SUPPORTED RATES (Hz)", 1, DIM);
            for (i, &(low, high)) in rates
                .ranges
                .iter()
                .skip(settings.range_page * RANGE_PAGE)
                .take(RANGE_PAGE)
                .enumerate()
            {
                let label = if low == high {
                    low.to_string()
                } else {
                    format!("{low} - {high}")
                };
                s.text(
                    x + START + 226 * i as i32,
                    420,
                    &label,
                    1,
                    if (low..=high).contains(&hz) {
                        GREEN
                    } else {
                        TEXT
                    },
                );
            }
        } else {
            s.text(x + 20, 420, "OUTPUT MODE", 1, DIM);
            s.text(
                x + START,
                420,
                if settings.stream.is_some() {
                    "Shared audio at song rate"
                } else {
                    "Silent playback"
                },
                1,
                TEXT,
            );
        }
        for c in settings.controls(&choices) {
            let text;
            let (label, on, disabled) = match c.action {
                Action::Voices(v) => (if v { "ON" } else { "OFF" }, managed == v, locked),
                Action::Rate(rate) => {
                    text = format!("{rate} Hz");
                    (text.as_str(), rate == hz, locked)
                }
                Action::Page(p) => (if p < settings.page { "<" } else { ">" }, false, false),
                Action::Ranges(p) => (
                    if p < settings.range_page { "<" } else { ">" },
                    false,
                    false,
                ),
            };
            let bg = match (disabled, on) {
                (true, true) => 0x30445a,
                (false, true) => GREEN,
                _ => 0x233141,
            };
            s.rect(x + c.x, c.y, c.width, 32, bg);
            s.text(
                x + c.x + (c.width - label.len() as i32 * 8) / 2,
                c.y + 12,
                label,
                1,
                if disabled {
                    DIM
                } else if on {
                    BG
                } else {
                    TEXT
                },
            );
        }
        s.rect(0, bottom, w, 28, PANEL);
        if !self.message.is_empty() {
            s.text(16, bottom + 10, &self.message, 1, GOLD);
        } else if rates.ranges.is_empty() {
            s.text(
                16,
                bottom + 10,
                "Offline rates available for export",
                1,
                DIM,
            );
        } else if !rates.supports(hz) {
            s.text(
                16,
                bottom + 10,
                "This song rate is unavailable on the current output device.",
                1,
                GOLD,
            );
        } else {
            s.text(16, bottom + 10, "Settings are saved with the song.", 1, DIM);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::tracker::Tracker;
    fn click(d: &mut Designer, bus: &Bus, x: i32, y: i32) {
        d.mouse = [x as f32, y as f32];
        d.tracker_click(bus, d.song_rate(), &mut Keyboard::default())
            .unwrap();
    }
    fn assert_text(s: &mut Screen, x: i32, y: i32, label: &str, color: u32) {
        let range = (y as usize * s.width)..((y as usize + 8) * s.width);
        let before = s.pixels[range.clone()].to_vec();
        s.text(x, y, label, 1, color);
        assert!(before == s.pixels[range], "Missing {label}");
    }
    // SPEC.md §39.1 – Inställningar per låt
    #[test]
    fn settings_are_per_song_and_locked_while_playing() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        click(&mut d, &bus, 548, 16);
        let x = (W as i32 - WIDTH) / 2 + START;
        assert!(d.settings.open);
        click(&mut d, &bus, x + 84, 96);
        assert!(!d.tracker.project.voice_management());
        click(&mut d, &bus, x + 232, 186);
        assert_eq!(d.song_rate(), 44100);
        click(&mut d, &bus, 166, 16);
        assert!(!d.settings.open);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (p, _) = Tracker::load(&path).unwrap();
        assert_eq!(p.sample_rate(), 44100);
        assert!(!p.voice_management());
        click(&mut d, &bus, 548, 16);
        click(&mut d, &bus, 40, 16);
        assert!(bus.playing_row().is_some());
        click(&mut d, &bus, x, 96);
        click(&mut d, &bus, x, 186);
        assert_eq!(d.song_rate(), 44100);
        assert!(!d.tracker.project.voice_management());
        click(&mut d, &bus, 40, 16);
        click(&mut d, &bus, x, 96);
        assert!(d.tracker.project.voice_management());
    }

    // SPEC.md §39.1 – Inställningar per låt
    #[test]
    fn rates_and_current_stream_fit_at_minimum_size() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        click(&mut d, &bus, 548, 16);
        let x = (W as i32 - WIDTH) / 2;
        let mut s = Screen::new(vec![0.; 640]);
        d.set_output_rates(OutputRates {
            name: "Test device".into(),
            default_rate: Some(48000),
            ranges: vec![(48000, 48000)],
        });
        d.set_output_rate(Some(48000));
        d.draw(&mut s);
        assert_text(&mut s, x + START, 350, "Test device", TEXT);
        assert_text(&mut s, x + START, 378, "48000 Hz", GREEN);
        assert_text(&mut s, x + START + 22, 198, "48000 Hz", BG);
        click(&mut d, &bus, x + START + 116, 186);
        assert_eq!(d.song_rate(), 48000);
        let mut ranges = vec![(8000, 96000)];
        ranges.extend((100001..100026).map(|i| (i, i)));
        d.set_output_rates(OutputRates {
            name: "Wide device".into(),
            default_rate: Some(48000),
            ranges,
        });
        d.set_output_rate(None);
        d.draw(&mut s);
        assert_text(&mut s, x + START, 378, "No audio", GOLD);
        assert_text(&mut s, x + START, 420, "8000 - 96000", GREEN);
        click(&mut d, &bus, x + WIDTH - 38, 420);
        assert_eq!(d.settings.range_page, 1);
        click(&mut d, &bus, x + WIDTH - 38, 238);
        assert_eq!(d.settings.page, 1);
        d.draw(&mut s);
        assert_text(&mut s, x + 20, 246, "48000 Hz", GREEN);
    }
}
