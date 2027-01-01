use super::{Model, Project, Tracker, signals};
use std::path::Path;
use synthen::project::{MASTER, TRACKER_ROWS, TRACKER_RPB};

#[derive(serde::Serialize)]
struct SavedSong<'a> {
    version: u32,
    project: &'a Project,
    instruments: Vec<&'a Model>,
}

#[derive(serde::Deserialize)]
struct Song {
    version: u32,
    project: Project,
    instrument: Option<Model>,
    instruments: Option<Vec<Model>>,
}

impl super::Designer {
    pub(super) fn open_song(
        &mut self,
        path: &Path,
        bus: &super::Bus,
        rate: u32,
    ) -> Result<bool, String> {
        self.open_song_with(path,bus,rate,|saved,default| {
            rfd::MessageDialog::new()
                .set_title("Unsupported sample rate")
                .set_description(format!("This output does not support {saved} Hz. Open the song at the device default of {default} Hz instead? The file will stay unchanged until you save."))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()==rfd::MessageDialogResult::Yes
        })
    }

    fn open_song_with(
        &mut self,
        path: &Path,
        bus: &super::Bus,
        rate: u32,
        confirm: impl FnOnce(u32, u32) -> bool,
    ) -> Result<bool, String> {
        let (mut project, models) = Tracker::load(path)?;
        self.refresh_output();
        let output = self.output_rates();
        let saved = project.sample_rate();
        if !output.offline() && !output.supports(saved) {
            let default = output
                .default_rate
                .filter(|&d| output.supports(d))
                .ok_or("Unsupported song rate and no default output format")?;
            if !confirm(saved, default) {
                return Ok(false);
            }
            project.set_sample_rate(default)?;
        }
        self.install_song(project, models, bus, rate)?;
        Ok(true)
    }

    pub(in crate::designer) fn apply_project_code(
        &mut self,
        code: String,
        bus: &super::Bus,
        rate: u32,
    ) -> Result<(), String> {
        if code != self.tracker.project.project_code() {
            let mut project = self.tracker.project.clone();
            project.set_project_code(code)?;
            let context: std::sync::Arc<str> = project.project_code().into();
            let mut models = Vec::with_capacity(self.tracker.instruments.len());
            for (index, slot) in self.tracker.instruments.iter().enumerate() {
                let mut next = if index == self.tracker.active {
                    self.model.clone()
                } else {
                    slot.clone().ok_or("Missing patch")?
                };
                next.project_code = context.clone();
                // Recheck unused patches too, before queueing any audio changes.
                next.graph()
                    .map_err(|error| format!("Patch {}: {error}", index + 1))?;
                models.push((index, next));
            }
            self.replace_models_in(models, Some(&project), bus, rate)?;
            self.tracker.project = project;
            self.sync_node_names();
        }
        self.message = "Project DSP applied".into();
        self.draft = None;
        Ok(())
    }
}

impl Tracker {
    pub(super) fn save(&self, path: &Path, model: &Model) -> Result<(), String> {
        if self.instruments.len() != self.project.patches().len()
            || !matches!(self.instruments.get(self.active), Some(None))
        {
            return Err("Invalid patch pool".into());
        }
        let mut instruments = Vec::with_capacity(self.instruments.len());
        for (index, slot) in self.instruments.iter().enumerate() {
            let patch = if index == self.active {
                model
            } else {
                slot.as_ref().ok_or("Missing patch")?
            };
            let inputs = patch.fx_inputs();
            if index == self.fx_patch() {
                if self.project.fx_inputs() != inputs {
                    return Err("FX inputs do not match the current graph".into());
                }
            } else if !inputs.is_empty() {
                return Err("Named FX inputs belong to the FX patch".into());
            }
            patch
                .graph()?
                .compile_with_capacity(self.project.sample_rate(), 16)?;
            instruments.push(patch);
        }
        signals::validate(&self.project, &instruments)?;
        let data = serde_json::to_vec_pretty(&SavedSong {
            version: 3,
            project: &self.project,
            instruments,
        })
        .map_err(|e| e.to_string())?;
        Model::write_document(path, &data)
    }

