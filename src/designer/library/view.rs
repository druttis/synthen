use super::*;
use crate::screen::*;

const END: i32 = LEFT as i32;
const LIST: i32 = 108;
const CONTENT: i32 = 138;
const ROW: i32 = 60;
const FOOT: i32 = 40;
const TRACK: i32 = END - 8;
const STAR: i32 = TRACK - 25;
const TABS: [(i32, i32, Filter, &str); 5] = [
    (8, 40, Filter::All, "ALL"),
    (52, 72, Filter::Project, "PROJECT"),
    (128, 62, Filter::Favorites, "FAVS"),
    (194, 70, Filter::Recent, "RECENT"),
    (268, 60, Filter::User, "USER"),
];

pub(super) enum Action {
    Load,
    Save,
    Remove,
    Clear,
}

fn chip(s: &mut Screen, x: i32, y: i32, w: i32, text: &str, active: bool, enabled: bool) {
    s.rect(x, y, w, 26, if active { GREEN } else { 0x233141 });
    let tint = if active {
        BG
    } else if enabled {
        TEXT
    } else {
        DIM
    };
    s.text(x + (w - text.len() as i32 * 8) / 2, y + 9, text, 1, tint);
}

impl Library {
    fn category_height(&self) -> i32 {
        ((self.bounds[1] as i32 - CONTENT - FOOT) / self.categories.len().max(1) as i32)
            .clamp(20, 32)
    }

    fn category_rows(&self) -> usize {
        ((self.bounds[1] as i32 - CONTENT - FOOT) / self.category_height()).max(1) as usize
    }

    pub(super) fn reveal_category(&mut self) {
        let rows = self.category_rows();
        self.first_category = self
            .first_category
            .min(self.categories.len().saturating_sub(rows));
        if let Filter::Category(name) = &self.filter
            && let Ok(i) = self.categories.binary_search(name)
        {
            self.first_category = self.first_category.clamp((i + 1).saturating_sub(rows), i);
        }
    }

