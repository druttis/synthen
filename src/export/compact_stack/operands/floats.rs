//! Shorten a repeated Float32 field only when all calls to the routine fit.
use super::{Node, rebase, remove};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const BASE: &str =
    "    mov edx, esi\n    sub edx, patches_data\n    lea edx, [normalized+edx*4]\n";

pub(super) fn optimize(node: &mut Node, normalized: bool) {
    let fields: BTreeSet<_> = node
        .code
        .lines()
        .filter_map(|s| field(s).map(|(_, i)| i))
        .collect();
    for offset in fields {
        if let Some(shorter) = trial(node, offset, normalized) {
            *node = shorter;
            return;
        }
    }
}

pub(super) fn field(line: &str) -> Option<(&str, usize)> {
    let (op, disp) = line.trim().split_once(" dword [esi")?;
    if !matches!(op, "fld" | "fadd" | "fsub" | "fmul" | "fdiv") {
        return None;
    }
    let disp = disp.strip_suffix(']')?;
    Some((
        op,
        if disp.is_empty() {
            0
        } else {
            disp.strip_prefix('+')?.parse().ok()?
        },
    ))
}

fn scaled(bits: u32) -> Option<u8> {
    let byte = (f32::from_bits(bits) * 64.) as i8;
    // Bit equality also excludes negative zero, infinities and all NaNs.
    ((byte as f32 / 64.).to_bits() == bits).then_some(byte as u8)
}

fn trial(node: &Node, offset: usize, normalized: bool) -> Option<Node> {
    let end = offset.checked_add(4)?;
    let values: Vec<_> = node
        .rows
        .iter()
        .map(|row| Some(u32::from_le_bytes(row.get(offset..end)?.try_into().ok()?)))
        .collect::<Option<_>>()?;
    let lines: Vec<_> = node.code.lines().collect();
    let mut sites = BTreeMap::new();
    let mut scale = normalized
        && offset < 32
        && !node.code.contains("dx")
        && !node.code.lines().any(|line| {
            matches!(
                line.split_whitespace().next(),
                Some("call" | "cdq" | "cwd" | "div" | "idiv" | "mul" | "imul" | "popad")
            )
        })
        && !node.code.contains(" dl")
        && !node.code.contains(" dh");
    for (i, &line) in lines.iter().enumerate() {
        if let Some((op, at)) = field(line)
            && at == offset
        {
            // Both factors originate in binary32. A product and its half
            // fit exactly in extended precision. NaN propagates unchanged
            // through doubling, with no store between FMUL and FADD.
            scale &= op == "fmul" && i > 0 && lines[i - 1].starts_with("    fld dword [");
            sites.insert(i, op);
        }
    }
    // Hide the recognized accesses and prove no other read overlaps any
    // part of the field, including the byte reused as payload or index.
    let remaining: String = node
        .code
        .split_inclusive('\n')
        .enumerate()
        .filter_map(|(i, s)| (!sites.contains_key(&i)).then_some(s))
        .collect();
    rebase(&remaining, node.rows.first()?.len(), offset, end)?;
    let mut cost = branch_cost(&lines, &sites)?;
    let mut out = node.clone();
    let mut code = lines.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    if scale
        && let Some(bytes) = values
            .iter()
            .copied()
            .map(scaled)
            .collect::<Option<Vec<_>>>()
    {
        cost += 15 + sites.len() * 2;
        for &i in sites.keys() {
            code[i] = format!("    fmul dword [edx+{}]\n    fadd st0, st0", offset * 4);
        }
        for (row, byte) in out.rows.iter_mut().zip(bytes) {
            row[offset] = byte;
        }
    } else {
        scale = false;
        let mut table = Vec::new();
        let mut ids = BTreeMap::new();
        for (row, bits) in out.rows.iter_mut().zip(values) {
            let next = ids.len();
            row[offset] = (*ids.entry(bits).or_insert_with(|| {
                table.extend(bits.to_le_bytes());
                next
            }))
            .try_into()
            .ok()?;
        }
        let label = format!("operand_values_{}", node.id);
        cost += table.len();
        for (&i, op) in &sites {
            // Only forward edges are accepted. ECX is scratch at dispatch.
            let save = lines[i + 1..].iter().any(|s| {
                s.contains("cx") || s.contains(" cl") || s.contains(" ch") || s.contains("loop")
            });
            let (push, pop) = if save {
                ("    push ecx\n", "\n    pop ecx")
            } else {
                ("", "")
            };
            cost += 8 + 2 * usize::from(save);
            code[i] = format!(
                "{push}    movzx ecx, byte [esi+{offset}]\n    {op} dword [{label}+ecx*4]{pop}"
            );
        }
        let bytes = table
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        out.data.push_str(&format!("{label}: db {bytes}\n"));
    }
    // In the JMP player the final backwards jump to vm_next can grow
    // from a short branch to a near one when this routine gets longer.
    if cost + 3 >= node.rows.len() * 3 {
        return None;
    }
    out.code = code.join("\n") + "\n";
    if !remove(&mut out, offset + 1, 3) {
        return None;
    }
    if scale {
        out.code.insert_str(0, BASE);
    }
    Some(out)
}

