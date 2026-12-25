use super::{Frame, Number};
use crate::dsp::{Binding, Global, Kind, Op, Program, Type, Value};
use Number::{Float, Int};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Node {
    pub program: Program,
    pub selected: bool,
    pub inputs: BTreeMap<usize, Vec<(usize, usize)>>,
    jumps: Vec<usize>,
    // A guaranteed first write can use its own otherwise unused result slot.
    temporary: Vec<Option<usize>>,
    cost: Cost,
}

#[derive(Default, Clone, Copy)]
struct Cost {
    work: usize,
    scratch: usize,
    depth: usize,
}

// Bound both nested loops and repeated calls, including a DAG of pure
// functions whose expanded work can be exponential in the source length.
impl Cost {
    fn analyze(ops: &[Op], functions: &[Cost]) -> Self {
        let mut cost = Self {
            scratch: ops.len(),
            ..Self::default()
        };
        let mut multiplier = 1usize;
        let mut loops = Vec::new();
        for op in ops {
            cost.work = cost.work.saturating_add(multiplier);
            match op {
                Op::Loop(_, count) => {
                    loops.push(multiplier);
                    multiplier = multiplier.saturating_mul(*count as usize);
                }
                Op::EndLoop => multiplier = loops.pop().unwrap(),
                Op::Call(id, _) => {
                    let child = functions[*id];
                    cost.work = cost
                        .work
                        .saturating_add(multiplier.saturating_mul(child.work));
                    cost.scratch = cost.scratch.max(ops.len().saturating_add(child.scratch));
                    cost.depth = cost.depth.max(child.depth + 1);
                }
                _ => {}
            }
        }
        cost
    }
}

#[derive(Default)]
pub(super) struct Budget {
    work: usize,
    cells: usize,
}

impl Budget {
    pub(super) fn estimate(&self) -> (usize, usize) {
        (self.cells * std::mem::size_of::<Number>(), self.work)
    }
    pub fn check_capacity(&self, voices: usize) -> Result<(), String> {
        if self.cells.saturating_mul(voices) > 4_194_304
            || self.work.saturating_mul(voices) > 1_000_000
        {
            return Err("patch exceeds shared voice budget".into());
        }
        Ok(())
    }
    pub fn include(&mut self, node: &Node) -> Result<(), String> {
        // Even an empty node needs dispatch and a per-voice memory record.
        self.work = self.work.saturating_add(1).saturating_add(node.cost.work);
        self.cells = self
            .cells
            .saturating_add(std::mem::size_of::<Memory>().div_ceil(std::mem::size_of::<Number>()));
        self.cells = self.cells.saturating_add(node.cost.scratch);
        for (binding, temporary) in node.program.bindings.iter().zip(&node.temporary) {
            if temporary.is_none() {
                self.cells = self.cells.saturating_add(binding.length.unwrap_or(1));
            }
            self.work = self.work.saturating_add(1);
        }
        for cables in node.inputs.values() {
            self.work = self.work.saturating_add(cables.len());
        }
        if self.work > 1_000_000 || self.cells > 4_194_304 || node.cost.depth > 32 {
            return Err("reference VM work, storage or call depth limit exceeded".into());
        }
        Ok(())
    }
}

impl Node {
    pub fn new(program: Program) -> Result<Self, String> {
        let mut functions = Vec::new();
        for f in &program.functions {
            functions.push(Cost::analyze(&f.ops, &functions));
        }
        let cost = Cost::analyze(&program.ops, &functions);
        let mut jumps = vec![0; program.ops.len()];
        let mut stack = Vec::new();
        let mut temporary = vec![None; program.bindings.len()];
        let mut first_access = vec![true; program.bindings.len()];
        for (pc, op) in program.ops.iter().enumerate() {
            match op {
                Op::Read(slot) => first_access[slot.0] = false,
                Op::Write(slot, _) => {
                    // Inside a branch or loop the first write might not run.
                    // Outputs also remain observable through delayed graph edges.
                    if first_access[slot.0]
                        && stack.is_empty()
                        && matches!(program.bindings[slot.0].kind, Kind::Local | Kind::State)
                    {
                        temporary[slot.0] = Some(pc);
                    }
                    first_access[slot.0] = false;
                }
                Op::If(_) | Op::Loop(..) => stack.push(pc),
                Op::Else | Op::EndIf | Op::EndLoop => {
                    let start = stack.pop().ok_or("unbalanced control flow")?;
                    jumps[start] = pc + 1;
                    if matches!(op, Op::Else) {
                        stack.push(pc);
                    }
                    if matches!(op, Op::EndLoop) {
                        jumps[pc] = start;
                    }
                }
                _ => {}
            }
        }
        Ok(Self {
            program,
            jumps,
            temporary,
            cost,
            inputs: BTreeMap::new(),
            selected: true,
        })
    }
}

pub(super) struct Memory {
    pub slots: Vec<Vec<Number>>,
    scratch: Vec<Number>,
    random: u64,
}

fn initial(b: &Binding) -> Number {
    b.integer.map_or(Float(b.initial), Int)
}

