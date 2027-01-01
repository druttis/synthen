use super::{Frame, Number};
use crate::dsp::{Binding, Globals, Kind, Op, Program, Type, Value};
use crate::random::PlayerState as Random;
use Number::{Float, Int};
use std::collections::BTreeMap;

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) mod native;

pub(super) struct Node {
    #[cfg(all(windows, target_arch = "x86_64"))]
    native: Option<native::Ticket>,
    offsets: std::sync::Arc<[usize]>,
    sources: Vec<(usize, Kind)>,
    pub(super) flush_subnormals: bool,
    pub global: bool,
    pub program: Program,
    pub selected: bool,
    pub inputs: BTreeMap<usize, Vec<(usize, usize)>>,
    jumps: Vec<usize>,
    // A guaranteed first write can use its own otherwise unused result slot.
    temporary: Vec<Option<usize>>,
    project: Vec<Option<usize>>,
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

#[derive(Clone, Debug, Default)]
pub(crate) struct Budget {
    work: usize,
    cells: usize,
    shared_work: usize,
    shared_cells: usize,
}

impl Budget {
    pub(super) fn estimate(&self) -> (usize, usize) {
        (self.cells * std::mem::size_of::<Number>(), self.work)
    }
    pub fn check_capacity(&self, voices: usize) -> Result<(), String> {
        let total = |all: usize, shared: usize| {
            (all - shared).saturating_mul(voices).saturating_add(shared)
        };
        if total(self.cells, self.shared_cells) > 4_194_304
            || total(self.work, self.shared_work) > 1_000_000
        {
            return Err("patch exceeds shared voice budget".into());
        }
        Ok(())
    }
    pub(super) fn include(&mut self, node: &Node) -> Result<(), String> {
        let previous_work = self.work;
        // Even an empty node needs dispatch and a per-voice memory record.
        self.work = self.work.saturating_add(1).saturating_add(node.cost.work);
        self.cells = self
            .cells
            .saturating_add(std::mem::size_of::<Memory>().div_ceil(std::mem::size_of::<Number>()));
        self.cells = self.cells.saturating_add(node.cost.scratch);
        // Keep per-slot overhead in the budget for every voice. Only the
        // owner needs scratch space and the backing store of global arrays.
        if node.global {
            self.shared_cells = self.shared_cells.saturating_add(node.cost.scratch);
        }
        for (binding, temporary) in node.program.bindings.iter().zip(&node.temporary) {
            if temporary.is_none() && binding.table.is_none() {
                self.cells = self.cells.saturating_add(binding.length.unwrap_or(1));
                if node.global
                    && let Some(len) = binding.length
                {
                    self.shared_cells = self.shared_cells.saturating_add(len.saturating_sub(1));
                }
            }
            self.work = self.work.saturating_add(1);
        }
        for cables in node.inputs.values() {
            self.work = self.work.saturating_add(cables.len());
        }
        if self.work > 1_000_000 || self.cells > 4_194_304 || node.cost.depth > 32 {
            return Err("reference VM work, storage or call depth limit exceeded".into());
        }
        if node.global {
            self.shared_work += self.work - previous_work;
        }
        Ok(())
    }
}

impl Node {
    pub(super) fn set_fx_input(&mut self, offset: u16, mono: bool) -> Result<(), String> {
        let mut bound = false;
        for (i, kind) in &mut self.sources {
            let word = match *kind {
                Kind::AudioInLeft => offset,
                Kind::AudioInRight => offset + u16::from(!mono),
                _ => continue,
            };
            *kind = Kind::FxIn(word);
            self.program.bindings[*i].kind = *kind;
            bound = true;
        }
        if !bound {
            return Err("FX input requires audioin".into());
        }
        Ok(())
    }

    fn stored(&self, n: Number) -> Number {
        match n {
            Float(x) if self.flush_subnormals && x.is_subnormal() => Float(0.0f32.copysign(x)),
            _ => n,
        }
    }

