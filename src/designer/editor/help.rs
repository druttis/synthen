use super::{Key, Point, button};
use crate::screen::{DIM, GOLD, GREEN, PANEL, Screen, TEXT};
use std::sync::LazyLock;

const REFERENCE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/dsp.md"));
const MENU: i32 = 76;
const ROW: i32 = 23;
const BODY: i32 = 75;
const LINE: i32 = 21;
const CODE: u32 = 0x172637;

struct Topic {
    title: String,
    lines: Vec<String>,
}

static TOPICS: LazyLock<Vec<Topic>> = LazyLock::new(|| {
    REFERENCE
        .replace("\r\n", "\n")
        .split("\n## ")
        .skip(1)
        .map(|section| {
            let mut lines = section.trim_end().lines();
            let title = lines.next().unwrap().trim().to_owned();
            let lines = lines
                .skip_while(|line| line.trim().is_empty())
                .map(str::to_owned)
                .collect();
            Topic { title, lines }
        })
        .collect()
});

#[derive(Default)]
pub(super) struct Help {
    selected: usize,
    notice: &'static str,
}

impl Help {
    fn select(&mut self, i: usize) {
        self.selected = i % TOPICS.len();
        self.notice = "";
    }

    fn example(&self, i: usize) -> Option<String> {
        let lines = &TOPICS[self.selected].lines;
        if lines.get(i)?.trim() != "~~~rust" {
            return None;
        }
        let rest = &lines[i + 1..];
        let end = rest.iter().position(|line| line.trim() == "~~~")?;
        Some(rest[..end].join("\n"))
    }

    pub(super) fn click(&mut self, [x, y]: Point) -> bool {
        if (936. ..1100.).contains(&x) && (15. ..47.).contains(&y) {
            return true;
        }
        if (12. ..230.).contains(&x) && y >= MENU as f32 {
            let i = ((y as i32 - MENU) / ROW) as usize;
            if i < TOPICS.len() {
                self.select(i);
            }
        }
        if (984. ..1096.).contains(&x)
            && y >= BODY as f32
            && let Some(code) = self.example(((y as i32 - BODY) / LINE) as usize)
        {
            self.notice = match arboard::Clipboard::new().and_then(|mut c| c.set_text(code)) {
                Ok(()) => "Koden kopierades",
                Err(_) => "Kunde inte kopiera till urklipp",
            };
        }
        false
    }
    pub(super) fn navigate(&mut self, key: Key) {
        match key {
            Key::Down | Key::Right => self.select(self.selected + 1),
            Key::Up | Key::Left => self.select(self.selected + TOPICS.len() - 1),
            _ => {}
        }
    }

