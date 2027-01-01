use super::*;
use crate::keyboard::Input;

impl Tracker {
    pub(in crate::designer) fn scroll_patches(&mut self, delta: isize, bottom: i32) {
        let max = view::filtered(self)
            .len()
            .saturating_sub(view::page_size(bottom));
        self.last_patch_click = None;
        self.patch_scroll = self.patch_scroll.saturating_add_signed(delta).min(max);
    }
    pub(super) fn rename_keys(&mut self, keys: &Keyboard) {
        for event in keys.library_events() {
            let Some(name) = self.rename.as_mut() else {
                break;
            };
            match event {
                Input::Character(c) if !c.is_control() && name.chars().count() < 18 => name.push(c),
                Input::Key(Key::Backspace, true) => {
                    name.pop();
                }
                Input::Key(Key::Escape, true) => self.rename = None,
                Input::Key(Key::Enter, true) => {
                    let id = self.project.tracks()[self.col / 3].patch;
                    if !name.trim().is_empty() {
                        self.project.patch_mut(id).unwrap().name = name.trim().to_owned();
                    }
                    self.rename = None;
                }
                _ => {}
            }
        }
    }

    fn reveal_patch(&mut self, bottom: i32) {
        self.search = None;
        let size = view::page_size(bottom).max(1);
        self.patch_scroll = self
            .patch_scroll
            .min(self.active)
            .max((self.active + 1).saturating_sub(size))
            .min(self.fx_patch().saturating_sub(size));
    }
}

impl Designer {
    pub(in crate::designer) fn replace_models(
        &mut self,
        models: Vec<(usize, Model)>,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        self.replace_models_in(models, None, bus, rate)
    }

    pub(super) fn replace_models_in(
        &mut self,
        models: Vec<(usize, Model)>,
        next_project: Option<&Project>,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let t = &self.tracker;
        let track = t.col / 3;
        let instrument = t.project.tracks()[track].patch.index();
        let playing = bus.playing_row().is_some();
        let mut song = Vec::new();
        let mut preview = None;
        let mut fx = next_project.is_some();
        let mut edited_inputs = None;
        let mut seen = std::collections::BTreeSet::new();
        for (index, model) in &models {
            let id = t.project.patch_id(*index).ok_or("Unknown patch")?;
            if !seen.insert(*index) {
                return Err("Duplicate patch".into());
            }
            if *index == instrument {
                preview = Some(model.build(rate)?);
            }
            let used_in_fx = t.project.routing_patches().any(|patch| patch == Some(id));
            let inputs = model.fx_inputs();
            if !used_in_fx && !inputs.is_empty() {
                return Err("Named FX inputs belong to the FX patch".into());
            }
            if used_in_fx && inputs != t.project.fx_inputs() {
                if playing
                    && !inputs.iter().map(|f| (f.id, f.mono)).eq(t
                        .project
                        .fx_inputs()
                        .iter()
                        .map(|f| (f.id, f.mono)))
                {
                    return Err("Stop playback to change FX inputs".into());
                }
                let mut project = next_project.unwrap_or(&t.project).clone();
                project.set_fx_inputs(inputs)?;
                edited_inputs = Some(project);
            }
            fx |= used_in_fx;
            if playing {
                let (pools, voices) = t.build_replacement(*index, model, rate)?;
                if !pools.is_empty() || !voices.is_empty() {
                    song.push((*index, pools, voices));
                    continue;
                }
            }
            // FX graphs compile when building preview routing below.
            // Validate even patches with no current audio destination.
            if *index != instrument && !used_in_fx {
                model.build(rate)?;
            }
        }

        // The UI is the sole producer. Each queue needs at most one slot.
        bus.check_patch_queues(preview.is_some(), fx)?;
        if fx {
            let voices = t.fx_voices_with(&self.model, rate, &models)?;
            bus.set_preview_fx_at_rate(
                edited_inputs
                    .as_ref()
                    .or(next_project)
                    .unwrap_or(&t.project),
                track,
                voices,
                rate,
            )?;
        }
        if let Some(pool) = preview {
            bus.edit(Edit::Replace(pool))?;
        }
        if !song.is_empty() {
            if let Some(project) = next_project {
                bus.song_replace_project(song, project, rate)?;
            } else {
                bus.song_replace_many(song)?;
            }
        }
        if let Some(project) = edited_inputs {
            self.tracker.project = project;
        }
        for (index, model) in models {
            if index == self.tracker.active {
                self.model = model;
            } else {
                self.tracker.instruments[index] = Some(model);
            }
        }
        self.message.clear();
        Ok(())
    }

