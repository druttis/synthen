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

    /// Self-delimiting voice layout, independent of the instruction stream.
    /// First ULEB128 scalar, array and activity counts, then each array length.
    /// Two byte-aligned bitmaps (int, initialized) cover scalars then arrays,
    /// least significant bit first. For each initialized entry append its raw
    /// little-endian dword, repeated at runtime for an array. Finally append
    /// one byte per selected active slot. Negative float zero is not omitted.
    pub fn metadata(&self) -> Vec<u8> {
        let mut data = Vec::new();
        for count in [self.slots(), self.arrays.len(), self.active_slots.len()] {
            uleb(&mut data, count);
        }
        for &(len, _) in &self.arrays {
            uleb(&mut data, len);
        }
        let types = data.len();
        let bytes = (self.slots() + self.arrays.len()).div_ceil(8);
        let initialized = types + bytes;
        data.resize(initialized + bytes, 0);
        let values = self
            .initial
            .iter()
            .chain(self.arrays.iter().map(|(_, v)| v));
        for (i, &value) in values.enumerate() {
            let bit = 1 << (i % 8);
            let bits = match value {
                Number::Int(x) => {
                    data[types + i / 8] |= bit;
                    x as u32
                }
                Number::Float(x) => x.to_bits(),
            };
            if bits != 0 {
                data[initialized + i / 8] |= bit;
                data.extend(bits.to_le_bytes());
            }
        }
        data.extend(&self.active_slots);
        data
    }
}

fn uleb(data: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        data.push((n as u8) | 0x80);
        n >>= 7;
    }
    data.push(n as u8);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        random::Random,
        vm::{Frame, Graph},
    };

    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn metadata_preserves_types_negative_zero_array_fills_and_active_indices() {
        let mut patch = Patch::empty(48000).unwrap();
        assert_eq!(patch.metadata(), [0, 0, 0]);
        patch.initial = vec![Number::Float(0.); 7];
        patch.initial[1] = Number::Float(-0.);
        patch.initial[4] = Number::Int(0);
        patch.arrays = vec![(128, Number::Int(-2)), (16384, Number::Float(1.))];
        patch.active_slots = vec![0, 6];
        let mut expected = vec![
            7,
            2,
            2,
            0x80,
            1,
            0x80,
            0x80,
            1,
            0b1001_0000,
            0,
            0b1000_0010,
            1,
        ];
        expected.extend((-0.0f32).to_le_bytes());
        expected.extend((-2i32).to_le_bytes());
        expected.extend(1.0f32.to_le_bytes());
        expected.extend([0, 6]);
        assert_eq!(patch.metadata(), expected);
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