    pub(super) fn draw(&self, s: &mut Screen) {
        let topic = &TOPICS[self.selected];
        s.rect(0, 0, s.width as i32, 62, PANEL);
        s.text(22, 22, "DSP CODE", 2, GREEN);
        s.text(266, 22, &topic.title, 2, TEXT);
        button(s, 936, 15, 164, "ESC  TILLBAKA", false);
        let footer = s.height as i32 - 35;
        s.rect(0, 62, 244, footer - 62, 0x131d29);
        for (i, t) in TOPICS.iter().enumerate() {
            let y = MENU + i as i32 * ROW;
            let selected = i == self.selected;
            if selected {
                s.rect(12, y, 218, ROW, 0x243b48);
                s.rect(12, y, 3, ROW, GREEN);
            }
            s.text(
                24,
                y + (ROW - 8) / 2,
                &format!("{:02}", i + 1),
                1,
                if selected { GREEN } else { DIM },
            );
            s.text(
                56,
                y + (ROW - 8) / 2,
                &t.title,
                1,
                if selected { GREEN } else { TEXT },
            );
        }
        let mut code = false;
        for (i, line) in topic.lines.iter().enumerate() {
            let y = BODY + i as i32 * LINE;
            match line.trim() {
                "~~~rust" => {
                    code = true;
                    s.rect(260, y, 836, LINE, CODE);
                    s.text(274, y + 6, "DSP", 1, DIM);
                    s.rect(984, y, 112, LINE, 0x254942);
                    s.text(1012, y + 6, "Kopiera", 1, GREEN);
                }
                "~~~" => code = false,
                _ if code => {
                    s.rect(260, y, 836, LINE, CODE);
                    s.text(274, y + 6, line, 1, GREEN);
                }
                _ => {
                    let mut x = 268;
                    for (n, part) in line.split('\x60').enumerate() {
                        s.text(x, y + 6, part, 1, if n % 2 == 0 { TEXT } else { GOLD });
                        x += 8 * part.chars().count() as i32;
                    }
                }
            }
        }
        s.rect(0, footer, s.width as i32, 35, PANEL);
        s.text(
            22,
            footer + 13,
            "Piltangenter  Byt ämne       F1 / Esc  Tillbaka till koden",
            1,
            DIM,
        );
        s.text(800, footer + 13, self.notice, 1, GOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::editor::{Action, Editor, Input, Keyboard};

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn help_transitions_preserve_input_order() {
        let mut editor = Editor::new(None, String::new());
        frame(
            &mut editor,
            &[
                Input::Character('a'),
                Input::Key(Key::F1, true),
                Input::Character('x'),
                Input::Key(Key::Escape, true),
                Input::Character('b'),
            ],
            None,
        );
        assert!(editor.help.is_none());
        assert_eq!(editor.source(), "ab");
        let keys = Keyboard::default();
        keys.inject(&[
            Input::Key(Key::LeftCtrl, true),
            Input::Key(Key::Enter, true),
            Input::Key(Key::F1, true),
        ]);
        assert!(matches!(
            editor.update(&keys, [0.; 2], false, (crate::screen::W, crate::screen::H)),
            Action::Apply
        ));
        assert!(editor.help.is_none());
    }

    fn frame(editor: &mut Editor, events: &[Input], point: Option<Point>) {
        let keyboard = Keyboard::default();
        keyboard.inject(events);
        assert!(matches!(
            editor.update(
                &keyboard,
                point.unwrap_or_default(),
                point.is_some(),
                (crate::screen::W, crate::screen::H)
            ),
            Action::Stay
        ));
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn help_blocks_apply_and_preserves_selection_errors_and_undo() {
        let mut editor = Editor::new(None, "out y;".into());
        editor.replace(0..0, "in x; ");
        editor.buffer.anchor = 0;
        editor.error = "Draft error".into();
        frame(&mut editor, &[Input::Key(Key::F1, true)], None);
        frame(
            &mut editor,
            &[
                Input::Character('a'),
                Input::Key(Key::Backspace, true),
                Input::Key(Key::LeftCtrl, true),
                Input::Key(Key::Enter, true),
            ],
            None,
        );
        assert!(editor.help.is_some());
        frame(&mut editor, &[Input::Key(Key::Escape, true)], None);
        assert!(editor.help.is_none());
        assert_eq!(editor.source(), "in x; out y;");
        assert_eq!(editor.buffer.selection(), 0..6);
        assert_eq!(editor.error, "Draft error");
        frame(
            &mut editor,
            &[Input::Key(Key::LeftCtrl, true), Input::Key(Key::Z, true)],
            None,
        );
        assert_eq!(editor.source(), "out y;");
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn topics_support_pointer_and_keyboard_navigation_and_copy_only_code() {
        let mut editor = Editor::new(None, String::new());
        frame(&mut editor, &[], Some([668., 32.]));
        frame(&mut editor, &[Input::Key(Key::Down, true)], None);
        assert_eq!(editor.help.as_ref().unwrap().selected, 1);
        frame(&mut editor, &[], Some([80., (MENU + 2 * ROW + 6) as f32]));
        assert_eq!(editor.help.as_ref().unwrap().selected, 2);
        frame(&mut editor, &[Input::Key(Key::Up, true)], None);
        assert_eq!(editor.help.as_ref().unwrap().selected, 1);
        frame(&mut editor, &[], Some([1000., 30.]));
        assert!(editor.help.is_none());
        frame(&mut editor, &[Input::Key(Key::F1, true)], None);
        frame(&mut editor, &[Input::Key(Key::F1, true)], None);
        assert!(editor.help.is_none());
        let mut examples = 0;
        for (i, topic) in TOPICS.iter().enumerate() {
            let help = Help {
                selected: i,
                ..Default::default()
            };
            for line in 0..topic.lines.len() {
                if let Some(text) = help.example(line) {
                    assert!(!text.contains("~~~"));
                    assert!(!text.contains('\r'));
                    examples += 1;
                }
            }
        }
        assert!(examples > 0);
    }
}
