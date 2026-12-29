//! Float32 selections emitted by stack::math. Track only the known suffix
//! of the x87 stack within a basic block. The bottom may hold live signals.
use std::collections::{HashMap, HashSet};

pub(super) fn retain(body: &str) -> String {
    rewrite(body, None)
}

pub(super) fn minmax(body: &str, source: &str) -> String {
    let numeric = source
        .lines()
        .filter_map(|line| {
            let (name, bits) = line.split_once(": dd 0x")?;
            let n = name.strip_prefix("literal_")?.parse::<usize>().ok()?;
            (!f32::from_bits(u32::from_str_radix(bits, 16).ok()?).is_nan()).then_some(n)
        })
        .collect();
    rewrite(body, Some(&numeric))
}

#[derive(Clone, Copy, PartialEq)]
enum Value {
    Numeric, // exact Float32, excludes NaN
    Float,   // exact Float32, possibly NaN
    Wide,    // must keep the rounding store and reload
}

fn rewrite(body: &str, numeric: Option<&HashSet<usize>>) -> String {
    use Value::*;
    let mut out = String::with_capacity(body.len());
    let mut stack = Vec::new();
    for node in body.split_inclusive("    jmp vm_next\n") {
        // NASM local labels are private to the node. Never remove an
        // internal destination if any other instruction refers to it.
        let mut refs = HashMap::new();
        for word in node.split_whitespace() {
            if word.starts_with(".left") || word.starts_with(".right") {
                *refs.entry(word).or_insert(0) += 1;
            }
        }
        let lines: Vec<_> = node.split_inclusive('\n').collect();
        let mut rest = lines.as_slice();
        stack.clear();
        let mut cached = false;
        while let Some((&line, tail)) = rest.split_first() {
            let ins = line.trim();
            if ins == "fucomi st0, st0"
                && let Some((count, max)) = selection(rest, &refs)
            {
                let right = stack.pop().unwrap_or(Wide);
                let left = stack.pop().unwrap_or(Wide);
                stack.push(match (left, right) {
                    (Wide, _) | (_, Wide) => Wide,
                    (Numeric, _) | (_, Numeric) => Numeric,
                    _ => Float,
                });
                if numeric.is_some() {
                    emit(&mut out, max, left == Numeric);
                } else {
                    out.extend(rest[..count].iter().copied());
                }
                rest = &rest[count..];
                continue;
            }
            if numeric.is_none()
                && matches!(stack.last(), Some(Numeric | Float))
                && let Some(addr) = ins.strip_prefix("fstp dword ")
                && tail
                    .first()
                    .and_then(|l| l.trim().strip_prefix("fld dword "))
                    == Some(addr)
            {
                out.push_str(&line.replacen("fstp ", "fst ", 1));
                rest = &tail[1..];
                continue;
            }
            match ins {
                "fldz" | "fld1" => stack.push(Numeric),
                "lea ebp, [normalized+ebp*4]" => cached = true,
                "fchs" | "fabs" | "fst dword [ebx]" => {}
                "call vm_exp2" | "call vm_fract" => {
                    stack.pop();
                    stack.push(Float);
                }
                "faddp st1, st0" | "fsubp st1, st0" | "fmulp st1, st0" | "fdivp st1, st0" => {
                    stack.pop();
                    stack.pop();
                    stack.push(Wide);
                }
                _ if ins.starts_with("fstp dword ") => {
                    stack.pop();
                }
                _ if ins.starts_with("fld dword ") => {
                    let literal = ins
                        .strip_prefix("fld dword [ebx+literal_")
                        .and_then(|s| s.strip_suffix("-vm_tmp]"))
                        .and_then(|n| n.parse::<usize>().ok());
                    let parameter = cached
                        && ins
                            .strip_prefix("fld dword [ebp+")
                            .and_then(|s| s.strip_suffix(']'))
                            .is_some_and(|s| s.parse::<u32>().is_ok());
                    stack.push(
                        if parameter
                            || literal.is_some_and(|n| numeric.is_some_and(|set| set.contains(&n)))
                        {
                            Numeric
                        } else {
                            Float
                        },
                    );
                }
                _ => {
                    stack.clear();
                    if ins.contains("ebp") {
                        cached = false;
                    }
                }
            }
            out.push_str(line);
            rest = tail;
        }
    }
    out
}

