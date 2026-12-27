use super::*;
use crate::{designer::draw::button, screen::*};

const GRID: i32 = 212;
const TOP_ROW: i32 = 120;
const LINE: i32 = 22;
pub(in crate::designer) const SIDE: i32 = 198;
const SEARCH_TOP: i32 = 102;
const PATCH_TOP: i32 = 142;
const PATCH_ROW: i32 = 27;
const BUTTON_OFFSET: i32 = 182;
const BLUE: u32 = 0x81b9ff;
const RED: u32 = 0xff849c;

#[derive(Clone, Copy)]
enum FileAction {
    Open,
    Save,
    Export,
}

fn file_buttons(width: i32) -> [(FileAction, i32, i32, &'static str); 3] {
    let export = width - 12 - 112;
    let size = ((export - 884 - 16) / 2).min(88);
    let save = export - 8 - size;
    let wide = size >= 80;
    [
        (
            FileAction::Open,
            save - 8 - size,
            size,
            if wide { "OPEN SONG" } else { "OPEN" },
        ),
        (
            FileAction::Save,
            save,
            size,
            if wide { "SAVE SONG" } else { "SAVE" },
        ),
        (FileAction::Export, export, 112, "F6 EXPORT"),
    ]
}

// SPEC.md §7 – NASM-data för en låt
#[test]
fn export_button_is_visible_and_requests_one_dialog() {
    let bus = Bus::new();
    let mut d = Designer::default();
    let mut keys = Keyboard::default();
    let mut screen = Screen::new(vec![0.; 640]);
    d.toggle_tracker(&bus);
    for width in [W, 1280, 1920] {
        screen.resize(width, H);
        d.viewport(width, H, [1., 1.], [0., 0.]);
        for routing in [false, true] {
            d.tracker.routing.open = routing;
            d.draw_tracker(&mut screen);
            let mut end = 876;
            for (action, x, size, label) in file_buttons(width as i32) {
                assert!(x > end && size >= label.len() as i32 * 8);
                end = x + size;
                assert!(end <= width as i32);
                if matches!(action, FileAction::Export) {
                    assert!(label.contains("F6") && label.contains("EXPORT"));
                    assert_eq!(screen.pixels[16 * width + x as usize + 1], GREEN);
                    d.mouse = [(x + size / 2) as f32, 30.];
                    d.tracker_click(&bus, 48000, &mut keys).unwrap();
                    let mut calls = 0;
                    for _ in 0..2 {
                        d.route_tracker_keys(&mut keys, true, &bus, 48000, |_| {
                            calls += 1;
                            Ok(())
                        });
                    }
                    assert_eq!(calls, 1);
                }
            }
        }
    }
}

pub(super) fn filtered(t: &Tracker) -> Vec<usize> {
    let query = t
        .search
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    t.project
        .patches()
        .iter()
        .enumerate()
        .filter_map(|(i, patch)| {
            (query.is_empty()
                || format!("#{:02}", i + 1).contains(&query)
                || patch.name.to_lowercase().contains(&query))
            .then_some(i)
        })
        .collect()
}

pub(super) fn page_size(bottom: i32) -> usize {
    ((bottom - BUTTON_OFFSET - 8 - PATCH_TOP) / PATCH_ROW).max(1) as usize
}

fn visible_patches(t: &Tracker, bottom: i32) -> (Vec<usize>, usize) {
    let matches = filtered(t);
    let first = t
        .patch_scroll
        .min(matches.len().saturating_sub(page_size(bottom)));
    (matches, first)
}

fn draw_patches(s: &mut Screen, t: &Tracker, side: i32, bottom: i32) {
    let patches = t.project.patches();
    let tracks = t.project.tracks();
    let track = t.col / 3;
    let [r, g, b] = tracks[track].label.rgb;
    let color = u32::from_be_bytes([0, r, g, b]);
    let (matches, first) = visible_patches(t, bottom);
    let count = page_size(bottom);
    s.rect(side, 64, SIDE, bottom - 64, PANEL);
    s.text(side + 12, 82, "PATCH POOL", 1, TEXT);
    s.text(side + 100, 82, &format!("{:03}", patches.len()), 1, DIM);
    s.rect(side + 146, 73, 42, 25, 0x28394d);
    s.text(side + 159, 82, &format!("T{}", track + 1), 1, color);
    s.rect(side + 10, SEARCH_TOP, SIDE - 20, 30, BG);
    if let Some(query) = t.rename.as_ref().or(t.search.as_ref()) {
        let text: String = query
            .chars()
            .skip(query.chars().count().saturating_sub(19))
            .collect();
        s.text(side + 18, SEARCH_TOP + 11, &text, 1, TEXT);
        s.rect(
            side + 18 + text.chars().count() as i32 * 8,
            SEARCH_TOP + 8,
            2,
            14,
            color,
        );
        s.rect(side + 10, SEARCH_TOP + 28, SIDE - 20, 2, color);
    } else {
        s.text(side + 18, SEARCH_TOP + 11, "Search name or #", 1, DIM);
    }
    if matches.is_empty() {
        s.text(side + 17, PATCH_TOP + 9, "No matching patches", 1, DIM);
    }
    for (row, &id) in matches.iter().skip(first).take(count).enumerate() {
        let top = PATCH_TOP + row as i32 * PATCH_ROW;
        let selected = t.active == id;
        let uses = t.patch_uses(id);
        s.rect(
            side + 8,
            top,
            SIDE - 18,
            PATCH_ROW - 2,
            if selected { 0x30445a } else { 0x131e2b },
        );
        if selected {
            s.rect(side + 8, top, 3, PATCH_ROW - 2, color);
        }
        let number = format!("{:02}", id + 1);
        let label_width = 15usize.saturating_sub(number.len() + 1);
        s.text(
            side + 16,
            top + 9,
            &number,
            1,
            if selected { color } else { DIM },
        );
        s.text(
            side + 24 + 8 * number.len() as i32,
            top + 9,
            &format!("{:.label_width$}", patches[id].name),
            1,
            if selected { color } else { TEXT },
        );
        s.text(
            side + 138,
            top + 9,
            &format!("x{uses}"),
            1,
            if uses > 0 { BLUE } else { DIM },
        );
        if patches.len() > 1 && t.playing.is_none() {
            s.text(side + 175, top + 9, "X", 1, RED);
        }
    }
    if matches.len() > count {
        let h = count as i32 * PATCH_ROW - 2;
        let thumb = (h * count as i32 / matches.len() as i32).max(8);
        let offset = ((h - thumb) as usize * first / (matches.len() - count)) as i32;
        s.rect(side + 191, PATCH_TOP, 3, h, BG);
        s.rect(side + 191, PATCH_TOP + offset, 3, thumb, DIM);
    }
    for (x, name) in [(side + 10, "New"), (side + 102, "Copy")] {
        let y = bottom - BUTTON_OFFSET;
        if t.playing.is_some() {
            s.text(x + 43 - name.len() as i32 * 4, y + 12, name, 1, DIM);
        } else {
            button(s, x, y, 86, name, false);
        }
    }
    for (i, key) in [
        "F2     Edit patch",
        "F5     Play / stop",
        "F6     Export",
        "ESC    Edit mode",
        "CAPS   Note off",
        "DEL    Clear cell",
        "0-F    Velocity",
        "-/+    Line jump",
    ]
    .iter()
    .enumerate()
    {
        s.text(
            side + 16,
            bottom - 138 + i as i32 * 17,
            key,
            1,
            if i == 0 { BLUE } else { DIM },
        );
    }
}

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

struct Columns {
    visible: std::ops::Range<usize>,
    width: i32,
}

impl Columns {
    fn new(t: &Tracker, width: i32) -> Self {
        let available = (width - GRID - SIDE).max(1);
        let tracks = t.project.tracks().len();
        let count = tracks.min((available / 160).max(1) as usize);
        let selected = t.col / 3;
        // Keep the viewport still until the cursor crosses an edge. Clamp
        // again on resize and when tracks disappear from the right.
        let start = t
            .track_scroll
            .min(selected)
            .max((selected + 1).saturating_sub(count))
            .min(tracks - count);
        Self {
            visible: start..start + count,
            width: available / count as i32,
        }
    }

    fn track(&self, x: i32) -> Option<usize> {
        if x < GRID {
            return None;
        }
        self.visible.clone().nth(((x - GRID) / self.width) as usize)
    }

    fn x(&self, track: usize) -> i32 {
        GRID + (track - self.visible.start) as i32 * self.width
    }

    fn arrows(&self, total: usize) -> [(i32, &'static str, Option<usize>); 2] {
        [
            (160, "<", self.visible.start.checked_sub(1)),
            (
                186,
                ">",
                (self.visible.end < total).then_some(self.visible.end),
            ),
        ]
    }
}

impl Tracker {
    pub(super) fn reveal_track(&mut self, width: i32) {
        self.track_scroll = Columns::new(self, width).visible.start;
    }
}

pub(super) fn header_track(t: &Tracker, width: i32, x: i32, y: i32) -> Option<usize> {
    if t.routing.open || !(65..115).contains(&y) {
        return None;
    }
    Columns::new(t, width).track(x)
}

struct Grid {
    first: usize,
    lines: usize,
    columns: Columns,
}
impl Grid {
    fn new(t: &Tracker, width: i32, bottom: i32) -> Self {
        let lines = ((bottom - TOP_ROW) / LINE).clamp(1, t.project.rows() as i32) as usize;
        let focus = if t.edit {
            t.row
        } else {
            t.visible_play_row().unwrap_or(t.row)
        };
        Self {
            first: focus
                .saturating_sub(lines / 2)
                .min(t.project.rows() - lines),
            lines,
            columns: Columns::new(t, width),
        }
    }
    fn hit(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        if y < TOP_ROW {
            return None;
        }
        let line = ((y - TOP_ROW) / LINE) as usize;
        if line >= self.lines {
            return None;
        }
        let track = self.columns.track(x)?;
        let offset = x - self.columns.x(track) - self.columns.width / 2;
        let field = if offset < 4 {
            0
        } else if offset < 23 {
            1
        } else {
            2
        };
        Some((self.first + line, track * 3 + field))
    }
}

// SPEC.md §2 – Velocity i patterneditorn
#[test]
fn first_pixel_of_low_digit_selects_low_nibble() {
    let g = Grid::new(&Tracker::default(), 1280, 700);
    let x = GRID + g.columns.width / 2;
    assert_eq!(g.hit(x + 22, TOP_ROW), Some((0, 1)));
    assert_eq!(g.hit(x + 23, TOP_ROW), Some((0, 2)));
}

// SPEC.md §2 – Patchpool i trackern
#[test]
fn patch_search_and_header_clicks_use_the_displayed_track_and_match() {
    let mut d = Designer::default();
    let bus = Bus::new();
    d.toggle_tracker(&bus);
    let side = W as i32 - SIDE;
    let bottom = H as i32 - 208;
    let click = |d: &mut Designer, x: i32, y: i32| {
        d.mouse = [x as f32, y as f32];
        d.tracker_click(&bus, 48000, &mut Keyboard::default())
            .unwrap();
    };
    click(&mut d, side + 20, bottom - BUTTON_OFFSET + 10);
    assert_eq!(d.tracker.active, 1);
    let second = d.tracker.project.tracks()[0].patch;
    d.tracker.project.patch_mut(second).unwrap().name = "Mörk bas".into();
    let second_header = Columns::new(&d.tracker, W as i32).x(1) + 14;
    click(&mut d, second_header, 80);
    assert_eq!(d.tracker.col, 3);
    assert_eq!(d.tracker.active, 0);
    click(&mut d, side + 20, SEARCH_TOP + 10);
    for query in ["02", "MÖRK"] {
        *d.tracker.search.as_mut().unwrap() = query.into();
        assert_eq!(filtered(&d.tracker), [1]);
        assert_eq!(d.tracker.project.tracks()[1].patch.index(), 0);
    }
    click(&mut d, side + 20, PATCH_TOP + 8);
    assert!(d.tracker.search.is_none());
    assert_eq!(d.tracker.project.tracks()[1].patch, second);
    click(&mut d, side + 115, bottom - BUTTON_OFFSET + 10);
    assert_eq!(d.tracker.project.tracks()[1].patch.index(), 2);
    assert_eq!(d.tracker.project.tracks()[0].patch, second);
    click(&mut d, 215, 25);
    assert!(bus.playing_row().is_some());
    click(&mut d, GRID + 14, 80);
    assert_eq!(d.tracker.active, 1);
    click(&mut d, side + 20, PATCH_TOP + 8);
    click(&mut d, side + 20, bottom - BUTTON_OFFSET + 10);
    click(&mut d, side + 115, bottom - BUTTON_OFFSET + 10);
    assert_eq!(d.tracker.project.tracks()[0].patch, second);
    assert_eq!(d.tracker.project.patches().len(), 3);
}

// SPEC.md §2 – Patchpool i trackern
#[test]
fn patch_name_and_search_capture_typing_without_recording() {
    use crate::keyboard::Input;
    let mut d = Designer::default();
    let bus = Bus::new();
    let mut keys = Keyboard::default();
    d.toggle_tracker(&bus);
    d.tracker.edit = true;
    d.create_patch(false, &bus, 48000).unwrap();
    let x = (W as i32 - SIDE + 60) as f32;
    d.tracker.search = Some("#02".into());
    d.mouse = [x, (PATCH_TOP + 8) as f32];
    for _ in 0..2 {
        d.tracker_click(&bus, 48000, &mut keys).unwrap();
    }
    assert!(d.tracker.rename.is_some());
    keys.inject(&[
        Input::Key(Key::Z, true),
        Input::Character('Z'),
        Input::Character('å'),
        Input::Key(Key::Enter, true),
        Input::Key(Key::Enter, false),
    ]);
    d.tracker_keys(&mut keys, true, &bus, 48000);
    assert_eq!(d.tracker.project.patches()[1].name, "Zå");
    assert!(!keys.held(49));
    assert_eq!(d.tracker.row, 0);
    d.choose_patch(0, &bus, 48000).unwrap();
    d.mouse = [x, (SEARCH_TOP + 5) as f32];
    d.tracker_click(&bus, 48000, &mut keys).unwrap();
    keys.inject(&[Input::Character('Å'), Input::Key(Key::Enter, true)]);
    d.tracker_keys(&mut keys, true, &bus, 48000);
    assert_eq!(d.tracker.active, 1);
    assert!(d.tracker.search.is_none());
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
#[derive(Clone, Copy, Debug, PartialEq)]
enum Entry {
    Pattern(usize),
    Header { index: usize, end: usize },
}

fn positions(t: &Tracker, bottom: i32) -> impl Iterator<Item = (Entry, i32)> + use<> {
    let len = t.project.sequence().len();
    let sections = t.project.sections();
    let mut rows = Vec::new();
    let mut start = 0;
    for (index, section) in sections.iter().enumerate() {
        rows.extend((start..section.start).map(Entry::Pattern));
        let end = sections.get(index + 1).map_or(len, |s| s.start);
        rows.push(Entry::Header { index, end });
        start = if section.collapsed {
            end
        } else {
            section.start
        };
    }
    rows.extend((start..len).map(Entry::Pattern));
    let count = ((bottom - 202 - TOP_ROW) / 38).max(1) as usize;
    let target = t.browse.unwrap_or(t.position);
    let focus = rows
        .iter()
        .position(|row| match *row {
            Entry::Pattern(pos) => pos == target,
            Entry::Header { index, end } => {
                sections[index].collapsed && (sections[index].start..end).contains(&target)
            }
        })
        .unwrap_or(0);
    let first = focus
        .saturating_sub(count / 2)
        .min(rows.len().saturating_sub(count));
    rows.into_iter()
        .skip(first)
        .take(count)
        .enumerate()
        .map(|(i, row)| (row, TOP_ROW + 38 * i as i32))
}

// SPEC.md §2 – Sektioner i låtsekvensen
#[test]
fn collapsing_sections_preserves_the_play_order_and_selection() {
    let mut d = Designer::default();
    let mut keys = Keyboard::default();
    let bus = Bus::new();
    d.toggle_tracker(&bus);
    d.viewport(1280, 800, [1.; 2], [0.; 2]);
    for _ in 0..15 {
        d.tracker.arrange(Action::Duplicate);
    }
    let order = d.tracker.project.sequence().to_vec();
    let click = |d: &mut Designer, keys: &mut Keyboard, x, y| {
        d.mouse = [x, y];
        d.tracker_click(&bus, 48000, keys).unwrap();
    };
    for pos in (0..16).step_by(2) {
        d.tracker.position = pos;
        click(&mut d, &mut keys, 80., 404.);
        assert!(d.tracker.label_editor.is_some());
        click(&mut d, &mut keys, 780., 375.);
    }
    d.tracker.position = 1;
    click(&mut d, &mut keys, 18., 133.);
    assert_eq!(d.tracker.position, 1);
    assert!(d.tracker.project.sections()[0].collapsed);
    for start in (2..16).step_by(2) {
        d.tracker.project.toggle_section(start);
    }
    d.tracker.play(&d.model, &bus, 48000).unwrap();
    d.tracker_keys(&mut keys, true, &bus, 48000);
    let mut transport = crate::preview::Transport::default();
    let mut live = d.model.build(48000).unwrap();
    // At 125 BPM and four rows per beat, each row spans 5760 frames.
    let mut buffer = vec![0f32; 5760 * 2];
    for row in 0..7 {
        d.tracker.select_relative(1);
        bus.render_with_transport(&mut live, &mut buffer, 2, &mut transport);
        d.tracker_keys(&mut keys, true, &bus, 48000);
        assert_eq!(bus.playing_row(), Some(row));
    }
    assert!(
        positions(&d.tracker, 482)
            .any(|(entry, _)| matches!(entry, Entry::Header { index: 7, .. }))
    );
    assert_eq!(d.tracker.position, 0);
    assert_eq!(bus.playing_row(), Some(6));
    assert_eq!(order, d.tracker.project.sequence());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.json");
    d.tracker.save(&path, &d.model).unwrap();
    let p = Tracker::load(&path).unwrap().0;
    assert_eq!(p.sections().len(), 8);
    assert!(p.sections().iter().all(|section| section.collapsed));
    assert_eq!(order, p.sequence());
}

fn draw_header(s: &mut Screen, t: &Tracker, y: i32, index: usize, end: usize) {
    let section = &t.project.sections()[index];
    let span = section.start..end;
    let selected = span.contains(&t.position);
    let live = t
        .playing
        .is_some_and(|row| span.contains(&(row / t.project.rows())));
    let [r, g, b] = section.label.rgb;
    let color = u32::from_be_bytes([0, r, g, b]);
    s.rect(6, y, 146, 36, if selected { 0x30445a } else { 0x233141 });
    s.rect(6, y, 26, 36, color);
    s.text(11, y + 10, if section.collapsed { "+" } else { "-" }, 2, BG);
    s.text(38, y + 6, &format!("{:.14}", section.label.name), 1, color);
    let pos = if selected { t.position } else { section.start };
    s.text(
        38,
        y + 21,
        &format!("{pos:02X}  {} pos", span.len()),
        1,
        if live { GREEN } else { DIM },
    );
    if live {
        s.text(138, y + 21, ">", 1, GREEN);
    }
}

impl Designer {
    pub(in crate::designer) fn tracker_click(
        &mut self,
        bus: &Bus,
        rate: u32,
        keys: &mut Keyboard,
    ) -> Result<(), String> {
        if self.tracker.export_dialog.is_some() {
            self.export_click(keys);
            return Ok(());
        }
        if self.tracker.track_menu.is_some() {
            return self.click_track_menu(bus, rate);
        }
        let [x, y] = self.mouse.map(|a| a as i32);
        self.message.clear();
        let t = &mut self.tracker;
        let bottom = self.canvas.bottom as i32;
        let width = self.canvas.width as i32;
        if t.remove_patch.is_some() {
            return self.click_remove(x, y, width, bottom, bus, rate);
        }
        if t.shortening.is_some() {
            t.click_shortening(x, y, width, bottom, bus);
            return Ok(());
        }
        if t.label_editor.is_some() {
            t.click_dialog(x, y, width, bottom);
            return Ok(());
        }
        if let Some(first) = t.label_click.take()
            && first.matches(x, y)
        {
            t.open_label(first);
            return Ok(());
        }
        let side = width - SIDE;
        let local = x - side;
        t.rename = None;
        let last = t.last_patch_click.take();
        if (10..SIDE - 10).contains(&local) && (SEARCH_TOP..SEARCH_TOP + 30).contains(&y) {
            t.search.get_or_insert_with(String::new);
            return Ok(());
        }
        let patch = if (8..SIDE - 10).contains(&local)
            && (PATCH_TOP..PATCH_TOP + PATCH_ROW * page_size(bottom) as i32).contains(&y)
            && (y - PATCH_TOP) % PATCH_ROW < PATCH_ROW - 2
        {
            let (matches, first) = visible_patches(t, bottom);
            matches
                .get(first + ((y - PATCH_TOP) / PATCH_ROW) as usize)
                .copied()
        } else {
            None
        };
        t.search = None;
        let buttons = bottom - BUTTON_OFFSET..bottom - BUTTON_OFFSET + 32;
        let copy = buttons.contains(&y) && (102..188).contains(&local);
        let new = buttons.contains(&y) && (10..96).contains(&local);
        if patch.is_some() || new || copy {
            if bus.playing_row().is_some() {
                self.message = "Stop playback to change patches".into();
                return Ok(());
            }
            if let Some(id) = patch {
                if local >= 168 && t.instruments.len() > 1 {
                    t.remove_patch = Some(id);
                    return Ok(());
                }
                // The first click may clear a filter and move the row.
                let row = (y - PATCH_TOP) / PATCH_ROW;
                if last.is_some_and(|(previous, line, at)| {
                    previous == t.active && line == row && at.elapsed().as_millis() < 450
                }) {
                    t.rename = Some(String::new());
                } else {
                    self.choose_patch(id, bus, rate)?;
                    self.tracker.last_patch_click = Some((id, row, std::time::Instant::now()));
                }
                return Ok(());
            }
            return self.create_patch(copy, bus, rate);
        }
        if (15..47).contains(&y) {
            match x {
                190..292 => t.play(&self.model, bus, rate)?,
                304..406 => t.edit = !t.edit,
                420..876 => t.click_timing(x, bus),
                _ => {
                    for (action, left, size, _) in file_buttons(width) {
                        if (left..left + size).contains(&x) {
                            match action {
                                FileAction::Export => t.export_requested = true,
                                FileAction::Open | FileAction::Save => {
                                    keys.reset();
                                    self.song_file(matches!(action, FileAction::Save), bus, rate)?;
                                }
                            }
                            break;
                        }
                    }
                }
            }
        } else if (0..158).contains(&x) {
            if (6..152).contains(&x) && (bottom - 54..bottom - 22).contains(&y) {
                if bus.playing_row().is_none() {
                    let enabled = !t.project.voice_management();
                    t.project.set_voice_management(enabled);
                    self.message = if enabled {
                        "Voice Management ON / New notes can overlap release tails"
                    } else {
                        "Voice Management OFF / One voice per track / Keyboard and MIDI stay polyphonic"
                    }
                    .into();
                }
            } else if (6..152).contains(&x) && (bottom - 202..bottom - 170).contains(&y) {
                t.open_section(t.position);
            } else if let Some((entry, _)) =
                positions(t, bottom).find(|&(_, top)| (top..top + 36).contains(&y))
            {
                match entry {
                    Entry::Pattern(pos) => {
                        t.browse = None;
                        t.position = pos;
                        t.label_click =
                            Some(labels::Click::pattern(x, y, t.project.sequence()[pos]));
                    }
                    Entry::Header { index, .. } => {
                        let start = t.project.sections()[index].start;
                        if x < 32 {
                            t.project.toggle_section(start);
                        } else {
                            t.open_section(start);
                        }
                    }
                }
            } else if let Some((action, _, _, _)) = controls(bottom).find(|&(_, _, left, top)| {
                (left..left + 74).contains(&x) && (top..top + 32).contains(&y)
            }) {
                if bus.playing_row().is_some() {
                    self.message = "Stop playback to rearrange".into();
                } else {
                    t.arrange(action);
                }
            }
        } else if !t.routing.open {
            let grid = Grid::new(t, width, bottom);
            if let Some(track) = header_track(t, width, x, y) {
                self.select_column(track * 3, bus, rate)?;
                self.tracker.label_click = Some(labels::Click::track(x, y, track));
            } else if (65..91).contains(&y) {
                for (left, _, target) in grid.columns.arrows(t.project.tracks().len()) {
                    if (left..left + 24).contains(&x)
                        && let Some(track) = target
                    {
                        let col = track * 3 + t.col % 3;
                        return self.select_column(col, bus, rate);
                    }
                }
            } else if let Some((row, col)) = grid.hit(x, y) {
                self.select_column(col, bus, rate)?;
                self.tracker.row = row;
            }
        }
        Ok(())
    }

    pub(in crate::designer) fn draw_tracker(&self, s: &mut Screen) {
        let t = &self.tracker;
        let w = s.width as i32;
        let bottom = s.height as i32 - 208;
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
        t.draw_timing(s);
        for (action, x, size, label) in file_buttons(w) {
            button(s, x, 15, size, label, matches!(action, FileAction::Export));
        }
        s.rect(0, 64, 158, bottom - 64, PANEL);
        s.text(15, 86, "SEQUENCE", 1, DIM);
        let seq = t.project.sequence();
        s.text(101, 86, &format!("{:03}", seq.len()), 1, TEXT);
        let mut counts = vec![0; t.project.patterns().len()];
        for id in seq {
            counts[id.index()] += 1;
        }
        button(s, 6, bottom - 202, 146, "Section", false);
        for (entry, y) in positions(t, bottom) {
            let pos = match entry {
                Entry::Pattern(pos) => pos,
                Entry::Header { index, end } => {
                    draw_header(s, t, y, index, end);
                    continue;
                }
            };
            let id = seq[pos];
            let label = &t.project.pattern(id).unwrap().label;
            let [r, g, b] = label.rgb;
            let color = u32::from_be_bytes([0, r, g, b]);
            let live = t.playing.is_some_and(|row| row / t.project.rows() == pos);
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
        let managed = t.project.voice_management();
        if let Some(r) = t.playing {
            s.text(
                10,
                bottom - 43,
                &format!(
                    "PLAY {:02X} : {:02X}",
                    r / t.project.rows(),
                    r % t.project.rows()
                ),
                1,
                GREEN,
            );
            let capacity = t.voices_per_track() * t.project.tracks().len();
            let mode = if managed { "POLY" } else { "MONO" };
            s.text(
                10,
                bottom - 22,
                &format!("{mode} {:02}/{capacity}", t.voices),
                1,
                DIM,
            );
        } else {
            let label = if managed {
                "VOICE MGMT ON"
            } else {
                "VOICE MGMT OFF"
            };
            button(s, 6, bottom - 54, 146, label, managed);
            s.text(10, bottom - 15, "STOPPED", 1, GREEN);
        }
        draw_patches(s, t, side, bottom);
        if t.routing.open {
            t.draw_routing(s, bottom);
        } else {
            draw_grid(s, t, side, bottom, accent);
        }
        s.rect(0, bottom, w, 28, PANEL);
        s.text(
            16,
            bottom + 10,
            &format!(
                "TR {:02} > {}",
                t.col / 3 + 1,
                routing::name(t.project.tracks()[t.col / 3].destination.index())
            ),
            1,
            GREEN,
        );
        s.rect(160, bottom + 2, 138, 24, 0x293950);
        s.text(
            176,
            bottom + 10,
            if t.routing.open {
                "F4  BACK"
            } else {
                "F4  FX ROUTING"
            },
            1,
            GREEN,
        );
        let navigation = format!(
            "Arrows move / PgUp PgDn {} rows / Double-click labels / Right-click track / F2 instrument / F12 panic",
            4 * t.project.rows_per_beat()
        );
        let hint = if t.rename.is_some() {
            "Type a new patch name   /   Enter save   /   Esc cancel"
        } else if t.search.is_some() && self.message.is_empty() {
            "Search by name or number   /   Enter assign first match   /   Esc cancel"
        } else if self.message.is_empty() {
            if t.routing.open {
                if playing {
                    "Edit FX while playing   /   Stop playback to change routing"
                } else {
                    "Click a destination to route   /   Right-click for previous   /   + FX adds a lane"
                }
            } else {
                &navigation
            }
        } else {
            &self.message
        };
        s.text(
            310,
            bottom + 10,
            hint,
            1,
            if self.message.is_empty() { DIM } else { GOLD },
        );
        if let Some(editor) = &t.label_editor {
            editor.draw(s, bottom);
        }
        if let Some(dialog) = &t.shortening {
            dialog.draw(s, bottom);
        }
        t.draw_remove(s, w, bottom);
        t.draw_track_menu(s, w, bottom);
        if let Some(dialog) = &t.export_dialog {
            dialog.draw(s, bottom);
        }
    }
}

// SPEC.md §2 – Lägg till och ta bort tracks, Namn och färger i trackern
#[test]
fn scrolled_header_cells_and_labels_target_the_same_track() {
    use crate::keyboard::Input;
    let mut d = Designer::default();
    let bus = Bus::new();
    d.toggle_tracker(&bus);
    d.viewport(1280, 800, [1.; 2], [0.; 2]);
    let mut keys = Keyboard::default();
    let original = d.tracker.project.tracks()[0].clone();
    for _ in 0..3 {
        d.tracker.project.add_track(original.clone()).unwrap();
    }
    let click = |d: &mut Designer, x: i32, y: i32| {
        d.mouse = [x as f32, y as f32];
        d.tracker_click(&bus, 48000, &mut Keyboard::default())
            .unwrap();
    };
    let last = d.tracker.project.tracks().len() - 1;
    for _ in 0..=last {
        if Columns::new(&d.tracker, 1280).visible.contains(&last) {
            break;
        }
        click(&mut d, 198, 76);
    }
    let columns = Columns::new(&d.tracker, 1280);
    assert!(columns.visible.contains(&last));
    let x = columns.x(last) + columns.width / 2;
    assert_eq!(header_track(&d.tracker, 1280, x, 80), Some(last));
    assert_eq!(header_track(&d.tracker, 1280, 1280 - SIDE, 80), None);
    click(&mut d, x + 23, TOP_ROW + LINE);
    assert_eq!((d.tracker.row, d.tracker.col), (1, last * 3 + 2));
    click(&mut d, x, 80);
    click(&mut d, x, 80);
    assert!(d.tracker.label_editor.is_some());
    click(&mut d, 544, 320);
    keys.inject(&[Input::Character('Z'), Input::Key(Key::Enter, true)]);
    d.tracker_keys(&mut keys, true, &bus, 48000);
    assert_eq!(d.tracker.project.tracks()[last].label.name, "Z");
    assert_eq!(
        d.tracker.project.tracks()[last].label.rgb,
        labels::COLORS[2]
    );
    assert_eq!(
        d.tracker.project.tracks()[0].label.name,
        original.label.name
    );
    let mut screen = Screen::new(vec![0.; 640]);
    screen.resize(1280, 800);
    d.draw_tracker(&mut screen);
    let [r, g, b] = labels::COLORS[2];
    assert_eq!(
        screen.pixels[65 * 1280 + x as usize],
        u32::from_be_bytes([0, r, g, b])
    );
    click(&mut d, 172, 76);
    assert!(Columns::new(&d.tracker, 1280).visible.start < columns.visible.start);
}

// SPEC.md §2 – Lägg till och ta bort tracks
#[test]
fn resize_keeps_last_track_visible_and_single_track_owns_whole_grid() {
    let mut t = Tracker::default();
    let track = t.project.tracks()[0].clone();
    for _ in 0..8 {
        t.project.add_track(track.clone()).unwrap();
    }
    let last = t.project.tracks().len() - 1;
    t.col = last * 3;
    t.reveal_track(1920);
    for w in [1120, 1280, 1920, 2560] {
        let grid = Grid::new(&t, w, 560);
        assert!(grid.columns.visible.contains(&last));
        let x = grid.columns.x(last) + 10;
        assert_eq!(grid.hit(x, TOP_ROW), Some((0, last * 3)));
    }
    for i in (1..=last).rev() {
        t.project.remove_track(i).unwrap();
    }
    t.col = 0;
    let grid = Grid::new(&t, 1120, 560);
    assert_eq!(grid.hit(1120 - SIDE - 1, TOP_ROW), Some((0, 2)));
    assert_eq!(grid.hit(1120 - SIDE, TOP_ROW), None);
}

// SPEC.md §2 – Patchborttagning
#[test]
fn remove_patch_confirms_without_assigning_and_remaps_graphs() {
    use crate::keyboard::Input;
    let mut d = Designer::default();
    let bus = Bus::new();
    d.toggle_tracker(&bus);
    d.create_patch(false, &bus, 48000).unwrap();
    d.create_patch(false, &bus, 48000).unwrap();
    let active = d.tracker.project.patch_id(2).unwrap();
    d.tracker.project.patch_mut(active).unwrap().name = "Lead".into();
    let remove = |d: &mut Designer, row: usize, key: Key| {
        let mut keys = Keyboard::default();
        d.mouse = [
            (W as i32 - SIDE + 176) as f32,
            (PATCH_TOP + row as i32 * PATCH_ROW + 9) as f32,
        ];
        d.tracker_click(&bus, 48000, &mut keys).unwrap();
        assert_eq!(d.tracker.remove_patch, Some(row));
        assert_eq!(d.tracker.project.patches()[d.tracker.active].name, "Lead");
        keys.inject(&[Input::Key(key, true)]);
        d.tracker_keys(&mut keys, true, &bus, 48000);
        assert!(d.tracker.remove_patch.is_none());
    };
    remove(&mut d, 0, Key::Escape);
    assert_eq!(d.tracker.instruments.len(), 3);
    remove(&mut d, 0, Key::Enter);
    assert_eq!(d.tracker.active, 1);
    assert_eq!(d.tracker.project.tracks()[0].patch.index(), 1);
    remove(&mut d, 1, Key::Enter);
    assert_eq!(d.tracker.active, 0);
    assert_eq!(d.tracker.instruments.len(), 1);
    assert!(d.tracker.instruments[0].is_none());
    assert!(
        d.tracker
            .project
            .tracks()
            .iter()
            .all(|track| track.patch.index() == 0)
    );
    assert!(d.delete_patch(0, &bus, 48000).is_err());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("removed.json");
    d.tracker.save(&path, &d.model).unwrap();
    let (project, graphs) = Tracker::load(&path).unwrap();
    assert_eq!(project.patches().len(), 1);
    assert_eq!(graphs, [d.model]);
}

fn draw_grid(s: &mut Screen, t: &Tracker, side: i32, bottom: i32, accent: u32) {
    let g = Grid::new(t, side + SIDE, bottom);
    let columns = &g.columns;
    let tracks = t.project.tracks();
    let scrolling = columns.visible.len() < tracks.len();
    if scrolling {
        for (x, label, target) in columns.arrows(tracks.len()) {
            s.rect(x, 65, 24, 26, PANEL);
            s.text(
                x + 8,
                74,
                label,
                1,
                if target.is_some() { GREEN } else { DIM },
            );
        }
    }
    s.text(172, if scrolling { 98 } else { 87 }, "ROW", 1, DIM);
    for i in columns.visible.clone() {
        let track = &tracks[i];
        let [r, gc, b] = track.label.rgb;
        let color = u32::from_be_bytes([0, r, gc, b]);
        let x = columns.x(i);
        s.rect(
            x,
            65,
            columns.width - 2,
            50,
            if i == t.col / 3 { 0x28394d } else { PANEL },
        );
        s.rect(x, 65, columns.width - 2, 3, color);
        let patch = format!("#{:02}", track.patch.index() + 1);
        let patch_x = x + columns.width - 14 - 8 * patch.len() as i32;
        let chars = ((patch_x - x - 20) / 8).clamp(1, 14) as usize;
        s.text(
            x + 12,
            77,
            &format!("{:.chars$}", track.label.name),
            1,
            color,
        );
        s.text(
            patch_x,
            77,
            &patch,
            1,
            if i == t.col / 3 { color } else { DIM },
        );
        s.text(x + columns.width / 2 - 56, 98, "NOTE    VEL", 1, DIM);
    }
    for j in 0..g.lines {
        let row = g.first + j;
        let y = TOP_ROW + j as i32 * LINE;
        let live = t.visible_play_row() == Some(row);
        let current = t.row == row;
        let beat = row.is_multiple_of(t.project.rows_per_beat() as usize);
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
        for i in columns.visible.clone() {
            let cell = t.cell(i, row);
            let x = columns.x(i);
            let mid = x + columns.width / 2;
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
}
