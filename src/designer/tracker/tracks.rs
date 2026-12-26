use super::*;
use crate::{designer::draw::button, screen::*};

#[derive(Clone, Copy)]
pub(super) enum Menu {
    Commands(i32, i32),
    Confirm,
}

impl Menu {
    fn origin(self, width: i32, bottom: i32) -> (i32, i32) {
        match self {
            Self::Commands(x, y) => (x.min(width - 300).max(0), y.min(bottom - 84).max(0)),
            Self::Confirm => (width / 2 - 210, bottom / 2 - 64),
        }
    }
}

impl Tracker {
    fn new_track(&self) -> Track {
        let tracks = self.project.tracks();
        let current = &tracks[self.col / 3];
        let number = (tracks.len() + 1..)
            .find(|n| {
                let name = format!("Track {n:02}");
                !tracks
                    .iter()
                    .any(|t| t.label.name.eq_ignore_ascii_case(&name))
            })
            .unwrap();
        let colors = &labels::COLORS;
        let mut rgb = colors[(number - 1) % colors.len()];
        if rgb == current.label.rgb {
            rgb = colors[number % colors.len()];
        }
        Track {
            label: Label {
                name: format!("Track {number:02}"),
                rgb,
            },
            patch: current.patch,
            destination: current.destination,
        }
    }

    pub(super) fn draw_track_menu(&self, s: &mut Screen, width: i32, bottom: i32) {
        let Some(menu) = self.track_menu else { return };
        let (x, y) = menu.origin(width, bottom);
        match menu {
            Menu::Commands(..) => {
                s.rect(x, y, 300, 84, DIM);
                s.rect(x + 2, y + 2, 296, 80, PANEL);
                button(
                    s,
                    x + 8,
                    y + 8,
                    284,
                    "Add track after          Ctrl+T",
                    false,
                );
                if self.project.tracks().len() > 1 {
                    button(
                        s,
                        x + 8,
                        y + 44,
                        284,
                        "Remove track       Ctrl+Shift+T",
                        false,
                    );
                } else {
                    s.text(x + 24, y + 56, "Keep at least one track", 1, DIM);
                }
            }
            Menu::Confirm => {
                s.rect(x, y, 420, 128, DIM);
                s.rect(x + 2, y + 2, 416, 124, PANEL);
                let name = &self.project.tracks()[self.col / 3].label.name;
                s.text(
                    x + 20,
                    y + 18,
                    &format!("Remove track {} - {:.25}?", self.col / 3 + 1, name),
                    1,
                    GOLD,
                );
                s.text(
                    x + 20,
                    y + 48,
                    "This deletes its notes from every pattern.",
                    1,
                    TEXT,
                );
                button(s, x + 20, y + 78, 180, "Cancel   Esc", false);
                button(s, x + 220, y + 78, 180, "Remove   Enter", true);
            }
        }
    }
}

impl Designer {
    pub(in crate::designer) fn open_track_menu(
        &mut self,
        bus: &Bus,
        rate: u32,
    ) -> Result<bool, String> {
        let [x, y] = self.mouse.map(|a| a as i32);
        let Some(track) = view::header_track(&self.tracker, self.canvas.width as i32, x, y) else {
            return Ok(false);
        };
        self.select_column(track * 3, bus, rate)?;
        self.tracker.label_click = None;
        self.tracker.last_patch_click = None;
        self.tracker.rename = None;
        self.tracker.track_menu = Some(Menu::Commands(x, y));
        Ok(true)
    }

    pub(super) fn track_command(
        &mut self,
        remove: bool,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let t = &mut self.tracker;
        t.label_click = None;
        t.last_patch_click = None;
        if remove {
            if t.project.tracks().len() == 1 {
                return Err("Keep at least one track".into());
            }
            if t.project.track_has_events(t.col / 3) {
                t.track_menu = Some(Menu::Confirm);
                return Ok(());
            }
        }
        self.change_tracks(remove, bus, rate)
    }

    fn change_tracks(&mut self, remove: bool, bus: &Bus, rate: u32) -> Result<(), String> {
        let t = &self.tracker;
        let at = t.col / 3;
        let tracks = t.project.tracks();
        let next = if remove {
            at.min(tracks.len() - 2)
        } else {
            at + 1
        };
        let source = if remove && at == next {
            at + 1
        } else if remove {
            next
        } else {
            at
        };
        let active = tracks[source].patch.index();
        // Validate audio resources before changing a single pattern.
        let routed = t.project.lanes().len() > 1 || t.project.lanes()[0].patch.is_some();
        let fx = if routed {
            Some(t.fx_voices(&self.model, rate)?)
        } else {
            None
        };
        bus.check_patch_queues(active != t.active, routed)?;
        self.activate_patch(active, bus, rate)?;
        bus.stop();
        let t = &mut self.tracker;
        t.playing = None;
        if remove {
            t.project.remove_track(at).ok_or("Cannot remove track")?;
        } else {
            t.project
                .insert_track(next, t.new_track())
                .ok_or("Cannot add track")?;
        }
        t.col = next * 3;
        t.reveal_track(self.canvas.width as i32);
        if let Some(voices) = fx {
            bus.set_preview_fx(&t.project, next, voices)?;
        } else {
            bus.select_preview_track(next);
        }
        Ok(())
    }

