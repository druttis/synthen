//! Isolated patch layout measurements. Build each wire before dispatch,
//! section offsets, normalization and frozen startup are emitted.
mod codec;
#[cfg(test)]
mod tests;
use super::{Wire, chain::Addressing, chain::Layout as Dispatch, structured::args};
use crate::{
    export::{
        self, OpcodeOrder, Precision, Strategy,
        asm::{AsmBlock, AsmNode, AsmProgram, Comparison, Operand, Policy, Temps},
        templates::emit,
    },
    project::Project,
    stack::{Patch, nodes},
};
use codec::{Encoded, Layout};

/// Return standalone NASM sources for a controlled comparison with the
/// same address assignment, dispatch, inlining and COFF section layout.
pub fn measure_patch_layouts(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
) -> Result<Vec<(&'static str, String)>, String> {
    measurements(p, build, has_globals, Study::Columns)
}

/// Isolated startup measurements on the same mixed stream.
pub fn measure_startup_layouts(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
) -> Result<Vec<(&'static str, String)>, String> {
    measurements(p, build, has_globals, Study::Startup)
}

/// Compare single-voice render loops with the same startup and patch layout.
pub fn measure_render_layouts(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
) -> Result<Vec<(&'static str, String)>, String> {
    measurements(p, build, has_globals, Study::Render)
}

/// Compare array strategies on the same stream and compact render loops.
pub fn measure_array_layouts(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
) -> Result<Vec<(&'static str, String)>, String> {
    use nodes::Arrays::*;
    let a = export::analyze(p, build, None, has_globals, None)?;
    let packed = export::mono::Loops::PACKED;
    let (cursor, base) = match array_variant(p, &a, Original, true, packed) {
        Ok(base) => (true, base),
        Err(_) => (false, array_variant(p, &a, Original, false, packed)?),
    };
    let mut results = vec![("base", source(&base))];
    let far = export::mono::Loops {
        near: false,
        ..packed
    };
    let integer = ARRAY_LOOPS;
    let plain = export::mono::Loops {
        near: false,
        ..integer
    };
    for (name, mode, loops) in [
        ("pointer", Pointer, packed),
        ("short", Short, packed),
        ("combined", Combined, packed),
        ("pointer-far", Pointer, far),
        ("short-far", Short, far),
        ("combined-far", Combined, far),
        ("pointer-integer", Pointer, integer),
        ("short-integer", Short, integer),
        ("combined-integer", Combined, integer),
        ("pointer-plain", Pointer, plain),
        ("short-plain", Short, plain),
        ("combined-plain", Combined, plain),
    ] {
        let trial = array_variant(p, &a, mode, cursor, loops)?;
        results.push((name, source(&trial)));
    }
    Ok(results)
}

fn source(program: &AsmProgram) -> String {
    format!(
        "; synthen-link: data FAST 64 1000\n{}",
        program.render_data_sections()
    )
}

// Of the tied packed minima, keeping the near slots and clearing the
// stereo pair with integer stores produced the smallest object code.
pub(super) const ARRAY_LOOPS: export::mono::Loops = export::mono::Loops {
    clear: false,
    ..export::mono::Loops::PACKED
};

/// Savings from removing private stores, integer promotion and x87 forwarding.
pub fn measure_loop_temporaries(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
) -> Result<Vec<(&'static str, String)>, String> {
    let a = export::analyze(p, build, None, has_globals, None)?;
    let trial =
        |cursor, mode| array_program(p, &a, nodes::Arrays::Combined, cursor, ARRAY_LOOPS, mode);
    let (cursor, base) = match trial(true, Temps::BASE) {
        Ok(base) => (true, base),
        Err(_) => (false, trial(false, Temps::BASE)?),
    };
    let mut results = vec![("base", source(&base))];
    for (name, mode) in [
        ("dead", Temps::DEAD),
        ("counter", Temps::COUNTER),
        ("operand", Temps::VALUE),
        ("integer", Temps::INTEGER),
        ("x87", Temps::FLOAT),
        ("both", Temps::INTEGER.with_float()),
        ("index", Temps::INDEX),
        ("full", Temps::INDEX.with_float()),
        ("tail", Temps::TAIL),
        ("tail-x87", Temps::TAIL.with_float()),
        ("edi", Temps::EDI),
        ("edi-x87", Temps::EDI.with_float()),
        ("edi-clean", Temps::EDI_CLEAN),
        ("edi-clean-x87", Temps::PACKED),
    ] {
        results.push((name, source(&trial(cursor, mode)?)));
    }
    for (names, mode) in [
        (["tail-clear", "tail-far", "tail-plain"], Temps::TAIL),
        (
            ["tail-x87-clear", "tail-x87-far", "tail-x87-plain"],
            Temps::TAIL.with_float(),
        ),
        (["edi-clear", "edi-far", "edi-plain"], Temps::EDI),
        (
            ["edi-x87-clear", "edi-x87-far", "edi-x87-plain"],
            Temps::EDI.with_float(),
        ),
        (
            ["edi-clean-clear", "edi-clean-far", "edi-clean-plain"],
            Temps::EDI_CLEAN,
        ),
        (
            [
                "edi-clean-x87-clear",
                "edi-clean-x87-far",
                "edi-clean-x87-plain",
            ],
            Temps::PACKED,
        ),
    ] {
        for (name, (near, clear)) in
            names
                .into_iter()
                .zip([(true, true), (false, true), (false, false)])
        {
            let loops = export::mono::Loops {
                near,
                clear,
                ..ARRAY_LOOPS
            };
            let program = array_program(p, &a, nodes::Arrays::Combined, cursor, loops, mode)?;
            results.push((name, source(&program)));
        }
    }
    Ok(results)
}