    pub(super) fn new_patch(
        &mut self,
        confirmed: bool,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        if !confirmed {
            return Ok(());
        }
        let model = if self.tracker.editing_fx {
            Model {
                project_code: self.model.project_code.clone(),
                ..Model::new_fx()?
            }
        } else {
            Model {
                project_code: self.model.project_code.clone(),
                nodes: vec![],
                wires: vec![],
            }
        };
        self.replace(model, bus, rate)?;
        self.dialogs.clear();
        self.reset_patch_view();
        Ok(())
    }

    fn reset_patch_view(&mut self) {
        self.viewport_view = View::home(self.canvas.width);
        self.selected = None;
        self.drag = None;
        self.message.clear();
    }

    pub(crate) fn song_rate(&self) -> u32 {
        self.tracker.project.sample_rate()
    }

    pub(crate) fn change_sample_rate(&mut self, rate: u32, bus: &Bus) -> Result<(), String> {
        if self.song_rate() == rate {
            return Ok(());
        }
        if bus.playing_row().is_some() {
            return Err("Stop playback to change sample rate".into());
        }
        let output = self.output_rates();
        if !output.offline() && !output.supports(rate) {
            return Err("Sample rate not supported by this output".into());
        }
        let t = &self.tracker;
        let mut project = t.project.clone();
        project.set_sample_rate(rate)?;
        let track = t.col / 3;
        let instrument = t.project.tracks()[track].patch.index();
        let model = t.instruments[instrument].as_ref().unwrap_or(&self.model);
        let preview = model.build(rate)?;
        let voices = t.fx_voices(&self.model, rate)?;
        bus.switch_project(&project, track, preview, voices)?;
        self.tracker.project = project;
        Ok(())
    }

    pub(super) fn install_song(
        &mut self,
        project: Project,
        models: Vec<Model>,
        bus: &Bus,
        _previous_rate: u32,
    ) -> Result<(), String> {
        let rate = project.sample_rate();
        let active = project.tracks()[0].patch.index();
        let mut instruments: Vec<_> = models.into_iter().map(Some).collect();
        let model = instruments[active].take().unwrap();
        let tracker = Tracker {
            open: true,
            project,
            active,
            instruments,
            ..Default::default()
        };
        // Build the entire preview at the incoming song rate before publishing it.
        let preview = model.build(rate)?;
        let voices = tracker.fx_voices(&model, rate)?;
        bus.switch_project(&tracker.project, 0, preview, voices)?;
        self.clear_dsp();
        self.dialogs.clear();
        self.parked.clear();
        self.model = model;
        self.tracker = tracker;
        self.tracker.clamp_cursor();
        self.sync_node_names();
        self.tracker.reveal_patch(self.canvas.bottom as i32);
        self.reset_patch_view();
        Ok(())
    }

    pub(super) fn activate_patch(
        &mut self,
        index: usize,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let t = &mut self.tracker;
        if t.active != index {
            let next = t
                .instruments
                .get(index)
                .and_then(Option::as_ref)
                .ok_or("Unknown patch")?;
            bus.switch_patch(next.build(rate)?)?;
            self.swap_graph(index);
        }
        self.tracker.reveal_patch(self.canvas.bottom as i32);
        Ok(())
    }

    pub(super) fn select_column(&mut self, col: usize, bus: &Bus, rate: u32) -> Result<(), String> {
        let id = self.tracker.project.tracks()[col / 3].patch;
        self.activate_patch(id.index(), bus, rate)?;
        self.tracker.col = col;
        self.tracker.reveal_track(self.canvas.width as i32);
        bus.select_preview_track(col / 3);
        Ok(())
    }

