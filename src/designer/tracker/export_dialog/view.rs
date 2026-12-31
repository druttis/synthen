use super::*;

const WIDTH: i32 = 856;
const HEIGHT: i32 = 452;
const LEFT: i32 = 24;
const RIGHT: i32 = WIDTH - LEFT;
const FOOT: i32 = 396;
const BLUE: u32 = 0x81b9ff;
const PAGE: usize = 17;
const LINE: usize = ((RIGHT - LEFT) / 8) as usize;

struct Control {
    action: Action,
    x: i32,
    y: i32,
    w: i32,
    text: String,
    active: bool,
    enabled: bool,
}

fn shortened(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        return value.to_owned();
    }
    let n = (max - 3) / 2;
    format!(
        "{}...{}",
        value.chars().take(n).collect::<String>(),
        value.chars().skip(count - n).collect::<String>()
    )
}

fn origin(width: i32, bottom: i32) -> (i32, i32) {
    ((width - WIDTH) / 2, (bottom - HEIGHT) / 2)
}

fn indicator(p: &Progress, ms: u128) -> (i32, i32) {
    let width = RIGHT - LEFT;
    match p.total {
        Some(n) if n > 0 => (0, (width as usize * p.done.min(n) / n) as i32),
        _ => {
            let span = width - 128;
            let tick = ((ms / 2) % (2 * span) as u128) as i32;
            (span - (tick - span).abs(), 128)
        }
    }
}

impl Dialog {
    fn lines(&self) -> Vec<String> {
        let Some(Ok(s) | Err(s)) = &self.result else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        for line in s.lines().chain(
            self.outputs()
                .iter()
                .filter_map(|path| path.to_str())
                .filter(|path| !s.lines().any(|line| line == *path)),
        ) {
            let mut chars = line.chars();
            loop {
                let part = chars.by_ref().take(LINE).collect::<String>();
                if part.is_empty() {
                    break;
                }
                lines.push(part);
            }
        }
        lines
    }
    pub(super) fn pages(&self) -> usize {
        self.lines().len().div_ceil(PAGE).max(1)
    }

    fn controls(&self) -> Vec<Control> {
        use Action::*;
        let mut buttons = Vec::new();
        let mut add = |action, x, y, w, text: &str, active, enabled| {
            buttons.push(Control {
                action,
                x,
                y,
                w,
                text: text.into(),
                active,
                enabled,
            });
        };
        if self.result.is_some() {
            if self.pages() > 1 {
                add(
                    Page(-1),
                    LEFT,
                    FOOT,
                    164,
                    "Föregående",
                    false,
                    self.page > 0,
                );
                add(
                    Page(1),
                    200,
                    FOOT,
                    164,
                    "Nästa",
                    false,
                    self.page + 1 < self.pages(),
                );
            }
            add(Cancel, RIGHT - 168, FOOT, 168, "Stäng", true, true);
        } else if let Some(job) = &self.job {
            add(
                Cancel,
                RIGHT - 168,
                FOOT,
                168,
                "Avbryt",
                false,
                !job.cancel.load(Ordering::Acquire),
            );
        } else {
            let enabled = self.missing.is_none();
            let search = enabled && !self.quick();
            let o = &self.options;
            for (i, (mode, label)) in [
                (super::Mode::Quick, "Snabb ASM"),
                (super::Mode::SmallAsm, "Minsta ASM"),
                (super::Mode::SmallExe, "Minsta EXE + ASM"),
            ]
            .into_iter()
            .enumerate()
            {
                add(
                    Mode(mode),
                    LEFT + 272 * i as i32,
                    54,
                    264,
                    label,
                    mode == o.mode,
                    i == 0 || enabled,
                );
            }
            add(Target, RIGHT - 162, 120, 162, "Välj målfil...", false, true);
            add(Compact(false), 536, 174, 144, "Strict", !o.compact, true);
            add(Compact(true), 688, 174, 144, "Compact", o.compact, true);
            add(
                Inline,
                128,
                174,
                132,
                "Inlining",
                search && o.inline,
                search,
            );
            add(
                Outline,
                268,
                174,
                132,
                "Outlining",
                search && o.outline,
                search,
            );
            let budget = if let Some(value) = &self.budget_edit {
                format!("{value}_")
            } else {
                o.budget.to_string()
            };
            add(
                Budget(-10),
                128,
                218,
                50,
                "-10",
                false,
                search && o.budget > 0,
            );
            add(Budget(-1), 184, 218, 40, "-", false, search && o.budget > 0);
            add(
                Budget(0),
                230,
                218,
                68,
                &budget,
                self.budget_edit.is_some(),
                search,
            );
            add(
                Budget(1),
                304,
                218,
                40,
                "+",
                false,
                search && o.budget < 1000,
            );
            add(
                Budget(10),
                350,
                218,
                50,
                "+10",
                false,
                search && o.budget < 1000,
            );
            add(Browse, 504, 274, 160, "Bläddra...", false, true);
            add(Check, 672, 274, 160, "Kontrollera igen", false, true);
            add(Cancel, RIGHT - 376, FOOT, 152, "Avbryt", false, true);
            add(
                Export,
                RIGHT - 216,
                FOOT,
                216,
                "Exportera",
                true,
                self.enabled(),
            );
        }
        buttons
    }

