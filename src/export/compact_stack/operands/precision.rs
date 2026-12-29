//! Exact powers of two change only the exponent inside the normal range.
use super::{MIRROR, literal};

fn exponent(line: &str, op: &str, prefix: &str) -> Option<i32> {
    let bits = literal(prefix, line.strip_prefix(op)?)? & 0x7fff_ffff;
    let e = bits >> 23;
    (bits & 0x7fffff == 0 && (1..255).contains(&e)).then_some(e as i32 - 127)
}

const ROUND: [&str; 2] = ["fstp dword [ebx]", "fld dword [ebx]"];

fn exact(code: &[&str], i: usize, prefix: &str, mirror: bool) -> bool {
    let (before, after) = code.split_at(i);
    let Some(after) = after.strip_prefix(&ROUND) else {
        return false;
    };
    // The integer is exact on x87. For every nonzero i32, including
    // INT_MIN, both the scaled value and its rounding are normal.
    if let [.., load] = before
        && load.starts_with("fild dword [")
        && let [op, store, ..] = after
        && store.starts_with("fstp dword [")
        && let Some(e) = exponent(op, "fmul dword ", prefix)
            .or_else(|| exponent(op, "fdiv dword ", prefix).map(|p| -p))
    {
        return (-126..=96).contains(&e);
    }
    let Some((&mul, prev)) = before.split_last() else {
        return false;
    };
    // Scaling an f32 up is exact even for a subnormal input. In the
    // overflow case the first unrepresentable result is at least 2^128.
    // Adding a normalized byte (magnitude <= 1) cannot bring that back
    // across the overflow threshold before the immediately following store.
    if mirror
        && prev.ends_with(&ROUND)
        && exponent(mul, "fmul dword ", prefix).is_some_and(|e| e >= 0)
        && let [add, store, ..] = after
        && add
            .strip_prefix("fadd dword [ebp+")
            .and_then(|s| s.strip_suffix(']'))
            .is_some_and(|n| n.parse::<u32>().is_ok_and(|v| v % 4 == 0))
        && store.starts_with("fstp dword [")
    {
        return true;
    }

    // A numeric clamp feeds a just-stored scalar. Only carry its range
    // over straight-line reads and scratch stores, with no possible writes
    // to the scalar, register changes, jumps or additional entry points.
    let Some(slot) = mul.strip_prefix("fmul dword [edx") else {
        return false;
    };
    let Some((&load, earlier)) = prev.split_last() else {
        return false;
    };
    let Some(e) = exponent(load, "fld dword ", prefix) else {
        return false;
    };
    if e < 0 {
        return false;
    }
    let store = format!("fstp dword [edx{slot}");
    let Some(j) = earlier.iter().rposition(|&s| s == store) else {
        return false;
    };
    if earlier[j + 1..].iter().any(|s| {
        !matches!(*s, "fstp dword [ebx]" | "fld1" | "fldz" | "fabs")
            && ![
                "fld dword [",
                "fmul dword [",
                "fsub dword [",
                "fadd dword [",
            ]
            .iter()
            .any(|p| s.starts_with(p))
    }) {
        return false;
    }
    let Some(inputs) = earlier[..j].strip_suffix(&[
        "fucomi st0, st1",
        "fcmovbe st0, st1",
        "fstp st1",
        "fucomi st0, st1",
        "fcmovnb st0, st1",
        "fcmovu st0, st1",
        "fstp st1",
    ]) else {
        return false;
    };
    let [
        ..,
        upper,
        lower,
        value,
        add,
        "fstp dword [ebx]",
        "fld dword [ebx]",
    ] = inputs
    else {
        return false;
    };
    if !value.starts_with("fld dword [") || !add.starts_with("fadd dword [") {
        return false;
    }
    [upper, lower].iter().all(|l| {
        l.strip_prefix("fld dword ")
            .and_then(|addr| literal(prefix, addr))
            .is_some_and(|bits| {
                let x = f32::from_bits(bits);
                x.is_finite() && (x.abs() as f64) * 2f64.powi(e) <= f32::MAX as f64
            })
    })
}

pub(super) fn optimize(body: &str, prefix: &str) -> String {
    let mut code: Vec<_> = body.lines().map(str::trim).collect();
    let mut out = String::with_capacity(body.len());
    let mut skip = false;
    for (i, line) in body.split_inclusive('\n').enumerate() {
        if skip {
            skip = false;
            continue;
        }
        if code[i] == ROUND[0] && exact(&code, i, prefix, body.starts_with(MIRROR)) {
            // Later proofs may rely only on surviving rounding points.
            code[i] = "";
            skip = true;
        } else {
            out.push_str(line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §68.4 – Precision och literaler
    #[test]
    fn require_normal_range_and_final_store() {
        let src = "\nliteral_9: dd 0xcf000000\n";
        let code = "    fild dword [edi]\n    fstp dword [ebx]\n    fld dword [ebx]\n    fdiv dword [ebx+literal_9-vm_tmp]\n    fstp dword [edx+4]\n";
        assert!(!optimize(code, src).contains("[ebx]"));
        for bits in ["00000000", "00800000", "7fc00000", "cf000001", "7f000000"] {
            assert_eq!(optimize(code, &src.replace("cf000000", bits)), code);
        }
        let other = code.replace("fstp dword [edx+4]", "call vm_fract");
        assert_eq!(optimize(&other, src), other);
    }
    // SPEC.md §68.4 – Precision och literaler
    #[test]
    fn only_a_bounded_addend_can_follow_upscaling() {
        let src = "\nliteral_3: dd 0x43000000\n";
        let code = format!(
            "{MIRROR}    fstp dword [ebx]\n    fld dword [ebx]\n    fmul dword [ebx+literal_3-vm_tmp]\n    fstp dword [ebx]\n    fld dword [ebx]\n    fadd dword [ebp+8]\n    fstp dword [edx+4]\n"
        );
        assert_eq!(optimize(&code, src).matches("fld dword [ebx]").count(), 1);
        // 16_777_217 * 2 + 0.5 changes by one ULP if both rounds vanish.
        let overlap = code.replace(MIRROR, &format!("{MIRROR}    fild dword [edx+4]\n"));
        let result = optimize(&overlap, &src.replace("43000000", "40000000"));
        assert!(result.contains("fstp dword [ebx]\n    fld dword [ebx]\n    fadd"));
        for bad in [
            code.replace("ebp+8", "edi+8"),
            code.replace(MIRROR, ""),
            code.replace("fadd dword [ebp+8]", "call vm_fract"),
        ] {
            assert_eq!(optimize(&bad, src), bad);
        }
    }
}