    fn validate_assignment(&self, index: usize, track: usize) -> Result<(), String> {
        let value = self.tracker.project.is_value(track);
        if self
            .tracker
            .project
            .tracks()
            .iter()
            .enumerate()
            .any(|(i, t)| t.patch.index() == index && self.tracker.project.is_value(i) != value)
        {
            return Err("Note and Value tracks need separate patches".into());
        }
        let model = self.tracker.instruments[index]
            .as_ref()
            .unwrap_or(&self.model);
        model.validate_track(value)?;
        if value
            && model
                .nodes
                .iter()
                .any(|n| n.unit == model::Unit::TrackOutput)
            && self
                .tracker
                .project
                .tracks()
                .iter()
                .enumerate()
                .any(|(i, t)| i != track && t.patch.index() == index)
        {
            return Err("A publishing patch needs its own Value track".into());
        }
        Ok(())
    }

    pub(super) fn choose_patch(
        &mut self,
        index: usize,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        if bus.playing_row().is_some() {
            return Err("Stop playback to assign patches".into());
        }
        if index == self.tracker.fx_patch() {
            return Err("Cannot assign the song FX patch as an instrument".into());
        }
        let id = self
            .tracker
            .project
            .patch_id(index)
            .ok_or("Unknown patch")?;
        let old = self.tracker.project.tracks()[self.tracker.col / 3]
            .patch
            .index();
        self.validate_assignment(index, self.tracker.col / 3)?;
        self.activate_patch(index, bus, rate)?;
        self.tracker
            .project
            .set_track_patch(self.tracker.col / 3, id)
            .ok_or("Unknown track")?;
        self.disconnect_unused_publisher(old);
        Ok(())
    }

    pub(in crate::designer) fn create_patch(
        &mut self,
        copy: bool,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        if bus.playing_row().is_some() {
            return Err("Stop playback to create patches".into());
        }
        let old = self.tracker.project.tracks()[self.tracker.col / 3]
            .patch
            .index();
        let model = if copy {
            let mut clone = self.model.clone();
            let mut reserved = std::collections::BTreeSet::new();
            for node in &mut clone.nodes {
                if node.unit == model::Unit::TrackOutput {
                    let slot = self.tracker.available_signal(&self.model, &reserved)?;
                    reserved.insert(slot);
                    node.signal = Some(slot);
                }
            }
            clone
        } else if self.tracker.project.is_value(self.tracker.col / 3) {
            Model {
                project_code: self.model.project_code.clone(),
                ..Model::new_value()?
            }
        } else {
            let mut model = Model {
                project_code: self.model.project_code.clone(),
                ..Default::default()
            };
            self.resolve_factory_model(&mut model)?;
            model
        };
        bus.check_patch_queues(true, true)?;
        let index = self.tracker.fx_patch();
        // The new instrument takes the FX slot. Keep its old windows out of
        // swap_graph until we know whether the preview switch succeeded.
        let fx_windows = self.parked.remove(&index);
        self.tracker.instruments.insert(index, Some(model));
        if let Err(e) = self.activate_patch(index, bus, rate) {
            self.tracker.instruments.remove(index);
            if let Some(windows) = fx_windows {
                self.parked.insert(index, windows);
            }
            return Err(e);
        }
        if let Some(windows) = fx_windows {
            self.parked.insert(index + 1, windows);
        }
        let id = self
            .tracker
            .project
            .insert_patch_before_master(format!("Patch {:02}", index + 1));
        self.tracker
            .project
            .set_track_patch(self.tracker.col / 3, id)
            .unwrap();
        self.disconnect_unused_publisher(old);
        // Inserting an instrument moved Master to the next patch ID.
        self.refresh_preview_fx(bus, rate)
    }

