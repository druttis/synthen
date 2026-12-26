//! Share straight-line runs after x87 register selection and rounding.
//! The only input is the sequence of DSP bodies produced by the node emitter.
use super::OutlineMode;
use std::{collections::BTreeMap, fmt::Write};

// Bound both the window size and number of routines. Longer matches are
// preferred, even across node types. Crinkler decides if the result wins.
const MAX_LENGTH: usize = 32;
const MAX_ROUTINES: usize = 128;
// Cap the number of distinct windows per length. A long run containing
// many different operands could otherwise need 32 keys per instruction.
const MAX_KEYS: usize = 16_384;

// A site can supply a single address. EAX is saved around the call, so the
// body must not refer to it or to the caller's stack. No instruction in the
// whitelist modifies integer flags or can transfer control.
#[derive(Clone, Copy)]
struct Instruction<'a> {
    text: &'a str,
    address: Option<&'a str>,
}

fn decimal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn instruction(line: &str) -> Option<Instruction<'_>> {
    let text = line.trim();
    let address = match text {
        "fld1" | "fldz" | "fabs" | "fchs" | "fsin" | "fxch st1" | "fld st0" | "fstp st0"
        | "fstp st1" | "faddp st1, st0" | "fsubp st1, st0" | "fmulp st1, st0"
        | "fdivp st1, st0" => None,
        _ => {
            let (opcode, mem) = text.split_once(" dword [")?;
            if !matches!(
                opcode,
                "fld"
                    | "fst"
                    | "fstp"
                    | "fild"
                    | "fistp"
                    | "fmul"
                    | "fadd"
                    | "fdiv"
                    | "fsub"
                    | "fsubr"
                    | "fdivr"
                    | "fiadd"
            ) {
                return None;
            }
            let mem = mem.strip_suffix(']')?;
            if mem == "ebx" || mem.strip_prefix("project_data+").is_some_and(decimal) {
                // Both are shared by all invocations. Keep their exact address
                // in the key, even when other operands are parameterized.
                None
            } else if mem.strip_prefix("edi+").is_some_and(decimal)
                || mem.strip_prefix("edx+").is_some_and(decimal)
                || mem
                    .strip_prefix("ebx+literal_")
                    .and_then(|s| s.strip_suffix("-vm_tmp"))
                    .is_some_and(decimal)
            {
                Some(mem)
            } else {
                return None;
            }
        }
    };
    Some(Instruction { text, address })
}

#[derive(Clone, Copy)]
struct Site<'a> {
    start: usize,
    argument: Option<&'a str>,
}

/// A key omits only the selected address, at every use of that address.
/// The trailing '[' cannot occur at the end of a complete instruction.
fn key<'a>(block: &[Option<Instruction<'a>>], argument: Option<&str>) -> Vec<&'a str> {
    block
        .iter()
        .flatten()
        .map(|ins| {
            if argument.is_some() && ins.address == argument {
                &ins.text[..=ins.text.find('[').unwrap()]
            } else {
                ins.text
            }
        })
        .collect()
}

fn groups<'a>(
    code: &[Option<Instruction<'a>>],
    len: usize,
    parameterized: bool,
) -> Vec<(Vec<&'a str>, Vec<Site<'a>>)> {
    let mut groups = BTreeMap::<Vec<&str>, Vec<Site>>::new();
    for (start, window) in code.windows(len).enumerate() {
        if window.iter().any(Option::is_none) {
            continue;
        }
        let mut add = |argument| {
            let shape = key(window, argument);
            let site = Site { start, argument };
            if groups.len() < MAX_KEYS {
                groups.entry(shape).or_default().push(site);
            } else if let Some(matches) = groups.get_mut(&shape) {
                // Still find recurrences of known shapes anywhere in the song.
                matches.push(site);
            }
        };
        if parameterized {
            for (idx, ins) in window.iter().flatten().enumerate() {
                if ins.address.is_some()
                    && !window[..idx]
                        .iter()
                        .flatten()
                        .any(|i| i.address == ins.address)
                {
                    add(ins.address);
                }
            }
        } else {
            add(None);
        }
    }
    let mut groups: Vec<_> = groups
        .into_iter()
        .filter(|(_, sites)| sites.len() > 1)
        .collect();
    groups.sort_by_key(|(_, sites)| std::cmp::Reverse(sites.len()));
    groups
}