    pub(super) fn load(path: &Path) -> Result<(Project, Vec<Model>), String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let song: Song = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let mut p = song.project;
        if p.lanes().len() != 1 {
            return Err("Songs with extra FX lanes are no longer supported".into());
        }
        let instruments = match (song.version, song.instrument, song.instruments) {
            (1, Some(model), None) => vec![model],
            (2 | 3, None, Some(pool)) => pool,
            _ => return Err("Unsupported song format".into()),
        };
        if !TRACKER_RPB.contains(&p.rows_per_beat())
            || !TRACKER_ROWS.contains(&p.rows())
            || !(30..=300).contains(&p.bpm())
            || p.sequence().is_empty()
            || p.tracks().is_empty()
            || instruments.len() != p.patches().len()
        {
            return Err("Unsupported tracker layout or patch count".into());
        }
        let mut models = Vec::with_capacity(instruments.len() + 1);
        let code: std::sync::Arc<str> = p.project_code().into();
        let mut track_types = vec![None; instruments.len()];
        for (i, track) in p.tracks().iter().enumerate() {
            let value = p.is_value(i);
            let mode = &mut track_types[track.patch.index()];
            if mode.replace(value).is_some_and(|old| old != value) {
                return Err("Note and Value tracks need separate patches".into());
            }
        }
        for (mut instrument, mode) in instruments.into_iter().zip(track_types) {
            instrument.project_code = code.clone();
            let model = instrument.restore_version(song.version < 3)?;
            let graph = model.graph()?;
            if let Some(value) = mode {
                graph.validate_track(value)?;
            }
            graph.compile_with_capacity(p.sample_rate(), 16)?;
            models.push(model);
        }
        // Keep instrument indices contiguous. Legacy Master may be absent, in
        // the middle of the pool, or shared with one or more tracks.
        let master = p.lanes()[MASTER.index()].patch;
        let fx = if let Some(id) = master {
            if p.tracks().iter().any(|t| t.patch == id) {
                models[id.index()].clone()
            } else {
                p.remove_patch(id).ok_or("Invalid Master patch")?;
                models.remove(id.index())
            }
        } else {
            let mut fx = Model::new_fx()?;
            fx.project_code = code;
            fx
        };
        if models.iter().any(|m| !m.fx_inputs().is_empty()) {
            return Err("Named FX inputs belong to the FX patch".into());
        }
        let inputs = fx.fx_inputs();
        if p.shared_fx() && p.fx_inputs() != inputs {
            return Err("FX inputs do not match the saved graph".into());
        }
        p.set_fx_inputs(inputs)?;
        let id = p.add_patch("Master");
        p.configure_lane(MASTER, Some(id), None)
            .ok_or("Invalid Master")?;
        models.push(fx);
        signals::validate(&p, &models.iter().collect::<Vec<_>>())?;
        crate::designer::node_pool::validate_type_ids(&models)?;
        Ok((p, models))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // SPEC.md §111 – Note Track och Value Track
    #[test]
    fn song_load_checks_track_type_against_assigned_patch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("track-types.json");
        let mut d = crate::designer::Designer::default();
        for value in [false, true] {
            d.tracker.project.set_value_track(0, value).unwrap();
            let model = if value {
                Model::new_value().unwrap()
            } else {
                Model::default()
            };
            d.tracker.save(&path, &model).unwrap();
            assert_eq!(Tracker::load(&path).unwrap().0.is_value(0), value);
            let mut song: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            song["project"]["value_tracks"] = json!([!value]);
            std::fs::write(&path, song.to_string()).unwrap();
            assert!(Tracker::load(&path).is_err());
        }
    }

    // SPEC.md §39.3 – Matchande ljudström utan omsampling
    #[test]
    fn unsupported_rate_requires_consent_before_installing_only_the_copy() {
        use crate::{designer::Designer, device::OutputRates, preview::Bus};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rate.json");
        let mut source = Designer::default();
        source.tracker.project.set_sample_rate(32000).unwrap();
        source.tracker.project.set_voice_management(false);
        source.tracker.save(&path, &source.model).unwrap();
        let original = std::fs::read(&path).unwrap();
        let mut reconnect = Designer::default();
        reconnect.follow_output(|| OutputRates {
            name: "Reconnected".into(),
            default_rate: Some(48000),
            ranges: vec![(48000, 48000)],
        });
        reconnect.set_output_rates(OutputRates::default());
        let installed = reconnect
            .open_song_with(&path, &Bus::new(), 48000, |saved, default| {
                assert_eq!((saved, default), (32000, 48000));
                false
            })
            .unwrap();
        assert!(!installed);
        assert_eq!(reconnect.song_rate(), 48000);
        let mut d = Designer::default();
        d.set_output_rates(OutputRates {
            name: "Test".into(),
            default_rate: Some(44100),
            ranges: vec![(44100, 44100), (48000, 48000)],
        });
        let bus = Bus::new();
        let opened = d
            .open_song_with(&path, &bus, 48000, |saved, default| {
                assert_eq!((saved, default), (32000, 44100));
                false
            })
            .unwrap();
        assert!(!opened);
        assert_eq!(d.song_rate(), 48000);
        assert!(d.tracker.project.voice_management());
        assert!(d.open_song_with(&path, &bus, 48000, |_, _| true).unwrap());
        assert_eq!(d.song_rate(), 44100);
        assert!(!d.tracker.project.voice_management());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(Tracker::load(&path).unwrap().0.sample_rate(), 32000);
        d.set_output_rates(OutputRates::default());
        d.open_song_with(&path, &bus, 44100, |_, _| panic!("offline"))
            .unwrap();
        assert_eq!(d.song_rate(), 32000);
        d.set_output_rates(OutputRates {
            name: "Test".into(),
            default_rate: Some(44100),
            ranges: vec![(32000, 48000)],
        });
        d.open_song_with(&path, &bus, 32000, |_, _| panic!("supported"))
            .unwrap();
        assert_eq!(d.song_rate(), 32000);
    }

    // SPEC.md §39.2 – En gemensam DSP-frekvens
    #[test]
    fn rate_switch_rebuilds_preview_and_shared_fx_before_next_note() {
        use crate::{
            designer::Designer,
            preview::{Bus, Transport},
        };
        let mut d = Designer::default();
        let bus = Bus::new();
        d.apply_project_code(
            "global float tick; fn pre_sample() { tick=DT; }".into(),
            &bus,
            48000,
        )
        .unwrap();
        d.model.wires.clear();
        d.model.nodes.truncate(1);
        d.model.set_code(0, "audioout l,r; l=DT; r=tick;").unwrap();
        let master = d.tracker.fx_patch();
        let fx = d.tracker.instruments[master].as_mut().unwrap();
        fx.wires.clear();
        fx.nodes.truncate(1);
        fx.set_code(0, "audioin a,b; audioout l,r; l=a; r=b+DT;")
            .unwrap();
        let mut pool = d.model.build(48000).unwrap();
        let mut transport = Transport::default();
        for rate in [32000, 44100, 96000, 48000] {
            bus.collect();
            d.change_sample_rate(rate, &bus).unwrap();
            assert!(bus.playing_row().is_none());
            bus.send(synthen::live::Event::On {
                key: 1,
                note: 49,
                velocity: 128,
            });
            let mut audio = [0f32; 8];
            bus.render_with_transport(&mut pool, &mut audio, 2, &mut transport);
            let dt = 1. / rate as f32;
            assert_eq!(&audio[6..], &[dt, dt + dt]);
        }
        assert!(d.change_sample_rate(0, &bus).is_err());
        assert_eq!(d.song_rate(), 48000);
    }

    // SPEC.md §80 – Gemensam Stereo In, §38.2 – Spårbindningar
    #[test]
    fn restoring_default_stereo_preserves_extra_track_destination() {
        use crate::{
            designer::{Designer, model::Unit},
            preview::Bus,
        };
        let mut d = Designer::with_four_tracks();
        let bus = Bus::new();
        d.open_fx(&bus, 48000);
        let mut fx = Model::new_fx().unwrap();
        let extra = fx.add(Unit::FxStereo, 48., 180.);
        let dest = fx.nodes[extra].fx_input.as_ref().unwrap().clone();
        d.replace(fx, &bus, 48000).unwrap();
        d.tracker.project.set_track_input(1, dest.id).unwrap();
        let mut fx = d.model.clone();
        fx.remove(0);
        d.replace(fx, &bus, 48000).unwrap();
        assert_eq!(d.tracker.project.track_input(1), dest.id);
        let mut fx = d.model.clone();
        let standard = fx.add(Unit::FxStereo, 48., 56.);
        assert!(fx.nodes[standard].fx_input.is_none());
        d.replace(fx, &bus, 48000).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stereo.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (project, models) = Tracker::load(&path).unwrap();
        assert_eq!(project.track_input(0), 0);
        assert_eq!(project.track_input(1), dest.id);
        let restored = &models[d.tracker.fx_patch()];
        assert_eq!(restored.fx_inputs(), vec![dest]);
        assert_eq!(restored.nodes[standard].unit, Unit::FxStereo);
        assert!(restored.nodes[standard].fx_input.is_none());
    }

    // SPEC.md §38.2 – Spårbindningar, §38.5 – Låtfiler
    #[test]
    fn standalone_fx_input_name_is_trimmed_before_song_round_trip() {
        use crate::{
            designer::{Designer, model::Unit},
            preview::Bus,
        };

        let dir = tempfile::tempdir().unwrap();
        let patch = dir.path().join("fx.json");
        let song = dir.path().join("song.json");
        let mut fx = Model::new_fx().unwrap();
        let id = fx.add(Unit::FxMono, 48., 180.);
        fx.nodes[id].fx_input.as_mut().unwrap().name = "  Hall  ".into();
        fx.save(&patch).unwrap();

        let mut d = Designer::default();
        let bus = Bus::new();
        d.open_fx(&bus, 48000);
        d.open_patch(&patch, &bus, 48000).unwrap();
        assert_eq!(d.model.fx_inputs()[0].name, "Hall");
        let input = d.model.fx_inputs()[0].id;
        d.tracker.project.set_track_input(0, input).unwrap();
        d.tracker.save(&song, &d.model).unwrap();
        let (project, models) = Tracker::load(&song).unwrap();
        assert_eq!(project.track_input(0), input);
        assert_eq!(project.fx_inputs()[0].name, "Hall");
        assert_eq!(
            models[d.tracker.fx_patch()].fx_inputs(),
            project.fx_inputs()
        );
    }

    // SPEC.md §36.2 – Kompatibilitet och öppna frågor
    #[test]
    fn retired_global_routing_is_rejected_before_replacing_the_open_song() {
        use crate::{designer::Designer, preview::Bus};

        let mut d = Designer::with_four_tracks();
        let bus = Bus::new();
        d.model.nodes[0].x = 142.;
        let original = d.model.clone();
        let project = serde_json::to_value(&d.tracker.project).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old-song.json");
        Tracker::default().save(&path, &Model::default()).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut reject = |doc: serde_json::Value| {
            let bytes = serde_json::to_vec(&doc).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            let error = d.open_song(&path, &bus, 48000).unwrap_err();
            assert!(error.contains("Global"), "{error}");
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert_eq!(serde_json::to_value(&d.tracker.project).unwrap(), project);
            assert_eq!(d.model, original);
        };
        let mut lanes = saved.clone();
        lanes["project"]["globals"] = json!([0]);
        lanes["project"]["global_returns"] = json!([0]);
        reject(lanes);
        for unit in ["GlobalInput", "GlobalOutput"] {
            let mut doc = saved.clone();
            doc["instruments"][0]["nodes"][0]["unit"] = json!(unit);
            reject(doc);
        }
        for source in [
            "globalin pulse; out value; value = pulse;",
            "globalout pulse; pulse = 1;",
        ] {
            let mut doc = saved.clone();
            doc["instruments"][0] = json!({
                "nodes":[{"unit":"Code", "source":source, "values":[], "x":0, "y":0}],
                "wires":[]
            });
            reject(doc);
        }
    }

    // SPEC.md §36.4 – Automatisk pre_sample i projektkod
    #[test]
    fn stopped_preview_runs_project_hook_after_loading_without_fx() {
        use crate::{
            designer::Designer,
            preview::{Bus, Transport},
        };
        let mut d = Designer::default();
        let rate = 48000;
        d.apply_project_code(
            "global float g; fn pre_sample() { g+=0.125; }".into(),
            &Bus::new(),
            rate,
        )
        .unwrap();
        d.model.wires.clear();
        d.model.nodes.truncate(1);
        d.model.set_code(0, "audioout l,r; l=g; r=g;").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pre.json");
        d.tracker.save(&path, &d.model).unwrap();
        let mut opened = Designer::default();
        let bus = Bus::new();
        opened.open_song(&path, &bus, rate).unwrap();
        let mut transport = Transport::default();
        let mut pool = opened.model.build(rate).unwrap();
        let mut audio = [0f32; 4];
        bus.render_with_transport(&mut pool, &mut audio, 2, &mut transport);
        bus.send(synthen::live::Event::On {
            key: 1,
            note: 49,
            velocity: 128,
        });
        bus.render_with_transport(&mut pool, &mut audio, 2, &mut transport);
        assert_eq!(audio, [0.375, 0.375, 0.5, 0.5]);
    }

    // SPEC.md §36.4 – Automatisk pre_sample i projektkod
    #[test]
    fn dsp_edits_install_replace_and_remove_pre_sample_in_preview_and_playback() {
        use crate::{
            designer::Designer,
            preview::{Bus, Transport},
        };

        for playing in [false, true] {
            let mut d = Designer::with_four_tracks();
            let bus = Bus::new();
            let rate = 44100;
            d.tracker.project.set_sample_rate(rate).unwrap();
            let base = "accum float send;";
            d.apply_project_code(base.into(), &bus, rate).unwrap();
            let mut master = d.model.clone();
            master.wires.clear();
            master.nodes.truncate(1);
            master.set_code(0, "audioout l,r; l=send; r=send;").unwrap();
            let index = d.tracker.fx_patch();
            d.tracker.instruments[index] = Some(master);
            if playing {
                d.tracker.play(&d.model, &bus).unwrap();
            }
            let mut transport = Transport::default();
            let mut pool = d.model.build(rate).unwrap();
            for (hook, level) in [
                ("fn pre_sample() { send += 0.125; }", 0.125),
                ("fn pre_sample() { send += DT; }", 1. / rate as f32),
                ("", 0.),
            ] {
                let code = format!("{base} {hook}");
                d.apply_project_code(code, &bus, rate).unwrap();
                for _ in 0..2 {
                    let mut audio = [0f32; 6];
                    bus.render_with_transport(&mut pool, &mut audio, 2, &mut transport);
                    assert_eq!(audio, [level; 6], "playing={playing}");
                }
            }
        }
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn shared_and_detached_types_survive_song_reload_across_patches() {
        use crate::{designer::Designer, preview::Bus};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("types.json");
        let bus = Bus::new();
        let mut d = Designer::default();
        d.rename_type(0, "Lead").unwrap();
        d.create_patch(true, &bus, 48000).unwrap();
        d.make_unique(0).unwrap();
        d.create_patch(true, &bus, 48000).unwrap();
        d.tracker.save(&path, &d.model).unwrap();
        let (project, models) = Tracker::load(&path).unwrap();
        let mut reopened = Designer::default();
        reopened.install_song(project, models, &bus, 48000).unwrap();
        assert_eq!(
            reopened.node_type_stats(0).unwrap(),
            ("Lead#2".into(), 2, 1)
        );
        let changed = "out value; value = 0.125;";
        reopened
            .apply_group("Lead#2", changed, &bus, 48000)
            .unwrap();
        assert_eq!(
            reopened.node_type_stats(0).unwrap(),
            ("Lead#2".into(), 2, 0)
        );
        assert_eq!(reopened.model.nodes[0].source(), changed);
        reopened.activate_patch(1, &bus, 48000).unwrap();
        assert_eq!(reopened.model.nodes[0].source(), changed);
        reopened.activate_patch(0, &bus, 48000).unwrap();
        assert_ne!(reopened.model.nodes[0].source(), changed);
        assert_eq!(reopened.node_type_stats(0).unwrap(), ("Lead".into(), 1, 0));
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn conflicting_dsp_for_one_type_id_is_rejected_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad-types.json");
        let mut model = Model::default();
        for node in &mut model.nodes[..2] {
            node.type_id = Some("unique:1".into());
        }
        Tracker::default().save(&path, &model).unwrap();
        assert!(Tracker::load(&path).is_err());
    }

    // SPEC.md §17.6 – Project DSP-editor, §17.9 – Verifiering
    #[test]
    fn project_dsp_apply_validates_inactive_patches_and_round_trips() {
        use crate::designer::{Designer, editor::Editor, model::Unit};
        use crate::preview::Bus;
        use synthen::vm::Frame;

        let mut d = Designer::default();
        let bus = Bus::new();
        let code =
            "global int counter = 0; fn next() { counter = counter + 1; return float(counter); }";
        d.draft = Some(Editor::project(code));
        d.apply_code(&bus, 48000).unwrap();
        assert!(d.draft.is_none());
        assert_eq!(d.tracker.project.project_code(), code);

        d.create_patch(false, &bus, 48000).unwrap();
        assert_eq!(&*d.model.project_code, code);
        let id = d.model.add(Unit::Code, 0., 0.);
        d.draft = Some(Editor::new(Some(id), "out value; value = next();".into()));
        d.apply_code(&bus, 48000).unwrap();
        d.activate_patch(0, &bus, 48000).unwrap();

        // Removing the helper breaks only the inactive patch.
        for invalid in ["", "fn invalid() { return ; }"] {
            d.draft = Some(Editor::project(invalid));
            assert!(d.apply_code(&bus, 48000).is_err());
            assert_eq!(d.draft.as_ref().unwrap().source(), invalid);
            assert_eq!(d.tracker.project.project_code(), code);
            assert_eq!(&*d.model.project_code, code);
            assert_eq!(
                &*d.tracker.instruments[1].as_ref().unwrap().project_code,
                code
            );
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.json");
        d.tracker.save(&path, &d.model).unwrap();
        let (project, models) = Tracker::load(&path).unwrap();
        assert_eq!(project.project_code(), code);
        assert!(models.iter().all(|model| &*model.project_code == code));
        let mut voice = models[1].graph().unwrap().compile(48000).unwrap().voice();
        for expected in [1., 2.] {
            voice.process(&mut Frame::default());
            assert_eq!(voice.output(id, "value"), Some(expected));
        }
    }

    // SPEC.md §17.5 – Ersättning, §17.6 – Project DSP-editor
    #[test]
    fn project_dsp_override_reaches_factory_and_can_be_removed() {
        use crate::designer::{Designer, model::Unit};
        use crate::preview::Bus;
        use synthen::vm::Frame;

        let mut d = Designer::default();
        let bus = Bus::new();
        let id = d.model.add(Unit::WhiteNoise, 0., 0.);
        d.apply_project_code("fn random() { return 0.25; }".into(), &bus, 48000)
            .unwrap();
        let mut voice = d.model.graph().unwrap().compile(48000).unwrap().voice();
        voice.process(&mut Frame::default());
        let output = d.model.nodes[id].output_at(0).unwrap().to_owned();
        assert_eq!(voice.output(id, &output), Some(0.25));
        d.apply_project_code(String::new(), &bus, 48000).unwrap();
        assert!(d.model.project_code.is_empty());
        assert!(d.tracker.project.project_code().is_empty());
    }

    // SPEC.md §38.5 – Låtfiler
    // SPEC.md §37.5 – Fabriksnoder, editor och äldre patchar
    #[test]
    fn legacy_songs_migrate_depth_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.json");
        let mut model = serde_json::to_value(Model::default()).unwrap();
        model["nodes"][0]["values"][3] = json!(-0.5);
        model["wires"]
            .as_array_mut()
            .unwrap()
            .push(json!({"from":1,"to":0,"input":3}));
        for song in [
            json!({"version":1,"project":legacy_project(),"instrument":model}),
            json!({"version":2,"project":legacy_project(),"instruments":[model]}),
        ] {
            std::fs::write(&path, song.to_string()).unwrap();
            let (project, models) = Tracker::load(&path).unwrap();
            assert_eq!(models[0].nodes.len(), 5);
            assert_eq!(models[0].nodes[4].values, [0., -0.5]);
            let mut tracker = Tracker::with_four_tracks();
            tracker.project = project;
            tracker.instruments = models.iter().cloned().map(Some).collect();
            tracker.active = 0;
            tracker.instruments[0] = None;
            tracker.save(&path, &models[0]).unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved["version"], 3);
            assert_eq!(Tracker::load(&path).unwrap().1, models);
        }
    }

    fn legacy_project() -> serde_json::Value {
        let mut p = Tracker::with_four_tracks().project;
        let fx = p.lanes()[MASTER.index()].patch.unwrap();
        p.remove_patch(fx).unwrap();
        let mut doc = serde_json::to_value(p).unwrap();
        for field in ["shared_fx", "track_inputs", "fx_inputs"] {
            doc.as_object_mut().unwrap().remove(field);
        }
        doc
    }

    // SPEC.md §38.5 – Låtfiler
    #[test]
    fn rejects_old_extra_lanes_without_replacing_current_work() {
        use crate::{designer::Designer, preview::Bus};
        let mut d = Designer::default();
        d.model.nodes[0].x = 934.;
        let before = d.model.clone();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old-routing.json");
        let mut project: Project = serde_json::from_value(legacy_project()).unwrap();
        let lane = project.add_lane();
        project.set_track_destination(1, lane).unwrap();
        let bytes = serde_json::to_vec(
            &json!({"version":2,"project":project,"instruments":[Model::default()]}),
        )
        .unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let err = d.open_song(&path, &Bus::new(), 48000).unwrap_err();
        assert!(err.contains("extra FX lanes"), "{err}");
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        assert_eq!(d.model, before);
        assert_eq!(d.tracker.project.tracks().len(), 1);
    }

    // SPEC.md §38.5 – Låtfiler, §38.4 – Last FX och återkoppling
    #[test]
    fn old_master_shared_with_tracks_becomes_an_independent_fx_graph() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shared.json");
        let mut project: Project = serde_json::from_value(legacy_project()).unwrap();
        project
            .configure_lane(MASTER, project.patch_id(0), None)
            .unwrap();
        // Shared fixture uses only ports legal in both scopes.
        let model = Model::new_fx().unwrap();
        std::fs::write(
            &path,
            json!({"version":2,"project":project,"instruments":[model]}).to_string(),
        )
        .unwrap();
        let (p, mut models) = Tracker::load(&path).unwrap();
        assert!(p.shared_fx());
        assert_eq!(models.len(), 2);
        assert_eq!(models[1], model);
        assert_eq!(p.lanes()[0].patch, p.patch_id(1));
        assert_eq!(p.lane_return(0), Some(0));
        for (i, t) in p.tracks().iter().enumerate() {
            assert_eq!(t.patch.index(), 0);
            assert_eq!(p.track_return(i), Some(0));
        }
        models[1].nodes[0].x += 50.;
        assert_eq!(models[0], model);
        let mut d = crate::designer::Designer::default();
        d.install_song(p, models, &crate::preview::Bus::new(), 48000)
            .unwrap();
        d.tracker.save(&path, &d.model).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[1].nodes[0].x, model.nodes[0].x + 50.);
        assert_eq!(p.lanes()[0].patch, p.patch_id(1));
        assert!(p.tracks().iter().all(|t| t.patch.index() == 0));
    }

    // SPEC.md §38.5 – Låtfiler
    #[test]
    fn preserves_legacy_master_and_unused_instruments_in_pool_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("master.json");
        let mut project: Project = serde_json::from_value(legacy_project()).unwrap();
        let fx = project.add_patch("Room");
        project.add_patch("Unused");
        let last = project.add_patch("Last");
        project.set_track_patch(1, last).unwrap();
        project.configure_lane(MASTER, Some(fx), None).unwrap();
        let mut master = Model::new_fx().unwrap();
        master.nodes[0].x = 199.;
        std::fs::write(&path,json!({"version":2,"project":project,"instruments":[Model::default(),master,Model::default(),Model::default()]}).to_string()).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(p.patches()[1].name, "Unused");
        assert_eq!(p.patches()[2].name, "Last");
        assert_eq!(p.tracks()[1].patch.index(), 2);
        assert_eq!(p.lanes()[0].patch, p.patch_id(3));
        assert_eq!(models[3], master);
    }

    // SPEC.md §10 – Voice och Global
    #[test]
    fn global_scope_round_trips_per_instance_in_song() {
        let mut m = Model::default();
        let lfo = m.add(crate::designer::model::Unit::Lfo, 400., 0.);
        m.nodes[lfo].global = true;
        assert!(m.connect(lfo, 0, 3));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scope.json");
        Tracker::default().save(&path, &m).unwrap();
        let (_, models) = Tracker::load(&path).unwrap();
        assert_eq!(models[0], m);
    }

    // SPEC.md §2 – Lägg till och ta bort tracks
    #[test]
    fn expanded_and_single_track_songs_preserve_track_metadata_and_cells() {
        use synthen::cell::Cell;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tracks.json");
        let mut tracker = Tracker::with_four_tracks();
        let p = &mut tracker.project;
        let patch = p.insert_patch_before_master("Lead");
        tracker
            .instruments
            .insert(patch.index(), Some(Model::default()));
        p.set_track_patch(3, patch).unwrap();
        let label = p.tracks()[3].label.clone();
        let pattern = p.sequence()[0];
        let note = Cell::note(49, 74).unwrap();
        *p.cell_mut(pattern, 3, 5).unwrap() = note;
        p.insert_track(1, p.tracks()[0].clone()).unwrap();
        for count in [5, 1] {
            while tracker.project.tracks().len() > count {
                tracker.project.remove_track(0).unwrap();
            }
            tracker.save(&path, &Model::default()).unwrap();
            let (loaded, models) = Tracker::load(&path).unwrap();
            assert_eq!(models.len(), 3);
            assert_eq!(loaded.tracks().len(), count);
            let last = &loaded.tracks()[count - 1];
            assert_eq!(last.label.name, label.name);
            assert_eq!(last.label.rgb, label.rgb);
            assert_eq!(last.patch, patch);
            assert_eq!(last.destination, MASTER);
            assert_eq!(
                loaded.pattern(pattern).unwrap().column(count - 1).unwrap()[5],
                note
            );
        }
    }

    // SPEC.md §2 – Tidsinställningar i trackern
    #[test]
    fn song_round_trips_timing_and_rejects_unsupported_dimensions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timing.json");
        let mut tracker = Tracker::default();
        assert_eq!(
            (tracker.project.rows(), tracker.project.rows_per_beat()),
            (64, 4)
        );
        let model = Model::default();
        for (rows, rpb) in [(1, 32), (256, 1), (64, 4)] {
            tracker.project.resize_patterns(rows).unwrap();
            tracker.project.set_rows_per_beat(rpb).unwrap();
            tracker.save(&path, &model).unwrap();
            let (loaded, _) = Tracker::load(&path).unwrap();
            assert_eq!((loaded.rows(), loaded.rows_per_beat()), (rows, rpb));
        }
        let mut song: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        song["project"]["rows_per_beat"] = json!(64);
        std::fs::write(&path, song.to_string()).unwrap();
        assert!(Tracker::load(&path).is_err());
        song["project"]["rows_per_beat"] = json!(4);
        song["project"]["rows"] = json!(512);
        for column in song["project"]["patterns"][0]["columns"]
            .as_array_mut()
            .unwrap()
        {
            column
                .as_array_mut()
                .unwrap()
                .resize(512, json!({"code":0,"velocity":0}));
        }
        std::fs::write(&path, song.to_string()).unwrap();
        assert!(Tracker::load(&path).is_err());
    }

    // SPEC.md §2 – Patchpool i trackern
    #[test]
    fn song_keeps_pool_order_shared_references_and_unused_patches() {
        let mut tracker = Tracker::with_four_tracks();
        let second = tracker.project.insert_patch_before_master("Second");
        tracker.project.insert_patch_before_master("Unused");
        tracker.project.set_track_patch(1, second).unwrap();
        tracker.project.set_track_patch(3, second).unwrap();
        tracker.active = second.index();
        let patch = |x| {
            let mut model = Model::default();
            model.nodes[0].x = x;
            model
        };
        tracker.instruments = vec![
            Some(patch(10.)),
            None,
            Some(patch(30.)),
            Some(Model::new_fx().unwrap()),
        ];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.json");
        tracker.save(&path, &patch(20.)).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(p.patches()[2].name, "Unused");
        assert_eq!(p.patch_id(1), Some(second));
        assert_eq!(p.patch_id(3), p.lanes()[0].patch);
        assert_eq!(
            p.tracks()
                .iter()
                .map(|t| t.patch.index())
                .collect::<Vec<_>>(),
            [0, 1, 0, 1]
        );
        assert_eq!(
            models[..3].iter().map(|m| m.nodes[0].x).collect::<Vec<_>>(),
            [10., 20., 30.]
        );
    }

    // SPEC.md §2 – Patchpool i trackern, §5 – Platt patchdesigner
    #[test]
    fn legacy_instrument_is_shared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.json");
        let mut song =
            json!({"version":1,"project":legacy_project(),"instrument":Model::default()});
        let patch = &mut song["instrument"];
        patch["groups"] = json!([{"x":0,"y":0,"inputs":[],"outputs":[0]}]);
        patch["nodes"][0]["group"] = json!(0);
        patch["nodes"][0]["panel_hidden"] = json!(true);
        for wire in patch["wires"].as_array_mut().unwrap() {
            wire.as_object_mut().unwrap().remove("output");
        }
        std::fs::write(&path, song.to_string()).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(models, [Model::default(), Model::new_fx().unwrap()]);
        Tracker::default().save(&path, &models[0]).unwrap();
        assert_eq!(Tracker::load(&path).unwrap().1, models);
        assert!(p.tracks().iter().all(|t| t.patch.index() == 0));
    }

    // SPEC.md §2 – Patchpool i trackern
    #[test]
    fn invalid_count_reference_or_unused_graph_rejects_song() {
        let mut p: Project = serde_json::from_value(legacy_project()).unwrap();
        p.add_patch("Unused");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.json");
        let mut song =
            json!({"version":2,"project":p,"instruments":[Model::default(),Model::default()]});
        let load = |song: &serde_json::Value| {
            std::fs::write(&path, song.to_string()).unwrap();
            Tracker::load(&path)
        };
        assert!(load(&song).is_ok());
        song["project"]["tracks"][0]["patch"] = json!(2);
        assert!(load(&song).is_err());
        song["project"]["tracks"][0]["patch"] = json!(0);
        song["instruments"][1]["wires"][0]["from"] = json!(999);
        assert!(load(&song).is_err());
        song["instruments"].as_array_mut().unwrap().pop();
        assert!(load(&song).is_err());
    }
}
