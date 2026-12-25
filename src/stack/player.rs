use super::*;

pub struct Voice<'a> {
    patch: &'a Patch,
    memory: Vec<f32>,
    random: Vec<crate::random::Random>,
}

impl Patch {
    pub fn voice(&self) -> Voice<'_> {
        self.voice_with_seed(crate::random::fresh_seed())
    }

    pub fn voice_with_seed(&self, seed: u64) -> Voice<'_> {
        Voice {
            random: self
                .random_nodes
                .iter()
                .map(|&node| crate::random::Random::new(seed, node))
                .collect(),
            patch: self,
            memory: self.initial.clone(),
        }
    }
}

impl Voice<'_> {
    pub fn set_input(&mut self, name: &str, value: f32) -> Result<(), &'static str> {
        self.set_node_input(0, name, value)
    }

    pub fn set_node_input(
        &mut self,
        node: usize,
        name: &str,
        value: f32,
    ) -> Result<(), &'static str> {
        self.memory[self.patch.input_slot(node, name)?] = value;
        Ok(())
    }

    pub fn output(&self, name: &str) -> Option<f32> {
        self.node_output(0, name)
    }

    pub fn node_output(&self, node: usize, name: &str) -> Option<f32> {
        let (_, _, slot) = self
            .patch
            .outputs
            .iter()
            .find(|(id, n, _)| *id == node && n == name)?;
        Some(self.memory[*slot as usize])
    }

    pub fn process(&mut self, frame: &mut crate::vm::Frame) -> [f32; 2] {
        use op::*;
        // Only the compiler constructs code, including its stack depth checks.
        let mut code = self.patch.code.as_slice();
        let mut stack = [0f32; 8];
        let mut depth = 0;
        let mut audio = [0.; 2];
        loop {
            let instruction = *code.split_off_first().unwrap();
            let value = match instruction {
                END => {
                    debug_assert_eq!(depth, 0);
                    frame.trigger = false;
                    return audio;
                }
                LEFT => frame.audio[0],
                RIGHT => frame.audio[1],
                NOTE => frame.note as f32,
                VELOCITY => frame.velocity,
                GATE => f32::from(frame.gate),
                TRIGGER => f32::from(frame.trigger),
                PUSH => f32::from(*code.split_off_first().unwrap()) / 128.,
                CONST => {
                    let (bytes, rest) = code.split_first_chunk().unwrap();
                    code = rest;
                    f32::from_le_bytes(*bytes)
                }
                RANDOM => self.random[*code.split_off_first().unwrap() as usize].sample(),
                DROP => {
                    depth -= 1;
                    continue;
                }
                LOAD => self.memory[*code.split_off_first().unwrap() as usize],
                JZ | JMP => {
                    let (bytes, rest) = code.split_first_chunk().unwrap();
                    let jump = instruction == JMP || {
                        depth -= 1;
                        stack[depth] == 0.
                    };
                    debug_assert_eq!(depth, 0);
                    code = if jump {
                        &rest[usize::from(u16::from_le_bytes(*bytes))..]
                    } else {
                        rest
                    };
                    continue;
                }
                STORE | OUT => {
                    let operand = *code.split_off_first().unwrap();
                    depth -= 1;
                    let x = stack[depth];
                    if instruction == STORE {
                        self.memory[operand as usize] = x;
                    } else {
                        if operand != 1 {
                            audio[0] += x;
                        }
                        if operand != 0 {
                            audio[1] += x;
                        }
                    }
                    continue;
                }
                ADD | SUB | MUL | DIV | MIN | MAX | LT | LE | GT | GE | EQ | NE | AND | OR => {
                    depth -= 2;
                    let a = stack[depth];
                    let b = stack[depth + 1];
                    match instruction {
                        ADD => a + b,
                        SUB => a - b,
                        MUL => a * b,
                        DIV => a / b,
                        MIN => a.min(b),
                        MAX => a.max(b),
                        LT => f32::from(a < b),
                        LE => f32::from(a <= b),
                        GT => f32::from(a > b),
                        GE => f32::from(a >= b),
                        EQ => f32::from(a == b),
                        NE => f32::from(a != b),
                        AND => f32::from(a != 0. && b != 0.),
                        OR => f32::from(a != 0. || b != 0.),
                        _ => unreachable!(),
                    }
                }
                _ => {
                    depth -= 1;
                    let x = stack[depth];
                    match instruction {
                        NEG => -x,
                        NOT => f32::from(x == 0.),
                        SIN => x.sin(),
                        ABS => x.abs(),
                        FLOOR => x.floor(),
                        FRACT => x - x.floor(),
                        EXP2 => x.exp2(),
                        _ => unreachable!("invalid compiler opcode"),
                    }
                }
            };
            stack[depth] = value;
            depth += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Frame;
    use op::*;

    // SPEC.md §7 – Villkor och SVF i stackspelaren
    #[test]
    fn relative_jumps_preserve_voice_outputs_only_in_the_selected_branch() {
        let mut code = vec![LOAD, 0, JZ, 3, 1];
        // 64 assignments and a three-byte jump over the else branch.
        for _ in 0..64 {
            code.extend([LOAD, 0, STORE, 1]);
        }
        code.extend([JMP, 3, 0, LEFT, OUT, 1, END]);
        let patch = Patch {
            random_nodes: vec![],
            code,
            initial: vec![0.5, 0.],
            depth: 1,
            inputs: vec![(0, "x".into(), 0)],
            outputs: vec![(0, "y".into(), 1)],
        };
        let mut frame = Frame {
            audio: [0.75, 0.],
            ..Frame::default()
        };
        let mut voice = patch.voice();
        assert!(voice.set_input("y", 1.).is_err());
        assert_eq!(voice.output("x"), None);
        assert_eq!(voice.process(&mut frame), [0.; 2]);
        assert_eq!(voice.output("y"), Some(0.5));
        voice.set_input("x", 0.).unwrap();
        assert_eq!(voice.process(&mut frame), [0., 0.75]);
        assert_eq!(voice.output("y"), Some(0.5));
        voice.set_input("x", -2.).unwrap();
        assert_eq!(voice.process(&mut frame), [0.; 2]);
        assert_eq!(voice.output("y"), Some(-2.));
        assert_eq!(patch.voice().output("y"), Some(0.));
    }

    // SPEC.md §7 – Villkor och SVF i stackspelaren
    #[test]
    fn comparison_and_logic_produce_normalized_values() {
        for [a, b] in [[-2., 0.], [0., 0.], [2., -3.], [1., 1.]] {
            for (op, expected) in [
                (LT, a < b),
                (LE, a <= b),
                (GT, a > b),
                (GE, a >= b),
                (EQ, a == b),
                (NE, a != b),
                (AND, a != 0. && b != 0.),
                (OR, a != 0. || b != 0.),
            ] {
                let patch = Patch {
                    random_nodes: vec![],
                    code: vec![LEFT, RIGHT, op, OUT, 0, LEFT, NOT, OUT, 1, END],
                    initial: vec![],
                    depth: 2,
                    inputs: vec![],
                    outputs: vec![],
                };
                let mut frame = Frame {
                    audio: [a, b],
                    ..Frame::default()
                };
                assert_eq!(
                    patch.voice().process(&mut frame),
                    [f32::from(expected), f32::from(a == 0.)]
                );
            }
        }
    }

    // SPEC.md §7 – Första stackspelaren
    #[test]
    fn exact_short_constants_and_mono_output() {
        for raw in 0..128u8 {
            let value = f32::from(raw) / 128.;
            let source = format!("audioout l,r; l={value}; r=l;");
            let patch = Patch::compile(&[&source], 48000).unwrap();
            assert_eq!(patch.bytes(), [PUSH, raw, OUT, 2, END]);
            assert_eq!(patch.voice().process(&mut Frame::default()), [value; 2]);
        }
        for value in [-0.0f32, 1., 0.1, -0.5] {
            let source = format!("audioout l,r; l={value:?}; r=l;");
            let patch = Patch::compile(&[&source], 48000).unwrap();
            assert_eq!(patch.bytes()[0], CONST);
            assert_eq!(patch.bytes()[1..5], value.to_le_bytes());
        }
    }

    // SPEC.md §4 – OUT och sektionsrouting
    #[test]
    fn out_adds_each_signal_to_the_selected_channels() {
        let patch = Patch {
            random_nodes: vec![],
            code: vec![LEFT, OUT, 0, RIGHT, OUT, 1, LOAD, 0, OUT, 2, END],
            initial: vec![4.],
            inputs: vec![],
            outputs: vec![],
            depth: 1,
        };
        let mut frame = Frame {
            audio: [1., 2.],
            ..Frame::default()
        };
        let mut voice = patch.voice();
        assert_eq!(voice.process(&mut frame), [5., 6.]);
        assert_eq!(voice.process(&mut frame), [5., 6.]);
    }

    // SPEC.md §7 – Första stackspelaren
    #[test]
    fn end_inside_constant_or_slot_operand_does_not_stop_execution() {
        let bytes = [END, 0, 0, 0x3f];
        let mut code = vec![CONST];
        code.extend(bytes);
        code.extend([STORE, END, LOAD, END, OUT, 2, END]);
        let patch = Patch {
            random_nodes: vec![],
            code,
            initial: vec![0.; 256],
            inputs: vec![],
            outputs: vec![],
            depth: 1,
        };
        assert_eq!(
            patch.voice().process(&mut Frame::default()),
            [f32::from_le_bytes(bytes); 2]
        );
    }
}
