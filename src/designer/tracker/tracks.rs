use super::*;
use crate::{designer::draw::button, screen::*};

#[derive(Clone, Copy)]
pub(super) enum Menu {
    Commands(i32, i32, usize),
    Confirm,
}

const INPUT_ROWS: usize = 6;
const MENU_WIDTH: i32 = 332;
const ROW: i32 = 36;
const INPUT_TOP: i32 = 120;

impl Menu {
    fn height(self, total: usize) -> i32 {
        match self {
            Self::Commands(_, _, first) => {
                INPUT_TOP + ROW * total.saturating_sub(first).min(INPUT_ROWS) as i32 + ROW + 4
            }
            Self::Confirm => 128,
        }
    }

    fn origin(self, width: i32, bottom: i32, total: usize) -> (i32, i32) {
        match self {
            Self::Commands(x, y, _) => (
                x.min(width - MENU_WIDTH).max(0),
                y.min(bottom - self.height(total)).max(0),
            ),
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
            destination: MASTER,
        }
    }

    fn input_at(&self, index: usize) -> Option<(u32, &str, bool)> {
        if index == 0 {
            return Some((0, "Stereo In", false));
        }
        self.project
            .fx_inputs()
            .get(index - 1)
            .map(|input| (input.id, input.name.as_str(), input.mono))
    }

