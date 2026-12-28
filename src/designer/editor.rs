mod help;

use super::{Point, draw::button};
use crate::keyboard::{Input, Keyboard};
use crate::screen::*;
use minifb::Key;
use std::ops::Range;

const LIMIT: usize = 65536;

fn grid(width: usize, height: usize) -> (usize, usize) {
    ((width - 80) / 16, (height - 130) / 22)
}

// SPEC.md §5 – Redigering av kodnoder
#[test]
fn resized_code_area_accepts_clicks_and_keeps_caret_visible() {
    let keys = Keyboard::default();
    let mut editor = Editor::new(None, format!("{}\n", "x".repeat(120)).repeat(50));
    editor.update(&keys, [1672., 951.], true, (1920, 1080));
    assert_eq!(editor.buffer.location(), (40, 100));
    assert_eq!((editor.top, editor.left), (0, 0));
    editor.update(&keys, [0.; 2], false, (W, H));
    assert_eq!(editor.buffer.location(), (40, 100));
    let (cols, rows) = grid(W, H);
    assert!((editor.top..editor.top + rows).contains(&40));
    assert!((editor.left..editor.left + cols).contains(&100));
}

pub(super) enum Action {
    Stay,
    Apply,
    Cancel,
}

// SPEC.md §5 – Redigering av kodnoder
#[test]
fn commands_preserve_text_order_and_ctrl_enter_does_not_repeat() {
    let keys = Keyboard::default();
    let mut editor = Editor::new(None, String::new());
    keys.inject(&[
        Input::Character('a'),
        Input::Key(Key::Backspace, true),
        Input::Key(Key::Backspace, false),
        Input::Character('x'),
        Input::Character(';'),
        Input::Key(Key::LeftCtrl, true),
        Input::Key(Key::Enter, true),
    ]);
    assert!(matches!(
        editor.update(&keys, [0., 0.], false, (W, H)),
        Action::Apply
    ));
    assert_eq!(editor.source(), "x;");
    let repeated = Keyboard::default();
    repeated.inject(&[
        Input::Key(Key::LeftCtrl, true),
        Input::Key(Key::Enter, true),
        Input::Key(Key::Enter, true),
    ]);
    editor.update(&repeated, [0., 0.], false, (W, H));
    assert_eq!(editor.source(), "x;");
}

// SPEC.md §17.4 – Standard Library, §17.6 – Project DSP-editor
#[test]
fn project_dsp_tabs_keep_library_read_only_and_cancel_keeps_original() {
    let keys = Keyboard::default();
    let mut editor = Editor::project("fn original() { return 1; }");
    let source = editor.source();
    editor.update(&keys, [410., 44.], true, (W, H));
    assert!(editor.read_only());
    keys.inject(&[
        Input::Character('a'),
        Input::Key(Key::Delete, true),
        Input::Key(Key::Delete, false),
    ]);
    editor.update(&keys, [0.; 2], false, (W, H));
    assert_eq!(
        editor.buffer.text.iter().collect::<String>(),
        synthen::dsp::STANDARD_LIBRARY
    );
    assert_eq!(editor.source(), source);
    let keys = Keyboard::default();
    editor.update(&keys, [250., 44.], true, (W, H));
    keys.inject(&[Input::Character('x')]);
    editor.update(&keys, [0.; 2], false, (W, H));
    assert_eq!(editor.source(), format!("x{source}"));
    assert!(matches!(
        editor.update(&keys, [760., 44.], true, (W, H)),
        Action::Cancel
    ));
}

// SPEC.md §25 – Gemensam verktygsrad och sidflikar, §33 – Flikverktyg och hjälprader
#[test]
fn dsp_main_toolbar_does_not_trigger_editor_buttons_or_drop_edits() {
    let mut d = super::Designer::default();
    let bus = crate::preview::Bus::new();
    d.toggle_tracker(&bus);
    d.open_dsp();
    assert!(d.code_open() && d.editing());
    let keys = Keyboard::default();
    keys.inject(&[Input::Character('x')]);
    let draft = d.draft.as_mut().unwrap();
    assert!(matches!(
        draft.update(&keys, [900., 22.], true, (W, H)),
        Action::Stay
    ));
    assert!(draft.shows_toolbar());
    d.leave_dsp();
    assert!(!d.code_open() && !d.editing());
    d.open_dsp();
    assert_eq!(d.draft.as_ref().unwrap().source(), "x");
    d.leave_dsp();
    d.clear_dsp();
    d.open_dsp();
    assert_eq!(d.draft.as_ref().unwrap().source(), "");
}