    pub(super) fn track_menu_keys(
        &mut self,
        keys: &Keyboard,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        if keys.pressed(Key::Escape) {
            self.tracker.track_menu = None;
        } else if keys.pressed(Key::Enter) && matches!(self.tracker.track_menu, Some(Menu::Confirm))
        {
            self.tracker.track_menu = None;
            self.change_tracks(true, bus, rate)?;
        }
        Ok(())
    }

    pub(super) fn click_track_menu(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        let menu = self.tracker.track_menu.take().unwrap();
        let (x, y) = menu.origin(self.canvas.width as i32, self.canvas.bottom as i32);
        let [mx, my] = self.mouse.map(|a| a as i32);
        match (menu, mx - x, my - y) {
            (Menu::Commands(..), 8..292, 8..40) => self.track_command(false, bus, rate),
            (Menu::Commands(..), 8..292, 44..76) if self.tracker.project.tracks().len() > 1 => {
                self.track_command(true, bus, rate)
            }
            (Menu::Confirm, 220..400, 78..110) => self.change_tracks(true, bus, rate),
            (Menu::Confirm, 20..200, 78..110) => Ok(()),
            (Menu::Confirm, ..) => {
                self.tracker.track_menu = Some(menu);
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{keyboard::Input, preview::Transport};

    fn shortcut(d: &mut Designer, bus: &Bus, remove: bool) {
        use Key::*;
        let mut keys = Keyboard::default();
        keys.inject(&[
            Input::Key(RightCtrl, true),
            Input::Key(LeftShift, remove),
            Input::Key(T, true),
            Input::Key(T, true),
            Input::Key(T, false),
            Input::Key(LeftShift, false),
            Input::Key(RightCtrl, false),
        ]);
        d.tracker_keys(&mut keys, true, bus, 48000);
    }

    // SPEC.md §2 – Lägg till och ta bort tracks
    #[test]
    fn inserted_track_plays_and_live_edits_reach_its_own_column() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.toggle_tracker(&bus);
        d.tracker.edit = true;
        d.select_column(9, &bus, 48000).unwrap();
        let fx = d.tracker.project.add_lane();
        d.tracker.project.set_track_destination(3, fx).unwrap();
        shortcut(&mut d, &bus, false);
        let t = &d.tracker;
        assert_eq!((t.project.tracks().len(), t.col, t.row), (5, 12, 0));
        assert_eq!(t.cell(4, 0), Cell::default());
        let tracks = t.project.tracks();
        assert_eq!(tracks[4].destination, fx);
        assert_eq!(tracks[4].patch, tracks[3].patch);
        assert_ne!(tracks[4].label.name, tracks[3].label.name);
        assert_ne!(tracks[4].label.rgb, tracks[3].label.rgb);
        let mut live = d.model.build(48000).unwrap();
        let mut player = Transport::default();
        let mut stereo = [0f32; 256];
        bus.render_with_transport(&mut live, &mut stereo, 2, &mut player);
        assert_eq!(stereo, [0.; 256]);
        d.tracker.play(&d.model, &bus, 48000).unwrap();
        d.tracker.write(Cell::note(49, 64).unwrap(), &bus).unwrap();
        bus.render_with_transport(&mut live, &mut stereo, 2, &mut player);
        assert!(stereo.iter().any(|&v| v != 0.));
        shortcut(&mut d, &bus, true);
        assert!(matches!(d.tracker.track_menu, Some(Menu::Confirm)));
        assert!(bus.playing_row().is_some());
        let mut keys = Keyboard::default();
        keys.inject(&[Input::Key(Key::Escape, true)]);
        d.tracker_keys(&mut keys, true, &bus, 48000);
        assert_eq!(d.tracker.cell(4, 0), Cell::note(49, 64).unwrap());
        assert!(bus.playing_row().is_some());
        shortcut(&mut d, &bus, true);
        keys.inject(&[Input::Key(Key::Enter, true)]);
        d.tracker_keys(&mut keys, true, &bus, 48000);
        assert!(bus.playing_row().is_none());
        assert_eq!((d.tracker.project.tracks().len(), d.tracker.col), (4, 9));
    }

    // SPEC.md §2 – Lägg till och ta bort tracks
    #[test]
    fn header_commands_select_the_neighbor_and_preserve_the_last_track() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        let mut keys = Keyboard::default();
        for (dy, len) in [(16., 5), (54., 4), (54., 3), (54., 2), (54., 1), (54., 1)] {
            d.mouse = [225., 80.];
            assert!(d.open_track_menu(&bus, 48000).unwrap());
            d.draw(&mut Screen::new(vec![0.; 640]));
            d.mouse = [255., 80. + dy];
            d.tracker_click(&bus, 48000, &mut keys).unwrap();
            assert_eq!(d.tracker.project.tracks().len(), len);
            assert_eq!(d.tracker.col, if len == 5 { 3 } else { 0 });
        }
        shortcut(&mut d, &bus, true);
        assert_eq!(d.tracker.project.tracks().len(), 1);
        d.tracker.search = Some(String::new());
        shortcut(&mut d, &bus, false);
        assert_eq!(d.tracker.project.tracks().len(), 1);
    }
}