pub(super) fn transform(body: &str, mode: OutlineMode) -> Option<String> {
    let parameterized = matches!(mode, OutlineMode::Parameterized);
    let min_length = if parameterized { 10 } else { 6 };
    let lines: Vec<_> = body.lines().collect();
    let mut code: Vec<_> = lines.iter().map(|line| instruction(line)).collect();
    let mut replacements = BTreeMap::new();
    let mut routines = String::new();
    let mut count = 0;
    for len in (min_length..=MAX_LENGTH.min(code.len())).rev() {
        for (block, mut sites) in groups(&code, len, parameterized) {
            let mut end = 0;
            sites.retain(|site| {
                if site.start < end
                    || code[site.start..site.start + len]
                        .iter()
                        .any(Option::is_none)
                {
                    return false;
                }
                end = site.start + len;
                true
            });
            let n = sites.len();
            if n < 2
                || (parameterized && sites.iter().all(|site| site.argument == sites[0].argument))
            {
                continue;
            }
            // x87 opcodes take at least two bytes. A near call takes five,
            // RET one, PUSH/POP one each and LEA typically three bytes.
            let offsets = block.iter().filter(|line| line.contains('+')).count();
            let parameters = block.iter().filter(|line| line.ends_with('[')).count();
            let bytes = 2 * len + offsets;
            let call = if parameterized { 10 } else { 5 };
            if (bytes + parameters) * n <= bytes + 1 + call * n {
                continue;
            }
            writeln!(routines, "\noutline_{count}:").unwrap();
            for line in block {
                let suffix = if line.ends_with('[') { "eax]" } else { "" };
                writeln!(routines, "    {line}{suffix}").unwrap();
            }
            routines.push_str("    ret\n");
            for site in sites {
                code[site.start..site.start + len].fill(None);
                replacements.insert(site.start, (len, count, site.argument));
            }
            count += 1;
            if count == MAX_ROUTINES {
                break;
            }
        }
        if count == MAX_ROUTINES {
            break;
        }
    }
    if replacements.is_empty() {
        return None;
    }
    let mut result = String::new();
    let mut next = 0;
    for (pos, (len, id, argument)) in replacements {
        for line in &lines[next..pos] {
            writeln!(result, "{line}").unwrap();
        }
        if let Some(address) = argument {
            writeln!(result, "    push eax\n    lea eax, [{address}]").unwrap();
        }
        writeln!(result, "    call outline_{id}").unwrap();
        if argument.is_some() {
            result.push_str("    pop eax\n");
        }
        next = pos + len;
    }
    for line in &lines[next..] {
        writeln!(result, "{line}").unwrap();
    }
    result.push_str(&routines);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::{OutlineMode::*, transform};

    // SPEC.md §14 – DSP-patternmatchning och automatisk outlining
    #[test]
    fn overlapping_matches_execute_every_original_instruction_once() {
        let body = format!("node_0:\n{}    jmp vm_next\n", "    fchs\n".repeat(25));
        let text = transform(&body, Exact).unwrap();
        let (calls, routine) = text.split_once("\noutline_0:\n").unwrap();
        let count = calls.matches("call outline_0").count();
        assert!(count >= 2);
        assert_eq!(
            calls.matches("fchs").count() + count * routine.matches("fchs").count(),
            25
        );
        assert_eq!(text, transform(&body, Exact).unwrap());
        assert_eq!(transform(&body, Parameterized), None);
    }

    // SPEC.md §14 – DSP-patternmatchning och automatisk outlining
    #[test]
    fn no_match_across_control_flow_or_unsafe_operands() {
        for barrier in [
            ".next:",
            "call random_float",
            "jmp .next",
            "syn_normalized 1",
            "fld dword [esp+4]",
            "fld dword [eax]",
            "fld dword [edi+.local]",
            "fld dword [ebx+$]",
        ] {
            let block = format!(
                "    fld1\n    fchs\n    fabs\n{barrier}\n    fldz\n    faddp st1, st0\n    fstp st0\n    jmp vm_next\n"
            );
            let body = format!("node_0:\n{block}node_1:\n{block}");
            assert_eq!(transform(&body, Exact), None, "{barrier}");
        }
    }

    // SPEC.md §14 – DSP-patternmatchning och automatisk outlining
    #[test]
    fn repeated_operands_use_one_preserved_address_per_call() {
        for (a, b) in [
            ("edi+0", "edi+32"),
            ("ebx+literal_1-vm_tmp", "ebx+literal_7-vm_tmp"),
        ] {
            let run = |addr| {
                format!("    fld dword [{addr}]\n    fmul dword [{addr}]\n    fstp dword [ebx]\n")
                    .repeat(5)
            };
            let body = format!(
                "node_0:\n{}    jmp vm_next\nnode_1:\n{}    jmp vm_next\n",
                run(a),
                run(b)
            );
            let text = transform(&body, Parameterized).unwrap();
            for address in [a, b] {
                assert!(text.contains(&format!(
                    "push eax\n    lea eax, [{address}]\n    call outline_0\n    pop eax"
                )));
            }
            assert!(text.ends_with(&format!("outline_0:\n{}    ret\n", run("eax"))));
        }
    }
}
