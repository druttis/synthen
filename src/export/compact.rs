//! A patch can share its native code between several sections. Specialize a
//! port only when every invocation sees the same publisher or constant bits.
use super::{Analysis, Project};
use crate::stack::nodes::SignalSource;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Plan {
    pub bindings: BTreeMap<(usize, usize), SignalSource>,
    pub labels: BTreeSet<(usize, usize)>,
    pub frame: (bool, bool, bool),
}

impl Plan {
    pub fn new(p: &Project, a: &Analysis) -> Self {
        let ids: BTreeMap<_, _> = a
            .pool
            .keys()
            .copied()
            .enumerate()
            .map(|(i, k)| (k, i))
            .collect();
        let patches: Vec<_> = a.pool.values().collect();
        let first = a.track_ids.len() + p.lanes().len();
        let mut published = BTreeMap::new();
        let mut choices = BTreeMap::new();
        let mut frame = (false, false, false);
        // Only Global sections publish. Track and FX order does not change
        // their bindings, so inspect each consumer after the entire pre-pass.
        let globals = p.globals().iter().map(|id| Some(id.index()));
        let tracks = a
            .track_ids
            .iter()
            .map(|&i| Some(p.tracks()[i].patch.index()));
        let lanes = p.lanes().iter().map(|l| l.patch.map(|id| id.index()));
        for (index, key) in globals.chain(tracks).chain(lanes).enumerate() {
            let id = ids[&key];
            let patch = patches[id];
            for (name, slot) in patch.signal_inputs() {
                let source = published
                    .get(name)
                    .copied()
                    .unwrap_or(SignalSource::Constant(0));
                let common = choices.entry((id, *slot)).or_insert(Some(source));
                if *common != Some(source) {
                    *common = None;
                }
            }
            if index >= p.globals().len() {
                continue;
            }
            let (audio, gate, velocity) = patch.global_frame_reads();
            frame.0 |= audio;
            frame.1 |= gate;
            frame.2 |= velocity;
            let constants = patch.signal_constants();
            for (name, slot) in patch.signal_outputs() {
                if published.len() < crate::signals::LIMIT || published.contains_key(name) {
                    let source = constants
                        .get(slot)
                        .map_or(SignalSource::Direct(first + index, *slot), |&bits| {
                            SignalSource::Constant(bits)
                        });
                    published.insert(name, source);
                }
            }
        }
        let bindings: BTreeMap<_, _> = choices
            .into_iter()
            .filter_map(|(key, value)| Some((key, value?)))
            .collect();
        let labels = bindings
            .values()
            .filter_map(|source| match *source {
                SignalSource::Direct(section, slot) => Some((section, slot)),
                SignalSource::Constant(_) => None,
            })
            .collect();
        Self {
            bindings,
            labels,
            frame,
        }
    }
}
