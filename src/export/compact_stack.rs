//! Final local rewrites on generated Float32 node bodies, before dispatch layout.
mod conditions;
mod indices;
mod integer;
mod memory;
mod operands;
mod select;
pub(super) use operands::percent_candidate;

use super::SongAsm;
use std::fmt::Write;

impl SongAsm {
    /// Keep the original stack plan and definition identities.
    /// Process operands after the local DSP passes. A fallback or an already
    /// transformed player has no eligible interval.
    pub fn compact_stack_ir(&self) -> Option<Self> {
        if self.dsp.is_empty()
            || !self.source.contains("; stack-ir: active\n")
            || self.source.contains("%define EXTENDED_PRECISION 1\n")
        {
            return None;
        }
        let body = self.source.get(self.dsp.clone())?;
        // Save the array cursor before adding any temporary register saves.
        // Integer rewrites cannot span an access through the saved cursor.
        let cached;
        let body = if self.source.contains("%define USE_NORMALIZED 1\n") {
            cached = cache_parameters(body);
            &cached
        } else {
            body
        };
        let code = fold_rounds(&integer::optimize(body));
        let code = indices::loops(&code);
        let code = indices::registers(&code);
        let code = conditions::boolean(&code);
        let code = conditions::zero(&code);
        let code = select::retain(&code);
        let code = select::minmax(&code, &self.source);
        let code = memory::direct(&code, &self.source);
        let prefix = &self.source[..self.dsp.start];
        let mut source = operands::transform(prefix, &code, &self.facts)
            .unwrap_or_else(|| format!("{prefix}{code}"));
        source.push_str(&self.source[self.dsp.end..]);
        prune_literals(&mut source);
        Some(Self {
            source,
            voices: self.voices,
            stolen: self.stolen,
            dsp: 0..0,
            facts: Default::default(),
        })
    }
}

// Labels around vm_tmp are symbolic. Count whole identifiers to distinguish
// e.g. literal_1 and literal_10. Keep the existing section and scratch layout.
fn prune_literals(source: &mut String) {
    let mut refs = std::collections::BTreeMap::new();
    for word in source.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        if word.starts_with("literal_") {
            *refs.entry(word).or_insert(0usize) += 1;
        }
    }
    *source = source
        .split_inclusive('\n')
        .filter(|line| {
            !line
                .split_once(": dd 0x")
                .is_some_and(|(key, _)| refs.get(key) == Some(&1))
        })
        .collect();
}

// The destination performs the same f32 conversion. EBX points at scratch,
// never at a live signal. Require immediate adjacency, including labels.
fn fold_rounds(body: &str) -> String {
    body.replace(
        "    fstp dword [ebx]\n    fld dword [ebx]\n    fstp dword [",
        "    fstp dword [",
    )
}

fn cache_parameters(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for block in body.split_inclusive("    jmp vm_next\n") {
        if let Some(rewritten) = cached_node(block) {
            out.push_str(&rewritten);
        } else {
            out.push_str(block);
        }
    }
    out
}

