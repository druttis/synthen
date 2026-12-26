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

    // Specialize only after the Rust player has finished voice analysis.
    // LOAD_INT has the same width as LOAD, preserving branch and node offsets.
    pub(crate) fn native(&self, ops: &mut BTreeMap<u8, &'static str>) -> Native {
        let mut code = self.code.clone();
        let mut pc = 0;
        while pc < code.len() {
            let (name, width) = op::describe(code[pc]);
            if code[pc] == op::LOAD && matches!(self.initial[code[pc + 1] as usize], Number::Int(_))
            {
                code[pc] = LOAD_INT;
                ops.insert(LOAD_INT, "LOAD_INT");
            } else {
                ops.insert(code[pc], name);
            }
            pc += width + 1;
        }
        if !self.active_slots.is_empty() {
            ops.insert(ACTIVE, "ACTIVE");
            code.pop(); // END
            code.extend([ACTIVE, (self.active_slots.len() - 1) as u8]);
            code.extend(&self.active_slots);
            code.push(op::END);
        }
        Native {
            code,
            bodies: self.bodies.clone(),
        }
    }

    pub(crate) fn layout(&self) -> Layout {
        let mut layout = Layout::default();
        for &value in &self.initial {
            layout.reserve(1, value);
        }
        for &(len, value) in &self.arrays {
            layout
                .arrays
                .push((layout.words, len, matches!(value, Number::Int(_))));
            layout.reserve(len, value);
        }
        layout
    }
}

pub(super) const LOAD_INT: u8 = 45;
const ACTIVE: u8 = 46;

pub(crate) struct Native {
    pub code: Vec<u8>,
    pub(super) bodies: Vec<std::ops::Range<usize>>,
}

#[derive(Default)]
pub(crate) struct Layout {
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
        random::Random,
        vm::{Frame, Graph},
    };

    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn static_layout_preserves_negative_zero_array_fills_and_active_indices() {
        let mut patch = Patch::empty(48000).unwrap();
        patch.initial = vec![Number::Float(0.); 7];
        patch.initial[1] = Number::Float(-0.);
        patch.initial[4] = Number::Int(0);
        patch.arrays = vec![(128, Number::Int(-2)), (16384, Number::Float(1.))];
        patch.active_slots = vec![0, 6];
        patch.code = vec![op::LOAD, 4, op::DROP, op::END];
        let layout = patch.layout();
        assert_eq!(layout.arrays, [(7, 128, true), (135, 16384, false)]);
        assert_eq!(
            layout.fills,
            [
                (1, 1, (-0.0f32).to_bits()),
                (7, 128, (-2i32) as u32),
                (135, 16384, 1.0f32.to_bits())
            ]
        );
        assert_eq!(
            patch.native(&mut BTreeMap::new()).code,
            [LOAD_INT, 4, op::DROP, ACTIVE, 1, 0, 6, op::END]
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
