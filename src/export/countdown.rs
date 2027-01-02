//! Lower the verified mixed VM directly into a structured countdown chain.
mod chain;
mod columns;
mod structured;
use super::OpcodeOrder;
use chain::{Addressing, Layout};
pub use columns::{
    measure_array_layouts, measure_branch_comparisons, measure_loop_temporaries,
    measure_patch_layouts, measure_render_layouts, measure_startup_layouts,
};
pub(super) use structured::Wire;

pub(super) fn build(
    p: &super::Project,
    analysis: &super::Analysis,
    precision: super::Precision,
    alternatives: Option<&mut super::CountdownAlternatives>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<(&'static str, super::asm::AsmProgram)>, String> {
    layouts(p, analysis, precision, alternatives, cancel, true)
}

fn layouts(
    p: &super::Project,
    analysis: &super::Analysis,
    precision: super::Precision,
    mut alternatives: Option<&mut super::CountdownAlternatives>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
    globals: bool,
) -> Result<Vec<(&'static str, super::asm::AsmProgram)>, String> {
    use crate::stack::nodes;
    let patches = analysis.pool.values().collect::<Vec<_>>();
    let build_streams = |compact_choices, sort_fields, address, cursor| {
        nodes::build_addressed(
            &patches,
            super::Strategy::Countdown,
            precision,
            true,
            OpcodeOrder::Original,
            true,
            nodes::Encoding {
                arrays: nodes::Arrays::Original,
                globals,
                compact_choices,
                sort_fields,
                align_slots: address,
                cursor,
            },
        )
    };
    let streams = build_streams(true, false, false, false)?;
    let vm = streams
        .countdown
        .as_ref()
        .ok_or("Missing structured countdown plan")?;
    let mut variants = Vec::new();
    for (split, names) in [
        (
            false,
            [
                ("dec-inline", "dec-inline-ret"),
                ("dec-dense", "dec-dense-ret"),
                ("dec-mixed", "dec-mixed-ret"),
            ],
        ),
        (
            true,
            [
                ("dec-split-inline", "dec-split-inline-ret"),
                ("dec-split-dense", "dec-split-dense-ret"),
                ("dec-split-mixed", "dec-split-mixed-ret"),
            ],
        ),
    ] {
        let Some(mut wire) = Wire::new(vm, &streams.links, split) else {
            if !split {
                return Err("Invalid VM entry points or command stream".into());
            }
            continue;
        };
        wire.input_words = (p.lanes().len() * 2).max(p.fx_words());
        let (header, tail) =
            super::player(p, analysis, &streams, true, Some(&wire), precision, None)?;
        for ((jump, call), layout) in
            names
                .into_iter()
                .zip([Layout::Inline, Layout::Dense, Layout::Mixed])
        {
            for (name, calls) in [(jump, false), (call, true)] {
                if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                    return Err("Avbruten".into());
                }
                let mut program = header.clone();
                // A shorter routine can change a frozen dispatch branch width.
                // Keep the original local family as the physical baseline
                // for its own variants, and generate shared setup independently.
                let compare = calls && alternatives.as_ref().is_some_and(|a| a.compare_bases);
                let dispatch = wire.dispatch(
                    vm,
                    layout,
                    calls,
                    if compare {
                        Addressing::LocalDirect
                    } else {
                        Addressing::SharedDirect
                    },
                );
                if calls && let Some(extra) = &mut alternatives {
                    let loads = wire.dispatch(vm, layout, calls, Addressing::SharedLoads);
                    let add = |dest: &mut super::CountdownPrograms,
                               code: &super::asm::AsmProgram| {
                        if *code != dispatch {
                            let mut trial = header.clone();
                            trial.extend(code.blocks().iter().cloned());
                            trial.push(tail.clone());
                            dest.push((name, trial));
                        }
                    };
                    add(&mut extra.loads, &loads);
                    if extra.compare_bases {
                        let shared = wire.dispatch(vm, layout, calls, Addressing::SharedDirect);
                        add(&mut extra.prolog, &shared);
                        let plain = wire.dispatch(vm, layout, calls, Addressing::PlainDirect);
                        if plain != dispatch {
                            add(&mut extra.plain, &plain);
                            let both = wire.dispatch(vm, layout, calls, Addressing::PlainLoads);
                            if both != loads && both != plain {
                                add(&mut extra.plain_loads, &both);
                            }
                        }
                    }
                }
                program.extend(dispatch.blocks().iter().cloned());
                program.push(tail.clone());
                variants.push((name, program));
            }
        }
    }
    if precision == super::Precision::Extended {
        let calls = |name: &str| {
            let call = super::asm::AsmNode::inst("call", [name.into()]);
            vm.handlers
                .iter()
                .flat_map(|h| h.block.nodes())
                .filter(|n| **n == call)
                .count()
        };
        let fract = calls("vm_fract");
        let exp = calls("vm_exp2");
        let default = (fract > 0 && fract <= 7, exp == 1);
        let full = (calls("vm_fract_full") > 0, calls("vm_exp2_full") > 0);
        if let Some(extra) = alternatives.as_deref_mut() {
            // Independently generated layouts can have different branch widths.
            // Limit the cross product to the inline countdown with shared setup.
            if extra.compare_bases {
                let source = extra
                    .prolog
                    .iter()
                    .chain(variants.iter())
                    .find(|(name, _)| *name == "dec-inline-ret");
                if let Some((_, base)) = source {
                    // Rebuild operands and handlers together. A smaller x87
                    // sequence can still compress worse than a literal load.
                    let previous = build_streams(false, false, false, false)?;
                    if let Some(plan) = &previous.countdown
                        && let Some(mut wire) = Wire::new(plan, &previous.links, false)
                    {
                        wire.input_words = (p.lanes().len() * 2).max(p.fx_words());
                        let assemble = |wire: &Wire, mono| -> Result<_, String> {
                            let (mut packed, tail) = super::player(
                                p,
                                analysis,
                                &previous,
                                true,
                                Some(wire),
                                precision,
                                mono,
                            )?;
                            let code =
                                wire.dispatch(plan, Layout::Inline, true, Addressing::SharedDirect);
                            packed.extend(code.blocks().iter().cloned());
                            packed.push(tail);
                            Ok(packed)
                        };
                        let original = assemble(&wire, None)?;
                        let mono = super::mono::Plan::new(p, analysis, &previous);
                        let mut probe = |wire: &Wire, tag: &str| -> Result<(), String> {
                            if !tag.is_empty() {
                                math_probes(
                                    &mut extra.math,
                                    &assemble(wire, None)?,
                                    default,
                                    (fract > 0, exp > 0),
                                    full,
                                    tag,
                                );
                            }
                            if let Some(plan) = mono {
                                // Up to three extra FAST links per addressing family.
                                let mut trial = assemble(wire, Some(plan))?;
                                trial.lower_math((fract > 0, exp > 0), full);
                                extra.math.push((
                                    format!("vm-math-legacy-mono-{tag}dec-inline-ret"),
                                    trial,
                                ));
                            }
                            Ok(())
                        };
                        probe(&wire, "")?;
                        for (name, tag) in [("VMOP_FSTO", "fsto"), ("VMOP_FLD", "fld")] {
                            let Some(mut slot) = Wire::implicit(plan, &previous.links, name) else {
                                continue;
                            };
                            slot.input_words = wire.input_words;
                            probe(&slot, &format!("slot-{tag}-"))?;
                        }
                        // Retain the two FAST comparisons. The cursor is an
                        // ordinary INSTANT seed, eligible for the same capped
                        // link search. Check each layout's own allocation.
                        if globals && mono.is_some() {
                            // Compare compact startup and its smaller loops on
                            // the same wire. Both share the capped FAST search.
                            let startup =
                                |streams: &nodes::Program, wire: &Wire, mono: super::mono::Plan| {
                                    let vm = streams.countdown.as_ref()?;
                                    let mut compact = wire.clone();
                                    compact.startup = super::startup::Plan::packed(vm, wire)?;
                                    let code = compact.dispatch(
                                        vm,
                                        Layout::Inline,
                                        true,
                                        Addressing::SharedDirect,
                                    );
                                    let render = |plan| {
                                        let (mut trial, tail) = super::player(
                                            p,
                                            analysis,
                                            streams,
                                            true,
                                            Some(&compact),
                                            precision,
                                            Some(plan),
                                        )
                                        .ok()?;
                                        trial.extend(code.blocks().iter().cloned());
                                        trial.push(tail);
                                        trial.lower_math((fract > 0, exp > 0), full);
                                        Some(trial)
                                    };
                                    let base = render(mono)?;
                                    let loops = render(super::mono::Plan {
                                        loops: super::mono::Loops::PACKED,
                                        ..mono
                                    });
                                    Some((base, loops))
                                };
                            let mut init = None;
                            let mut array_cursor = None;
                            for (address, cursor, name) in [
                                (false, false, "vm-math-legacy-mono-fields-dec-inline-ret"),
                                (true, false, "vm-math-legacy-mono-address-dec-inline-ret"),
                                (true, true, "vm-cursor-mono-dec-inline-ret"),
                            ] {
                                let Ok(sorted) = build_streams(false, true, address, cursor) else {
                                    continue;
                                };
                                let Some(mono) = super::mono::Plan::new(p, analysis, &sorted)
                                else {
                                    continue;
                                };
                                if cursor && !super::mono::unique_streams(p, analysis, &sorted) {
                                    continue;
                                }
                                // Storage can change even when no operand bytes do.
                                if address && sorted.array_starts.is_some() {
                                    array_cursor = Some(cursor);
                                }
                                if let Some(fields) = &sorted.countdown
                                    && fields.rows != plan.rows
                                    && let Some(mut wire) =
                                        Wire::implicit(fields, &sorted.links, "VMOP_FSTO")
                                            .or_else(|| Wire::new(fields, &sorted.links, false))
                                {
                                    wire.input_words = (p.lanes().len() * 2).max(p.fx_words());
                                    let Ok((mut packed, tail)) = super::player(
                                        p,
                                        analysis,
                                        &sorted,
                                        true,
                                        Some(&wire),
                                        precision,
                                        Some(mono),
                                    ) else {
                                        continue;
                                    };
                                    let dispatch = wire.dispatch(
                                        fields,
                                        Layout::Inline,
                                        true,
                                        Addressing::SharedDirect,
                                    );
                                    packed.extend(dispatch.blocks().iter().cloned());
                                    packed.push(tail);
                                    packed.lower_math((fract > 0, exp > 0), full);
                                    if address
                                        && let Some(candidate) = startup(&sorted, &wire, mono)
                                        && candidate.0 != packed
                                    {
                                        init = Some(candidate);
                                    }
                                    extra.math.push((name.to_owned(), packed));
                                }
                            }
                            if let Some((base, loops)) =
                                init.or_else(|| startup(&previous, &wire, mono?))
                            {
                                for (kind, trial) in [("startup", Some(base)), ("render", loops)] {
                                    if let Some(candidate) = trial
                                        && !extra.math.iter().any(|(_, other)| *other == candidate)
                                    {
                                        extra.math.push((
                                            format!("vm-math-legacy-mono-{kind}-dec-inline-ret"),
                                            candidate,
                                        ));
                                    }
                                }
                            }
                            // Rebuild offsets, fills and script bodies together.
                            // The ordinary render candidate stays in the search.
                            if let Some(cursor) = array_cursor
                                && let Ok((trial, loops)) =
                                    columns::packed_arrays(p, analysis, cursor)
                            {
                                extra.math.push((
                                    "vm-math-legacy-mono-arrays-dec-inline-ret".into(),
                                    trial,
                                ));
                                if let Some(loops) = loops {
                                    extra.math.push((
                                        "vm-math-legacy-mono-loop-dec-inline-ret".into(),
                                        loops,
                                    ));
                                }
                            }
                        }
                        if original != *base {
                            math_probes(
                                &mut extra.math,
                                &original,
                                default,
                                (fract > 0, exp > 0),
                                full,
                                "",
                            );
                        }
                    }
                    for (f, e) in [(false, false), (true, false), (false, true), (true, true)] {
                        if (f, e) == default || (f && fract == 0) || (e && exp == 0) {
                            continue;
                        }
                        let mut trial = base.clone();
                        trial.lower_math((f, e), full);
                        extra.math.push((
                            format!("vm-math-{}{}-dec-inline-ret", f as u8, e as u8),
                            trial,
                        ));
                    }
                }
            }
            for (_, program) in extra
                .prolog
                .iter_mut()
                .chain(&mut extra.loads)
                .chain(&mut extra.plain)
                .chain(&mut extra.plain_loads)
            {
                program.lower_math(default, full);
            }
        }
        for (_, program) in &mut variants {
            program.lower_math(default, full);
        }
    }
    if vm.mirror.is_some()
        && let Some(extra) = alternatives
        && extra.compare_bases
    {
        let mut absolute = super::CountdownAlternatives {
            compare_bases: true,
            ..Default::default()
        };
        let base = layouts(p, analysis, precision, Some(&mut absolute), cancel, false)?;
        extra.math.extend(
            absolute
                .math
                .into_iter()
                .map(|(name, p)| (name.replacen("vm-math-", "vm-math-absolute-", 1), p)),
        );
        for (prefix, programs) in [
            ("vm-", base),
            ("vm-prolog-", absolute.prolog),
            ("vm-loads-", absolute.loads),
            ("vm-plain-", absolute.plain),
            ("vm-plain-loads-", absolute.plain_loads),
        ] {
            extra.absolute.extend(
                programs
                    .into_iter()
                    .filter(|(name, _)| name.ends_with("-ret"))
                    .map(|(name, code)| (format!("{prefix}absolute-{name}"), code)),
            );
        }
    }
    Ok(variants)
}

fn math_probes(
    dest: &mut Vec<(String, super::asm::AsmProgram)>,
    original: &super::asm::AsmProgram,
    default: (bool, bool),
    all: (bool, bool),
    full: (bool, bool),
    tag: &str,
) {
    for (f, e) in [default, all] {
        let mut trial = original.clone();
        trial.lower_math((f, e), full);
        // Retain the x87 copy only as a compression
        // probe. Keep the same register index plan.
        let mut copies = original.clone();
        copies.lower_with_copies((f, e), full, false);
        if copies != trial {
            dest.push((
                format!(
                    "vm-math-legacy-{tag}x87-copy-{}{}-dec-inline-ret",
                    f as u8, e as u8
                ),
                copies,
            ));
        }
        dest.push((
            format!("vm-math-legacy-{tag}{}{}-dec-inline-ret", f as u8, e as u8),
            trial,
        ));
        if default == all {
            break;
        }
    }
}
