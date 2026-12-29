//! Song-wide specialization. Keep the editor graph local to each patch;
//! only the liveness walk needs a common index space across patch boundaries.
use super::{
    Patch, compiler,
    fold::{self, Families},
    functions, op,
    specialize::Frozen,
};
use crate::{
    dsp::{Globals, Op},
    vm::StackNode,
};
use std::collections::{BTreeMap, BTreeSet};

impl Patch {
    /// IDs arrive in designer order, whereas the stack executes graph order.
    pub fn with_type_ids(mut self, ids: &[Option<String>]) -> Result<Self, String> {
        let source = self.source.as_ref().ok_or("Missing source graph")?;
        if source.nodes.len() != ids.len() {
            return Err("Expected one type ID per graph node".into());
        }
        self.type_ids = source.nodes.iter().map(|n| ids[n.index].clone()).collect();
        Ok(self)
    }

    /// Associate a graph with the unbound definition seen by the editor.
    pub fn set_scope_definition(
        &mut self,
        index: usize,
        definition: crate::dsp::Program,
    ) -> Result<(), String> {
        let pos = self
            .source
            .as_ref()
            .and_then(|s| s.nodes.iter().position(|n| n.index == index && n.global))
            .ok_or("Missing global node")?;
        self.identities[pos] = definition.into_node_identity();
        Ok(())
    }

    pub(crate) fn unify_definitions(
        pool: &mut BTreeMap<Option<usize>, Self>,
    ) -> Result<(), String> {
        let mut keys = Vec::new();
        let mut explicit = BTreeMap::new();
        let mut families = Families {
            group: Vec::new(),
            members: Vec::new(),
            keep_outputs: Vec::new(),
        };
        let mut globals = Vec::new();
        for patch in pool.values() {
            let source = patch
                .source
                .as_ref()
                .ok_or("Missing graph for song export")?;
            for (i, program) in patch.identities.iter().enumerate() {
                let key = (patch.type_ids.get(i).and_then(Option::as_ref), program);
                if let Some(id) = key.0
                    && let Some(previous) = explicit.insert(id, program)
                    && previous != program
                {
                    return Err(format!("Conflicting definitions for node type {id}"));
                }
                let group = keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                    keys.push(key);
                    families.members.push(Vec::new());
                    keys.len() - 1
                });
                families.members[group].push(families.group.len());
                families.group.push(group);
                families.keep_outputs.push(source.keep_outputs);
                globals.push(Globals {
                    rate: source.rate as f32,
                    bpm: source.bpm,
                });
            }
        }
        if families.members.iter().all(|m| m.len() == 1)
            && keys
                .iter()
                .enumerate()
                .all(|(i, k)| keys[..i].iter().all(|other| other.1 != k.1))
        {
            return Ok(());
        }
        let random = pool.values().any(|p| p.uses_random);
        let mut nodes = Vec::new();
        for patch in pool.values_mut() {
            let source = patch.source.as_mut().unwrap();
            let base = nodes.len();
            fold::fixed_wires(&mut source.nodes, globals[base]);
            for mut n in source.nodes.drain(..) {
                n.index += base;
                for (id, _) in n.inputs.values_mut().flatten() {
                    *id += base;
                }
                nodes.push(n);
            }
        }
        let mut groups: Vec<Vec<_>> = families.members.iter().map(|_| Vec::new()).collect();
        for (node, &family) in nodes.iter_mut().zip(&families.group) {
            groups[family].push(node);
        }
        for (mut group, members) in groups.into_iter().zip(&families.members) {
            bind_scope(&mut group)?;
            fold::specialize_group(&mut group, members.iter().map(|&i| globals[i]))?;
        }
        for node in &mut nodes {
            functions::expand(&mut node.program)?;
            if !random {
                for op in &mut node.program.ops {
                    if matches!(op, Op::Random) {
                        *op = Op::Literal(0.);
                    }
                }
            }
        }
        // Eliminate dead accumulators before unifying output liveness, so a
        // subsequent storage remap cannot prune just one row of a definition.
        trim_accumulators(&mut nodes, &families);
        fold::prune_together(&mut nodes, &families);
        let mut nodes = nodes.into_iter();
        let mut base = 0;
        for patch in pool.values_mut() {
            let source = patch.source.take().unwrap();
            let len = patch.identities.len();
            let mut local: Vec<_> = nodes.by_ref().take(len).collect();
            for node in &mut local {
                node.index -= base;
                for (id, _) in node.inputs.values_mut().flatten() {
                    *id -= base;
                }
            }
            let mut rebuilt = Self::empty(source.rate)?;
            rebuilt.identities = std::mem::take(&mut patch.identities);
            rebuilt.type_ids = std::mem::take(&mut patch.type_ids);
            rebuilt.shared_nodes = families.group[base..base + len]
                .iter()
                .map(|&g| families.members[g].len() > 1)
                .collect();
            rebuilt.budget = patch.budget.clone();
            rebuilt.frozen = Frozen::capture(&local, source.rate, source.bpm, source.keep_outputs);
            compiler::graph(&mut rebuilt, local, globals[base])?;
            rebuilt.code.push(op::END);
            *patch = rebuilt;
            base += len;
        }
        Ok(())
    }
}