/// Compare shared selector inputs and flags on the same packed program.
pub fn measure_branch_comparisons(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
) -> Result<Vec<(&'static str, String)>, String> {
    let a = export::analyze(p, build, None, has_globals, None)?;
    let trial =
        |cursor, loops| array_program(p, &a, nodes::Arrays::Combined, cursor, loops, Temps::PACKED);
    let (cursor, first) = match trial(true, ARRAY_LOOPS) {
        Ok(base) => (true, base),
        Err(_) => (false, trial(false, ARRAY_LOOPS)?),
    };
    macro_rules! layout_names {
        ($name:literal) => {
            [
                $name,
                concat!($name, "-clear"),
                concat!($name, "-far"),
                concat!($name, "-plain"),
            ]
        };
    }
    let mut results = Vec::new();
    for (i, (near, clear)) in [(true, false), (true, true), (false, true), (false, false)]
        .into_iter()
        .enumerate()
    {
        let other;
        let base = if i == 0 {
            &first
        } else {
            other = trial(
                cursor,
                export::mono::Loops {
                    near,
                    clear,
                    ..ARRAY_LOOPS
                },
            )?;
            &other
        };
        results.push((layout_names!("base")[i], source(base)));
        for (names, mode) in [
            (layout_names!("loads"), Comparison::Loads),
            (layout_names!("flags"), Comparison::Flags),
            (layout_names!("live"), Comparison::Live),
            (layout_names!("both"), Comparison::Both),
            (layout_names!("saved"), Comparison::Saved),
            (layout_names!("saved-live"), Comparison::SavedLive),
            (layout_names!("stack"), Comparison::Stack),
            (layout_names!("stack-live"), Comparison::StackLive),
            (layout_names!("split"), Comparison::Split),
            (layout_names!("split-live"), Comparison::SplitLive),
            (layout_names!("reverse"), Comparison::Reverse),
            (layout_names!("reverse-live"), Comparison::ReverseLive),
        ] {
            let mut candidate = base.clone();
            candidate.share_comparisons(mode);
            results.push((names[i], source(&candidate)));
        }
    }
    Ok(results)
}

fn array_variant(
    p: &Project,
    a: &export::Analysis,
    arrays: nodes::Arrays,
    cursor: bool,
    loops: export::mono::Loops,
) -> Result<AsmProgram, String> {
    array_program(p, a, arrays, cursor, loops, Temps::BASE)
}

pub(super) fn packed_arrays(
    p: &Project,
    a: &export::Analysis,
    cursor: bool,
) -> Result<(AsmProgram, Option<AsmProgram>), String> {
    let (base, streams) = prepare_arrays(p, a, nodes::Arrays::Combined, cursor, ARRAY_LOOPS)?;
    let mut trial = base.clone();
    promote(&mut trial, &streams, Temps::PACKED);
    let alternative = (trial != base).then_some(trial);
    Ok((base, alternative))
}

fn promote(program: &mut AsmProgram, streams: &nodes::Program, mode: Temps) {
    if mode != Temps::BASE
        && let Some(vm) = &streams.countdown
    {
        program.loop_temporaries(&vm.names, &streams.facts.private, mode);
    }
}

fn array_program(
    p: &Project,
    a: &export::Analysis,
    arrays: nodes::Arrays,
    cursor: bool,
    loops: export::mono::Loops,
    mode: Temps,
) -> Result<AsmProgram, String> {
    let (mut program, streams) = prepare_arrays(p, a, arrays, cursor, loops)?;
    promote(&mut program, &streams, mode);
    Ok(program)
}

