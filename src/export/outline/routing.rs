//! Peepholes for the raw node emitter, before assigning blocks to runtimes.
//! Keep the original order and never increase the live x87 stack depth.
use crate::stack::routing::Route;
use std::fmt::Write;

const STORE: &str = "fstp dword [ebx]";
const LOAD: &str = "fld dword [ebx]";

fn binary(line: &str) -> Option<&'static str> {
    match line {
        "faddp st1, st0" => Some("fadd"),
        "fsubp st1, st0" => Some("fsub"),
        "fmulp st1, st0" => Some("fmul"),
        "fdivp st1, st0" => Some("fdiv"),
        _ => None,
    }
}

// Only the emitter's scalar memory forms. Never track ESP, an array
// subscript, or an expression whose address depends on the instruction.
fn scalar(address: &str) -> bool {
    let Some(mem) = address.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return false;
    };
    matches!(
        mem,
        "edi+ecx*4" | "frame_input" | "frame_input+4" | "frame_velocity"
    ) || ["edi+", "esi+", "edx+", "edx-", "project_data+"]
        .iter()
        .any(|base| mem.strip_prefix(base).is_some_and(super::decimal))
        || mem
            .strip_prefix("ebx+literal_")
            .and_then(|s| s.strip_suffix("-vm_tmp"))
            .is_some_and(super::decimal)
}

/// Stack entries are a known suffix, youngest last. A named entry denotes
/// an exact copy of a stored f32. Dropping knowledge at a barrier emits no
/// instruction and leaves all incoming stack values in place.
pub(in crate::export) fn transform(body: &str, round: bool, route: bool) -> Option<String> {
    let mut out = String::new();
    let mut stack: Vec<Option<&str>> = Vec::with_capacity(8);
    let mut lines = body.lines().peekable();
    let mut changed = false;
    while let Some(line) = lines.next() {
        let op = line.trim();
        let next = lines.peek().map_or("", |s| s.trim());
        if round && op == STORE && next == LOAD {
            let after = lines.clone().nth(1).map_or("", str::trim);
            // Both start by rounding ST0 to the same scratch word. Neither
            // may observe an earlier scratch value.
            if matches!(after, "call vm_to_int" | STORE) {
                lines.next();
                changed = true;
                continue;
            }
            if let Some(arithmetic) = binary(after) {
                // The right operand must still be rounded to f32, including
                // its exponent. Consume that word directly with the left
                // operand in ST0, preserving subtraction/division order.
                writeln!(out, "{line}\n    {arithmetic} dword [ebx]").unwrap();
                lines.next();
                lines.next();
                stack.clear();
                changed = true;
                continue;
            }
        }
        if route && let Some(src) = op.strip_prefix("fld dword ").filter(|s| scalar(s)) {
            if let Some(arithmetic) = binary(next) {
                // The producer stays live. Reading the right input directly
                // also works when the original FLD used the eighth register.
                writeln!(out, "    {arithmetic} dword {src}").unwrap();
                lines.next();
                stack.pop();
                stack.push(None);
                changed = true;
                continue;
            }
            if stack.len() < 8 {
                let reuse = stack.iter().rev().position(|&slot| slot == Some(src));
                stack.push(Some(src));
                if let Some(depth) = reuse {
                    Route::Pick(depth).emit(&mut out);
                    changed = true;
                    continue;
                }
            } else {
                stack.clear();
            }
        } else if route
            && let Some(dst) = op.strip_prefix("fstp dword ").filter(|s| scalar(s))
            && next.strip_prefix("fld dword ") == Some(dst)
            && stack.last().is_some_and(Option::is_some)
        {
            // Preserve persistent storage and other readers. FST alone is
            // safe only for an already exact f32, never for a computed ST0.
            Route::Keep(dst).emit(&mut out);
            lines.next();
            stack.clear();
            stack.push(Some(dst));
            changed = true;
            continue;
        } else if route && matches!(op, "fld1" | "fldz") && stack.len() < 8 {
            stack.push(Some(op));
        } else if route && binary(op).is_some() && stack.len() >= 2 {
            stack.pop();
            *stack.last_mut().unwrap() = None;
        } else {
            // Includes labels, calls, comparisons, writes, conversions and
            // changes to base registers. No assumption about aliases survives.
            stack.clear();
        }
        writeln!(out, "{line}").unwrap();
    }
    changed.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §24.5 – Färre x87-avrundningar
    #[test]
    fn keep_the_rounding_point_and_operand_order() {
        let pair = format!("    {STORE}\n    {LOAD}\n");
        for op in ["fadd", "fmul", "fsub", "fdiv"] {
            let body = format!("{pair}    {op}p st1, st0\n");
            let expected = format!("    {STORE}\n    {op} dword [ebx]\n");
            assert_eq!(transform(&body, true, false), Some(expected));
            assert_eq!(transform(&body, false, true), None);
        }
        for barrier in [
            "fucomip st0, st1",
            "fistp dword [edi+4]",
            "call vm_floor",
            ".next:",
        ] {
            assert_eq!(
                transform(&format!("{pair}    {barrier}\n"), true, true),
                None
            );
        }
        let cast = "    call vm_to_int\n";
        assert_eq!(
            transform(&format!("{pair}{cast}"), true, false).unwrap(),
            cast
        );
    }

    // SPEC.md §24.6 – Stackbaserad signalrouting
    #[test]
    fn exact_store_preserves_shared_output_and_computed_store_still_rounds() {
        let copy = "    fstp dword [edi+4]\n    fld dword [edi+4]\n";
        let src = "    fld dword [edx-4]\n";
        let body = format!("{src}{copy}{copy}");
        let result = transform(&body, false, true).unwrap();
        assert_eq!(
            result,
            format!("{src}    fst dword [edi+4]\n    fst dword [edi+4]\n")
        );
        assert_eq!(transform(&body, true, false), None);
        let body = format!("{src}    fld1\n    faddp st1, st0\n{copy}");
        assert_eq!(transform(&body, true, true), None);
    }

    // SPEC.md §24.6 – Stackbaserad signalrouting
    #[test]
    fn stop_at_aliases_and_control_flow_and_never_request_a_ninth_register() {
        let src = "    fld dword [edi+8]\n";
        for barrier in [
            ".branch:",
            "call random_float",
            "mov edi, eax",
            "fst dword [edx+4]",
            "fxch st1",
        ] {
            assert_eq!(
                transform(&format!("{src}    {barrier}\n{src}"), true, true),
                None
            );
        }
        let push = "    fld1\n";
        let full = format!("{src}{}{src}", push.repeat(6));
        assert_eq!(
            transform(&full, false, true).unwrap(),
            format!("{src}{}    fld st6\n", push.repeat(6))
        );
        let overflow = format!("{src}{}{src}", push.repeat(7));
        assert_eq!(transform(&overflow, false, true), None);
        let last = format!("{overflow}    fdivp st1, st0\n");
        assert_eq!(
            transform(&last, false, true).unwrap(),
            format!("{src}{}    fdiv dword [edi+8]\n", push.repeat(7))
        );
    }
}
