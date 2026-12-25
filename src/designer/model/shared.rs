use super::{Model, Unit, Wire};
use std::collections::BTreeMap;

// Member order is preserved when a tree is instantiated. Resolve all siblings
// before an edit, since inserting or removing members changes their ordinals.
struct Peer {
    nodes: BTreeMap<usize, usize>,
    groups: BTreeMap<usize, usize>,
    dx: f32,
    dy: f32,
}
impl Peer {
    fn wire(&self, w: Wire) -> Wire {
        Wire {
            from: self.nodes[&w.from],
            to: self.nodes[&w.to],
            input: w.input,
        }
    }
}
impl Model {
    pub fn set_mode(&mut self, id: usize, mode: super::NodeMode) {
        for n in self.linked_nodes(id) {
            self.nodes[n].mode = mode;
        }
        self.nodes[id].mode = mode;
    }

    pub fn set_metadata(&mut self, group: usize, data: super::Metadata) {
        for peer in self.peers(Some(group)) {
            self.groups[peer.groups[&group]].metadata = data.clone();
        }
        self.groups[group].metadata = data;
    }

    fn peers(&self, mut scope: Option<usize>) -> Vec<Peer> {
        while let Some(root) = scope {
            let g = &self.groups[root];
            if let Some(def) = g.definition {
                let (nodes, groups) = self.members(root);
                return self
                    .groups
                    .iter()
                    .enumerate()
                    .filter(|(id, p)| *id != root && p.definition == Some(def))
                    .map(|(id, p)| {
                        let (ns, gs) = self.members(id);
                        let mut mapping: BTreeMap<_, _> = groups.iter().copied().zip(gs).collect();
                        mapping.insert(root, id);
                        Peer {
                            nodes: nodes.iter().copied().zip(ns).collect(),
                            groups: mapping,
                            dx: p.x - g.x,
                            dy: p.y - g.y,
                        }
                    })
                    .collect();
            }
            scope = g.parent;
        }
        vec![]
    }

    pub fn add_in(&mut self, scope: Option<usize>, unit: Unit, x: f32, y: f32) -> usize {
        let peers = self.peers(scope);
        let id = self.add(unit, x, y);
        self.nodes[id].group = scope;
        for p in peers {
            let n = self.add(unit, x + p.dx, y + p.dy);
            self.nodes[n].group = scope.map(|s| p.groups[&s]);
        }
        id
    }

    pub fn remove_shared(&mut self, id: usize) {
        let mut ids = vec![id];
        for p in self.peers(self.nodes[id].group) {
            ids.push(p.nodes[&id]);
        }
        ids.sort_unstable();
        for n in ids.into_iter().rev() {
            self.remove(n);
        }
    }

    pub(super) fn linked_nodes(&self, id: usize) -> Vec<usize> {
        self.peers(self.nodes[id].group)
            .iter()
            .map(|p| p.nodes[&id])
            .collect()
    }

    pub fn sync_layout(&mut self, id: usize, scope: Option<usize>) {
        for p in self.peers(scope) {
            let target = scope.map(|s| p.groups[&s]);
            let layout = self.nodes[id].layout(scope).clone();
            *self.nodes[p.nodes[&id]].layout_mut(target) = layout;
        }
    }

    pub fn place_node(&mut self, id: usize, [x, y]: [f32; 2]) {
        for p in self.peers(self.nodes[id].group) {
            let n = &mut self.nodes[p.nodes[&id]];
            n.x = x + p.dx;
            n.y = y + p.dy;
        }
        self.nodes[id].x = x;
        self.nodes[id].y = y;
    }

    pub fn shift_group(&mut self, id: usize, x: f32, y: f32) {
        for p in self.peers(self.groups[id].parent) {
            self.move_group(p.groups[&id], x, y);
        }
        self.move_group(id, x, y);
    }

    pub fn edit_wire(&mut self, scope: Option<usize>, w: Wire, add: bool) -> bool {
        let peers = self.peers(scope);
        let mut changed = false;
        for wire in std::iter::once(w).chain(peers.iter().map(|p| p.wire(w))) {
            if add {
                changed |= self.connect(wire.from, wire.to, wire.input);
            } else if let Some(i) = self.wires.iter().position(|v| *v == wire) {
                self.wires.remove(i);
                changed = true;
            }
        }
        changed
    }

