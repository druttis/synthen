use super::*;

pub struct Voice<'a> {
    code: &'a [u8],
    memory: Vec<f32>,
}

impl Patch {
    pub fn voice(&self) -> Voice<'_> {
        Voice {
            code: &self.code,
            memory: self.initial.clone(),
        }
    }
}

impl Voice<'_> {
    pub fn process(&mut self, frame: &mut crate::vm::Frame) -> [f32; 2] {
        use op::*;
        // Only the compiler constructs code, including its stack depth checks.
        let mut code = self.code;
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
                LOAD => self.memory[*code.split_off_first().unwrap() as usize],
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
                ADD | SUB | MUL | DIV | MIN | MAX => {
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
                        _ => unreachable!(),
                    }
                }
                _ => {
                    depth -= 1;
                    let x = stack[depth];
                    match instruction {
                        NEG => -x,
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
            code: vec![LEFT, OUT, 0, RIGHT, OUT, 1, LOAD, 0, OUT, 2, END],
            initial: vec![4.],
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
            code,
            initial: vec![0.; 256],
            depth: 1,
        };
        assert_eq!(
            patch.voice().process(&mut Frame::default()),
            [f32::from_le_bytes(bytes); 2]
        );
    }
}
