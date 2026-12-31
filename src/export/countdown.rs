//! Lower the verified mixed VM directly into a structured countdown chain.
mod chain;
mod structured;
use super::OpcodeOrder;
use chain::{Addressing, Layout};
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
    let streams = nodes::build_addressed(
        &patches,
        super::Strategy::Countdown,
        precision,
        true,
        OpcodeOrder::Original,
        true,
        globals,
    )?;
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
        let (header, tail) = super::player(p, analysis, &streams, true, Some(&wire), precision)?;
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
    if vm.mirror.is_some()
        && let Some(extra) = alternatives
        && extra.compare_bases
    {
        let mut absolute = super::CountdownAlternatives {
            compare_bases: true,
            ..Default::default()
        };
        let base = layouts(p, analysis, precision, Some(&mut absolute), cancel, false)?;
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
