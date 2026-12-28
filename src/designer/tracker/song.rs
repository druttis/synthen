use super::{Model, Project, Tracker};
use std::path::Path;
use synthen::project::{TRACKER_ROWS, TRACKER_RPB};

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
    ) -> Result<(), String> {
        let (project, models) = Tracker::load(path)?;
        self.install_song(project, models, bus, rate)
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
            patch.graph()?.compile_with_capacity(48000, 16)?;
            instruments.push(patch);
        }
        let data = serde_json::to_vec_pretty(&SavedSong {
            version: 2,
            project: &self.project,
            instruments,
        })
        .map_err(|e| e.to_string())?;
        Model::write_document(path, &data)
    }

    pub(super) fn load(path: &Path) -> Result<(Project, Vec<Model>), String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let song: Song = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let p = song.project;
        let instruments = match (song.version, song.instrument, song.instruments) {
            (1, Some(model), None) => vec![model],
            (2, None, Some(pool)) => pool,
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
        let mut models = Vec::with_capacity(instruments.len());
        let code: std::sync::Arc<str> = p.project_code().into();
        for mut instrument in instruments {
            instrument.project_code = code.clone();
            let model = instrument.restore()?;
            model.graph()?.compile_with_capacity(48000, 16)?;
            models.push(model);
        }
        crate::designer::node_pool::validate_type_ids(&models)?;
        Ok((p, models))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use synthen::project::MASTER;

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
            let base = "accum float send;";
            d.apply_project_code(base.into(), &bus, rate).unwrap();
            let mut master = d.model.clone();
            master.wires.clear();
            master.nodes.truncate(1);
            master.set_code(0, "audioout l,r; l=send; r=send;").unwrap();
            let id = d.tracker.project.add_patch("Send");
            d.tracker.instruments.push(Some(master));
            d.tracker
                .project
                .configure_lane(MASTER, Some(id), None)
                .unwrap();
            if playing {
                d.tracker.play(&d.model, &bus, rate).unwrap();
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

    // SPEC.md §10 – Audio Input och föregående utgång, §4 – Routing i trackern
    #[test]
    fn last_fx_follows_sections_not_shared_patches_and_disconnects_on_removal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("returns.json");
        let mut tracker = Tracker::with_four_tracks();
        let p = &mut tracker.project;
        let a = p.add_lane();
        let b = p.add_lane();
        assert_eq!(p.tracks()[0].patch, p.tracks()[1].patch);
        p.set_track_return(0, Some(a.index())).unwrap();
        p.set_track_return(1, Some(b.index())).unwrap();
        p.set_lane_return(0, Some(b.index())).unwrap();
        p.set_lane_return(a.index(), Some(0)).unwrap();
        p.set_lane_return(b.index(), Some(a.index())).unwrap();
        p.insert_track(0, p.tracks()[0].clone()).unwrap();
        assert_eq!(p.track_return(1), Some(a.index()));
        assert_eq!(p.track_return(2), Some(b.index()));
        p.remove_track(0).unwrap();
        tracker.save(&path, &Model::default()).unwrap();
        let (mut loaded, _) = Tracker::load(&path).unwrap();
        assert_eq!(loaded.track_return(0), Some(1));
        assert_eq!(loaded.track_return(1), Some(2));
        assert_eq!(loaded.lane_return(1), Some(0));
        assert_eq!(loaded.lane_return(2), Some(1));
        loaded.remove_lane(a).unwrap();
        assert_eq!(loaded.track_return(0), None);
        assert_eq!(loaded.track_return(1), Some(1));
        assert_eq!(loaded.lane_return(0), Some(1));
        assert_eq!(loaded.lane_return(1), None);
        assert_eq!(loaded.tracks()[1].destination, MASTER);
        loaded.add_lane();
        assert_eq!(loaded.lane_return(1), None);
        assert_eq!(loaded.track_return(0), None);
    }

    // SPEC.md §10 – Audio Input och föregående utgång
    #[test]
    fn legacy_and_missing_return_sources_are_disconnected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.json");
        Tracker::default().save(&path, &Model::default()).unwrap();
        let mut doc: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        doc["project"]
            .as_object_mut()
            .unwrap()
            .remove("track_returns");
        doc["project"]
            .as_object_mut()
            .unwrap()
            .remove("lane_returns");
        for missing in [false, true] {
            if missing {
                doc["project"]["track_returns"] = json!([1]);
                doc["project"]["lane_returns"] = json!([1]);
            }
            std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
            let (mut loaded, _) = Tracker::load(&path).unwrap();
            loaded.add_lane();
            assert_eq!(loaded.track_return(0), None);
            assert_eq!(loaded.lane_return(0), None);
        }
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
        let lane = p.add_lane();
        let patch = p.add_patch("Lead");
        tracker.instruments.push(Some(Model::default()));
        p.set_track_destination(3, lane).unwrap();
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
            assert_eq!(models.len(), 2);
            assert_eq!(loaded.tracks().len(), count);
            let last = &loaded.tracks()[count - 1];
            assert_eq!(last.label.name, label.name);
            assert_eq!(last.label.rgb, label.rgb);
            assert_eq!(last.patch, patch);
            assert_eq!(last.destination, lane);
            assert_eq!(
                loaded.pattern(pattern).unwrap().column(count - 1).unwrap()[5],
                note
            );
        }
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn empty_lane_chains_and_feedback_survive_song_reload() {
        let mut tracker = Tracker::with_four_tracks();
        let p = &mut tracker.project;
        let a = p.add_lane();
        let b = p.add_lane();
        let feedback = p.add_lane();
        p.configure_lane(a, None, Some(b)).unwrap();
        p.configure_lane(feedback, None, Some(feedback)).unwrap();
        p.set_track_destination(0, a).unwrap();
        p.set_track_destination(1, feedback).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("routing.json");
        tracker.save(&path, &Model::default()).unwrap();
        let (p, _) = Tracker::load(&path).unwrap();
        assert_eq!(p.tracks()[0].destination, a);
        assert_eq!(p.tracks()[1].destination, feedback);
        assert_eq!(p.tracks()[2].destination, MASTER);
        assert_eq!(p.lanes()[a.index()].destination, Some(b));
        assert_eq!(p.lanes()[b.index()].destination, Some(MASTER));
        assert_eq!(p.lanes()[feedback.index()].destination, Some(feedback));
        assert_eq!(p.lanes()[MASTER.index()].destination, None);
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn shared_effect_and_master_keep_patch_and_stereo_level_on_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("effects.json");
        let mut tracker = Tracker::default();
        let mut fx = Model::new_fx().unwrap();
        fx.nodes[0].values[0] = 0.25;
        let id = tracker.project.add_patch("Stereo");
        tracker.instruments.push(Some(fx.clone()));
        let lane = tracker.project.add_lane();
        tracker
            .project
            .configure_lane(lane, Some(id), Some(MASTER))
            .unwrap();
        tracker
            .project
            .configure_lane(MASTER, Some(id), None)
            .unwrap();
        tracker.save(&path, &Model::default()).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(p.lanes()[MASTER.index()].patch, Some(id));
        assert_eq!(p.lanes()[lane.index()].patch, Some(id));
        assert!(p.tracks().iter().all(|t| t.patch.index() == 0));
        assert_eq!(models[id.index()], fx);
        let mut voices = models[id.index()].build_lanes(48000, 2).unwrap();
        for voice in &mut voices {
            let mut frame = synthen::vm::Frame {
                audio: [1., -0.5],
                gate: true,
                velocity: 1.,
                ..Default::default()
            };
            assert_eq!(voice.process(&mut frame).audio, [0.25, -0.125]);
        }
    }

    // SPEC.md §2 – Patchborttagning, §4 – Routing i trackern
    #[test]
    fn deleted_patch_and_lane_leave_valid_song_references() {
        let mut tracker = Tracker::with_four_tracks();
        let p = &mut tracker.project;
        let instrument = p.patch_id(0).unwrap();
        let removed_patch = p.add_patch("Removed");
        let fx = p.add_patch("Stereo");
        let retained = p.add_patch("Kept in pool");
        let mut stereo = Model::new_fx().unwrap();
        stereo.nodes[0].values[0] = 0.25;
        tracker.instruments.extend([
            Some(Model::default()),
            Some(stereo.clone()),
            Some(Model::new_fx().unwrap()),
        ]);
        let a = p.add_lane();
        let removed_lane = p.add_lane();
        let b = p.add_lane();
        let c = p.add_lane();
        p.configure_lane(MASTER, Some(fx), None).unwrap();
        p.configure_lane(a, Some(removed_patch), Some(removed_lane))
            .unwrap();
        p.configure_lane(removed_lane, Some(retained), Some(b))
            .unwrap();
        p.configure_lane(b, Some(instrument), Some(c)).unwrap();
        p.set_track_patch(0, removed_patch).unwrap();
        p.set_track_patch(1, fx).unwrap();
        p.set_track_destination(0, removed_lane).unwrap();
        p.set_track_destination(1, c).unwrap();
        p.remove_patch(removed_patch).unwrap();
        tracker.instruments.remove(removed_patch.index());
        p.remove_lane(removed_lane).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("removed.json");
        tracker.save(&path, &Model::default()).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(p.patches().len(), 3);
        assert_eq!(p.patches()[2].name, "Kept in pool");
        assert_eq!(p.tracks()[0].patch, instrument);
        assert_eq!(p.tracks()[0].destination, MASTER);
        let fx = p.tracks()[1].patch;
        assert_eq!(models[fx.index()], stereo);
        assert_eq!(p.lanes()[0].patch, Some(fx));
        assert_eq!(p.lanes().len(), 4);
        assert_eq!(p.lanes()[a.index()].patch, None);
        assert_eq!(p.lanes()[a.index()].destination, Some(MASTER));
        assert_eq!(p.lanes()[2].patch, Some(instrument));
        assert_eq!(p.lanes()[2].destination, p.lane_id(3));
        assert_eq!(p.tracks()[1].destination.index(), 3);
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
        let second = tracker.project.add_patch("Second");
        tracker.project.add_patch("Unused");
        tracker.project.set_track_patch(1, second).unwrap();
        tracker.project.set_track_patch(3, second).unwrap();
        tracker.active = second.index();
        let patch = |x| {
            let mut model = Model::default();
            model.nodes[0].x = x;
            model
        };
        tracker.instruments = vec![Some(patch(10.)), None, Some(patch(30.))];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.json");
        tracker.save(&path, &patch(20.)).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(p.patches()[2].name, "Unused");
        assert_eq!(p.patch_id(1), Some(second));
        assert_eq!(p.patch_id(3), None);
        assert_eq!(
            p.tracks()
                .iter()
                .map(|t| t.patch.index())
                .collect::<Vec<_>>(),
            [0, 1, 0, 1]
        );
        assert_eq!(
            models.iter().map(|m| m.nodes[0].x).collect::<Vec<_>>(),
            [10., 20., 30.]
        );
    }

    // SPEC.md §2 – Patchpool i trackern, §5 – Platt patchdesigner
    #[test]
    fn legacy_instrument_is_shared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.json");
        let mut song = json!({"version":1,"project":Tracker::with_four_tracks().project,"instrument":Model::default()});
        let patch = &mut song["instrument"];
        patch["groups"] = json!([{"x":0,"y":0,"inputs":[],"outputs":[0]}]);
        patch["nodes"][0]["group"] = json!(0);
        patch["nodes"][0]["panel_hidden"] = json!(true);
        for wire in patch["wires"].as_array_mut().unwrap() {
            wire.as_object_mut().unwrap().remove("output");
        }
        std::fs::write(&path, song.to_string()).unwrap();
        let (p, models) = Tracker::load(&path).unwrap();
        assert_eq!(models, [Model::default()]);
        Tracker::default().save(&path, &models[0]).unwrap();
        assert_eq!(Tracker::load(&path).unwrap().1, models);
        assert!(p.tracks().iter().all(|t| t.patch.index() == 0));
    }

    // SPEC.md §2 – Patchpool i trackern
    #[test]
    fn invalid_count_reference_or_unused_graph_rejects_song() {
        let mut p = Tracker::default().project;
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
