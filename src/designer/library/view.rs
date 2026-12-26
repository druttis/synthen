use super::*;
use crate::{designer::draw::button, screen::*};

impl Library {
    pub(super) fn category_buttons(&self) -> impl Iterator<Item = (i32, i32, &'static str)> + '_ {
        self.categories
            .iter()
            .enumerate()
            .map(|(i, &name)| (750 + (i % 2) as i32 * 180, 104 + (i / 2) as i32 * 38, name))
    }

    pub(super) fn category_hit(&self, [x, y]: Point) -> Option<&'static str> {
        self.category_buttons().find_map(|(a, b, name)| {
            ((a..a + 174).contains(&(x as i32)) && (b..b + 32).contains(&(y as i32)))
                .then_some(name)
        })
    }

    fn origin(&self) -> (i32, i32) {
        if self.quick {
            (
                self.anchor[0].min(self.bounds[0] - 340.) as i32,
                self.anchor[1].min(self.bounds[1] - 252.) as i32,
            )
        } else {
            (16, 104)
        }
    }
    fn cell(&self) -> (usize, i32, i32) {
        if self.quick {
            (1, 326, 34)
        } else if self.list {
            (1, 720, 38)
        } else {
            (3, 240, 114)
        }
    }
    fn page(&self) -> usize {
        let n = if self.quick { 6 } else { 9 };
        self.cursor / n * n
    }
    pub(super) fn hit(&self, [x, y]: Point) -> Option<usize> {
        let (a, b) = self.origin();
        let (cols, w, h) = self.cell();
        let x = x as i32 - a;
        let y = y as i32 - b - if self.quick { 42 } else { 0 };
        if x < 0 || y < 0 || x >= w * cols as i32 || x % w >= w - 4 || y % h >= h - 3 {
            return None;
        }
        let local = (y / h) as usize * cols + (x / w) as usize;
        let index = self.page() + local;
        (local < (if self.quick { 6 } else { 9 }) && index < self.hits.len()).then_some(index)
    }
    pub(super) fn star(&self, [x, y]: Point) -> bool {
        let (_, w, h) = self.cell();
        (x as i32 - 16) % w >= w - 36 && (y as i32 - 104) % h < 31
    }