impl Memory {
    pub fn new(node: &Node) -> Self {
        // Only voice construction shares a seed counter. Each node then
        // advances its own SplitMix64 state, including across note changes.
        static NEXT_SEED: AtomicU64 = AtomicU64::new(0);
        Self {
            random: NEXT_SEED.fetch_add(1, Ordering::Relaxed),
            slots: node
                .program
                .bindings
                .iter()
                .zip(&node.temporary)
                .map(|(b, temporary)| match temporary {
                    Some(_) => Vec::new(),
                    None => vec![initial(b); b.length.unwrap_or(1)],
                })
                .collect(),
            scratch: vec![Float(0.0); node.cost.scratch],
        }
    }

    pub fn run(&mut self, node: &Node, frame: &Frame, rate: f32) {
        for (slot, b) in self.slots.iter_mut().zip(&node.program.bindings) {
            let value = match b.kind {
                Kind::Input
                | Kind::Parameter
                | Kind::State
                | Kind::Counter
                | Kind::Local
                | Kind::Output => continue,
                Kind::Gate => f32::from(frame.gate),
                Kind::Trigger => f32::from(frame.trigger),
                Kind::Note => frame.note as f32,
                Kind::Velocity => frame.velocity,
                Kind::AudioInLeft => frame.audio[0],
                Kind::AudioInRight => frame.audio[1],
                Kind::Active | Kind::AudioOutLeft | Kind::AudioOutRight => 0.0,
            };
            slot[0] = Float(value);
        }
        let ops = &node.program.ops;
        let (values, scratch) = self.scratch.split_at_mut(ops.len());
        let mut pc = 0;
        while pc < ops.len() {
            match ops[pc] {
                Op::Random => {
                    self.random = self.random.wrapping_add(0x9e3779b97f4a7c15);
                    let mut z = self.random;
                    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
                    z ^= z >> 31;
                    // Exactly 24 bits so f32 rounding cannot produce 1.0.
                    values[pc] = Float((z >> 40) as f32 * (1.0 / 16777216.0));
                }
                Op::Read(slot) => {
                    values[pc] = match node.temporary[slot.0] {
                        Some(i) => values[i],
                        None => self.slots[slot.0][0],
                    }
                }
                Op::Write(slot, value) => match node.temporary[slot.0] {
                    Some(i) => values[i] = values[value.0],
                    None => self.slots[slot.0][0] = values[value.0],
                },
                Op::Index(slot, index) => {
                    let Int(i) = values[index.0] else {
                        unreachable!()
                    };
                    values[pc] = self.slots[slot.0]
                        .get(i as usize)
                        .copied()
                        .unwrap_or_else(|| match node.program.bindings[slot.0].ty() {
                            Type::Int => Int(0),
                            Type::Float => Float(0.0),
                        });
                }
                Op::SetIndex(slot, index, value) => {
                    let Int(i) = values[index.0] else {
                        unreachable!()
                    };
                    if let Some(cell) = self.slots[slot.0].get_mut(i as usize) {
                        *cell = values[value.0];
                    }
                }
                Op::If(test) if values[test.0].truth() => {}
                Op::If(_) | Op::Else | Op::Loop(_, 0) => {
                    pc = node.jumps[pc];
                    continue;
                }
                Op::EndIf => {}
                Op::Loop(slot, _) => self.slots[slot.0][0] = Int(0),
                Op::EndLoop => {
                    let start = node.jumps[pc];
                    let Op::Loop(slot, count) = ops[start] else {
                        unreachable!()
                    };
                    let Int(i) = &mut self.slots[slot.0][0] else {
                        unreachable!()
                    };
                    *i += 1;
                    if *i < count {
                        pc = start + 1;
                        continue;
                    }
                }
                ref op => values[pc] = eval(op, values, scratch, &node.program, rate),
            }
            pc += 1;
        }
    }
}

fn eval(
    op: &Op,
    values: &[Number],
    scratch: &mut [Number],
    program: &Program,
    rate: f32,
) -> Number {
    match *op {
        Op::Integer(n) => Int(n),
        Op::Literal(x) => Float(x),
        Op::Global(global) => Float(match global {
            Global::SampleRate => rate,
            Global::SamplePeriod => rate.recip(),
            Global::Pi => std::f32::consts::PI,
            Global::Tau => std::f32::consts::TAU,
        }),
        Op::Cast(ty, v) => values[v.0].cast(ty),
        Op::Unary(op, v) => values[v.0].unary(op),
        Op::Binary(op, a, b) => values[a.0].binary(op, values[b.0]),
        Op::Call(id, ref args) => {
            let function = &program.functions[id];
            let (locals, rest) = scratch.split_at_mut(function.ops.len());
            for (pc, op) in function.ops.iter().enumerate() {
                locals[pc] = match *op {
                    Op::Parameter(index) => {
                        let Value(source) = args[index];
                        values[source]
                    }
                    _ => eval(op, locals, rest, program, rate),
                };
            }
            locals[function.result.0]
        }
        _ => unreachable!("only pure expressions reach eval"),
    }
}
