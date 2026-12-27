use super::{Number, Patch, op};
use std::collections::BTreeMap;

impl Patch {
    /// Distinct instructions in numerical order, including END. A linear
    /// walk visits both arms of dynamic branches and each loop body once.
    pub fn opcodes(&self) -> Vec<(u8, &'static str)> {
        let mut used = BTreeMap::new();
        let mut code = self.bytes();
        while let Some((&opcode, rest)) = code.split_first() {
            let (name, operands) = op::describe(opcode);
            used.insert(opcode, name);
            code = &rest[operands..];
        }
        used.into_iter().collect()
    }

    pub(crate) fn layout(&self, used: &[bool]) -> Layout {
        let mut layout = Layout::default();
        for (&value, &keep) in self.initial.iter().zip(used) {
            if keep {
                layout.reserve(1, value);
            }
        }
        // Keep shared buffers at the end of the last voice. Descriptors
        // remain indexed by the original bytecode array IDs.
        let (shared, local) = self.arrays.split_at(self.global_arrays);
        for &(len, value) in local.iter().chain(shared) {
            layout
                .arrays
                .push((layout.words, len, matches!(value, Number::Int(_))));
            layout.reserve(len, value);
        }
        layout.arrays.rotate_right(shared.len());
        layout.stride = layout.arrays[..shared.len()]
            .first()
            .map_or(layout.words, |a| a.0);
        layout
    }
}

#[derive(Default)]
pub(crate) struct Layout {
    pub signal_inputs: Vec<(String, usize)>,
    pub signal_outputs: Vec<(String, usize)>,
    pub stride: usize,
    pub words: usize,
    pub arrays: Vec<(usize, usize, bool)>,
    pub fills: Vec<(usize, usize, u32)>,
}

impl Layout {
    fn reserve(&mut self, len: usize, value: Number) {
        let bits = match value {
            Number::Int(x) => x as u32,
            Number::Float(x) => x.to_bits(),
        };
        if bits != 0 {
            self.fills.push((self.words, len, bits));
        }
        self.words += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export::{Precision, Strategy},
        random::PlayerState as Random,
        stack::nodes::{self, SignalSource},
        vm::{Frame, Graph},
    };

    // SPEC.md §13 – Tidig konstantvikning och färre röstplatser
    #[test]
    fn substituted_inputs_need_no_voice_storage() {
        let patch =
            Patch::compile(&["globalin x; globalin y; audioout l,r; l=x; r=y;"], 48000).unwrap();
        let bindings = BTreeMap::from([
            ((0, patch.signal_inputs()[0].1), SignalSource::Direct(1, 0)),
            (
                (0, patch.signal_inputs()[1].1),
                SignalSource::Constant((-0.0f32).to_bits()),
            ),
        ]);
        for precision in [Precision::Float32, Precision::Extended] {
            let normal = nodes::build(
                &[&patch],
                Strategy::Specialized,
                precision,
                crate::export::OpcodeOrder::Original,
            );
            assert_eq!(normal.layouts[0].words, 2);
            let compact = nodes::build_compact(
                &[&patch],
                Strategy::Specialized,
                precision,
                &bindings,
                false,
                crate::export::OpcodeOrder::Original,
            );
            let layout = &compact.layouts[0];
            assert_eq!((layout.words, layout.stride), (0, 0));
            assert!(layout.fills.is_empty());
        }
    }

    // SPEC.md §13 – Tidig konstantvikning och färre röstplatser
    #[test]
    fn compact_rebases_dynamic_copies_published_signals_and_initializers() {
        let patch = Patch::compile(
            &["globalin fixed; globalin dynamic; globalout bus;
               state x=0.25; float ring[3]=0.5;
               x+=dynamic; bus=x+fixed+ring[1];"],
            48000,
        )
        .unwrap();
        let bindings =
            BTreeMap::from([((0, patch.signal_inputs()[0].1), SignalSource::Constant(0))]);
        let compact = nodes::build_compact(
            &[&patch],
            Strategy::Specialized,
            Precision::Float32,
            &bindings,
            false,
            crate::export::OpcodeOrder::Original,
        );
        let layout = &compact.layouts[0];
        assert_eq!((layout.words, layout.stride), (6, 6));
        assert_eq!(layout.signal_inputs[1], ("dynamic".into(), 0));
        assert_eq!(layout.signal_outputs, [("bus".into(), 1)]);
        assert_eq!(
            layout.fills,
            [(2, 1, 0.25f32.to_bits()), (3, 3, 0.5f32.to_bits())]
        );
    }

    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn static_layout_preserves_negative_zero_array_fills() {
        let mut patch = Patch::empty(48000).unwrap();
        patch.initial = vec![Number::Float(0.); 7];
        patch.initial[1] = Number::Float(-0.);
        patch.initial[4] = Number::Int(0);
        patch.arrays = vec![(128, Number::Int(-2)), (16384, Number::Float(1.))];
        let layout = patch.layout(&[true; 7]);
        assert_eq!(layout.arrays, [(7, 128, true), (135, 16384, false)]);
        assert_eq!(
            layout.fills,
            [
                (1, 1, (-0.0f32).to_bits()),
                (7, 128, (-2i32) as u32),
                (135, 16384, 1.0f32.to_bits())
            ]
        );
    }

    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn operand_bytes_are_never_reported_as_instructions() {
        let patch = Patch::compile(
            &["audioout l,r; gtin g,t; vin v; float a[35];
               for i in 0..35 { a[i] = 0.2734375; l += a[i]; }
               if g { r=0.1; } else { r=v; }"],
            48000,
        )
        .unwrap();
        assert!(patch.bytes().contains(&op::RANDOM));
        let ops = patch.opcodes();
        assert!(!ops.iter().any(|&(_, name)| name == "RANDOM"));
        assert!(ops.contains(&(op::END, "END")));
        assert!(ops.contains(&(op::OUT, "OUT")));
        assert!(ops.contains(&(op::VELOCITY, "VELOCITY")));
        assert!(ops.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    // SPEC.md §7 – NASM-data för en låt, Konstantvikning och eliminering av död kod vid export
    #[test]
    fn muted_patch_advances_the_shared_stream_before_an_audible_patch() {
        let compile = |src: &str, keep| {
            let mut graph = Graph::default();
            graph.add(src).unwrap();
            Patch::compile_song_graph(graph, 48000, &[], keep).unwrap()
        };
        let muted = "audioout l,r; l=random()*0.0;";
        assert_eq!(compile(muted, false).random_streams(), 0);
        let first = compile(muted, true);
        let second = compile("audioout l,r; l=random();", true);
        let mut stream = Random::new(72);
        let mut reference = Random::new(72);
        let mut frame = Frame::default();
        first.voice().process_with_random(&mut frame, &mut stream);
        reference.sample();
        assert_eq!(
            second.voice().process_with_random(&mut frame, &mut stream)[0],
            reference.sample()
        );
    }
}
