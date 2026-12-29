//! Independent, deterministic packing trials on the finished NASM source.
use super::SongAsm;
use std::{cmp::Reverse, collections::BTreeMap, fmt::Write, ops::Range};

/// Read a contiguous prefix of one immutable NASM pool. Stop before any
/// relocation, padding, conditional, or directive with an unknown width.
fn pool_bytes<'a>(
    label: &str,
    lines: impl Iterator<Item = &'a str>,
    defs: &BTreeMap<&str, &str>,
) -> Vec<u8> {
    let mut bytes = Vec::new();
    for line in lines {
        let line = line.split(';').next().unwrap().trim();
        if line.is_empty()
            || (label == "patches_data"
                && line
                    .strip_prefix("patch_")
                    .and_then(|s| s.strip_suffix(':'))
                    .is_some_and(|id| id.parse::<usize>().is_ok()))
        {
            continue;
        }
        let Some((directive, args)) = line.split_once(' ') else {
            break;
        };
        let width = match directive {
            "db" => 1,
            "dw" => 2,
            "dd" => 4,
            _ => break,
        };
        for token in args.split(',') {
            let mut value = token.trim();
            // A named operation may alias a numbered opcode.
            for _ in 0..2 {
                if let Some(&v) = defs.get(value) {
                    value = v;
                }
            }
            let Ok(n) = value.parse::<u32>() else {
                return bytes;
            };
            if n.leading_zeros() < 32 - width * 8 {
                return bytes;
            }
            bytes.extend_from_slice(&n.to_le_bytes()[..width as usize]);
        }
    }
    bytes
}

fn share(source: &str, literals: &[(Range<usize>, u32)]) -> Option<String> {
    if literals.is_empty() {
        return None;
    }
    let mut defs = BTreeMap::new();
    let mut hits: BTreeMap<_, _> = literals.iter().map(|(_, bits)| (*bits, None)).collect();
    let mut data = false;
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        if let Some(section) = line.strip_prefix("section ") {
            data = section == ".data";
        }
        if let Some((name, value)) = line
            .strip_prefix("%define ")
            .and_then(|s| s.split_once(' '))
            && name.starts_with("OP_")
        {
            defs.insert(name, value);
        }
        if data
            && let Some(
                label @ ("sequences" | "note_pattern_pool" | "full_pattern_pool" | "patches_data"),
            ) = line.strip_suffix(':')
        {
            let bytes = pool_bytes(label, lines.clone(), &defs);
            for (offset, word) in bytes.windows(4).enumerate() {
                let bits = u32::from_le_bytes(word.try_into().unwrap());
                if let Some(slot) = hits.get_mut(&bits) {
                    slot.get_or_insert((label, offset));
                }
            }
        }
    }
    let mut result = String::new();
    let mut pos = 0;
    for (row, bits) in literals {
        if let Some((pool, offset)) = hits[bits] {
            let (literal, _) = source[row.clone()].split_once(':')?;
            result.push_str(&source[pos..row.start]);
            writeln!(result, "{literal} equ {pool} + {offset}").unwrap();
            pos = row.end;
        }
    }
    if pos == 0 {
        return None;
    }
    result.push_str(&source[pos..]);
    Some(result)
}

/// Reorder complete records without moving intervening data such as vm_tmp.
fn permute(source: &str, slots: &[Range<usize>], order: &[usize]) -> String {
    let mut result = String::with_capacity(source.len());
    let mut pos = 0;
    for (slot, &id) in slots.iter().zip(order) {
        result.push_str(&source[pos..slot.start]);
        result.push_str(&source[slots[id].clone()]);
        pos = slot.end;
    }
    result.push_str(&source[pos..]);
    result
}

fn table_row(line: &str) -> bool {
    let Some((directive, data)) = line.trim_start().split_once(' ') else {
        return false;
    };
    matches!(directive, "db" | "dw" | "dd")
        && data
            .trim_end()
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b' ' | b','))
}

