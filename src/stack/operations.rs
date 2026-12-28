//! Experimental instruction selection for verified Float32 stack operations.
//! The frozen player is the carrier for all unrelated code. Admit a site
//! only if re-emitting its typed operands reproduces the entire site exactly.
use super::{math, nodes::Inst, op::*};
use crate::export::Precision;
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Unit {
    arithmetic: Option<u8>,
    limit: u8,
}

impl Unit {
    fn select(code: &[Inst]) -> Option<Self> {
        let (last, prefix) = code.split_last()?;
        if last.int || last.depth != 2 || !matches!(last.op, MIN | MAX) {
            return None;
        }
        let arithmetic = match prefix {
            [] => None,
            [a] if !a.int && a.depth == 3 && matches!(a.op, ADD | SUB | MUL | DIV) => Some(a.op),
            _ => return None,
        };
        Some(Self {
            arithmetic,
            limit: last.op,
        })
    }
    fn name(self) -> String {
        format!("op45_{}_{}", self.arithmetic.unwrap_or(0), self.limit)
    }
    fn emit(self, index: usize) -> String {
        let mut out = String::new();
        if let Some(op) = self.arithmetic {
            math::emit(&mut out, op, false, 3, index, Precision::Float32)
        }
        math::emit(&mut out, self.limit, false, 2, index, Precision::Float32);
        out
    }
}

// Enumerate typed expressions before instruction selection. Depth denotes
// the required suffix of the stack, not the number of live values below it.
// Longest first, so a rounded binary followed by a limit is one site.
fn catalog() -> Vec<Unit> {
    let mut units = Vec::new();
    for arithmetic in [Some(ADD), Some(SUB), Some(MUL), Some(DIV), None] {
        for limit in [MIN, MAX] {
            let code: Vec<_> = arithmetic
                .into_iter()
                .chain([limit])
                .enumerate()
                .map(|(i, op)| Inst {
                    op,
                    depth: 2 + usize::from(arithmetic.is_some()) - i,
                    ..Inst::default()
                })
                .collect();
            units.push(Unit::select(&code).expect("well-typed Float32 expression"));
        }
    }
    units
}

struct Site {
    start: usize,
    end: usize,
    unit: Unit,
}

// Placement in a previously packed layout requires byte-for-byte identical
// reference instructions. No labels may be visible to the surrounding code.
fn sites(body: &str, units: &[Unit]) -> Vec<Site> {
    let mut found = Vec::new();
    let mut offset = 0;
    let mut scope_start = 0;
    for line in body.split_inclusive('\n') {
        let pos = offset;
        offset += line.len();
        if global(line) {
            scope_start = offset;
        }
        let Some(id) = line
            .trim_end()
            .strip_prefix("    jp .left")
            .and_then(|n| n.parse::<usize>().ok())
        else {
            continue;
        };
        let previous = found
            .last()
            .map_or(scope_start, |s: &Site| s.end.max(scope_start));
        for &unit in units {
            let template = unit.emit(id);
            let prefix = template.find("    jp .left").unwrap();
            let Some(start) = pos.checked_sub(prefix).filter(|&p| p >= previous) else {
                continue;
            };
            if !body.get(start..).is_some_and(|s| s.starts_with(&template)) {
                continue;
            }
            let end = start + template.len();
            let after = body[end..]
                .split_inclusive('\n')
                .take_while(|line| !global(line));
            let outside = body[scope_start..start].lines().chain(after);
            let left = format!(".left{id}");
            let right = format!(".right{id}");
            if outside
                .flat_map(|s| s.split(|c: char| !c.is_ascii_alphanumeric() && c != '.'))
                .any(|word| word == left || word == right)
            {
                break;
            }
            found.push(Site { start, end, unit });
            break;
        }
    }
    found
}

fn global(line: &str) -> bool {
    !line.starts_with('.') && line.trim_end().ends_with(':')
}

#[derive(Clone, Copy)]
enum Mode {
    Small,
    Fused,
    Mixed,
}

