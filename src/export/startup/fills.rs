//! Initialize disjoint dword ranges after the renderer has cleared both banks.
use crate::export::asm::{AsmBlock, AsmNode, Operand};
use crate::stack::export::Layout;
use std::collections::BTreeMap;

struct Run {
    bank: &'static str,
    start: usize,
    len: usize,
    bits: u32,
}

impl Run {
    fn address(&self, index: usize) -> String {
        format!("{}+{}", self.bank, (self.start + index) * 4)
    }

    fn write(&self, out: &mut AsmBlock) {
        let address = self.address(0);
        let value = Operand::Immediate(i64::from(self.bits));
        if self.len == 1 {
            let dst = format!("dword [{address}]").into();
            match self.bits {
                1 => out.inst("inc", [dst]),
                u32::MAX => out.inst("dec", [dst]),
                _ => out.inst("mov", [dst, value]),
            }
        } else {
            out.inst("mov", ["edi".into(), address.into()]);
            out.inst("mov", ["eax".into(), value]);
            if self.len <= 4 {
                for _ in 0..self.len {
                    out.inst("stosd", []);
                }
            } else {
                count(out, self.len);
                out.inst("rep", ["stosd".into()]);
            }
        }
    }
}

fn count(out: &mut AsmBlock, len: usize) {
    if len <= 127 {
        out.inst("push", [format!("byte {len}").into()]);
        out.inst("pop", ["ecx".into()]);
    } else {
        out.inst("mov", ["ecx".into(), Operand::Immediate(len as i64)]);
    }
}

// Keep runs local to a single allocation and to its local or shared half.
fn collect(
    runs: &mut Vec<Run>,
    bank: &'static str,
    base: usize,
    words: usize,
    stride: usize,
    fills: impl Iterator<Item = (usize, usize, u32)>,
) -> Option<()> {
    let mut end = 0;
    for (offset, len, bits) in fills {
        let next = offset.checked_add(len)?;
        if len == 0 || offset < end || next > words || (offset < stride && next > stride) {
            return None;
        }
        if bits != 0 {
            if end != 0
                && end == offset
                && offset != stride
                && let Some(prev) = runs.last_mut()
                && prev.bits == bits
                && prev.start + prev.len == base + offset
                && prev.bank == bank
            {
                prev.len += len;
            } else {
                runs.push(Run {
                    bank,
                    start: base + offset,
                    len,
                    bits,
                });
            }
        }
        end = next;
    }
    Some(())
}

pub(in crate::export) fn emit(
    out: &mut AsmBlock,
    project: &BTreeMap<usize, u32>,
    project_words: usize,
    voices: &[(usize, &Layout)],
    words: usize,
    table: bool,
) -> Option<()> {
    if project_words.checked_add(words)? > u32::MAX as usize / 4 {
        return None;
    }
    let mut runs = Vec::new();
    collect(
        &mut runs,
        "project_data",
        0,
        project_words,
        project_words,
        project.iter().map(|(&offset, &bits)| (offset, 1, bits)),
    )?;
    // The exporter may place the largest voice last, independently of call order.
    let mut ordered = voices.to_vec();
    ordered.sort_unstable_by_key(|&(base, _)| base);
    let mut end = 0;
    for (base, layout) in ordered {
        if layout.stride > layout.words
            || base.checked_add(layout.words)? > words
            || (layout.words != 0 && base < end)
        {
            return None;
        }
        end = end.max(base + layout.words);
        collect(
            &mut runs,
            "voice_data",
            base,
            layout.words,
            layout.stride,
            layout.fills.iter().copied(),
        )?;
    }
    if !table {
        for run in runs {
            run.write(out);
        }
        return Some(());
    }
    // Only measure sparse tables. Never expand large initialized DSP arrays.
    let len = runs.iter().map(|r| r.len).sum::<usize>();
    if !(1..=256).contains(&len) {
        return None;
    }
    out.push(AsmNode::Section(".data".into()));
    out.label(".initial_pairs");
    for run in runs {
        for i in 0..run.len {
            out.push(AsmNode::Data {
                directive: "dd".into(),
                values: vec![
                    run.address(i).into(),
                    Operand::Immediate(i64::from(run.bits)),
                ],
            });
        }
    }
    out.push(AsmNode::Section(".text".into()));
    out.inst("mov", ["esi".into(), ".initial_pairs".into()]);
    count(out, len);
    out.label(".initial_write");
    out.inst("lodsd", []);
    out.inst("xchg", ["edi".into(), "eax".into()]);
    out.inst("movsd", []);
    out.inst("loop", [".initial_write".into()]);
    Some(())
}

