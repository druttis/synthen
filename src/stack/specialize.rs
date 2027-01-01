//! Song-wide project storage.
use super::{Patch, compiler, fold, op};
use crate::dsp::{Globals, Op};
use crate::vm::StackNode;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub(super) struct Frozen {
    pub(super) nodes: Vec<StackNode>,
    pub(super) rate: u32,
    pub(super) bpm: f32,
    pub(super) keep_outputs: bool,
}

impl Frozen {
    pub(super) fn new(nodes: &[StackNode], globals: Globals, keep_outputs: bool) -> Self {
        Self {
            nodes: nodes.to_vec(),
            rate: globals.rate as u32,
            bpm: globals.bpm,
            keep_outputs,
        }
    }

    pub fn capture(
        nodes: &[StackNode],
        rate: u32,
        bpm: f32,
        keep_outputs: bool,
    ) -> Option<Box<Self>> {
        nodes
            .iter()
            .any(|node| {
                node.program
                    .bindings
                    .iter()
                    .any(|b| b.project_offset().is_some())
            })
            .then(|| {
                Box::new(Self {
                    nodes: nodes.to_vec(),
                    rate,
                    bpm,
                    keep_outputs,
                })
            })
    }
}

impl Patch {
    /// Keep the original public IDs even after the linker packs project memory.
    pub fn signal_ports(&self) -> Vec<(u16, bool)> {
        self.identities
            .iter()
            .flat_map(|p| &p.bindings)
            .filter_map(|b| {
                let (slot, suffix) = b.name.strip_prefix("@signal:")?.split_once(':')?;
                let (_, dir) = suffix.split_once(':')?;
                Some((slot.parse().ok()?, dir == "out"))
            })
            .collect()
    }

    /// Value audio, local state and activity cannot escape the control patch.
    pub fn needs_value_track(&self) -> bool {
        let mut code = self.bytes();
        while let Some((&opcode, rest)) = code.split_first() {
            if matches!(
                opcode,
                op::RANDOM | op::PROJECT_STORE | op::PROJECT_SET_INDEX
            ) {
                return true;
            }
            code = &rest[op::describe(opcode).1..];
        }
        false
    }

    pub(crate) fn bind_song_constants(&mut self, values: [i32; 5]) -> Result<(), String> {
        let source = self
            .source
            .as_mut()
            .ok_or("Missing source for song constants")?;
        let mut changed = false;
        for node in &mut source.nodes {
            let ir = &mut node.program;
            for op in &mut ir.ops {
                if let Op::Read(slot) = *op
                    && let crate::dsp::Kind::Transport(id @ 0..=4) = ir.bindings[slot.0].kind
                {
                    *op = Op::Integer(values[id as usize]);
                    changed = true;
                }
            }
        }
        if !changed {
            return Ok(());
        }
        // The unifier skips unique definitions. Rebuild their standalone
        // bytecode too, while retaining the bound source for shared code.
        let globals = Globals {
            rate: source.rate as f32,
            bpm: source.bpm,
        };
        let mut nodes = source.nodes.clone();
        fold::freeze(&mut nodes, globals, source.keep_outputs, self.uses_random)?;
        let mut rebuilt = Self::empty(source.rate)?;
        rebuilt.frozen = Frozen::capture(&nodes, source.rate, source.bpm, source.keep_outputs);
        compiler::graph(&mut rebuilt, nodes, globals)?;
        rebuilt.code.push(op::END);
        rebuilt.type_ids = std::mem::take(&mut self.type_ids);
        rebuilt.identities = std::mem::take(&mut self.identities);
        rebuilt.budget = self.budget.clone();
        rebuilt.source = self.source.take();
        *self = rebuilt;
        Ok(())
    }

