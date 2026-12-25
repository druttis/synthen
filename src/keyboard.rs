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

#[derive(Default, Clone)]
struct Transitions(Rc<RefCell<Vec<(Key, bool)>>>);

impl InputCallback for Transitions {
    fn add_char(&mut self, _: u32) {}

    fn set_key_state(&mut self, key: Key, down: bool) {
        self.0.borrow_mut().push((key, down));
    }
}

pub struct Keyboard {
    octave: u8,
    focused: bool,
    down: [bool; Key::Count as usize],
    notes: [u8; Key::Count as usize],
    pending: Transitions,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            octave: 4,
            focused: false,
            down: [false; Key::Count as usize],
            notes: [0; Key::Count as usize],
            pending: Transitions::default(),
        }
    }
}

impl Keyboard {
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

    fn dispatch(&mut self, focused: bool, mut send: impl FnMut(Event)) {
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

        for (key, down) in self.pending.0.borrow_mut().drain(..) {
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
            match key {
                Key::Space => {
                    self.notes.fill(0);
                    send(Event::Panic);
                }
                Key::NumPadSlash => self.octave = self.octave.saturating_sub(1),
                Key::NumPadAsterisk => self.octave = (self.octave + 1).min(9),
                _ => {
                    let offset = LOWER
                        .iter()
                        .position(|&k| k == key)
                        .or_else(|| UPPER.iter().position(|&k| k == key).map(|pos| pos + 12));
                    let Some(offset) = offset else { continue };
                    let note = self.octave * 12 + offset as u8 + 1;
                    if note <= 120 {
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
    use super::*;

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
