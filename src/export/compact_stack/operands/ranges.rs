//! Track EAX through integer wrap and array addressing. Bounds proofs
//! below are independent: the register rewrites keep both runtime guards.
use super::{Node, literal};
use std::collections::BTreeSet;

// Relative references are exhaustive only for a single fixed scalar
// base. Indexed loads with explicit displacement belong to array groups.
pub(super) fn direct_slots(lines: &[&str]) -> bool {
    let mut based = false;
    for &line in lines {
        if line == "lea edx, [edi+edx*4]" && !based {
            based = true;
        } else if (line.contains("[edi")
            && !line.contains("[edi+eax*4+")
            && !line.contains("[edi+ecx*4+"))
            || (line.contains(" edx,")
                && (based || !matches!(line, "movzx edx, byte [esi]" | "and edx, 127")))
            || line.ends_with(" edx")
        {
            return false;
        }
    }
    true
}

fn local(slot: &str, private: &BTreeSet<i32>) -> bool {
    slot[4..slot.len() - 1]
        .parse::<i32>()
        .is_ok_and(|n| private.contains(&n))
}

pub(super) fn optimize(node: &mut Node, prefix: &str, private_slots: &BTreeSet<i32>, zeroed: bool) {
    let mut lines: Vec<_> = node.code.lines().map(str::trim).collect();
    if !direct_slots(&lines) {
        return;
    }
    let mut edits = Vec::new();
    for i in 0..lines.len() {
        if let Some(edit) = address(&lines, i).or_else(|| position(&lines, i, private_slots)) {
            edits.push(edit);
        }
    }
    if edits.windows(2).any(|w| w[0].end > w[1].start) {
        return;
    }
    for edit in edits.iter().rev() {
        lines.splice(edit.start..edit.end, edit.text.lines());
    }
    let guard = lines
        .iter()
        .enumerate()
        .find_map(|(i, _)| bounds(&lines, i, &node.rows, prefix, private_slots, zeroed));
    if edits.is_empty() && guard.is_none() {
        return;
    }
    if let Some(plan) = &guard {
        for edit in plan.iter().rev() {
            lines.splice(edit.start..edit.end, edit.text.lines());
        }
    }
    let mut out = String::new();
    for ins in lines {
        if !ins.ends_with(':') {
            out.push_str("    ");
        }
        out.push_str(ins);
        out.push('\n');
    }
    node.code = out;
}

struct Edit {
    start: usize,
    end: usize,
    text: String,
}

fn slot<'a>(s: &'a str, op: &str) -> Option<&'a str> {
    let arg = s.strip_prefix(op)?;
    let n: i32 = arg.strip_prefix("[edx")?.strip_suffix(']')?.parse().ok()?;
    (n % 4 == 0 && arg == format!("[edx{n:+}]")).then_some(arg)
}

fn refs(lines: &[&str], name: &str) -> usize {
    lines.iter().filter(|s| s.contains(name)).count()
}

fn private(lines: &[&str], branch: &str, op: &str, label: &str) -> bool {
    label.strip_suffix(':').is_some_and(|dst| {
        dst.starts_with('.')
            && branch.strip_prefix(op) == Some(dst)
            && lines
                .iter()
                .filter(|s| s.split_once(' ').is_some_and(|(_, arg)| arg == dst))
                .count()
                == 1
    })
}

// The integer read position is local to this diamond. Both exits go
// straight to a guarded array access or its zero alternative. EAX is
// scratch after either operation. The final signed comparison stays.
fn position(code: &[&str], i: usize, private_slots: &BTreeSet<i32>) -> Option<Edit> {
    let [
        load,
        store,
        "push eax",
        reload,
        cmp,
        "pop eax",
        skip,
        "fldz",
        zero,
        join,
        "push eax",
        again,
        add,
        test,
        branch,
        sub,
        wrap,
        save,
        last,
        "pop eax",
        read,
        "fldz",
        sink,
        done,
        hit,
        base,
        offset,
        limit,
        guard,
        ..,
    ] = code[i..]
    else {
        return None;
    };
    let pos = slot(reload, "mov eax, ")?;
    let len = slot(cmp, "cmp eax, ")?;
    let tmp = slot(offset, "add eax, ")?;
    let start = slot(base, "mov eax, ")?;
    slot(add, "add eax, ")?;
    if !load.starts_with("mov eax, [edi+ecx*4+")
        || store != format!("mov {pos}, eax")
        || zero != format!("fistp dword {pos}")
        || pos == len
        || cmp != test
        || cmp != last
        || again != reload
        || sub != format!("sub eax, {len}")
        || save != format!("mov {tmp}, eax")
        || refs(code, tmp) != 2
        || !local(tmp, private_slots)
        || !private(code, skip, "jl ", join)
        || !private(code, branch, "jl ", wrap)
        || !private(code, read, "jl ", hit)
        || !sink.starts_with("fstp dword [edx")
        || !done.starts_with("jmp .")
        || !limit.starts_with("cmp eax, ")
        || !guard.starts_with("jae .")
    {
        return None;
    }
    Some(Edit {
        start: i + 1,
        end: i + 27,
        text: format!(
            "{cmp}\n{skip}\nxor eax, eax\n{join}\n{store}\n{add}\n{cmp}\n{branch}\n{sub}\n{wrap}\n{cmp}\n{read}\nfldz\n{sink}\n{done}\n{hit}\nadd eax, {start}"
        ),
    })
}