    /// Trace across all scheduled patches after function expansion. An update
    /// such as sum += x cannot make sum observable on its own.
    pub(crate) fn specialize_project(
        pool: &mut BTreeMap<Option<usize>, Self>,
    ) -> Result<(), String> {
        let mut written = BTreeSet::new();
        let mut layout = BTreeMap::new();
        let mut has_accum = false;
        for slot in pool.values().flat_map(|p| &p.project_slots) {
            has_accum |= slot.accum;
            layout.insert((!slot.accum, slot.offset), slot.len);
        }
        if layout.is_empty() {
            return Ok(());
        }
        let mut observed = BTreeSet::new();
        if has_accum {
            for frozen in pool.values_mut().filter_map(|p| p.frozen.as_mut()) {
                for node in &mut frozen.nodes {
                    let ir = &mut node.program;
                    if !ir.functions.is_empty() {
                        super::functions::expand(ir)?;
                    }
                    for op in &ir.ops {
                        if let Op::Write(slot, _) = op
                            && let b = &ir.bindings[slot.0]
                            && b.is_accum()
                        {
                            written.insert(b.project_offset().unwrap());
                        }
                    }
                }
            }
            loop {
                let before = observed.len();
                for frozen in pool.values().filter_map(|p| p.frozen.as_ref()) {
                    fold::project_reads(&frozen.nodes, frozen.keep_outputs, &mut observed, None);
                }
                if before == observed.len() {
                    break;
                }
            }
            observed.retain(|offset| written.contains(offset));
        }
        // Pack accumulators first for the player's contiguous sample clear.
        // Also close gaps left by entirely unused source declarations.
        let mut next = 0;
        layout.retain(|&(persistent, offset), len| {
            if !persistent && !observed.contains(&offset) {
                return false;
            }
            let size = *len;
            *len = next;
            next += size;
            true
        });
        for patch in pool.values_mut() {
            if patch.project_slots.is_empty() {
                continue;
            }
            let frozen = patch.frozen.as_mut().ok_or("Missing project graph")?;
            let mut prune = false;
            for node in &mut frozen.nodes {
                let ir = &mut node.program;
                for binding in &mut ir.bindings {
                    let Some(offset) = binding.project_offset() else {
                        continue;
                    };
                    let accum = binding.is_accum();
                    if let Some(new) = layout.get(&(!accum, offset)) {
                        let prefix = if accum { "@accum" } else { "@project" };
                        binding.name = format!("{prefix}:{new}");
                    } else {
                        binding.name = fold::DISCARD.to_owned();
                        prune = true;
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
            if !prune {
                for slot in &mut patch.project_slots {
                    slot.offset = layout[&(!slot.accum, slot.offset)];
                }
                continue;
            }
            fold::prune_project(&mut frozen.nodes, frozen.keep_outputs);
            let mut rebuilt = Self::empty(frozen.rate)?;
            let globals = Globals {
                rate: frozen.rate as f32,
                bpm: frozen.bpm,
            };
            rebuilt.type_ids = std::mem::take(&mut patch.type_ids);
            rebuilt.shared_nodes = std::mem::take(&mut patch.shared_nodes);
            compiler::graph(&mut rebuilt, frozen.nodes.clone(), globals)?;
            // compile_graph keeps adjustable controls. Their defaults may
            // have changed since capture, and pruning can renumber slots.
            for input in &rebuilt.inputs {
                if let Some(old) = patch
                    .inputs
                    .iter()
                    .find(|old| old.node == input.node && old.name == input.name)
                {
                    rebuilt.initial[input.slot as usize] = patch.initial[old.slot as usize];
                }
            }
            rebuilt.code.push(op::END);
            rebuilt.identities = std::mem::take(&mut patch.identities);
            rebuilt.budget = patch.budget.clone();
            rebuilt.frozen = patch.frozen.take();
            *patch = rebuilt;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Graph;

    fn song_patch(code: &str, src: &str) -> Patch {
        let mut graph = Graph::default();
        graph.add_project(code, src).unwrap();
        Patch::compile_song_graph(graph, 48000, &[], true).unwrap()
    }

    // SPEC.md §113 – Specialisering av transport och styrspår
    #[test]
    fn song_constants_fold_before_shared_definition_selection() {
        let make = || {
            let mut patch = song_patch(
                "",
                "audioout l,r; if RPB==4 { l=SONGLEN+PATLEN+LINELEN+SAMPLELEN; } else { l=$time; } r=$line;",
            );
            patch.bind_song_constants([4, 2, 8, 16, 96000]).unwrap();
            patch
        };
        let mut pool = BTreeMap::from([(Some(0), make()), (Some(1), make())]);
        let check = |patch: &Patch| {
            assert_eq!(patch.transport_mask(), 1 << 9);
            assert_eq!(patch.voice().process(&mut Default::default()), [96026., 0.]);
        };
        check(&pool[&Some(0)]);
        Patch::unify_definitions(&mut pool).unwrap();
        for patch in pool.values() {
            check(patch);
        }
    }

    // SPEC.md §113 – Specialisering av transport och styrspår
    #[test]
    fn value_tracks_keep_only_observed_signals_and_shared_effects() {
        let mut value = Graph::default();
        let source = value.add("out x; x=$value;").unwrap();
        for slot in [2, 7] {
            let sink = value.add_signal_project("", slot, true, "Send").unwrap();
            value.connect(source, "x", sink, "port").unwrap();
        }
        let mut note = Graph::default();
        let input = note.add_signal_project("", 7, false, "Read").unwrap();
        let audio = note.add("in x; audioout l,r; l=x; r=x;").unwrap();
        note.connect(input, "port", audio, "x").unwrap();
        let compile = |graph| Patch::compile_song_graph(graph, 48000, &[], true).unwrap();
        let mut dead = Graph::default();
        dead.add_signal_project("", 9, true, "Unused").unwrap();
        let mut pool = BTreeMap::from([
            (Some(0), compile(value)),
            (Some(1), compile(note)),
            (Some(2), compile(dead)),
            (Some(3), song_patch("", "audioout l,r; l=random(); r=l;")),
        ]);
        Patch::unify_definitions(&mut pool).unwrap();
        Patch::specialize_project(&mut pool).unwrap();
        let value = &pool[&Some(0)];
        assert_eq!(value.signal_ports(), [(2, true), (7, true)]);
        assert!(value.needs_value_track());
        assert_eq!(value.project_slots.len(), 1);
        assert!(!pool[&Some(2)].needs_value_track());
        assert!(pool[&Some(3)].needs_value_track());
    }

    // SPEC.md §34.3 – Eliminering vid export, §34.4 – Verifiering
    #[test]
    fn discarded_sum_preserves_draws_without_project_storage() {
        let code = "accum float unused;";
        let patch = song_patch(code, "audioout l,r; unused+=random(); l=random(); r=l;");
        let mut expected = patch.voice_with_seed(1);
        let reference: Vec<_> = (0..4)
            .map(|_| expected.process(&mut Default::default()))
            .collect();
        let mut pool = BTreeMap::from([(Some(0), patch)]);
        Patch::specialize_project(&mut pool).unwrap();
        let optimized = &pool[&Some(0)];
        assert!(optimized.project_slots.is_empty());
        assert_eq!(optimized.slots(), 0);
        let mut actual = optimized.voice_with_seed(1);
        for stereo in reference {
            assert_eq!(
                actual.process(&mut Default::default()).map(f32::to_bits),
                stereo.map(f32::to_bits)
            );
        }
    }

    // SPEC.md §34.3 – Eliminering vid export
    #[test]
    fn unobserved_cycle_is_removed_and_unwritten_read_becomes_positive_zero() {
        let code = "accum float x; accum float y; accum float silence;";
        let mut pool = BTreeMap::from([
            (Some(0), song_patch(code, "x+=sin(y);")),
            (
                Some(1),
                song_patch(code, "audioout l,r; y+=x; l=silence; r=l;"),
            ),
        ]);
        Patch::specialize_project(&mut pool).unwrap();
        assert!(pool.values().all(|p| p.project_slots.is_empty()));
        assert_eq!(pool[&Some(0)].code, [op::END]);
        assert_eq!(
            pool[&Some(1)]
                .voice()
                .process(&mut Default::default())
                .map(f32::to_bits),
            [0, 0]
        );
    }

    // SPEC.md §34.3 – Eliminering vid export, §34.4 – Verifiering
    #[test]
    fn cross_patch_dependency_survives_removal_of_unused_words() {
        let code = "global float gain=0.5; accum float dead; accum float a; accum float b; fn send(x){ b+=x; return b; }";
        let mut pool = BTreeMap::from([
            (Some(0), song_patch(code, "a+=gain;")),
            (Some(1), song_patch(code, "dead+=send(a);")),
            (Some(2), song_patch(code, "audioout l,r; l=b; r=l;")),
        ]);
        Patch::specialize_project(&mut pool).unwrap();
        let mut state = crate::random::PlayerState::new(1);
        for p in pool.values() {
            assert!(p.project_slots.iter().all(|s| if s.accum {
                s.offset < 2
            } else {
                s.offset == 2
            }));
        }
        let mut result = [0.; 2];
        for p in pool.values() {
            result = p
                .voice()
                .process_with_random(&mut Default::default(), &mut state);
        }
        assert_eq!(result, [0.5; 2]);
    }

    // SPEC.md §34.3 – Eliminering vid export, §7 – Konstantvikning och eliminering av död kod vid export
    #[test]
    fn pruning_preserves_controls_set_after_graph_compilation() {
        let mut graph = Graph::default();
        graph
            .add_project(
                "accum float dead;",
                "param gain = 0.25; audioout l,r; dead+=1; l=gain; r=l;",
            )
            .unwrap();
        let mut patch = Patch::compile_graph(graph, 48000).unwrap();
        patch.set_default(0, "gain", 0.75).unwrap();
        let mut pool = BTreeMap::from([(Some(0), patch)]);
        Patch::specialize_project(&mut pool).unwrap();
        let p = &pool[&Some(0)];
        assert!(p.project_slots.is_empty());
        assert_eq!(p.voice().process(&mut Default::default()), [0.75; 2]);
    }

    // SPEC.md §49.1 – Konstantarrayer i Project DSP
    #[test]
    fn tables_survive_project_compaction_and_bounds_checks() {
        let project = "accum float unused; global int i = -1; const uint16 t[] = {32768,65535};";
        let mut pool = BTreeMap::from([
            (Some(0), song_patch(project, "unused+=1; i+=1;")),
            (
                Some(1),
                song_patch(project, "audioout l,r; l=float(t[i]); r=float(t[i-1]);"),
            ),
        ]);
        Patch::specialize_project(&mut pool).unwrap();
        let mut state = crate::random::PlayerState::new(1);
        let mut update = pool[&Some(0)].voice();
        let mut reader = pool[&Some(1)].voice();
        for expected in [[32768., 0.], [65535., 32768.], [0., 65535.]] {
            update.process_with_random(&mut Default::default(), &mut state);
            assert_eq!(
                reader.process_with_random(&mut Default::default(), &mut state),
                expected
            );
        }
    }
}
