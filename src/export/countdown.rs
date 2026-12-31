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
    mut alternatives: Option<&mut super::CountdownAlternatives>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<(&'static str, super::asm::AsmProgram)>, String> {
    use crate::stack::nodes;
    let patches = analysis.pool.values().collect::<Vec<_>>();
    let streams = nodes::build_with_operands(
        &patches,
        super::Strategy::Countdown,
        precision,
        true,
        OpcodeOrder::Original,
        true,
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
        let Some(wire) = Wire::new(vm, &streams.links, split) else {
            if !split {
                return Err("Invalid VM entry points or command stream".into());
            }
            continue;
        };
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
                let dispatch = wire.dispatch(vm, layout, calls, Addressing::SharedDirect);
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
    Ok(variants)
}