// Only single-entry node routines with a common fallthrough exit. Preserve
// the array cursor on the CPU stack. Its stride is applied after restoring it.
fn cached_node(block: &str) -> Option<String> {
    let (header, rest) = block.split_once(":\n")?;
    header.trim().strip_prefix("node_")?.parse::<usize>().ok()?;
    let code = rest.strip_suffix("    jmp vm_next\n")?;
    let mut core = code;
    for reg in ["esi", "ebp"] {
        if let Some(line) = core.lines().last()
            && let Some(n) = line.strip_prefix(&format!("    add {reg}, "))
        {
            n.parse::<u32>().ok()?;
            core = core.strip_suffix('\n')?.strip_suffix(line)?;
        }
    }
    // push/pop, mov, sub imm32 and lea with scaled index. Each use changes
    // a 14-byte mirror load to a 3- or 6-byte EBP-relative load.
    let mut array_reads = 0usize;
    let mut saved = 0;
    let mut result = format!(
        "{header}:\n    push ebp\n    mov ebp, esi\n    sub ebp, patches_data\n    lea ebp, [normalized+ebp*4]\n"
    );
    let mut lines = core.lines();
    while let Some(line) = lines.next() {
        let ins = line.trim();
        if let Some(num) = ins.strip_prefix("syn_normalized ") {
            let offset = num.parse::<u32>().ok()?.checked_mul(4)?;
            saved += if offset <= 127 { 11 } else { 8 };
            writeln!(result, "    fld dword [ebp+{offset}]").unwrap();
            continue;
        }
        match ins {
            "add eax, ebp" | "add ecx, ebp" => {
                array_reads += 1;
                writeln!(result, "    {}", ins.replace("ebp", "[esp]")).unwrap();
                continue;
            }
            "push eax" => {
                if lines.next()? != "    fild dword [esp]" || lines.next()? != "    pop eax" {
                    return None;
                }
                result.push_str("    push eax\n    fild dword [esp]\n    pop eax\n");
                continue;
            }
            "call vm_sin" | "call vm_sin_full" | "call vm_exp2" | "call vm_exp2_full"
            | "call vm_to_int" | "call vm_floor" | "call vm_fract" | "call vm_afract"
            | "call random_float" => {}
            _ if ins.contains("ebp")
                || ins.contains("esp")
                || ins.starts_with('%')
                || ins.starts_with("push")
                || ins.starts_with("pop")
                || ins.starts_with("call")
                || ins.starts_with("ret")
                || ins.ends_with(':') && !ins.starts_with('.')
                || ins.starts_with('j') && !ins.contains(" .")
                || ins.contains("esi") && !ins.contains("[esi") =>
            {
                return None;
            }
            _ => {}
        }
        writeln!(result, "{line}").unwrap();
    }
    let mut cost = 2 + 2 + 6 + 7 + array_reads;
    if array_reads > 0 {
        // [esp] adds a SIB byte. Even one such byte can turn a short
        // branch into a near one and affect other branch distances.
        // Each rewritten line emits at most one instruction (15 bytes).
        // Charge every jump that cannot be proven short, including
        // backward branches and jumps over other jumps.
        let labels: std::collections::BTreeMap<_, _> = core
            .lines()
            .enumerate()
            .filter_map(|(n, line)| Some((line.trim().strip_suffix(':')?, n)))
            .collect();
        for (n, line) in core.lines().enumerate() {
            if line.trim().starts_with('j') {
                let (_, target) = line.trim().split_once(' ')?;
                if n.abs_diff(*labels.get(target)?) > 8 {
                    cost += 4;
                }
            }
        }
    }
    if saved <= cost {
        return None;
    }
    result.push_str("    pop ebp\n");
    result.push_str(&rest[core.len()..]);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §68.4 – Precision och literaler
    #[test]
    fn prune_only_complete_unused_literal_names() {
        let used = "literal_10: dd 0x00000002\n    fld dword [ebx+literal_10-vm_tmp]\n";
        let mut text = format!("literal_1: dd 0x00000001\n{used}");
        prune_literals(&mut text);
        assert_eq!(text, used);
    }
    // SPEC.md §61.1 – Parameterbas
    #[test]
    fn use_one_base_only_for_profitable_single_entry_nodes() {
        let pair = "    syn_normalized 1\n    syn_normalized 2\n";
        let node = format!(
            "\nnode_1:\n{pair}    add eax, ebp\n    add ebp, 17\n    add esi, 3\n    jmp vm_next\n"
        );
        let out = cache_parameters(&node);
        assert!(out.contains("fld dword [ebp+4]\n    fld dword [ebp+8]"));
        assert!(out.contains("add eax, [esp]\n    pop ebp\n    add ebp, 17"));
        for other in [
            node.replace(pair, "    syn_normalized 1\n"),
            node.replace(pair, "    syn_normalized 32\n    syn_normalized 48\n"),
            node.replace("add eax, ebp", "lea ecx, [ebp+9]"),
            node.replace("add eax, ebp", "call common_1"),
            node.replace("add eax, ebp", "tail_1:"),
            node.replace("add eax, ebp", "jmp tail_1"),
            node.replace("add eax, ebp", "push eax"),
        ] {
            assert_eq!(cache_parameters(&other), other);
        }
    }

    // SPEC.md §61.1 – Parameterbas
    #[test]
    fn expanding_an_array_access_can_force_a_near_jump() {
        let node = format!(
            "node_0:\n    syn_normalized 1\n    syn_normalized 32\n    jz .end\n{}    add eax, ebp\n.end:\n    jmp vm_next\n",
            "    nop\n".repeat(125)
        );
        assert_eq!(cache_parameters(&node), node);
    }

    // SPEC.md §61.4 – Avrundning
    #[test]
    fn fold_only_an_immediate_float_store() {
        let pair = "    fstp dword [ebx]\n    fld dword [ebx]\n";
        let store = "    fstp dword [edx-4]\n";
        assert_eq!(fold_rounds(&format!("{pair}{store}")), store);
        for barrier in [
            ".at1:\n",
            "    fchs\n",
            "    call vm_exp2\n",
            "    fstp tword [vm_spill]\n",
        ] {
            let src = format!("{pair}{barrier}{store}");
            assert_eq!(fold_rounds(&src), src);
        }
    }
}