// Charge a possible short-to-near expansion for every jump over new
// instructions, including an earlier jump over an expanded jump.
pub(super) fn branch_cost(lines: &[&str], sites: &BTreeMap<usize, &str>) -> Option<usize> {
    let mut labels = BTreeMap::new();
    let mut growth = lines.len();
    let mut cost = 0;
    for (i, line) in lines.iter().enumerate().rev() {
        let ins = line.trim();
        if sites.contains_key(&i) {
            growth = i;
        } else if let Some(label) = ins.strip_suffix(':') {
            labels.insert(label, i);
        } else if ins.starts_with('j') && ins != "jmp vm_next" {
            let (_, target) = ins.split_once(' ')?;
            if *labels.get(target)? > growth {
                growth = i;
                cost += 4;
            }
        } else if ins.starts_with("loop") {
            return None;
        }
    }
    Some(cost)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(values: impl IntoIterator<Item = f32>) -> Node {
        Node {
            id: 17,
            code: "    fld dword [edi+8]\n    fmul dword [esi+1]\n    fstp dword [edi+12]\n    add esi, 5\n    jmp vm_next\n".into(),
            rows: values.into_iter().map(|value| {
                let mut row = vec![3];
                row.extend(value.to_le_bytes());
                row
            }).collect(),
            data: String::new(),
        }
    }

    // SPEC.md §66.1 – Exakta flyttalsoperander
    #[test]
    fn scaled_signed_endpoints_and_non_representable_values() {
        let mut node = example((-128..=127).map(|n| n as f32 / 64.));
        optimize(&mut node, true);
        assert!(node.code.contains("fmul dword [edx+4]\n    fadd st0, st0"));
        assert!(node.code.contains("add esi, 2"));
        for (row, n) in node.rows.iter().zip(-128..=127) {
            assert_eq!(row, &[3, n as u8]);
        }
        for invalid in [-0., 2., -2.015625, 0.1, f32::NAN, f32::INFINITY] {
            let mut other = example((0..10).map(|n| n as f32 / 64.).chain([invalid]));
            let original = other.clone();
            optimize(&mut other, true);
            assert_eq!(other.code, original.code);
            assert_eq!(other.rows, original.rows);
        }
    }

    // SPEC.md §66.1 – Exakta flyttalsoperander
    #[test]
    fn table_shares_only_identical_bits() {
        let values = [
            0.,
            -0.,
            f32::from_bits(0xffc00012),
            f32::from_bits(0x7fc00013),
        ];
        let mut node = example(values.into_iter().cycle().take(24));
        optimize(&mut node, false);
        assert!(node.code.contains("fmul dword [operand_values_17+ecx*4]"));
        let packed = node
            .data
            .trim()
            .strip_prefix("operand_values_17: db ")
            .unwrap()
            .split(", ")
            .map(|s| s.parse::<u8>().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            packed,
            values
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>()
        );
        for (i, row) in node.rows.iter().enumerate() {
            assert_eq!(row, &[3, (i % 4) as u8]);
        }
    }

    // SPEC.md §66.4 – Integration och verifiering
    #[test]
    fn reject_aliasing_reads_and_unsafe_scaling() {
        for line in [
            "    syn_normalized 1",
            "    fld dword [ebp+4]",
            "    movzx ecx, byte [esi+1]",
            "    movzx ecx, byte [esi+3]",
            "    fld dword [edx+4]",
            "    call vm_exp2",
            "    jmp eax",
        ] {
            let mut node = example((0..12).map(|n| n as f32 / 64.));
            node.code.insert_str(0, &format!("{line}\n"));
            if line.contains("ebp") {
                node.code.insert_str(0, super::super::MIRROR);
                node.code = node.code.replace("    add esi", "    pop ebp\n    add esi");
            }
            let original = node.clone();
            optimize(&mut node, true);
            assert_eq!(node.code, original.code, "{line}");
            assert_eq!(node.rows, original.rows);
        }
    }
}