    pub(super) fn category_buttons(&self) -> impl Iterator<Item = (i32, i32, Arc<str>)> + '_ {
        let h = self.category_height();
        self.categories
            .iter()
            .skip(self.first_category)
            .take(self.category_rows())
            .enumerate()
            .map(move |(i, name)| (8, CONTENT + i as i32 * h, name.clone()))
    }

    pub(super) fn filter_hit(&self, point: Point) -> Option<Filter> {
        let [x, y] = point.map(|n| n as i32);
        if (104..130).contains(&y) {
            return TABS
                .into_iter()
                .find_map(|(a, w, f, _)| (a..a + w).contains(&x).then_some(f));
        }
        let h = self.category_height();
        self.category_buttons().find_map(|(a, b, name)| {
            ((a..LIST - 6).contains(&x) && (b..b + h - 1).contains(&y))
                .then_some(Filter::Category(name))
        })
    }

    fn footer(&self) -> [(i32, i32, Action, &'static str); 3] {
        [
            (8, 86, Action::Load, "OPEN NODE"),
            (98, 86, Action::Save, "SAVE NODE"),
            (188, 140, Action::Remove, "REMOVE SELECTED"),
        ]
    }

    pub(super) fn action(&self, point: Point) -> Option<Action> {
        let [x, y] = point.map(|n| n as i32);
        if (END - 36..END - 8).contains(&x) && (68..98).contains(&y) && !self.query.is_empty() {
            return Some(Action::Clear);
        }
        let foot = self.bounds[1] as i32 - 33;
        if !(foot..foot + 26).contains(&y) {
            return None;
        }
        self.footer()
            .into_iter()
            .find_map(|(a, w, action, _)| (a..a + w).contains(&x).then_some(action))
    }

    pub(super) fn rows(&self) -> usize {
        ((self.bounds[1] as i32 - CONTENT - FOOT) / ROW).max(1) as usize
    }

    pub(super) fn scroll_panel(&mut self, point: Point, wheel: f32) {
        let step = if wheel > 0. { -1 } else { 1 };
        if self.quick.is_some() {
            self.scroll(step);
        } else if point[0] < LIST as f32
            && (CONTENT..self.bounds[1] as i32 - FOOT).contains(&(point[1] as i32))
            && self.categories.len() > self.category_rows()
        {
            self.first_category = self
                .first_category
                .saturating_add_signed(step)
                .min(self.categories.len() - self.category_rows());
        } else {
            let count = self.rows();
            self.first = self
                .first
                .saturating_add_signed(step)
                .min(self.hits.len().saturating_sub(count));
            self.cursor = self.cursor.clamp(self.first, self.first + count - 1);
        }
    }

    fn quick_origin(&self) -> (i32, i32) {
        (
            self.anchor[0].min(self.bounds[0] - 340.) as i32,
            self.anchor[1].min(self.bounds[1] - 272.) as i32,
        )
    }

    pub(super) fn hit(&self, point: Point) -> Option<usize> {
        let [x, y] = point.map(|n| n as i32);
        let (left, top, end, h, count) = if self.quick.is_some() {
            let (a, b) = self.quick_origin();
            (a, b + 42, a + 322, 34, 6)
        } else {
            (LIST, CONTENT, TRACK - 2, ROW, self.rows())
        };
        if !(left..end).contains(&x) || y < top || (y - top) % h >= h - 3 {
            return None;
        }
        let offset = ((y - top) / h) as usize;
        let index = self.first + offset;
        (offset < count && index < self.hits.len()).then_some(index)
    }

    pub(super) fn star(&self, [x, y]: Point) -> bool {
        x as i32 >= STAR && (y as i32 - CONTENT) % ROW < 28
    }

    pub(in crate::designer) fn draw_details(&self, s: &mut Screen) -> bool {
        if let Some(d) = &self.details {
            d.draw(s, &self.entries[d.index]);
            return true;
        }
        false
    }

    pub(in crate::designer) fn draw(
        &self,
        s: &mut Screen,
        mouse: Point,
        selected: bool,
        idle: bool,
    ) {
        let bottom = s.height as i32 - 208;
        let quick = self.quick.is_some();
        let hover = if idle && !quick {
            self.hit(mouse)
        } else {
            None
        };
        s.rect(0, TOP as i32, END, bottom - TOP as i32, 0x141d2a);
        s.rect(END - 1, TOP as i32, 1, bottom - TOP as i32, 0x354253);
        s.rect(8, 68, END - 16, 30, BG);
        let input = self.open && !quick;
        if input {
            s.rect(8, 96, END - 16, 2, GREEN);
        }
        let (query, active_filter, hits, first, cursor) = if let Some(browse) = &self.quick {
            (
                &browse.query,
                &browse.filter,
                &browse.hits,
                browse.first,
                browse.cursor,
            )
        } else {
            (
                &self.query,
                &self.filter,
                &self.hits,
                self.first,
                self.cursor,
            )
        };
        let first = first.min(hits.len().saturating_sub(self.rows()));
        let start = query.chars().count().saturating_sub(24);
        let text = if !input && query.is_empty() {
            "Search nodes and tags".into()
        } else {
            format!(
                "{}{}",
                query.chars().skip(start).collect::<String>(),
                if input { "_" } else { "" }
            )
        };
        s.text(16, 79, ">", 1, GREEN);
        s.text(32, 79, &text, 1, if input { TEXT } else { DIM });
        s.text(241, 79, &format!("{:>6}", hits.len()), 1, GREEN);
        if !query.is_empty() {
            s.text(309, 79, "X", 1, TEXT);
        }
        for (x, w, filter, label) in TABS {
            chip(s, x, 104, w, label, &filter == active_filter, true);
        }
        let h = self.category_height();
        for (x, y, name) in self.category_buttons() {
            let active = matches!(active_filter, Filter::Category(current) if *current == name);
            if active {
                s.rect(x, y, LIST - x - 6, h - 1, 0x20363c);
                s.rect(x, y, 2, h - 1, GREEN);
            }
            s.text(
                x + 7,
                y + h / 2 - 4,
                &format!("{:.10}", name),
                1,
                if active { GREEN } else { TEXT },
            );
        }
        let count = self.category_rows();
        if self.categories.len() > count {
            let height = count * h as usize;
            let thumb = (height * count / self.categories.len()).max(8);
            let pos = (height - thumb) * self.first_category / (self.categories.len() - count);
            s.rect(LIST - 6, CONTENT, 3, height as i32, BG);
            s.rect(LIST - 6, CONTENT + pos as i32, 3, thumb as i32, DIM);
        }
        let rows = self.rows();
        if hits.is_empty() {
            s.text(LIST + 12, CONTENT + 14, "No matching nodes", 1, DIM);
        }
        for (j, &i) in hits.iter().skip(first).take(rows).enumerate() {
            let index = first + j;
            let e = &self.entries[i];
            let y = CONTENT + j as i32 * ROW;
            s.rect(
                LIST,
                y,
                TRACK - LIST - 2,
                ROW - 3,
                if hover == Some(index) {
                    0x293d53
                } else {
                    PANEL
                },
            );
            if index == cursor {
                s.rect(LIST, y, 3, ROW - 3, GREEN);
            }
            let x = LIST + 7;
            s.rect(x, y + 5, 52, 47, BG);
            if let Some(art) = &e.model.nodes[0].metadata.artwork {
                thumbnail::draw_art(s, art, x + 1, y + 6, 50, 45);
            } else {
                e.thumbnail().draw(s, x + 1, y + 6, 50, 45);
            }
            let text_x = LIST + 66;
            s.text(text_x, y + 14, &format!("{:.16}", e.name), 1, TEXT);
            if e.source == Source::Project {
                s.text(
                    text_x,
                    y + 34,
                    &format!("{:.10} x{}", e.category_name(), e.instances),
                    1,
                    DIM,
                );
            } else {
                s.text(
                    text_x,
                    y + 34,
                    &format!("{:.16}", e.category_name()),
                    1,
                    DIM,
                );
            }
            draw_star(s, STAR + 4, y + 11, e.favorite);
        }
        if hits.len() > rows {
            let height = rows * ROW as usize - 3;
            let thumb = (height * rows / hits.len()).max(12);
            let pos = (height - thumb) * first / (hits.len() - rows);
            s.rect(TRACK, CONTENT, 4, height as i32, BG);
            s.rect(TRACK, CONTENT + pos as i32, 4, thumb as i32, DIM);
        }
        for (x, width, action, title) in self.footer() {
            chip(
                s,
                x,
                bottom - 33,
                width,
                title,
                false,
                selected || matches!(action, Action::Load),
            );
        }
        if quick {
            self.draw_quick(s, mouse);
        } else if let Some(hit) = hover {
            let top = (mouse[1] as i32 - 160).clamp(TOP as i32 + 6, bottom - 378);
            self.entries[self.hits[hit]].preview(s, END + 6, top);
        }
    }

    fn draw_quick(&self, s: &mut Screen, mouse: Point) {
        let (x, y) = self.quick_origin();
        let hover = self.hit(mouse);
        s.rect(x - 4, y - 4, 332, 274, PANEL);
        s.rect(x, y, 322, 36, BG);
        s.text(x + 10, y + 13, &format!("> {:.34}_", self.query), 1, GREEN);
        if self.hits.is_empty() {
            s.text(x + 14, y + 56, "No matching nodes", 1, DIM);
        }
        for (j, &i) in self.hits.iter().skip(self.first).take(6).enumerate() {
            let e = &self.entries[i];
            let b = y + 42 + j as i32 * 34;
            if hover == Some(self.first + j) {
                s.rect(x, b, 322, 31, 0x293d53);
            }
            if self.first + j == self.cursor {
                s.rect(x, b, 3, 31, GREEN);
            }
            s.text(x + 12, b + 12, &format!("{:.23}", e.name), 1, TEXT);
            s.text(
                x + 208,
                b + 12,
                &format!("{:.13}", e.category_name()),
                1,
                DIM,
            );
        }
    }
}