    pub(super) fn prepare_native(&mut self) {
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            self.native = native::request(self);
        }
    }
    pub fn new(program: Program) -> Result<Self, String> {
        let mut functions = Vec::new();
        for f in &program.functions {
            functions.push(Cost::analyze(&f.ops, &functions));
        }
        let cost = Cost::analyze(&program.ops, &functions);
        let mut jumps = vec![0; program.ops.len()];
        let mut stack = Vec::new();
        let project: Vec<_> = program
            .bindings
            .iter()
            .map(Binding::project_offset)
            .collect();
        let mut temporary = vec![None; program.bindings.len()];
        let mut first_access = vec![true; program.bindings.len()];
        for (pc, op) in program.ops.iter().enumerate() {
            match op {
                Op::Read(slot) => first_access[slot.0] = false,
                Op::Write(slot, _) => {
                    // Inside a branch or loop the first write might not run.
                    // Outputs also remain observable through delayed graph edges.
                    if first_access[slot.0]
                        && project[slot.0].is_none()
                        && stack.is_empty()
                        && program.bindings[slot.0].kind == Kind::Local
                    {
                        temporary[slot.0] = Some(pc);
                    }
                    first_access[slot.0] = false;
                }
                Op::If(_) | Op::Loop(..) => stack.push((pc, None)),
                Op::LoopGuard(_) => {
                    let (_, guard) = stack.last_mut().ok_or("loop guard outside loop")?;
                    *guard = Some(pc);
                }
                Op::Else | Op::EndIf | Op::EndLoop => {
                    let (start, guard) = stack.pop().ok_or("unbalanced control flow")?;
                    jumps[start] = pc + 1;
                    if matches!(op, Op::Else) {
                        stack.push((pc, None));
                    }
                    if matches!(op, Op::EndLoop) {
                        jumps[pc] = start;
                        if let Some(guard) = guard {
                            jumps[guard] = pc + 1;
                        }
                    }
                }
                _ => {}
            }
        }
        let mut offsets = vec![0usize];
        let mut sources = Vec::new();
        for (i, b) in program.bindings.iter().enumerate() {
            let len = if temporary[i].is_some() || project[i].is_some() {
                0
            } else {
                b.length.unwrap_or(1)
            };
            offsets.push(offsets[i].checked_add(len).ok_or("slot overflow")?);
            if !matches!(
                b.kind,
                Kind::Input | Kind::Parameter | Kind::Counter | Kind::Local | Kind::Output
            ) {
                sources.push((i, b.kind));
            }
        }
        Ok(Self {
            #[cfg(all(windows, target_arch = "x86_64"))]
            native: None,
            offsets: offsets.into(),
            sources,
            flush_subnormals: false,
            global: false,
            program,
            jumps,
            temporary,
            project,
            cost,
            inputs: BTreeMap::new(),
            selected: true,
        })
    }
}

// Shared immutable layout, one contiguous bank per voice. Slot types
// never change: the parser inserts a cast before every store.
#[derive(Default)]
pub(super) struct Slots {
    offsets: std::sync::Arc<[usize]>,
    data: Vec<Number>,
}
impl Slots {
    pub fn is_empty(&self) -> bool {
        self.offsets.len() <= 1
    }
    pub fn get(&self, i: usize) -> Option<&[Number]> {
        self.data
            .get(*self.offsets.get(i)?..*self.offsets.get(i + 1)?)
    }
    pub fn get_mut(&mut self, i: usize) -> Option<&mut [Number]> {
        self.data
            .get_mut(*self.offsets.get(i)?..*self.offsets.get(i + 1)?)
    }
}
impl std::ops::Index<usize> for Slots {
    type Output = [Number];
    fn index(&self, i: usize) -> &[Number] {
        self.get(i).unwrap()
    }
}
impl std::ops::IndexMut<usize> for Slots {
    fn index_mut(&mut self, i: usize) -> &mut [Number] {
        self.get_mut(i).unwrap()
    }
}
#[derive(Default)]
pub(super) struct Memory {
    pub slots: Slots,
    scratch: Vec<Number>,
}

fn bits(n: Number) -> u32 {
    match n {
        Int(x) => x as u32,
        Float(x) => x.to_bits(),
    }
}

fn read_project(player: &Random, binding: &Binding, base: usize, index: usize) -> Number {
    if let Some(table) = &binding.table {
        return Int(i32::from(table.get(index).copied().unwrap_or_default()));
    }
    let raw = if index < binding.length.unwrap_or(1) {
        player.project_read(base + index, bits(initial(binding)))
    } else {
        0
    };
    match binding.ty() {
        Type::Int => Int(raw as i32),
        Type::Float => Float(f32::from_bits(raw)),
    }
}

fn initial(b: &Binding) -> Number {
    b.integer.map_or(Float(b.initial), Int)
}

impl Memory {
    pub fn new(node: &Node) -> Self {
        let mut data = Vec::with_capacity(*node.offsets.last().unwrap());
        for (b, pair) in node.program.bindings.iter().zip(node.offsets.windows(2)) {
            data.resize(pair[1], initial(b));
        }
        Self {
            slots: Slots {
                offsets: node.offsets.clone(),
                data,
            },
            scratch: vec![Float(0.0); node.cost.scratch],
        }
    }

