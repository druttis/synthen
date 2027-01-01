use super::{Patch, op};
use crate::dsp::{Binary, Type, Unary};
use crate::vm::number::Number::{self, Float, Int};

use crate::random::PlayerState as Random;
use crate::vm::{History, history};

pub struct Voice<'a, R = Random> {
    pub(crate) history: History,
    patch: &'a Patch,
    memory: Vec<Number>,
    stack: Box<[Number]>,
    arrays: Vec<Box<[Number]>>,
    active: bool,
    random: R,
}

impl Patch {
    pub fn voice(&self) -> Voice<'_> {
        self.voice_with_seed(crate::random::fresh_seed())
    }

    pub fn voice_with_seed(&self, seed: u64) -> Voice<'_> {
        self.create_voice(Random::new(seed), true)
    }

    pub(crate) fn pooled_voice(&self) -> Voice<'_, ()> {
        self.stack_pool_voice(true)
    }

    pub(crate) fn stack_pool_voice(&self, first: bool) -> Voice<'_, ()> {
        self.create_voice((), first)
    }

    fn create_voice<R>(&self, random: R, first: bool) -> Voice<'_, R> {
        Voice {
            random,
            history: History::default(),
            patch: self,
            memory: self.initial.clone(),
            stack: vec![Float(0.); self.stack_depth()].into_boxed_slice(),
            arrays: self
                .arrays
                .iter()
                .enumerate()
                .map(|(i, &(len, initial))| {
                    if first || i >= self.global_arrays {
                        vec![initial; len].into_boxed_slice()
                    } else {
                        Box::default()
                    }
                })
                .collect(),
            active: false,
        }
    }
}

impl Voice<'_> {
    pub fn process(&mut self, frame: &mut crate::vm::Frame) -> [f32; 2] {
        let mut random = self.random.take();
        random.begin_sample();
        let result = self.process_with_random(frame, &mut random);
        self.random = random;
        result
    }
}