    pub(super) fn draw_track_menu(&self, s: &mut Screen, width: i32, bottom: i32) {
        let Some(menu) = self.track_menu else { return };
        let total = self.project.fx_inputs().len() + 1;
        let (x, y) = menu.origin(width, bottom, total);
        match menu {
            Menu::Commands(_, _, first) => {
                let height = menu.height(total);
                s.rect(x, y, MENU_WIDTH, height, DIM);
                s.rect(x + 2, y + 2, MENU_WIDTH - 4, height - 4, PANEL);
                button(s, x + 8, y + 8, MENU_WIDTH - 16, "Add track after", false);
                if self.project.tracks().len() > 1 {
                    button(s, x + 8, y + 44, MENU_WIDTH - 16, "Remove track", false);
                } else {
                    s.text(x + 24, y + 56, "Keep at least one track", 1, DIM);
                }
                let value = self.project.is_value(self.col / 3);
                button(
                    s,
                    x + 8,
                    y + height - ROW - 4,
                    MENU_WIDTH - 16,
                    if value {
                        "Change to Note Track"
                    } else {
                        "Change to Value Track"
                    },
                    false,
                );
                let active = self.project.track_input(self.col / 3);
                s.text(x + 18, y + 96, "FX INPUT", 1, DIM);
                if total > INPUT_ROWS {
                    let page = format!(
                        "{} / {}",
                        first / INPUT_ROWS + 1,
                        total.div_ceil(INPUT_ROWS)
                    );
                    s.text(x + 144, y + 96, &page, 1, TEXT);
                    if first > 0 {
                        button(s, x + 232, y + 84, 44, "<", false);
                    }
                    if first + INPUT_ROWS < total {
                        button(s, x + 280, y + 84, 44, ">", false);
                    }
                }
                for (row, index) in (first..total).take(INPUT_ROWS).enumerate() {
                    let (id, name, mono) = self.input_at(index).unwrap();
                    let top = y + INPUT_TOP + row as i32 * ROW;
                    let chosen = id == active;
                    let ink = if chosen { BG } else { TEXT };
                    s.rect(
                        x + 8,
                        top,
                        MENU_WIDTH - 16,
                        32,
                        if chosen { GREEN } else { 0x233141 },
                    );
                    s.text(x + 20, top + 12, name, 1, ink);
                    s.text(
                        x + 254,
                        top + 12,
                        if mono { "MONO" } else { "STEREO" },
                        1,
                        ink,
                    );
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
                button(s, x + 20, y + 78, 180, "Cancel", false);
                button(s, x + 220, y + 78, 180, "Remove", true);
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
        let project = &self.tracker.project;
        let active = project.track_input(track);
        let index = project
            .fx_inputs()
            .iter()
            .position(|i| i.id == active)
            .map_or(0, |i| i + 1);
        self.tracker.track_menu = Some(Menu::Commands(x, y, index / INPUT_ROWS * INPUT_ROWS));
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

    fn toggle_track_type(&mut self, bus: &Bus, rate: u32) -> Result<(), String> {
        let t = &mut self.tracker;
        let track = t.col / 3;
        let old = t.project.is_value(track);
        t.project.set_value_track(track, !old)?;
        bus.stop();
        t.playing = None;
        t.col = track * 3;
        let before = t.instruments.len();
        if let Err(e) = self.create_patch(false, bus, rate) {
            if self.tracker.instruments.len() == before {
                self.tracker.project.set_value_track(track, old)?;
            }
            return Err(e);
        }
        Ok(())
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
        let old = tracks[at].patch.index();
        let new_value = !remove && t.project.is_value(at);
        let active = tracks[source].patch.index();
        // Validate audio resources before changing a single pattern.
        let routed = t.project.needs_preview_routing();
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
        if remove {
            self.disconnect_unused_publisher(old);
        }
        let t = &mut self.tracker;
        if new_value {
            let before = t.instruments.len();
            if let Err(e) = self.toggle_track_type(bus, rate) {
                if self.tracker.instruments.len() == before {
                    self.tracker.project.remove_track(next);
                    self.tracker.col = at * 3;
                }
                return Err(e);
            }
            bus.select_preview_track(next);
            return Ok(());
        }
        if let Some(voices) = fx {
            bus.set_preview_fx_at_rate(&t.project, next, voices, rate)?;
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
        let total = self.tracker.project.fx_inputs().len() + 1;
        let (x, y) = menu.origin(self.canvas.width as i32, self.canvas.bottom as i32, total);
        let [mx, my] = self.mouse.map(|a| a as i32);
        match (menu, mx - x, my - y) {
            (Menu::Commands(..), 8..324, 8..40) => self.track_command(false, bus, rate),
            (Menu::Commands(..), 8..324, 44..76) if self.tracker.project.tracks().len() > 1 => {
                self.track_command(true, bus, rate)
            }
            (Menu::Commands(_, _, first), 232..276, 84..116) if first > 0 => {
                self.tracker.track_menu = Some(Menu::Commands(x, y, first - INPUT_ROWS));
                Ok(())
            }
            (Menu::Commands(_, _, first), 280..324, 84..116) if first + INPUT_ROWS < total => {
                self.tracker.track_menu = Some(Menu::Commands(x, y, first + INPUT_ROWS));
                Ok(())
            }
            (Menu::Commands(..), 8..324, top)
                if (menu.height(total) - ROW - 4..menu.height(total) - 8).contains(&top) =>
            {
                self.toggle_track_type(bus, rate)
            }
            (Menu::Commands(_, _, first), 8..324, top)
                if top >= INPUT_TOP
                    && top < menu.height(total) - ROW - 4
                    && (top - INPUT_TOP) % ROW < 32 =>
            {
                let index = first + ((top - INPUT_TOP) / ROW) as usize;
                let (id, _, _) = self.tracker.input_at(index).ok_or("Unknown FX input")?;
                let track = self.tracker.col / 3;
                let old = self.tracker.project.track_input(track);
                if old == id {
                    return Ok(());
                }
                if bus.playing_row().is_some() {
                    return Err("Stop playback to change FX input".into());
                }
                self.tracker
                    .project
                    .set_track_input(track, id)
                    .ok_or("Unknown FX input")?;
                if let Err(error) = self.refresh_preview_fx(bus, rate) {
                    self.tracker.project.set_track_input(track, old);
                    return Err(error);
                }
                Ok(())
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

    // SPEC.md §111 – Note Track och Value Track
    #[test]
    fn value_menu_creates_control_patch_and_decimal_edits_preserve_data() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.toggle_tracker(&bus);
        let menu = Menu::Commands(10, 10, 0);
        d.tracker.track_menu = Some(menu);
        d.mouse = [50., (10 + menu.height(1) - 20) as f32];
        d.click_track_menu(&bus, 48000).unwrap();
        assert!(d.tracker.project.is_value(0));
        assert!(d.model.nodes[0].source().contains("$value"));
        d.tracker.edit = true;
        d.tracker.jump = 1;
        for key in [
            Key::Key1,
            Key::Key2,
            Key::Key8,
            Key::Key0,
            Key::Key0,
            Key::Key0,
            Key::CapsLock,
        ] {
            assert!(d.tracker.key(key, Some(49), &d.model, &bus).unwrap());
        }
        assert_eq!(d.tracker.cell(0, 0), Cell::value(128).unwrap());
        assert_eq!(d.tracker.cell(0, 1), Cell::value(0).unwrap());
        assert_eq!(d.tracker.cell(0, 2), Cell::OFF);
        assert!(d.toggle_track_type(&bus, 48000).is_err());
        assert!(d.tracker.project.is_value(0));
        assert_eq!(d.tracker.cell(0, 0), Cell::value(128).unwrap());
        d.change_tracks(false, &bus, 48000).unwrap();
        assert!(d.tracker.project.is_value(1));
        let tracks = d.tracker.project.tracks();
        assert_ne!(tracks[0].patch, tracks[1].patch);
    }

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

    // SPEC.md §38.2 – Spårbindningar
    #[test]
    fn header_routes_shared_instrument_independently_across_menu_pages() {
        let bus = Bus::new();
        let mut d = Designer::with_four_tracks();
        d.toggle_tracker(&bus);
        let fx = d.tracker.fx_patch();
        let model = d.tracker.instruments[fx].as_mut().unwrap();
        for index in 0..INPUT_ROWS {
            model.add(
                if index % 2 == 0 {
                    model::Unit::FxStereo
                } else {
                    model::Unit::FxMono
                },
                48.,
                120. + index as f32 * 32.,
            );
        }
        let inputs = model.fx_inputs();
        let last = inputs.last().unwrap().id;
        d.tracker.project.set_fx_inputs(inputs).unwrap();
        d.tracker.track_menu = Some(Menu::Commands(10, 10, 0));
        d.mouse = [300., 106.];
        d.click_track_menu(&bus, 48000).unwrap();
        assert!(matches!(
            d.tracker.track_menu,
            Some(Menu::Commands(_, _, INPUT_ROWS))
        ));
        d.mouse = [50., (10 + INPUT_TOP + 4) as f32];
        d.click_track_menu(&bus, 48000).unwrap();
        let project = &d.tracker.project;
        assert_eq!(project.tracks()[0].patch, project.tracks()[1].patch);
        assert_eq!(project.track_input(0), last);
        assert_eq!(project.track_input(1), 0);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("routes.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (loaded, models) = Tracker::load(&path).unwrap();
        assert_eq!(loaded.track_input(0), last);
        assert_eq!(loaded.track_input(1), 0);
        assert_eq!(loaded.fx_inputs(), models[fx].fx_inputs());
    }

    // SPEC.md §2 – Lägg till och ta bort tracks, §38.1 – FX-fliken och startgrafen
    #[test]
    fn inserted_track_plays_and_live_edits_reach_its_own_column() {
        let bus = Bus::new();
        let mut d = Designer::with_four_tracks();
        d.toggle_tracker(&bus);
        d.tracker.edit = true;
        d.select_column(9, &bus, 48000).unwrap();
        let fx = d.tracker.fx_patch();
        let model = d.tracker.instruments[fx].as_mut().unwrap();
        model.add(model::Unit::FxMono, 48., 140.);
        let inputs = model.fx_inputs();
        let input = inputs[0].id;
        d.tracker.project.set_fx_inputs(inputs).unwrap();
        d.tracker.project.set_track_input(3, input).unwrap();
        shortcut(&mut d, &bus, false);
        let t = &d.tracker;
        assert_eq!((t.project.tracks().len(), t.col, t.row), (5, 12, 0));
        assert_eq!(t.cell(4, 0), Cell::default());
        let tracks = t.project.tracks();
        assert_eq!(t.project.track_input(3), input);
        assert_eq!(t.project.track_input(4), 0);
        assert_eq!(tracks[4].patch, tracks[3].patch);
        assert_ne!(tracks[4].label.name, tracks[3].label.name);
        assert_ne!(tracks[4].label.rgb, tracks[3].label.rgb);
        let mut live = d.model.build(48000).unwrap();
        let mut player = Transport::default();
        let mut stereo = [0f32; 256];
        bus.render_with_transport(&mut live, &mut stereo, 2, &mut player);
        assert_eq!(stereo, [0.; 256]);
        d.tracker.play(&d.model, &bus).unwrap();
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
        let mut d = Designer::with_four_tracks();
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