    pub(super) fn search_keys(&mut self, keys: &Keyboard, bus: &Bus, rate: u32) {
        for event in keys.library_events() {
            let Some(query) = self.tracker.search.as_mut() else {
                break;
            };
            match event {
                Input::Character(c) if !c.is_control() && query.chars().count() < 18 => {
                    query.push(c)
                }
                Input::Key(Key::Backspace, true) => {
                    query.pop();
                }
                Input::Key(Key::Escape, true) => {
                    self.tracker.reveal_patch(self.canvas.bottom as i32);
                    break;
                }
                Input::Key(Key::Enter, true) => {
                    if let Some(&id) = view::filtered(&self.tracker).first()
                        && let Err(e) = self.choose_patch(id, bus, rate)
                    {
                        self.message = e;
                    }
                    break;
                }
                _ => continue,
            }
            self.tracker.patch_scroll = 0;
        }
    }
}

impl Designer {
    pub(super) fn swap_graph(&mut self, index: usize) {
        if self.tracker.active != index {
            self.blur_dialogs();
            let t = &mut self.tracker;
            if !self.dialogs.is_empty() {
                self.parked
                    .insert(t.active, std::mem::take(&mut self.dialogs));
            }
            self.dialogs = self.parked.remove(&index).unwrap_or_default();
            let next = t.instruments[index].take().expect("inactive patch");
            t.instruments[t.active] = Some(std::mem::replace(&mut self.model, next));
            t.active = index;
            self.sync_node_names();
            self.reset_patch_view();
        }
    }

    pub(super) fn delete_patch(
        &mut self,
        index: usize,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        if bus.playing_row().is_some() {
            return Err("Stop playback to remove a patch".into());
        }
        let id = self
            .tracker
            .project
            .patch_id(index)
            .ok_or("Unknown patch")?;
        if index == self.tracker.fx_patch() {
            return Err("Cannot remove the song FX patch".into());
        }
        if self.tracker.instruments.len() <= 2 {
            return Err("Keep at least one patch".into());
        }
        // Removing a patch reassigns its tracks to the first surviving patch.
        let fallback = usize::from(index == 0);
        if let Some(track) = self
            .tracker
            .project
            .tracks()
            .iter()
            .position(|t| t.patch == id)
        {
            self.validate_assignment(fallback, track)?;
        }
        if self.tracker.active == index {
            self.activate_patch(fallback, bus, rate)?;
        }
        let t = &mut self.tracker;
        t.project.remove_patch(id).ok_or("Cannot remove patch")?;
        t.instruments.remove(index);
        self.parked.remove(&index);
        for (old, windows) in self.parked.split_off(&(index + 1)) {
            self.parked.insert(old - 1, windows);
        }
        self.library.invalidate();
        if t.active > index {
            t.active -= 1;
        }
        t.last_patch_click = None;
        t.reveal_patch(self.canvas.bottom as i32);
        self.refresh_dialog_stats();
        self.refresh_preview_fx(bus, rate)
    }

    pub(super) fn click_remove(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        bottom: i32,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let dx = x - width / 2;
        if (bottom / 2 + 22..bottom / 2 + 54).contains(&y) {
            if (24..176).contains(&dx) {
                if let Some(id) = self.tracker.remove_patch.take() {
                    self.delete_patch(id, bus, rate)?;
                }
            } else if (-176..-24).contains(&dx) {
                self.tracker.remove_patch = None;
            }
        }
        Ok(())
    }
}

