//! A shared node prefix can have its own operand list before a variable
//! continuation. Two scalar resets are too short for the general x87 base
//! register heuristic. Use the first index directly for both stores when
//! every caller has the same adjacent layout, without padding the voice.
use std::collections::{BTreeMap, BTreeSet};

const PAIR: &str = "    mov eax, [frame_gate]
    and eax, [frame_trigger]
    jz .at8
    fldz
    movzx ecx, byte [esi+0]
    fstp dword [edi+ecx*4]
    fldz
    movzx ecx, byte [esi+1]
    fstp dword [edi+ecx*4]
.at8:
";

// Both writes are +0. ECX is scratch across the reset branch. Keep the
// parameter base at ESI and consume exactly one fewer byte on both paths.
const RELATIVE: &str = "    mov eax, [frame_gate]
    and eax, [frame_trigger]
    jz .at8
    fldz
    movzx ecx, byte [esi]
    fst dword [edi+ecx*4]
    fstp dword [edi+ecx*4+4]
.at8:
";

fn prefix(body: &str) -> Option<(&'static str, &'static str)> {
    let rest = body.strip_prefix(PAIR)?;
    [
        ("    add esi, 2\n", "    inc esi\n"),
        (
            "    syn_normalized 2\n    add esi, 3\n",
            "    syn_normalized 1\n    add esi, 2\n",
        ),
    ]
    .into_iter()
    .find(|(old, _)| rest.starts_with(old))
}