fn lower(body: &str, sites: &[Site], mode: Mode) -> String {
    let mut counts = BTreeMap::new();
    for site in sites {
        *counts.entry(site.unit).or_insert(0usize) += 1
    }
    let mut out = String::new();
    let mut helpers = BTreeMap::new();
    let mut cursor = 0;
    for site in sites {
        let unit = site.unit;
        if matches!(mode, Mode::Mixed) && counts[&unit] < 3 {
            continue;
        }
        out.push_str(&body[cursor..site.start]);
        cursor = site.end;
        let mut shared = unit;
        if matches!(mode, Mode::Small)
            && let Some(op) = shared.arithmetic.take()
        {
            let name = format!("op45_math_{op}");
            writeln!(out, "    call {name}").unwrap();
            helpers.entry(name).or_insert_with(|| {
                let mut code = String::new();
                math::emit(&mut code, op, false, 2, 0, Precision::Float32);
                code
            });
        }
        let name = shared.name();
        writeln!(out, "    call {name}").unwrap();
        helpers.entry(name).or_insert_with(|| shared.emit(0));
    }
    out.push_str(&body[cursor..]);
    for (name, code) in helpers {
        writeln!(out, "\n{name}:\n{code}    ret").unwrap()
    }
    out
}

/// Generate operation layouts from trusted NASM produced by Synthen.
/// An unsupported layout or label escape leaves only the baseline.
pub fn operation_trials(source: &str) -> Vec<(&'static str, String)> {
    let mut trials = vec![("base", source.to_owned())];
    let Some(start) = source.find("\nnode_0:\n") else {
        return trials;
    };
    let Some(end) = source.find("\n; The render entry point clears this state") else {
        return trials;
    };
    if start >= end
        || source.contains("op45_")
        || source.lines().any(|s| {
            s.split_whitespace()
                .any(|w| !w.starts_with('.') && (w.contains(".left") || w.contains(".right")))
        })
    {
        return trials;
    }
    let body = &source[start..end];
    let units = catalog();
    let sites = sites(body, &units);
    for (name, mode) in [
        ("small", Mode::Small),
        ("fused", Mode::Fused),
        ("mixed", Mode::Mixed),
    ] {
        let mut asm = source.to_owned();
        asm.replace_range(start..end, &lower(body, &sites, mode));
        if !trials.iter().any(|(_, s)| *s == asm) {
            trials.push((name, asm))
        }
    }
    trials
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §45.2 – Jämför operationsgränser
    #[test]
    fn only_typed_float_pairs_with_sufficient_arguments_are_fused() {
        let mut code = [
            Inst {
                op: SUB,
                depth: 3,
                ..Inst::default()
            },
            Inst {
                op: MAX,
                depth: 2,
                ..Inst::default()
            },
        ];
        let unit = Unit::select(&code).unwrap();
        assert_eq!(unit.arithmetic, Some(SUB));
        assert_eq!(unit.limit, MAX);
        for i in 0..2 {
            code[i].int = true;
            assert!(Unit::select(&code).is_none());
            code[i].int = false;
        }
        code[0].op = RANDOM;
        assert!(Unit::select(&code).is_none());
        code[0].op = ADD;
        code[0].depth = 2;
        assert!(Unit::select(&code).is_none());
    }

    // SPEC.md §45.3 – Separat prototyp och korrekthet
    #[test]
    fn repeated_local_labels_are_scoped_and_incoming_branches_block_sharing() {
        let units = catalog();
        let fragment = Unit {
            arithmetic: Some(ADD),
            limit: MIN,
        }
        .emit(7);
        let body = format!("node_0:\n{fragment}    ret\nnode_1:\n{fragment}    ret\n");
        assert_eq!(sites(&body, &units).len(), 2);
        for guarded in [
            format!("node_0:\n    jmp .left7\n{fragment}"),
            format!("node_0:\n{fragment}    jmp .right7\n"),
        ] {
            assert!(sites(&guarded, &units).is_empty());
        }
        let external =
            format!("\n{body}    jmp node_0.left7\n; The render entry point clears this state\n");
        assert_eq!(operation_trials(&external).len(), 1);
    }

    // SPEC.md §45.3 – Separat prototyp och korrekthet
    #[test]
    fn stateful_instructions_and_unrounded_arithmetic_stay_inline() {
        let units = catalog();
        let limit = Unit {
            arithmetic: None,
            limit: MAX,
        }
        .emit(9);
        let src = format!("node_0:\n    fsubp st1, st0\n    call random_float\n{limit}    ret\n");
        let matches = sites(&src, &units);
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].unit.arithmetic, None);
        assert_eq!(lower(&src, &matches, Mode::Mixed), src);
        let fused = lower(&src, &matches, Mode::Fused);
        assert!(fused.contains("    fsubp st1, st0\n    call random_float\n    call op45_"));
        assert!(!fused.contains("fstp dword [ebx]"));
        assert_eq!(operation_trials("unsupported").len(), 1);
    }
}
