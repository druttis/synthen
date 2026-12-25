use minifb::{InputCallback, Key, Window};
use std::{cell::RefCell, rc::Rc};
use synthen::live::Event;

// minifb names physical key positions after a US keyboard.
const LOWER: &[Key] = {
    use Key::*;
    &[
        Z, S, X, D, C, V, G, B, H, N, J, M, Comma, L, Period, Semicolon, Slash,
    ]
};
const UPPER: &[Key] = {
    use Key::*;
    &[
        Q,
        Key2,
        W,
        Key3,
        E,
        R,
        Key5,
        T,
        Key6,
        Y,
        Key7,
        U,
        I,
        Key9,
        O,
        Key0,
        P,
        LeftBracket,
        Equal,
        RightBracket,
    ]
};

#[derive(Clone, Copy)]
pub enum Input {
    Key(Key, bool),
    Character(char),
}

#[derive(Default, Clone)]
struct Transitions(Rc<RefCell<Vec<Input>>>);

impl InputCallback for Transitions {
    fn add_char(&mut self, code: u32) {
        if let Some(ch) = char::from_u32(code)
            && !ch.is_control()
        {
            self.0.borrow_mut().push(Input::Character(ch));
        }
    }

    fn set_key_state(&mut self, key: Key, down: bool) {
        self.0.borrow_mut().push(Input::Key(key, down));
    }
}

pub struct Keyboard {
    octave: u8,
    focused: bool,
    down: [bool; Key::Count as usize],
    notes: [u8; Key::Count as usize],
    pending: Transitions,
    pub editing: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            octave: 4,
            focused: false,
            down: [false; Key::Count as usize],
            notes: [0; Key::Count as usize],
            pending: Transitions::default(),
            editing: false,
        }
    }
}

impl Keyboard {
    #[cfg(test)]
    pub fn inject(&self, events: &[Input]) {
        self.pending.0.borrow_mut().extend_from_slice(events);
    }

    pub fn editor_events(&self) -> Vec<Input> {
        self.pending.0.borrow().clone()
    }

    pub fn library_events(&self) -> Vec<Input> {
        let mut held = self.down;
        let mut events = self.editor_events();
        events.retain(|event| {
            if let Input::Key(k @ (Key::Enter | Key::Escape), down) = *event {
                return std::mem::replace(&mut held[k as usize], down) != down;
            }
            true
        });
        events
    }

    pub fn down(&self, key: Key) -> bool {
        self.down[key as usize]
    }

    /// Use the same input frame for editor and application shortcuts.
    pub fn pressed(&self, key: Key) -> bool {
        let mut held = self.down(key);
        for &event in self.pending.0.borrow().iter() {
            if let Input::Key(k, down) = event
                && k == key
            {
                if down && !held {
                    return true;
                }
                held = down;
            }
        }
        false
    }
    pub fn shift(&self) -> bool {
        let mut held = self.down;
        for &event in self.pending.0.borrow().iter() {
            if let Input::Key(k, down) = event
                && k != Key::Count
            {
                held[k as usize] = down;
            }
        }
        held[Key::LeftShift as usize] || held[Key::RightShift as usize]
    }

    pub fn group_shortcut(&self) -> Option<bool> {
        let mut held = self.down;
        for &event in self.pending.0.borrow().iter() {
            if let Input::Key(k, down) = event
                && k != Key::Count
            {
                if k == Key::G
                    && down
                    && !held[k as usize]
                    && (held[Key::LeftCtrl as usize] || held[Key::RightCtrl as usize])
                {
                    return Some(held[Key::LeftShift as usize] || held[Key::RightShift as usize]);
                }
                held[k as usize] = down;
            }
        }
        None
    }

    pub fn reset(&mut self) {
        self.pending.0.borrow_mut().clear();
        self.notes.fill(0);
        self.down.fill(false);
    }

    pub fn attach(&self, window: &mut Window) {
        window.set_input_callback(Box::new(self.pending.clone()));
    }

    pub fn octave(&self) -> u8 {
        self.octave
    }

    pub fn held(&self, note: u8) -> bool {
        note != 0 && self.notes.contains(&note)
    }

    pub fn update(&mut self, window: &mut Window, send: impl FnMut(Event)) {
        self.dispatch(window.is_active(), send);
    }

