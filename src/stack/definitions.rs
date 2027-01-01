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
        mut definition: crate::dsp::Program,
    ) -> Result<(), String> {
        let pos = self
            .source
            .as_ref()
            .and_then(|s| {
                s.nodes.iter().position(|n| {
                    n.index == index
                        && (n.global || n.program.bindings.iter().any(|b| b.name == "@fx:note"))
                })
            })
            .ok_or("Missing global node")?;
        crate::dsp::BasicScriptVisitor.run(&mut definition);
        self.identities[pos] = definition.into_node_identity();
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn unify_definitions(
        pool: &mut BTreeMap<Option<usize>, Self>,
    ) -> Result<(), String> {
        Self::unify_song_definitions(pool, &BTreeSet::new())
    }

    pub(crate) fn unify_song_definitions(
        pool: &mut BTreeMap<Option<usize>, Self>,
        value_only: &BTreeSet<Option<usize>>,
    ) -> Result<(), String> {
        let mut keys = Vec::new();
        let mut explicit = BTreeMap::new();
        let mut families = Families {
            group: Vec::new(),
            members: Vec::new(),
            keep_outputs: Vec::new(),
            keep_audio: Vec::new(),
            keep_activity: Vec::new(),
        };
        let mut globals = Vec::new();
        for (id, patch) in pool.iter() {
            let value = value_only.contains(id);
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
                // A control track never mixes its audio, but Last Voice can
                // carry that audio to an observable write on the next sample.
                families.keep_audio.push(!value || patch.reads.voice);
                families.keep_activity.push(!value);
                globals.push(Globals {
                    rate: source.rate as f32,
                    bpm: source.bpm,
                });
            }
        }
        // Reserve addresses after all declarations, even those later pruned.
        let originals: Vec<_> = pool
            .values()
            .flat_map(|p| &p.source.as_ref().unwrap().nodes)
            .collect();
        let mut offset = originals
            .iter()
            .flat_map(|n| &n.program.bindings)
            .filter_map(|b| Some(b.project_offset()? + b.length.unwrap_or(1)))
            .max()
            .unwrap_or(0);
        let declared: BTreeMap<_, _> = originals
            .iter()
            .flat_map(|node| &node.program.bindings)
            .filter_map(|b| Some((b.project_offset()?, b.table.as_ref()?.len())))
            .collect();
        let mut available = 1024usize.saturating_sub(declared.values().sum());
        let lookups: Vec<_> = families
            .members
            .iter()
            .map(|members| {
                let plan = fold::Lookup::plan(
                    members.iter().map(|&i| (originals[i], globals[i])),
                    offset,
                )?;
                available = available.checked_sub(plan.len())?;
                offset += plan.len();
                Some(plan)
            })
            .collect();
        if value_only.is_empty()
            && lookups.iter().all(Option::is_none)
            && !originals.iter().any(|node| {
                node.program
                    .bindings
                    .iter()
                    .any(|b| b.name.starts_with("@signal:"))
            })
            && families.members.iter().all(|m| m.len() == 1)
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
        for ((mut group, members), lookup) in groups.into_iter().zip(&families.members).zip(lookups)
        {
            if let Some(lookup) = lookup {
                lookup.apply(&mut group);
            }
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
        .any(|n| n.program.bindings.iter().any(fold::tracked))
    {
        return;
    }
    for node in &*nodes {
        for op in &node.program.ops {
            if let Op::Write(slot, _) = op
                && let b = &node.program.bindings[slot.0]
                && fold::tracked(b)
            {
                written.insert(b.project_offset().unwrap());
            }
        }
    }
    let mut observed = BTreeSet::new();
    loop {
        let before = observed.len();
        fold::project_reads(nodes, false, &mut observed, Some(families));
        if before == observed.len() {
            break;
        }
    }
    for node in nodes {
        let ir = &mut node.program;
        for b in &mut ir.bindings {
            if fold::tracked(b)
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
    let adapted =
        |n: &StackNode| n.global || n.program.bindings.iter().any(|b| b.name == "@fx:note");
    let Some(global) = group.iter().find(|n| adapted(n)) else {
        return Ok(());
    };
    // A note-only adapter changes bindings without appending instructions.
    // FX input addresses remain independent instance operands.
    if group.iter().all(|n| {
        n.program.ops == global.program.ops
            && !n
                .program
                .bindings
                .iter()
                .zip(&global.program.bindings)
                .any(|(b, target)| {
                    matches!(b.kind, Kind::Note | Kind::Gate | Kind::Trigger)
                        && target.kind == Kind::Local
                })
    }) {
        return Ok(());
    }
    let template = global.program.clone();
    for node in group.iter_mut().filter(|n| !adapted(n)) {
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

    // SPEC.md §78.2 – Gemensam u16-tabell vid låtexport
    #[test]
    fn loop_words_share_storage_without_aliasing_user_tables() {
        let mut graph = Graph::default().with_bpm(120);
        let source = "param u16 n default 40000; int x; audioout l,r;
            for i in 0..2 {
                x = min(65535, max(0, n + (int(SR) / int(BPM) + i) * 2));
                l += x; r += original[i];
            }";
        for _ in 0..3 {
            graph
                .add_project("const uint16 original[] = {7,8};", source)
                .unwrap();
        }
        let patch = Patch::compile_song_graph(graph, 48000, &[(1, "n", 50000.)], false).unwrap();
        let mut pool = BTreeMap::from([(Some(0), patch)]);
        Patch::unify_definitions(&mut pool).unwrap();
        Patch::specialize_project(&mut pool).unwrap();
        let patch = &pool[&Some(0)];
        let words: Vec<_> = patch
            .project_slots
            .iter()
            .filter_map(|s| s.table.as_deref())
            .collect();
        assert_eq!(words.len(), 2);
        assert!(words.contains(&&[7, 8][..]));
        assert!(words.contains(&&[40800, 40802, 50800, 50802][..]));
    }

    // SPEC.md §78.2 – Gemensam u16-tabell vid låtexport
    #[test]
    fn delay_table_handles_singletons_mixed_modes_and_duplicate_rows() {
        let patch = |mode: f32, time: f32, count: f32| {
            let mut graph = Graph::default().with_bpm(120);
            graph
                .add(include_str!("../designer/model/delay.dsp"))
                .unwrap();
            let out = graph.add("in a; in b; audioout x,y; x=a; y=b;").unwrap();
            graph.connect(0, "left", out, "a").unwrap();
            graph.connect(0, "right", out, "b").unwrap();
            Patch::compile_song_graph(
                graph,
                48000,
                &[(0, "mode", mode), (0, "time", time), (0, "count", count)],
                false,
            )
            .unwrap()
        };
        for (settings, expected) in [
            (vec![(0., 1000., 1.)], vec![48000]),
            (vec![(1., 8., 1.)], vec![12000]),
            (vec![(2., 58., 1.)], vec![]),
            (
                vec![(0., 1000., 1.), (1., 8., 1.), (2., 58., 1.), (0., 250., 1.)],
                vec![48000, 12000],
            ),
            (
                vec![(1., 8., 2.), (0., 250., 2.)],
                vec![1215, 1241, 1293, 1319],
            ),
        ] {
            let mut pool: BTreeMap<_, _> = settings
                .into_iter()
                .enumerate()
                .map(|(i, (m, t, c))| (Some(i), patch(m, t, c)))
                .collect();
            Patch::unify_definitions(&mut pool).unwrap();
            Patch::specialize_project(&mut pool).unwrap();
            for p in pool.values() {
                let tables: Vec<_> = p
                    .project_slots
                    .iter()
                    .filter_map(|s| s.table.as_deref())
                    .collect();
                assert_eq!(
                    tables.len(),
                    usize::from(!expected.is_empty()),
                    "{expected:?}"
                );
                if !expected.is_empty() {
                    assert_eq!(tables[0], expected);
                }
            }
        }
    }

    // SPEC.md §78.2 – Gemensam u16-tabell vid låtexport
    #[test]
    fn full_user_table_leaves_the_loop_calculation_intact() {
        let project = format!(
            "const uint16 samples[] = {{{}}};",
            vec!["123"; 1024].join(",")
        );
        let mut g = Graph::default();
        g.add_project(
            &project,
            "int v; audioout l,r; for i in 0..2 {
          v = max(0, min(65535,int(SR) / int(BPM) + i * 4)); l += v; r += samples[i]; }",
        )
        .unwrap();
        let patch = Patch::compile_song_graph(g, 48000, &[], false).unwrap();
        let mut pool = BTreeMap::from([(Some(0), patch)]);
        Patch::unify_definitions(&mut pool).unwrap();
        let patch = &pool[&Some(0)];
        assert_eq!(patch.project_slots.len(), 1);
        assert_eq!(patch.project_slots[0].table.as_ref().unwrap().len(), 1024);
    }

    // SPEC.md §78.1 – Tid och tonhöjd, §52.3 – Kod och bindningar
    #[test]
    fn global_and_voice_note_share_the_same_body_with_separate_frame_inputs() {
        let source = concat!(
            r#"label "Delay"; "#,
            include_str!("../designer/model/delay.dsp")
        );
        let mut g = Graph::default();
        let global = g.add_adapted_project("", source, "Delay", true).unwrap();
        g.set_global(global, true).unwrap();
        let voice = g.add(source).unwrap();
        let out = g.add("in a; in b; audioout l,r; l=a; r=b;").unwrap();
        g.connect(global, "left", out, "a").unwrap();
        g.connect(voice, "left", out, "b").unwrap();
        let mut patch = Patch::compile_song_graph(
            g,
            48000,
            &[(global, "mode", 2.), (voice, "mode", 2.)],
            false,
        )
        .unwrap();
        patch
            .set_scope_definition(global, crate::dsp::node_identity(source).unwrap())
            .unwrap();
        let song = compile(BTreeMap::from([(Some(0), patch)]));
        // The voice also has a routing op to supply its live note.
        // Count only invocations of the very same labelled DSP routine.
        assert_eq!(
            song.lines[0].matches("db OP_DELAY\n").count(),
            2,
            "{}",
            song.lines[0]
        );
        assert!(!song.defines.contains("OP_DELAY_2"));
    }
}