    pub(super) fn hit(&self, width: i32, bottom: i32, [mx, my]: [f32; 2]) -> Option<Action> {
        let (x, y) = origin(width, bottom);
        self.controls()
            .into_iter()
            .find(|c| {
                c.enabled
                    && (x + c.x..x + c.x + c.w).contains(&(mx as i32))
                    && (y + c.y..y + c.y + 32).contains(&(my as i32))
            })
            .map(|c| c.action)
    }

    fn settings(&self, s: &mut Screen, x: i32, y: i32) {
        s.text(
            x + LEFT,
            y + 99,
            "Båda minimilägena mäter EXE-storlek med Crinkler och kontrollerar ljudet bit för bit.",
            1,
            DIM,
        );
        for (i, path) in self.outputs().iter().enumerate() {
            let path = shortened(&path.display().to_string(), 77);
            s.text(x + LEFT, y + 127 + 16 * i as i32, &path, 1, TEXT);
        }
        s.text(x + LEFT, y + 186, "Optimering", 1, DIM);
        s.text(x + 428, y + 186, "Precision", 1, DIM);
        s.text(x + LEFT, y + 230, "Extraförsök", 1, DIM);
        s.text(
            x + 428,
            y + 220,
            "Compact kan ändra ljudet jämfört med Strict.",
            1,
            if self.options.compact { GOLD } else { DIM },
        );
        s.text(
            x + 428,
            y + 238,
            "0-1000 extra försök efter grundsökningen.",
            1,
            DIM,
        );
        s.rect(x + LEFT, y + 262, RIGHT - LEFT, 1, 0x354253);
        s.text(x + LEFT, y + 277, "Crinkler.exe", 1, BLUE);
        let path = self
            .options
            .crinkler
            .as_deref()
            .map_or_else(|| "PATH".to_owned(), |p| p.display().to_string());
        s.text(x + LEFT, y + 296, &shortened(&path, 58), 1, TEXT);
        if let Some(error) = &self.missing {
            s.text(x + LEFT, y + 324, &shortened(error, LINE), 1, GOLD);
        } else {
            s.text(
                x + LEFT,
                y + 324,
                "NASM, Crinkler och Windows SDK för x86 hittades.",
                1,
                GREEN,
            );
        }
        s.text(x + LEFT, y + 352, &shortened(&self.notice, LINE), 1, GOLD);
    }

    fn running(&self, s: &mut Screen, x: i32, y: i32, job: &Job) {
        let p = &job.progress;
        let elapsed = job.start.elapsed();
        let cancelled = job.cancel.load(Ordering::Acquire);
        let stage = if cancelled { "Avbryter..." } else { &p.stage };
        s.text(x + LEFT, y + 74, &shortened(stage, 40), 2, BLUE);
        if let Some(n) = p.total.filter(|&n| n > 0) {
            let count = format!("{} / {n}", p.done);
            s.text(x + RIGHT - count.len() as i32 * 8, y + 78, &count, 1, TEXT);
        }
        s.rect(x + LEFT, y + 111, RIGHT - LEFT, 12, BG);
        let (offset, span) = indicator(p, elapsed.as_millis());
        s.rect(x + LEFT + offset, y + 111, span, 12, GREEN);
        s.text(x + LEFT, y + 146, &shortened(&p.name, LINE), 1, TEXT);
        let secs = elapsed.as_secs();
        let best = p
            .best
            .map_or_else(|| "-".into(), |size| format!("{size} byte"));
        let fields = [
            ("TID", format!("{:02}:{:02}", secs / 60, secs % 60)),
            ("BYGGEN", p.builds.to_string()),
            ("LJUDTESTER", p.renders.to_string()),
            ("EXTRAFÖRSÖK KVAR", p.remaining.to_string()),
        ];
        for (i, (label, value)) in fields.iter().enumerate() {
            let dx = x + LEFT + i as i32 * 204;
            s.text(dx, y + 195, label, 1, DIM);
            s.text(dx, y + 218, value, 2, TEXT);
        }
        if !self.quick() {
            s.text(x + LEFT, y + 267, "MINSTA VERIFIERADE EXE", 1, DIM);
            s.text(x + LEFT, y + 291, &best, 2, GREEN);
        }
        s.text(
            x + LEFT,
            y + 348,
            &shortened(&self.target.display().to_string(), LINE),
            1,
            DIM,
        );
    }

