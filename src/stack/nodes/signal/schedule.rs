//! Schedule one execution segment. Stack entries below an invocation's
//! arguments are unconsumed signals, in bottom-to-top order.
use super::{Call, Plan, Route};
use Route::{Drop, Load, Pick, Store, Swap};

struct Lifetime {
    pinned: [bool; 256],
    last: [Option<usize>; 256],
}

impl Lifetime {
    fn analyze(calls: &[Call], pinned: &[u8]) -> Result<Self, String> {
        let mut memory = [false; 256];
        let mut written = [false; 256];
        let mut last = [None; 256];
        for &s in pinned {
            memory[s as usize] = true;
        }
        for (pc, call) in calls.iter().enumerate() {
            if call.peak > 8 || call.inputs.len().max(call.outputs.len()) > call.peak {
                return Err("Invalid x87 stack contract".into());
            }
            for &s in call.reads.iter().chain(&call.writes) {
                memory[s as usize] = true;
            }
            for &s in &call.inputs {
                // A read before the producer needs the previous sample.
                memory[s as usize] |= !written[s as usize];
                last[s as usize] = Some(pc);
            }
            for (i, &s) in call.outputs.iter().enumerate() {
                if call.outputs[..i].contains(&s) {
                    return Err("Repeated destination in one signal return".into());
                }
                memory[s as usize] |= written[s as usize];
                written[s as usize] = true;
            }
        }
        Ok(Self {
            pinned: memory,
            last,
        })
    }

    // Try all suffixes that can feed the call directly. A single exchange
    // before or after filling the arguments also covers reversed subtraction
    // and a second operand already on the stack behind an external input.
    fn prepare(
        &self,
        stack: &mut Vec<u8>,
        pc: usize,
        call: &Call,
        linked: &mut [bool; 256],
    ) -> Vec<Route> {
        // A dead word just below the top need not force a live value
        // through memory, even when the next call needs all eight slots.
        let mut clear = Vec::new();
        while stack.len() >= 2 && stack.len() + call.peak > 8 + call.inputs.len() {
            let second = stack.len() - 2;
            if self.last[stack[second] as usize] >= Some(pc) {
                break;
            }
            stack.remove(second);
            clear.extend([Swap, Drop]);
        }
        let mut best = None;
        let mut score = (usize::MAX, usize::MAX);
        for end in (0..=stack.len()).rev() {
            let available = &stack[..end];
            for flip_stack in [false, true] {
                let mut values = available.to_vec();
                if flip_stack {
                    if end < 2 {
                        continue;
                    }
                    values.swap(end - 1, end - 2);
                }
                for flip_args in [false, true] {
                    let mut args = call.inputs.clone();
                    let n = args.len();
                    if flip_args {
                        if n < 2 || args[n - 2] == args[n - 1] {
                            continue;
                        }
                        args.swap(n - 1, n - 2);
                    }
                    let used = (0..=end.min(n))
                        .rev()
                        .find(|&k| {
                            values[end - k..] == args[..k]
                                && args[..k].iter().all(|&s| self.last[s as usize] == Some(pc))
                        })
                        .unwrap();
                    let carry = end - used;
                    if carry + call.peak > 8 {
                        continue;
                    }
                    let mut routes = Vec::new();
                    let mut memory_ops = 0;
                    for &s in stack[end..].iter().rev() {
                        if self.last[s as usize] >= Some(pc) {
                            routes.push(Store(s));
                            memory_ops += 1;
                        } else {
                            routes.push(Drop);
                        }
                    }
                    if flip_stack {
                        routes.push(Swap);
                    }
                    let mut working = values.clone();
                    for &s in &args[used..] {
                        if let Some(depth) = working.iter().rev().position(|&x| x == s) {
                            routes.push(Pick(depth));
                        } else {
                            routes.push(Load(s));
                            memory_ops += 1;
                        }
                        working.push(s);
                    }
                    if flip_args {
                        routes.push(Swap);
                    }
                    // A copied last use leaves a word to drop later.
                    let drops = values[..carry]
                        .iter()
                        .filter(|&&s| self.last[s as usize] <= Some(pc))
                        .count();
                    let cost = (memory_ops, routes.len() + drops);
                    if cost < score {
                        score = cost;
                        best = Some((end, values[..carry].to_vec(), routes));
                    }
                }
            }
        }
        // Storing all live words and reloading the arguments always fits.
        let (end, carry, routes) = best.expect("validated call peak");
        for &s in &call.inputs {
            if stack[..end].contains(&s) {
                linked[s as usize] = true;
            }
        }
        *stack = carry;
        if clear.is_empty() {
            routes
        } else {
            clear.extend(routes);
            clear
        }
    }

    fn finish(&self, stack: &mut Vec<u8>, pc: usize) -> Vec<Route> {
        let mut routes = Vec::new();
        while let Some(&top) = stack.last() {
            let n = stack.len();
            if !self.pinned[top as usize] && self.last[top as usize] <= Some(pc) {
                routes.push(Drop);
                stack.pop();
                continue;
            }
            // Write protected returns immediately, even when nobody reads
            // them in this segment. Spill only what blocks such a return.
            if !self.pinned[top as usize] {
                if !stack.iter().any(|&s| self.pinned[s as usize]) {
                    break;
                }
                if self.pinned[stack[n - 2] as usize] {
                    routes.push(Swap);
                    stack.swap(n - 1, n - 2);
                }
            }
            routes.push(Store(stack.pop().unwrap()));
        }
        routes
    }
}