    pub fn set_control(&mut self, slot: usize, binding: &Binding, value: f32) {
        self.slots[slot][0] = Number::input(binding.control.as_ref(), value);
    }

    pub fn set_signal(&mut self, slot: usize, sum: f32) {
        self.slots[slot][0] = Float(sum);
    }

    pub fn run(
        &mut self,
        node: &Node,
        frame: &Frame,
        history: &super::History,
        globals: Globals,
        random: &mut Random,
    ) {
        for &(i, kind) in &node.sources {
            let value = match kind {
                Kind::Gate => f32::from(frame.gate),
                Kind::Trigger => f32::from(frame.trigger),
                Kind::Note => frame.note as f32,
                Kind::Velocity => frame.velocity,
                Kind::Transport(slot) => {
                    let word = random.transport_word(slot);
                    if slot < 10 {
                        self.slots[i][0] = Int(word as i32);
                        continue;
                    }
                    f32::from_bits(word)
                }
                Kind::AudioInLeft => frame.audio[0],
                Kind::AudioInRight => frame.audio[1],
                Kind::FxIn(offset) => random.fx_word(offset.into()),
                Kind::LastVoiceLeft => history.voice[0],
                Kind::LastVoiceRight => history.voice[1],
                Kind::LastTrackLeft => history.track[0],
                Kind::LastTrackRight => history.track[1],
                Kind::LastFxLeft => history.fx[0],
                Kind::LastFxRight => history.fx[1],
                Kind::Active | Kind::AudioOutLeft | Kind::AudioOutRight => 0.0,
                _ => unreachable!(),
            };
            // Even normal sources can cancel to a subnormal in a lane sum.
            self.slots[i][0] = node.stored(Float(value));
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(ticket) = &node.native
            && ticket.run(&mut self.slots, globals, random)
        {
            return;
        }
        let ops = &node.program.ops;
        let (values, scratch) = self.scratch.split_at_mut(ops.len());
        let mut pc = 0;
        while pc < ops.len() {
            match ops[pc] {
                Op::Random => values[pc] = Float(random.sample()),
                Op::Read(slot) if node.project[slot.0].is_some() => {
                    values[pc] = read_project(
                        random,
                        &node.program.bindings[slot.0],
                        node.project[slot.0].unwrap(),
                        0,
                    );
                }
                Op::Write(slot, value) if node.project[slot.0].is_some() => {
                    let offset = node.project[slot.0].unwrap();
                    let value = bits(node.stored(values[value.0]));
                    if node.program.bindings[slot.0].is_accum() {
                        random.accum_write(offset, value);
                    } else {
                        random.project_write(offset, value);
                    }
                }
                Op::Index(slot, index) if node.project[slot.0].is_some() => {
                    let Int(i) = values[index.0] else {
                        unreachable!()
                    };
                    values[pc] = read_project(
                        random,
                        &node.program.bindings[slot.0],
                        node.project[slot.0].unwrap(),
                        i as usize,
                    );
                }
                Op::SetIndex(slot, index, value) if node.project[slot.0].is_some() => {
                    let Int(i) = values[index.0] else {
                        unreachable!()
                    };
                    if (i as usize) < node.program.bindings[slot.0].length.unwrap() {
                        random.project_write(
                            node.project[slot.0].unwrap() + i as usize,
                            bits(node.stored(values[value.0])),
                        );
                    }
                }
                Op::Read(slot) => {
                    values[pc] = match node.temporary[slot.0] {
                        Some(i) => values[i],
                        None => self.slots[slot.0][0],
                    }
                }
                Op::Write(slot, value) => match node.temporary[slot.0] {
                    Some(i) => values[i] = values[value.0],
                    None => self.slots[slot.0][0] = node.stored(values[value.0]),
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
                        *cell = node.stored(values[value.0]);
                    }
                }
                Op::If(test) | Op::LoopGuard(test) if values[test.0].truth() => {}
                Op::If(_) | Op::LoopGuard(_) | Op::Else | Op::Loop(_, 0) => {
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
                ref op => values[pc] = eval(op, values, scratch, &node.program, globals),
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
    globals: Globals,
) -> Number {
    match *op {
        Op::Integer(n) => Int(n),
        Op::Literal(x) => Float(x),
        Op::Global(global) => Float(globals.get(global)),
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
                    _ => eval(op, locals, rest, program, globals),
                };
            }
            locals[function.result.0]
        }
        _ => unreachable!("only pure expressions reach eval"),
    }
}