impl Tracker {
    pub(super) fn patch_uses(&self, id: usize) -> usize {
        self.project
            .tracks()
            .iter()
            .filter(|t| t.patch.index() == id)
            .count()
            + self
                .project
                .routing_patches()
                .flatten()
                .filter(|p| p.index() == id)
                .count()
    }
    pub(super) fn draw_remove(&self, s: &mut crate::screen::Screen, width: i32, bottom: i32) {
        use crate::{designer::draw::button, screen::*};
        let Some(id) = self.remove_patch else {
            return;
        };
        let x = width / 2;
        let y = bottom / 2;
        s.rect(x - 215, y - 72, 430, 144, DIM);
        s.rect(x - 213, y - 70, 426, 140, PANEL);
        s.text(
            x - 192,
            y - 51,
            &format!(
                "Remove {:.18}?   Uses {}",
                self.project.patches()[id].name,
                self.patch_uses(id)
            ),
            1,
            GOLD,
        );
        s.text(
            x - 192,
            y - 23,
            "Affected tracks switch to the first patch.",
            1,
            TEXT,
        );
        s.text(
            x - 192,
            y - 6,
            "FX lanes using this patch will pass through.",
            1,
            TEXT,
        );
        button(s, x - 176, y + 22, 152, "Cancel", false);
        button(s, x + 24, y + 22, 152, "Remove", true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §76.3 – Livslängd och verifiering
    #[test]
    fn windows_follow_instruments_and_fx_when_patch_indices_move() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.open_node_dialog(1);
        d.open_node_dialog(0);
        d.dialogs[0].position = [350., 90.];
        d.dialogs[0].minimized = true;
        d.swap_graph(d.tracker.fx_patch());
        assert!(d.dialogs.is_empty());
        d.open_node_dialog(1);
        d.swap_graph(0);
        d.toggle_tracker(&bus);
        d.create_patch(true, &bus, 48000).unwrap();
        d.toggle_tracker(&bus);
        assert!(d.dialogs.is_empty());
        d.open_node_dialog(0);
        assert_eq!(d.dialogs[0].instances, 2);
        d.rename_type(0, "Lead").unwrap();
        d.swap_graph(0);
        assert_eq!(d.dialogs.iter().map(|w| w.id).collect::<Vec<_>>(), [1, 0]);
        assert_eq!(d.dialogs[0].position, [350., 90.]);
        assert!(d.dialogs[0].minimized);
        assert_eq!(d.dialogs[1].name, "Lead");
        assert_eq!(d.dialogs[1].instances, 2);
        d.swap_graph(d.tracker.fx_patch());
        assert_eq!(d.dialogs.len(), 1);
        assert_eq!(d.dialogs[0].id, 1);
        d.swap_graph(0);
        d.delete_patch(0, &bus, 48000).unwrap();
        assert_eq!(d.tracker.active, 0);
        assert_eq!(d.dialogs.len(), 1);
        assert_eq!(d.dialogs[0].id, 0);
        assert_eq!(d.dialogs[0].instances, 1);
        d.swap_graph(d.tracker.fx_patch());
        assert_eq!(d.dialogs.len(), 1);
        assert_eq!(d.dialogs[0].id, 1);
    }

    // SPEC.md §76.3 – Livslängd och verifiering
    #[test]
    fn replacement_clears_only_the_current_patch_and_reload_clears_all() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.open_node_dialog(0);
        d.swap_graph(d.tracker.fx_patch());
        d.open_node_dialog(1);
        d.swap_graph(0);
        d.new_patch(false, &bus, 48000).unwrap();
        assert_eq!(d.dialogs.len(), 1);
        d.new_patch(true, &bus, 48000).unwrap();
        assert!(d.dialogs.is_empty());
        d.swap_graph(d.tracker.fx_patch());
        assert_eq!(d.dialogs.len(), 1);
        d.swap_graph(0);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("windows.json");
        d.tracker.save(&file, &d.model).unwrap();
        let (project, models) = Tracker::load(&file).unwrap();
        d.install_song(project, models, &bus, 48000).unwrap();
        assert!(d.dialogs.is_empty() && d.parked.is_empty());
        d.swap_graph(d.tracker.fx_patch());
        assert!(d.dialogs.is_empty());
    }

    // SPEC.md §76.2 – Inmatning, §76.3 – Livslängd och verifiering
    #[test]
    fn every_open_instance_reflects_rename_make_unique_and_dsp_edits() {
        let mut d = Designer::default();
        let other = d.model.add(model::Unit::Oscillator, 500., 200.);
        d.open_node_dialog(0);
        d.open_node_dialog(other);
        d.rename_type(0, "Lead").unwrap();
        assert!(
            d.dialogs
                .iter()
                .all(|w| w.name == "Lead" && w.instances == 2)
        );
        d.make_unique(other).unwrap();
        assert_ne!(d.dialogs[0].name, d.dialogs[1].name);
        assert!(d.dialogs.iter().all(|w| w.instances == 1 && w.shared == 1));
        let name = d.dialogs[1].name.clone();
        d.apply_group(&name, "out value; value = 0.1;", &Bus::new(), 48000)
            .unwrap();
        assert!(d.dialogs.iter().all(|w| w.shared == 0));
    }
}