fn prepare_arrays(
    p: &Project,
    a: &export::Analysis,
    arrays: nodes::Arrays,
    cursor: bool,
    loops: export::mono::Loops,
) -> Result<(AsmProgram, nodes::Program), String> {
    let patches = a.pool.values().collect::<Vec<_>>();
    let streams = addressed(&patches, cursor, arrays)?;
    if streams.array_starts.is_none() || (cursor && !export::mono::unique_streams(p, a, &streams)) {
        return Err("Requires independent stepped array groups".into());
    }
    let mut plan =
        export::mono::Plan::new(p, a, &streams).ok_or("Requires compact single-voice player")?;
    plan.loops = loops;
    let vm = streams.countdown.as_ref().ok_or("Missing countdown plan")?;
    let mut wire = Wire::implicit(vm, &streams.links, "VMOP_FSTO")
        .or_else(|| Wire::new(vm, &streams.links, false))
        .ok_or("Invalid command stream")?;
    wire.input_words = (p.lanes().len() * 2).max(p.fx_words());
    wire.startup = export::startup::Plan::packed(vm, &wire).ok_or("Unsupported startup layout")?;
    let (mut program, tail) = export::player(
        p,
        a,
        &streams,
        true,
        Some(&wire),
        Precision::Extended,
        Some(plan),
    )?;
    let code = wire.dispatch(vm, Dispatch::Inline, true, Addressing::SharedDirect);
    program.extend(code.blocks().iter().cloned());
    program.push(tail);
    inline_math(&mut program);
    Ok((program, streams))
}

fn addressed(
    patches: &[&Patch],
    cursor: bool,
    arrays: nodes::Arrays,
) -> Result<nodes::Program, String> {
    nodes::build_addressed(
        patches,
        Strategy::Countdown,
        Precision::Extended,
        true,
        OpcodeOrder::Original,
        true,
        nodes::Encoding {
            globals: true,
            compact_choices: false,
            sort_fields: true,
            align_slots: true,
            cursor,
            arrays,
        },
    )
}

#[derive(Clone, Copy)]
enum Study {
    Columns,
    Startup,
    Render,
}

fn measurements(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    study: Study,
) -> Result<Vec<(&'static str, String)>, String> {
    let a = export::analyze(p, build, None, has_globals, None)?;
    let patches = a.pool.values().collect::<Vec<_>>();
    let precision = Precision::Extended;
    for cursor in [true, false] {
        let streams = match addressed(&patches, cursor, nodes::Arrays::Original) {
            Ok(streams) => streams,
            Err(_) if cursor => continue,
            Err(e) => return Err(e),
        };
        let mono = export::mono::Plan::new(p, &a, &streams);
        if cursor && (mono.is_none() || !export::mono::unique_streams(p, &a, &streams)) {
            continue;
        }
        let vm = streams.countdown.as_ref().ok_or("Missing countdown plan")?;
        let base = Wire::implicit(vm, &streams.links, "VMOP_FSTO")
            .or_else(|| Wire::new(vm, &streams.links, false))
            .ok_or("Invalid command stream")?;
        let mut results = Vec::new();
        let choices: Vec<_> = match study {
            Study::Render => {
                let plan = mono.ok_or("Requires compact single-voice player")?;
                let mut wire = base;
                wire.startup =
                    export::startup::Plan::packed(vm, &wire).ok_or("Unsupported startup layout")?;
                export::mono::Loops::trials()
                    .into_iter()
                    .map(|(name, loops)| {
                        (
                            name,
                            wire.clone(),
                            Some(export::mono::Plan { loops, ..plan }),
                        )
                    })
                    .collect()
            }
            Study::Startup => export::startup::trials(&base, vm)
                .into_iter()
                .map(|(name, wire)| (name, wire, mono))
                .collect(),
            Study::Columns => variants(&base, vm)?
                .into_iter()
                .map(|(name, wire)| (name, wire, mono))
                .collect(),
        };
        for (name, mut wire, mono) in choices {
            wire.input_words = (p.lanes().len() * 2).max(p.fx_words());
            let (mut program, tail) =
                match export::player(p, &a, &streams, true, Some(&wire), precision, mono) {
                    Ok(pair) => pair,
                    Err(_) if matches!(study, Study::Startup) && name != "mixed" => continue,
                    Err(e) => return Err(e),
                };
            let code = wire.dispatch(vm, Dispatch::Inline, true, Addressing::SharedDirect);
            program.extend(code.blocks().iter().cloned());
            program.push(tail);
            inline_math(&mut program);
            results.push((name, source(&program)));
        }
        return Ok(results);
    }
    Err("Unable to build byte layout comparison".into())
}