fn selection(lines: &[&str], refs: &HashMap<&str, usize>) -> Option<(usize, bool)> {
    let n = lines
        .get(1)?
        .trim()
        .strip_prefix("jp .left")?
        .parse::<usize>()
        .ok()?;
    let max = lines.get(3)?.trim().starts_with("jp ");
    let left = format!(".left{n}");
    let right = format!(".right{n}");
    if refs.get(left.as_str()) != Some(&1)
        || refs.get(right.as_str()) != Some(&(1 + usize::from(max)))
    {
        return None;
    }
    let branch = if max {
        format!("    jp {right}\n    ja")
    } else {
        "    jb".into()
    };
    let expected = format!(
        "    fucomi st0, st0\n    jp {left}\n    fucomi st0, st1\n{branch} {right}\n{left}:\n    fxch st1\n{right}:\n    fstp st1\n"
    );
    let count = expected.lines().count();
    lines
        .get(..count)?
        .iter()
        .copied()
        .eq(expected.split_inclusive('\n'))
        .then_some((count, max))
}

fn emit(out: &mut String, max: bool, numeric_left: bool) {
    // ST0 = right, ST1 = left. A NaN on the right always selects the
    // left, even for two NaNs. Equal values must keep the left sign bit.
    if !numeric_left {
        out.push_str("    fucomi st0, st0\n    fcmovu st0, st1\n");
    }
    if max && !numeric_left {
        // Compare left against right so unordered (only left is NaN)
        // and less-than both select right, whereas equality keeps left.
        out.push_str("    fxch st1\n    fucomi st0, st1\n    fcmovb st0, st1\n");
    } else {
        out.push_str("    fucomi st0, st1\n");
        if max {
            out.push_str("    fcmovbe st0, st1\n");
        } else {
            out.push_str("    fcmovnb st0, st1\n");
            if numeric_left {
                out.push_str("    fcmovu st0, st1\n");
            }
        }
    }
    out.push_str("    fstp st1\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn select(max: bool) -> String {
        let branch = if max { "jp .right5\n    ja" } else { "jb" };
        format!(
            "    fucomi st0, st0\n    jp .left5\n    fucomi st0, st1\n    {branch} .right5\n.left5:\n    fxch st1\n.right5:\n    fstp st1\n"
        )
    }

    // SPEC.md §64.1 – Flyttal
    #[test]
    fn selected_operand_keeps_its_bits() {
        let values = [
            0.,
            -0.,
            -1.,
            1.,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NAN,
            f32::from_bits(0xffc00012),
        ];
        for max in [false, true] {
            for left in values {
                let load = "    fld dword [ebx+literal_10-vm_tmp]\n    fld dword [edx+4]\n";
                let literal = format!("literal_10: dd 0x{:08x}", left.to_bits());
                for src in ["", &literal] {
                    let code = minmax(&format!("{load}{}", select(max)), src);
                    for right in values {
                        let keep_left =
                            right.is_nan() || if max { left >= right } else { left <= right };
                        let expected = if keep_left { left } else { right };
                        let (mut a, mut b) = (right, left);
                        let (mut cf, mut pf, mut zf) = (false, false, false);
                        for op in code.strip_prefix(load).unwrap().lines().map(str::trim) {
                            let take = match op {
                                "fucomi st0, st0" | "fucomi st0, st1" => {
                                    let rhs = if op.ends_with("st0") { a } else { b };
                                    pf = a.is_nan() || rhs.is_nan();
                                    cf = pf || a < rhs;
                                    zf = pf || a == rhs;
                                    continue;
                                }
                                "fxch st1" => {
                                    std::mem::swap(&mut a, &mut b);
                                    continue;
                                }
                                "fcmovu st0, st1" => pf,
                                "fcmovbe st0, st1" => cf || zf,
                                "fcmovnb st0, st1" => !cf,
                                "fcmovb st0, st1" => cf,
                                "fstp st1" => break,
                                _ => panic!("unexpected instruction {op}"),
                            };
                            if take {
                                a = b;
                            }
                        }
                        assert_eq!(a.to_bits(), expected.to_bits(), "{left} {right} {code}");
                    }
                }
            }
        }
    }

    // SPEC.md §64.1 – Flyttal, §64.4 – Verifiering
    #[test]
    fn only_keep_exact_values_across_private_selections() {
        let pair = "    fstp dword [edx+8]\n    fld dword [edx+8]\n";
        let input = format!("    fldz\n    fld dword [edx-4]\n{}{pair}", select(true));
        assert!(retain(&input).ends_with("    fst dword [edx+8]\n"));
        for extra in ["    jp .left5\n", "    ja .right5\n"] {
            let other = format!("{extra}{input}");
            assert_eq!(minmax(&other, ""), other);
            assert_eq!(retain(&other), other);
        }
        for other in [
            input.replace("fldz", "fild dword [edi]"),
            input.replace("fldz", "fldz\n.at1:"),
            input.replace("fld dword [edx+8]", "fld dword [edx+0]"),
            format!("    fld1\n    fld1\n    faddp st1, st0\n{pair}"),
        ] {
            assert_eq!(retain(&other), other);
        }
    }
}
