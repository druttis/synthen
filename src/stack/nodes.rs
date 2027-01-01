//! Lower the verified stack program to typed, node-local operations.
//! Only node IDs and operands that vary across instances reach patch data.
mod address;
mod builtin;
mod countdown;
pub(crate) use countdown::Countdown;
#[cfg(test)]
pub(crate) use countdown::Handler;
pub(super) mod cursor;
mod dead;
mod destinations;
mod lower_vm;
mod reach;
mod vm_program;
pub(super) use reach::reachable;
mod sharing;
mod signal;
mod simplify;
mod streams;
mod stride;
use super::{Number, Patch, links, op::*, x87};
use crate::export::{
    OpcodeOrder,
    asm::{AsmBlock, Policy},
    templates::{Builder, Sink},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

pub(super) const MEMORY: u8 = 128;
// The operand is intrinsic to the generated instruction, never a stream ID.
pub(super) const SPILL: u8 = 250;
pub(super) const RESTORE: u8 = 251;
pub(super) const PICK: u8 = 252;
pub(super) const SWAP: u8 = 253;
pub(super) const FORWARD: u8 = 254;
pub(super) const SKIP: u8 = 255;

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Inst {
    pub op: u8,
    pub arg: u32,
    pub target: usize,
    pub int: bool,
    pub depth: usize,
    pub limit: u32,
    pub table: bool,
    pub array: Option<(usize, usize)>,
    pub stepped: bool,
    pub byte_pointer: bool,
    pub bound: IndexBound,
    pub short_loop_end: Option<usize>,
    pub stride: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum IndexBound {
    #[default]
    Checked,
    UpperOnly,
    Proven,
}

impl Inst {
    pub(super) fn integer_result(&self) -> bool {
        match self.op {
            LT..=OR | TO_INT | ROUND => true,
            TO_FLOAT | SIN | FLOOR | CEIL | FRACT | EXP2 => false,
            _ => self.int,
        }
    }
}

// Every branch joins at a statement boundary with an empty expression stack.
fn decode(patch: &Patch, bytes: &[u8]) -> Vec<Inst> {
    let mut pc = 0;
    let mut starts = Vec::new();
    let mut body = Vec::new();
    let mut types = Vec::new();
    while pc < bytes.len() {
        starts.push(pc);
        let op = bytes[pc];
        let (_, width) = describe(op);
        let args = &bytes[pc + 1..pc + 1 + width];
        pc += 1 + width;
        let mut i = Inst {
            op,
            depth: types.len(),
            ..Default::default()
        };
        match op {
            FX_READ => i.arg = u16::from_le_bytes(args.try_into().unwrap()).into(),
            TRANSPORT => i.arg = args[0].into(),
            PROJECT_LOAD | PROJECT_STORE | PROJECT_INDEX | PROJECT_SET_INDEX => {
                let slot =
                    &patch.project_slots[u16::from_le_bytes(args.try_into().unwrap()) as usize];
                i.arg = slot.offset as u32;
                i.limit = slot.len as u32;
                i.table = slot.table.is_some();
                i.int = slot.integer;
            }
            LOAD | STORE | OUT | INDEX | SET_INDEX | NEXT => i.arg = args[0].into(),
            // Merge short and full literals before grouping shapes. A shared
            // node can receive a different constant form in each instance.
            ZERO | ONE | NCONST => {
                i.op = CONST;
                i.arg = match op {
                    ZERO => 0,
                    ONE => 1f32.to_bits(),
                    _ => (f32::from(args[0] as i8) / 128.).to_bits(),
                };
            }
            CONST | INTEGER => i.arg = u32::from_le_bytes(args.try_into().unwrap()),
            _ => {}
        }
        if op == NEXT {
            i.limit = u32::from_le_bytes(args[1..5].try_into().unwrap());
            i.target = pc - u16::from_le_bytes(args[5..].try_into().unwrap()) as usize;
        } else if matches!(op, JZ | JMP) {
            i.target = pc + u16::from_le_bytes(args.try_into().unwrap()) as usize;
        }
        match op {
            JMP | NEXT => {}
            PROJECT_STORE => {
                types.pop().unwrap();
            }
            PROJECT_SET_INDEX => {
                types.pop().unwrap();
                types.pop().unwrap();
            }
            STORE | OUT | DROP | JZ => i.int = types.pop().unwrap(),
            SET_INDEX => {
                i.int = types.pop().unwrap();
                types.pop().unwrap();
            }
            _ => {
                i.int = match op {
                    PROJECT_LOAD => i.int,
                    PROJECT_INDEX => {
                        types.pop().unwrap();
                        i.int
                    }
                    INTEGER => true,
                    TRANSPORT => i.arg < 10,
                    LOAD => matches!(patch.initial[i.arg as usize], Number::Int(_)),
                    INDEX => {
                        types.pop().unwrap();
                        matches!(patch.arrays[i.arg as usize].1, Number::Int(_))
                    }
                    ADD..=MAX | LT..=NE | AND | OR => {
                        types.pop().unwrap();
                        types.pop().unwrap()
                    }
                    NEG..=EXP2 | NOT | TO_INT | TO_FLOAT | ROUND | CEIL => types.pop().unwrap(),
                    _ => false,
                };
                types.push(i.integer_result());
            }
        }
        body.push(i);
    }
    // A literal RHS can be read by the arithmetic instruction itself.
    // Reclaim the eighth register before planning inter-node stack links.
    // Branches always target statement boundaries, never this operand pair.
    for pc in 1..body.len() {
        if body[pc - 1].op == CONST
            && matches!(body[pc].op, ADD..=DIV)
            && !body[pc].int
            && body[pc].depth == 8
        {
            body[pc - 1].op = MEMORY + body[pc].op;
            body[pc].op = SKIP;
            body[pc].depth -= 1;
        }
    }
    debug_assert!(types.is_empty());
    starts.push(pc);
    for i in &mut body {
        if matches!(i.op, JZ | JMP | NEXT) {
            i.target = starts.binary_search(&i.target).unwrap();
        }
    }
    body
}

/// Facts from the typed, final slot layout. These never enter the exported
/// program. The local offsets must hold for every invocation of a routine.
#[derive(Clone, Default)]
pub(crate) struct SlotFacts {
    pub private: BTreeMap<usize, BTreeSet<i32>>,
    pub zeroed_groups: bool,
}

impl SlotFacts {
    fn owned(
        order: &[(usize, usize)],
        variants: &[Vec<Vec<Inst>>],
        active: &[u8],
        globals: &[u8],
    ) -> Vec<BTreeSet<u32>> {
        // Count distinct calls, not reads. Even unreachable operands count
        // as possible aliases. ACTIVE and Global copies are external users.
        let mut users = [0usize; 256];
        for &slot in active.iter().chain(globals) {
            users[slot as usize] += 1;
        }
        let mut slots: Vec<BTreeSet<u32>> = order
            .iter()
            .map(|&(id, index)| {
                let set: BTreeSet<_> = variants[id][index]
                    .iter()
                    .filter(|i| matches!(i.op, LOAD | STORE | NEXT))
                    .map(|i| i.arg)
                    .collect();
                for &slot in &set {
                    users[slot as usize] += 1;
                }
                set
            })
            .collect();
        for set in &mut slots {
            set.retain(|&slot| users[slot as usize] == 1);
        }
        slots
    }

    // The emitter puts the actual EDX base first, after address packing
    // but before field sorting. Consumers must also check the prologue.
    fn intersect(&mut self, id: usize, slots: &BTreeSet<u32>, args: &[u8]) {
        let mut offsets = BTreeSet::new();
        if let Some(&base) = args.first() {
            for &slot in slots {
                offsets.insert((slot as i32 - i32::from(base)) * 4);
            }
        }
        self.private
            .entry(id)
            .and_modify(|prior| prior.retain(|d| offsets.contains(d)))
            .or_insert(offsets);
    }

    fn record(
        &mut self,
        order: &[(usize, usize)],
        variants: &[Vec<Vec<Inst>>],
        operands: &[Vec<Vec<u8>>],
        active: &[u8],
        globals: &[u8],
    ) {
        let slots = Self::owned(order, variants, active, globals);
        for (&(id, index), set) in order.iter().zip(slots) {
            self.intersect(id, &set, &operands[id][index]);
        }
    }

    fn record_script(
        &mut self,
        id: usize,
        slots: &[BTreeSet<u32>],
        args: &[Vec<u8>],
        body: &AsmBlock,
    ) {
        use crate::export::asm::AsmNode;
        if slots.len() != args.len()
            || body.nodes().iter().any(|node| {
                matches!(node,
                AsmNode::Instruction { mnemonic, .. } if mnemonic.starts_with("syn_history_"))
            })
            || !body.nodes().starts_with(&[
                AsmNode::inst("movzx", ["edx".into(), "byte [esi]".into()]),
                AsmNode::inst("lea", ["edx".into(), "[edi+edx*4]".into()]),
            ])
        {
            return;
        }
        for (set, row) in slots.iter().zip(args) {
            self.intersect(id, set, row);
        }
    }
}

pub(crate) struct Program {
    pub facts: SlotFacts,
    pub countdown: Option<Countdown>,
    // Per layout: prefix byte length including its END and the scalar
    // offsets that the following voice program reads from that prefix.
    pub globals: Vec<(usize, Vec<u8>)>,
    pub patches: Vec<Vec<u8>>,
    pub layouts: Vec<super::export::Layout>,
    pub array_starts: Option<Vec<usize>>,
    pub array_pointer: bool,
    pub lines: Vec<String>,
    pub ids: Vec<usize>,
    pub links: Vec<usize>,
    pub defines: String,
    pub asm: String,
    pub dsp_start: usize,
}

fn opcode(stream: &mut Vec<u8>, id: usize) {
    if id < 255 {
        stream.push(id as u8);
    } else {
        stream.push(255);
        stream.extend((id as u32).to_le_bytes());
    }
}

fn record(out: &mut String, name: &str, id: usize, args: &[u8]) {
    if id >= 255 {
        writeln!(out, "    db 255\n    dd {name}").unwrap();
    } else {
        writeln!(out, "    db {name}").unwrap();
    }
    for line in args.chunks(16) {
        out.push_str("    db ");
        for (i, b) in line.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write!(out, "{b}").unwrap();
        }
        out.push('\n');
    }
}

fn shape(node: &[Inst]) -> Vec<Inst> {
    let mut key = node.to_vec();
    for i in &mut key {
        // Only full-stack helpers need a distinct spill path.
        i.depth = if matches!(i.op, SIN | EXP2 | FRACT) && i.depth == 8 {
            8
        } else {
            0
        };
        // A producer can serve both stack and memory consumers. The
        // per-instance destination is decided only after grouping.
        if i.op == FORWARD {
            i.op = STORE;
        }
        // Stepped offsets and the final stride are intrinsic to the code.
        if !i.stepped {
            i.array = None;
        }
        // A direct address is intrinsic to the routine, like an OUT channel.
        // Its section (target) and slot (arg) must both survive grouping.
        if !matches!(
            i.op,
            OUT | PICK | SPILL | RESTORE | TRANSPORT | PROJECT_LOAD..=PROJECT_SET_INDEX
        ) {
            i.arg = 0;
        }
    }
    key
}

fn alias(label: &str, used: &mut BTreeSet<String>) -> String {
    let mut stem = label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_ascii_uppercase();
    if stem.is_empty() {
        stem = "DSP".into();
    }
    if stem == "NODE" || stem.starts_with("NODE_") {
        stem.insert_str(0, "DSP_");
    }
    let mut name = format!("OP_{stem}");
    let mut suffix = 2;
    while !used.insert(name.clone()) {
        name = format!("OP_{stem}_{suffix}");
        suffix += 1;
    }
    name
}

pub(crate) fn build(
    patches: &[&Patch],
    strategy: crate::export::Strategy,
    precision: crate::export::Precision,
    compact: bool,
    opcode_order: OpcodeOrder,
) -> Result<Program, String> {
    build_with_operands(patches, strategy, precision, compact, opcode_order, false)
}

pub(crate) fn build_with_operands(
    patches: &[&Patch],
    strategy: crate::export::Strategy,
    precision: crate::export::Precision,
    compact: bool,
    opcode_order: OpcodeOrder,
    operands: bool,
) -> Result<Program, String> {
    build_addressed(
        patches,
        strategy,
        precision,
        compact,
        opcode_order,
        operands,
        Encoding {
            globals: true,
            compact_choices: true,
            sort_fields: false,
            align_slots: false,
            cursor: false,
            arrays: Arrays::default(),
        },
    )
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Arrays {
    #[default]
    Original,
    Pointer,
    Short,
    Combined,
}

#[derive(Clone, Copy)]
pub(crate) struct Encoding {
    pub arrays: Arrays,
    pub globals: bool,
    pub compact_choices: bool,
    pub sort_fields: bool,
    pub align_slots: bool,
    pub cursor: bool,
}

pub(crate) fn build_addressed(
    patches: &[&Patch],
    strategy: crate::export::Strategy,
    precision: crate::export::Precision,
    compact: bool,
    opcode_order: OpcodeOrder,
    operands: bool,
    encoding: Encoding,
) -> Result<Program, String> {
    let build_layout = |destinations| {
        build_layout(
            patches,
            strategy,
            precision,
            compact,
            opcode_order,
            operands,
            destinations,
            encoding,
        )
    };
    let original = match build_layout(false) {
        Ok(program) => program,
        Err(reason) if strategy == crate::export::Strategy::StackIr => {
            let mut reference = build_with_operands(
                patches,
                crate::export::Strategy::Specialized,
                precision,
                compact,
                opcode_order,
                operands,
            )?;
            writeln!(reference.defines, "; stack-ir: fallback ({reason})").unwrap();
            return Ok(reference);
        }
        Err(e) => return Err(e),
    };
    let bytes = |p: &Program| p.patches.iter().map(Vec::len).sum::<usize>();
    // Count actual stored operands after grouping, column reuse, base
    // selection and stream sharing. A saving at the reader may cost a
    // new address at the writer.
    if patches.iter().any(|p| !p.outputs.is_empty())
        && let Ok(mut trial) = build_layout(true)
        && bytes(&trial) < bytes(&original)
    {
        let saved = bytes(&original) - bytes(&trial);
        if let Some(plan) = &mut trial.countdown {
            plan.saved = saved;
        } else {
            writeln!(trial.defines, "; destination layout saved: {saved}").unwrap();
        }
        return Ok(trial);
    }
    Ok(original)
}

fn build_layout(
    patches: &[&Patch],
    strategy: crate::export::Strategy,
    precision: crate::export::Precision,
    compact: bool,
    opcode_order: OpcodeOrder,
    operands: bool,
    destinations: bool,
    encoding: Encoding,
) -> Result<Program, String> {
    let swap = strategy == crate::export::Strategy::StackSwap;
    let countdown = strategy == crate::export::Strategy::Countdown;
    let vm = countdown || strategy == crate::export::Strategy::Vm;
    let stack_ir = vm || strategy == crate::export::Strategy::StackIr;
    let strategy = if swap || stack_ir {
        crate::export::Strategy::Specialized
    } else {
        strategy
    };
    let mut groups = BTreeMap::new();
    let mut types = Vec::new();
    let mut isolated = Vec::new();
    let mut dedicated_routines = Vec::new();
    let mut labels = Vec::new();
    let mut variants: Vec<Vec<Vec<Inst>>> = Vec::new();
    let mut calls = Vec::new();
    let mut layouts = Vec::new();
    let mut globals = Vec::new();
    let mut batches = Vec::new();
    let mut stepping = operands.then(stride::Plan::default);
    for &patch in patches {
        let mut start = 0;
        let mut batch = sharing::Bodies::default();
        for (index, (end, label)) in patch.bodies.iter().enumerate() {
            let route = *patch
                .routing_ends
                .get(index)
                .ok_or("Missing routing boundary")?;
            if !(start..=*end).contains(&route) {
                return Err("Invalid routing boundary".into());
            }
            // Self-feedback snapshots and fan-in sums run before DSP. They
            // belong to this invocation, not to the shared definition.
            if route > start {
                batch.nodes.push(decode(patch, &patch.code[start..route]));
                batch.names.push((None, None));
            }
            if *end > route {
                let program = patch
                    .identities
                    .get(index)
                    .ok_or("Missing node definition")?;
                let type_id = patch.type_ids.get(index).and_then(Option::as_deref);
                let identity = (type_id, program);
                let owner = types
                    .iter()
                    .position(|p| *p == identity)
                    .unwrap_or_else(|| {
                        use crate::dsp::Kind;
                        isolated.push(
                            type_id.is_some()
                                || program.bindings.iter().any(|b| b.kind == Kind::Parameter),
                        );
                        types.push(identity);
                        types.len() - 1
                    });
                batch.nodes.push(decode(patch, &patch.code[route..*end]));
                batch.names.push((label.as_deref(), Some(owner)));
            }
            if index < patch.global_nodes {
                batch.prefix = batch.nodes.len();
            }
            start = *end;
        }
        debug_assert_eq!(start + 1, patch.code.len());
        batches.push(batch);
    }
    let spills = if stack_ir {
        if !countdown && precision != crate::export::Precision::Float32 {
            return Err("requires Float32".into());
        }
        // The emitter applies the selected precision after local promotion.
        signal::lower(patches, &mut batches, operands, countdown)?
    } else {
        sharing::uniform(patches, &mut batches, precision, swap, operands)?
    };
    if vm {
        for batch in &mut batches {
            vm_program::join_routes(batch);
        }
    }
    let placement = destinations.then(|| destinations::place(patches, &batches, types.len()));
    let preferred = encoding
        .align_slots
        .then(|| address::priorities(patches, &batches));
    for (idx, (patch, batch)) in patches.iter().zip(&mut batches).enumerate() {
        let nodes = &mut batch.nodes;
        let mut used = vec![false; patch.slots()];
        for &id in patch.active_slots.iter().chain(&patch.global_slots) {
            used[id as usize] = true;
        }
        for i in nodes
            .iter()
            .flatten()
            .filter(|i| matches!(i.op, LOAD | STORE | NEXT))
        {
            used[i.arg as usize] = true;
        }
        // Use the same permutation for all references and initial values.
        // Leave unowned routing slots at the end, in allocation order.
        let mut order = Vec::new();
        let mut remap = vec![0u32; patch.slots()];
        let blocks = placement
            .as_ref()
            .map_or(&patch.private_slots, |layouts| &layouts[idx]);
        for slot in blocks
            .iter()
            .flatten()
            .copied()
            .chain((0..patch.slots()).map(|i| i as u8))
        {
            let index = slot as usize;
            if std::mem::take(&mut used[index]) {
                order.push(slot);
            }
        }
        if let Some(preferred) = &preferred {
            address::reorder(&mut order, &preferred[idx], blocks);
        }
        for (position, &slot) in order.iter().enumerate() {
            remap[slot as usize] = position as u32;
        }
        for i in nodes
            .iter_mut()
            .flatten()
            .filter(|i| matches!(i.op, LOAD | STORE | NEXT))
        {
            i.arg = remap[i.arg as usize];
        }
        let active: Vec<u8> = patch
            .active_slots
            .iter()
            .map(|&s| remap[s as usize] as u8)
            .collect();
        let layout = patch.layout(&order);
        let slots: Vec<u8> = patch
            .global_slots
            .iter()
            .map(|&s| remap[s as usize] as u8)
            .collect();
        globals.push((batch.prefix, slots));
        for i in nodes
            .iter_mut()
            .flatten()
            .filter(|i| matches!(i.op, INDEX | SET_INDEX))
        {
            let (start, len, _) = layout.arrays[i.arg as usize];
            i.array = Some((start, len));
        }
        if let Some(plan) = &mut stepping
            && (patch.global_arrays != 0
                || !plan.record(
                    nodes,
                    &layout,
                    batch.prefix,
                    batch.names.iter().map(|&(_, id)| id.map(|i| types[i].1)),
                ))
        {
            stepping = None;
        }
        layouts.push(layout);
        calls.push((Vec::new(), batch.links, active));
    }
    // Commit the addressing mode only once every patch has passed.
    let stepping = stepping.filter(|plan| plan.stride != 0);
    let array_pointer = matches!(encoding.arrays, Arrays::Pointer | Arrays::Combined);
    if encoding.arrays != Arrays::Original {
        let plan = stepping
            .as_ref()
            .ok_or("Requires uniform local array groups")?;
        if !countdown
            || precision != crate::export::Precision::Extended
            || plan.stride > u32::MAX as usize / 4
        {
            return Err("Unsupported array cursor".into());
        }
        if matches!(encoding.arrays, Arrays::Short | Arrays::Combined) {
            for (layout, batch) in layouts.iter_mut().zip(&mut batches) {
                plan.short_first(layout, &mut batch.nodes)
                    .ok_or("Unsafe array permutation")?;
            }
        }
    }
    let mut definitions = vec![None; types.len()];
    for (batch, (order, _, _)) in batches.into_iter().zip(&mut calls) {
        for (mut node, (name, owner)) in batch.nodes.into_iter().zip(batch.names) {
            if let Some(plan) = &stepping {
                plan.apply(&mut node, array_pointer);
            }
            let key = shape(&node);
            // §29 allows distinct editor types to reuse identical compiled
            // code. Their specialization and consistency checks stay separate.
            let dedicated = owner
                .filter(|&id| isolated[id])
                .map(|id| types.iter().position(|p| p.1 == types[id].1).unwrap());
            let id = *groups
                .entry((owner.is_none(), dedicated, key))
                .or_insert_with(|| {
                    dedicated_routines.push(owner.is_none() || dedicated.is_some());
                    labels.push(None);
                    variants.push(Vec::new());
                    variants.len() - 1
                });
            if let Some(owner) = owner
                && *definitions[owner].get_or_insert(id) != id
            {
                return Err(format!("Inconsistent DSP layout for definition {owner}"));
            }
            labels[id] = labels[id].or(name);
            order.push((id, variants[id].len()));
            variants[id].push(node);
        }
    }
    let active = patches.iter().any(|p| !p.active_slots.is_empty());
    if countdown && precision == crate::export::Precision::Extended {
        x87::bounds::fold_table_guards(&mut variants, &calls, &globals, patches);
        x87::loops::mark(&mut variants, &calls, &globals);
    }
    let private = encoding
        .cursor
        .then(|| cursor::plan(&variants, &calls, &layouts, &globals));
    // Fixed VM operations still reference scalar slots. Account for them
    // before selection and keep each surviving script's original row order.
    let mut owned = (encoding.arrays == Arrays::Combined).then(|| {
        let mut rows: Vec<_> = variants
            .iter()
            .map(|v| vec![BTreeSet::new(); v.len()])
            .collect();
        for ((order, _, active), (_, global)) in calls.iter().zip(&globals) {
            let slots = SlotFacts::owned(order, &variants, active, global);
            for (&(id, index), set) in order.iter().zip(slots) {
                rows[id][index] = set;
            }
        }
        rows
    });
    let program =
        vm_program::Program::select(vm, &mut variants, &mut labels, &mut dedicated_routines);
    if let Some(rows) = &mut owned {
        let mut calls = program.calls.iter();
        rows.retain(|_| matches!(calls.next(), Some(vm_program::Call::Dynamic(_))));
    }
    let mut history = vec![None; variants.len()];
    if let Some(private) = private {
        for (pair, call) in private.into_iter().zip(&program.calls) {
            if let vm_program::Call::Dynamic(id) = call {
                history[*id] = pair;
            }
        }
    }
    let mut plan = sharing::Plan::new(&variants, &dedicated_routines, strategy);
    let mut pool = x87::Pool {
        align_slots: encoding.align_slots,
        preserve_literals: !encoding.compact_choices,
        countdown,
        precision,
        compact,
        operands,
        ..Default::default()
    };
    let mut dsp = String::new();
    let mut bodies = Vec::new();
    let mut facts = SlotFacts::default();
    let mut args = if countdown {
        // Specialized families have exactly one body per dynamic definition.
        debug_assert!(plan.entries.iter().copied().eq(0..variants.len()));
        variants
            .iter()
            .zip(history)
            .enumerate()
            .map(|(id, (instances, pair))| {
                let mut body = crate::export::asm::AsmBlock::new(crate::export::asm::Policy::Full);
                let mut args = x87::emit_structured(&mut body, instances, &mut pool, pair);
                if let Some(rows) = &owned {
                    facts.record_script(id, &rows[id], &args, &body);
                }
                if encoding.sort_fields && precision == crate::export::Precision::Extended {
                    body.sort_byte_fields(&mut args);
                }
                if encoding.compact_choices && precision == crate::export::Precision::Extended {
                    body.encode_choices(&mut args);
                }
                bodies.push(body);
                args
            })
            .collect()
    } else {
        plan.emit(&mut dsp, &variants, &mut pool)
    };
    if encoding.cursor && !cursor::validate(&bodies, pool.normalized_reads) {
        return Err("No isolated state with a shared mirror base".into());
    }
    let first_fixed = plan.entries.len();
    let fixed = &program.ops;
    plan.entries
        .extend(variants.len()..variants.len() + fixed.len());
    if !countdown {
        for (offset, op) in fixed.iter().enumerate() {
            if fixed.iter().any(|store| store.pair() == Some(*op)) {
                continue;
            }
            writeln!(dsp, "\nnode_{}:", variants.len() + offset).unwrap();
            if let Some(add) = op.pair()
                && let Some(index) = fixed.iter().position(|o| *o == add)
            {
                op.emit_pair(
                    &mut dsp,
                    &format!("node_{}", variants.len() + index),
                    precision,
                );
            } else {
                op.emit(&mut dsp, precision);
            }
            dsp.push_str("    jmp vm_next\n");
        }
    }
    if stack_ir && !vm {
        // stride::Plan has already proved disjoint groups and excluded
        // shared arrays. Reject nonzero initializers in any array.
        facts.zeroed_groups = stepping.is_some()
            && layouts.iter().all(|layout| {
                layout.arrays.iter().map(|a| a.0).min().is_none_or(|first| {
                    layout
                        .fills
                        .iter()
                        .all(|&(start, len, _)| start + len <= first)
                })
            });
        for ((order, _, active), (_, slots)) in calls.iter().zip(&globals) {
            facts.record(order, &variants, &args, active, slots);
        }
    }
    // Keep instructions and their operands separate until after stream sharing.
    // IDs here are logical identities, not the byte values in the export.
    let active_id = plan.entries.len() + 1;
    let mut streams = streams::Streams::default();
    let mut ids = Vec::new();
    let mut links = Vec::new();
    for ((order, count, active), &(prefix, _)) in calls.into_iter().zip(&globals) {
        let mut instructions = Vec::new();
        for (pos, (id, index)) in order.into_iter().enumerate() {
            match &program.calls[id] {
                vm_program::Call::Dynamic(id) => {
                    instructions.push((
                        plan.dispatch[*id] + 1,
                        std::mem::take(&mut args[*id][index]),
                    ));
                }
                vm_program::Call::Fixed(rows) => {
                    for (op, operands) in &rows[index] {
                        let offset = program.ops.iter().position(|o| o == op).unwrap();
                        instructions.push((first_fixed + 1 + offset, operands.clone()));
                    }
                }
            }
            if pos + 1 == prefix {
                instructions.push((0, vec![]));
            }
        }
        if !active.is_empty() {
            let mut slots = vec![(active.len() - 1) as u8];
            slots.extend(active);
            instructions.push((active_id, slots));
        }
        instructions.push((0, vec![]));
        let id = streams.intern(instructions);
        if id == links.len() {
            links.push(count);
        }
        ids.push(id);
    }
    let mut mapping = streams.mapping(active_id + usize::from(active), opcode_order);
    if countdown {
        mapping.countdown();
    }
    let mut flags = AsmBlock::new(Policy::Frozen);
    let mut flag_builder = Builder::new(&mut flags);
    let mut diagnostic_defs = String::new();
    let defines: &mut dyn Sink = if countdown {
        &mut flag_builder
    } else {
        &mut diagnostic_defs
    };
    if !countdown {
        writeln!(defines, "%define OP_END {}", mapping.ids[0]).unwrap();
        if vm {
            writeln!(defines, "; vm builtins: {}", program.ops.len()).unwrap();
        } else if stack_ir {
            defines.push_str("; stack-ir: active\n");
        }
    }
    let mut used = BTreeSet::from(["OP_END".into(), "OP_ACTIVE".into()]);
    used.extend(program.ops.iter().map(|op| format!("OP_{}", op.name())));
    let mut aliases = vec!["OP_END".to_owned()];
    for (id, &entry) in plan.entries.iter().enumerate() {
        if id >= first_fixed {
            let name = format!("OP_{}", program.ops[id - first_fixed].name());
            if !countdown {
                writeln!(defines, "%define {name} {}", mapping.ids[id + 1]).unwrap();
            }
            aliases.push(name);
            continue;
        }
        let label = labels[entry];
        if !countdown {
            writeln!(defines, "%define OP_NODE_{id} {}", mapping.ids[id + 1]).unwrap();
        }
        aliases.push(if let Some(label) = label {
            let name = alias(label, &mut used);
            if !countdown {
                writeln!(defines, "%define {name} OP_NODE_{id}").unwrap();
            }
            name
        } else {
            format!("OP_NODE_{id}")
        });
    }
    if active {
        if !countdown {
            writeln!(defines, "%define OP_ACTIVE {}", mapping.ids[active_id]).unwrap();
        }
        aliases.push("OP_ACTIVE".to_owned());
    }
    let mut asm = String::new();
    if !countdown {
        asm = mapping.table(&plan.entries);
        asm.push_str("node_end:\n    ret\nvm_run:\n    mov ebx, vm_tmp\nvm_next:\n    movzx eax, byte [esi]\n    inc esi\n");
        if plan.entries.len() + usize::from(active) >= 255 {
            asm.push_str("    cmp al, 255\n    jne .dispatch\n    lodsd\n.dispatch:\n");
        }
        asm.push_str("    jmp [node_table + eax*4]\n");
        if active {
            asm.push_str(
                "node_active:
    movzx ecx, byte [esi]
    inc esi
    inc ecx
    xor edx, edx
.collect:
    movzx eax, byte [esi]
    inc esi
    or edx, [edi + eax*4]
    loop .collect
    add edx, edx
    setnz cl
    mov [frame_active], ecx
    jmp vm_next\n",
            );
        }
    }
    if precision == crate::export::Precision::Extended {
        defines.push_str("%define EXTENDED_PRECISION 1\n");
        if variants.iter().any(|v| v[0].iter().any(|i| i.op == ROUND)) {
            defines.push_str("%define USE_NEAREST 1\n");
        }
    }
    if variants
        .iter()
        .any(|v| v[0].iter().any(|i| i.op == DIV && i.int))
    {
        defines.push_str("%define USE_TRUNC_CW 1\n");
    }
    let truth_call = crate::export::asm::AsmNode::inst("call", ["vm_truth".into()]);
    if bodies.iter().any(|b| b.nodes().contains(&truth_call)) || dsp.contains("    call vm_truth\n")
    {
        defines.push_str("%define USE_TRUTH 1\n");
    }
    for op in [SIN, EXP2, FRACT] {
        if variants
            .iter()
            .any(|v| v[0].iter().any(|i| i.op == op && i.depth == 8))
        {
            writeln!(defines, "%define FULL_{} 1", describe(op).0).unwrap();
        }
    }
    let dsp_start = asm.len();
    asm.push_str(&dsp);
    if array_pointer && pool.needs_descriptors {
        return Err("Array pointer conflicts with descriptors".into());
    }
    if !pool.needs_descriptors {
        for layout in &mut layouts {
            layout.arrays.clear();
        }
    }
    if pool.normalized_reads > 0 {
        defines.push_str("%define USE_SCALE 1\n");
    }
    if pool.normalized_reads > 1 {
        defines.push_str("%define USE_NORMALIZED 1\n");
    }
    // EBX already points at the player's scratch qword. Put literals on
    // either side for short offsets (up to 62 words, or 60 with random).
    let mut constants = AsmBlock::new(Policy::Frozen);
    let mut literal_builder = Builder::new(&mut constants);
    let mut diagnostic_literals = String::new();
    let literals: &mut dyn Sink = if countdown {
        &mut literal_builder
    } else {
        &mut diagnostic_literals
    };
    if spills > 0 {
        writeln!(defines, "%define EXPR_SPILLS {spills}").unwrap();
        literals.push_str("section .bss\nvm_expr: rest EXPR_SPILLS\nalignb 4\n");
    }
    let random = variants.iter().any(|v| v[0].iter().any(|i| i.op == RANDOM));
    if random {
        defines.push_str("%define USE_RANDOM 1\n");
    }
    // The startup copy costs 15 bytes. Eight direct frame accesses save
    // at least 16, before counting any project slots.
    let mirror = (encoding.globals
        && countdown
        && precision == crate::export::Precision::Extended
        && pool.constants.len() <= 32
        && bodies.iter().map(AsmBlock::global_uses).sum::<usize>() >= 8)
        .then_some(pool.constants.len());
    if mirror.is_some() {
        if random {
            defines.push_str("%define RNG_BSS 1\n");
        }
        literals.push_str("section .data\nvm_literal_source:\n");
    } else if pool.constants.is_empty() && random {
        defines.push_str("%define RNG_BSS 1\n");
        literals.push_str("section .bss\nvm_tmp: resq 2\nsection .data\n");
    } else if pool.constants.is_empty() {
        literals.push_str("section .bss\nvm_tmp: resq 1\nsection .data\n");
    } else {
        literals.push_str("section .data\n");
    }
    // The compact player can share the exact 1.0 bits with exp2, even
    // if the original dword was emitted for an integer read. The mirror
    // is initialized before dispatch and EBX always addresses vm_tmp.
    if countdown && let Some(id) = pool.constants.get(&1.0f32.to_bits()) {
        writeln!(
            defines,
            "%ifdef MONO_STRIDE\n%define vm_one ebx+literal_{id}-vm_tmp\n%endif"
        )
        .unwrap();
    }
    let mut sorted: Vec<_> = pool.constants.into_iter().collect();
    sorted.sort_unstable_by_key(|&(_, id)| id);
    let pivot = (sorted.len() / 2).min(32);

    for (bits, id) in sorted {
        if mirror.is_some() {
            writeln!(literals, "    dd 0x{bits:08x}").unwrap();
            continue;
        }
        if id == pivot {
            literals.push_str("vm_tmp: dq 0\n");
            if random {
                literals.push_str("    dd 0, 0x38000000 ; RNG state and scale\n");
            }
        }
        writeln!(literals, "literal_{id}: dd 0x{bits:08x}").unwrap();
    }
    drop(flag_builder);
    drop(literal_builder);
    let mut literals = diagnostic_literals;
    let defines = diagnostic_defs;
    let dsp_start = literals.len() + dsp_start;
    literals.push_str(&asm);
    let asm = literals;
    let rows = streams.ordered();
    let mut program = Program {
        countdown: None,
        facts,
        globals: Vec::new(),
        patches: Vec::new(),
        layouts,
        array_pointer,
        array_starts: stepping.map(|plan| plan.starts),
        lines: Vec::new(),
        ids,
        links,
        defines,
        asm,
        dsp_start,
    };
    let mut prefixes = Vec::new();
    for instructions in &rows {
        let (data, lines, prefix) = mapping.encode(instructions, &aliases, !countdown);
        program.patches.push(data);
        program.lines.push(lines);
        prefixes.push(prefix);
    }
    for (&id, (_, slots)) in program.ids.iter().zip(globals) {
        program.globals.push((prefixes[id], slots));
    }
    if countdown {
        program.countdown = Some(Countdown::new(
            rows, aliases, bodies, fixed, active, flags, constants, precision, mirror,
        ));
    } else {
        mapping.report(
            &mut program.defines,
            program.patches.iter().map(Vec::len).sum(),
        );
    }
    Ok(program)
}

// SPEC.md §35.4 – Livslängd över nodgränser, §35.7 – Exportlokala opkoder och packning
#[test]
fn shared_routines_must_agree_on_pick_depth() {
    let pick = |arg| Inst {
        op: PICK,
        arg,
        ..Default::default()
    };
    assert_ne!(shape(&[pick(0)]), shape(&[pick(1)]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        export::{Precision, Strategy},
        vm::Graph,
    };

    // SPEC.md §110 – Transport och låtkonstanter
    #[test]
    fn transport_addresses_and_types_survive_shared_lowering() {
        let a =
            Patch::compile_node("audioout l,r; l=$sample-16777216; r=$rowphase;", 48000).unwrap();
        let b = Patch::compile_node("audioout l,r; l=$line-16777216; r=$progress;", 48000).unwrap();
        assert_eq!(a.transport_mask(), (1 << 5) | (1 << 11));
        assert_eq!(b.transport_mask(), (1 << 9) | (1 << 13));
        let mut state = crate::random::PlayerState::default();
        state.set_transport_row(4, 2, 64, 16777218, 127, 0, 16777216, 16777218);
        state.set_transport_sample(16777217, 48000);
        assert_eq!(
            a.pooled_voice()
                .process_with_random(&mut Default::default(), &mut state),
            [1., 0.5]
        );
        let program = compiled(&[&a, &b], Strategy::Shared, true);
        for (ins, slot) in [("fild", 5), ("fild", 9), ("fld", 11), ("fld", 13)] {
            assert!(
                program
                    .asm
                    .contains(&format!("{ins} dword [transport_{slot}]"))
            );
        }
    }

    fn compiled(patches: &[&Patch], strategy: Strategy, operands: bool) -> Program {
        build_with_operands(
            patches,
            strategy,
            Precision::Float32,
            true,
            OpcodeOrder::Original,
            operands,
        )
        .unwrap()
    }

    // SPEC.md §68.5 – Integration och verifiering
    #[test]
    fn private_offsets_exclude_other_calls_active_and_global_in_every_instance() {
        let op = |arg| Inst {
            op: LOAD,
            arg,
            ..Default::default()
        };
        let mut facts = SlotFacts::default();
        let variants = vec![
            vec![vec![op(2), op(3), op(4), op(5), op(6), op(2)]],
            vec![vec![op(4)]],
        ];
        let operands = vec![vec![vec![3]], vec![vec![4]]];
        let order = [(0, 0), (1, 0)];
        facts.record(&order, &variants, &operands, &[5], &[6]);
        assert_eq!(facts.private[&0], BTreeSet::from([-4, 0]));
        facts.record(&order, &variants, &operands, &[2, 5], &[6]);
        assert_eq!(facts.private[&0], BTreeSet::from([0]));
    }

    // SPEC.md §129 – Temporära värden i DSP-loopar
    #[test]
    fn script_ownership_includes_vm_routes_and_all_loop_instances() {
        let word = |op, arg| Inst {
            op,
            arg,
            ..Default::default()
        };
        let script = |n| {
            vec![
                word(STORE, n),
                word(NEXT, n),
                word(LOAD, n + 1),
                word(LOAD, n + 2),
                word(STORE, n + 3),
                word(LOAD, n + 4),
                word(LOAD, n + 5),
            ]
        };
        let variants = vec![
            vec![vec![word(LOAD, 14)]],
            vec![script(2), script(13)],
            vec![vec![word(NEXT, 7)]],
        ];
        // Only the second instance feeds a VM reader. The first one's
        // +2 and +3 words are exported to ACTIVE and Global respectively,
        // and a different loop advances its +5 word.
        let order = [(1, 0), (1, 1), (0, 0), (2, 0)];
        let slots = SlotFacts::owned(&order, &variants, &[4], &[5]);
        let mut facts = SlotFacts::default();
        let mut body = AsmBlock::new(Policy::Full);
        let args = [vec![3, 0], vec![14, 1]];
        facts.record_script(0, &slots[..2], &args, &body);
        assert!(facts.private.is_empty());
        body.inst("movzx", ["edx".into(), "byte [esi]".into()]);
        body.inst("lea", ["edx".into(), "[edi+edx*4]".into()]);
        facts.record_script(0, &slots[..2], &args, &body);
        assert_eq!(facts.private[&0], BTreeSet::from([-4, 12]));
        facts.record_script(1, &slots[..2], &args[..1], &body);
        assert!(!facts.private.contains_key(&1));
        body.inst("syn_history_load", ["1".into()]);
        facts.record_script(2, &slots[..2], &args, &body);
        assert!(!facts.private.contains_key(&2));
    }

    // SPEC.md §52.1 – Definition och räckvidd
    #[test]
    fn distinct_ids_can_still_reuse_identical_machine_code() {
        let make = |key: &str| {
            let mut patch = Patch::compile_node("vin v; audioout l,r; l=v; r=l;", 48000).unwrap();
            patch.type_ids = vec![Some(key.to_owned())];
            patch
        };
        let original = make("original");
        let other = make("other");
        for strategy in [
            Strategy::Specialized,
            Strategy::Shared,
            Strategy::Hybrid,
            Strategy::StackSwap,
        ] {
            let song = compiled(&[&original, &original, &other], strategy, false);
            assert_eq!(song.defines.matches("%define OP_NODE_").count(), 1);
            assert_eq!(song.ids[0], song.ids[1]);
            assert_eq!(song.ids[1], song.ids[2]);
            assert!(!song.asm.contains("tail_"));
        }
    }

    // SPEC.md §52.3 – Kod och bindningar
    #[test]
    fn routing_is_separate_and_conflicting_links_keep_one_consumer() {
        fn graph(sources: &[&str]) -> Patch {
            let mut graph = Graph::default();
            let sink = graph.add("in x; audioout l,r; l=sin(x); r=l;").unwrap();
            for source in sources {
                let id = graph.add(source).unwrap();
                graph.connect(id, "y", sink, "x").unwrap();
            }
            Patch::compile_graph(graph, 48000).unwrap()
        }
        let signal = "vin v; out y; y=v;";
        let single = graph(&[signal]);
        let summed = graph(&[signal, signal]);
        let conditional = graph(&["vin v; out y; if v > 0 { y = v; }"]);
        for operands in [false, true] {
            let linked = compiled(&[&single, &single], Strategy::Specialized, operands);
            assert_eq!(linked.links, [1]);
            let song = compiled(
                &[&single, &summed, &conditional],
                Strategy::Specialized,
                operands,
            );
            assert_eq!(song.asm.matches("    call vm_sin\n").count(), 1);
            assert_eq!(song.defines.matches("%define OP_NODE_").count(), 4);
            assert!(song.asm.contains("faddp st1, st0"));
            assert!(!song.asm.contains("tail_"));
        }
    }
}
