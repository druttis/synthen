//! The project pool is derived from patch contents. Never cache node indices
//! across structural edits, and count a shared patch only once.
use super::*;
use crate::keyboard::{Input, Keyboard};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};
use synthen::dsp;

struct Entry {
    program: dsp::Program,
    name: String,
    members: Vec<(usize, usize)>,
}

pub(super) struct Rename {
    pub id: usize,
    pub text: String,
    select_all: bool,
    pub error: String,
}

impl model::Node {
    pub(super) fn type_title(&self) -> &str {
        self.type_name
            .as_deref()
            .unwrap_or_else(|| draw::short_title(self.unit))
    }
}

fn available(base: &str, entries: &[Entry], except: Option<&str>) -> String {
    let free = |name: &str| {
        !entries
            .iter()
            .any(|e| Some(e.name.as_str()) != except && e.name.eq_ignore_ascii_case(name))
    };
    if free(base) {
        return base.into();
    }
    let stem = base
        .rsplit_once('#')
        .filter(|(_, n)| n.parse::<usize>().is_ok())
        .map_or(base, |(s, _)| s);
    (2..)
        .map(|id| format!("{stem}#{id}"))
        .find(|n| free(n))
        .unwrap()
}

impl Designer {
    fn project_model(&self, id: usize) -> &Model {
        if id == self.tracker.active {
            &self.model
        } else {
            self.tracker.instruments[id]
                .as_ref()
                .expect("inactive patch")
        }
    }

    fn project_model_mut(&mut self, id: usize) -> &mut Model {
        if id == self.tracker.active {
            &mut self.model
        } else {
            self.tracker.instruments[id]
                .as_mut()
                .expect("inactive patch")
        }
    }

    fn types(&self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = Vec::new();
        let mut sources = HashMap::<String, usize>::new();
        for patch in 0..self.tracker.instruments.len() {
            for (id, node) in self.project_model(patch).nodes.iter().enumerate() {
                let source = node.source();
                let index = if let Some(&known) = sources.get(&source) {
                    known
                } else {
                    let Ok(mut program) = dsp::compile_project(&self.model.project_code, &source)
                    else {
                        continue;
                    };
                    let label = program.label.take();
                    let program = program.into_node_identity();
                    let index = entries
                        .iter()
                        .position(|e| e.program == program)
                        .unwrap_or_else(|| {
                            let base = node
                                .type_name
                                .as_deref()
                                .or(label.as_deref())
                                .unwrap_or_else(|| node.type_title());
                            let name = available(base, &entries, None);
                            entries.push(Entry {
                                program,
                                name,
                                members: Vec::new(),
                            });
                            entries.len() - 1
                        });
                    sources.insert(source, index);
                    index
                };
                entries[index].members.push((patch, id));
            }
        }
        entries
    }

    pub(super) fn sync_node_names(&mut self) {
        self.library.invalidate();
        for entry in self.types() {
            for (patch, id) in entry.members {
                let node = &mut self.project_model_mut(patch).nodes[id];
                if node.type_title() != entry.name {
                    node.type_name = Some(entry.name.clone());
                }
            }
        }
    }

    pub(super) fn project_nodes(&self) -> Vec<(String, usize, Model)> {
        self.types()
            .into_iter()
            .map(|e| {
                let (patch, id) = e.members[0];
                let mut node = self.project_model(patch).nodes[id].clone();
                node.type_name = Some(e.name.clone());
                node.x = 0.;
                node.y = 0.;
                (
                    e.name,
                    e.members.len(),
                    Model {
                        project_code: self.model.project_code.clone(),
                        nodes: vec![node],
                        wires: vec![],
                    },
                )
            })
            .collect()
    }

    pub(super) fn edit_all_instances(&mut self, name: &str) -> Result<(), String> {
        let entry = self
            .types()
            .into_iter()
            .find(|e| e.name == name)
            .ok_or("Node type no longer exists")?;
        let (patch, id) = entry.members[0];
        let mut draft = editor::Editor::new(None, self.project_model(patch).nodes[id].source());
        draft.group = Some((entry.name, entry.members.len()));
        self.library.open = false;
        self.draft = Some(draft);
        Ok(())
    }

