//! Optional second graph pass for the compact Float32 candidate.
use super::{Patch, compiler, fold, op};
use crate::dsp::{Globals, Kind};
use crate::vm::StackNode;
use std::collections::BTreeMap;

#[derive(Debug)]
pub(super) struct Frozen {
    nodes: Vec<StackNode>,
    rate: u32,
    bpm: f32,
    keep_outputs: bool,
}

impl Frozen {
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
                    .any(|b| b.kind == Kind::GlobalIn)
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
    /// Only callers that proved identical input bits at every invocation
    /// of this patch may specialize it. A failed proof or resource limit
    /// leaves the original program available for normal signal loads.
    pub(crate) fn specialize_signals(&self, constants: &BTreeMap<String, u32>) -> Option<Self> {
        let frozen = self.frozen.as_ref()?;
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
                "modin fm = 1; globalout pulse; float ring[4096]; state n;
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
