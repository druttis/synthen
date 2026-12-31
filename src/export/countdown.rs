//! Finalize a canonical mixed VM after optional opcode-stream interning.
mod chain;
use super::{OpcodeOrder, SongAsm, split_streams};
use chain::Layout;
use std::{collections::BTreeMap, fmt::Write};

struct Entry<'a> {
    target: &'a str,
    name: String,
    old: usize,
    uses: usize,
}

fn dispatch(source: &str, layout: Layout, calls: bool) -> Option<String> {
    if source.contains(" equ patches_data") {
        return None;
    }
    let (header, table) = source.split_once("\nnode_table:\n")?;
    let (table, body) = table.split_once("node_end:\n    ret\n")?;
    let targets = table
        .lines()
        .map(|line| line.strip_prefix("    dd "))
        .collect::<Option<Vec<_>>>()?;
    let (fetch, rest) = body.split_once("    jmp [node_table + eax*4]\n")?;
    let tail = rest
        .rsplit_once("    jmp vm_next\n")
        .map_or(rest, |(_, tail)| tail);
    let handlers = &rest[..rest.len() - tail.len()];
    let mut ids = BTreeMap::new();
    let mut entries = Vec::<Entry>::new();
    // Parse exact tokens. OP_NODE_n can have a second, human-readable alias.
    for line in header.lines() {
        if let Some(def) = line.strip_prefix("%define OP_") {
            let (symbol, value) = def.split_once(' ')?;
            let id = if let Ok(old) = value.parse::<usize>() {
                let name = if symbol.starts_with("NODE_") {
                    format!("CODE_{symbol}")
                } else {
                    format!("VMOP_{symbol}")
                };
                entries.push(Entry {
                    target: *targets.get(old)?,
                    name,
                    old,
                    uses: 0,
                });
                entries.len() - 1
            } else {
                let id: usize = *ids.get(value.strip_prefix("OP_")?)?;
                entries[id].name = format!("CODE_{symbol}");
                id
            };
            ids.insert(symbol, id);
        } else if let Some((_, symbol)) = command(line) {
            entries[*ids.get(symbol)?].uses += 1;
        }
    }
    if entries.len() != targets.len() || entries.first()?.target != "node_end" {
        return None;
    }
    let mut order: Vec<_> = (0..entries.len()).collect();
    order[1..].sort_by_key(|&id| std::cmp::Reverse(entries[id].uses));
    let mut out = String::with_capacity(source.len());
    let mut routines = Vec::new();
    let mut definitions = String::new();
    for (wire, &id) in order.iter().enumerate() {
        let entry = &entries[id];
        // Never change a stored record's width after patch offsets are fixed.
        if (entry.old >= 255) != (wire >= 255) {
            return None;
        }
        writeln!(definitions, "%define {} {wire}", entry.name).ok()?;
        if wire != 0 {
            routines.push((entry.target.to_owned(), entry.name.clone()));
        }
    }
    for line in header.lines() {
        if line.starts_with("%define OP_") {
            if !definitions.is_empty() {
                out.push_str(&definitions);
                definitions.clear();
            }
        } else if line.starts_with("; opcode-histogram:") {
            out.push_str("; opcode-histogram:");
            for (wire, &id) in order.iter().enumerate() {
                write!(out, " {wire}={}", entries[id].uses).ok()?;
            }
            out.push('\n');
        } else if let Some((prefix, symbol)) = command(line) {
            writeln!(out, "{prefix}{}", entries[*ids.get(symbol)?].name).ok()?;
        } else {
            writeln!(out, "{line}").ok()?;
        }
    }
    out.push_str(fetch);
    if calls {
        out.push_str("    call vm_dispatch\n    jmp vm_next\nvm_dispatch:\n");
    }
    out.push_str(&chain::emit(handlers, &routines, layout, calls)?);
    out.push_str(tail);
    Some(out)
}

