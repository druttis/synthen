use super::*;
use crate::{designer::draw::button, keyboard::Input, screen::*};
use std::time::{Duration, Instant};
use synthen::project::{PatternId, Section};

pub(super) const COLORS: [[u8; 3]; 10] = [
    [92, 233, 188],
    [129, 185, 255],
    [246, 196, 97],
    [202, 159, 255],
    [255, 132, 156],
    [255, 163, 105],
    [178, 226, 112],
    [78, 219, 239],
    [242, 153, 225],
    [207, 219, 232],
];

#[derive(Clone, Copy)]
enum Target {
    Track(usize),
    Pattern(PatternId),
    Section(usize),
}
pub(super) struct Click {
    x: i32,
    y: i32,
    at: Instant,
    target: Target,
}

impl Click {
    pub(super) fn track(x: i32, y: i32, id: usize) -> Self {
        Self {
            x,
            y,
            at: Instant::now(),
            target: Target::Track(id),
        }
    }
    pub(super) fn pattern(x: i32, y: i32, id: PatternId) -> Self {
        Self {
            x,
            y,
            at: Instant::now(),
            target: Target::Pattern(id),
        }
    }
    pub(super) fn matches(&self, x: i32, y: i32) -> bool {
        self.at.elapsed() < Duration::from_millis(450)
            && self.x.abs_diff(x) <= 5
            && self.y.abs_diff(y) <= 5
    }
}

pub(super) struct Editor {
    target: Target,
    existing_section: bool,
    title: String,
    context: String,
    text: Vec<char>,
    cursor: usize,
    selected: bool,
    rgb: [u8; 3],
}

fn origin(width: i32, bottom: i32) -> (i32, i32) {
    ((width - 480) / 2, (bottom - 240) / 2)
}
fn ink([r, g, b]: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, r, g, b])
}

impl Tracker {
    pub(super) fn open_section(&mut self, start: usize) {
        if start < self.project.sequence().len() {
            self.label_click = None;
            self.search = None;
            self.open_target(Target::Section(start));
        }
    }

    pub(super) fn open_label(&mut self, click: Click) {
        self.open_target(click.target);
    }

    fn open_target(&mut self, target: Target) {
        let mut existing_section = false;
        let default_label;
        let (label, title, context) = match target {
            Target::Track(i) => {
                let track = &self.project.tracks()[i];
                (
                    &track.label,
                    format!("TRACK {:02}", i + 1),
                    format!("PATCH #{:02}", track.patch.index() + 1),
                )
            }
            Target::Pattern(id) => {
                let count = self
                    .project
                    .sequence()
                    .iter()
                    .filter(|&&other| other == id)
                    .count();
                (
                    &self.project.pattern(id).unwrap().label,
                    format!("PATTERN {:02}", id.index() + 1),
                    format!("{} POSITION{}", count, if count == 1 { "" } else { "S" }),
                )
            }
            Target::Section(start) => {
                let sections = self.project.sections();
                let label = if let Some(section) = sections.iter().find(|s| s.start == start) {
                    existing_section = true;
                    &section.label
                } else {
                    default_label = Label {
                        name: format!("Section {:02}", start + 1),
                        rgb: COLORS[sections.len() % COLORS.len()],
                    };
                    &default_label
                };
                (label, "SECTION".into(), format!("POSITION {start:02X}"))
            }
        };
        let text: Vec<_> = label.name.chars().collect();
        self.label_editor = Some(Editor {
            target,
            existing_section,
            title,
            context,
            cursor: text.len(),
            text,
            selected: true,
            rgb: label.rgb,
        });
    }

