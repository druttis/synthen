use super::{Metadata, Model, Wire};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    #[serde(default, skip_serializing_if = "Metadata::empty")]
    pub metadata: Metadata,
    #[serde(default)]
    pub definition: Option<usize>,
    pub parent: Option<usize>,
    pub x: f32,
    pub y: f32,
    pub inputs: Vec<(usize, usize)>,
    pub outputs: Vec<usize>,
}

impl Model {
    fn path(&self, p: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(p, |&i| self.groups[i].parent)
    }
    pub fn ancestor(&self, node: usize, scope: Option<usize>) -> Option<usize> {
        self.path(self.nodes.get(node)?.group)
            .find(|&i| self.groups[i].parent == scope)
    }

    pub fn group(&mut self, nodes: &[usize], groups: &[usize]) -> Result<usize, String> {
        if nodes.len() + groups.len() < 2
            || nodes.iter().collect::<HashSet<_>>().len() != nodes.len()
            || groups.iter().collect::<HashSet<_>>().len() != groups.len()
        {
            return Err("Select two or more distinct objects".into());
        }
        let mut scope = None;
        let (mut x, mut y) = (f32::INFINITY, f32::INFINITY);
        let objects = nodes
            .iter()
            .map(|&i| self.nodes.get(i).map(|n| (n.group, n.x, n.y)))
            .chain(
                groups
                    .iter()
                    .map(|&i| self.groups.get(i).map(|g| (g.parent, g.x, g.y))),
            );
        for object in objects {
            let (p, a, b) = object.ok_or("Invalid selection")?;
            if *scope.get_or_insert(p) != p {
                return Err("Select objects at one level".into());
            }
            x = x.min(a);
            y = y.min(b);
        }
        let id = self.groups.len();
        let parent = scope.flatten();
        self.groups.push(Group {
            metadata: Default::default(),
            definition: None,
            parent,
            x,
            y,
            inputs: vec![],
            outputs: vec![],
        });
        for &n in nodes {
            self.nodes[n].group = Some(id);
        }
        for &g in groups {
            self.groups[g].parent = Some(id);
        }
        // Keep parent ports routable even if their external cables are disconnected.
        if let Some(p) = parent {
            self.groups[id].inputs = self.groups[p]
                .inputs
                .iter()
                .copied()
                .filter(|&(n, _)| self.ancestor(n, parent) == Some(id))
                .collect();
            self.groups[id].outputs = self.groups[p]
                .outputs
                .iter()
                .copied()
                .filter(|&n| self.ancestor(n, parent) == Some(id))
                .collect();
        }
        for i in 0..self.wires.len() {
            self.expose_wire(self.wires[i]);
        }
        Ok(id)
    }

    pub fn ungroup(&mut self, id: usize) -> Result<(), String> {
        let parent = self.groups.get(id).ok_or("Unknown group")?.parent;
        self.groups.remove(id);
        let remap = |slot: &mut Option<usize>| {
            if *slot == Some(id) {
                *slot = parent;
            }
            if let Some(i) = slot
                && *i > id
            {
                *i -= 1;
            }
        };
        for n in &mut self.nodes {
            remap(&mut n.group);
            n.layouts = std::mem::take(&mut n.layouts)
                .into_iter()
                .filter(|(index, _)| *index != id)
                .map(|(index, layout)| (index - usize::from(index > id), layout))
                .collect();
        }
        for g in &mut self.groups {
            remap(&mut g.parent);
        }
        Ok(())
    }

    pub fn move_group(&mut self, id: usize, dx: f32, dy: f32) {
        let inside: Vec<_> = (0..self.groups.len())
            .map(|i| self.path(Some(i)).any(|p| p == id))
            .collect();
        for (i, g) in self.groups.iter_mut().enumerate() {
            if inside[i] {
                g.x += dx;
                g.y += dy;
            }
        }
        for n in &mut self.nodes {
            if n.group.is_some_and(|i| inside[i]) {
                n.x += dx;
                n.y += dy;
            }
        }
    }