fn trim_accumulators(nodes: &mut [StackNode], families: &Families) {
    let mut written = BTreeSet::new();
    if !nodes
        .iter()
        .any(|n| n.program.bindings.iter().any(|b| b.is_accum()))
    {
        return;
    }
    for node in &*nodes {
        for op in &node.program.ops {
            if let Op::Write(slot, _) = op
                && let b = &node.program.bindings[slot.0]
                && b.is_accum()
            {
                written.insert(b.project_offset().unwrap());
            }
        }
    }
    let mut observed = BTreeSet::new();
    loop {
        let before = observed.len();
        fold::project_reads(
            nodes,
            families.keep_outputs.iter().any(|&x| x),
            &mut observed,
        );
        if before == observed.len() {
            break;
        }
    }
    for node in nodes {
        let ir = &mut node.program;
        for b in &mut ir.bindings {
            if b.is_accum()
                && let Some(offset) = b.project_offset()
                && !(written.contains(&offset) && observed.contains(&offset))
            {
                b.name = fold::DISCARD.to_owned();
            }
        }
        for op in &mut ir.ops {
            if let Op::Read(slot) = op
                && ir.bindings[slot.0].name == fold::DISCARD
            {
                *op = Op::Literal(0.);
            }
        }
    }
}

// A global adapter may replace the frame inputs with initialized locals
// and append a reset for the one-shot trigger. Use that same body on voices,
// binding their live frame values through the caller before each invocation.
fn bind_scope(group: &mut [&mut StackNode]) -> Result<(), String> {
    use crate::dsp::Kind;
    let Some(global) = group.iter().find(|n| n.global) else {
        return Ok(());
    };
    if group.iter().all(|n| n.program.ops == global.program.ops) {
        return Ok(());
    }
    let template = global.program.clone();
    for node in group.iter_mut().filter(|n| !n.global) {
        let ir = &mut node.program;
        if ir.bindings.len() != template.bindings.len() || !template.ops.starts_with(&ir.ops) {
            return Err("Incompatible frame bindings for shared DSP".into());
        }
        for (binding, target) in ir.bindings.iter_mut().zip(&template.bindings) {
            if binding.kind == target.kind {
                continue;
            }
            if target.kind != Kind::Local {
                return Err("Expected local frame binding".into());
            }
            binding.name = match binding.kind {
                Kind::Note => "@frame:note",
                Kind::Gate => "@frame:gate",
                Kind::Trigger => "@frame:trigger",
                _ => return Err("Unsupported frame binding".into()),
            }
            .into();
            binding.kind = Kind::Local;
        }
        ir.ops.clone_from(&template.ops);
        ir.types.clone_from(&template.types);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export::{OpcodeOrder, Precision, Strategy},
        stack::nodes,
        vm::Graph,
    };
    fn compile(mut pool: BTreeMap<Option<usize>, Patch>) -> nodes::Program {
        Patch::unify_definitions(&mut pool).unwrap();
        Patch::specialize_project(&mut pool).unwrap();
        let patches: Vec<_> = pool.values().collect();
        nodes::build(
            &patches,
            Strategy::Specialized,
            Precision::Float32,
            false,
            OpcodeOrder::Original,
        )
        .unwrap()
    }

    // SPEC.md §52.1 – Definition och räckvidd, §52.3 – Kod och bindningar
    #[test]
    fn fx_addresses_are_instance_operands_including_wide_offsets() {
        for (offset, width) in [(4, "byte"), (300, "word")] {
            let mut graph = Graph::default();
            for addr in [2, offset] {
                let id = graph.add("audioin a,b; audioout l,r; l=a; r=b;").unwrap();
                graph.set_fx_input(id, addr, false).unwrap();
            }
            let patch = Patch::compile_song_graph(graph, 48000, &[], false)
                .unwrap()
                .with_type_ids(&[Some("fx".into()), Some("fx".into())])
                .unwrap();
            let song = compile(BTreeMap::from([(Some(0), patch)]));
            assert_eq!(song.defines.matches("%define OP_NODE_").count(), 1);
            assert_eq!(
                song.asm
                    .matches(&format!("movzx ecx, {width} [esi+"))
                    .count(),
                2
            );
            assert_eq!(song.asm.matches("fld dword [lane_inputs+ecx*4]").count(), 2);
        }
    }

    // SPEC.md §52.2 – Gemensam specialisering
    #[test]
    fn different_graph_tempos_use_the_same_code() {
        let patch = |bpm| {
            let mut graph = Graph::default().with_bpm(bpm);
            graph.add("audioout l,r; l=BPM; r=l;").unwrap();
            Patch::compile_song_graph(graph, 48000, &[], false).unwrap()
        };
        let song = compile(BTreeMap::from([
            (Some(0), patch(120)),
            (Some(1), patch(140)),
        ]));
        assert_eq!(song.defines.matches("%define OP_NODE_").count(), 1);
        assert_ne!(song.ids[0], song.ids[1]);
    }
}
