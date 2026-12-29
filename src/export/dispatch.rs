//! Final VM layouts. Keep these after outlining and section placement:
//! relative entries require one continuous code section.
use super::{OpcodeOrder, SongAsm, split_streams};
use std::fmt::Write;

fn calls(source: &str, relative: bool) -> Option<String> {
    let (header, vm) = source.split_once("\nnode_table:\n")?;
    let (entries, body) = vm.split_once("node_end:\n")?;
    let (fetch, handlers) = body.split_once("    jmp [node_table + eax*4]\n")?;
    let mut out = format!("{header}\nnode_table:\n");
    if relative {
        // Bound each x86 instruction by its architectural maximum, and
        // allow a full macro expansion for normalization and other syn_ ops.
        let (code, _) = handlers.rsplit_once("    jmp vm_next\n")?;
        let mut bytes = 2 * entries.lines().count() + 32;
        for line in fetch.lines().chain(code.lines()).map(str::trim) {
            if line.starts_with("section ") || line.starts_with('%') {
                return None;
            }
            bytes += if line.starts_with("syn_") { 128 } else { 15 };
            if bytes > u16::MAX as usize {
                return None;
            }
        }
        for line in entries.lines() {
            let target = line.strip_prefix("    dd ")?;
            writeln!(out, "    dw {target} - node_table").unwrap();
        }
    } else {
        out.push_str(entries);
    }
    out.push_str("node_end:\n");
    out.push_str(fetch);
    // A wide opcode can have the same low byte as OP_END.
    out.push_str(if fetch.contains("    lodsd\n") {
        "    cmp eax, OP_END\n"
    } else {
        "    cmp al, OP_END\n"
    });
    out.push_str("    je node_end\n");
    out.push_str(if relative {
        "    movzx eax, word [node_table + eax*2]\n    add eax, node_table\n    call eax\n"
    } else {
        "    call [node_table + eax*4]\n"
    });
    out.push_str("    jmp short vm_next\n");
    out.push_str(&handlers.replace("    jmp vm_next\n", "    ret\n"));
    Some(out)
}

impl SongAsm {
    /// Final assembly alternatives for --export-variants. Keep the original
    /// available for transformations that expect JMP or movable COFF sections.
    pub fn interpreter_variants(&self, order: OpcodeOrder) -> Vec<(&'static str, Self)> {
        let mut variants = Vec::new();
        let split = split_streams::split(&self.source, order);
        for (src, names) in [
            (Some(self.source.as_str()), ["call", "relative"]),
            (split.as_deref(), ["split", "split-relative"]),
        ] {
            let Some(src) = src else { continue };
            for (relative, name) in [false, true].into_iter().zip(names) {
                if let Some(source) = calls(src, relative) {
                    variants.push((
                        name,
                        Self {
                            source,
                            voices: self.voices,
                            stolen: self.stolen,
                            dsp: 0..0,
                            facts: Default::default(),
                        },
                    ));
                }
            }
        }
        variants
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §54.1 – Anrop och retur, §54.2 – Relativ hopptabell
    #[test]
    fn wide_dispatch_never_compares_only_the_low_byte_or_truncates_offsets() {
        let src = "\nnode_table:\n    dd node_end\n    dd node_0\nnode_end:\n    ret\nvm_run:\nvm_next:\n    lodsd\n    jmp [node_table + eax*4]\nnode_0:\n    jmp vm_next\n";
        let short = calls(src, true).unwrap();
        assert!(short.contains("cmp eax, OP_END"));
        assert!(short.contains("dw node_0 - node_table"));
        assert!(!short.contains("jmp vm_next"));
        let large = src.replace(
            "node_0:\n",
            &format!("node_0:\n{}", "    fld1\n    fstp st0\n".repeat(20000)),
        );
        assert!(calls(&large, true).is_none());
        assert!(
            calls(&large, false)
                .unwrap()
                .contains("call [node_table + eax*4]")
        );
    }
}