    pub(super) fn remove_node_ports(&mut self, id: usize) {
        for g in &mut self.groups {
            let keep = |n: &mut usize| {
                if *n == id {
                    return false;
                }
                if *n > id {
                    *n -= 1;
                }
                true
            };
            g.inputs.retain_mut(|(n, _)| keep(n));
            g.outputs.retain_mut(keep);
        }
    }

    fn crossings(&self, w: Wire) -> (Vec<usize>, Vec<usize>) {
        let mut outputs: Vec<_> = self.path(self.nodes[w.from].group).collect();
        let mut inputs: Vec<_> = self.path(self.nodes[w.to].group).collect();
        // Above the common ancestor the cable is internal.
        while !outputs.is_empty() && outputs.last() == inputs.last() {
            outputs.pop();
            inputs.pop();
        }
        (outputs, inputs)
    }

    pub(super) fn expose_wire(&mut self, w: Wire) {
        let (outputs, inputs) = self.crossings(w);
        for i in outputs {
            let ports = &mut self.groups[i].outputs;
            if !ports.contains(&w.from) {
                ports.push(w.from);
            }
        }
        for i in inputs {
            let ports = &mut self.groups[i].inputs;
            let port = (w.to, w.input);
            if !ports.contains(&port) {
                ports.push(port);
            }
        }
    }