    fn dispatch(&mut self, focused: bool, send: impl FnMut(Event)) {
        self.route(focused, send, |_, _| false);
    }

    pub fn route(
        &mut self,
        focused: bool,
        mut send: impl FnMut(Event),
        mut consume: impl FnMut(Key, Option<u8>) -> bool,
    ) {
        let was_focused = std::mem::replace(&mut self.focused, focused);
        if !focused {
            self.pending.0.borrow_mut().clear();
            if was_focused {
                // A key released outside the window may never send an up event.
                self.reset();
                send(Event::ReleaseKeyboard);
            }
            return;
        }

        for event in self.pending.0.borrow_mut().drain(..) {
            let Input::Key(key, down) = event else {
                continue;
            };
            let i = key as usize;
            if i >= self.down.len() || std::mem::replace(&mut self.down[i], down) == down {
                continue;
            }
            if !down {
                if std::mem::take(&mut self.notes[i]) != 0 {
                    send(Event::Off { key: key as u16 });
                }
                continue;
            }
            if key == Key::F12 {
                self.notes.fill(0);
                send(Event::Panic);
                continue;
            }
            if self.editing
                || (key == Key::G
                    && (self.down[Key::LeftCtrl as usize] || self.down[Key::RightCtrl as usize]))
            {
                continue;
            }
            let note = LOWER
                .iter()
                .position(|&k| k == key)
                .or_else(|| UPPER.iter().position(|&k| k == key).map(|pos| pos + 12))
                .map(|offset| self.octave * 12 + offset as u8 + 1)
                .filter(|&n| n <= 120);
            if consume(key, note) {
                continue;
            }
            match key {
                Key::Space => {
                    self.notes.fill(0);
                    send(Event::Panic);
                }
                Key::NumPadSlash => self.octave = self.octave.saturating_sub(1),
                Key::NumPadAsterisk => self.octave = (self.octave + 1).min(9),
                _ => {
                    if let Some(note) = note {
                        self.notes[i] = note;
                        send(Event::On {
                            key: key as u16,
                            note,
                            velocity: 128,
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // SPEC.md §5 – Egna bilder och taggar i biblioteket
    #[test]
    fn library_commands_require_release_after_view_change() {
        for key in [Key::Enter, Key::Escape] {
            let mut k = Keyboard {
                editing: true,
                ..Default::default()
            };
            k.inject(&[Input::Key(key, true)]);
            assert_eq!(k.library_events().len(), 1);
            k.dispatch(true, |_| panic!());
            k.inject(&[Input::Key(key, true)]);
            assert!(k.library_events().is_empty());
            k.inject(&[Input::Key(key, false), Input::Key(key, true)]);
            assert_eq!(k.library_events().len(), 2);
        }
    }

    // SPEC.md §5 – Gruppering i Patch
    #[test]
    fn grouping_shortcuts_do_not_play_g() {
        for shift in [false, true] {
            let mut k = Keyboard::default();
            k.inject(&[
                Input::Key(Key::RightCtrl, true),
                Input::Key(Key::LeftShift, shift),
                Input::Key(Key::G, true),
                Input::Key(Key::G, false),
                Input::Key(Key::RightCtrl, false),
            ]);
            assert_eq!(k.group_shortcut(), Some(shift));
            k.dispatch(true, |_| panic!("unexpected piano event"));
        }
    }
    use super::*;

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn editor_shortcuts_do_not_repeat_in_the_patch_window() {
        let mut keys = Keyboard::default();
        for key in [Key::Escape, Key::Delete, Key::Tab] {
            keys.editing = true;
            keys.inject(&[Input::Key(key, true)]);
            assert!(keys.pressed(key));
            keys.dispatch(true, |_| {});
            keys.editing = false;
            keys.inject(&[Input::Key(key, true), Input::Key(key, false)]);
            assert!(!keys.pressed(key));
            keys.dispatch(true, |_| {});
        }
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn typing_in_code_editor_does_not_play_notes_or_trigger_panic() {
        let mut keyboard = Keyboard {
            editing: true,
            ..Default::default()
        };
        keyboard.inject(&[
            Input::Key(Key::Z, true),
            Input::Character('z'),
            Input::Key(Key::Z, false),
            Input::Key(Key::Space, true),
            Input::Character(' '),
            Input::Key(Key::Space, false),
        ]);
        let text: String = keyboard
            .editor_events()
            .into_iter()
            .filter_map(|input| match input {
                Input::Character(ch) => Some(ch),
                Input::Key(..) => None,
            })
            .collect();
        assert_eq!(text, "z ");
        keyboard.dispatch(true, |event| panic!("Unexpected event {event:?}"));
    }

    // SPEC.md §5 – Redigering av kodnoder
    #[test]
    fn code_editor_releases_notes_started_before_editing() {
        let mut keyboard = Keyboard::default();
        let mut events = Vec::new();
        keyboard.inject(&[Input::Key(Key::Q, true)]);
        keyboard.dispatch(true, |event| events.push(event));
        keyboard.editing = true;
        keyboard.inject(&[Input::Key(Key::Q, false)]);
        keyboard.dispatch(true, |event| events.push(event));
        assert!(matches!(events.as_slice(), [
            Event::On { key: a, .. }, Event::Off { key: b }
        ] if a == b));
        assert!(!keyboard.held(61));
    }

    // SPEC.md §2 – Tangentbord, MIDI och fokus
    #[test]
    fn tap_between_frames_preserves_both_edges_without_repeats() {
        let mut keyboard = Keyboard::default();
        let mut callback = keyboard.pending.clone();
        let mut events = Vec::new();
        for down in [true, true, false, false] {
            callback.set_key_state(Key::Z, down);
        }
        keyboard.dispatch(true, |event| events.push(event));
        assert!(matches!(events.as_slice(), [
            Event::On { key: a, note: 49, .. }, Event::Off { key: b }
        ] if a == b));
        assert!(!keyboard.held(49));
    }

    // SPEC.md §2 – Tangentbord, MIDI och fokus
    #[test]
    fn focus_loss_clears_keys_even_if_the_release_is_never_delivered() {
        let mut keyboard = Keyboard::default();
        let mut callback = keyboard.pending.clone();
        let mut events = Vec::new();
        let mut send = |event| events.push(event);
        callback.set_key_state(Key::Comma, true);
        callback.set_key_state(Key::Q, true);
        callback.set_key_state(Key::Comma, false);
        keyboard.dispatch(true, &mut send);
        assert!(keyboard.held(61));
        keyboard.dispatch(false, &mut send);
        callback.set_key_state(Key::Z, true);
        keyboard.dispatch(false, &mut send);
        keyboard.dispatch(true, &mut send);
        assert!(!keyboard.held(61));
        callback.set_key_state(Key::Q, true);
        keyboard.dispatch(true, &mut send);
        assert!(keyboard.held(61));
        assert!(matches!(events.as_slice(), [
            Event::On { key: a, note: 61, .. },
            Event::On { key: b, note: 61, .. },
            Event::Off { key: released },
            Event::ReleaseKeyboard,
            Event::On { key: c, note: 61, .. }
        ] if a != b && a == released && b == c));
    }

    // SPEC.md §2 – Navigering och edit mode, Tangentbord, MIDI och fokus
    #[test]
    fn octave_changes_do_not_retrigger_or_redirect_held_keys() {
        let mut keyboard = Keyboard::default();
        let mut callback = keyboard.pending.clone();
        let mut events = Vec::new();
        callback.set_key_state(Key::Z, true);
        callback.set_key_state(Key::NumPadAsterisk, true);
        callback.set_key_state(Key::NumPadAsterisk, true);
        keyboard.dispatch(true, |event| events.push(event));
        assert!(keyboard.held(49));
        assert_eq!(keyboard.octave(), 5);
        callback.set_key_state(Key::Z, false);
        callback.set_key_state(Key::Z, true);
        callback.set_key_state(Key::NumPadSlash, true);
        keyboard.dispatch(true, |event| events.push(event));
        assert_eq!(keyboard.octave(), 4);
        assert!(keyboard.held(61));
        assert!(matches!(events.as_slice(), [
            Event::On { key: a, note: 49, .. },
            Event::Off { key: b },
            Event::On { note: 61, .. }
        ] if a == b));
    }
}
