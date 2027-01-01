//! Prove local integer writes independently for each iteration of a fixed loop.
use super::{BTreeMap, Globals, Int, Kind, Number, Op, StackNode, constant};
use crate::dsp::Unary;

#[derive(Clone, Copy, PartialEq)]
enum Path {
    Dead,
    Live,
    Maybe,
}

impl Path {
    fn branch(self, test: Option<Number>, yes: bool) -> Self {
        match test {
            Some(n) if n.truth() != yes => Self::Dead,
            None if self != Self::Dead => Self::Maybe,
            _ => self,
        }
    }
}

pub(in crate::stack) fn rows(
    node: &StackNode,
    globals: Globals,
) -> BTreeMap<usize, Vec<Option<u16>>> {
    let ir = &node.program;
    let mut result = BTreeMap::<usize, Vec<Option<u16>>>::new();
    let mut loops = ir.ops.iter().enumerate().filter_map(|(pc, op)| match *op {
        Op::Loop(slot, count) => Some((pc, slot, count)),
        _ => None,
    });
    let Some((start, counter, count @ 1..=64)) = loops.next() else {
        return result;
    };
    if loops.next().is_some() {
        return result;
    }
    let Some(end) = ir.ops.iter().position(|op| matches!(op, Op::EndLoop)) else {
        return result;
    };

    // Nothing is known about local memory from the preceding sample. Keep
    // writes across iterations, including any loss of knowledge on a path
    // guarded by a signal. Only the loop counter is reset unconditionally.
    let mut locals = vec![None; ir.bindings.len()];
    let mut values = vec![None; ir.ops.len()];
    let mut path = Path::Live;
    let mut branches = Vec::new();
    for i in 0..count {
        let first = if i == 0 { 0 } else { start };
        for pc in first..end {
            let op = &ir.ops[pc];
            values[pc] = match *op {
                Op::Read(slot) => {
                    let b = &ir.bindings[slot.0];
                    match b.kind {
                        Kind::Parameter => Some(Number::input(b.control.as_ref(), b.initial)),
                        Kind::Input if !node.inputs.contains_key(&slot.0) => {
                            Some(Number::Float(b.initial))
                        }
                        Kind::Local | Kind::Counter if b.project_offset().is_none() => {
                            locals[slot.0]
                        }
                        _ => None,
                    }
                }
                // Transcendentals may differ between the host and x87.
                // Calls, random draws, arrays and external state never
                // produce a proof. No effects are executed by this pass.
                Op::Unary(Unary::Sin | Unary::Exp2, _) => None,
                _ => constant(op, &values, globals),
            }
            .filter(|n| n.float().is_finite());
            match *op {
                Op::Loop(..) => {
                    if !branches.is_empty() {
                        return BTreeMap::new();
                    }
                    locals[counter.0] = Some(Int(i));
                }
                Op::LoopGuard(test) => {
                    // A proven exit leaves the entire suffix unreachable.
                    // Only materialize rows for a known iteration count.
                    if path != Path::Dead {
                        let Some(value) = values[test.0] else {
                            return BTreeMap::new();
                        };
                        if !value.truth() {
                            path = Path::Dead;
                        }
                    }
                }
                Op::If(test) => {
                    let test = values[test.0];
                    branches.push((path, path.branch(test, false)));
                    path = path.branch(test, true);
                }
                Op::Else => path = branches.last().expect("paired else").1,
                Op::EndIf => path = branches.pop().expect("paired if").0,
                Op::Write(slot, value) => {
                    let b = &ir.bindings[slot.0];
                    if b.kind != Kind::Local || b.project_offset().is_some() {
                        continue;
                    }
                    let value = values[value.0];
                    match path {
                        Path::Live => locals[slot.0] = value,
                        Path::Maybe => locals[slot.0] = None,
                        Path::Dead => {}
                    }
                    if pc > start && b.integer.is_some() {
                        // Missing iterations invalidate the entire column.
                        // Only a proven dead branch may use a placeholder.
                        let word = match (path, value) {
                            (Path::Dead, _) => None,
                            (Path::Live, Some(Int(n @ 0..=65535))) => Some(n as u16),
                            _ => continue,
                        };
                        result.entry(pc).or_default().push(word);
                    }
                }
                _ => {}
            }
        }
    }
    result.retain(|_, words| words.len() == count as usize);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(source: &str) -> Vec<Vec<Option<u16>>> {
        let node = StackNode {
            global: false,
            selected: true,
            index: 0,
            program: crate::dsp::compile(source).unwrap(),
            inputs: Default::default(),
        };
        rows(
            &node,
            Globals {
                rate: 48000.,
                bpm: 120.,
            },
        )
        .into_values()
        .collect()
    }

    // SPEC.md §78.2 – Gemensam u16-tabell vid låtexport
    #[test]
    fn static_paths_use_tempo_controls_and_previous_iterations() {
        let source = "param u8 count default 3; int x; int y; out o;
            x = int(SR / BPM);
            for i in 0..4 {
                if i < count {
                    if i == 0 { x = 65535; } else { x -= 1; }
                    y = x - int(SR / BPM);
                }
                o = x + y;
            }";
        assert_eq!(
            columns(source),
            [
                vec![Some(65535), None, None, None],
                vec![None, Some(65534), Some(65533), None],
                vec![Some(65135), Some(65134), Some(65133), None],
            ]
        );
    }

    // SPEC.md §122 – Variabla heltalsloopar i DSP
    #[test]
    fn parameter_limit_marks_unreached_table_suffix() {
        let source = "param u8 count range 0,4 default 2; int x; out o;
            for i in 0..count { x=i+42; o=x; }";
        assert_eq!(columns(source), [vec![Some(42), Some(43), None, None]]);
    }

    // SPEC.md §78.2 – Gemensam u16-tabell vid låtexport
    #[test]
    fn unreachable_static_arm_preserves_an_empty_row_for_mixed_instances() {
        let source = "enum Mode { Fixed, Live }; param Mode mode default Mode.Live;
            nin pitch; int x; out o;
            for i in 0..3 {
                if mode != Mode.Live { x = 44000 + i; }
                else { x = int(pitch) + i; }
                o = x;
            }";
        assert_eq!(columns(source), [vec![None; 3]]);
    }

    // SPEC.md §78.2 – Gemensam u16-tabell vid låtexport
    #[test]
    fn unknown_paths_and_unrepresentable_iterations_reject_entire_columns() {
        let source = "nin note; int x; int y; int z; out o;
            x = 1;
            for i in 0..3 {
                if i == 1 { if note { x = 2; } else { x = 3; } }
                y = x;
                z += 1;
                y = int(random());
                y = 1 - i;
                y = 65535 + i;
                y = i;
                o = x + y + z;
            }";
        assert_eq!(columns(source), [vec![Some(0), Some(1), Some(2)]]);
    }

    // SPEC.md §78.2 – Gemensam u16-tabell vid låtexport
    #[test]
    fn only_a_single_short_top_level_loop_is_analyzed() {
        for body in [
            "for i in 0..65 { x=i; }",
            "if 1 { for i in 0..2 { x=i; } }",
            "for i in 0..2 { for j in 0..2 { x=j; } }",
            "for i in 0..2 { x=i; } for j in 0..2 { x=j; }",
        ] {
            assert!(columns(&format!("int x; out o; {body} o=x;")).is_empty());
        }
    }
}
