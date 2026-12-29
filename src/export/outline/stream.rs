//! Each call returns to a short jump over its operand bytes. This keeps
//! the hardware shadow stack in sync. Do not inline stream_N routines.
use super::{MAX_KEYS, MAX_LENGTH, MAX_ROUTINES, instruction};
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arg<'a> {
    Slot(u8),
    Literal(&'a str),
}

#[derive(Clone, Copy)]
struct Op<'a> {
    text: &'a str,
    key: &'a str,
    arg: Option<Arg<'a>>,
}

fn parse(line: &str) -> Option<Op<'_>> {
    let ins = instruction(line)?;
    let text = ins.text;
    let (key, arg) = if let Some(mem) = ins.address {
        let (base, offset) = mem.split_once('+')?;
        let arg = if base == "ebx" {
            Arg::Literal(offset.strip_suffix("-vm_tmp")?)
        } else {
            let bytes = offset.parse::<u32>().ok()?;
            if !bytes.is_multiple_of(4) {
                return None;
            }
            Arg::Slot((bytes / 4).try_into().ok()?)
        };
        (&text[..text.find('+')?], Some(arg))
    } else {
        (text, None)
    };
    Some(Op { text, key, arg })
}

// Two slot columns separated by a constant displacement need only one
// stream byte, even if they refer to different registers in the routine.
fn displacement(a: Arg<'_>, b: Arg<'_>) -> Option<i16> {
    match (a, b) {
        (Arg::Slot(x), Arg::Slot(y)) => Some(4 * (i16::from(y) - i16::from(x))),
        _ if a == b => Some(0),
        _ => None,
    }
}

fn encode(
    code: &[Option<Op>],
    sites: &[usize],
    len: usize,
    id: usize,
    indexed: bool,
) -> Option<(String, Vec<String>)> {
    let mut calls = vec![String::new(); sites.len()];
    let mut routine = format!("\nstream_{id}:\n    push esi\n    push eax\n    mov esi, [esp+8]\n");
    let mut columns: Vec<(usize, usize)> = Vec::new();
    let mut bytes = 0;
    let mut loaded = None;
    let mut raw = 0;
    let mut cost = 9;
    let mut varied = 0;
    for i in 0..len {
        let op = code[sites[0] + i]?;
        let operand = |site: usize, col: usize| code[site + col].unwrap().arg;
        let size = 2 + usize::from(op.arg.is_some());
        raw += size;
        if sites.iter().all(|&s| operand(s, i) == op.arg) {
            writeln!(routine, "    {}", op.text).unwrap();
            cost += size;
            continue;
        }
        let arg = op.arg?;
        varied += 1;
        let shared = columns.iter().find_map(|&(col, pos)| {
            let diff = displacement(operand(sites[0], col)?, arg)?;
            sites
                .iter()
                .all(|&s| {
                    displacement(operand(s, col).unwrap(), operand(s, i).unwrap()) == Some(diff)
                })
                .then_some((pos, diff))
        });
        let (pos, diff) = if let Some(pair) = shared {
            pair
        } else {
            let pos = bytes;
            columns.push((i, pos));
            for (&s, call) in sites.iter().zip(&mut calls) {
                match operand(s, i)? {
                    Arg::Slot(v) => writeln!(call, "    db {v}").unwrap(),
                    Arg::Literal(label) if indexed => {
                        writeln!(call, "    db ({label}-vm_tmp+128)/4").unwrap()
                    }
                    Arg::Literal(label) => writeln!(call, "    dd {label}").unwrap(),
                }
            }
            bytes += if indexed || matches!(arg, Arg::Slot(_)) {
                1
            } else {
                4
            };
            (pos, 0)
        };
        if loaded != Some(pos) {
            let load = match arg {
                Arg::Literal(_) if !indexed => "mov eax, dword",
                _ => "movzx eax, byte",
            };
            writeln!(routine, "    {load} [esi+{}]", 2 + pos).unwrap();
            loaded = Some(pos);
            cost += 4;
        }
        match arg {
            Arg::Slot(_) => writeln!(routine, "    {}+eax*4{diff:+}]", op.key).unwrap(),
            Arg::Literal(_) if indexed => writeln!(routine, "    {}+eax*4-128]", op.key).unwrap(),
            Arg::Literal(_) => {
                writeln!(routine, "    {}eax]", op.key.strip_suffix("ebx")?).unwrap()
            }
        }
        cost += 3 + usize::from(diff != 0);
    }
    if varied < 2 || bytes > 127 || raw * sites.len() <= cost + (7 + bytes) * sites.len() {
        return None;
    }
    for call in &mut calls {
        *call = format!(
            "    call stream_{id}\n    jmp short $+{}\n{call}",
            bytes + 2
        );
    }
    routine.push_str("    pop eax\n    pop esi\n    ret\n");
    Some((routine, calls))
}

