//! Fold only adjacent right operands in typed Float32 node code.
use std::fmt::Write;

pub(super) fn direct(body: &str, source: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut lines = body.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if let Some(addr) = line
            .strip_prefix("    fld dword [")
            .and_then(|s| s.strip_suffix("]\n"))
            && let Some(op) = lines
                .peek()
                .and_then(|s| s.strip_prefix("    "))
                .and_then(|s| s.strip_suffix("p st1, st0\n"))
            && matches!(op, "fadd" | "fsub" | "fmul" | "fdiv")
            && safe(addr, &out, source)
        {
            // ST1 op ST0 becomes ST0 op [mem]. The preceding Float32
            // store, including any required intermediate rounding, stays.
            writeln!(out, "    {op} dword [{addr}]").unwrap();
            lines.next();
        } else {
            out.push_str(line);
        }
    }
    out
}

fn safe(addr: &str, before: &str, source: &str) -> bool {
    // FLD quiets a signalling NaN before arithmetic. Only accept typed
    // float slots (zero, numeric initializers or FST results), normalized
    // parameters and numeric patch operands. Never infer a type for raw
    // indexed memory. Check pooled bits separately, since literals can be
    // shared with integer data.
    if addr == "ebx" {
        return before.ends_with("    fstp dword [ebx]\n");
    }
    if let Some(id) = addr
        .strip_prefix("ebx+literal_")
        .and_then(|s| s.strip_suffix("-vm_tmp"))
        && let Ok(id) = id.parse::<usize>()
    {
        let prefix = format!("\nliteral_{id}: dd 0x");
        return source
            .split_once(&prefix)
            .and_then(|(_, data)| data.lines().next())
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .is_some_and(|bits| !f32::from_bits(bits).is_nan());
    }
    ["edx+", "edx-", "edi+", "ebp+", "esi+"].iter().any(|base| {
        addr.strip_prefix(base)
            .is_some_and(|n| n.parse::<u32>().is_ok())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §64.1 – Flyttal
    #[test]
    fn keep_rounding_and_operand_order() {
        for op in ["fadd", "fmul", "fdiv", "fsub"] {
            let code = format!("    fstp dword [ebx]\n    fld dword [ebx]\n    {op}p st1, st0\n");
            assert_eq!(
                direct(&code, ""),
                format!("    fstp dword [ebx]\n    {op} dword [ebx]\n")
            );
        }
    }

    // SPEC.md §64.1 – Flyttal
    #[test]
    fn reject_other_paths_and_raw_bits() {
        let code = "    fld dword [edx-4]\n    fsubp st1, st0\n";
        assert_eq!(direct(code, ""), "    fsub dword [edx-4]\n");
        for bad in [
            code.replace("fsubp", "fsubrp"),
            code.replace("st1", "st2"),
            code.replace("    fsubp", ".target:\n    fsubp"),
            code.replace("edx-4", "edi+ecx*4"),
            code.replace("edx-4", "ebx+literal_0-vm_tmp"),
        ] {
            assert_eq!(direct(&bad, "\nliteral_0: dd 0x7f800001\n"), bad);
        }
    }
}
