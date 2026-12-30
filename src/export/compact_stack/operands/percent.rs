//! One signed byte per exact hundredth. Keep the existing /128 path intact.
use super::{Node, floats, rebase, remove, rewrite};
use crate::export::SongAsm;
use std::collections::{BTreeMap, BTreeSet};

// REP STOSB leaves ECX zero. FNSAVE has reset the x87 control word.
// Divide integers before the Float32 store: multiplying by a rounded 0.01
// would give different results for some numerators.
const INIT: &str = "    push byte 100
.percent_init:
    movsx eax, cl
    push eax
    fild dword [esp]
    pop eax
    fidiv dword [esp]
    fstp dword [percent_table+ecx*4]
    inc cl
    jnz .percent_init
    pop eax
";

pub(in crate::export) fn candidate(song: &SongAsm) -> Option<String> {
    let prefix = song.source.get(..song.dsp.start)?;
    let body = song.source.get(song.dsp.clone())?;
    // Included player.asm follows checkout line endings, emitted data does not.
    let clear = [
        "    mov ecx, syn_bss_end - normalized\n    rep stosb\n",
        "    mov ecx, syn_bss_end - normalized\r\n    rep stosb\r\n",
    ]
    .into_iter()
    .find(|&s| prefix.contains(s))?;
    const BSS: &str = "section .bss\nnormalized:\n";
    if prefix.contains("%define EXTENDED_PRECISION")
        || !body.contains(" dword [esi")
        || !prefix.contains(BSS)
        || prefix.contains("percent_table")
    {
        return None;
    }
    let mut savings = 0;
    let source = rewrite(prefix, body, |node| savings += optimize(node))?;
    // Allow every potentially short jump back to dispatch to grow, even
    // in later routines. Each instruction occupies at least one byte.
    let jumps = body
        .lines()
        .filter(|s| s.starts_with("    "))
        .take(128)
        .filter(|s| s.trim() == "jmp vm_next")
        .count();
    if savings <= 28 + 3 * jumps {
        return None;
    }
    let mut source = source
        .replacen(
            BSS,
            "section .bss\npercent_table: resd 256\nnormalized:\n",
            1,
        )
        .replacen(clear, &format!("{clear}{INIT}"), 1);
    source.push_str(&song.source[song.dsp.end..]);
    Some(source)
}

fn encode(bits: u32) -> Option<u8> {
    let n = (f32::from_bits(bits) * 100.).round() as i8;
    ((-100..=100).contains(&n) && (f32::from(n) / 100.).to_bits() == bits).then_some(n as u8)
}

fn optimize(node: &mut Node) -> usize {
    if node.rows.len() < 4 {
        return 0;
    }
    let fields: BTreeSet<_> = node
        .code
        .lines()
        .filter_map(|s| floats::field(s).map(|(_, i)| i))
        .collect();
    let mut savings = 0;
    // Shrinking a later field cannot change an earlier field's offset.
    for offset in fields.into_iter().rev() {
        if let Some((shorter, saved)) = trial(node, offset) {
            *node = shorter;
            savings += saved;
        }
    }
    savings
}

