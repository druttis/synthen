//! Share closed DSP slices including local bounds checks. No stack operands
//! or unknown calls in the input. All branches stay inside the slice and
//! no label in it may be targeted from outside. This lets a normal call
//! preserve the x87 stack across the very same operations, in the same order.
use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Shape<'a> {
    Fixed(&'a str),
    Branch(&'a str, isize),
    Label,
    Offset(&'a str),
    Literal(&'a str),
    Limit,
}

fn parse(line: &str) -> Option<(Shape<'_>, i32)> {
    use Shape::*;
    if let Some(n) = line.strip_prefix("cmp eax, ")
        && let Ok(n) = n.parse()
    {
        return Some((Limit, n));
    }
    if let Some((op, addr)) = line.strip_suffix(']').and_then(|s| s.split_once('[')) {
        let memory = matches!(
            op,
            "fld dword "
                | "fst dword "
                | "fstp dword "
                | "fild dword "
                | "fistp dword "
                | "fist dword "
                | "inc dword "
                | "fmul dword "
                | "fsub dword "
                | "fadd dword "
        );
        if memory || matches!(op, "lea ecx, " | "movzx ecx, byte ") {
            if let Some(n) = addr
                .strip_prefix("ebx+literal_")
                .and_then(|s| s.strip_suffix("-vm_tmp"))
            {
                if !matches!(
                    op,
                    "fld dword " | "fild dword " | "fmul dword " | "fadd dword " | "fsub dword "
                ) || !super::decimal(n)
                {
                    return None;
                }
                return Some((Literal(op), n.parse().ok()?));
            }
            for base in ["edi+eax*4", "edx", "edi", "esi", "ebp"] {
                if let Some(n) = addr.strip_prefix(base)
                    && n.starts_with(['+', '-'])
                    && let Ok(offset) = n.parse::<i32>()
                {
                    return Some((Offset(&line[..line.len() - 1 - n.len()]), offset));
                }
            }
        }
    }
    (super::instruction(line).is_some()
        || line
            .strip_prefix("syn_normalized ")
            .is_some_and(super::decimal)
        || matches!(
            line,
            "fucomip st0, st1"
                | "fistp qword [ebx]"
                | "mov eax, [ebx]"
                | "cmp eax, [ecx+4]"
                | "add eax, [ecx]"
                | "imul ecx, 9"
                | "add ecx, ebp"
                | "fld dword [edi+ecx*4]"
                | "fstp dword [edi+ecx*4]"
        ))
    .then_some((Fixed(line), 0))
}

// Fixed operations retain all their operands, including side-effecting
// helper names. The generated VM helpers use no caller stack arguments.
fn operation(line: &str) -> Option<(Shape<'_>, i32)> {
    match line {
        "fucomi st0, st0"
        | "fucomi st0, st1"
        | "cmp byte [frame_gate], 0"
        | "fild dword [frame_gate]"
        | "mov eax, [frame_gate]"
        | "and eax, [frame_trigger]"
        | "movzx eax, al"
        | "mov [ebx], eax"
        | "shl dword [ebx], 1"
        | "sete al"
        | "setae al"
        | "setnp ah"
        | "setnz al"
        | "setnz cl"
        | "and al, ah"
        | "and al, cl"
        | "call vm_exp2"
        | "call vm_fract"
        | "call vm_sin"
        | "call vm_to_int"
        | "call random_float" => Some((Shape::Fixed(line), 0)),
        _ => parse(line),
    }
}

// Label numbers are local to each NASM scope. Record dependencies in both
// directions and normalize branch targets to relative instruction positions.
fn flow<'a>(
    lines: &[&'a str],
    keys: &mut [Option<Shape<'a>>],
    edges: &mut [(usize, usize)],
    broad: bool,
) {
    let mut scope = "";
    let mut labels = BTreeMap::new();
    for (i, &line) in lines.iter().enumerate() {
        if let Some(name) = line.strip_suffix(':') {
            if let Some(local) = name.strip_prefix('.') {
                keys[i] = Some(Shape::Label);
                labels.insert((scope, local), i);
            } else {
                scope = name;
            }
        }
    }
    scope = "";
    for (i, &line) in lines.iter().enumerate() {
        if let Some(name) = line.strip_suffix(':') {
            if !name.starts_with('.') {
                scope = name;
            }
            continue;
        }
        if !line.contains('.') {
            continue;
        }
        for token in line.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '_')) {
            let Some((owner, name)) = token.split_once('.') else {
                continue;
            };
            if let Some(&j) = labels.get(&(if owner.is_empty() { scope } else { owner }, name)) {
                edges[j].0 = edges[j].0.min(i);
                edges[j].1 = edges[j].1.max(i);
                if let Some((op, target)) = line.split_once(' ')
                    && token == target
                    && owner.is_empty()
                    && j > i // leave loops in the caller
                    && (matches!(
                        op,
                        "ja" | "jae" | "jb" | "jbe" | "je" | "jne" | "jmp" | "jp"
                    ) || (broad && matches!(op, "jz" | "jnz")))
                {
                    keys[i] = Some(Shape::Branch(op, j as isize - i as isize));
                    edges[i] = (j, j);
                }
            }
        }
    }
}

fn encode(
    lines: &[&str],
    args: &[i32],
    pattern: &[Option<Shape>],
    starts: &[usize],
    id: usize,
) -> Option<(String, Vec<String>)> {
    use Shape::*;
    let mut columns: Vec<(bool, Vec<i32>)> = Vec::new();
    let mut routine = format!("\nkernel_{id}:\n");
    let mut extra = 3;
    let mut original = 0;
    for (i, shape) in pattern.iter().enumerate() {
        let first = starts[0] + i;
        let line = lines[first];
        let value = args[first];
        let shape = (*shape)?;
        if shape == Label {
            writeln!(routine, "{line}").unwrap();
            continue;
        }
        original += if line.contains('[') { 3 } else { 2 };
        if starts.iter().all(|&s| args[s + i] == value) {
            writeln!(routine, "    {line}").unwrap();
            continue;
        }
        // Pass a displacement for each independently moving family of
        // slots. A tap's index, sample and damping state often move together.
        let literal = matches!(shape, Literal(_));
        let values = starts
            .iter()
            .map(|&s| match shape {
                Offset(_) => args[s + i].checked_sub(value),
                _ => Some(args[s + i]),
            })
            .collect::<Option<Vec<_>>>()?;
        let key = (literal, values);
        let index = columns
            .iter()
            .position(|old| *old == key)
            .unwrap_or_else(|| {
                columns.push(key);
                columns.len() - 1
            });
        if index >= 6 {
            return None;
        }
        let pos = 4 + 4 * index;
        match shape {
            // The literal pool is immutable. Copy its bits without rounding.
            Literal(op) => writeln!(routine, "    {op}[esp+{pos}]").unwrap(),
            Limit => writeln!(routine, "    cmp eax, [esp+{pos}]").unwrap(),
            Offset(prefix) => {
                // Keep flags live across every address binding, even when
                // the next instruction is a conditional branch.
                if let Some(head) = prefix.strip_suffix("[edi+eax*4") {
                    writeln!(routine,"    push ecx\n    mov ecx, [esp+{}]\n    lea ecx, [edi+ecx]\n    {head}[ecx+eax*4{value:+}]\n    pop ecx",pos+4).unwrap();
                    extra += 10;
                } else {
                    writeln!(routine,"    push eax\n    mov eax, [esp+{}]\n    {prefix}+eax{value:+}]\n    pop eax",pos+4).unwrap();
                    extra += 7;
                }
            }
            _ => return None,
        }
    }
    let mut calls = vec![String::new(); starts.len()];
    let mut cost = extra + original + 5 * starts.len();
    for (literal, values) in columns.iter().rev() {
        for (call, n) in calls.iter_mut().zip(values) {
            if *literal {
                writeln!(call, "    push dword [literal_{n}]").unwrap();
                cost += 6;
            } else {
                writeln!(call, "    push dword {n}").unwrap();
                cost += if i8::try_from(*n).is_ok() { 2 } else { 5 };
            }
        }
    }
    if cost >= original * starts.len() {
        return None;
    }
    for call in &mut calls {
        writeln!(call, "    call kernel_{id}").unwrap();
    }
    if columns.is_empty() {
        routine.push_str("    ret\n");
    } else {
        writeln!(routine, "    ret {}", columns.len() * 4).unwrap();
    }
    Some((routine, calls))
}

pub(in crate::export) fn transform(body: &str) -> Option<String> {
    extract(body, false)
}

pub(in crate::export) fn shared(body: &str) -> Option<String> {
    extract(body, true)
}

fn extract(body: &str, broad: bool) -> Option<String> {
    let source: Vec<_> = body.lines().collect();
    let lines: Vec<_> = source.iter().map(|s| s.trim()).collect();
    let classify = if broad { operation } else { parse };
    let (mut keys, args): (Vec<_>, Vec<_>) = lines
        .iter()
        .map(|s| classify(s).map_or((None, 0), |(key, n)| (Some(key), n)))
        .unzip();
    let mut edges: Vec<_> = (0..lines.len()).map(|i| (i, i)).collect();
    flow(&lines, &mut keys, &mut edges, broad);
    let mut replacements = BTreeMap::new();
    let mut routines = String::new();
    let mut id = 0;
    let mut used = vec![false; lines.len()];
    // Detect the period of adjacent taps before considering shorter
    // windows. Otherwise a long window may straddle two taps and prevent
    // the whole bank from sharing one routine.
    let mut previous = None;
    let mut periods = BTreeMap::<usize, usize>::new();
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with(".read")
            && line.ends_with(':')
            && let Some(start) = previous.replace(i)
            && (16..=128).contains(&(i - start))
        {
            *periods.entry(i - start).or_default() += 1;
        }
    }
    let mut lengths: Vec<_> = periods
        .into_iter()
        .filter(|&(_, count)| count >= 2)
        .collect();
    lengths.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    let lengths: Vec<_> = lengths.into_iter().take(6).map(|(len, _)| len).collect();
    // Leave room for the initial two operands: the first tap can receive
    // them on the x87 stack while subsequent taps load them explicitly.
    let standard = [96, 80, 64, 48, 40, 36, 32, 28, 24, 20, 16];
    // Short, closed min/max branches and state transitions often occupy
    // fewer than 16 lines. Keep long, complete tap periods first.
    let shorter = [14, 12, 10, 8].into_iter().filter(|_| broad);
    'lengths: for (pass, len) in lengths
        .iter()
        .map(|n| n - 2)
        .chain(standard)
        .chain(shorter)
        .enumerate()
    {
        let mut groups = BTreeMap::new();
        for (start, pattern) in keys.windows(len).enumerate() {
            let end = start + len;
            if used[start..end].contains(&true)
                || pattern.contains(&None)
                || edges[start..end]
                    .iter()
                    .any(|&(lo, hi)| lo < start || hi >= end)
            {
                continue;
            }
            let region = &lines[start..end];
            let delay = region.iter().any(|s| s.starts_with("jae .miss"));
            let filter = region.contains(&"fmulp st1, st0")
                && (region.contains(&"faddp st1, st0") || region.contains(&"fsubp st1, st0"))
                && region.iter().any(|s| s.starts_with("fstp dword [ed"));
            if (broad || delay || filter)
                && (groups.len() < super::MAX_KEYS || groups.contains_key(pattern))
            {
                groups.entry(pattern).or_insert_with(Vec::new).push(start);
            }
        }
        let mut matches: Vec<_> = groups
            .into_iter()
            .filter(|(_, sites)| sites.len() > 1)
            .collect();
        matches.sort_by_key(|(_, sites)| std::cmp::Reverse(sites.len()));
        for (pattern, mut sites) in matches {
            if pass < lengths.len() && !sites.windows(2).any(|p| p[0] + lengths[pass] == p[1]) {
                continue;
            }
            let mut end = 0;
            sites.retain(|&s| {
                if s < end || used[s..s + len].contains(&true) {
                    return false;
                }
                end = s + len;
                true
            });
            if sites.len() < 2 {
                continue;
            }
            if let Some((kernel, calls)) = encode(&lines, &args, pattern, &sites, id) {
                routines.push_str(&kernel);
                for (start, call) in sites.into_iter().zip(calls) {
                    used[start..start + len].fill(true);
                    replacements.insert(start, (len, call));
                }
                id += 1;
                if id == super::MAX_ROUTINES {
                    break 'lengths;
                }
            }
        }
    }
    if replacements.is_empty() {
        return None;
    }
    let mut result = String::new();
    let mut next = 0;
    for (start, (len, call)) in replacements {
        for line in &source[next..start] {
            writeln!(result, "{line}").unwrap();
        }
        result.push_str(&call);
        next = start + len;
    }
    for line in &source[next..] {
        writeln!(result, "{line}").unwrap();
    }
    result.push_str(&routines);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::{shared, transform};

    // SPEC.md §42.1 – Gemensamma DSP-rutiner
    #[test]
    fn share_conditional_attack_with_per_instance_state_and_ordered_calls() {
        let attack = |id, slot| {
            format!(
                "node_{id}:
    cmp byte [frame_gate], 0
    je .done{id}
    fld dword [edi+{slot}]
    call random_float
    call vm_exp2
    faddp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld1
    fucomi st0, st1
    ja .keep{id}
    fxch st1
.keep{id}:
    fstp st0
    fstp dword [edi+{slot}]
.done{id}:
    jmp vm_next
"
            )
        };
        let body = (0..5).map(|id| attack(id, id * 4)).collect::<String>();
        let text = shared(&body).unwrap();
        let (sites, routine) = text.split_once("\nkernel_0:\n").unwrap();
        assert_eq!(sites.matches("call kernel_0").count(), 5);
        for id in 0..5 {
            assert!(sites.contains(&format!("push dword {}\n    call kernel_0", id * 4)));
        }
        assert!(routine.contains("call random_float\n    call vm_exp2\n    faddp st1, st0"));
        assert!(routine.contains("je .done0"));
        assert!(routine.contains(".done0:\n    ret 4"));
        assert_eq!(routine.matches("call random_float").count(), 1);
    }

    // SPEC.md §42.1 – Gemensamma DSP-rutiner
    #[test]
    fn distinct_effects_and_external_entry_points_cannot_merge() {
        let segment = |id, helper| {
            format!(
                "node_{id}:
    fld1
    fld1
    faddp st1, st0
    call {helper}
    fld1
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    jmp vm_next
"
            )
        };
        let a = segment(0, "vm_exp2");
        assert_eq!(shared(&format!("{a}{}", segment(1, "random_float"))), None);
        let input = format!("{a}{}", segment(1, "vm_exp2"));
        assert!(shared(&input).is_some());
        assert_eq!(shared(&input.replace("call vm_exp2", "call unknown")), None);
        let with_entry = input.replace("    call vm_exp2", ".again:\n    call vm_exp2");
        assert_eq!(shared(&format!("{with_entry}    jmp node_0.again\n")), None);
    }

    fn taps(tail: &str) -> String {
        let mut body = String::new();
        for n in 0..8 {
            let len = 17 + 3 * n;
            let base = 256 * n;
            body.push_str(&format!(
                "node_{n}:
    fild dword [edi+0]
    fistp dword [ebx]
    mov eax, [ebx]
    cmp eax, {len}
    jae .miss{n}
    fld dword [edi+eax*4+{base}]
    jmp .read{n}
.miss{n}:
    fldz
.read{n}:
    fld dword [ebx+literal_{n}-vm_tmp]
    fmulp st1, st0
    fld dword [edx-4]
    faddp st1, st0
    fstp dword [edx-4]
    inc dword [edi+0]
    {tail}{n}
"
            ));
        }
        body
    }

    // SPEC.md §24.4 – Delade delay- och filterrutiner
    #[test]
    fn ring_read_binds_limit_offset_and_feedback_without_losing_miss_path() {
        let input = taps("jmp exit_");
        let text = transform(&input).unwrap();
        assert_eq!(transform(&input).unwrap(), text);
        let (calls, body) = text.split_once("\nkernel_0:\n").unwrap();
        assert_eq!(calls.matches("call kernel_0").count(), 8);
        for n in 0..8 {
            assert!(calls.contains(&format!(
                "push dword [literal_{n}]\n    push dword {}\n    push dword {}\n    call kernel_0",
                256 * n,
                17 + 3 * n
            )));
        }
        assert!(body.contains("cmp eax, [esp+4]\n    jae .miss0"));
        assert!(body.contains("jmp .read0\n.miss0:\n    fldz\n.read0:"));
        assert!(body.contains("fld dword [esp+12]"));
        assert!(body.ends_with("    ret 12\n"));
    }

    // SPEC.md §24.4 – Delade delay- och filterrutiner
    #[test]
    fn reject_branch_into_moved_label_or_out_of_slice() {
        assert_eq!(transform(&taps("jmp .read")), None);
        assert_eq!(
            transform(&taps("jmp exit_").replace("jae .miss", "jae .other")),
            None
        );
        let mut input = taps("jmp exit_");
        for n in 0..8 {
            input.push_str(&format!("    jmp node_{n}.miss{n}\n"));
        }
        assert_eq!(transform(&input), None);
    }

    // SPEC.md §24.4 – Delade delay- och filterrutiner
    #[test]
    fn preserve_modulation_rounding_and_filter_order() {
        let block = "    fld dword [edx-4]
    syn_normalized 1
    fmulp st1, st0
    fstp dword [ebx]
    fld dword [ebx]
    fld dword [edx+4]
    faddp st1, st0
    fstp dword [edx+0]
";
        let a = block.repeat(2);
        let pair = |b: &str| format!("node_0:\n{a}    jmp vm_next\nnode_1:\n{b}    jmp vm_next\n");
        let result = transform(&pair(&a)).unwrap();
        assert_eq!(result.matches("call kernel_0").count(), 2);
        assert!(result.contains(&a));
        for change in [
            a.replacen("faddp", "fsubp", 1),
            a.replacen("syn_normalized 1", "syn_normalized 2", 1),
            a.replacen("[edx-4]", "[esp+4]", 1),
            a.replacen("fld dword [ebx]", "call random_float", 1),
        ] {
            assert_eq!(transform(&pair(&change)), None);
        }
    }
}
