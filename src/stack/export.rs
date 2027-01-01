use super::{Number, Patch, op};
use std::collections::BTreeMap;

impl Patch {
    pub(crate) fn transport_mask(&self) -> u16 {
        let mut mask = 0;
        let mut code = self.bytes();
        while let Some((&opcode, rest)) = code.split_first() {
            if opcode == op::TRANSPORT {
                mask |= 1 << rest[0];
            }
            code = &rest[op::describe(opcode).1..];
        }
        mask
    }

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

    // Check direct x87 displacements against the song's actual input bank.
    pub(crate) fn check_fx_inputs(&self, words: usize) -> Result<(), String> {
        let mut code = self.bytes();
        while let Some((&opcode, rest)) = code.split_first() {
            if opcode == op::FX_READ {
                let offset = usize::from(u16::from_le_bytes([rest[0], rest[1]]));
                // The first two words are the default stereo destination.
                if offset >= words {
                    return Err("FX input outside the shared song graph".into());
                }
            }
            code = &rest[op::describe(opcode).1..];
        }
        Ok(())
    }

    pub(crate) fn layout(&self, order: &[u8]) -> Layout {
        let mut layout = Layout::default();
        for &slot in order {
            layout.reserve(1, self.initial[slot as usize]);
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
        random::PlayerState as Random,
        vm::{Frame, Graph},
    };

    // SPEC.md §7 – NASM-data för en låt, §53.2 – Adressering och säkerhet
    #[test]
    fn static_layout_preserves_negative_zero_array_fills() {
        let mut patch = Patch::empty(48000).unwrap();
        patch.initial = vec![Number::Float(0.); 7];
        patch.initial[1] = Number::Float(-0.);
        patch.initial[4] = Number::Int(0);
        patch.arrays = vec![(128, Number::Int(-2)), (16384, Number::Float(1.))];
        let layout = patch.layout(&[0, 6, 2, 3, 4, 5, 1]);
        assert_eq!(layout.arrays, [(7, 128, true), (135, 16384, false)]);
        assert_eq!(
            layout.fills,
            [
                (6, 1, (-0.0f32).to_bits()),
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