#[derive(Clone)]
struct Buffer {
    text: Vec<char>,
    cursor: usize,
    anchor: usize,
}

impl Buffer {
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn goto(&mut self, pos: usize, extend: bool) {
        self.cursor = pos.min(self.text.len());
        if !extend {
            self.anchor = self.cursor;
        }
    }

    fn location(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor];
        let row = before.iter().filter(|&&c| c == '\n').count();
        let col = before.iter().rev().take_while(|&&c| c != '\n').count();
        (row, col)
    }

    fn position(&self, row: usize, col: usize) -> usize {
        let mut start = 0;
        for (i, line) in self.text.split(|&c| c == '\n').enumerate() {
            if i == row {
                return start + col.min(line.len());
            }
            start += line.len() + 1;
        }
        self.text.len()
    }
}

struct ProjectTabs {
    other: Buffer,
    viewing_library: bool,
}

pub(super) struct Editor {
    project: Option<ProjectTabs>,
    pub id: Option<usize>,
    pub group: Option<(String, usize)>,
    pub error: String,
    buffer: Buffer,
    undo: Vec<Buffer>,
    top: usize,
    left: usize,
    help: Option<help::Help>,
}

impl Editor {
    pub fn new(id: Option<usize>, source: String) -> Self {
        Self {
            project: None,
            id,
            error: String::new(),
            group: None,
            buffer: Buffer {
                text: source.chars().collect(),
                cursor: 0,
                anchor: 0,
            },
            undo: vec![],
            top: 0,
            left: 0,
            help: None,
        }
    }

    pub fn project(source: &str) -> Self {
        let mut editor = Self::new(None, source.to_owned());
        editor.project = Some(ProjectTabs {
            other: Buffer {
                text: synthen::dsp::STANDARD_LIBRARY.chars().collect(),
                cursor: 0,
                anchor: 0,
            },
            viewing_library: false,
        });
        editor
    }

    pub fn is_project(&self) -> bool {
        self.project.is_some()
    }

    pub fn shows_toolbar(&self) -> bool {
        self.is_project() && self.help.is_none()
    }

    fn button_y(&self) -> i32 {
        if self.is_project() { 32 } else { 15 }
    }

    fn read_only(&self) -> bool {
        self.project
            .as_ref()
            .is_some_and(|tabs| tabs.viewing_library)
    }

    pub fn source(&self) -> String {
        let buffer = match &self.project {
            Some(tabs) if tabs.viewing_library => &tabs.other,
            _ => &self.buffer,
        };
        buffer.text.iter().collect()
    }

    fn replace(&mut self, range: Range<usize>, text: &str) {
        let insert = text.replace("\r\n", "\n").replace('\r', "\n");
        let retained = self.buffer.text[..range.start]
            .iter()
            .chain(&self.buffer.text[range.end..])
            .map(|c| c.len_utf8())
            .sum::<usize>();
        if retained + insert.len() > LIMIT {
            self.error = "Source exceeds 64 KiB".into();
            return;
        }
        if self.undo.len() == 64 {
            self.undo.remove(0);
        }
        self.undo.push(self.buffer.clone());
        let next = range.start + insert.chars().count();
        self.buffer.text.splice(range, insert.chars());
        self.buffer.goto(next, false);
        self.error.clear();
    }

    fn clipboard(&mut self, key: Key) -> Result<(), arboard::Error> {
        let mut clipboard = arboard::Clipboard::new()?;
        let selection = self.buffer.selection();
        if key == Key::V {
            self.replace(selection, &clipboard.get_text()?);
        } else if !selection.is_empty() {
            clipboard.set_text(
                self.buffer.text[selection.clone()]
                    .iter()
                    .collect::<String>(),
            )?;
            if key == Key::X {
                self.replace(selection, "");
            }
        }
        Ok(())
    }