fn inline_math(program: &mut AsmProgram) {
    let calls = |name: &str| {
        let call = AsmNode::inst("call", [name.into()]);
        program.blocks().iter().any(|b| b.nodes().contains(&call))
    };
    program.lower_math(
        (calls("vm_fract"), calls("vm_exp2")),
        (calls("vm_fract_full"), calls("vm_exp2_full")),
    );
}

fn records<'a>(wire: &Wire, vm: &'a nodes::Countdown) -> Option<Vec<(u8, &'a [u8])>> {
    if wire.order.len() > 255 || wire.width != 0 || vm.rows.len() != wire.sizes.len() {
        return None;
    }
    let mut ids = vec![0; wire.order.len()];
    for (code, &id) in wire.order.iter().enumerate() {
        ids[id] = code as u8;
    }
    let mut result = Vec::new();
    for (row, &expected) in vm.rows.iter().zip(&wire.sizes) {
        let mut size = 0usize;
        let mut prefix = 0;
        for (i, (id, bytes)) in row.iter().enumerate() {
            let code = *ids.get(*id)?;
            if code == 0 && !bytes.is_empty() {
                return None;
            }
            let record = if Some(*id) == wire.implicit {
                let [slot] = bytes.as_slice() else {
                    return None;
                };
                (code.checked_add(*slot)?, &[][..])
            } else {
                (code, bytes.as_slice())
            };
            size = size.checked_add(1 + record.1.len())?;
            if code == 0 && i + 1 < row.len() {
                prefix = size;
            }
            result.push(record);
        }
        if (size, prefix) != expected || row.last()?.0 != 0 {
            return None;
        }
    }
    Some(result)
}

fn variants(base: &Wire, vm: &nodes::Countdown) -> Result<Vec<(&'static str, Wire)>, String> {
    let records =
        records(base, vm).ok_or("Expected byte opcodes and consistent patch boundaries")?;
    let mut trials = vec![("mixed", base.clone())];
    for (name, compact, cut) in [
        ("direct", false, false),
        ("short", true, false),
        ("short-coff", true, true),
    ] {
        if let Some(wire) = direct(base, &records, compact, cut) {
            trials.push((name, wire));
        }
    }
    for (name, layout, cut) in [
        ("rows", Layout::Rows, false),
        ("rows-coff", Layout::Rows, true),
        ("fields", Layout::Fields, false),
        ("typed", Layout::Typed, false),
    ] {
        let Some(encoded) = Encoded::new(&records, layout) else {
            continue;
        };
        let scans = match layout {
            Layout::Rows => 1,
            Layout::Fields => 1 + usize::from(*encoded.widths.iter().max().unwrap()),
            Layout::Typed => {
                if encoded.widths.contains(&255) {
                    continue;
                } // DL must not wrap.
                1 + encoded
                    .widths
                    .iter()
                    .map(|&w| usize::from(w))
                    .sum::<usize>()
            }
        };
        if records.len().saturating_mul(scans) > 64 * 1024 * 1024 {
            continue;
        }
        let mut wire = base.clone();
        wire.stored_bytes += encoded.widths.len();
        wire.opcode_bytes = encoded.codes.len();
        let data = &mut wire.data;
        *data = AsmBlock::new(Policy::SizeOnly);
        data.label("column_widths");
        args(data, &encoded.widths);
        data.label("column_codes");
        args(data, &encoded.codes);
        if cut {
            data.push(AsmNode::DataBoundary(6));
        }
        data.label("column_operands");
        args(data, &encoded.operands);
        wire.decoder = Some(decoder(&encoded, layout));
        trials.push((name, wire));
    }
    Ok(trials)
}