impl<R> Voice<'_, R> {
    pub fn clear_history(&mut self) {
        self.history = History::default();
    }

    pub fn set_last_fx(&mut self, audio: [f32; 2]) {
        if self.patch.reads.fx {
            self.history.fx = history(audio);
        }
    }

    /// Activity after the last sample, or false before the first sample.
    pub fn active(&self) -> bool {
        self.active
    }

    pub fn set_input(&mut self, name: &str, value: f32) -> Result<(), &'static str> {
        self.set_node_input(0, name, value)
    }

    pub fn set_node_input(
        &mut self,
        node: usize,
        name: &str,
        value: f32,
    ) -> Result<(), &'static str> {
        let (slot, value) = self.patch.input_value(node, name, value)?;
        self.memory[slot] = value;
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
        Some(self.memory[*slot as usize].float())
    }

    pub(crate) fn process_with_random(
        &mut self,
        frame: &mut crate::vm::Frame,
        random: &mut Random,
    ) -> [f32; 2] {
        self.process_globals(random);
        self.process_local(frame, random, None)
    }

    pub(crate) fn process_globals(&mut self, random: &mut Random) {
        if self.patch.has_globals() {
            let prefix = &self.patch.code[..self.patch.global_end];
            self.run(prefix, &crate::vm::Frame::default(), random);
        }
    }

    pub(crate) fn process_local(
        &mut self,
        frame: &mut crate::vm::Frame,
        random: &mut Random,
        global: Option<&Self>,
    ) -> [f32; 2] {
        if let Some(global) = global {
            for &slot in &self.patch.global_slots {
                self.memory[slot as usize] = global.memory[slot as usize];
            }
        }
        let local = &self.patch.code[self.patch.global_end..];
        if self.patch.reads.voice && frame.gate && frame.trigger {
            self.history.voice = [0.; 2];
        }
        let audio = self.run(local, frame, random);
        if self.patch.reads.voice {
            self.history.voice = history(audio);
        }
        self.active = if self.patch.active_slots.is_empty() {
            frame.gate
        } else {
            self.patch
                .active_slots
                .iter()
                .any(|&slot| self.memory[slot as usize].truth())
        };
        frame.trigger = false;
        audio
    }

    fn run(&mut self, stream: &[u8], frame: &crate::vm::Frame, random: &mut Random) -> [f32; 2] {
        use op::*;
        // Every program starts empty. A push overwrites its slot before
        // any read, even when reusing the stack after a branch or sample.
        let mut code = stream;
        let stack = &mut self.stack;
        let mut depth = 0;
        let mut audio = [0.; 2];
        while let Some(&instruction) = code.split_off_first() {
            let value = match instruction {
                END => break,
                TRANSPORT => {
                    let slot = *code.split_off_first().unwrap();
                    let word = random.transport_word(slot);
                    if slot < 10 {
                        Int(word as i32)
                    } else {
                        Float(f32::from_bits(word))
                    }
                }
                FX_READ => {
                    let (offset, rest) = code.split_first_chunk().unwrap();
                    code = rest;
                    Float(random.fx_word(u16::from_le_bytes(*offset) as usize))
                }
                LEFT => Float(frame.audio[0]),
                RIGHT => Float(frame.audio[1]),
                LAST_VOICE_L => Float(self.history.voice[0]),
                LAST_VOICE_R => Float(self.history.voice[1]),
                LAST_TRACK_L => Float(self.history.track[0]),
                LAST_TRACK_R => Float(self.history.track[1]),
                LAST_FX_L => Float(self.history.fx[0]),
                LAST_FX_R => Float(self.history.fx[1]),
                NOTE => Float(frame.note as f32),
                VELOCITY => Float(frame.velocity),
                GATE => Float(f32::from(frame.gate)),
                TRIGGER => Float(f32::from(frame.trigger)),
                ZERO => Float(0.),
                ONE => Float(1.),
                NCONST => Float(f32::from(*code.split_off_first().unwrap() as i8) / 128.),
                CONST | INTEGER => {
                    let (bytes, rest) = code.split_first_chunk().unwrap();
                    code = rest;
                    if instruction == INTEGER {
                        Int(i32::from_le_bytes(*bytes))
                    } else {
                        Float(f32::from_le_bytes(*bytes))
                    }
                }
                RANDOM => Float(random.sample()),
                DROP => {
                    depth -= 1;
                    continue;
                }
                LOAD => self.memory[*code.split_off_first().unwrap() as usize],
                PROJECT_LOAD | PROJECT_STORE | PROJECT_INDEX | PROJECT_SET_INDEX => {
                    let (id, rest) = code.split_first_chunk().unwrap();
                    code = rest;
                    let slot = &self.patch.project_slots[u16::from_le_bytes(*id) as usize];
                    let write = matches!(instruction, PROJECT_STORE | PROJECT_SET_INDEX);
                    depth -= usize::from(write);
                    let value_index = depth;
                    let index = if matches!(instruction, PROJECT_INDEX | PROJECT_SET_INDEX) {
                        depth -= 1;
                        let Int(index) = stack[depth] else {
                            unreachable!()
                        };
                        index as usize
                    } else {
                        0
                    };
                    if write {
                        if index < slot.len {
                            let bits = match stack[value_index] {
                                Int(n) => n as u32,
                                Float(x) => x.to_bits(),
                            };
                            if slot.accum {
                                random.accum_write(slot.offset, bits);
                            } else {
                                random.project_write(slot.offset + index, bits);
                            }
                        }
                        continue;
                    }
                    let bits = if let Some(table) = &slot.table {
                        u32::from(table.get(index).copied().unwrap_or_default())
                    } else if index < slot.len {
                        random.project_read(slot.offset + index, slot.bits)
                    } else {
                        0
                    };
                    if slot.integer {
                        Int(bits as i32)
                    } else {
                        Float(f32::from_bits(bits))
                    }
                }
                INDEX | SET_INDEX => {
                    let id = *code.split_off_first().unwrap() as usize;
                    depth -= if instruction == INDEX { 1 } else { 2 };
                    let Int(index) = stack[depth] else {
                        unreachable!("expected integer index")
                    };
                    // Negative indices also miss the bounds check after conversion.
                    let element = self.arrays[id].get_mut(index as usize);
                    if instruction == SET_INDEX {
                        if let Some(dst) = element {
                            *dst = stack[depth + 1];
                        }
                        continue;
                    }
                    match element {
                        Some(x) => *x,
                        None => match self.patch.arrays[id].1 {
                            Int(_) => Int(0),
                            Float(_) => Float(0.),
                        },
                    }
                }
                NEXT => {
                    debug_assert_eq!(depth, 0);
                    let id = *code.split_off_first().unwrap() as usize;
                    let (count, rest) = code.split_first_chunk().unwrap();
                    let (distance, rest) = rest.split_first_chunk().unwrap();
                    let Int(counter) = &mut self.memory[id] else {
                        unreachable!("expected integer loop counter")
                    };
                    *counter += 1;
                    code = if *counter < i32::from_le_bytes(*count) {
                        let end = stream.len() - rest.len();
                        &stream[end - usize::from(u16::from_le_bytes(*distance))..]
                    } else {
                        rest
                    };
                    continue;
                }
                JZ | JMP => {
                    let (bytes, rest) = code.split_first_chunk().unwrap();
                    let jump = instruction == JMP || {
                        depth -= 1;
                        !stack[depth].truth()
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
                        let x = x.float();
                        if operand != 1 {
                            audio[0] += x;
                        }
                        if operand != 0 {
                            audio[1] += x;
                        }
                    }
                    continue;
                }
                ADD | SUB | MUL | DIV | MIN | MAX | LT | LE | GT | GE | EQ | NE | AND | OR
                | PHASE_ADD => {
                    depth -= 2;
                    let op = match instruction {
                        ADD => Binary::Add,
                        SUB => Binary::Sub,
                        MUL => Binary::Mul,
                        DIV => Binary::Div,
                        MIN => Binary::Min,
                        MAX => Binary::Max,
                        PHASE_ADD => Binary::PhaseAdd,
                        LT => Binary::Lt,
                        LE => Binary::Le,
                        GT => Binary::Gt,
                        GE => Binary::Ge,
                        EQ => Binary::Eq,
                        NE => Binary::Ne,
                        AND => Binary::And,
                        OR => Binary::Or,
                        _ => unreachable!(),
                    };
                    stack[depth].binary(op, stack[depth + 1])
                }
                _ => {
                    depth -= 1;
                    let x = stack[depth];
                    match instruction {
                        TO_INT => x.cast(Type::Int),
                        TO_FLOAT => x.cast(Type::Float),
                        NEG => x.unary(Unary::Neg),
                        NOT => x.unary(Unary::Not),
                        SIN => x.unary(Unary::Sin),
                        ABS => x.unary(Unary::Abs),
                        FLOOR => x.unary(Unary::Floor),
                        ROUND => x.unary(Unary::Round),
                        CEIL => x.unary(Unary::Ceil),
                        FRACT => x.unary(Unary::Fract),
                        AFRACT => x.unary(Unary::AFract),
                        PHASE_FLOAT => x.unary(Unary::PhaseFloat),
                        PHASE_SIN => x.unary(Unary::PhaseSin),
                        PHASE_SAW => x.unary(Unary::PhaseSaw),
                        PHASE_SQUARE => x.unary(Unary::PhaseSquare),
                        PHASE_TRI => x.unary(Unary::PhaseTri),
                        EXP2 => x.unary(Unary::Exp2),
                        _ => unreachable!("invalid compiler opcode"),
                    }
                }
            };
            stack[depth] = value;
            depth += 1;
        }
        debug_assert_eq!(depth, 0);
        audio
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Frame;
    use op::*;

    // SPEC.md §10 – Voice och Global
    #[test]
    fn only_first_slot_allocates_and_advances_global_arrays() {
        let mut g = crate::vm::Graph::default();
        g.add("float a[32]; out x; a[31]+=1; x=a[31];").unwrap();
        g.set_global(0, true).unwrap();
        g.add("in x; float b[2]; audioout l,r; b[1]+=x; l=b[1]; r=x;")
            .unwrap();
        g.connect(0, "x", 1, "x").unwrap();
        let patch = Patch::compile_graph(g, 48000).unwrap();
        let mut first = patch.stack_pool_voice(true);
        let mut second = patch.stack_pool_voice(false);
        assert_eq!(first.arrays[0].len(), 32);
        assert!(second.arrays[0].is_empty());
        assert_eq!(second.arrays[1].len(), 2);
        // SPEC.md §37.6 – Register och temporär lagring
        assert_eq!(
            patch.pool_cells(2),
            32 + 2 * (patch.slots() + 2 + patch.stack_depth())
        );
        let mut rng = Random::new(1);
        let mut frame = Frame::default();
        first.process_globals(&mut rng);
        assert_eq!(
            second.process_local(&mut frame, &mut rng, Some(&first)),
            [1., 1.]
        );
        first.process_globals(&mut rng);
        assert_eq!(first.process_local(&mut frame, &mut rng, None), [2., 2.]);
        assert_eq!(
            second.process_local(&mut frame, &mut rng, Some(&first)),
            [3., 2.]
        );
    }

    // SPEC.md §37.6 – Register och temporär lagring
    // SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
    #[test]
    fn expression_storage_is_sized_once_and_private_to_each_voice() {
        let rhs = (1..19).fold("b".to_string(), |expr, _| format!("a-({expr})"));
        let source =
            format!("audioin a,b; gtin g,t; audioout l,r; if g {{ l={rhs}; }} else {{ r=a; }}");
        let patch = Patch::compile(&[&source], 48000).unwrap();
        let mut a = patch.voice();
        let mut b = patch.voice();
        assert_eq!(a.stack.len(), 19);
        let pointers = (a.stack.as_ptr(), b.stack.as_ptr());
        assert_ne!(pointers.0, pointers.1);
        for i in 0..50 {
            for (voice, value, gate) in [(&mut a, 0.25, i % 2 == 0), (&mut b, -0.5, i % 3 == 0)] {
                let actual = voice.process(&mut Frame {
                    audio: [1., value],
                    gate,
                    ..Default::default()
                });
                assert_eq!(actual, if gate { [value, 0.] } else { [0., 1.] });
            }
            assert_eq!(pointers, (a.stack.as_ptr(), b.stack.as_ptr()));
        }
        eprintln!(
            "{} operands, {} bytes per voice",
            a.stack.len(),
            size_of_val(&*a.stack)
        );
    }

    // SPEC.md §6 – Typer, arrayer, loopar och funktioner, §6 – Referens-VM
    #[test]
    fn out_of_bounds_reads_keep_the_element_type_for_division() {
        let mut patch = Patch::empty(48000).unwrap();
        patch.arrays = vec![(1, Int(2)), (1, Float(2.))];
        patch.depth = 2;
        for id in 0..=1 {
            patch.code.push(INTEGER);
            patch.code.extend(1i32.to_le_bytes());
            patch.code.extend([LEFT, TO_INT, INDEX, id, DIV, OUT, id]);
        }
        patch.code.push(END);
        let mut voice = patch.voice();
        for index in [-1., 1.] {
            let mut frame = Frame {
                audio: [index, 0.],
                ..Frame::default()
            };
            assert_eq!(voice.process(&mut frame), [0., f32::INFINITY]);
        }
    }

    // SPEC.md §7 – Arrayer och loopar i stackspelaren
    #[test]
    fn voices_reuse_their_own_preallocated_array_storage() {
        let patch =
            Patch::compile_node("int buf[2] = 3; for i in 0..2 { buf[i] += i; }", 48000).unwrap();
        let mut a = patch.voice();
        let b = patch.voice();
        let start = a.arrays[0].as_ptr();
        assert_ne!(start, b.arrays[0].as_ptr());
        for sample in 1..=64 {
            a.process(&mut Frame::default());
            assert_eq!(a.arrays[0].as_ptr(), start);
            assert_eq!(&*a.arrays[0], &[Int(3), Int(3 + sample)]);
        }
        assert_eq!(&*b.arrays[0], &[Int(3), Int(3)]);
    }

    // SPEC.md §7 – ADSR och röstlivslängd i stackspelaren, §6 – Typer, arrayer, loopar och funktioner
    #[test]
    fn integer_constants_and_storage_keep_precision_until_cast() {
        let mut patch = Patch::empty(48000).unwrap();
        patch.initial.push(Int(0));
        patch.depth = 2;
        patch.code.push(INTEGER);
        patch.code.extend(16_777_217i32.to_le_bytes());
        patch.code.extend([STORE, 0, LOAD, 0, INTEGER]);
        patch.code.extend(16_777_216i32.to_le_bytes());
        patch.code.extend([
            SUB, TO_FLOAT, OUT, 0, LEFT, TO_INT, RIGHT, TO_INT, DIV, TO_FLOAT, OUT, 1, END,
        ]);
        let mut frame = Frame {
            audio: [-7.8, 2.2],
            ..Frame::default()
        };
        assert_eq!(patch.voice().process(&mut frame), [1., -3.]);
    }

    // SPEC.md §7 – ADSR och röstlivslängd i stackspelaren
    #[test]
    fn activity_uses_final_selected_values_without_muting_the_last_sample() {
        let mut patch = Patch::empty(48000).unwrap();
        patch.initial = vec![Float(0.); 2];
        patch.depth = 1;
        patch.code = vec![LEFT, STORE, 0, RIGHT, STORE, 1, NOTE, OUT, 2, END];
        patch.active_slots = vec![0, 1];
        let mut voice = patch.voice();
        assert!(!voice.active());
        let mut frame = Frame {
            note: 49,
            ..Frame::default()
        };
        for audio in [[-0.25, 0.], [0., 1.], [1., 1.]] {
            frame.audio = audio;
            voice.process(&mut frame);
            assert!(voice.active());
        }
        frame.gate = true;
        frame.audio = [0.; 2];
        assert_eq!(voice.process(&mut frame), [49.; 2]);
        assert!(!voice.active());

        patch.active_slots.clear();
        let mut voice = patch.voice();
        voice.process(&mut frame);
        assert!(voice.active());
        frame.gate = false;
        frame.audio = [1.; 2];
        voice.process(&mut frame);
        assert!(!voice.active());
    }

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
            code,
            initial: vec![Float(0.5), Float(0.)],
            depth: 1,
            inputs: vec![super::super::Input {
                node: 0,
                name: "x".into(),
                slot: 0,
                control: None,
            }],
            outputs: vec![(0, "y".into(), 1)],
            ..Patch::empty(48000).unwrap()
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
                    code: vec![LEFT, RIGHT, op, OUT, 0, LEFT, NOT, OUT, 1, END],
                    depth: 2,
                    ..Patch::empty(48000).unwrap()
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

    // SPEC.md §37.1 – Val av konstantoperator
    #[test]
    fn exact_short_constants_and_mono_output() {
        for raw in 0..=u8::MAX {
            let value = f32::from(raw as i8) / 128.;
            let source = format!("audioout l,r; l={value}; r=l;");
            let patch = Patch::compile(&[&source], 48000).unwrap();
            if raw == 0 {
                assert_eq!(patch.bytes(), [ZERO, OUT, 2, END]);
            } else {
                assert_eq!(patch.bytes(), [NCONST, raw, OUT, 2, END]);
            }
            assert_eq!(patch.voice().process(&mut Frame::default()), [value; 2]);
        }
        let patch = Patch::compile(&["audioout l,r; l=0.25+0.75; r=l;"], 48000).unwrap();
        assert_eq!(patch.bytes(), [ONE, OUT, 2, END]);
        assert_eq!(patch.voice().process(&mut Frame::default()), [1.; 2]);
        for value in [-0.0f32, 1.0078125, -1.0078125, 0.1, -0.00390625] {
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
            initial: vec![Float(4.)],
            depth: 1,
            ..Patch::empty(48000).unwrap()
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
            initial: vec![Float(0.); 256],
            depth: 1,
            ..Patch::empty(48000).unwrap()
        };
        assert_eq!(
            patch.voice().process(&mut Frame::default()),
            [f32::from_le_bytes(bytes); 2]
        );
    }
}