    pub fn update(
        &mut self,
        keys: &Keyboard,
        [x, y]: Point,
        clicked: bool,
        size: (usize, usize),
    ) -> Action {
        let (cols, rows) = grid(size.0, size.1);
        let clicked = if let Some(help) = &mut self.help {
            if clicked && help.click([x, y]) {
                self.help = None;
            }
            false
        } else {
            clicked
        };
        let button_y = self.button_y() as f32;
        let button = clicked && (button_y..button_y + 32.).contains(&y);
        if button
            && let Some(tabs) = &mut self.project
            && ((221. ..380.).contains(&x) || (388. ..594.).contains(&x))
            && tabs.viewing_library != (x >= 388.)
        {
            std::mem::swap(&mut self.buffer, &mut tabs.other);
            tabs.viewing_library = !tabs.viewing_library;
            self.top = 0;
            self.left = 0;
        }
        let read_only = self.read_only();
        if button && (608. ..734.).contains(&x) {
            self.help = Some(help::Help::default());
        }
        if button && (744. ..862.).contains(&x) {
            return Action::Cancel;
        }
        let mut apply = button && (872. ..1100.).contains(&x);
        let events = keys.editor_events();
        let mut controls = [keys.down(Key::LeftCtrl), keys.down(Key::RightCtrl)];
        let mut shifts = [keys.down(Key::LeftShift), keys.down(Key::RightShift)];
        let mut altgr = keys.down(Key::RightAlt);
        let mut enter = keys.down(Key::Enter);
        let mut f1 = keys.down(Key::F1);
        let mut esc = keys.down(Key::Escape);
        for event in events {
            let key = match event {
                Input::Character(_) if self.help.is_some() || read_only => continue,
                Input::Character(ch) => {
                    self.replace(self.buffer.selection(), ch.encode_utf8(&mut [0; 4]));
                    continue;
                }
                Input::Key(key, down) => {
                    match key {
                        Key::LeftCtrl => controls[0] = down,
                        Key::RightCtrl => controls[1] = down,
                        Key::RightAlt => altgr = down,
                        Key::LeftShift => shifts[0] = down,
                        Key::RightShift => shifts[1] = down,
                        Key::F1 => {
                            if down && !f1 {
                                self.help = self.help.is_none().then(help::Help::default);
                            }
                            f1 = down;
                            continue;
                        }
                        Key::Escape => {
                            if down && !esc && self.help.take().is_none() {
                                return Action::Cancel;
                            }
                            esc = down;
                            continue;
                        }
                        Key::Enter => {
                            let held = std::mem::replace(&mut enter, down);
                            if controls.contains(&true) && !altgr {
                                apply |= down && !held && self.help.is_none();
                                continue;
                            }
                        }
                        _ => {}
                    }
                    if !down {
                        continue;
                    }
                    if let Some(help) = &mut self.help {
                        help.navigate(key);
                        continue;
                    }
                    key
                }
            };
            let ctrl = controls.contains(&true) && !altgr;
            let shift = shifts.contains(&true);
            if read_only
                && !matches!(
                    key,
                    Key::Left
                        | Key::Right
                        | Key::Up
                        | Key::Down
                        | Key::Home
                        | Key::End
                        | Key::C
                        | Key::A
                )
            {
                continue;
            }
            let b = &mut self.buffer;
            let range = b.selection();
            let pos = b.cursor;
            match key {
                Key::A if ctrl => {
                    b.anchor = 0;
                    b.cursor = b.text.len();
                }
                Key::C | Key::V | Key::X if ctrl => {
                    if let Err(e) = self.clipboard(key) {
                        self.error = e.to_string();
                    }
                }
                Key::Z if ctrl => {
                    if let Some(previous) = self.undo.pop() {
                        self.buffer = previous;
                        self.error.clear();
                    }
                }
                Key::Enter => self.replace(range, "\n"),
                Key::Tab => self.replace(range, "    "),
                Key::Backspace | Key::Delete if !range.is_empty() => self.replace(range, ""),
                Key::Backspace if pos > 0 => self.replace(pos - 1..pos, ""),
                Key::Delete if pos < b.text.len() => self.replace(pos..pos + 1, ""),
                Key::Left => b.goto(pos.saturating_sub(1), shift),
                Key::Right => b.goto(pos + 1, shift),
                Key::Up | Key::Down | Key::Home | Key::End => {
                    let (row, col) = b.location();
                    let next = match key {
                        Key::Up => b.position(row.saturating_sub(1), col),
                        Key::Down => b.position(row + 1, col),
                        Key::Home if ctrl => 0,
                        Key::Home => b.position(row, 0),
                        Key::End if ctrl => b.text.len(),
                        _ => b.position(row, usize::MAX),
                    };
                    b.goto(next, shift);
                }
                _ => {}
            }
        }
        if self.help.is_none()
            && clicked
            && (72. ..(72 + cols * 16) as f32).contains(&x)
            && (71. ..(71 + rows * 22) as f32).contains(&y)
        {
            let pos = self.buffer.position(
                self.top + ((y - 71.) / 22.) as usize,
                self.left + ((x - 72.) / 16.).round() as usize,
            );
            self.buffer.goto(pos, shifts.contains(&true));
        }
        let (row, col) = self.buffer.location();
        self.top = self.top.clamp((row + 1).saturating_sub(rows), row);
        self.left = self.left.clamp((col + 1).saturating_sub(cols), col);
        if apply {
            self.help = None;
            Action::Apply
        } else {
            Action::Stay
        }
    }

