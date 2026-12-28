//! Song-wide project storage and optional compact Float32 signal folding.
use super::{Patch, compiler, fold, op};
use crate::dsp::{Globals, Kind, Op};
use crate::vm::StackNode;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub(super) struct Frozen {
    nodes: Vec<StackNode>,
    rate: u32,
    bpm: f32,
    keep_outputs: bool,
    frozen_controls: bool,
}

impl Frozen {
    pub fn capture(
        nodes: &[StackNode],
        rate: u32,
        bpm: f32,
        keep_outputs: bool,
        frozen_controls: bool,
    ) -> Option<Box<Self>> {
        nodes
            .iter()
            .any(|node| {
                node.program.bindings.iter().any(|b| {
                    (frozen_controls && b.kind == Kind::GlobalIn) || b.project_offset().is_some()
                })
            })
            .then(|| {
                Box::new(Self {
                    nodes: nodes.to_vec(),
                    rate,
                    bpm,
                    keep_outputs,
                    frozen_controls,
                })
            })
    }
}

impl Patch {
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
                    fold::project_reads(&frozen.nodes, frozen.keep_outputs, &mut observed);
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

    /// Only callers that proved identical input bits at every invocation
    /// of this patch may specialize it. A failed proof or resource limit
    /// leaves the original program available for normal signal loads.
    pub(crate) fn specialize_signals(&self, constants: &BTreeMap<String, u32>) -> Option<Self> {
        let frozen = self.frozen.as_ref()?;
        if !frozen.frozen_controls {
            return None;
        }
        let globals = Globals {
            rate: frozen.rate as f32,
            bpm: frozen.bpm,
        };
        let mut nodes = frozen.nodes.clone();
        fold::fold_signals(&mut nodes, globals, frozen.keep_outputs, constants)?;
        let mut patch = Self::empty(frozen.rate).ok()?;
        patch.budget = self.budget.clone();
        patch.identities = self.identities.clone();
        compiler::graph(&mut patch, nodes, globals).ok()?;
        patch.code.push(op::END);
        Some(patch)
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

    fn input(x: f32) -> BTreeMap<String, u32> {
        BTreeMap::from([("motion".to_owned(), x.to_bits())])
    }

    // SPEC.md §13 – Tidig konstantvikning och färre röstplatser
    #[test]
    fn fixed_depth_applies_once_and_dead_branch_loses_storage_and_draws() {
        let mut graph = Graph::default();
        graph
            .add("globalin motion; out value; value = motion;")
            .unwrap();
        graph
            .add(
                "modin fm = 1; globalout pulse; float ring[4096]; float n;
            if fm == 0.25 { pulse = fm; } else {
                n += random(); ring[0] = sin(fm); pulse = ring[0] + n;
            }",
            )
            .unwrap();
        graph.connect(0, "value", 1, "fm").unwrap();
        let patch = Patch::compile_song_graph(graph, 48000, &[(1, "fm", 0.5)], true).unwrap();
        let folded = patch.specialize_signals(&input(0.5)).unwrap();
        assert_eq!(folded.identities, patch.identities);
        assert_eq!(folded.signal_outputs()[0].0, "pulse");
        assert_eq!(
            folded.signal_constants()[&folded.signal_outputs()[0].1],
            0.25f32.to_bits()
        );
        assert!(folded.signal_inputs().is_empty());
        assert!(folded.arrays.is_empty());
        assert!(!folded.uses_random);
        assert!(folded.slots() < patch.slots());
        assert!(patch.uses_random);
        assert_eq!(patch.arrays.len(), 1);
    }

    // SPEC.md §13 – Tidig konstantvikning och färre röstplatser
    #[test]
    fn signed_zero_and_publisher_order_survive_pruning() {
        let patch = Patch::compile(
            &["globalin motion; globalout a; globalout b;
            if motion { a = random(); } b = motion;"],
            48000,
        )
        .unwrap();
        let folded = patch.specialize_signals(&input(-0.)).unwrap();
        assert_eq!(
            folded
                .signal_outputs()
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert_eq!(
            folded.signal_constants()[&folded.signal_outputs()[1].1],
            (-0f32).to_bits()
        );
        assert!(!folded.uses_random);
    }

    // SPEC.md §13 – Tidig konstantvikning och färre röstplatser
    #[test]
    fn host_sine_is_not_a_proof_of_native_output() {
        let patch = Patch::compile(
            &["globalin motion; globalout wave; wave=sin(motion);"],
            48000,
        )
        .unwrap();
        assert!(patch.specialize_signals(&input(1.)).is_none());
    }
}