fn draw_star(s: &mut Screen, x: i32, y: i32, favorite: bool) {
    let color = if favorite { GOLD } else { DIM };
    for (dy, (a, w)) in [
        (6, 1),
        (5, 3),
        (5, 3),
        (4, 5),
        (0, 13),
        (1, 11),
        (2, 9),
        (3, 7),
        (3, 7),
        (2, 9),
        (2, 9),
        (1, 11),
    ]
    .into_iter()
    .enumerate()
    {
        let y = y + dy as i32;
        if dy < 9 {
            s.rect(x + a, y, w, 1, color);
        } else {
            let wing = 12 - dy as i32;
            s.rect(x + a, y, wing, 1, color);
            s.rect(x + a + w - wing, y, wing, 1, color);
        }
    }
}

impl Entry {
    fn preview(&self, s: &mut Screen, x: i32, y: i32) {
        s.rect(x, y, 354, 372, PANEL);
        s.text(x + 18, y + 16, &format!("{:.19}", self.name), 2, TEXT);
        s.text(
            x + 18,
            y + 44,
            &format!("{:.11}", self.category_name()),
            1,
            GREEN,
        );
        if self.source == Source::Project {
            s.text(
                x + 112,
                y + 44,
                &format!("{} in project", self.instances),
                1,
                TEXT,
            );
        }
        self.thumbnail().draw(s, x + 14, y + 64, 326, 171);
        let node = &self.model.nodes[0];
        let inputs = node.inputs().iter().filter(|p| p.signal_only()).count();
        let params = node.inputs().len() - inputs;
        let outputs = node.output_count();
        s.text(
            x + 18,
            y + 255,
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
        s.text(x + 18, y + 285, estimate, 1, DIM);
        s.text(
            x + 18,
            y + 310,
            &format!("{:.40}", node.metadata.tags.join(", ")),
            1,
            GOLD,
        );
        s.text(
            x + 18,
            y + 339,
            "Drag to patch    Right-click to edit",
            1,
            GREEN,
        );
    }
}
