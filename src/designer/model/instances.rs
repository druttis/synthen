use super::{Layout, Model, Wire};
use std::collections::{HashMap, HashSet};

impl Model {
    pub fn members(&self, id: usize) -> (Vec<usize>, Vec<usize>) {
        let inside = |group: Option<usize>| {
            std::iter::successors(group, |&i| self.groups[i].parent).any(|i| i == id)
        };
        let nodes = (0..self.nodes.len())
            .filter(|&n| inside(self.nodes[n].group))
            .collect();
        let groups = (0..self.groups.len())
            .filter(|&g| inside(self.groups[g].parent))
            .collect();
        (nodes, groups)
    }

    // Map the root first, then its descendants in their existing flat order.
    // Only references internal to the tree survive this projection.
    fn copy_tree(&self, id: usize, node_base: usize, group_base: usize) -> Self {
        let (nodes, mut groups) = self.members(id);
        groups.insert(0, id);
        let map =
            |ids: &[usize], base: usize| ids.iter().copied().zip(base..).collect::<HashMap<_, _>>();
        let nmap = map(&nodes, node_base);
        let gmap = map(&groups, group_base);
        let nodes = nodes
            .into_iter()
            .map(|n| {
                let mut node = self.nodes[n].clone();
                node.group = node.group.map(|g| gmap[&g]);
                node.root = Layout::default();
                node.layouts = node
                    .layouts
                    .into_iter()
                    .filter_map(|(g, l)| Some((*gmap.get(&g)?, l)))
                    .collect();
                node
            })
            .collect();
        let groups = groups
            .into_iter()
            .map(|g| {
                let mut group = self.groups[g].clone();
                group.parent = group.parent.and_then(|p| gmap.get(&p).copied());
                for (n, _) in &mut group.inputs {
                    *n = nmap[n];
                }
                for n in &mut group.outputs {
                    *n = nmap[n];
                }
                group
            })
            .collect();
        let wires = self
            .wires
            .iter()
            .filter_map(|w| {
                Some(Wire {
                    from: *nmap.get(&w.from)?,
                    to: *nmap.get(&w.to)?,
                    input: w.input,
                })
            })
            .collect();
        Self {
            nodes,
            groups,
            wires,
        }
    }

    pub fn module(&self, id: usize) -> Result<Self, String> {
        self.groups.get(id).ok_or("Unknown group")?;
        self.validate()?;
        let mut module = self.copy_tree(id, 0, 0);
        for g in &mut module.groups {
            g.definition = None;
        }
        module.validate_module()?;
        Ok(module)
    }

    pub fn validate_module(&self) -> Result<(), String> {
        self.validate()?;
        // After hierarchy validation, a single root and no loose nodes suffice.
        if self.groups.first().is_none_or(|g| g.parent.is_some())
            || self.groups[1..].iter().any(|g| g.parent.is_none())
            || self.nodes.iter().any(|n| n.group.is_none())
            || self.groups.iter().any(|g| g.definition.is_some())
        {
            return Err("Expected one standalone module tree".into());
        }
        Ok(())
    }

    pub fn insert_module(
        &mut self,
        module: &Self,
        scope: Option<usize>,
        x: f32,
        y: f32,
    ) -> Result<usize, String> {
        module.validate_module()?;
        if scope.is_some_and(|g| g >= self.groups.len()) {
            return Err("Unknown group".into());
        }
        if std::iter::successors(scope, |&i| self.groups[i].parent)
            .any(|i| self.groups[i].definition.is_some())
        {
            return Err("Use Make unique before inserting into a shared group".into());
        }
        let id = self.groups.len();
        let mut copy = module.copy_tree(0, self.nodes.len(), id);
        let root = &module.groups[0];
        copy.translate_tree(x - root.x, y - root.y)?;
        copy.groups[0].parent = scope;
        copy.groups[0].x = x;
        copy.groups[0].y = y;
        self.groups.extend(copy.groups);
        self.nodes.extend(copy.nodes);
        self.wires.extend(copy.wires);
        Ok(id)
    }

    pub fn instance(&mut self, id: usize, dx: f32, dy: f32) -> Result<usize, String> {
        let original = self.groups.get(id).ok_or("Unknown group")?;
        let parent = original.parent;
        if std::iter::successors(parent, |&p| self.groups[p].parent)
            .any(|p| self.groups[p].definition.is_some())
        {
            return Err("Make the enclosing instance unique first".into());
        }
        let new_id = self.groups.len();
        let mut copy = self.copy_tree(id, self.nodes.len(), new_id);
        if copy.groups[1..].iter().any(|g| g.definition.is_some()) {
            return Err("Make nested instances unique first".into());
        }
        let definition = original.definition.unwrap_or_else(|| {
            let used: HashSet<_> = self.groups.iter().filter_map(|g| g.definition).collect();
            (0..).find(|n| !used.contains(n)).unwrap()
        });
        copy.translate_tree(dx, dy)?;
        self.groups[id].definition = Some(definition);
        copy.groups[0].definition = Some(definition);
        copy.groups[0].parent = parent;
        self.groups.extend(copy.groups);
        self.nodes.extend(copy.nodes);
        self.wires.extend(copy.wires);
        Ok(new_id)
    }