// Same opcode IDs including implicit slots. The existing split dispatcher
// consumes one opcode offset per segment, including a separate global prefix.
fn direct(base: &Wire, records: &[(u8, &[u8])], compact: bool, cut: bool) -> Option<Wire> {
    let mut wire = base.clone();
    let segments = records.split_inclusive(|r| r.0 == 0).collect::<Vec<_>>();
    // Offsets point at segment starts. Place the longest last to minimize
    // the maximum offset without changing the execution order.
    let mut order: Vec<_> = (0..segments.len()).collect();
    if compact {
        let longest = *order.iter().max_by_key(|&&id| segments[id].len())?;
        order.remove(longest);
        order.push(longest);
    }
    let mut offsets = vec![0; segments.len()];
    let mut codes = Vec::with_capacity(records.len());
    for id in order {
        offsets[id] = codes.len();
        codes.extend(segments[id].iter().map(|r| r.0));
    }
    wire.width = match *offsets.iter().max()? {
        0..=255 => 1,
        256..=65535 => 2,
        _ => return None,
    };
    wire.opcode_bytes = codes.len();
    wire.stored_bytes = wire
        .stored_bytes
        .checked_add(segments.len().checked_mul(wire.width)?)?;
    u32::try_from(wire.stored_bytes).ok()?;
    let mut data = AsmBlock::new(Policy::SizeOnly);
    data.label("opcodes_data");
    args(&mut data, &codes);
    if cut {
        data.push(AsmNode::DataBoundary(6));
    }
    data.label("patches_data");
    let mut segments = segments.into_iter().zip(offsets);
    for (i, (size, prefix)) in wire.sizes.iter_mut().enumerate() {
        data.label(format!("patch_{i}"));
        let mut len = 0;
        let mut mixed = 0;
        while mixed < *size {
            let (segment, offset) = segments.next()?;
            *prefix = len;
            data.push(AsmNode::Data {
                directive: export::directive(wire.width).into(),
                values: vec![Operand::Immediate(offset as i64)],
            });
            mixed += segment.len();
            len += wire.width;
            for (_, bytes) in segment {
                args(&mut data, bytes);
                len += bytes.len();
                mixed += bytes.len();
            }
        }
        if mixed != *size {
            return None;
        }
        *size = len;
    }
    if segments.next().is_some() {
        return None;
    }
    data.label("patches_end");
    wire.data = data;
    Some(wire)
}

// REP STOSB left EAX and ECX zero and EDI at the first uninitialized byte.
// All symbol and width loads are unsigned. The stored codes (in EBX) stay
// immutable across scans, even when the destination opcode has an alias.
fn decoder(encoded: &Encoded, layout: Layout) -> AsmBlock {
    let mut b = AsmBlock::new(Policy::Frozen);
    let restore = |b: &mut AsmBlock| {
        if let Some((alias, original)) = encoded.alias {
            b.inst("cmp", ["al".into(), Operand::Immediate(alias as i64)]);
            b.inst("jne", [".symbol".into()]);
            b.inst("mov", ["al".into(), Operand::Immediate(original as i64)]);
            b.label(".symbol");
        }
    };
    if layout == Layout::Rows {
        emit(
            &mut b,
            "    mov ebx, column_codes\n    mov esi, column_operands\n.row_copy:\n    mov al, [ebx]\n    inc ebx\n    mov cl, [column_widths+eax]\n",
        );
        restore(&mut b);
        emit(
            &mut b,
            "    stosb\n    rep movsb\n    cmp edi, patches_end\n    jb .row_copy\n",
        );
        return b;
    }
    // Column zero copies opcodes. Ragged columns then visit only commands
    // with an operand at this position. Typed columns also match the ID.
    let typed = layout == Layout::Typed;
    if typed {
        b.inst("xor", ["ebp".into(), "ebp".into()]);
    }
    emit(
        &mut b,
        "    mov esi, column_codes\n    xor edx, edx\n.column:\n    mov ebx, column_codes\n    mov edi, patches_data\n.record:\n    mov al, [ebx]\n    inc ebx\n    mov cl, [column_widths+eax]\n    cmp ecx, edx\n    jb .advance\n",
    );
    if typed {
        emit(
            &mut b,
            "    test edx, edx\n    jz .copy\n    cmp eax, ebp\n    jne .advance\n.copy:\n",
        );
    }
    b.inst("lodsb", []);
    restore(&mut b);
    emit(
        &mut b,
        "    mov [edi+edx], al\n.advance:\n    lea edi, [edi+ecx+1]\n    cmp edi, patches_end\n    jb .record\n    inc edx\n",
    );
    if typed {
        emit(
            &mut b,
            "    cmp dl, [column_widths+ebp]\n    jbe .column\n.next_type:\n    inc ebp\n",
        );
        b.inst(
            "cmp",
            [
                "ebp".into(),
                Operand::Immediate(encoded.widths.len() as i64),
            ],
        );
        emit(
            &mut b,
            "    jae .done\n    xor edx, edx\n    inc edx\n    cmp byte [column_widths+ebp], 0\n    je .next_type\n    jmp .column\n.done:\n",
        );
    } else {
        b.inst(
            "cmp",
            [
                "edx".into(),
                Operand::Immediate(*encoded.widths.iter().max().unwrap() as i64),
            ],
        );
        b.inst("jbe", [".column".into()]);
    }
    b
}