pub(super) fn candidates(calls: &[Call], pins: &[u8]) -> Result<[bool; 256], String> {
    let life = Lifetime::analyze(calls, pins)?;
    Ok(std::array::from_fn(|i| {
        !life.pinned[i] && life.last[i].is_some()
    }))
}

pub(super) fn schedule(calls: &[Call], pinned: &[u8]) -> Result<Plan, String> {
    let life = Lifetime::analyze(calls, pinned)?;
    let mut before = Vec::with_capacity(calls.len());
    let mut after = Vec::with_capacity(calls.len());
    let mut stack = Vec::new();
    let mut linked = [false; 256];
    for (pc, call) in calls.iter().enumerate() {
        before.push(life.prepare(&mut stack, pc, call, &mut linked));
        stack.extend_from_slice(&call.outputs);
        after.push(life.finish(&mut stack, pc));
    }
    if !stack.is_empty() {
        return Err("Unbalanced signal stack".into());
    }
    Ok(Plan {
        before,
        after,
        links: linked.into_iter().filter(|&x| x).count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(inputs: &[u8], outputs: &[u8], peak: usize) -> Call {
        Call {
            inputs: inputs.to_vec(),
            outputs: outputs.to_vec(),
            peak,
            reads: vec![],
            writes: vec![],
        }
    }

    // SPEC.md §58.2 – Stackplanering och routing
    #[test]
    fn consecutive_sources_and_binary_operation_need_at_most_one_exchange() {
        for args in [[0, 1], [1, 0]] {
            let plan = schedule(
                &[
                    call(&[], &[0], 1),
                    call(&[], &[1], 2),
                    call(&args, &[2], 2),
                    call(&[2], &[], 1),
                ],
                &[],
            )
            .unwrap();
            assert_eq!(plan.links, 3);
            assert!(plan.after.iter().all(Vec::is_empty));
            if args[0] == 0 {
                assert!(plan.before.iter().all(Vec::is_empty));
            } else {
                assert!(matches!(plan.before[2].as_slice(), [Swap]));
            }
        }
    }

    // SPEC.md §58.2 – Stackplanering och routing
    #[test]
    fn fanout_and_duplicates_consume_the_original_only_once() {
        let plan = schedule(
            &[
                call(&[], &[1], 1),
                call(&[1], &[], 1),
                call(&[1, 1], &[2], 2),
            ],
            &[],
        )
        .unwrap();
        assert_eq!(plan.links, 1);
        assert!(matches!(plan.before[1].as_slice(), [Pick(0)]));
        assert!(matches!(plan.before[2].as_slice(), [Pick(0)]));
        assert!(matches!(plan.after[2].as_slice(), [Drop]));
    }

    // SPEC.md §58.2 – Stackplanering och routing
    #[test]
    fn feedback_shared_memory_and_repeated_writers_keep_their_stores() {
        let mut reader = call(&[1, 2, 3], &[], 3);
        reader.reads.push(3);
        reader.writes.push(4);
        let plan = schedule(
            &[
                call(&[0], &[0], 1),
                call(&[], &[1], 1),
                call(&[], &[1], 1),
                call(&[], &[2], 1),
                call(&[], &[3], 1),
                call(&[], &[4], 1),
                reader,
            ],
            &[2],
        )
        .unwrap();
        assert_eq!(plan.links, 0);
        assert!(matches!(plan.before[0].as_slice(), [Load(0)]));
        for (i, s) in [0, 1, 1, 2, 3, 4].into_iter().enumerate() {
            assert!(matches!(plan.after[i].as_slice(),[Store(slot)] if *slot==s));
        }
        assert!(matches!(
            plan.before[6].as_slice(),
            [Load(1), Load(2), Load(3)]
        ));
    }

    // SPEC.md §58.3 – Säker sänkning
    #[test]
    fn count_helper_temporaries_and_spill_only_at_capacity() {
        for peak in [7, 8] {
            let plan = schedule(
                &[call(&[], &[5], 1), call(&[], &[], peak), call(&[5], &[], 1)],
                &[],
            )
            .unwrap();
            if peak == 7 {
                assert_eq!(plan.links, 1);
                assert!(plan.before.iter().all(Vec::is_empty));
            } else {
                assert_eq!(plan.links, 0);
                assert!(matches!(plan.before[1].as_slice(), [Store(5)]));
                assert!(matches!(plan.before[2].as_slice(), [Load(5)]));
            }
        }
        assert!(schedule(&[call(&[], &[], 9)], &[]).is_err());
        assert!(schedule(&[call(&[0, 1], &[], 1)], &[]).is_err());
    }

    // SPEC.md §58.2 – Stackplanering och routing
    #[test]
    fn unused_lower_return_does_not_spill_the_live_argument() {
        let plan = schedule(&[call(&[], &[0, 1], 2), call(&[1], &[], 8)], &[]).unwrap();
        assert_eq!(plan.links, 1);
        assert!(matches!(plan.before[1].as_slice(), [Swap, Drop]));
    }

    // SPEC.md §58.2 – Stackplanering och routing
    #[test]
    fn protected_lower_result_does_not_force_the_top_result_to_memory() {
        let plan = schedule(&[call(&[], &[0, 1], 2), call(&[2, 1], &[], 2)], &[0]).unwrap();
        assert_eq!(plan.links, 1);
        assert!(matches!(plan.after[0].as_slice(), [Swap, Store(0)]));
        assert!(matches!(plan.before[1].as_slice(), [Load(2), Swap]));
    }
}
