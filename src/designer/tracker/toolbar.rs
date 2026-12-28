use super::{Bus, Designer, Keyboard, TOP, View, editor};
use crate::screen::*;
use std::ops::Range;

const MAIN: Range<i32> = 3..31;
const LOCAL: Range<i32> = 35..59;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Tracker,
    Instrument,
    Global,
    Fx,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    OpenSong,
    SaveSong,
    Transport,
    Tab(Page),
    Export,
    Edit,
    Project,
    Mode,
    Home,
    OpenPatch,
    SavePatch,
}

struct Control {
    x: Range<i32>,
    y: Range<i32>,
    action: Action,
}

impl Control {
    fn hit(&self, x: i32, y: i32) -> bool {
        self.x.contains(&x) && self.y.contains(&y)
    }
}

fn controls(width: i32, tracking: bool, selected: bool) -> impl Iterator<Item = Control> {
    use Action::*;
    use Page::*;
    let main = [
        (12..116, OpenSong),
        (122..226, SaveSong),
        (232..320, Transport),
        (352..464, Tab(Tracker)),
        (464..588, Tab(Instrument)),
        (588..700, Tab(Global)),
        (700..780, Tab(Fx)),
    ];
    let export = tracking.then_some((width - 124..width - 12, Export));
    let local = [
        tracking.then_some((12..114, Edit)),
        (!tracking).then_some((12..138, Project)),
        (!tracking && selected).then_some((490..622, Mode)),
        (!tracking).then_some((width - 380..width - 280, Home)),
        (!tracking).then_some((width - 270..width - 158, OpenPatch)),
        (!tracking).then_some((width - 152..width - 12, SavePatch)),
    ];
    main.into_iter()
        .chain(export)
        .map(|(x, action)| Control { x, y: MAIN, action })
        .chain(local.into_iter().flatten().map(|(x, action)| Control {
            x,
            y: LOCAL,
            action,
        }))
}

fn label(s: &mut Screen, x: Range<i32>, y: Range<i32>, text: &str, color: u32) {
    s.text(
        (x.start + x.end - text.len() as i32 * 8) / 2,
        (y.start + y.end - 8) / 2,
        text,
        1,
        color,
    );
}

pub(super) fn local_button(s: &mut Screen, x: Range<i32>, text: &str, enabled: bool) {
    if enabled {
        s.rect(
            x.start,
            LOCAL.start,
            x.end - x.start,
            LOCAL.end - LOCAL.start,
            0x233141,
        );
    }
    label(s, x, LOCAL, text, if enabled { TEXT } else { DIM });
}

impl Designer {
    fn current_page(&self) -> Page {
        if !self.tracking() && !self.tracker.editing_fx {
            Page::Instrument
        } else if !self.tracker.routing.open {
            Page::Tracker
        } else if self.tracker.routing.global {
            Page::Global
        } else {
            Page::Fx
        }
    }

    fn select_page(&mut self, page: Page, bus: &Bus, rate: u32) {
        if !self.tracker.editing_fx && page == self.current_page() {
            return;
        }
        // Leaving an effect restores the selected track before opening another graph.
        if !self.tracking() {
            self.switch_view(bus, rate);
            if !self.tracking() {
                return;
            }
        }
        if page == Page::Instrument {
            self.switch_view(bus, rate);
            return;
        }
        let routing = &mut self.tracker.routing;
        routing.open = page != Page::Tracker;
        if routing.open && routing.global != (page == Page::Global) {
            routing.global = page == Page::Global;
            routing.first = 0;
        }
    }

    pub(in crate::designer) fn toolbar_click(
        &mut self,
        bus: &Bus,
        rate: u32,
        keys: &mut Keyboard,
    ) -> Result<(), String> {
        use Action::*;
        let [x, y] = self.mouse.map(|a| a as i32);
        let hit = controls(
            self.canvas.width as i32,
            self.tracking(),
            self.selected.is_some(),
        )
        .find(|c| c.hit(x, y));
        let Some(Control { action, .. }) = hit else {
            if self.tracking() && LOCAL.contains(&y) {
                self.tracker.click_timing(x, bus);
            }
            return Ok(());
        };
        match action {
            OpenSong | SaveSong => {
                keys.reset();
                self.song_file(action == SaveSong, bus, rate)?;
            }
            Transport => {
                self.tracker.play(&self.model, bus, rate)?;
                self.tracker.sync_transport(bus);
            }
            Tab(page) => self.select_page(page, bus, rate),
            Export => self.tracker.export_requested = true,
            Edit => self.tracker.edit = !self.tracker.edit,
            Project => {
                self.drag = None;
                self.draft = Some(editor::Editor::project(&self.model.project_code));
            }
            Mode => {
                if let Some(id) = self.selected {
                    self.model.set_mode(id, self.mode(id).next());
                    self.drag = None;
                }
            }
            Home => self.viewport_view = View::home(self.canvas.width),
            OpenPatch | SavePatch => {
                keys.reset();
                self.file(action == SavePatch, bus, rate)?;
            }
        }
        Ok(())
    }