    pub(in crate::designer) fn draw(&self, s: &mut Screen, mouse: Point, can_save: bool) {
        let (x, y) = self.origin();
        let (cols, w, h) = self.cell();
        if let Some(d) = &self.details {
            d.draw(s, &self.entries[d.index]);
            return;
        }
        let hover = self.hit(mouse);
        if self.quick {
            s.rect(x - 4, y - 4, w + 6, 274, PANEL);
            s.rect(x, y, w - 4, 36, BG);
            s.text(x + 10, y + 13, &format!("> {:.34}_", self.query), 1, GREEN);
        } else {
            s.rect(16, 12, 484, 34, PANEL);
            let input = if self.query.is_empty() {
                "Search nodes, categories and tags"
            } else {
                &self.query
            };
            s.text(26, 25, &format!("> {input}_"), 1, GREEN);
            button(
                s,
                510,
                12,
                94,
                if self.list { "GRID" } else { "LIST" },
                false,
            );
            button(s, 612, 12, 132, "LOAD NODE", false);
            if can_save {
                button(s, 752, 12, 160, "SAVE NODE", false);
            }
            button(s, 996, 12, 108, "ESC CLOSE", false);
            for (i, (filter, name)) in TABS.into_iter().enumerate() {
                button(s, 16 + i as i32 * 140, 60, 134, name, self.filter == filter);
            }
            let label = match self.filter {
                Filter::Factory(name) => format!("FACTORY: {name}  v"),
                _ => "FACTORY CATEGORIES  v".to_owned(),
            };
            button(s, 750, 60, 44, "<", false);
            button(
                s,
                800,
                60,
                254,
                &label,
                self.category_menu || matches!(self.filter, Filter::Factory(_)),
            );
            button(s, 1060, 60, 44, ">", false);
            s.text(
                22,
                463,
                &format!(
                    "{}/{}   Left/Right category  Up/Down browse  Enter insert  * favorite  Right-click edit",
                    usize::from(!self.hits.is_empty()) + self.cursor,
                    self.hits.len()
                ),
                1,
                DIM,
            );
            if self.category_menu && hover.is_none() {
                for (a, b, name) in self.category_buttons() {
                    button(s, a, b, 174, name, self.filter == Filter::Factory(name));
                }
            } else if let Some(&i) = self.hits.get(hover.unwrap_or(self.cursor)) {
                self.entries[i].preview(s);
            }
        }
        let top = y + if self.quick { 42 } else { 0 };
        if self.hits.is_empty() {
            s.text(x + 14, top + 14, "No matching nodes", 1, DIM);
        }
        for (j, &i) in self
            .hits
            .iter()
            .skip(self.page())
            .take(if self.quick { 6 } else { 9 })
            .enumerate()
        {
            let index = self.page() + j;
            let e = &self.entries[i];
            let a = x + (j % cols) as i32 * w;
            let b = top + (j / cols) as i32 * h;
            s.rect(
                a,
                b,
                w - 4,
                h - 3,
                if hover == Some(index) {
                    0x293d53
                } else {
                    PANEL
                },
            );
            if index == self.cursor {
                s.rect(a, b, 3, h - 3, GREEN);
            }
            let title = if e.source == Source::Project {
                let count = format!(" x{}", e.instances);
                format!("{:.*}{count}", 23usize.saturating_sub(count.len()), e.name)
            } else {
                format!("{:.23}", e.name)
            };
            s.text(a + 12, b + 12, &title, 1, TEXT);
            if self.list || self.quick {
                s.text(a + 208, b + 12, e.category, 1, DIM);
            } else {
                if let Some(art) = &e.model.nodes[0].metadata.artwork {
                    thumbnail::draw_art(s, art, a + 8, b + 26, w - 20, h - 36);
                } else {
                    e.thumbnail().draw(s, a + 8, b + 26, w - 20, h - 36);
                }
            }
            if !self.quick {
                s.text(
                    a + w - 28,
                    b + 8,
                    "*",
                    2,
                    if e.favorite { GOLD } else { DIM },
                );
            }
        }
        if self.quick {
            s.text(
                x + 6,
                y + 252,
                &format!(
                    "{:.38}",
                    if self.notice.is_empty() {
                        "Enter insert    Esc cancel"
                    } else {
                        &self.notice
                    }
                ),
                1,
                GOLD,
            );
        } else {
            s.text(22, 490, &format!("{:.130}", self.notice), 1, GOLD);
        }
    }
}

impl Entry {
    fn preview(&self, s: &mut Screen) {
        s.rect(750, 104, 354, 372, PANEL);
        s.text(768, 120, &format!("{:.19}", self.name), 2, TEXT);
        s.text(768, 148, self.category, 1, GREEN);
        if self.source == Source::Project {
            s.text(862, 148, &format!("{} in project", self.instances), 1, TEXT);
        }
        self.thumbnail().draw(s, 764, 168, 326, 171);
        let node = &self.model.nodes[0];
        let params = node.values.len();
        let inputs = (0..params).filter(|&i| node.connectable(i)).count();
        let outputs = node.output_count();
        s.text(
            768,
            359,
            &format!("{inputs} IN    {outputs} OUT    {params} PARAMETERS"),
            1,
            TEXT,
        );
        let estimate = self.estimate.get_or_init(|| {
            self.model
                .graph()
                .and_then(|g| g.estimate())
                .map(|(bytes, work)| format!("~{bytes} B / voice    ~{work} work / sample"))
                .unwrap_or_else(|_| "VM estimate unavailable".into())
        });
        s.text(768, 389, estimate, 1, DIM);
        s.text(
            768,
            414,
            &format!("{:.40}", node.metadata.tags.join(", ")),
            1,
            GOLD,
        );
        s.text(768, 443, "Drag a card into Patch", 1, GREEN);
    }
}