    pub fn draw(&self, s: &mut Screen) {
        if let Some(help) = &self.help {
            help.draw(s);
            return;
        }
        let (cols, rows) = grid(s.width, s.height);
        let width = s.width as i32;
        let footer = s.height as i32 - 59;
        let top = if self.is_project() { 32 } else { 0 };
        let y = self.button_y();
        s.rect(0, top, width, 64 - top, PANEL);
        if !self.is_project() {
            s.text(22, 21, "DSP CODE", 2, GREEN);
        }
        let (row, col) = self.buffer.location();
        let name = self
            .id
            .map_or("NEW NODE".into(), |id| format!("NODE #{}", id + 1));
        if self.is_project() {
            s.text(
                20,
                y + 12,
                &format!("LINE {}   COL {}", row + 1, col + 1),
                1,
                TEXT,
            );
            button(s, 221, y, 159, "PROJECT CODE", !self.read_only());
            button(s, 388, y, 206, "STANDARD LIBRARY", self.read_only());
        } else if let Some((label, count)) = &self.group {
            s.text(
                180,
                26,
                &format!("EDIT ALL INSTANCES ({count})  /  {label:.20}"),
                1,
                GOLD,
            );
        } else {
            s.text(
                195,
                26,
                &format!("{name}    /    LINE {}   COL {}", row + 1, col + 1),
                1,
                TEXT,
            );
        }
        button(s, 608, y, 126, "HELP", false);
        button(s, 744, y, 118, "CANCEL", false);
        button(s, 872, y, 228, "APPLY", true);
        let mut start = 0;
        let selected = self.buffer.selection();
        for (i, line) in self.buffer.text.split(|&c| c == '\n').enumerate() {
            if i >= self.top + rows {
                break;
            }
            if i >= self.top {
                let y = 71 + 22 * (i - self.top) as i32;
                if i == row {
                    s.rect(0, y, width, 22, PANEL);
                }
                s.text(
                    12,
                    y + 7,
                    &format!("{:5}", i + 1),
                    1,
                    if i == row { GREEN } else { DIM },
                );
                for (j, &ch) in line.iter().enumerate().skip(self.left).take(cols) {
                    let x = 72 + 16 * (j - self.left) as i32;
                    if selected.contains(&(start + j)) {
                        s.rect(x, y, 16, 22, 0x325381);
                    }
                    let printable = if ch.is_ascii_graphic() || ('\u{a1}'..='\u{ff}').contains(&ch)
                    {
                        ch
                    } else if ch.is_whitespace() {
                        ' '
                    } else {
                        '?'
                    };
                    s.text(
                        x,
                        y + 3,
                        printable.encode_utf8(&mut [0; 4]),
                        2,
                        if ch.is_ascii_digit() { GOLD } else { TEXT },
                    );
                }
            }
            start += line.len() + 1;
        }
        s.rect(
            72 + 16 * (col - self.left) as i32,
            71 + 22 * (row - self.top) as i32,
            2,
            21,
            GREEN,
        );
        s.rect(0, footer, width, 59, PANEL);
        if self.error.is_empty() && self.is_project() {
            let hint = if self.read_only() {
                "Read only. Select and copy a function into Project Code to override it across this song."
            } else {
                "accum float send;    fn pre_sample() { send = 0.125; }    // Once per sample before tracks"
            };
            s.text(
                20,
                footer + 12,
                hint,
                1,
                if self.read_only() { GOLD } else { DIM },
            );
        } else if self.error.is_empty() {
            s.text(
                20,
                footer + 12,
                "in signal;    out value;    value = signal;",
                1,
                DIM,
            );
        } else {
            s.text(20, footer + 12, &self.error, 1, GOLD);
        }
        s.text(
            20,
            footer + 36,
            if self.is_project() {
                "Apply checks all patches. Save the song to keep Project Code. Cancel discards this draft."
            } else {
                "The last applied patch keeps playing.   Up to 16 control/input rows, 6 cable inputs.   Cancel discards this draft."
            },
            1,
            DIM,
        );
    }
}