    pub fn group_in(
        &mut self,
        scope: Option<usize>,
        nodes: &[usize],
        groups: &[usize],
    ) -> Result<usize, String> {
        let peers = self.peers(scope);
        let id = self.group(nodes, groups)?;
        for p in peers {
            let ns: Vec<_> = nodes.iter().map(|n| p.nodes[n]).collect();
            let gs: Vec<_> = groups.iter().map(|g| p.groups[g]).collect();
            let other = self.group(&ns, &gs)?;
            // External connections may differ, but port order belongs to the definition.
            self.groups[other].inputs = self.groups[id]
                .inputs
                .iter()
                .map(|(n, i)| (p.nodes[n], *i))
                .collect();
            self.groups[other].outputs =
                self.groups[id].outputs.iter().map(|n| p.nodes[n]).collect();
        }
        Ok(id)
    }

    pub fn dissolve(&mut self, id: usize) -> Result<(Option<usize>, Vec<usize>), String> {
        let mut parent = self.groups[id].parent;
        let mut ids = vec![id];
        for p in self.peers(parent) {
            ids.push(p.groups[&id]);
        }
        if self.groups[id].definition.is_some() {
            self.make_unique(id);
        }
        ids.sort_unstable();
        for &g in ids.iter().rev() {
            self.ungroup(g)?;
            if let Some(i) = &mut parent
                && *i > g
            {
                *i -= 1;
            }
        }
        Ok((parent, ids))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use synthen::live::Event;

    // SPEC.md §5 – Delade instanser i Patch
    #[test]
    fn edits_from_either_tree_preserve_local_settings_and_links() {
        let mut m = Model::default();
        let a = m.group(&[0, 2], &[]).unwrap();
        let b = m.instance(a, 250., 32.).unwrap();
        let c = m.instance(a, 500., 32.).unwrap();
        let (ns, _) = m.members(b);
        m.nodes[ns[0]].values[0] = 12.;
        m.place_node(ns[0], [350., 320.]);
        assert_eq!(m.nodes[0].x, 100.);
        assert_eq!(m.nodes[0].values[0], 1.);
        let code = m.add_in(Some(b), Unit::Code, 48., 96.);
        let source = "in signal; out value; value = signal * 2;";
        m.set_code(code, source).unwrap();
        let w = Wire {
            from: ns[0],
            to: code,
            input: 0,
        };
        assert!(m.edit_wire(Some(b), w, true));
        let local = m.members(a).0[2];
        assert_eq!(m.nodes[local].source(), source);
        assert!(m.wires.contains(&Wire {
            from: 0,
            to: local,
            input: 0
        }));
        m.nodes[local].layout_mut(Some(a)).panel_hidden = true;
        m.sync_layout(local, Some(a));
        assert!(m.nodes[code].layout(Some(b)).panel_hidden);
        let subgroup = m.group_in(Some(a), &[0, local], &[]).unwrap();
        m.shift_group(subgroup, 16., 8.);
        m.validate().unwrap();
        let nested = m.members(c).1[0];
        assert_eq!(m.dissolve(nested).unwrap().0, Some(c));
        m.validate().unwrap();
        m.make_unique(c);
        assert!(m.edit_wire(Some(b), w, false));
        m.remove_shared(code);
        m.validate().unwrap();
        assert_eq!(m.members(a).0.len(), 2);
        assert_eq!(m.members(b).0.len(), 2);
        assert_eq!(m.members(c).0.len(), 3);
        assert_eq!(m.nodes[ns[0]].values[0], 12.);
    }

    // SPEC.md §5 – Delade instanser i Patch
    #[test]
    fn accumulators_have_independent_state_and_parameters() {
        let mut m = Model {
            groups: vec![],
            nodes: vec![],
            wires: vec![],
        };
        let code = m.add(Unit::Code, 0., 0.);
        m.set_code(code, "in step; state z; audioout l,r; z += step; l=z; r=z;")
            .unwrap();
        let env = m.add(Unit::Envelope, 0., 200.);
        let a = m.group(&[code, env], &[]).unwrap();
        m.nodes[code].values[0] = 0.125;
        let b = m.instance(a, 240., 0.).unwrap();
        let other = m.members(b).0[0];
        m.nodes[other].values[0] = 0.25;
        let mut pool = m.build(48000).unwrap();
        pool.event(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        assert_eq!(pool.sample(), [0.375; 2]);
        assert_eq!(pool.sample(), [0.75; 2]);
    }
}