pub(super) fn transform(source: &str) -> Option<String> {
    let (header, rest) = source.split_once("\npatches_data:\n")?;
    let (streams, player) = rest.split_once("patches_end:\n")?;
    // Keep only symbolic, zero-offset patch references. A Global prefix
    // might otherwise change the entry offset within one shared stream.
    if header
        .lines()
        .any(|s| s.contains("patches_data") && !s.ends_with(" - patches_data"))
        || streams.contains("    dd ")
        || streams.contains("literal_bytes:")
    {
        return None;
    }
    let table: Vec<_> = player
        .split_once("\nnode_table:\n")?
        .1
        .lines()
        .map_while(|line| line.strip_prefix("    dd "))
        .collect();
    let mut opcodes = BTreeMap::new();
    for line in header
        .lines()
        .filter_map(|line| line.strip_prefix("%define OP_"))
    {
        let (op, value) = line.split_once(' ')?;
        let wire = if let Some(alias) = value.strip_prefix("OP_") {
            *opcodes.get(alias)?
        } else {
            *table.get(value.parse::<usize>().ok()?)?
        };
        opcodes.insert(op, wire);
    }
    let prefixes: Vec<_> = player
        .match_indices(PAIR)
        .filter_map(|(offset, _)| {
            let label = player[..offset].strip_suffix(":\n")?.rsplit_once('\n')?.1;
            label.strip_prefix("node_")?.parse::<usize>().ok()?;
            let (old, new) = prefix(&player[offset..])?;
            Some((label, offset, old, new))
        })
        .collect();
    let mut eligible: BTreeSet<_> = prefixes.iter().map(|p| p.0).collect();
    if eligible.is_empty() {
        return None;
    }
    // Validate all invocations before shortening any of them. The operand
    // list starts on its own db line even for a multi-line record.
    let mut calls = Vec::new();
    let mut lines = streams.split_inclusive('\n').peekable();
    let mut pos = 0;
    while let Some(line) = lines.next() {
        pos += line.len();
        if let Some(op) = line.trim_end().strip_prefix("    db OP_") {
            let label = *opcodes.get(op)?;
            if eligible.contains(label) {
                let mut args = lines
                    .peek()?
                    .trim_end()
                    .strip_prefix("    db ")?
                    .split(", ");
                let first = args.next()?;
                let second = args.next()?;
                if first.parse::<u8>().ok()?.checked_add(1) != Some(second.parse::<u8>().ok()?) {
                    eligible.remove(label);
                    continue;
                }
                let start = pos + "    db ".len() + first.len();
                calls.push((label, start..start + 2 + second.len()));
            }
        }
    }
    let mut short = String::new();
    let mut from = 0;
    let mut saved = 0;
    for (label, range) in calls {
        if eligible.contains(label) {
            short.push_str(&streams[from..range.start]);
            from = range.end;
            saved += 1;
        }
    }
    if saved == 0 {
        return None;
    }
    short.push_str(&streams[from..]);
    let (before, info) = header.split_once("; patch-bytes: ")?;
    let (bytes, after) = info.split_once('\n')?;
    let bytes = bytes.parse::<usize>().ok()?.checked_sub(saved)?;
    let mut result =
        format!("{before}; patch-bytes: {bytes}\n{after}\npatches_data:\n{short}patches_end:\n");
    let mut from = 0;
    for (label, offset, old, new) in prefixes {
        if eligible.contains(label) {
            result.push_str(&player[from..offset]);
            result.push_str(RELATIVE);
            result.push_str(new);
            from = offset + PAIR.len() + old.len();
        }
    }
    result.push_str(&player[from..]);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §42.2 – Enhetlig minneslayout och implicit adressering
    #[test]
    fn adjacent_state_and_parameter_follow_wire_order() {
        let source = format!(
            "%define OP_END 1
%define OP_NODE_0 0
%define OP_USER OP_NODE_0
; patch-bytes: 9
    db patch_0 - patches_data
patches_data:
patch_0:
    db OP_USER
    db 2, 3, 73
    db OP_USER
    db 254, 255, 95
    db OP_END
patches_end:
section .text
node_table:
    dd node_17
    dd node_end
node_17:
{PAIR}    syn_normalized 2
    add esi, 3
    jmp vm_next
"
        );
        let short = transform(&source).unwrap();
        assert!(short.contains("; patch-bytes: 7\n"));
        assert!(short.contains("    db 2, 73\n    db OP_USER\n    db 254, 95\n"));
        assert!(short.contains("    syn_normalized 1\n    add esi, 2\n"));
        for invalid in ["254, 253", "255, 0", "254, 254"] {
            assert!(transform(&source.replace("254, 255", invalid)).is_none());
        }
        assert!(transform(&source.replace(" - patches_data", " - patches_data + 4")).is_none());
    }

    // SPEC.md §42.2 – Enhetlig minneslayout och implicit adressering
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
    fn retrigger_keeps_separate_states_and_continuations() {
        use crate::export::win32::render;
        fn song() -> String {
            use crate::{
                cell::Cell,
                export,
                project::{MASTER, Project, Track},
                stack::Patch,
            };
            let mut p = Project::new(96, 60, 1, 16).unwrap();
            let voice = p.add_patch("Dual");
            p.add_track(Track {
                label: Default::default(),
                patch: voice,
                destination: MASTER,
            })
            .unwrap();
            let pattern = p.add_pattern(Default::default());
            p.append(pattern).unwrap();
            for (row, note) in [(0, 48), (1, 68), (3, 48)] {
                *p.cell_mut(pattern, 0, row).unwrap() = Cell::note(note, 101).unwrap();
            }
            let build = |_, _| {
                let mut graph = crate::vm::Graph::default();
                for source in [
                    "gtin g,t; nin n; float x; float y; out l; if t && g { x=0; y=0; } x=x+0.125; y=(x+y)*0.25; l=x+y;",
                    "gtin g,t; nin n; float x; float y; out l; if t && g { x=0; y=0; } x=n*0.001+x; y=(x+y)*0.25; l=y-x;",
                ] {
                    graph.add(source)?;
                }
                graph.add("in a; in b; audioout l,r; l=a; r=b;")?;
                graph.connect(0, "l", 2, "a")?;
                graph.connect(1, "l", 2, "b")?;
                Patch::compile_song_graph(graph, p.sample_rate(), &[], false)
            };
            let [_, shared, _] = export::compile_variants(&p, build).unwrap();
            shared.source
        }
        let source = song();
        let expected = render(&source);
        assert!(expected.iter().any(|pair| pair[0] != pair[1]));
        let actual = render(&transform(&source).unwrap());
        assert_eq!(actual.len(), expected.len());
        for (a, b) in actual.iter().zip(&expected) {
            assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits));
        }
    }
}