    fn translate_tree(&mut self, dx: f32, dy: f32) -> Result<(), String> {
        for (x, y) in self
            .groups
            .iter_mut()
            .map(|g| (&mut g.x, &mut g.y))
            .chain(self.nodes.iter_mut().map(|n| (&mut n.x, &mut n.y)))
        {
            *x += dx;
            *y += dy;
            if !x.is_finite() || !y.is_finite() {
                return Err("Invalid instance position".into());
            }
        }
        Ok(())
    }

    pub fn make_unique(&mut self, id: usize) {
        let Some(def) = self.groups.get_mut(id).and_then(|g| g.definition.take()) else {
            return;
        };
        let mut remaining = self.groups.iter_mut().filter(|g| g.definition == Some(def));
        if let Some(last) = remaining.next()
            && remaining.next().is_none()
        {
            last.definition = None;
        }
    }

    fn definition_shape(&self, id: usize) -> (Self, Vec<f64>) {
        let mut shape = self.copy_tree(id, 0, 0);
        let root = &self.groups[id];
        let mut offsets = Vec::new();
        let mut record =
            |x: f32, y: f32| offsets.extend([x as f64 - root.x as f64, y as f64 - root.y as f64]);
        for n in &mut shape.nodes {
            record(n.x, n.y);
            n.x = 0.;
            n.y = 0.;
            n.values.clear();
            n.ports = None;
            n.layouts.retain(|_, l| *l != Layout::default());
        }
        for g in &mut shape.groups {
            record(g.x, g.y);
            g.x = 0.;
            g.y = 0.;
        }
        shape
            .wires
            .sort_unstable_by_key(|w| (w.from, w.to, w.input));
        (shape, offsets)
    }

