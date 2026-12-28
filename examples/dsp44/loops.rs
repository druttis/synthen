//! Fold affine sequences of generated three-argument DSP calls. The kernel
//! can clobber general registers and arithmetic flags: all loop state lives
//! below the arguments, outside the kernel's stack frame.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct Tap<'a> {
    state: i32,
    literal: usize,
    parameter: i32,
    kernel: &'a str,
}

fn tap<'a>(lines: &[&'a str]) -> Option<Tap<'a>> {
    let [state, load, parameter, arg, offset, call] = lines.get(..6)? else {
        return None;
    };
    let state: i32 = state
        .strip_prefix("    fild dword [edx+")?
        .strip_suffix(']')?
        .parse()
        .ok()?;
    let literal: usize = load
        .strip_prefix("    fild dword [ebx+literal_")?
        .strip_suffix("-vm_tmp]")?
        .parse()
        .ok()?;
    let parameter = parameter.strip_prefix("    push dword ")?.parse().ok()?;
    let kernel = call.strip_prefix("    call ")?;
    kernel.strip_prefix("kernel_")?.parse::<usize>().ok()?;
    (*arg == format!("    push dword [literal_{literal}]")
        && *offset == format!("    push dword {state}")
        && state >= 0)
        .then_some(Tap {
            state,
            literal,
            parameter,
            kernel,
        })
}

fn pool_entry(line: &str) -> Option<usize> {
    let (id, value) = line.strip_prefix("literal_")?.split_once(": dd 0x")?;
    u32::from_str_radix(value, 16).ok()?;
    id.parse().ok()
}

// The only accepted callee ABI is the exporter's balanced, callee-cleanup
// kernel. Check the return size and exclude nested calls.
fn kernels<'a>(lines: &[&'a str]) -> BTreeSet<&'a str> {
    let mut result = BTreeSet::new();
    let mut name = None;
    for &line in lines {
        if line.starts_with("kernel_") && line.ends_with(':') {
            name = line.strip_suffix(':');
        } else if line.trim_start().starts_with("ret") {
            if let Some(key) = name.take()
                && line == "    ret 12"
            {
                result.insert(key);
            }
        } else if line.starts_with("    call ")
            || (!line.starts_with([' ', '.']) && !line.is_empty())
        {
            name = None;
        }
    }
    result
}

pub fn transform(src: &str) -> String {
    if src.contains(".dsp44_taps_") {
        return src.to_owned();
    }
    let lines: Vec<_> = src.lines().collect();
    let kernels = kernels(&lines);
    let pool: BTreeMap<_, _> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| Some((pool_entry(l)?, i)))
        .collect();
    let mut out = String::new();
    let mut cursor = 0;
    while cursor < lines.len() {
        let rest = &lines[cursor..];
        if let Some(first) = tap(rest)
            && kernels.contains(first.kernel)
            && let Some(&entry) = pool.get(&first.literal)
            && let Some(second) = tap(&rest[6..])
            && let Some(stride) = second.state.checked_sub(first.state)
            && let Some(step) = second.parameter.checked_sub(first.parameter)
        {
            // Require one contiguous, unpadded dd per literal. Values need
            // not be related: both loads preserve their exact original bits.
            let count = rest
                .as_chunks::<6>()
                .0
                .iter()
                .enumerate()
                .take_while(|&(i, block)| {
                    let Some(t) = tap(block) else { return false };
                    t.kernel == first.kernel
                        && first.literal.checked_add(i) == Some(t.literal)
                        && pool.get(&t.literal) == Some(&(entry + i))
                        && i64::from(t.state)
                            == i64::from(first.state) + i as i64 * i64::from(stride)
                        && i64::from(t.parameter)
                            == i64::from(first.parameter) + i as i64 * i64::from(step)
                })
                .count();
            if count >= 4 && i32::try_from(count).is_ok() {
                out.push_str(&emit(first, stride, step, count, cursor));
                cursor += 6 * count;
                continue;
            }
        }
        out.push_str(lines[cursor]);
        out.push('\n');
        cursor += 1;
    }
    if !src.ends_with('\n') {
        out.pop();
    }
    out
}

fn emit(t: Tap<'_>, stride: i32, step: i32, count: usize, id: usize) -> String {
    let Tap {
        state,
        literal,
        parameter,
        kernel,
    } = t;
    // At loop entry [esp] holds incoming flags, [esp+4] the zero-based
    // counter. Restore ECX and flags immediately before each call. After
    // ret 12, discard the saved copies, preserving the callee's outputs.
    format!(
        "    push dword 0
    pushfd
.dsp44_taps_{id}:
    push ecx
    imul ecx, dword [esp+8], {stride}
    fild dword [edx+ecx+{state}]
    mov ecx, [esp+8]
    fild dword [ebx+ecx*4+literal_{literal}-vm_tmp]
    imul ecx, ecx, {step}
    add ecx, {parameter}
    push ecx
    mov ecx, [esp+12]
    push dword [literal_{literal}+ecx*4]
    imul ecx, ecx, {stride}
    add ecx, {state}
    push ecx
    mov ecx, [esp+12]
    push dword [esp+16]
    popfd
    call {kernel}
    lea esp, [esp+8]
    pushfd
    inc dword [esp+4]
    cmp dword [esp+4], {count}
    jb .dsp44_taps_{id}
    popfd
    lea esp, [esp+4]
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(n: usize) -> String {
        let mut src = String::new();
        for i in 0..n {
            src.push_str(&format!("literal_{i}: dd 0x{:08x}\n", i * i + 3));
        }
        src.push_str("node_5:\n");
        for i in 0..n {
            let state = 8 + 12 * i;
            src.push_str(&format!("    fild dword [edx+{state}]\n    fild dword [ebx+literal_{i}-vm_tmp]\n    push dword {}\n    push dword [literal_{i}]\n    push dword {state}\n    call kernel_7\n",90-3*i));
        }
        src + "kernel_7:\n    ret 12\n"
    }

    // SPEC.md §44.2 – Stegvisa parametrar
    #[test]
    fn folds_affine_calls_and_preserves_literal_bits() {
        let src = fixture(6);
        let asm = transform(&src);
        assert_eq!(asm.matches("call kernel_7").count(), 1);
        assert!(asm.contains("imul ecx, ecx, -3"));
        assert!(asm.contains("[literal_0+ecx*4]"));
        assert!(asm.contains("cmp dword [esp+4], 6"));
        assert!(asm.starts_with(src.split_once("node_5:").unwrap().0));
    }

    // SPEC.md §44.2 – Stegvisa parametrar
    #[test]
    fn refuses_unsafe_or_short_runs() {
        let src = fixture(4);
        for case in [
            fixture(2),
            src.replace("ret 12", "ret 8"),
            src.replace("literal_2:", "align 8\nliteral_2:"),
            src.replace("push dword 84", "push dword 86"),
            src.replace(
                "    fild dword [edx+32]",
                ".target:\n    fild dword [edx+32]",
            ),
            src.replace("push dword [literal_1]", "push dword [literal_3]"),
        ] {
            assert_eq!(transform(&case), case);
        }
    }
}