fn command(line: &str) -> Option<(&'static str, &str)> {
    ["    db ", "    dd "]
        .into_iter()
        .find_map(|dir| Some((dir, line.strip_prefix(dir)?.strip_prefix("OP_")?)))
}

impl SongAsm {
    /// Keep CALL/RET players and lower compatible size trials before packing.
    pub fn finalize_countdown(source: &mut String) -> bool {
        if source.contains("node_table") {
            let Some(player) = dispatch(&source.replace("\r\n", "\n"), Layout::Inline, true) else {
                return false;
            };
            *source = player;
        }
        source.contains("    call vm_dispatch\n")
            && source.contains("%define VMOP_END 0")
            && !source.contains("node_table")
    }

    /// DEC layouts of the original mixed VM. Split streams have their own
    /// histogram because identical command runs share storage.
    pub fn countdown_variants(&self) -> Vec<(&'static str, Self)> {
        let mut variants = Vec::new();
        if !self.source.contains("; vm builtins: ") {
            return variants;
        }
        let canonical = self.source.replace("\r\n", "\n");
        let split = split_streams::split(&canonical, OpcodeOrder::Original);
        for (src, names) in [
            (
                Some(canonical.as_str()),
                [
                    ("dec-inline", "dec-inline-ret"),
                    ("dec-dense", "dec-dense-ret"),
                    ("dec-mixed", "dec-mixed-ret"),
                ],
            ),
            (
                split.as_deref(),
                [
                    ("dec-split-inline", "dec-split-inline-ret"),
                    ("dec-split-dense", "dec-split-dense-ret"),
                    ("dec-split-mixed", "dec-split-mixed-ret"),
                ],
            ),
        ] {
            let Some(src) = src else { continue };
            for ((jump, call), layout) in
                names
                    .into_iter()
                    .zip([Layout::Inline, Layout::Dense, Layout::Mixed])
            {
                for (name, calls) in [(jump, false), (call, true)] {
                    if let Some(source) = dispatch(src, layout, calls) {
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
        }
        variants
    }
}

// SPEC.md §82.3 – Verifiering
#[cfg(all(test, windows))]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn full_eax_dispatch_distinguishes_256_from_end() {
    let mut source = String::from("bits 32\n%define SONG_SAMPLES 1\n%define OP_END 0\n");
    let mut table = String::from("node_table:\n    dd node_end\n");
    let mut handlers = String::new();
    let mut stream = String::from("section .data\ncommands:\n");
    for id in 1..=256 {
        writeln!(source, "%define OP_NODE_{id} {id}").unwrap();
        writeln!(table, "    dd node_{id}").unwrap();
        if id >= 255 {
            writeln!(stream, "    db 255\n    dd OP_NODE_{id}").unwrap();
        } else {
            writeln!(stream, "    db OP_NODE_{id}").unwrap();
        }
        writeln!(
            handlers,
            "node_{id}:\n    add dword [edx], {id}\n    jmp vm_next"
        )
        .unwrap();
    }
    source.push_str(&stream);
    source.push_str("    db OP_END\nsection .text\n_synthen_render:\n    mov edx, [esp+4]\n    push esi\n    mov esi, commands\n    mov dword [edx], 0\n    call vm_run\n    pop esi\n    mov dword [edx+4], 0\n    ret\n");
    source.push_str(&table);
    source.push_str("node_end:\n    ret\nvm_run:\nvm_next:\n    movzx eax, byte [esi]\n    inc esi\n    cmp al, 255\n    jne .dispatch\n    lodsd\n.dispatch:\n    jmp [node_table + eax*4]\n");
    source.push_str(&handlers);
    for layout in [Layout::Dense, Layout::Inline, Layout::Mixed] {
        for calls in [false, true] {
            let asm = dispatch(&source, layout, calls).unwrap();
            assert_eq!(
                super::win32::render(&asm)[0].map(f32::to_bits),
                [256 * 257 / 2, 0]
            );
        }
    }
}
