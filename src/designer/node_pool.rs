//! The project pool is derived from patch contents. Never cache node indices
//! across structural edits, and count a shared patch only once.
use super::*;
use std::collections::{BTreeMap, HashMap};
use synthen::dsp;

struct Entry {
    program: dsp::Program,
    type_id: Option<String>,
    name: String,
    members: Vec<(usize, usize)>,
}

fn type_stats(entries: &[Entry], patch: usize, id: usize) -> Option<(&str, usize, usize)> {
    let entry = entries.iter().find(|e| e.members.contains(&(patch, id)))?;
    let other_types = entries
        .iter()
        .filter(|e| e.name != entry.name && e.program == entry.program)
        .count();
    Some((&entry.name, entry.members.len(), other_types))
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
        let mut sources = HashMap::new();
        for patch in 0..self.tracker.instruments.len() {
            for (id, node) in self.project_model(patch).nodes.iter().enumerate() {
                let source = (node.type_id.clone(), node.source());
                let index = if let Some(&known) = sources.get(&source) {
                    known
                } else {
                    let Ok(mut program) = dsp::compile_project(&self.model.project_code, &source.1)
                    else {
                        continue;
                    };
                    let label = program.label.take();
                    let program = program.into_node_identity();
                    let index = entries
                        .iter()
                        .position(|e| e.type_id == node.type_id && e.program == program)
                        .unwrap_or_else(|| {
                            let base = node
                                .type_name
                                .as_deref()
                                .or(label.as_deref())
                                .unwrap_or_else(|| node.type_title());
                            let name = available(base, &entries, None);
                            entries.push(Entry {
                                type_id: node.type_id.clone(),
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
        let entries = self.types();
        self.update_dialog_stats(&entries);
        for entry in entries {
            for (patch, id) in entry.members {
                let node = &mut self.project_model_mut(patch).nodes[id];
                if node.type_title() != entry.name {
                    node.type_name = Some(entry.name.clone());
                }
            }
        }
    }

    pub(super) fn refresh_dialog_stats(&mut self) {
        if !self.dialogs.is_empty() {
            self.update_dialog_stats(&self.types());
        }
    }

    fn update_dialog_stats(&mut self, entries: &[Entry]) {
        // Parked windows resolve against the latest definitions on return.
        for dialog in &mut self.dialogs {
            if let Some((name, instances, shared)) =
                type_stats(entries, self.tracker.active, dialog.id)
            {
                name.clone_into(&mut dialog.name);
                dialog.instances = instances;
                dialog.shared = shared;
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
        let target = available(requested, &entries, Some(name));
        let identity = self.edit_identity(entry, &entries);
        let mut models = BTreeMap::new();
        for &(patch, id) in &entry.members {
            let next = models
                .entry(patch)
                .or_insert_with(|| self.project_model(patch).clone());
            next.edit_source(id, source, true)
                .map_err(|e| format!("Patch {}, node {}: {e}", patch + 1, id + 1))?;
            next.nodes[id].type_name = Some(target.clone());
            next.nodes[id].type_id = Some(identity.clone());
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

    pub(super) fn assign_name(&self, next: &mut Model, id: usize) -> Result<(), String> {
        let entries = self.types();
        let node = &mut next.nodes[id];
        let label = dsp::compile_project(&self.model.project_code, &node.source())
            .map_err(|e| e.to_string())?
            .label;
        node.type_name = Some(available(
            label.as_deref().unwrap_or("Code"),
            &entries,
            None,
        ));
        node.type_id = Some(fresh_ids("code", &entries).next().unwrap());
        Ok(())
    }

    /// Older projects may have several edits based on the same unit. Prefer
    /// the original DSP, then the earliest remaining implicit definition.
    fn factory_entry<'a>(&self, entries: &'a [Entry], unit: model::Unit) -> Option<&'a Entry> {
        // A variable-bound factory node always starts with the first declared float.
        // Inserting an edited definition is still possible via Project or a node file.
        if matches!(
            unit,
            model::Unit::Code | model::Unit::Read | model::Unit::Accumulate
        ) {
            return None;
        }
        let key = format!("factory:{unit:?}");
        if let Some(e) = entries.iter().find(|e| e.type_id.as_ref() == Some(&key)) {
            return Some(e);
        }
        let mut implicit = entries.iter().filter(|e| {
            e.type_id.is_none()
                && e.members
                    .iter()
                    .any(|&(p, i)| self.project_model(p).nodes[i].unit == unit)
        });
        let first = implicit.next()?;
        let original = dsp::node_identity_project(&self.model.project_code, &unit.source()).ok()?;
        if first.program == original {
            return Some(first);
        }
        implicit.find(|e| e.program == original).or(Some(first))
    }

    fn edit_identity(&self, entry: &Entry, entries: &[Entry]) -> String {
        if let Some(id) = &entry.type_id {
            return id.clone();
        }
        for &(patch, id) in &entry.members {
            let unit = self.project_model(patch).nodes[id].unit;
            if self
                .factory_entry(entries, unit)
                .is_some_and(|e| e.name == entry.name)
            {
                return format!("factory:{unit:?}");
            }
        }
        fresh_ids("shared", entries).next().unwrap()
    }

    pub(super) fn node_type_info(&self, id: usize) -> Result<(String, usize), String> {
        self.node_type_stats(id)
            .map(|(name, count, _)| (name, count))
    }

    pub(super) fn node_type_stats(&self, id: usize) -> Result<(String, usize, usize), String> {
        type_stats(&self.types(), self.tracker.active, id)
            .map(|(name, instances, shared)| (name.to_owned(), instances, shared))
            .ok_or_else(|| "Missing node".into())
    }

    pub(super) fn make_unique(&mut self, id: usize) -> Result<(), String> {
        let entries = self.types();
        let entry = entries
            .iter()
            .find(|e| e.members.contains(&(self.tracker.active, id)))
            .ok_or("Missing node")?;
        if entry.members.len() < 2 {
            return Err("Already unique".into());
        }
        let node = &mut self.model.nodes[id];
        node.type_id = Some(fresh_ids("unique", &entries).next().unwrap());
        node.type_name = Some(available(&entry.name, &entries, None));
        self.library.invalidate();
        self.refresh_dialog_stats();
        Ok(())
    }

    /// Retain the preset's own settings (including the LFO preset) while
    /// adopting the project's current definition and compatible ports.
    pub(super) fn resolve_factory(&self, node: &mut model::Node) -> Result<(), String> {
        let mut model = Model {
            project_code: self.model.project_code.clone(),
            nodes: vec![node.clone()],
            wires: Vec::new(),
        };
        self.resolve_definitions(&mut model, node.type_id.is_some())?;
        *node = model.nodes.pop().unwrap();
        Ok(())
    }

    pub(super) fn resolve_factory_model(&self, model: &mut Model) -> Result<(), String> {
        let mut candidate = model.clone();
        self.resolve_definitions(&mut candidate, true)?;
        *model = candidate;
        Ok(())
    }

    fn resolve_definitions(&self, model: &mut Model, preserve_values: bool) -> Result<(), String> {
        let entries = self.types();
        for index in 0..model.nodes.len() {
            let node = &model.nodes[index];
            let entry = match &node.type_id {
                Some(key) => entries.iter().find(|e| e.type_id.as_ref() == Some(key)),
                None => self.factory_entry(&entries, node.unit),
            };
            let Some(entry) = entry else { continue };
            let (patch, id) = entry.members[0];
            let source = self.project_model(patch).nodes[id].source();
            if node.source() != source {
                model.edit_source(index, &source, preserve_values)?;
            }
            let node = &mut model.nodes[index];
            if node.type_title() != entry.name {
                node.type_name = Some(entry.name.clone());
            }
            node.type_id = entry.type_id.clone();
        }
        Ok(())
    }

    /// Keep local groups separate. A factory override can retain its role
    /// when replacing the only patch using it, or when the definitions agree.
    pub(super) fn remap_import(&self, model: &mut Model) {
        let mut entries = self.types();
        for entry in &mut entries {
            entry
                .members
                .retain(|&(patch, _)| patch != self.tracker.active);
        }
        entries.retain(|entry| !entry.members.is_empty());
        let mut mapping = HashMap::new();
        let mut free = fresh_ids("import", &entries);
        for node in &mut model.nodes {
            let Some(key) = &node.type_id else { continue };
            let resolved = mapping.entry(key.clone()).or_insert_with(|| {
                if key.starts_with("factory:")
                    || key.starts_with("file:")
                    || key == "template:fx-gain"
                {
                    let existing = entries
                        .iter()
                        .find(|e| e.type_id.as_ref() == Some(key))
                        .or_else(|| {
                            if key.starts_with("factory:") {
                                self.factory_entry(&entries, node.unit)
                            } else {
                                None
                            }
                        });
                    match existing {
                        None => return Some(key.clone()),
                        Some(e)
                            if dsp::node_identity_project(&model.project_code, &node.source())
                                .is_ok_and(|program| program == e.program) =>
                        {
                            return e.type_id.clone();
                        }
                        _ => {}
                    }
                }
                Some(free.next().unwrap())
            });
            node.type_id = resolved.clone();
        }
    }

    pub(super) fn rename_type(&mut self, id: usize, text: &str) -> Result<(), String> {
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
        let identity = self.edit_identity(entry, &entries);
        let mut models = BTreeMap::new();
        for &(patch, id) in &entry.members {
            let model = models
                .entry(patch)
                .or_insert_with(|| self.project_model(patch).clone());
            let code =
                dsp::with_label_project(&model.project_code, &model.nodes[id].source(), name)?;
            if model.nodes[id].project_variable.is_none() {
                model.edit_source(id, &code, true)?;
                model.nodes[id].type_id = Some(identity.clone());
            }
            model.nodes[id].type_name = Some(name.to_owned());
        }
        self.library.invalidate();
        // Labels have no effect on audio. Do not retrigger playing voices.
        for (patch, model) in models {
            *self.project_model_mut(patch) = model;
        }
        self.refresh_dialog_stats();
        Ok(())
    }
}

fn fresh_ids<'a>(prefix: &'a str, entries: &'a [Entry]) -> impl Iterator<Item = String> + 'a {
    (1..)
        .map(move |i| format!("{prefix}:{i}"))
        .filter(move |key| entries.iter().all(|e| e.type_id.as_ref() != Some(key)))
}

pub(super) fn validate_type_ids(models: &[Model]) -> Result<(), String> {
    let mut definitions = HashMap::new();
    for model in models {
        for node in &model.nodes {
            let Some(id) = &node.type_id else { continue };
            if id.trim().is_empty() {
                return Err("Empty node type ID".into());
            }
            let program = dsp::node_identity_project(&model.project_code, &node.source())?;
            if let Some(previous) = definitions.insert(id, program.clone())
                && previous != program
            {
                return Err(format!("Conflicting definitions for node type {id}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::Unit;

    fn count(d: &Designer, name: &str) -> usize {
        d.project_nodes()
            .into_iter()
            .find(|e| e.0 == name)
            .map_or(0, |e| e.1)
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn detached_type_stays_separate_after_edit_reload_and_import() {
        let mut d = Designer::default();
        let other = d.model.add(Unit::Oscillator, 500., 200.);
        let original = d.model.nodes[0].source();
        let saved = d.model.clone();
        assert_eq!(d.node_type_info(0).unwrap(), ("Osc".into(), 2));
        d.make_unique(0).unwrap();
        assert!(d.make_unique(0).is_err());
        assert_eq!(d.node_type_info(0).unwrap(), ("Osc#2".into(), 1));
        assert_eq!(d.node_type_info(other).unwrap(), ("Osc".into(), 1));
        assert_eq!(d.model.wires, saved.wires);
        assert_eq!(d.model.nodes[0].values, saved.nodes[0].values);
        assert_eq!(d.model.nodes[other], saved.nodes[other]);
        let bus = Bus::new();
        d.apply_group("Osc#2", "out value; value=0.25;", &bus, 48000)
            .unwrap();
        d.apply_group("Osc#2", &original, &bus, 48000).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("patch.json");
        d.model.save(&path).unwrap();
        d.model = Model::load(&path).unwrap();
        assert_eq!(count(&d, "Osc#2"), 1);
        let detached = d
            .project_nodes()
            .into_iter()
            .find(|e| e.0 == "Osc#2")
            .unwrap();
        d.model.nodes.push(detached.2.nodes[0].clone());
        assert_eq!(count(&d, "Osc#2"), 2);
        let mut imported = d.model.clone();
        d.remap_import(&mut imported);
        assert_ne!(imported.nodes[0].type_id, d.model.nodes[0].type_id);
        assert_eq!(
            imported.nodes[0].type_id,
            imported.nodes.last().unwrap().type_id
        );
        imported
            .edit_source(0, "out value; value=0.5;", true)
            .unwrap();
        assert!(validate_type_ids(&[imported]).is_err());
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn factory_follows_legacy_edit_and_shared_rename_in_wired_template() {
        let mut d = Designer::default();
        let other = d.model.add(Unit::Oscillator, 500., 200.);
        let source = "param level=0.25; out value; value=level;";
        d.model.edit_source(0, source, true).unwrap();
        d.model
            .edit_source(other, &format!("// same\n{source}"), true)
            .unwrap();
        assert_eq!(count(&d, "Osc"), 2);
        let mut preset = Model::default().nodes.remove(0);
        d.resolve_factory(&mut preset).unwrap();
        assert_eq!(preset.source(), source);
        assert_eq!(preset.values, [0.25]);
        d.rename_type(other, "Lead").unwrap();
        assert_eq!(count(&d, "Lead"), 2);
        assert!(d.rename_type(other, "Mul").is_err());
        assert!(d.rename_type(other, " ").is_err());
        let mut patch = Model::default();
        let wires = patch.wires.clone();
        d.resolve_factory_model(&mut patch).unwrap();
        assert_eq!(patch.wires, wires);
        assert_eq!(patch.nodes[0].values, [1.]);
        assert_eq!(patch.nodes[0].source(), d.model.nodes[0].source());
        assert_eq!(patch.nodes[0].type_id, d.model.nodes[0].type_id);
        assert_eq!(patch.nodes[0].type_title(), "Lead");
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn fx_template_reuses_edited_input_without_claiming_unrelated_code() {
        let mut d = Designer {
            model: Model::new_fx().unwrap(),
            ..Designer::default()
        };
        let bus = Bus::new();
        let source = d.model.nodes[0].source();
        let (name, _) = d.node_type_info(0).unwrap();
        let changed =
            format!("label \"InputGain\";\n{source}").replace("left = l;", "left = l * 0.5;");
        d.apply_group(&name, &changed, &bus, 48000).unwrap();
        let mut fresh = Model::new_fx().unwrap();
        let wires = fresh.wires.clone();
        d.resolve_factory_model(&mut fresh).unwrap();
        assert_eq!(fresh.nodes[0].source(), changed);
        assert_eq!(fresh.nodes[0].type_title(), "InputGain");
        assert_eq!(fresh.wires, wires);
        let mut plain = Model::default();
        let i = plain.add(Unit::Code, 0., 0.);
        plain.set_code(i, &source).unwrap();
        d.resolve_factory_model(&mut plain).unwrap();
        assert_eq!(plain.nodes[i].source(), source);
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn osc_rename_and_apply_keep_values_and_lfo_preset() {
        let mut d = Designer::default();
        let lfo = d.model.add(Unit::Lfo, 500., 200.);
        d.model.nodes[0].values[1] = 0.6;
        d.model.nodes[0].values[5] = -12.;
        let original = d.model.nodes[0].values.clone();
        let preset = d.model.nodes[lfo].values.clone();
        d.rename_type(0, "Tone").unwrap();
        let source = d.model.nodes[0].source();
        d.apply_group("Tone", &source, &Bus::new(), 48000).unwrap();
        assert_eq!(d.model.nodes[0].values, original);
        assert_eq!(d.model.nodes[lfo].values, preset);
        let mut patch = Model::default();
        let id = patch.add(Unit::Lfo, 48., 56.);
        let mut fresh = patch.nodes[id].clone();
        d.resolve_factory_model(&mut patch).unwrap();
        assert_eq!(patch.nodes[id].values, preset);
        assert_eq!(patch.nodes[id].type_title(), "Tone");
        d.resolve_factory(&mut fresh).unwrap();
        assert_eq!(fresh.values, preset);
        assert_eq!(fresh.source(), source);
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn stats_count_other_definitions_once_each_after_rename_and_apply() {
        let mut d = Designer::default();
        for i in 0..5 {
            d.model.add(Unit::Oscillator, i as f32, 0.);
        }
        d.make_unique(4).unwrap();
        d.make_unique(5).unwrap();
        d.model.nodes.push(d.model.nodes[4].clone());
        d.model.nodes[4].values[1] = 0.1;
        d.rename_type(4, "Twin").unwrap();
        let source = format!("// alternate spelling\n{}", d.model.nodes[5].source());
        d.apply_group("Osc#3", &source, &Bus::new(), 48000).unwrap();
        assert_eq!(d.node_type_stats(0).unwrap(), ("Osc".into(), 4, 2));
        assert_eq!(d.node_type_stats(4).unwrap(), ("Twin".into(), 2, 2));
        assert_eq!(d.node_type_stats(5).unwrap(), ("Osc#3".into(), 1, 2));
        d.apply_group("Twin", "out value; value = 0.1;", &Bus::new(), 48000)
            .unwrap();
        assert_eq!(d.node_type_stats(0).unwrap(), ("Osc".into(), 4, 1));
        assert_eq!(d.node_type_stats(4).unwrap(), ("Twin".into(), 2, 0));
        assert_eq!(d.node_type_stats(5).unwrap(), ("Osc#3".into(), 1, 1));
    }

    // SPEC.md §29 – Delade noddefinitioner och Make Unique
    #[test]
    fn separate_code_drafts_remain_independent_with_identical_dsp() {
        let mut d = Designer::default();
        for _ in 0..2 {
            let mut next = d.model.clone();
            let id = next.add(Unit::Code, 0., 0.);
            next.set_code(id, "label \"New\"; out value; value=1;")
                .unwrap();
            d.assign_name(&mut next, id).unwrap();
            d.model = next;
        }
        assert_eq!(count(&d, "New"), 1);
        assert_eq!(count(&d, "New#2"), 1);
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