    pub(super) fn validate_groups(&self) -> Result<(), String> {
        let mut seen = vec![None; self.groups.len()];
        for (i, g) in self.groups.iter().enumerate() {
            if !g.metadata.tags.is_empty()
                && Metadata::parse_tags(&g.metadata.tags.join(","))? != g.metadata.tags
            {
                return Err("Invalid module tags".into());
            }
            if !g.x.is_finite() || !g.y.is_finite() {
                return Err("Invalid group position".into());
            }
            let mut cursor = Some(i);
            while let Some(j) = cursor {
                let mark = seen.get_mut(j).ok_or("Unknown group parent")?;
                if *mark == Some(i) {
                    return Err("Group cycle".into());
                }
                if mark.is_some() {
                    break;
                }
                *mark = Some(i);
                cursor = self.groups[j].parent;
            }
        }
        if self
            .nodes
            .iter()
            .any(|n| n.group.is_some_and(|g| g >= self.groups.len()))
        {
            return Err("Unknown node group".into());
        }
        for node in &self.nodes {
            if !node.layouts.is_empty() {
                let parents: HashSet<_> = self.path(node.group).collect();
                if node.layouts.keys().any(|id| !parents.contains(id)) {
                    return Err("Panel layout outside node's group hierarchy".into());
                }
            }
        }
        for (i, g) in self.groups.iter().enumerate() {
            let mut inputs = HashSet::new();
            for &(n, p) in &g.inputs {
                let node = self.nodes.get(n).ok_or("Unknown group input node")?;
                if p >= node.inputs().len()
                    || !inputs.insert((n, p))
                    || (node.group != Some(i)
                        && !self
                            .ancestor(n, Some(i))
                            .is_some_and(|c| self.groups[c].inputs.contains(&(n, p))))
                {
                    return Err("Invalid group input".into());
                }
            }
            let mut outputs = HashSet::new();
            for &n in &g.outputs {
                let node = self.nodes.get(n).ok_or("Unknown group output node")?;
                if node.output().is_none()
                    || !outputs.insert(n)
                    || (node.group != Some(i)
                        && !self
                            .ancestor(n, Some(i))
                            .is_some_and(|c| self.groups[c].outputs.contains(&n)))
                {
                    return Err("Invalid group output".into());
                }
            }
        }
        for &w in &self.wires {
            let (outputs, inputs) = self.crossings(w);
            if outputs
                .iter()
                .any(|&i| !self.groups[i].outputs.contains(&w.from))
                || inputs
                    .iter()
                    .any(|&i| !self.groups[i].inputs.contains(&(w.to, w.input)))
            {
                return Err("Missing group port for cable".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Unit;
    use super::*;

    // SPEC.md §5 – Gruppering i Patch
    #[test]
    fn nested_groups_share_ports_and_preserve_positions() {
        let mut m = Model::default();
        let extra = m.add(Unit::Oscillator, 20., 32.);
        assert!(m.connect(extra, 2, 0));
        let outer = m.group(&[1, 2, 3], &[]).unwrap();
        assert_eq!(m.groups[outer].inputs, [(2, 0)]);
        m.wires.retain(|w| w.to != 2 || w.input != 0);
        let inner = m.group(&[1, 2], &[]).unwrap();
        assert_eq!(m.groups[inner].inputs, [(2, 0)]);
        assert_eq!(m.groups[inner].outputs, [2]);
        assert_eq!(m.ancestor(2, None), Some(outer));
        assert_eq!(m.ancestor(2, Some(outer)), Some(inner));
        assert_eq!(m.ancestor(0, Some(outer)), None);
        assert!(m.group(&[0, 2], &[]).is_err());
        m.move_group(outer, 25., -10.);
        assert_eq!(m.nodes[2].x, 383.);
        assert_eq!(m.nodes[2].y, 125.);
        assert_eq!(m.nodes[extra].x, 20.);
        assert!(m.connect(0, 2, 0));
        assert!(m.connect(2, extra, 0));
        assert_eq!(m.groups[outer].outputs, [2]);
        assert_eq!(m.groups[inner].outputs, [2]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("groups.json");
        m.save(&path).unwrap();
        assert_eq!(Model::load(&path).unwrap(), m);
        let wires = m.wires.clone();
        m.ungroup(outer).unwrap();
        assert_eq!(m.ancestor(2, None), Some(0));
        m.ungroup(0).unwrap();
        assert_eq!(m.wires, wires);
        assert_eq!(m.nodes[2].x, 383.);
        m.validate().unwrap();
    }

    // SPEC.md §5 – Gruppering i Patch, Redigering av kodnoder
    #[test]
    fn group_ports_follow_code_inputs_and_node_removal() {
        let mut m = Model::default();
        let id = m.add(Unit::Code, 0., 0.);
        let inner = m.group(&[id, 1], &[]).unwrap();
        let outer = m.group(&[0], &[inner]).unwrap();
        assert!(m.connect(2, id, 0));
        assert!(m.connect(id, 3, 0));
        m.set_code(id, "in x; in signal; out value; value = signal;")
            .unwrap();
        for g in [inner, outer] {
            assert!(m.groups[g].inputs.contains(&(id, 1)));
            assert!(m.groups[g].outputs.contains(&id));
        }
        m.remove(0);
        for g in [inner, outer] {
            assert!(m.groups[g].inputs.contains(&(id - 1, 1)));
            assert!(m.groups[g].outputs.contains(&(id - 1)));
        }
        m.remove(id - 1);
        m.validate().unwrap();
        assert!(
            m.groups
                .iter()
                .all(|g| g.inputs.is_empty() && g.outputs == [0])
        );
    }

    // SPEC.md §5 – Gruppering i Patch
    #[test]
    fn reject_orphans_cycles_and_missing_ports() {
        let mut m = Model::default();
        let a = m.group(&[0, 1], &[]).unwrap();
        let b = m.group(&[2], &[a]).unwrap();
        m.groups[b].parent = Some(a);
        assert!(m.validate().is_err());
        m.groups[b].parent = Some(99);
        assert!(m.validate().is_err());
        m.groups[b].parent = None;
        m.groups[a].outputs.push(2);
        assert!(m.validate().is_err());
        m.groups[a].outputs.clear();
        assert!(m.validate().is_err());
    }
}
