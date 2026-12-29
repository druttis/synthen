//! Forward a local Float32 through a sum into its second consumer.
//! Removing a store must not remove a rounding: every reaching producer
//! here is either FLDZ or an array element already stored as Float32.
use super::Node;
use std::collections::BTreeSet;

pub(super) fn optimize(node: &mut Node, private: &BTreeSet<i32>) {
    let lines: Vec<_> = node.code.lines().map(str::trim).collect();
    if let Some(code) = lines
        .windows(7)
        .enumerate()
        .find_map(|(i, _)| forward(&lines, i, private))
    {
        node.code = code;
    }
}

fn forward(lines: &[&str], i: usize, private: &BTreeSet<i32>) -> Option<String> {
    let [store, label, load, add, sum, reload, next, ..] = lines[i..] else {
        return None;
    };
    let slot = store
        .strip_prefix("fstp dword [edx")?
        .strip_suffix(']')?
        .parse::<i32>()
        .ok()?;
    let addr = format!("[edx{slot:+}]");
    let accumulator = load
        .strip_prefix("fld dword [edx")?
        .strip_suffix(']')?
        .parse::<i32>()
        .ok()?;
    // The following load already needed the extra x87 stack entry.
    if !next.starts_with("fld dword [")
        || !private.contains(&slot)
        || slot == accumulator
        || accumulator % 4 != 0
        || sum != format!("fstp dword [edx{accumulator:+}]")
        || add != format!("fadd dword {addr}")
        || reload != format!("fld dword {addr}")
        || lines.iter().filter(|l| l.contains(&addr)).count() != 4
    {
        return None;
    }
    // No indirect scalar access can alias the private word. Indexed
    // addresses in the stepped array group are beyond all scalar slots.
    if !super::ranges::direct_slots(lines) {
        return None;
    }
    let dest = label.strip_suffix(':')?;
    let previous = lines[..i].iter().rposition(|&s| s == store)?;
    let jump = format!("jmp {dest}");
    if previous == 0
        || lines[previous - 1] != "fldz"
        || lines.get(previous + 1)? != &jump
        || !unique(lines, dest)
    {
        return None;
    }
    let [check, "add eax, [esp]", read, branch, miss, "fldz", done] =
        lines.get(i.checked_sub(7)?..i)?
    else {
        return None;
    };
    if check.strip_prefix("jae ")? != miss.strip_suffix(':')?
        || branch.strip_prefix("jmp ")? != done.strip_suffix(':')?
        || !unique(lines, miss.strip_suffix(':')?)
        || !unique(lines, done.strip_suffix(':')?)
        || !read.starts_with("fld dword [edi+eax*4+")
    {
        return None;
    }
    let mut out = String::new();
    for (n, &s) in lines.iter().enumerate() {
        if n == previous || n == i || n == i + 5 {
            continue;
        }
        if !s.ends_with(':') {
            out.push_str("    ");
        }
        out.push_str(if n == i + 3 { "fadd st0, st1" } else { s });
        out.push('\n');
    }
    Some(out)
}

fn unique(lines: &[&str], label: &str) -> bool {
    label.starts_with('.')
        && lines
            .iter()
            .filter(|l| l.split_once(' ').is_some_and(|(_, dst)| dst == label))
            .count()
            == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §68.3 – Loopar och index
    #[test]
    fn both_paths_must_produce_float32_and_only_the_sum_may_observe_the_slot() {
        let text = "fldz
fstp dword [edx-8]
jmp .both
.read:
cmp eax, 20
jae .miss
add eax, [esp]
fld dword [edi+eax*4+0]
jmp .done
.miss:
fldz
.done:
fstp dword [edx-8]
.both:
fld dword [edx+4]
fadd dword [edx-8]
fstp dword [edx+4]
fld dword [edx-8]
fld dword [ebp+4]";
        let apply = |s: &str, p: &BTreeSet<i32>| {
            let lines: Vec<_> = s.lines().collect();
            forward(&lines, 12, p)
        };
        let local = BTreeSet::from([-8]);
        assert!(apply(text, &local).unwrap().contains("fadd st0, st1"));
        assert!(apply(text, &BTreeSet::new()).is_none());
        for other in [
            text.replace("fld dword [ebp+4]", "fmulp st1, st0"),
            text.replace("fldz", "faddp st1, st0"),
            format!("{text}\njz .both"),
            format!("{text}\nfld dword [edx-8]"),
            text.replace("edx+4", "edx-8"),
        ] {
            assert!(apply(&other, &local).is_none());
        }
    }
}