fn closed(body: &str) -> bool {
    let last = body.trim_end().lines().next_back().unwrap_or("").trim();
    last == "ret"
        || last.strip_prefix("jmp ").is_some_and(|target| {
            !target.is_empty()
                && target
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

impl SongAsm {
    /// Apply after outlining. The original source remains the reference.
    pub fn layouts(&self) -> Vec<(&'static str, Self)> {
        let s = self.source.as_str();
        let mut trials = Vec::new();
        let mut add = |name, source: String| {
            if source != s {
                trials.push((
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
        };
        let mut counts = BTreeMap::new();
        for token in s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if token.starts_with("literal_") {
                *counts.entry(token).or_insert(0usize) += 1;
            }
        }
        let mut literals = Vec::new();
        let mut data_literals = Vec::new();
        let mut data = false;
        let mut values = Vec::new();
        let mut tables = Vec::new();
        let mut nodes = Vec::new();
        let mut offset = 0;
        let mut lines = s.split_inclusive('\n').peekable();
        while let Some(line) = lines.next() {
            let start = offset;
            offset += line.len();
            let line = line.trim_end();
            if let Some(section) = line.strip_prefix("section ") {
                data = section == ".data";
            }
            if let Some((label, value)) = line.split_once(": dd 0x")
                && let Some(number) = label.strip_prefix("literal_")
                && number.parse::<usize>().is_ok()
                && value.len() == 8
                && let Ok(bits) = u32::from_str_radix(value, 16)
            {
                literals.push(start..offset);
                values.push((bits, counts[label]));
                if data {
                    data_literals.push((start..offset, bits));
                }
            }
            if matches!(
                line,
                "sequences:"
                    | "note_pattern_pool:"
                    | "full_pattern_pool:"
                    | "voice_bases:"
                    | "voice_strides:"
            ) {
                let header_end = offset;
                while let Some(row) = lines.next_if(|row| table_row(row)) {
                    offset += row.len();
                }
                if offset > header_end {
                    tables.push(start..offset);
                }
            }
            if let Some(id) = line.strip_prefix("node_").and_then(|v| v.strip_suffix(':'))
                && id.parse::<usize>().is_ok()
            {
                nodes.push(start);
            }
        }
        // Byte-indexed stream operands require aligned words within reach of EBX.
        if !s.contains("-vm_tmp+128)/4")
            && let Some(shared) = share(s, &data_literals)
        {
            add("share", shared);
        }
        if literals.len() > 1 {
            let mut ids: Vec<_> = (0..literals.len()).collect();
            ids.sort_by_key(|&i| values[i].0);
            add("literal-value", permute(s, &literals, &ids));
            let mut ids: Vec<_> = (0..literals.len()).collect();
            ids.sort_by_key(|&i| Reverse(values[i].1));
            add("literal-use", permute(s, &literals, &ids));
        }
        if tables.len() > 1 {
            add(
                "tables",
                permute(s, &tables, &(0..tables.len()).rev().collect::<Vec<_>>()),
            );
        }
        let Some(table) = s.find("node_table:\n") else {
            return trials;
        };
        if nodes.len() > 1
            && let Some(end) = s.find("; The render entry point clears this state")
            && end > nodes[nodes.len() - 1]
        {
            nodes.push(end);
            let bodies: Vec<_> = nodes.windows(2).map(|w| w[0]..w[1]).collect();
            if bodies.iter().all(|r| closed(&s[r.clone()])) {
                let mut ids: Vec<_> = (0..bodies.len()).rev().collect();
                add("nodes", permute(s, &bodies, &ids));
                ids.reverse();
                ids.sort_by_key(|&i| bodies[i].len());
                add("node-length", permute(s, &bodies, &ids));
            }
        }
        if let Some(start) = s.find("vm_round:\n")
            && start < table
            && let Some((body, _)) = s[start..table].split_once("\n    ret\n")
            && body.matches("%if").count() == body.matches("%endif").count()
        {
            let end = start + body.len() + "\n    ret\n".len();
            let mut moved = s.to_owned();
            moved.insert_str(table, &s[start..end]);
            moved.replace_range(start..end, "");
            add("helper", moved);
        }
        // _synthen_render clears DF before any dispatch.
        add(
            "dispatch",
            s.replace(
                "vm_next:\n    movzx eax, byte [esi]\n    inc esi\n",
                "vm_next:\n    xor eax, eax\n    lodsb\n",
            ),
        );
        if let Some(start) = s.find("node_active:\n")
            && let Some((body, _)) = s[start..].split_once("\n    jmp vm_next\n")
        {
            let mut swapped = s.to_owned();
            let replacement = body
                .replace("eax", "@scratch@")
                .replace("edx", "eax")
                .replace("@scratch@", "edx");
            swapped.replace_range(start..start + body.len(), &replacement);
            add("active-reg", swapped);
        }
        trials
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §20.11 – Jämförelse, verifiering och urval
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn emitted_layouts_match_all_reference_bits() {
        use crate::{
            cell::Cell,
            export,
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(1, 60, 1, 4).unwrap();
        let patch = p.add_patch("Signal");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        // SPEC.md §20.9 – Delning av konstantdata
        // An empty row followed by (49, 63) encodes 0.69140625f32.
        *p.cell_mut(pattern, 0, 1).unwrap() = Cell::note(49, 63).unwrap();
        *p.cell_mut(pattern, 0, 2).unwrap() = Cell::OFF;
        let reference = export::compile(&p, |_, keep| {
            let mut graph = Graph::default();
            graph.add(
                "vin v; gtin g,t; audioout l,r; aout active; l=v*0.69140625; r=g*0.21+t; active=g;",
            )?;
            Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)
        })
        .unwrap();
        let bits = |src: &str| {
            crate::export::win32::render(src)
                .into_iter()
                .map(|f| f.map(f32::to_bits))
                .collect::<Vec<_>>()
        };
        let expected = bits(&reference.source);
        let variants = reference.layouts();
        assert!(variants.iter().any(|(name, _)| *name == "dispatch"));
        assert!(variants.iter().any(|(name, _)| *name == "share"));
        for (name, variant) in variants {
            assert_eq!(bits(&variant.source), expected, "{name}");
        }
    }

    fn song(source: &str) -> SongAsm {
        SongAsm {
            source: source.into(),
            voices: 2,
            stolen: false,
            dsp: 0..0,
            facts: Default::default(),
        }
    }

    // SPEC.md §20.9 – Delning av konstantdata
    #[test]
    fn shares_unaligned_exact_words_in_immutable_pools() {
        let s = song(
            "%define OP_NODE_2 128\n%define OP_A OP_NODE_2\nsection .data\nsequences:\n    db 42, 0\n    dw 32768\n    db 63\npatches_data:\npatch_0:\n    db 10, 0, 0, 0\npatch_1:\n    db OP_A\nliteral_0: dd 0x3f800000\nliteral_1: dd 0x80000000\nliteral_2: dd 0x3f800001\n    fld dword [ebx+literal_0-vm_tmp]\n",
        );
        let (_, variant) = s
            .layouts()
            .into_iter()
            .find(|(name, _)| *name == "share")
            .unwrap();
        assert!(variant.source.ends_with("literal_0 equ sequences + 1\nliteral_1 equ patches_data + 1\nliteral_2: dd 0x3f800001\n    fld dword [ebx+literal_0-vm_tmp]\n"));
    }

    // SPEC.md §20.9 – Delning av konstantdata
    #[test]
    fn no_cross_pool_or_mutable_or_relocated_words() {
        let s = song(
            "section .data\nsequences:\n    db 1, 2\nfull_pattern_pool:\n    db 3, 4\n    dd address\n    dd 67305985\nvm_tmp:\n    db 1, 2, 3, 4\nliteral_0: dd 0x04030201\nsection .bss\npatches_data:\n    db 1, 2, 3, 4\n",
        );
        assert!(s.layouts().iter().all(|(name, _)| *name != "share"));
    }

    // SPEC.md §20.3 – Automatisk sökning med Crinkler
    #[test]
    fn direct_data_keeps_payloads_and_gaps_intact() {
        let s = song(
            "literal_0: dd 0x40000000\nvm_tmp: dq 0\nliteral_1: dd 0x3f800000\n    fld dword [literal_1]\nsequences:\n    db 1, 0\n    db 3, 2\nvoice_bases:\n    dw 7\n",
        );
        let layouts = s.layouts();
        assert_eq!(layouts.len(), 3);
        for (name, variant) in layouts {
            assert_eq!(variant.voices, 2);
            if name == "tables" {
                assert!(
                    variant.source.ends_with(
                        "voice_bases:\n    dw 7\nsequences:\n    db 1, 0\n    db 3, 2\n"
                    )
                );
            } else {
                assert!(variant.source.starts_with(
                    "literal_1: dd 0x3f800000\nvm_tmp: dq 0\nliteral_0: dd 0x40000000\n"
                ));
            }
        }
    }

    // SPEC.md §20.3 – Automatisk sökning med Crinkler
    #[test]
    fn skip_adjacent_nodes_with_fallthrough() {
        let s = song(
            "node_table:\nnode_1:\n    nop\nnode_2:\n    ret\n; The render entry point clears this state\n",
        );
        assert!(s.layouts().is_empty());
    }
}
