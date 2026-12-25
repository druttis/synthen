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
            .min(self.instruments.len().saturating_sub(size));
    }
}

impl Designer {
    fn reset_patch_view(&mut self) {
        self.scope = None;
        self.panel = false;
        self.parents.clear();
        self.views = Default::default();

        self.marked = Default::default();
        self.selected = None;
        self.monitors.reset();
        self.pick = None;
        self.drag = None;
        self.message.clear();
    }

    pub(super) fn install_song(
        &mut self,
        project: Project,
        models: Vec<Model>,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let active = project.tracks()[0].patch.index();
        let mut instruments: Vec<_> = models.into_iter().map(Some).collect();
        let model = instruments[active].take().unwrap();
        bus.switch_patch(model.build(rate)?)?;
        bus.stop();
        self.library.reset_song();
        self.model = model;
        self.tracker = Tracker {
            open: true,
            project,
            active,
            instruments,
            ..Default::default()
        };
        self.tracker.clamp_cursor();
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
                .get_mut(index)
                .and_then(Option::as_mut)
                .ok_or("Unknown patch")?;
            bus.switch_patch(next.build(rate)?)?;
            std::mem::swap(&mut self.model, next);
            t.instruments.swap(t.active, index);
            self.library.switch_projects(t.active, index, &self.model);
            t.active = index;
            self.reset_patch_view();
        }
        self.tracker.reveal_patch(self.canvas.bottom as i32);
        Ok(())
    }

    pub(super) fn select_column(&mut self, col: usize, bus: &Bus, rate: u32) -> Result<(), String> {
        let id = self.tracker.project.tracks()[col / 3].patch;
        self.activate_patch(id.index(), bus, rate)?;
        self.tracker.col = col;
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
        let id = self
            .tracker
            .project
            .patch_id(index)
            .ok_or("Unknown patch")?;
        self.activate_patch(index, bus, rate)?;
        self.tracker
            .project
            .set_track_patch(self.tracker.col / 3, id)
            .ok_or("Unknown track")?;
        Ok(())
    }

    pub(super) fn create_patch(&mut self, copy: bool, bus: &Bus, rate: u32) -> Result<(), String> {
        if bus.playing_row().is_some() {
            return Err("Stop playback to create patches".into());
        }
        let model = if copy {
            self.model.clone()
        } else {
            Model::default()
        };
        let index = self.tracker.instruments.len();
        self.tracker.instruments.push(Some(model));
        if let Err(e) = self.activate_patch(index, bus, rate) {
            self.tracker.instruments.pop();
            return Err(e);
        }
        let id = self
            .tracker
            .project
            .add_patch(format!("Patch {:02}", index + 1));
        self.tracker
            .project
            .set_track_patch(self.tracker.col / 3, id)
            .unwrap();
        Ok(())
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