    pub(in crate::designer) fn draw_toolbar(&self, s: &mut Screen) {
        use Action::*;
        let width = s.width as i32;
        let playing = self.tracker.is_playing();
        s.rect(0, 0, width, TOP as i32, 0x141d2a);
        s.rect(0, MAIN.end, width, 1, 0x354253);
        for c in controls(width, self.tracking(), self.selected.is_some()) {
            let dynamic;
            let (text, active) = match c.action {
                OpenSong => ("OPEN SONG", false),
                SaveSong => ("SAVE SONG", false),
                Transport => (if playing { "STOP" } else { "PLAY" }, playing),
                Tab(page) => {
                    let text = match page {
                        Page::Tracker => "TRACKER",
                        Page::Instrument => "INSTRUMENT",
                        Page::Global => "GLOBAL",
                        Page::Fx => "FX",
                    };
                    let active = page == self.current_page();
                    let w = c.x.end - c.x.start;
                    if active {
                        s.rect(c.x.start, c.y.start, w, c.y.end - c.y.start, 0x20363c);
                        s.rect(c.x.start, c.y.end - 2, w, 2, GREEN);
                    }
                    label(s, c.x, c.y, text, if active { GREEN } else { TEXT });
                    continue;
                }
                Export => ("F6 EXPORT", true),
                Edit => (
                    if self.tracker.edit {
                        "EDIT ON"
                    } else {
                        "EDIT OFF"
                    },
                    self.tracker.edit,
                ),
                Project => ("PROJECT DSP", !self.model.project_code.is_empty()),
                Mode => {
                    dynamic = format!("{}  >", self.mode(self.selected.unwrap()).label());
                    (dynamic.as_str(), false)
                }
                Home => {
                    dynamic = format!("{}% HOME", (100. * self.viewport_view.zoom).round());
                    (dynamic.as_str(), false)
                }
                OpenPatch => ("OPEN PATCH", false),
                SavePatch => ("SAVE PATCH AS", false),
            };
            s.rect(
                c.x.start,
                c.y.start,
                c.x.end - c.x.start,
                c.y.end - c.y.start,
                if active { GREEN } else { 0x233141 },
            );
            label(s, c.x, c.y, text, if active { BG } else { TEXT });
        }
        if self.tracking() {
            self.tracker.draw_timing(s);
        } else if let Some(id) = self.selected {
            let node = &self.model.nodes[id];
            s.text(
                156,
                43,
                &format!("#{} {:.24}", id + 1, node.type_title()),
                1,
                TEXT,
            );
            if node.global {
                s.text(408, 43, "LOCAL G", 1, GOLD);
            }
        } else {
            s.text(
                156,
                43,
                &format!(
                    "{:02} NODES   /   {:02} CABLES",
                    self.model.nodes.len(),
                    self.model.wires.len()
                ),
                1,
                DIM,
            );
        }
    }
}