fn trial(node: &Node, offset: usize) -> Option<(Node, usize)> {
    let end = offset.checked_add(4)?;
    let bytes = node
        .rows
        .iter()
        .map(|row| encode(u32::from_le_bytes(row.get(offset..end)?.try_into().ok()?)))
        .collect::<Option<Vec<_>>>()?;
    let lines: Vec<_> = node.code.lines().collect();
    let sites: BTreeMap<_, _> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            let (op, pos) = floats::field(line)?;
            (pos == offset).then_some((i, op))
        })
        .collect();
    // MOVZX + indexed memory operand + save/restore vs the old memory
    // operand. Local branch growth is charged separately from dispatch.
    let cost = 10 * sites.len() + floats::branch_cost(&lines, &sites)?;
    if sites.is_empty() || cost >= 3 * bytes.len() {
        return None;
    }
    let rest: String = node
        .code
        .split_inclusive('\n')
        .enumerate()
        .filter_map(|(i, line)| (!sites.contains_key(&i)).then_some(line))
        .collect();
    // Prove no other read touches even the byte we keep.
    rebase(&rest, node.rows.first()?.len(), offset, end)?;
    let mut out = node.clone();
    let mut code: Vec<_> = lines.into_iter().map(String::from).collect();
    for (i, op) in sites {
        code[i] = format!(
            "    push ecx\n    movzx ecx, byte [esi+{offset}]\n    {op} dword [percent_table+ecx*4]\n    pop ecx"
        );
    }
    out.code = code.join("\n") + "\n";
    for (row, byte) in out.rows.iter_mut().zip(bytes) {
        row[offset] = byte;
    }
    remove(&mut out, offset + 1, 3).then_some((out, node.rows.len() * 3 - cost))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §75.1 – Exakta byteoperander
    #[test]
    fn only_exact_hundredths_round_trip() {
        for n in -100i8..=100 {
            let bits = (f32::from(n) / 100.).to_bits();
            assert_eq!(encode(bits), Some(n as u8));
            assert_eq!(encode(bits.wrapping_add(1)), None);
            assert_eq!(encode(bits.wrapping_sub(1)), None);
        }
        for x in [-0., 1.01, -1.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(encode(x.to_bits()), None);
        }
    }

    // SPEC.md §75.1 – Exakta byteoperander, §75.2 – Gemensam avkodning och urval
    #[test]
    fn overlapping_reads_and_inexact_instances_are_left_alone() {
        let mut node = Node {
            id: 1,
            code: "    fld dword [esi]\n    fmul dword [esi+4]\n    syn_normalized 8\n    add esi, 9\n    jmp vm_next\n".into(),
            rows: (-12..12).map(|i| {
                let mut row = (i as f32 / 100.).to_le_bytes().to_vec();
                row.extend(0.37f32.to_le_bytes());
                row.push(7);
                row
            }).collect(),
            data: String::new(),
        };
        for extra in [
            "movzx ecx, byte [esi]",
            "fild dword [esi+1]",
            "syn_normalized 3",
            "mov eax, [esi+edx]",
        ] {
            let mut other = node.clone();
            other.code.insert_str(0, &format!("    {extra}\n"));
            assert!(trial(&other, 0).is_none());
        }
        node.rows[7][..4].copy_from_slice(&(-0f32).to_le_bytes());
        assert!(optimize(&mut node) > 0);
        assert_eq!(node.rows[7], [0, 0, 0, 128, 37, 7]);
        assert!(node.code.contains("    fld dword [esi]\n"));
        assert!(node.code.contains("    syn_normalized 5\n    add esi, 6\n"));
        assert_eq!(node.code.matches("percent_table").count(), 1);
    }

    // SPEC.md §75.1 – Exakta byteoperander, §75.3 – Verifiering
    #[test]
    fn aliased_global_and_voice_operands_share_one_table() {
        let mut source = String::from(
            "%define OP_END 1\n%define OP_NODE_0 2\n%define OP_A OP_NODE_0\n%define OP_B 0\n; patch-bytes: 102\nsections:\n    db patch_0 - patches_data + 51\npatches_data:\npatch_0:\n",
        );
        for op in ["OP_A", "OP_B"] {
            for _ in 0..10 {
                source.push_str(&format!("    db {op}\n    db 0, 0, 128, 191\n"));
            }
            source.push_str("    db OP_END\n");
        }
        source.push_str("patches_end:\nsection .bss\nnormalized:\nsection .text\n    mov ecx, syn_bss_end - normalized\n    rep stosb\nnode_table:\n    dd node_9\n    dd node_end\n    dd node_9\nnode_end:\n");
        let start = source.len();
        source.push_str("\nnode_9:\n    fld dword [esi]\n    add esi, 4\n    jmp vm_next\n");
        let end = source.len();
        source.push_str("; suffix\n");
        let mut song = SongAsm {
            source,
            voices: 1,
            stolen: false,
            dsp: start..end,
            facts: Default::default(),
        };
        let result = candidate(&song).unwrap();
        assert!(result.contains("; patch-bytes: 42\n"));
        assert!(result.contains("patch_0 - patches_data + 21\n"));
        assert_eq!(result.matches("    db 156\n").count(), 20);
        assert_eq!(result.matches("percent_table: resd 256").count(), 1);
        assert!(result.ends_with("; suffix\n"));
        // A later short dispatch jump can grow even in an untouched routine.
        // 60 operand bytes saved vs 10 for one read, 28 for setup and
        // 3 per potentially longer jump. Seven fit, eight do not.
        let mut crowded = SongAsm {
            source: song.source.clone(),
            dsp: song.dsp.clone(),
            voices: 1,
            stolen: false,
            facts: Default::default(),
        };
        for id in 10..=16 {
            let block = format!("\nnode_{id}:\n    fldz\n    jmp vm_next\n");
            crowded.source.insert_str(crowded.dsp.end, &block);
            crowded.dsp.end += block.len();
            assert_eq!(candidate(&crowded).is_some(), id < 16);
        }
        song.source = song.source.replace("+ 51", "+ 50");
        assert!(candidate(&song).is_none());
    }
}