    // Called after group and port validation, so all membership paths are valid.
    pub(super) fn validate_instances(&self) -> Result<(), String> {
        let mut linked: HashMap<usize, Vec<usize>> = HashMap::new();
        for (id, g) in self.groups.iter().enumerate() {
            let Some(def) = g.definition else { continue };
            if std::iter::successors(g.parent, |&p| self.groups[p].parent)
                .any(|p| self.groups[p].definition.is_some())
            {
                return Err("Overlapping shared instances".into());
            }
            linked.entry(def).or_default().push(id);
        }
        for ids in linked.values() {
            if ids.len() < 2 {
                return Err("Missing peer for shared definition".into());
            }
            let (shape, positions) = self.definition_shape(ids[0]);
            if ids[1..].iter().any(|&i| {
                let (peer, offsets) = self.definition_shape(i);
                // Translating f32 canvas coordinates can introduce subpixel rounding.
                peer != shape
                    || positions
                        .iter()
                        .zip(offsets)
                        .any(|(a, b)| (a - b).abs() > 0.01)
            }) {
                return Err("Incompatible shared instances".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::model::Unit;

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn standalone_file_remaps_nested_ports_code_wires_and_layouts() {
        let mut source = Model::default();
        let code = source.add(Unit::Code, 100., 90.);
        source.set_code(code, "in x; out y; y = x * 2;").unwrap();
        source.nodes[code].values[0] = 0.75;
        source.connect(code, 2, 0);
        let inner = source.group(&[code, 2], &[]).unwrap();
        let root = source.group(&[1], &[inner]).unwrap();
        source.nodes[code].layout_mut(Some(inner)).panel = Some([20., 30.]);
        source.instance(root, 10., 10.).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested.json");
        source.module(root).unwrap().save(&path).unwrap();
        let module = Model::load(&path).unwrap();
        assert_eq!(module.groups[0].definition, None);
        assert_eq!(module.wires.len(), 2);
        let mut target = Model::default();
        let scope = target.group(&[0, 1], &[]).unwrap();
        let id = target
            .insert_module(&module, Some(scope), 200., 220.)
            .unwrap();
        let group = &target.groups[id];
        assert_eq!((group.parent, group.x, group.y), (Some(scope), 200., 220.));
        assert_eq!(group.inputs, [(5, 0)]);
        assert_eq!(group.outputs, [5]);
        assert_eq!(target.nodes[6].layout(Some(id + 1)).panel, Some([20., 30.]));
        assert_eq!(target.nodes[6].values, [0.75]);
        assert_eq!(target.nodes[6].source(), source.nodes[code].source());
        assert!(target.wires.contains(&Wire {
            from: 6,
            to: 5,
            input: 0
        }));
        target.validate().unwrap();
        target.build(48000).unwrap();
    }

    // SPEC.md §5 – Modulbibliotek och miniatyrbilder
    #[test]
    fn insertion_rejects_malformed_trees_and_shared_scopes_atomically() {
        let mut target = Model::default();
        let inner = target.group(&[0, 1], &[]).unwrap();
        let root = target.group(&[2], &[inner]).unwrap();
        let module = target.module(root).unwrap();
        target.instance(root, 100., 0.).unwrap();
        let before = target.clone();
        assert!(target.insert_module(&module, Some(inner), 0., 0.).is_err());
        let mut malformed = module.clone();
        malformed.groups[1].parent = None;
        assert!(target.insert_module(&malformed, None, 0., 0.).is_err());
        let mut loose = module.clone();
        loose.add(Unit::Gain, 0., 0.);
        assert!(target.insert_module(&loose, None, 0., 0.).is_err());
        assert!(
            target
                .insert_module(&Model::default(), None, 0., 0.)
                .is_err()
        );
        assert_eq!(target, before);
    }

    // SPEC.md §5 – Delade instanser i Patch
    #[test]
    fn copying_a_tree_keeps_inner_layouts_and_only_internal_wires() {
        let mut m = Model::default();
        let inner = m.group(&[0, 2], &[]).unwrap();
        let root = m.group(&[1], &[inner]).unwrap();
        m.nodes[0].layout_mut(None).panel_hidden = true;
        m.nodes[0].layout_mut(Some(root)).panel = Some([10., 25.]);
        m.nodes[0].layout_mut(Some(inner)).panel_hidden = true;
        m.nodes[0].values[0] = 7.;
        let peer = m.instance(root, 30., 50.).unwrap();
        let (nodes, groups) = m.members(peer);
        assert_eq!(groups.len(), 1);
        assert_eq!(nodes.len(), 3);
        assert_eq!(m.groups[peer].outputs, [nodes[2]]);
        assert_eq!(m.groups[groups[0]].inputs, [(nodes[2], 1)]);
        assert_eq!(m.wires.len(), 5);
        assert!(!m.wires.iter().any(|w| w.from == nodes[2] && w.to == 3));
        let osc = &m.nodes[nodes[0]];
        assert_eq!(osc.values[0], 7.);
        assert_eq!(osc.x, m.nodes[0].x + 30.);
        assert!(!osc.layout(None).panel_hidden);
        assert_eq!(osc.layout(Some(peer)).panel, Some([10., 25.]));
        assert!(osc.layout(Some(groups[0])).panel_hidden);
        m.nodes[nodes[0]].values[0] = -12.;
        assert_eq!(m.nodes[0].values[0], 7.);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instances.json");
        m.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), m);
    }

    // SPEC.md §5 – Delade instanser i Patch
    #[test]
    fn make_unique_detaches_singleton_and_keeps_wiring() {
        let mut m = Model::default();
        let a = m.group(&[0, 1], &[]).unwrap();
        let b = m.instance(a, 200., 0.).unwrap();
        let c = m.instance(b, 200., 0.).unwrap();
        let wires = m.wires.clone();
        let nodes = m.nodes.clone();
        m.make_unique(b);
        assert_eq!(m.groups[b].definition, None);
        assert!(m.groups[a].definition.is_some());
        assert_eq!(m.groups[a].definition, m.groups[c].definition);
        m.make_unique(c);
        assert!(m.groups.iter().all(|g| g.definition.is_none()));
        assert_eq!(m.wires, wires);
        assert_eq!(m.nodes, nodes);
    }

    // SPEC.md §5 – Delade instanser i Patch
    #[test]
    fn only_whole_instances_can_move_independently() {
        let mut m = Model::default();
        let inner = m.group(&[0, 2], &[]).unwrap();
        let a = m.group(&[1], &[inner]).unwrap();
        let b = m.instance(a, 300., -20.).unwrap();
        m.move_group(b, -20.4, 64.7);
        m.validate().unwrap();
        let (nodes, groups) = m.members(b);
        m.nodes[nodes[0]].x += 8.;
        assert!(m.validate().is_err());
        m.nodes[nodes[0]].x -= 8.;
        m.groups[groups[0]].y += 8.;
        assert!(m.validate().is_err());
    }

    // SPEC.md §5 – Delade instanser i Patch
    #[test]
    fn overlapping_or_incompatible_links_are_rejected() {
        let mut m = Model::default();
        let child = m.group(&[0, 2], &[]).unwrap();
        let root = m.group(&[1], &[child]).unwrap();
        let peer = m.instance(root, 0., 0.).unwrap();
        assert!(m.instance(child, 0., 0.).is_err());
        let (nodes, groups) = m.members(peer);
        m.groups[groups[0]].definition = Some(99);
        m.groups[child].definition = Some(99);
        assert!(m.validate_instances().is_err());
        m.make_unique(child);
        m.validate_instances().unwrap();
        m.nodes[nodes[0]].unit = Unit::Lfo;
        assert!(m.validate_instances().is_err());
        m.nodes[nodes[0]].unit = Unit::Oscillator;
        m.nodes[nodes[0]].layout_mut(Some(peer)).panel_hidden = true;
        assert!(m.validate_instances().is_err());
        m.nodes[nodes[0]].layout_mut(Some(peer)).panel_hidden = false;
        m.validate_instances().unwrap();
        m.wires.pop();
        assert!(m.validate_instances().is_err());
        m.make_unique(peer);
        m.instance(child, 0., 0.).unwrap();
        assert!(m.instance(root, 0., 0.).is_err());
    }
}