    pub(super) fn apply_group(
        &mut self,
        name: &str,
        source: &str,
        bus: &Bus,
        rate: u32,
    ) -> Result<(), String> {
        let entries = self.types();
        let entry = entries
            .iter()
            .find(|e| e.name == name)
            .ok_or("Node type no longer exists")?;
        let mut compiled =
            dsp::compile_project(&self.model.project_code, source).map_err(|e| e.to_string())?;
        let label = compiled.label.take();
        let key = compiled.into_node_identity();
        let (patch, id) = entry.members[0];
        let previous = dsp::compile_project(
            &self.model.project_code,
            &self.project_model(patch).nodes[id].source(),
        )
        .map_err(|e| e.to_string())?
        .label;
        let requested = if previous == label {
            name
        } else {
            label.as_deref().unwrap_or(name)
        };
        let target = entries
            .iter()
            .find(|e| e.name != name && e.program == key)
            .map(|e| e.name.clone())
            .unwrap_or_else(|| available(requested, &entries, Some(name)));
        let mut models = BTreeMap::new();
        for &(patch, id) in &entry.members {
            let next = models
                .entry(patch)
                .or_insert_with(|| self.project_model(patch).clone());
            next.edit_source(id, source, true)
                .map_err(|e| format!("Patch {}, node {}: {e}", patch + 1, id + 1))?;
            next.nodes[id].type_name = Some(target.clone());
        }
        if entry.program == key
            && entry.members.iter().all(|&(patch, id)| {
                models[&patch].nodes[id].values == self.project_model(patch).nodes[id].values
            })
        {
            // The compiled program and its bindings are unchanged. Keep running voices.
            for (patch, model) in models {
                *self.project_model_mut(patch) = model;
            }
        } else {
            self.replace_models(models.into_iter().collect(), bus, rate)?;
        }
        self.sync_node_names();
        self.message = format!("Updated {} instances of {target}", entry.members.len());
        self.draft = None;
        Ok(())
    }

    pub(super) fn assign_name(
        &self,
        next: &mut Model,
        id: usize,
        old: Option<usize>,
    ) -> Result<(Option<String>, bool), String> {
        let entries = self.types();
        let source = next.nodes[id].source();
        let mut compiled =
            dsp::compile_project(&self.model.project_code, &source).map_err(|e| e.to_string())?;
        let label = compiled.label.take();
        let key = compiled.into_node_identity();
        let previous = old.and_then(|id| {
            entries
                .iter()
                .find(|e| e.members.contains(&(self.tracker.active, id)))
        });
        let same = entries.iter().find(|e| e.program == key);
        let mut rename = None;
        let name = if let Some(existing) = same {
            if previous.is_some_and(|p| p.program == key)
                && let (Some(new_name), Some(old)) = (&label, old)
                && dsp::compile_project(&self.model.project_code, &self.model.nodes[old].source())
                    .map_err(|e| e.to_string())?
                    .label
                    != label
            {
                rename = Some(available(new_name, &entries, Some(&existing.name)));
            }
            existing.name.clone()
        } else {
            let unit = next.nodes[id].unit;
            let factory = unit != model::Unit::Code
                && dsp::node_identity_project(&self.model.project_code, &unit.source())? == key;
            let base = label
                .as_deref()
                .or_else(|| {
                    if factory {
                        Some(draw::short_title(unit))
                    } else {
                        previous.map(|e| e.name.as_str())
                    }
                })
                .unwrap_or("Code");
            available(base, &entries, None)
        };
        next.nodes[id].type_name = Some(name);
        Ok((rename, previous.is_some_and(|p| p.program == key)))
    }

    pub(super) fn set_type_title(&mut self, id: usize, name: String) {
        self.library.invalidate();
        if let Some(entry) = self
            .types()
            .into_iter()
            .find(|e| e.members.contains(&(self.tracker.active, id)))
        {
            for (p, n) in entry.members {
                self.project_model_mut(p).nodes[n].type_name = Some(name.clone());
            }
        }
    }

    fn rename_type(&mut self, id: usize, text: &str) -> Result<(), String> {
        let entries = self.types();
        let entry = entries
            .iter()
            .find(|e| e.members.contains(&(self.tracker.active, id)))
            .ok_or("Missing node")?;
        let name = text.trim();
        if name == entry.name {
            return Ok(());
        }
        if entries
            .iter()
            .any(|e| e.name != entry.name && name.eq_ignore_ascii_case(&e.name))
        {
            return Err("Name already in use".into());
        }
        let mut models = BTreeMap::new();
        for &(patch, id) in &entry.members {
            let model = models
                .entry(patch)
                .or_insert_with(|| self.project_model(patch).clone());
            let code =
                dsp::with_label_project(&model.project_code, &model.nodes[id].source(), name)?;
            model.edit_source(id, &code, true)?;
            model.nodes[id].type_name = Some(name.to_owned());
        }
        self.library.invalidate();
        // Labels have no effect on audio. Do not retrigger playing voices.
        for (patch, model) in models {
            *self.project_model_mut(patch) = model;
        }
        Ok(())
    }

    pub(super) fn title_press(&mut self, id: usize) -> bool {
        let now = Instant::now();
        if let Some((prev, time)) = self.title_click.take()
            && prev == id
            && now.duration_since(time) < Duration::from_millis(400)
        {
            self.rename_node = Some(Rename {
                id,
                text: self.model.nodes[id].type_title().to_owned(),
                select_all: true,
                error: String::new(),
            });
            self.drag = None;
            true
        } else {
            self.title_click = Some((id, now));
            false
        }
    }