pub(in crate::export) fn transform(body: &str, indexed: bool) -> Option<String> {
    let lines: Vec<_> = body.lines().collect();
    let mut code: Vec<_> = lines.iter().map(|line| parse(line)).collect();
    let keys: Vec<_> = code.iter().map(|op| op.map(|o| o.key)).collect();
    let mut replacements = BTreeMap::new();
    let mut routines = String::new();
    let mut id = 0;
    'lengths: for len in (8..=MAX_LENGTH.min(lines.len())).rev() {
        let mut groups = BTreeMap::new();
        for (start, run) in code.windows(len).enumerate() {
            if run.iter().any(Option::is_none)
                || run.iter().flatten().filter(|o| o.arg.is_some()).count() < 2
            {
                continue;
            }
            let key = &keys[start..start + len];
            if groups.len() < MAX_KEYS || groups.contains_key(key) {
                groups.entry(key).or_insert_with(Vec::new).push(start);
            }
        }
        let mut matches: Vec<_> = groups.into_values().filter(|s| s.len() >= 2).collect();
        matches.sort_by_key(|s| std::cmp::Reverse(s.len()));
        for mut sites in matches {
            let mut end = 0;
            sites.retain(|&s| {
                if s < end || code[s..s + len].iter().any(Option::is_none) {
                    return false;
                }
                end = s + len;
                true
            });
            if sites.len() < 2 {
                continue;
            }
            if let Some((routine, calls)) = encode(&code, &sites, len, id, indexed) {
                routines.push_str(&routine);
                for (s, call) in sites.into_iter().zip(calls) {
                    code[s..s + len].fill(None);
                    replacements.insert(s, (len, call));
                }
                id += 1;
                if id == MAX_ROUTINES {
                    break 'lengths;
                }
            }
        }
    }
    if replacements.is_empty() {
        return None;
    }
    let mut out = String::new();
    let mut next = 0;
    for (pos, (len, call)) in replacements {
        for line in &lines[next..pos] {
            writeln!(out, "{line}").unwrap();
        }
        out.push_str(&call);
        next = pos + len;
    }
    for line in &lines[next..] {
        writeln!(out, "{line}").unwrap();
    }
    out.push_str(&routines);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::transform;

    // SPEC.md §23.2 – Parametriserad DSP-ström
    #[test]
    fn indexed_literals_require_a_bounded_pool() {
        use crate::export::{OutlineMode, SongAsm};
        for count in [252, 253] {
            let mut source = String::new();
            for n in 0..count {
                if n == 32 {
                    source.push_str("vm_tmp: dq 0\n    dd 0, 0x38000000 ; RNG state and scale\n");
                }
                source.push_str(&format!("literal_{n}: dd 0x3f000000\n"));
            }
            let start = source.len();
            for n in 0..8 {
                let k = count - 1 - n;
                let pair = format!(
                    "    fld dword [ebx+literal_{k}-vm_tmp]\n    fstp dword [edi+{}]\n",
                    n * 4
                );
                source.push_str(&format!("node_{n}:\n{}    jmp vm_next\n", pair.repeat(10)));
            }
            let song = SongAsm {
                dsp: start..source.len(),
                facts: Default::default(),
                source,
                voices: 1,
                stolen: false,
            };
            let candidate = song.outlined(OutlineMode::Stream).unwrap();
            if count == 252 {
                assert!(candidate.source.contains("db (literal_251-vm_tmp+128)/4"));
                assert!(candidate.byte_pool().is_none());
                assert!(candidate.byte_pool_bss().is_none());
            } else {
                assert!(candidate.source.contains("dd literal_252"));
            }
        }
    }

    // SPEC.md §23.2 – Parametriserad DSP-ström
    #[test]
    fn varying_slots_and_relocated_literals_cross_node_boundaries() {
        let mut body = String::new();
        for n in 0..6 {
            let a = 4 * n;
            let b = 4 * n * n;
            let c = a + 8;
            let block = format!(
                "    fld dword [edi+{a}]\n    fmul dword [edx+{b}]\n    fadd dword [ebx+literal_{n}-vm_tmp]\n    fstp dword [edi+{c}]\n"
            );
            body.push_str(&format!("node_{n}:\n{}    jmp vm_next\n", block.repeat(5)));
        }
        let compact = transform(&body, true).unwrap();
        assert!(compact.contains("db (literal_5-vm_tmp+128)/4"));
        assert!(compact.contains("fadd dword [ebx+eax*4-128]"));
        let result = transform(&body, false).unwrap();
        assert_eq!(transform(&body, false).unwrap(), result);
        assert_eq!(result.matches("call stream_0").count(), 6);
        for n in 0..6 {
            assert!(result.contains(&format!(
                "jmp short $+8\n    db {n}\n    db {}\n    dd literal_{n}\n",
                n * n
            )));
        }
        assert!(result.contains("fstp dword [edi+eax*4+8]"));
        assert!(result.contains("fmul dword [edx+eax*4+0]"));
        assert!(result.contains("fadd dword [eax]"));
    }

    // SPEC.md §23.2 – Parametriserad DSP-ström
    #[test]
    fn no_sharing_across_unsafe_boundaries() {
        for barrier in [
            ".label:",
            "jmp next",
            "call vm_sin",
            "nop",
            "fld dword [esp+4]",
            "fld dword [edi+eax*4]",
            "fld dword [edx+symbol]",
        ] {
            let mut body = String::new();
            for i in 0..10 {
                let half = format!(
                    "    fld dword [edi+{}]\n    fstp dword [edx+{}]\n",
                    i * 4,
                    i * i * 4
                )
                .repeat(3);
                body.push_str(&format!("{half}{barrier}\n{half}    jmp vm_next\n"));
            }
            assert_eq!(transform(&body, true), None, "{barrier}");
        }
    }

    // SPEC.md §23.2 – Parametriserad DSP-ström
    #[test]
    fn overlapping_matches_keep_every_slot_in_order() {
        let mut body = String::new();
        for i in 0..100 {
            body.push_str(&format!("    fldz\n    fstp dword [edi+{}]\n", 4 * i));
        }
        let result = transform(&body, true).unwrap();
        let (calls, routine) = result.split_once("\nstream_0:\n").unwrap();
        let count = calls.matches("call stream_0").count();
        let width = routine.matches("fstp dword").count();
        assert!(count >= 2 && width > 1);
        assert_eq!(calls.matches("fstp dword").count() + count * width, 100);
        for (i, line) in calls
            .lines()
            .filter_map(|s| s.strip_prefix("    db "))
            .enumerate()
        {
            assert_eq!(line, (i * width).to_string());
        }
    }
}
