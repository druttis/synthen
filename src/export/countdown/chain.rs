use std::{collections::BTreeMap, fmt::Write};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Layout {
    Inline,
    Dense,
    Mixed,
}

/// A handler ends at the dispatch jump, not the next non-local label.
/// STORE and ADD can have two entry points into a single sequence of bytes.
pub(super) fn emit(
    handlers: &str,
    entries: &[(String, String)],
    layout: Layout,
    calls: bool,
) -> Option<String> {
    const NEXT: &str = "    jmp vm_next\n";
    let mut ids: BTreeMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(i, (old, _))| (old.as_str(), i))
        .collect();
    if ids.len() != entries.len() {
        return None;
    }

    let mut inline = vec![None; entries.len()];
    let mut external = String::new();
    for block in handlers.split_inclusive(NEXT) {
        let block = block.trim_start_matches('\n');

        let mut body = String::with_capacity(block.len());
        let mut labels = Vec::new();
        for line in block.strip_suffix(NEXT)?.lines() {
            if let Some(old) = line.strip_suffix(':').filter(|s| !s.starts_with('.')) {
                let i = ids.remove(old)?;
                labels.push(i);
                writeln!(body, "{}_node:", entries[i].1).unwrap();
            } else {
                // Keep NASM local labels scoped to the same entry point.
                if labels.is_empty() {
                    return None;
                }
                writeln!(body, "{line}").unwrap();
            }
        }
        body.push_str(if calls { "    ret\n" } else { NEXT });
        let i = *labels.first()?;
        let name = &entries[i].1;
        let small = name.starts_with("VMOP_") && name != "VMOP_ACTIVE";
        if labels.len() == 1 && (layout == Layout::Inline || (layout == Layout::Mixed && small)) {
            inline[i] = Some(body);
        } else {
            external.push_str(&body);
        }
    }
    if !ids.is_empty() {
        return None;
    }

    let mut chain = String::new();
    for ((_, name), body) in entries.iter().zip(inline) {
        chain.push_str("    dec eax\n");
        if let Some(body) = body {
            writeln!(chain, "    jnz {name}_skip").unwrap();
            chain.push_str(&body);
            writeln!(chain, "{name}_skip:").unwrap();
        } else {
            writeln!(chain, "    jz {name}_node").unwrap();
        }
    }
    // ID zero remains negative after every decrement and falls through.
    if calls {
        // Discard the per-command return, then return to the patch caller.
        chain.push_str("    pop ecx\n");
    }
    chain.push_str("    ret\n");
    chain.push_str(&external);
    Some(chain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emit(handlers: &str, entries: &[(String, String)], layout: Layout) -> Option<String> {
        super::emit(handlers, entries, layout, false)
    }

    // SPEC.md §82.2 – Dispatch och val
    #[test]
    fn dec_order_and_local_labels_survive_all_layouts() {
        let handlers = concat!(
            "node_active:\n.collect:\n    loop .collect\n    jmp vm_next\n",
            "\nnode_0:\n    jz .collect\n.collect:\n    fldz\n    jmp vm_next\n",
            "\nnode_1:\n    fmulp st1, st0\n    jmp vm_next\n"
        );
        let entries = [
            ("node_1".into(), "VMOP_MULP".into()),
            ("node_0".into(), "CODE_OSC".into()),
            ("node_active".into(), "VMOP_ACTIVE".into()),
        ];
        for layout in [Layout::Inline, Layout::Dense, Layout::Mixed] {
            let asm = emit(handlers, &entries, layout).unwrap();
            let (dispatch, external) = asm.split_once("    ret\n").unwrap();
            assert_eq!(dispatch.matches("    dec eax\n").count(), 3);
            assert!(dispatch.find("VMOP_MULP").unwrap() < dispatch.find("CODE_OSC").unwrap());
            assert!(dispatch.find("CODE_OSC").unwrap() < dispatch.find("VMOP_ACTIVE").unwrap());
            assert_eq!(
                external.contains("VMOP_MULP_node:"),
                layout == Layout::Dense
            );
            assert_eq!(
                external.contains("CODE_OSC_node:"),
                layout != Layout::Inline
            );
            assert_eq!(
                external.contains("VMOP_ACTIVE_node:"),
                layout != Layout::Inline
            );
            assert!(asm.contains("VMOP_ACTIVE_node:\n.collect:\n    loop .collect\n"));
            assert!(asm.contains("CODE_OSC_node:\n    jz .collect\n.collect:\n"));
            assert_eq!(asm.matches("    jmp vm_next\n").count(), 3);
        }
    }

    // SPEC.md §82.3 – Verifiering, §81.3 – Verifiering
    #[test]
    fn nonadjacent_ids_keep_overlapping_carry_entries_together() {
        let handlers = concat!(
            "node_0:\n    clc\n    db 0xb0\nnode_1:\n    stc\n",
            "    jnc .save\n    fadd dword [edi]\n.save:\n    fstp dword [edi]\n    jmp vm_next\n",
            "node_2:\n    fld1\n    jmp vm_next\n"
        );
        let entries = [
            ("node_1".into(), "VMOP_FADD".into()),
            ("node_2".into(), "VMOP_ONE".into()),
            ("node_0".into(), "VMOP_FSTO".into()),
        ];
        for layout in [Layout::Inline, Layout::Dense, Layout::Mixed] {
            let asm = emit(handlers, &entries, layout).unwrap();
            assert!(asm.starts_with("    dec eax\n    jz VMOP_FADD_node\n"));
            assert!(asm.contains("    dec eax\n    jz VMOP_FSTO_node\n    ret\n"));
            assert!(asm.contains(
                "VMOP_FSTO_node:\n    clc\n    db 0xb0\nVMOP_FADD_node:\n    stc\n    jnc .save\n"
            ));
            assert_eq!(asm.matches(".save:").count(), 1);
        }
    }

    // SPEC.md §82.2 – Dispatch och val
    #[test]
    fn empty_program_returns_and_unmatched_handlers_are_rejected() {
        assert_eq!(emit("", &[], Layout::Dense).as_deref(), Some("    ret\n"));
        let entries = [("node_0".into(), "VMOP_ZERO".into())];
        let handler = "node_0:\n    fldz\n    jmp vm_next\n";
        assert!(emit("", &entries, Layout::Dense).is_none());
        assert!(emit(handler, &[], Layout::Dense).is_none());
        assert!(emit(handler.trim_end(), &entries, Layout::Dense).is_none());
        assert!(emit(&handler.repeat(2), &entries, Layout::Dense).is_none());
    }
}