// SPEC.md §126 – Kompakt initiering av Win32-spelaren
#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::asm::{AsmProgram, Policy};

    fn render(block: AsmBlock) -> String {
        let mut p = AsmProgram::default();
        p.push(block);
        p.render()
    }

    #[test]
    fn direct_writes_keep_bit_patterns_and_never_join_distinct_regions() {
        let project = BTreeMap::from([(0, 0), (1, 1), (2, u32::MAX), (3, (-0.0f32).to_bits())]);
        let a = Layout {
            words: 4,
            stride: 2,
            fills: vec![(0, 2, 0x80000000), (2, 1, 0x80000000), (3, 1, 0x80000000)],
            ..Default::default()
        };
        let b = Layout {
            words: 128,
            stride: 128,
            fills: vec![(0, 128, 0x80000000)],
            ..Default::default()
        };
        let mut block = AsmBlock::new(Policy::Frozen);
        emit(&mut block, &project, 4, &[(4, &b), (0, &a)], 132, false).unwrap();
        let s = render(block);
        assert!(!s.contains("project_data+0"));
        assert!(s.contains("inc dword [project_data+4]"));
        assert!(s.contains("dec dword [project_data+8]"));
        assert!(s.contains("mov dword [project_data+12], 2147483648"));
        for offset in [0, 8, 16] {
            assert!(s.contains(&format!(
                "mov edi, voice_data+{offset}\n    mov eax, 2147483648"
            )));
        }
        assert_eq!(s.matches("    stosd\n").count(), 4);
        assert!(s.contains("mov ecx, 128\n    rep stosd"));
    }

    #[test]
    fn sparse_pairs_cover_every_nonzero_dword_including_shared_arrays() {
        let project = BTreeMap::from([(0, 0), (2, u32::MAX)]);
        let voice = Layout {
            words: 3,
            stride: 1,
            fills: vec![(1, 2, 0x80000000)],
            ..Default::default()
        };
        let mut block = AsmBlock::new(Policy::Frozen);
        emit(&mut block, &project, 3, &[(2, &voice)], 5, true).unwrap();
        let s = render(block);
        assert!(s.contains("section .data\n.initial_pairs:"));
        assert!(s.contains("dd project_data+8, 4294967295"));
        for offset in [12, 16] {
            assert!(s.contains(&format!("dd voice_data+{offset}, 2147483648")));
        }
        assert_eq!(s.matches("    dd ").count(), 3);
        assert!(s.contains("section .text\n    mov esi, .initial_pairs\n    push byte 3"));
        assert!(s.contains("lodsd\n    xchg edi, eax\n    movsd\n    loop .initial_write"));
    }

    #[test]
    fn reject_unsafe_ranges_before_writing_either_bank() {
        let project = BTreeMap::from([(1, 1)]);
        for table in [false, true] {
            let mut out = AsmBlock::new(Policy::Frozen);
            assert!(emit(&mut out, &project, 1, &[], 0, table).is_none());
            assert!(emit(&mut out, &project, 2, &[], usize::MAX, table).is_none());
            assert!(emit(&mut out, &project, 2, &[], u32::MAX as usize / 4, table).is_none());
            let mut layout = Layout {
                words: 4,
                stride: 2,
                ..Default::default()
            };
            assert!(emit(&mut out, &project, 2, &[(usize::MAX, &layout)], 4, table).is_none());
            assert!(
                emit(
                    &mut out,
                    &project,
                    2,
                    &[(0, &layout), (3, &layout)],
                    7,
                    table
                )
                .is_none()
            );
            for fills in [
                vec![(0, 0, 1)],
                vec![(0, 2, 1), (1, 1, 1)],
                vec![(1, 2, 1)],
                vec![(3, 2, 1)],
                vec![(1, usize::MAX, 1)],
            ] {
                layout.fills = fills;
                assert!(emit(&mut out, &project, 2, &[(0, &layout)], 4, table).is_none());
            }
            assert!(out.nodes().is_empty());
        }
    }

    #[test]
    fn no_empty_loop_or_expansion_of_large_arrays() {
        let mut out = AsmBlock::new(Policy::Frozen);
        let empty = BTreeMap::new();
        let n = 1 << 20;
        let layout = Layout {
            words: n,
            stride: 0,
            fills: vec![(0, n, 7)],
            ..Default::default()
        };
        assert!(emit(&mut out, &empty, 0, &[], 0, true).is_none());
        assert!(emit(&mut out, &empty, 0, &[(0, &layout)], n, true).is_none());
        assert!(out.nodes().is_empty());
        emit(&mut out, &empty, 0, &[(0, &layout)], n, false).unwrap();
        assert!(render(out).contains("mov ecx, 1048576\n    rep stosd"));
    }
}