    pub(in crate::designer::tracker) fn draw(&self, s: &mut Screen, bottom: i32) {
        let (x, y) = origin(s.width as i32, bottom);
        let (title, color) = match &self.result {
            Some(Ok(_)) => ("EXPORT KLAR", GREEN),
            Some(Err(message)) if message == "Avbruten" => ("EXPORT AVBRUTEN", GOLD),
            Some(Err(_)) => ("EXPORT MISSLYCKADES", GOLD),
            None => ("EXPORT", GREEN),
        };
        s.rect(x - 5, y - 5, WIDTH + 10, HEIGHT + 10, BG);
        s.rect(x, y, WIDTH, HEIGHT, PANEL);
        s.rect(x, y, WIDTH, 3, color);
        s.text(x + LEFT, y + 20, title, 2, color);
        s.rect(x + LEFT, y + 379, RIGHT - LEFT, 1, 0x354253);
        if self.result.is_some() {
            for (i, line) in self
                .lines()
                .iter()
                .skip(self.page * PAGE)
                .take(PAGE)
                .enumerate()
            {
                s.text(
                    x + LEFT,
                    y + 59 + i as i32 * 18,
                    line,
                    1,
                    if i == 0 { color } else { TEXT },
                );
            }
            if self.pages() > 1 {
                s.text(
                    x + 400,
                    y + 408,
                    &format!("{} / {}", self.page + 1, self.pages()),
                    1,
                    DIM,
                );
            }
        } else if let Some(job) = &self.job {
            self.running(s, x, y, job);
        } else {
            self.settings(s, x, y);
        }
        for c in self.controls() {
            let (bg, fg) = match (c.enabled, c.active) {
                (false, _) => (BG, 0x718094),
                (true, true) => (GREEN, BG),
                _ => (0x2a3b50, TEXT),
            };
            s.rect(x + c.x, y + c.y, c.w, 32, bg);
            s.text(
                x + c.x + (c.w - c.text.chars().count() as i32 * 8) / 2,
                y + c.y + 12,
                &c.text,
                1,
                fg,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §21.6 – Progress, avbrott och säker publicering
    #[test]
    fn progress_uses_known_total_or_animates_independently_of_budget() {
        let mut p = Progress {
            done: 2,
            remaining: 1000,
            ..Default::default()
        };
        assert_ne!(indicator(&p, 0), indicator(&p, 400));
        p.total = Some(4);
        assert_eq!(indicator(&p, 0), (0, (RIGHT - LEFT) / 2));
        p.remaining = 0;
        assert_eq!(indicator(&p, 400), (0, (RIGHT - LEFT) / 2));
    }

    // SPEC.md §21.1 – Exportdialog med F6, §21.7 – Verifiering mot befintlig packning
    #[test]
    fn unavailable_options_are_visible_but_cannot_be_clicked() {
        let mut dialog = Dialog::new();
        let bottom = H as i32 - 208;
        let (x, y) = origin(W as i32, bottom);
        assert!(x >= 0 && y >= 0 && x + WIDTH <= W as i32 && y + HEIGHT <= bottom);
        for missing in [true, false] {
            dialog.missing = missing.then(|| "Crinkler.exe".into());
            for mode in [Mode::Quick, Mode::SmallAsm, Mode::SmallExe] {
                dialog.options.mode = mode;
                let controls = dialog.controls();
                let mut modes = 0;
                let mut precision = Vec::new();
                for c in controls {
                    assert!(c.x >= 0 && c.x + c.w <= WIDTH && c.y >= 0 && c.y + 32 <= HEIGHT);
                    assert!(c.text.chars().count() * 8 <= c.w as usize);
                    let hit = dialog.hit(
                        W as i32,
                        bottom,
                        [(x + c.x + c.w / 2) as f32, (y + c.y + 16) as f32],
                    );
                    assert_eq!(hit.is_some(), c.enabled);
                    // SPEC.md §37.8 – Automatisk exportprecision
                    assert!(!matches!(c.text.as_str(), "Float32" | "Utökad x87"));
                    match c.action {
                        // SPEC.md §85.1 – Val av precision
                        Action::Compact(compact) => {
                            assert!(c.enabled);
                            assert_eq!(c.active, compact == dialog.options.compact);
                            assert!(
                                matches!(hit, Some(Action::Compact(value)) if value == compact)
                            );
                            precision.push(c.text);
                        }
                        Action::Mode(m) => {
                            modes += 1;
                            assert_eq!(c.enabled, m == Mode::Quick || !missing)
                        }
                        Action::Inline | Action::Outline | Action::Budget(0) => {
                            assert_eq!(c.enabled, !missing && mode != Mode::Quick)
                        }
                        Action::Export => assert_eq!(c.enabled, !missing || mode == Mode::Quick),
                        _ => {}
                    }
                }
                assert_eq!(modes, 3);
                precision.sort();
                assert_eq!(precision, ["Compact", "Strict"]);
            }
        }
    }
}