    fn apply_label(&mut self) {
        let Some(editor) = &self.label_editor else {
            return;
        };
        let name = editor.text.iter().collect::<String>();
        if name.trim().is_empty() {
            return;
        }
        let label = Label {
            name: name.trim().to_owned(),
            rgb: editor.rgb,
        };
        match editor.target {
            Target::Track(i) => *self.project.track_label_mut(i).unwrap() = label,
            Target::Pattern(id) => *self.project.pattern_label_mut(id).unwrap() = label,
            Target::Section(start) => {
                let collapsed = self
                    .project
                    .sections()
                    .iter()
                    .any(|s| s.start == start && s.collapsed);
                if self
                    .project
                    .set_section(Section {
                        start,
                        label,
                        collapsed,
                    })
                    .is_none()
                {
                    return;
                }
            }
        }
        self.label_editor = None;
    }

    pub(super) fn label_keys(&mut self, keys: &Keyboard) {
        for event in keys.library_events() {
            let Some(editor) = &mut self.label_editor else {
                break;
            };
            match event {
                Input::Key(Key::Escape, true) => self.label_editor = None,
                Input::Key(Key::Enter, true) => self.apply_label(),
                _ => editor.input(event),
            }
        }
    }

    pub(super) fn click_dialog(&mut self, x: i32, y: i32, width: i32, bottom: i32) {
        let (left, top) = origin(width, bottom);
        let (x, y) = (x - left, y - top);
        let Some(editor) = &mut self.label_editor else {
            return;
        };
        if (24..456).contains(&x) && (62..102).contains(&y) {
            editor.selected = false;
            editor.cursor =
                (editor.first() + ((x - 28).max(0) / 16) as usize).min(editor.text.len());
        } else if (24..456).contains(&x) && (128..162).contains(&y) && (x - 24) % 44 < 36 {
            editor.rgb = COLORS[((x - 24) / 44) as usize];
        } else if (186..218).contains(&y) {
            match x {
                24..114 if editor.existing_section => {
                    if let Target::Section(start) = editor.target {
                        self.project.remove_section(start);
                        self.label_editor = None;
                    }
                }
                204..320 => self.label_editor = None,
                332..456 => self.apply_label(),
                _ => {}
            }
        }
    }
}