// Both operands are i32 and x87 originally stored the exact sum in an
// i64 scratch, reloading its low word. ADD has identical wrap semantics.
// Delay their reads only across a straight, independent x87 expression.
fn address(code: &[&str], i: usize) -> Option<Edit> {
    let [
        left,
        right,
        "faddp st1, st0",
        "fistp qword [ebx]",
        "fild dword [ebx]",
        rest @ ..,
    ] = &code[i..]
    else {
        return None;
    };
    let a = slot(left, "fild dword ")?;
    let b = slot(right, "fild dword ")?;
    let mut depth = 0usize;
    let mut scratch = false;
    for (n, &s) in rest.iter().enumerate() {
        match s {
            "fxch st1"
                if depth == 1
                    && rest[n..].starts_with(&[
                        "fxch st1",
                        "fistp dword [ebx]",
                        "mov eax, [ebx]",
                    ])
                    && rest.get(n + 3)?.starts_with("cmp eax, ") =>
            {
                let mut text = rest[..n].join("\n");
                text.push_str(&format!("\nmov eax, {a}\nadd eax, {b}"));
                return Some(Edit {
                    start: i,
                    end: i + 5 + n + 3,
                    text,
                });
            }
            "fstp dword [ebx]" if depth > 0 => {
                scratch = true;
                depth -= 1;
            }
            "fmulp st1, st0" | "faddp st1, st0" if depth >= 2 => depth -= 1,
            "fabs" | "fchs" | "fmul st0, st0" if depth > 0 => {}
            "fldz" | "fld1" => depth += 1,
            _ => {
                let (op, addr) = s.split_once(" dword [")?;
                if addr == "ebx]" && !scratch {
                    return None;
                }
                match op {
                    "fld" => depth += 1,
                    "fadd" | "fmul" | "fsub" | "fdiv" if depth > 0 => {}
                    _ => return None,
                }
            }
        }
    }
    None
}

fn column(addr: &str) -> Option<usize> {
    if addr == "[esi]" {
        return Some(0);
    }
    addr.strip_prefix("[esi+")?.strip_suffix(']')?.parse().ok()
}

fn table(prefix: &str, load: &str, words: usize) -> Option<Vec<u16>> {
    let name = load
        .strip_prefix("movzx eax, word [")?
        .strip_suffix("+eax*2]")?;
    name.strip_prefix("project_u16_")?.parse::<usize>().ok()?;
    let (_, data) = prefix.split_once(&format!("\n{name}:\n"))?;
    let mut values = Vec::new();
    for line in data.lines().map_while(|s| s.strip_prefix("    dw ")) {
        for n in line.split(", ") {
            values.push(n.parse().ok()?);
        }
    }
    (values.len() == words).then_some(values)
}

// A bounded zero-based loop already narrowed by the stepped-array pass.
// Enumerate only active indices, using the same signed byte extension as
// the player. A single invalid row rejects the proof for all instances.
struct Domain<'a> {
    values: &'a [u16],
    count: usize,
    first: usize,
    flag: usize,
    mask: u8,
    low: i32,
    high: i32,
    stride: i32,
    iterations: usize,
}

impl Domain<'_> {
    fn last(&self, rows: &[Vec<u8>]) -> Option<usize> {
        let mut last = None;
        for row in rows {
            let count = (*row.get(self.count)? as i8).max(0) as usize;
            let first = *row.get(self.first)? as i8 as i32;
            let limit = if row.get(self.flag)? & self.mask != 0 {
                self.high
            } else {
                self.low
            };
            for k in 0..count.min(self.iterations) {
                let length = *self.values.get((first + k as i32) as usize)? as i32;
                if length == 0 || length > limit {
                    return None;
                }
                let end = self.stride.checked_mul(k as i32)?.checked_add(length - 1)?;
                last = Some(end.max(last.unwrap_or(0)));
            }
        }
        usize::try_from(last?).ok()
    }
}

