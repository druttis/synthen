//! Lower the verified stack program to typed, node-local operations.
//! Only node IDs and operands that vary across instances reach patch data.
mod sharing;
mod streams;
use super::{Number, Patch, links, op::*, x87};
use crate::export::OpcodeOrder;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

pub(super) const MEMORY: u8 = 128;
// The operand is intrinsic to the generated instruction, never a stream ID.
pub(super) const PICK: u8 = 252;
pub(super) const DIRECT: u8 = 253;
pub(super) const FORWARD: u8 = 254;
pub(super) const SKIP: u8 = 255;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SignalSource {
    /// Publishing section and its scalar slot before layout compaction.
    Direct(usize, usize),
    Constant(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PhaseStore {
    Reset,
    Advance,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Inst {
    pub op: u8,
    pub arg: u32,
    pub target: usize,
    pub int: bool,
    pub depth: usize,
    pub limit: u32,
    pub array: Option<(usize, usize)>,
    pub phase_store: Option<PhaseStore>,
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
            PROJECT_LOAD | PROJECT_STORE | PROJECT_INDEX | PROJECT_SET_INDEX => {
                let slot =
                    patch.project_slots[u16::from_le_bytes(args.try_into().unwrap()) as usize];
                i.arg = slot.offset as u32;
                i.limit = slot.len as u32;
                i.int = slot.integer;
            }
            LOAD | STORE | OUT | INDEX | SET_INDEX | NEXT => i.arg = args[0].into(),
            PUSH => {
                i.op = CONST;
                i.arg = (args[0] as f32 / 128.).to_bits();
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
                    LOAD => matches!(patch.initial[i.arg as usize], Number::Int(_)),
                    INDEX => {
                        types.pop().unwrap();
                        matches!(patch.arrays[i.arg as usize].1, Number::Int(_))
                    }
                    ADD..=MAX | PHASE_ADD | LT..=NE | AND | OR => {
                        types.pop().unwrap();
                        types.pop().unwrap()
                    }
                    NEG..=EXP2 | PHASE_FLOAT..=PHASE_TRI | AFRACT | NOT | TO_INT | TO_FLOAT => {
                        types.pop().unwrap()
                    }
                    _ => false,
                };
                types.push(match op {
                    LT..=OR | TO_INT => true,
                    PHASE_FLOAT..=PHASE_TRI | TO_FLOAT | SIN | FLOOR | FRACT | AFRACT | EXP2 => {
                        false
                    }
                    _ => i.int,
                });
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

pub(crate) struct Program {
    // Per layout: prefix byte length including its END and the scalar
    // offsets that the following voice program reads from that prefix.
    pub globals: Vec<(usize, Vec<u8>)>,
    pub patches: Vec<Vec<u8>>,
    pub layouts: Vec<super::export::Layout>,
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

// Before stack linking, fuse p = phaseadd(p, delta) or phaseadd(0, delta).
// Only take a single, isolated statement. The RHS cannot write p, and
// the original delta evaluation (including random draws) stays in place.
fn fuse_phase_stores(body: &mut [Inst]) {
    let mut start = 0;
    for pc in 0..body.len() {
        if body[pc].depth == 0 {
            start = pc;
        }
        if body[pc].op != STORE
            || !body[pc].int
            || body[pc].depth != 1
            || pc < start + 3
            || body[pc - 1].op != PHASE_ADD
            || body[start + 1].depth != 1
            || body[start + 2..pc].iter().any(|i| i.depth < 2)
        {
            continue;
        }
        let mode = match body[start].op {
            INTEGER if body[start].arg == 0 => PhaseStore::Reset,
            LOAD if body[start].int && body[start].arg == body[pc].arg => PhaseStore::Advance,
            _ => continue,
        };
        body[start].op = SKIP;
        body[pc - 1].op = SKIP;
        // The base phase never enters the FPU. The store now consumes
        // delta directly, leaving one more register for a linked producer.
        for inst in &mut body[start + 1..pc] {
            inst.depth -= 1;
        }
        body[pc].phase_store = Some(mode);
    }
}

fn shape(node: &[Inst]) -> Vec<Inst> {
    let mut key = node.to_vec();
    for i in &mut key {
        // Only full-stack transcendentals need a distinct spill path.
        i.depth = if matches!(i.op, SIN | EXP2) && i.depth == 8 {
            8
        } else {
            0
        };
        // A producer can serve both stack and memory consumers. The
        // per-instance destination is decided only after grouping.
        if i.op == FORWARD {
            i.op = STORE;
        }
        i.array = None; // Layout is an operand, not part of the node shape.
        // A direct address is intrinsic to the routine, like an OUT channel.
        // Its section (target) and slot (arg) must both survive grouping.
        if !matches!(i.op, OUT | PICK | DIRECT | PROJECT_LOAD..=PROJECT_SET_INDEX) {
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
    order: OpcodeOrder,
) -> Program {
    lower(patches, strategy, precision, None, true, order)
}

type Bindings = BTreeMap<(usize, usize), SignalSource>;

pub(crate) fn build_compact(
    patches: &[&Patch],
    strategy: crate::export::Strategy,
    precision: crate::export::Precision,
    bindings: &Bindings,
    retain_inputs: bool,
    order: OpcodeOrder,
) -> Program {
    lower(
        patches,
        strategy,
        precision,
        Some(bindings),
        retain_inputs,
        order,
    )
}

fn lower(
    patches: &[&Patch],
    strategy: crate::export::Strategy,
    precision: crate::export::Precision,
    bindings: Option<&Bindings>,
    retain_inputs: bool,
    opcode_order: OpcodeOrder,
) -> Program {
    let mut groups = BTreeMap::new();
    let mut types = Vec::new();
    let mut pending = Vec::new();
    let mut first_shapes = Vec::new();
    let mut isolated = Vec::new();
    let mut owners = Vec::new();
    let mut labels = Vec::new();
    let mut variants: Vec<Vec<Vec<Inst>>> = Vec::new();
    let mut calls = Vec::new();
    let mut layouts = Vec::new();
    let mut globals = Vec::new();
    for (patch_id, &patch) in patches.iter().enumerate() {
        let mut start = 0;
        let mut nodes = Vec::new();
        let mut names = Vec::new();
        let mut prefix = 0;
        for (index, (end, label)) in patch.bodies.iter().enumerate() {
            // Include the node's input summation and feedback snapshots.
            if *end > start {
                prefix += usize::from(index < patch.global_nodes);
                nodes.push(decode(patch, &patch.code[start..*end]));
                let owner = patch.identities.get(index).map(|program| {
                    types.iter().position(|p| *p == program).unwrap_or_else(|| {
                        use crate::dsp::Kind;
                        isolated.push(
                            program
                                .bindings
                                .iter()
                                .any(|b| matches!(b.kind, Kind::Parameter | Kind::Modulation)),
                        );
                        first_shapes.push(None);
                        types.push(program);
                        types.len() - 1
                    })
                });
                names.push((label.as_deref(), owner));
            }
            start = *end;
        }
        debug_assert_eq!(start + 1, patch.code.len());
        for body in &mut nodes {
            fuse_phase_stores(body);
        }
        // The global and local programs run at different times. Never
        // promote an edge crossing that boundary to an x87 stack link.
        let mut pinned = patch.active_slots.clone();
        pinned.extend_from_slice(&patch.global_slots);
        pinned.extend(
            patch
                .signal_inputs()
                .iter()
                .chain(patch.signal_outputs())
                .map(|(_, slot)| *slot as u8),
        );
        let (global, voice) = nodes.split_at_mut(prefix);
        let count =
            links::plan(global, &pinned, precision) + links::plan(voice, &pinned, precision);
        // Signal ports are pinned. Specialize their loads only after link
        // planning, while every scalar still has its original slot number.
        if let Some(bindings) = bindings {
            for i in nodes.iter_mut().flatten().filter(|i| i.op == LOAD) {
                match bindings.get(&(patch_id, i.arg as usize)) {
                    Some(&SignalSource::Direct(section, slot)) => {
                        i.op = DIRECT;
                        i.target = section;
                        i.arg = slot as u32;
                    }
                    Some(&SignalSource::Constant(bits)) => {
                        i.op = CONST;
                        i.arg = bits;
                    }
                    None => {}
                }
            }
        }
        // A substituted input had to block stack links, but it no longer
        // needs a destination for the sequencer's per-voice copies. Keep
        // every other pin and any slot still referenced by an instruction.
        let mut used = vec![false; patch.slots()];
        for &id in &pinned {
            let slot = id as usize;
            used[slot] =
                retain_inputs || !bindings.is_some_and(|map| map.contains_key(&(patch_id, slot)));
        }
        for i in nodes
            .iter()
            .flatten()
            .filter(|i| matches!(i.op, LOAD | STORE | NEXT))
        {
            used[i.arg as usize] = true;
        }
        let mut next = 0u32;
        let mut remap = Vec::new();
        for &keep in &used {
            remap.push(next);
            next += u32::from(keep);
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
        let mut layout = patch.layout(&used);
        let ports = |bindings: &[(String, usize)]| {
            bindings
                .iter()
                .map(|(name, slot)| (name.clone(), remap[*slot] as usize))
                .collect()
        };
        // Preserve port order for the sequencer. It skips substituted inputs
        // by their original slot before consulting the remapped offset.
        layout.signal_inputs = ports(patch.signal_inputs());
        layout.signal_outputs = ports(patch.signal_outputs());
        let slots = patch
            .global_slots
            .iter()
            .map(|&s| remap[s as usize] as u8)
            .collect();
        globals.push((prefix, slots));
        for i in nodes
            .iter_mut()
            .flatten()
            .filter(|i| matches!(i.op, INDEX | SET_INDEX))
        {
            let (start, len, _) = layout.arrays[i.arg as usize];
            i.array = Some((start, len));
        }
        layouts.push(layout);
        let mut bodies = Vec::new();
        for (node, (name, owner)) in nodes.into_iter().zip(names) {
            let key = shape(&node);
            if let Some(id) = owner {
                let first = first_shapes[id].get_or_insert_with(|| key.clone());
                isolated[id] |= *first != key;
            }
            bodies.push((node, name, owner, key));
        }
        pending.push((bodies, count, active));
    }
    // Only parameter-free, single-shape types can share across type boundaries.
    for (bodies, count, active) in pending {
        let mut order = Vec::new();
        for (node, name, owner, key) in bodies {
            let owner = owner.filter(|&id| isolated[id]);
            let id = *groups.entry((owner, key)).or_insert_with(|| {
                owners.push(owner);
                labels.push(None);
                variants.push(Vec::new());
                variants.len() - 1
            });
            labels[id] = labels[id].or(name);
            order.push((id, variants[id].len()));
            variants[id].push(node);
        }
        calls.push((order, count, active));
    }
    let active = patches.iter().any(|p| !p.active_slots.is_empty());
    let plan = sharing::Plan::new(&variants, &owners, strategy);
    let mut pool = x87::Pool {
        precision,
        compact: bindings.is_some(),
        ..Default::default()
    };
    let mut dsp = String::new();
    let mut args = plan.emit(&mut dsp, &variants, &mut pool);
    // Keep instructions and their operands separate until after stream sharing.
    // IDs here are logical identities, not the byte values in the export.
    let active_id = plan.entries.len() + 1;
    let mut streams = streams::Streams::default();
    let mut ids = Vec::new();
    let mut links = Vec::new();
    for ((order, count, active), &(prefix, _)) in calls.into_iter().zip(&globals) {
        let mut instructions = Vec::new();
        for (pos, (id, index)) in order.into_iter().enumerate() {
            instructions.push((plan.dispatch[id] + 1, std::mem::take(&mut args[id][index])));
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
    let mapping = streams.mapping(active_id + usize::from(active), opcode_order);
    let mut defines = format!("%define OP_END {}\n", mapping.ids[0]);
    let mut used = BTreeSet::from(["OP_END".into(), "OP_ACTIVE".into()]);
    let mut aliases = vec!["OP_END".to_owned()];
    for (id, &entry) in plan.entries.iter().enumerate() {
        let label = labels[entry];
        writeln!(defines, "%define OP_NODE_{id} {}", mapping.ids[id + 1]).unwrap();
        aliases.push(if let Some(label) = label {
            let name = alias(label, &mut used);
            writeln!(defines, "%define {name} OP_NODE_{id}").unwrap();
            name
        } else {
            format!("OP_NODE_{id}")
        });
    }
    if active {
        writeln!(defines, "%define OP_ACTIVE {}", mapping.ids[active_id]).unwrap();
        aliases.push("OP_ACTIVE".to_owned());
    }
    let mut asm = mapping.table(&plan.entries);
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
    if precision == crate::export::Precision::Extended {
        defines.push_str("%define EXTENDED_PRECISION 1\n");
    }
    for op in [SIN, EXP2] {
        if variants
            .iter()
            .any(|v| v[0].iter().any(|i| i.op == op && i.depth == 8))
        {
            writeln!(defines, "%define FULL_{} 1", describe(op).0).unwrap();
        }
    }
    let dsp_start = asm.len();
    asm.push_str(&dsp);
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
    let mut literals = String::new();
    let random = variants.iter().any(|v| v[0].iter().any(|i| i.op == RANDOM));
    if random {
        defines.push_str("%define USE_RANDOM 1\n");
    }
    if pool.constants.is_empty() && random {
        defines.push_str("%define RNG_BSS 1\n");
        literals.push_str("section .bss\nvm_tmp: resq 2\nsection .data\n");
    } else if pool.constants.is_empty() {
        literals.push_str("section .bss\nvm_tmp: resq 1\nsection .data\n");
    } else {
        literals.push_str("section .data\n");
    }
    let mut sorted: Vec<_> = pool.constants.into_iter().collect();
    sorted.sort_unstable_by_key(|&(_, id)| id);
    let pivot = (sorted.len() / 2).min(32);

    for (bits, id) in sorted {
        if id == pivot {
            literals.push_str("vm_tmp: dq 0\n");
            if random {
                literals.push_str("    dd 0, 0x38000000 ; RNG state and scale\n");
            }
        }
        writeln!(literals, "literal_{id}: dd 0x{bits:08x}").unwrap();
    }
    let dsp_start = literals.len() + dsp_start;
    literals.push_str(&asm);
    let asm = literals;
    let mut program = Program {
        globals: Vec::new(),
        patches: Vec::new(),
        layouts,
        lines: Vec::new(),
        ids,
        links,
        defines,
        asm,
        dsp_start,
    };
    let mut prefixes = Vec::new();
    for instructions in streams.ordered() {
        let (data, lines, prefix) = mapping.encode(&instructions, &aliases);
        program.patches.push(data);
        program.lines.push(lines);
        prefixes.push(prefix);
    }
    for (&id, (_, slots)) in program.ids.iter().zip(globals) {
        program.globals.push((prefixes[id], slots));
    }
    mapping.report(
        &mut program.defines,
        program.patches.iter().map(Vec::len).sum(),
    );
    program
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