impl Editor {
    fn first(&self) -> usize {
        self.cursor.saturating_sub(25)
    }
    fn empty(&self) -> bool {
        self.text.iter().all(|c| c.is_whitespace())
    }
    fn input(&mut self, event: Input) {
        if self.selected
            && matches!(
                event,
                Input::Character(_) | Input::Key(Key::Backspace | Key::Delete, true)
            )
        {
            self.text.clear();
            self.cursor = 0;
        }
        match event {
            Input::Character(c) if !c.is_control() => {
                self.text.insert(self.cursor, c);
                self.cursor += 1;
            }
            Input::Key(Key::Backspace, true) if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.cursor);
            }
            Input::Key(Key::Delete, true) if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            Input::Key(Key::Left, true) => {
                self.cursor = if self.selected {
                    0
                } else {
                    self.cursor.saturating_sub(1)
                }
            }
            Input::Key(Key::Right, true) => self.cursor = (self.cursor + 1).min(self.text.len()),
            Input::Key(Key::Home, true) => self.cursor = 0,
            Input::Key(Key::End, true) => self.cursor = self.text.len(),
            Input::Key(Key::Delete | Key::Backspace, true) => {}
            _ => return,
        }
        self.selected = false;
    }

    pub(super) fn draw(&self, s: &mut Screen, bottom: i32) {
        let (x, y) = origin(s.width as i32, bottom);
        let accent = ink(self.rgb);
        s.rect(x - 5, y - 5, 490, 250, 0x080f19);
        s.rect(x, y, 480, 240, PANEL);
        s.rect(x, y, 480, 3, accent);
        s.text(x + 24, y + 21, &self.title, 2, accent);
        s.text(
            x + 456 - 8 * self.context.len() as i32,
            y + 26,
            &self.context,
            1,
            DIM,
        );
        s.text(x + 24, y + 49, "NAME", 1, DIM);
        s.rect(x + 24, y + 62, 432, 40, BG);
        let visible: String = self.text.iter().skip(self.first()).take(25).collect();
        if self.selected {
            s.rect(
                x + 34,
                y + 70,
                visible.chars().count() as i32 * 16 + 4,
                24,
                0x324967,
            );
        } else {
            s.rect(
                x + 36 + (self.cursor - self.first()) as i32 * 16,
                y + 71,
                2,
                22,
                accent,
            );
        }
        s.text(x + 36, y + 74, &visible, 2, TEXT);
        s.text(x + 24, y + 114, "COLOR", 1, DIM);
        for (i, c) in COLORS.iter().enumerate() {
            let left = x + 24 + i as i32 * 44;
            s.rect(left, y + 128, 36, 34, ink(*c));
            if *c == self.rgb {
                s.rect(left + 11, y + 138, 14, 14, BG);
                s.rect(left + 15, y + 142, 6, 6, TEXT);
            }
        }
        if self.existing_section {
            button(s, x + 24, y + 186, 90, "Remove", false);
        }
        if self.empty() {
            s.text(x + 82, y + 49, "Name required", 1, GOLD);
        } else {
            let left = if self.existing_section { 126 } else { 24 };
            s.text(x + left, y + 198, &format!("#{accent:06X}"), 1, accent);
        }
        button(s, x + 204, y + 186, 116, "ESC Cancel", false);
        button(s, x + 332, y + 186, 124, "ENTER Apply", !self.empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_and_confirm(t: &mut Tracker, name: &str, key: Key) {
        let keys = Keyboard::default();
        let mut events: Vec<_> = name.chars().map(Input::Character).collect();
        events.push(Input::Key(key, true));
        keys.inject(&events);
        t.label_keys(&keys);
    }

    // SPEC.md §2 – Sektioner i låtsekvensen
    #[test]
    fn new_section_requires_a_name_and_cancel_discards_the_draft() {
        let mut t = Tracker::default();
        t.open_section(0);
        type_and_confirm(&mut t, "  ", Key::Enter);
        assert!(t.label_editor.is_some());
        assert!(t.project.sections().is_empty());
        type_and_confirm(&mut t, "Intro", Key::Escape);
        assert!(t.label_editor.is_none());
        assert!(t.project.sections().is_empty());
        t.open_section(0);
        let (x, y) = origin(1120, 482);
        t.click_dialog(x + 25 + 3 * 44, y + 132, 1120, 482);
        type_and_confirm(&mut t, "Vers", Key::Enter);
        let section = &t.project.sections()[0];
        assert_eq!(section.start, 0);
        assert_eq!(section.label.name, "Vers");
        assert_eq!(section.label.rgb, COLORS[3]);
    }

    // SPEC.md §2 – Sektioner i låtsekvensen
    #[test]
    fn editing_preserves_folding_and_remove_only_removes_the_selected_header() {
        let mut t = Tracker::default();
        t.arrange(Action::Duplicate);
        let positions = t.project.sequence().to_vec();
        t.open_section(0);
        type_and_confirm(&mut t, "Intro", Key::Enter);
        t.project
            .set_section(Section {
                start: 1,
                label: Label {
                    name: "Solo".into(),
                    rgb: COLORS[1],
                },
                collapsed: true,
            })
            .unwrap();
        let (x, y) = origin(1280, 592);
        t.open_section(1);
        t.click_dialog(x + 25 + 4 * 44, y + 135, 1280, 592);
        type_and_confirm(&mut t, "Refräng", Key::Enter);
        let section = &t.project.sections()[1];
        assert!(section.collapsed);
        assert_eq!(section.label.name, "Refräng");
        assert_eq!(section.label.rgb, COLORS[4]);
        t.open_section(1);
        t.click_dialog(x + 56, y + 202, 1280, 592);
        assert!(t.label_editor.is_none());
        assert_eq!(t.project.sequence(), positions);
        assert_eq!(t.project.sections().len(), 1);
        assert_eq!(t.project.sections()[0].label.name, "Intro");
    }
}