// SPEC.md §25 – Gemensam verktygsrad och sidflikar
#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    use Page::*;

    fn click(d: &mut Designer, bus: &Bus, x: i32) {
        d.mouse = [x as f32, 16.];
        let mut keys = Keyboard::default();
        if d.tracking() {
            d.tracker_click(bus, 48000, &mut keys).unwrap();
        } else {
            d.press(bus, 48000, &mut keys).unwrap();
        }
    }

    fn assert_label(s: &mut Screen, c: &Control, expected: &str, color: u32) {
        assert!(c.x.end - c.x.start >= 8 * expected.len() as i32);
        let rows = c.y.start as usize * s.width..c.y.end as usize * s.width;
        let before = s.pixels[rows.clone()].to_vec();
        // Repainting every expected glyph should leave the rendered pixels unchanged.
        label(s, c.x.clone(), c.y.clone(), expected, color);
        assert!(before == s.pixels[rows], "Missing toolbar label {expected}");
    }

    #[test]
    fn song_actions_and_tabs_are_visible_in_order_and_separate_from_patch_actions() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let mut s = Screen::new(vec![0.; 640]);
        for width in [W, 1280, 1920] {
            d.viewport(width, H, [1.; 2], [0.; 2]);
            s.resize(width, H);
            for (x, page) in [(400, Tracker), (510, Instrument), (630, Global), (734, Fx)] {
                click(&mut d, &bus, x);
                d.draw(&mut s);
                let mut row = controls(width as i32, d.tracking(), false);
                let mut end = 0;
                for (action, text) in [
                    (OpenSong, "OPEN SONG"),
                    (SaveSong, "SAVE SONG"),
                    (Transport, "PLAY"),
                    (Tab(Tracker), "TRACKER"),
                    (Tab(Instrument), "INSTRUMENT"),
                    (Tab(Global), "GLOBAL"),
                    (Tab(Fx), "FX"),
                ] {
                    let c = row.next().unwrap();
                    assert_eq!(action, c.action);
                    assert!(c.x.start >= end && c.x.end <= width as i32);
                    assert_label(
                        &mut s,
                        &c,
                        text,
                        if action == Tab(page) { GREEN } else { TEXT },
                    );
                    assert!(c.hit((c.x.start + c.x.end) / 2, 16));
                    end = c.x.end;
                }
                if page == Instrument {
                    for (action, text) in [(OpenPatch, "OPEN PATCH"), (SavePatch, "SAVE PATCH AS")]
                    {
                        let c = row.find(|c| c.action == action).unwrap();
                        assert!(c.y.start >= MAIN.end && c.x.end <= width as i32);
                        assert!(c.hit(c.x.start, 46));
                        assert_label(&mut s, &c, text, TEXT);
                    }
                } else {
                    let c = row.next().unwrap();
                    assert_eq!(c.action, Export);
                    assert!(c.x.start >= end && c.x.end <= width as i32);
                    assert_label(&mut s, &c, "F6 EXPORT", BG);
                    click(&mut d, &bus, c.x.start + 1);
                    let mut calls = 0;
                    for _ in 0..2 {
                        d.route_tracker_keys(&mut Keyboard::default(), true, &bus, 48000, |_| {
                            calls += 1;
                            Ok(())
                        });
                    }
                    assert_eq!(calls, 1);
                }
            }
        }
    }

    #[test]
    fn all_direct_and_repeated_tab_changes_preserve_track_and_running_transport() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.toggle_tracker(&bus);
        d.select_column(6, &bus, 48000).unwrap();
        d.create_patch(true, &bus, 48000).unwrap();
        let patch = d.tracker.active;
        click(&mut d, &bus, 260);
        let mut live = d.model.build(48000).unwrap();
        bus.render_with_transport(
            &mut live,
            &mut vec![0f32; 12000],
            2,
            &mut Default::default(),
        );
        let pos = bus.playing_row();
        assert_eq!(pos, Some(1));
        let pages = [(400, Tracker), (510, Instrument), (630, Global), (734, Fx)];
        for (start, _) in pages {
            for (x, page) in pages {
                click(&mut d, &bus, start);
                click(&mut d, &bus, x);
                assert_eq!(d.tracking(), page != Instrument);
                assert_eq!(d.current_page(), page);
                assert_eq!(d.tracker.active, patch);
                assert_eq!(d.tracker.col, 6);
                assert_eq!(bus.playing_row(), pos);
            }
        }
        click(&mut d, &bus, 510);
        let mut s = Screen::new(vec![0.; 640]);
        d.draw(&mut s);
        let play = controls(W as i32, false, false)
            .find(|c| c.action == Transport)
            .unwrap();
        assert_label(&mut s, &play, "STOP", BG);
        click(&mut d, &bus, 260);
        assert!(bus.playing_row().is_none());
        assert!(!d.tracker.is_playing());
    }

    #[test]
    fn instrument_restores_track_after_global_or_fx_edits_and_song_save() {
        for (page, tab, add) in [(Global, 630, [590., 440.]), (Fx, 734, [630., 132.])] {
            let mut d = Designer::default();
            let bus = Bus::new();
            click(&mut d, &bus, tab);
            let instrument = d.tracker.active;
            for point in [add, [680., 132.]] {
                d.mouse = point;
                assert!(d.routing_input(true, false, &bus, 48000));
            }
            let effect = d.tracker.active;
            assert_ne!(instrument, effect);
            assert!(d.tracker.editing_fx);
            assert_eq!(d.current_page(), page);
            d.model.nodes[0].x = 123.;
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("song.json");
            d.tracker.save(&path, &d.model).unwrap();
            let (_, models) = super::super::Tracker::load(&path).unwrap();
            assert_eq!(models[effect].nodes[0].x, 123.);
            click(&mut d, &bus, 510);
            assert!(!d.tracking() && !d.tracker.editing_fx);
            assert_eq!(d.tracker.active, instrument);
            assert_eq!(
                d.tracker.instruments[effect].as_ref().unwrap().nodes[0].x,
                123.
            );
        }
    }

    #[test]
    fn modal_dialog_blocks_tab_and_transport_clicks() {
        let bus = Bus::new();
        let mut d = Designer::default();
        d.toggle_tracker(&bus);
        d.tracker.open_section(0);
        for x in [510, 260, 734] {
            click(&mut d, &bus, x);
            assert!(d.tracker_dialog_open());
            assert_eq!(d.current_page(), Tracker);
            assert!(bus.playing_row().is_none());
        }
    }
}
