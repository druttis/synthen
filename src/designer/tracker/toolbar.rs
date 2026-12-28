use super::{Bus, Designer, Keyboard, TOP, View};
use crate::screen::*;
use std::ops::Range;

const MAIN: Range<i32> = 3..31;
const LOCAL: Range<i32> = 35..59;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Tracker,
    Instrument,
    Fx,
    Dsp,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    OpenSong,
    SaveSong,
    Transport,
    Tab(Page),
    Export,
    Edit,
    NewSong,
    Home,
    NewPatch,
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

fn controls(width: i32, page: Page, tracking: bool) -> impl Iterator<Item = Control> {
    use Action::*;
    use Page::*;
    let x = 112;
    let song = page == Tracker;
    let patch = matches!(page, Instrument | Fx);
    let main = [
        Some((12..100, Transport)),
        Some((x..x + 108, Tab(Tracker))),
        Some((x + 108..x + 232, Tab(Instrument))),
        Some((x + 232..x + 310, Tab(Fx))),
        Some((x + 310..x + 384, Tab(Dsp))),
        Some((x + 384..x + 492, Tab(Settings))),
        song.then_some((width - 420..width - 324, NewSong)),
        song.then_some((width - 318..width - 216, OpenSong)),
        song.then_some((width - 210..width - 108, SaveSong)),
        song.then_some((width - 102..width - 16, Export)),
        patch.then_some((width - 420..width - 358, NewPatch)),
        patch.then_some((width - 352..width - 240, OpenPatch)),
        patch.then_some((width - 234..width - 122, SavePatch)),
        patch.then_some((width - 116..width - 16, Home)),
    ];
    main.into_iter()
        .flatten()
        .map(|(x, action)| Control { x, y: MAIN, action })
        .chain((tracking && song).then_some(Control {
            x: 12..114,
            y: LOCAL,
            action: Edit,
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
        if self.settings.open {
            Page::Settings
        } else if self.dsp_open() {
            Page::Dsp
        } else if self.tracking() {
            Page::Tracker
        } else if self.tracker.editing_fx {
            Page::Fx
        } else {
            Page::Instrument
        }
    }

    pub(super) fn open_fx(&mut self, bus: &Bus, rate: u32) {
        self.select_page(Page::Fx, bus, rate);
    }

    fn select_page(&mut self, page: Page, bus: &Bus, rate: u32) {
        if self.settings.open {
            if page == Page::Settings {
                return;
            }
            self.settings.open = false;
            self.message.clear();
        }
        if page == Page::Dsp {
            if !self.dsp_open() {
                self.open_dsp();
            }
            return;
        }
        if self.dsp_open() {
            self.leave_dsp();
        }
        if page == self.current_page() {
            return;
        }
        // Leaving an effect restores the selected track before opening another graph.
        if !self.tracking() {
            self.switch_view(bus, rate);
            if !self.tracking() {
                return;
            }
        }
        if page == Page::Settings {
            self.open_settings();
            return;
        }
        if page == Page::Fx {
            self.swap_graph(self.tracker.fx_patch());
            self.tracker.editing_fx = true;
        }
        if page != Page::Tracker {
            self.toggle_tracker(bus);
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
            self.current_page(),
            self.tracking(),
        )
        .find(|c| c.hit(x, y));
        let Some(Control { action, .. }) = hit else {
            if self.current_page() == Page::Tracker && LOCAL.contains(&y) {
                self.tracker.click_timing(x, bus, keys);
            }
            return Ok(());
        };
        match action {
            OpenSong | SaveSong => {
                keys.reset();
                self.song_file(action == SaveSong, bus, rate)?;
            }
            Transport => {
                self.tracker.play(&self.model, bus)?;
                self.tracker.sync_transport(bus);
            }
            Tab(page) => self.select_page(page, bus, rate),
            Export => self.tracker.export_requested = true,
            Edit => self.tracker.edit = !self.tracker.edit,
            NewSong => {
                keys.reset();
                bus.send(synthen::live::Event::ReleaseKeyboard);
                let confirmed = rfd::MessageDialog::new()
                    .set_title("New Song")
                    .set_description("Replace the current song? Unsaved changes will be lost.")
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes;
                self.new_song(confirmed, bus, rate, keys)?;
            }
            Home => self.viewport_view = View::home(self.canvas.width),
            NewPatch => {
                keys.reset();
                bus.send(synthen::live::Event::ReleaseKeyboard);
                let confirmed = rfd::MessageDialog::new()
                    .set_title("New Patch")
                    .set_description(if self.tracker.editing_fx {
                        "Reset the shared FX patch to Stereo In → Audio Output? Current FX edits will be lost."
                    } else {
                        "Clear this instrument patch for all tracks using it? All nodes and cables will be lost."
                    })
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes;
                self.new_patch(confirmed, bus, rate)?;
            }
            OpenPatch | SavePatch => {
                keys.reset();
                self.file(action == SavePatch, bus, rate)?;
            }
        }
        Ok(())
    }

    fn new_song(
        &mut self,
        confirmed: bool,
        bus: &Bus,
        rate: u32,
        keys: &mut Keyboard,
    ) -> Result<(), String> {
        if confirmed {
            self.refresh_output();
            let mut tracker = super::Tracker::default();
            tracker
                .project
                .set_sample_rate(self.output_rates().preferred())?;
            self.install_song(
                tracker.project,
                tracker
                    .instruments
                    .into_iter()
                    .map(Option::unwrap_or_default)
                    .collect(),
                bus,
                rate,
            )?;
            keys.set_octave(4);
            self.message.clear();
        }
        Ok(())
    }

    pub(in crate::designer) fn draw_toolbar(&self, s: &mut Screen) {
        use Action::*;
        let width = s.width as i32;
        let playing = self.tracker.is_playing();
        s.rect(0, 0, width, TOP as i32, 0x141d2a);
        s.rect(0, MAIN.end, width, 1, 0x354253);
        for c in controls(width, self.current_page(), self.tracking()) {
            let dynamic;
            let (text, active) = match c.action {
                OpenSong => ("OPEN SONG", false),
                SaveSong => ("SAVE SONG", false),
                Transport => (if playing { "STOP" } else { "PLAY" }, playing),
                Tab(page) => {
                    let text = match page {
                        Page::Tracker => "TRACKER",
                        Page::Instrument => "INSTRUMENT",
                        Page::Fx => "FX",
                        Page::Dsp => "DSP",
                        Page::Settings => "SETTINGS",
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
                Export => ("EXPORT", true),
                Edit => (
                    if self.tracker.edit {
                        "EDIT ON"
                    } else {
                        "EDIT OFF"
                    },
                    self.tracker.edit,
                ),
                NewSong => ("NEW SONG", false),
                Home => {
                    dynamic = format!("{}% HOME", (100. * self.viewport_view.zoom).round());
                    (dynamic.as_str(), false)
                }
                NewPatch => ("NEW", false),
                OpenPatch => ("OPEN PATCH", false),
                SavePatch => ("SAVE PATCH", false),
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
        if self.dsp_open() || self.settings.open {
            return;
        }
        if self.tracking() {
            self.tracker.draw_timing(s);
        } else {
            let name = &self.tracker.project.patches()[self.tracker.active].name;
            s.text(12, 43, &format!("{name:.24}"), 1, GREEN);
        }
        if !self.tracking()
            && let Some(id) = self.selected
        {
            let node = &self.model.nodes[id];
            s.text(
                220,
                43,
                &format!("#{} {:.24}", id + 1, node.type_title()),
                1,
                TEXT,
            );
            if node.global {
                s.text(454, 43, "LOCAL G", 1, GOLD);
            }
        }
    }
}

// SPEC.md §25 – Gemensam verktygsrad och sidflikar, §33 – Flikverktyg och hjälprader
#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    use Page::*;

    fn click(d: &mut Designer, bus: &Bus, x: i32) {
        d.mouse = [x as f32, 16.];
        let mut keys = Keyboard::default();
        if d.dsp_open() {
            d.toolbar_click(bus, 48000, &mut keys).unwrap();
        } else if d.tracking() {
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

    // SPEC.md §39.1 – Inställningar per låt
    #[test]
    fn song_actions_and_tabs_are_visible_in_order_and_separate_from_patch_actions() {
        let bus = Bus::new();
        let mut d = Designer::default();
        let mut s = Screen::new(vec![0.; 640]);
        for width in [W, 1280, 1920] {
            d.viewport(width, H, [1.; 2], [0.; 2]);
            s.resize(width, H);
            for (x, page) in [
                (166, Tracker),
                (282, Instrument),
                (383, Fx),
                (459, Dsp),
                (548, Settings),
            ] {
                click(&mut d, &bus, x);
                assert_eq!(d.current_page(), page);
                d.draw(&mut s);
                let mut expected = vec![(Transport, "PLAY")];
                expected.extend([
                    (Tab(Tracker), "TRACKER"),
                    (Tab(Instrument), "INSTRUMENT"),
                    (Tab(Fx), "FX"),
                    (Tab(Dsp), "DSP"),
                    (Tab(Settings), "SETTINGS"),
                ]);
                if page == Tracker {
                    expected.extend([
                        (NewSong, "NEW SONG"),
                        (OpenSong, "OPEN SONG"),
                        (SaveSong, "SAVE SONG"),
                        (Export, "EXPORT"),
                    ]);
                }
                let home = format!("{}% HOME", (100. * d.viewport_view.zoom).round());
                if matches!(page, Instrument | Fx) {
                    expected.extend([
                        (NewPatch, "NEW"),
                        (OpenPatch, "OPEN PATCH"),
                        (SavePatch, "SAVE PATCH"),
                        (Home, home.as_str()),
                    ]);
                }
                let mut end = 0;
                for c in controls(width as i32, page, d.tracking()).filter(|c| c.y == MAIN) {
                    assert!(c.x.start >= end && c.x.end <= width as i32);
                    end = c.x.end;
                    let (action, text) = expected.remove(0);
                    assert_eq!(action, c.action);
                    assert_label(
                        &mut s,
                        &c,
                        text,
                        if action == Tab(page) {
                            GREEN
                        } else if action == Export {
                            BG
                        } else {
                            TEXT
                        },
                    );
                    assert!(c.hit(c.x.start, 16));
                    if action == Export {
                        click(&mut d, &bus, c.x.start);
                        let mut calls = 0;
                        for _ in 0..2 {
                            d.route_tracker_keys(
                                &mut Keyboard::default(),
                                true,
                                &bus,
                                48000,
                                |_| {
                                    calls += 1;
                                    Ok(())
                                },
                            );
                        }
                        assert_eq!(calls, 1);
                    }
                }
                assert!(expected.is_empty());
                if matches!(page, Tracker | Instrument | Fx) {
                    assert_eq!(end, width as i32 - 16);
                }
            }
        }
    }

    // SPEC.md §40 – NEW i patchredigeraren
    #[test]
    fn new_patch_confirms_and_replaces_in_place() {
        let mut d = Designer::default();
        let bus = Bus::new();
        click(&mut d, &bus, 282);
        let instrument = d.tracker.active;
        let count = d.tracker.project.patches().len();
        let code = d.model.project_code.clone();
        d.selected = Some(0);
        d.new_patch(false, &bus, 48000).unwrap();
        assert_eq!(d.selected, Some(0));
        assert!(!d.model.nodes.is_empty());
        d.new_patch(true, &bus, 48000).unwrap();
        assert!(d.model.nodes.is_empty() && d.model.wires.is_empty());
        assert_eq!(d.selected, None);
        assert_eq!(d.tracker.active, instrument);
        assert_eq!(d.tracker.project.tracks()[0].patch.index(), instrument);
        assert_eq!(d.tracker.project.patches().len(), count);
        assert_eq!(d.model.project_code, code);
        click(&mut d, &bus, 383);
        d.model.nodes[0].x = 12345.;
        d.model.wires.clear();
        d.new_patch(false, &bus, 48000).unwrap();
        assert_eq!(d.model.nodes[0].x, 12345.);
        assert!(d.model.wires.is_empty());
        d.new_patch(true, &bus, 48000).unwrap();
        assert_eq!(d.model.nodes.len(), 2);
        assert_eq!(d.model.wires.len(), 2);
        assert_eq!(d.model.nodes[0].type_name.as_deref(), Some("Stereo In"));
        click(&mut d, &bus, 282);
        assert!(d.model.nodes.is_empty());
    }

    #[test]
    fn new_song_requires_confirmation_and_restores_start_patch() {
        let mut d = Designer::with_four_tracks();
        let bus = Bus::new();
        let mut keys = Keyboard::default();
        d.model.nodes[0].x = 12345.;
        // SPEC.md §39.1 – Inställningar per låt
        d.set_output_rates(crate::device::OutputRates {
            name: "Test output".into(),
            default_rate: Some(44100),
            ranges: vec![(44100, 44100)],
        });
        d.tracker.project.set_voice_management(false);
        d.new_song(false, &bus, 48000, &mut keys).unwrap();
        assert_eq!(d.tracker.project.tracks().len(), 4);
        assert_eq!(d.model.nodes[0].x, 12345.);
        d.new_song(true, &bus, 48000, &mut keys).unwrap();
        assert_eq!(d.tracker.project.tracks().len(), 1);
        assert_eq!(d.song_rate(), 44100);
        assert!(d.tracker.project.voice_management());
        assert_eq!(
            serde_json::to_value(&d.model).unwrap(),
            serde_json::to_value(Designer::default().model).unwrap()
        );
    }

    #[test]
    fn all_direct_and_repeated_tab_changes_preserve_track_and_running_transport() {
        let bus = Bus::new();
        let mut d = Designer::with_four_tracks();
        d.toggle_tracker(&bus);
        d.select_column(6, &bus, 48000).unwrap();
        d.create_patch(true, &bus, 48000).unwrap();
        let patch = d.tracker.active;
        click(&mut d, &bus, 50);
        let mut live = d.model.build(48000).unwrap();
        bus.render_with_transport(
            &mut live,
            &mut vec![0f32; 12000],
            2,
            &mut Default::default(),
        );
        let pos = bus.playing_row();
        assert_eq!(pos, Some(1));
        let pages = [
            (166, Tracker),
            (282, Instrument),
            (383, Fx),
            (459, Dsp),
            (548, Settings),
        ];
        for (start, _) in pages {
            for (x, page) in pages {
                click(&mut d, &bus, start);
                click(&mut d, &bus, x);
                if page != Dsp {
                    assert_eq!(d.tracking(), matches!(page, Tracker | Settings));
                }
                assert_eq!(d.current_page(), page);
                let expected = if d.tracker.editing_fx {
                    d.tracker.fx_patch()
                } else {
                    patch
                };
                assert_eq!(d.tracker.active, expected);
                assert_eq!(d.tracker.project.tracks()[2].patch.index(), patch);
                assert_eq!(d.tracker.col, 6);
                assert_eq!(bus.playing_row(), pos);
            }
        }
        click(&mut d, &bus, 282);
        let mut s = Screen::new(vec![0.; 640]);
        d.draw(&mut s);
        let play = controls(W as i32, Instrument, false)
            .find(|c| c.action == Transport)
            .unwrap();
        assert_label(&mut s, &play, "STOP", BG);
        click(&mut d, &bus, 50);
        assert!(bus.playing_row().is_none());
        assert!(!d.tracker.is_playing());
    }

    // SPEC.md §38.1 – FX-fliken och startgrafen
    #[test]
    fn instrument_restores_track_after_fx_edits_and_song_save() {
        let mut d = Designer::default();
        let bus = Bus::new();
        let instrument = d.tracker.active;
        click(&mut d, &bus, 383);
        let effect = d.tracker.active;
        assert_ne!(instrument, effect);
        assert!(d.tracker.editing_fx);
        assert_eq!(d.current_page(), Fx);
        assert_eq!(
            controls(W as i32, Fx, d.tracking())
                .skip(6)
                .take(4)
                .map(|c| c.action)
                .collect::<Vec<_>>(),
            [NewPatch, OpenPatch, SavePatch, Home]
        );
        d.model.nodes[0].x = 123.;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (_, models) = super::super::Tracker::load(&path).unwrap();
        assert_eq!(models[effect].nodes[0].x, 123.);
        click(&mut d, &bus, 282);
        assert!(!d.tracking() && !d.tracker.editing_fx);
        assert_eq!(d.tracker.active, instrument);
        assert_eq!(
            d.tracker.instruments[effect].as_ref().unwrap().nodes[0].x,
            123.
        );
    }

    // SPEC.md §38.1 – FX-fliken och startgrafen, §38.2 – Spårbindningar
    #[test]
    fn fx_graph_stays_out_of_search_and_live_patch_changes_keep_the_instrument() {
        use crate::preview::Transport;
        use synthen::live::Event;
        let mut d = Designer::default();
        let bus = Bus::new();
        d.toggle_tracker(&bus);
        d.create_patch(true, &bus, 48000).unwrap();
        d.tracker.search = Some("Master".into());
        assert!(super::super::view::filtered(&d.tracker).is_empty());
        d.tracker.search = None;
        let mut instrument = d.model.clone();
        instrument.nodes.truncate(1);
        instrument.wires.clear();
        instrument
            .set_code(0, "audioout l,r; l=0.25; r=0.5;")
            .unwrap();
        d.replace(instrument, &bus, 48000).unwrap();
        let mut live = d.model.build(48000).unwrap();
        let mut transport = Transport::default();
        let mut frame = || {
            let mut audio = [0f32; 2];
            bus.render_with_transport(&mut live, &mut audio, 2, &mut transport);
            audio
        };
        bus.send(Event::On {
            key: 1,
            note: 49,
            velocity: 128,
        });
        assert_eq!(frame(), [0.25, 0.5]);
        click(&mut d, &bus, 383);
        assert_eq!(frame(), [0.25, 0.5]);
        let mut graph = d.model.clone();
        graph.wires.clear();
        graph.nodes.truncate(1);
        graph
            .set_code(0, "audioin a,b; audioout l,r; l=b; r=a;")
            .unwrap();
        d.replace(graph, &bus, 48000).unwrap();
        assert_eq!(frame(), [0.5, 0.25]);
        click(&mut d, &bus, 282);
        assert_eq!(frame(), [0.5, 0.25]);
        assert_eq!(d.tracker.active, 1);
    }

    // SPEC.md §38.2 – Spårbindningar
    #[test]
    fn adding_named_inputs_is_atomic_and_locked_while_playing() {
        use crate::designer::model::Unit;
        let mut d = Designer::default();
        let bus = Bus::new();
        click(&mut d, &bus, 383);
        let mut edited = d.model.clone();
        edited.add(Unit::FxMono, 100., 360.);
        d.tracker.play(&d.model, &bus).unwrap();
        assert!(d.replace(edited.clone(), &bus, 48000).is_err());
        assert!(d.tracker.project.fx_inputs().is_empty());
        assert!(d.model.fx_inputs().is_empty());
        bus.stop();
        d.replace(edited, &bus, 48000).unwrap();
        let id = d.tracker.project.fx_inputs()[0].id;
        d.tracker.project.set_track_input(0, id).unwrap();
        d.replace(
            crate::designer::model::Model::new_fx().unwrap(),
            &bus,
            48000,
        )
        .unwrap();
        assert_eq!(d.tracker.project.track_input(0), 0);
    }

    #[test]
    fn modal_dialog_blocks_tab_and_transport_clicks() {
        let bus = Bus::new();
        let mut d = Designer::with_four_tracks();
        d.toggle_tracker(&bus);
        d.tracker.open_section(0);
        for x in [282, 50, 383] {
            click(&mut d, &bus, x);
            assert!(d.tracker_dialog_open());
            assert_eq!(d.current_page(), Tracker);
            assert!(bus.playing_row().is_none());
        }
    }
}
