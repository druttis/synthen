use super::*;
use crate::designer::model::Unit;
use std::collections::BTreeSet;

impl Designer {
    /// Removing the source breaks its cables, even if the old patch later
    /// returns on a different track.
    pub(super) fn disconnect_unused_publisher(&mut self, old: usize) {
        let t = &mut self.tracker;
        if t.project
            .tracks()
            .iter()
            .any(|track| track.patch.index() == old)
        {
            return;
        }
        let slots = t.instruments[old]
            .as_ref()
            .unwrap_or(&self.model)
            .nodes
            .iter()
            .filter(|n| n.unit == Unit::TrackOutput)
            .filter_map(|n| n.signal)
            .collect::<BTreeSet<_>>();
        if slots.is_empty() {
            return;
        }
        for m in t
            .instruments
            .iter_mut()
            .flatten()
            .chain(std::iter::once(&mut self.model))
        {
            for n in &mut m.nodes {
                if n.unit == Unit::TrackInput && n.signal.is_some_and(|s| slots.contains(&s)) {
                    n.signal = None;
                }
            }
        }
    }
}

impl Tracker {
    pub(in crate::designer) fn signals(&self, active: &Model) -> Vec<(u16, String)> {
        let mut result = Vec::new();
        // An input cannot read from its own patch or any downstream publisher.
        let mut blocked = BTreeSet::new();
        loop {
            let before = blocked.len();
            for (i, t) in self.project.tracks().iter().enumerate() {
                if !self.project.is_value(i) {
                    continue;
                }
                let m = self.instruments[t.patch.index()].as_ref().unwrap_or(active);
                if t.patch.index() == self.active
                    || m.nodes.iter().any(|n| {
                        n.unit == Unit::TrackInput && n.signal.is_some_and(|s| blocked.contains(&s))
                    })
                {
                    blocked.extend(
                        m.nodes
                            .iter()
                            .filter(|n| n.unit == Unit::TrackOutput)
                            .filter_map(|n| n.signal),
                    );
                }
            }
            if blocked.len() == before {
                break;
            }
        }
        for (i, t) in self.project.tracks().iter().enumerate() {
            if !self.project.is_value(i) {
                continue;
            }
            let m = self.instruments[t.patch.index()].as_ref().unwrap_or(active);
            for n in &m.nodes {
                if n.unit == Unit::TrackOutput
                    && let Some(id) = n.signal
                    && !blocked.contains(&id)
                {
                    result.push((id, format!("{} / {}", t.label.name, n.display_title())));
                }
            }
        }
        result
    }

    pub(in crate::designer) fn free_signal(&self, active: &Model) -> Result<u16, String> {
        self.available_signal(active, &BTreeSet::new())
    }

    pub(super) fn available_signal(
        &self,
        active: &Model,
        reserved: &BTreeSet<u16>,
    ) -> Result<u16, String> {
        // Orphan readers reserve their old slot too, so no unrelated new
        // publisher can silently take over after a track has been deleted.
        let used: BTreeSet<_> = self
            .instruments
            .iter()
            .flat_map(|m| &m.as_ref().unwrap_or(active).nodes)
            .filter_map(|n| n.signal)
            .collect();
        (0..synthen::random::PROJECT_WORDS as u16)
            .find(|i| !used.contains(i) && !reserved.contains(i))
            .ok_or_else(|| "No free track signal".into())
    }
}

pub(super) fn validate(p: &Project, models: &[&Model]) -> Result<(), String> {
    let ports = p
        .tracks()
        .iter()
        .map(|t| {
            let mut ports = Vec::new();
            let mut names = BTreeSet::new();
            for n in &models[t.patch.index()].nodes {
                if let Some(id) = n.signal {
                    let output = n.unit == Unit::TrackOutput;
                    if output && !names.insert(n.display_title().trim().to_lowercase()) {
                        return Err("Duplicate Track Output name".to_string());
                    }
                    ports.push((id, output));
                }
            }
            Ok(ports)
        })
        .collect::<Result<Vec<_>, String>>()?;
    for lane in p.routing_patches().flatten() {
        if models[lane.index()]
            .nodes
            .iter()
            .any(|n| n.unit == Unit::TrackOutput)
        {
            return Err("Track Output requires a Value track".into());
        }
    }
    synthen::live::value_order(p, &ports).map(|_| ())
}

// SPEC.md §112 – Publicerade styrsignaler och Track Input
#[test]
fn inserted_tracks_and_renames_do_not_retarget_inputs() {
    let mut t = Tracker::default();
    let mut active = Model::default();
    let input = active.add(Unit::TrackInput, 0., 0.);
    active.nodes[input].signal = Some(0);
    let mut control = Model::new_value().unwrap();
    let output = control.add(Unit::TrackOutput, 100., 0.);
    control.nodes[output].signal = Some(0);
    control.nodes[output].signal_name = Some("Cutoff".into());
    assert!(control.connect(0, output, 0));
    let patch = t.project.insert_patch_before_master("Control");
    t.instruments.insert(1, Some(control));
    t.project
        .add_track(Track {
            patch,
            label: Default::default(),
            destination: MASTER,
        })
        .unwrap();
    t.project.set_value_track(1, true).unwrap();
    let first = t.project.tracks()[0].clone();
    t.project.insert_track(0, first).unwrap();
    t.project.track_label_mut(2).unwrap().name = "Curve".into();
    assert_eq!(t.signals(&active), vec![(0, "Curve / Cutoff".into())]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("signals.json");
    t.save(&path, &active).unwrap();
    let (_, models) = Tracker::load(&path).unwrap();
    assert_eq!(models[0].nodes[input].signal, Some(0));
    t.project.remove_track(2).unwrap();
    assert!(t.signals(&active).is_empty());
    assert_ne!(t.free_signal(&active).unwrap(), 0);
}

// SPEC.md §112 – Publicerade styrsignaler och Track Input
#[test]
fn copied_publishers_get_fresh_slots_and_do_not_steal_readers() {
    let mut d = Designer::default();
    let bus = Bus::new();
    d.tracker.project.set_value_track(0, true).unwrap();
    d.model = Model::new_value().unwrap();
    let output = d.model.add(Unit::TrackOutput, 80., 30.);
    d.model.nodes[output].signal = Some(0);
    let master = d.tracker.fx_patch();
    let fx = d.tracker.instruments[master].as_mut().unwrap();
    let input = fx.add(Unit::TrackInput, 15., 45.);
    fx.nodes[input].signal = Some(0);
    d.create_patch(true, &bus, 48000).unwrap();
    assert_ne!(d.model.nodes[output].signal, Some(0));
    let fx = d.tracker.instruments[d.tracker.fx_patch()]
        .as_ref()
        .unwrap();
    assert_eq!(fx.nodes[input].signal, None);
}