// Prove the index of a guarded u16 lookup, both arms of a selected
// maximum length and the affine base separately from the write guard.
fn bounds(
    code: &[&str],
    i: usize,
    rows: &[Vec<u8>],
    prefix: &str,
    private_slots: &BTreeSet<i32>,
    zeroed: bool,
) -> Option<Vec<Edit>> {
    let [
        "fldz",
        init,
        head,
        cursor,
        "add ecx, [esp]",
        count,
        compare,
        bypass,
        first,
        add,
        check,
        miss,
        lookup,
        success,
        fail,
        "xor eax, eax",
        hit,
        store,
        default,
        save,
        "push eax",
        load,
        mul,
        base,
        "pop eax",
        test,
        skip,
        alternate,
        second,
        label,
        reload,
        "test eax, eax",
        empty,
        limit,
        large,
        next,
        ..,
    ] = code[i..]
    else {
        return None;
    };
    let k = slot(init, "fistp dword ")?;
    let len = slot(reload, "mov eax, ")?;
    let cap = slot(save, "fistp dword ")?;
    let base_slot = slot(base.strip_suffix(", eax")?, "mov ")?;
    let exit = bypass.strip_prefix("jge ")?;
    let end = code
        .iter()
        .position(|l| l.strip_suffix(':') == Some(exit))?;
    let [_, inc, cmp, back, ..] = code[end..] else {
        return None;
    };
    let bound = cmp
        .strip_prefix(&format!("cmp dword {k}, "))?
        .parse::<i32>()
        .ok()?;
    if end <= i + 35
        || bound <= 0
        || inc != format!("inc dword {k}")
        || !private(code, back, "jl ", head)
        || cursor != format!("mov ecx, {k}")
        || compare != format!("cmp {k}, eax")
        || add != format!("add eax, {k}")
        || load != format!("mov eax, {k}")
        || refs(code, k) != 7
        || !private(code, miss, "jae ", fail)
        || !private(code, success, "jmp ", hit)
        || !private(code, skip, "jz ", label)
        || store != format!("mov {len}, eax")
        || save != second
        || refs(code, cap) != 3
        || !local(cap, private_slots)
        || limit != format!("cmp eax, {cap}")
        || empty != format!("jle {exit}")
        || large != format!("jg {exit}")
        || !next.starts_with("mov eax, [edi+ecx*4+")
        || [len, k, cap].contains(&base_slot)
        || [len, k].contains(&cap)
        || len == k
    {
        return None;
    }
    // An edge from outside could enter a guarded block with an unknown
    // counter. The only backwards edge must be the validated latch.
    for (pc, &line) in code.iter().enumerate() {
        if line == "jmp vm_next" || pc == end + 3 {
            continue;
        }
        if line.starts_with("loop") {
            return None;
        }
        if line.starts_with('j') {
            let (_, target) = line.split_once(' ')?;
            let dest = code
                .iter()
                .position(|l| l.strip_suffix(':') == Some(target))?;
            if (i + 2..=end).contains(&dest) && (!(i + 2..end).contains(&pc) || dest <= pc) {
                return None;
            }
        }
    }
    let words = check.strip_prefix("cmp eax, ")?.parse().ok()?;
    let data = table(prefix, lookup, words)?;
    let (flag, mask) = test.strip_prefix("test byte ")?.split_once(", ")?;
    let domain = Domain {
        values: &data,
        count: column(count.strip_prefix("movsx eax, byte ")?)?,
        first: column(first.strip_prefix("movsx eax, byte ")?)?,
        flag: column(flag)?,
        mask: mask.parse().ok()?,
        low: literal(prefix, default.strip_prefix("fild dword ")?)? as i32,
        high: literal(prefix, alternate.strip_prefix("fild dword ")?)? as i32,
        stride: literal(prefix, mul.strip_prefix("imul eax, ")?)? as i32,
        iterations: bound as usize,
    };
    if domain.stride < 0 {
        return None;
    }
    let last = domain.last(rows)?;
    let mut edits = vec![Edit {
        start: i + 10,
        end: i + 35,
        text: format!("{lookup}\n{store}\n{load}\n{mul}\n{base}"),
    }];
    if zeroed && let Some(edit) = write(code, i + 35, end, base_slot, len, last, bound as usize) {
        edits.push(edit);
    }
    Some(edits)
}