    pub(super) fn rename_input(&mut self, keys: &Keyboard) {
        let Some(mut rename) = self.rename_node.take() else {
            return;
        };
        for event in keys.editor_events() {
            match event {
                Input::Key(Key::Escape, true) => return,
                Input::Key(Key::Enter, true) => {
                    match self.rename_type(rename.id, &rename.text) {
                        Ok(()) => return,
                        Err(err) => rename.error = err,
                    }
                    break;
                }
                Input::Key(Key::Backspace, true) | Input::Character(_) => {
                    if rename.select_all {
                        rename.text.clear();
                        rename.select_all = false;
                    }
                    if let Input::Character(ch) = event {
                        if rename.text.chars().count() < 32 {
                            rename.text.push(ch);
                        }
                    } else {
                        rename.text.pop();
                    }
                    rename.error.clear();
                }
                _ => {}
            }
        }
        self.rename_node = Some(rename);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::Unit;

    fn edit(d: &mut Designer, id: usize, src: &str) {
        d.draft = Some(editor::Editor::new(Some(id), src.into()));
        d.apply_code(&Bus::new(), 48000).unwrap();
    }
    fn count(d: &Designer, name: &str) -> usize {
        d.project_nodes()
            .into_iter()
            .find(|e| e.0 == name)
            .map_or(0, |e| e.1)
    }

    // SPEC.md §5 – Projektets nodtyper
    #[test]
    fn variants_are_named_and_rejoin_the_original_even_after_reload() {
        let mut d = Designer::default();
        let other = d.model.add(Unit::Oscillator, 0., 0.);
        let original = d.model.nodes[0].source();
        edit(&mut d, 0, "out value; value=0.25;");
        assert_eq!(count(&d, "Osc#2"), 1);
        assert_eq!(count(&d, "Osc"), 1);
        edit(&mut d, 0, "// same\nout value; value=0.25;");
        assert_eq!(d.model.nodes[0].type_title(), "Osc#2");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("patch.json");
        d.model.save(&file).unwrap();
        d.model = Model::load(&file).unwrap();
        assert_eq!(count(&d, "Osc#2"), 1);
        edit(&mut d, 0, &original);
        assert_eq!(count(&d, "Osc"), 2);
        assert_eq!(d.model.nodes[other].source(), original);
        assert_eq!(count(&d, "Osc#2"), 0);
    }

    // SPEC.md §5 – Projektets nodtyper
    #[test]
    fn title_rename_is_shared_and_cancel_is_non_destructive() {
        let mut d = Designer::default();
        let other = d.model.add(Unit::Oscillator, 0., 0.);
        let original = d.model.nodes[0].source();
        edit(&mut d, 0, &format!("label \"Bass\";\n{original}"));
        assert_eq!(count(&d, "Bass"), 2);
        let keys = Keyboard::default();
        assert!(!d.title_press(0));
        assert!(d.title_press(0));
        keys.inject(&[Input::Character('A'), Input::Key(Key::Escape, true)]);
        d.rename_input(&keys);
        assert_eq!(count(&d, "Bass"), 2);
        d.rename_type(other, "Lead").unwrap();
        assert_eq!(count(&d, "Lead"), 2);
        assert!(d.model.nodes[0].source().contains("label \"Lead\";"));
        assert!(d.rename_type(other, "Mul").is_err());
    }

    // SPEC.md §5 – Projektets nodtyper
    #[test]
    fn group_validation_is_atomic_and_preserves_instance_values() {
        let mut d = Designer::default();
        let bus = Bus::new();
        d.create_patch(true, &bus, 48000).unwrap();
        let first = d.tracker.instruments[0].as_mut().unwrap();
        first.nodes[0].values[1] = 0.5;
        first.wires.retain(|wire| wire.from != 0);
        let before = d.model.clone();
        let saved = d.tracker.instruments.clone();
        d.edit_all_instances("Osc").unwrap();
        assert_eq!(
            d.draft.as_ref().unwrap().group,
            Some(("Osc".to_string(), 2))
        );
        assert!(
            d.apply_group("Osc", "out changed; changed=0;", &bus, 48000)
                .is_err()
        );
        assert_eq!(d.model, before);
        assert_eq!(d.tracker.instruments, saved);
        assert!(d.draft.is_some());
        let src = "label \"Pulse\"; param level=0.25; out value; value=level;";
        d.apply_group("Osc", src, &bus, 48000).unwrap();
        assert_eq!(count(&d, "Pulse"), 2);
        assert_eq!(d.project_model(0).nodes[0].values, [0.5]);
        assert_eq!(d.project_model(1).nodes[0].values, [1.0]);
        assert_eq!(d.model.wires, before.wires);
        assert_eq!(d.project_model(0).wires, saved[0].as_ref().unwrap().wires);
        assert!(d.draft.is_none());
    }
}