fn displacement(ins: &str, op: &str) -> Option<usize> {
    let d = ins
        .strip_prefix(op)?
        .strip_suffix(']')?
        .parse::<usize>()
        .ok()?;
    (d % 4 == 0).then_some(d / 4)
}

// Induction for an independent zero-filled index vector. Before each
// write, position is either the previous nonnegative index below length
// or zero. Its sole successor is position+1 (at most u16::MAX).
fn write(
    code: &[&str],
    start: usize,
    end: usize,
    base: &str,
    len: &str,
    last: usize,
    count: usize,
) -> Option<Edit> {
    if end < start + 17 {
        return None;
    }
    let [idx, cmp, skip, "xor eax, eax", label, store, ..] = code[start..end] else {
        return None;
    };
    let [
        left,
        right,
        limit,
        guard,
        "add eax, [esp]",
        output,
        miss,
        "fstp st0",
        reload,
        "inc eax",
        save,
    ] = code[end.checked_sub(11)?..end]
    else {
        return None;
    };
    let pos = slot(reload, "mov eax, ")?;
    let width = limit.strip_prefix("cmp eax, ")?.parse::<usize>().ok()?;
    let index = displacement(idx, "mov eax, [edi+ecx*4+")?;
    let buffer = displacement(output, "fst dword [edi+eax*4+")?;
    if last >= width
        || cmp != format!("cmp eax, {len}")
        || !private(code, skip, "jl ", label)
        || store != format!("mov {pos}, eax")
        || left != format!("mov eax, {base}")
        || right != format!("add eax, {pos}")
        || refs(code, pos) != 3
        || refs(code, base) != 3
        || refs(code, len) != 6
        || !private(code, guard, "jae ", miss)
        || save != format!("mov [edi+ecx*4+{}], eax", index * 4)
        || !(buffer.checked_add(width)? <= index || index.checked_add(count)? <= buffer)
    {
        return None;
    }
    // Stepped groups are disjoint between nodes. Reject any other
    // potential writer to this vector, including a dynamic array store.
    for (n, &s) in code.iter().enumerate() {
        if n == end - 1 || n == end - 6 {
            continue;
        }
        if s.contains("[edi") {
            if s.starts_with("fld ")
                || s.starts_with("fild ")
                || s == idx
                || s.starts_with("lea edx, ")
            {
                continue;
            }
            let d = displacement(s, "fstp dword [edi+ecx*4+")?;
            if !(d.checked_add(count)? <= index || index.checked_add(count)? <= d) {
                return None;
            }
        }
    }
    let body = &code[start + 6..end - 11];
    // Exactly the validated compare and subtraction may read the length
    // here. No instruction between computing and consuming the position
    // may change the scalar slots which form the write index.
    if refs(body, pos) != 0
        || refs(body, base) != 1
        || !body.contains(&format!("add eax, {base}").as_str())
        || body.iter().filter(|&&s| s == cmp).count() != 2
        || !body.contains(&format!("sub eax, {len}").as_str())
    {
        return None;
    }
    if body.iter().any(|s| {
        let op = s.split_whitespace().next().unwrap_or("");
        !(s.ends_with(':')
            || op.starts_with('f')
            || matches!(op, "cmp" | "jl" | "jae" | "jmp")
            || s.starts_with("add eax, ")
            || s.starts_with("sub eax, "))
    }) {
        return None;
    }
    Some(Edit {
        start: end - 9,
        end: end - 3,
        text: format!("add eax, [esp]\n{}", output.replacen("fst ", "fstp ", 1)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §68.3 – Loopar och index
    #[test]
    fn all_active_lengths_must_be_proven() {
        let mut d = Domain {
            values: &[4, 3, 7, 0],
            count: 0,
            first: 1,
            flag: 2,
            mask: 4,
            low: 4,
            high: 8,
            stride: 4,
            iterations: 2,
        };
        let both = vec![2, 0, 0];
        let single = vec![1, 2, 4];
        assert_eq!(d.last(&[both.clone(), single]), Some(6));
        for bad in [
            vec![1, 2, 0],
            vec![2, 2, 4],
            vec![1, 4, 4],
            vec![1, 255, 4],
            vec![1],
        ] {
            assert_eq!(d.last(&[both.clone(), bad]), None);
        }
        d.stride = i32::MAX;
        assert_eq!(d.last(&[both]), None);
    }

    // SPEC.md §68.3 – Loopar och index
    #[test]
    fn address_loads_may_cross_only_independent_expressions() {
        let code = "fild dword [edx+4]\nfild dword [edx-8]\nfaddp st1, st0\nfistp qword [ebx]\nfild dword [ebx]\nfld1\nfxch st1\nfistp dword [ebx]\nmov eax, [ebx]\ncmp eax, 19";
        let result = address(&code.lines().collect::<Vec<_>>(), 0).unwrap();
        assert_eq!(result.text, "fld1\nmov eax, [edx+4]\nadd eax, [edx-8]");
        for other in [
            "fld dword [ebx]",
            "fld1\nfst dword [edx-8]",
            ".other:\nfld1",
            "fld1\nfld1",
        ] {
            assert!(address(&code.replace("fld1", other).lines().collect::<Vec<_>>(), 0).is_none());
        }
    }

    // SPEC.md §68.3 – Loopar och index, §68.5 – Integration och verifiering
    #[test]
    fn stepped_loop_proves_store_but_keeps_modulated_read() {
        let prefix =
            "\nproject_u16_2:\n    dw 3, 4\nliteral_7: dd 0x00000004\nliteral_8: dd 0x00000008\n";
        let code = "fldz
fistp dword [edx+0]
.start:
mov ecx, [edx+0]
add ecx, [esp]
movsx eax, byte [esi+1]
cmp [edx+0], eax
jge .end
movsx eax, byte [esi+2]
add eax, [edx+0]
cmp eax, 2
jae .bad
movzx eax, word [project_u16_2+eax*2]
jmp .valid
.bad:
xor eax, eax
.valid:
mov [edx+4], eax
fild dword [ebx+literal_7-vm_tmp]
fistp dword [edx+8]
push eax
mov eax, [edx+0]
imul eax, [ebx+literal_7-vm_tmp]
mov [edx+12], eax
pop eax
test byte [esi], 32
jz .ready
fild dword [ebx+literal_8-vm_tmp]
fistp dword [edx+8]
.ready:
mov eax, [edx+4]
test eax, eax
jle .end
cmp eax, [edx+8]
jg .end
mov eax, [edi+ecx*4+32]
mov [edx+16], eax
push eax
mov eax, [edx+16]
cmp eax, [edx+4]
pop eax
jl .pos
fldz
fistp dword [edx+16]
.pos:
push eax
mov eax, [edx+16]
add eax, [edx-4]
cmp eax, [edx+4]
jl .wrapped
sub eax, [edx+4]
.wrapped:
mov [edx+20], eax
cmp eax, [edx+4]
pop eax
jl .read
fldz
fstp dword [edx+24]
jmp .value
.read:
mov eax, [edx+12]
add eax, [edx+20]
cmp eax, 8
jae .zero
add eax, [esp]
fld dword [edi+eax*4+0]
jmp .got
.zero:
fldz
.got:
fstp dword [edx+24]
.value:
fld dword [edx+24]
mov eax, [edx+12]
add eax, [edx+16]
cmp eax, 8
jae .miss
add eax, [esp]
fst dword [edi+eax*4+0]
.miss:
fstp st0
mov eax, [edx+16]
inc eax
mov [edi+ecx*4+32], eax
.end:
inc dword [edx+0]
cmp dword [edx+0], 2
jl .start";
        let trial = |s: &str, zero, slots: BTreeSet<i32>| {
            let mut node = Node {
                id: 3,
                data: String::new(),
                code: s.into(),
                rows: vec![vec![0, 2, 0], vec![32, 1, 1]],
            };
            optimize(&mut node, prefix, &slots, zero);
            node.code
        };
        let local = BTreeSet::from([8, 20]);
        let out = trial(code, true, local.clone());
        assert!(out.contains("jae .zero"));
        assert!(!out.contains(".miss") && !out.contains(".bad"));
        assert!(!out.contains("[edx+20]"));
        assert!(trial(code, false, local.clone()).contains("jae .miss"));
        assert!(trial(code, true, BTreeSet::new()).contains("[edx+20]"));
        for bad in [
            code.replace(
                ".value:",
                ".value:\nmovzx ecx, byte [esi+1]\nmov [edi+ecx*4], eax",
            ),
            code.replace(".value:", ".value:\nmov edx, eax"),
        ] {
            assert_eq!(trial(&bad, true, local.clone()), bad);
        }
        for bad in [
            code.replace("ecx*4+32", "ecx*4+24"),
            code.replace("cmp eax, 8", "cmp eax, 7"),
            code.replace(".value:", ".value:\nfstp dword [edi+ecx*4+32]"),
            code.replace("inc eax", "dec eax"),
            code.replace("jl .start", "jle .start"),
            format!("jmp .end\n{code}"),
            code.replace("sub eax, [edx+4]", "fstp dword [edx+4]"),
        ] {
            assert!(trial(&bad, true, local.clone()).contains("jae .miss"));
        }
    }
}
