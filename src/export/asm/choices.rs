//! Lower closed static branch chains before patch stream interning.
use super::{AsmBlock, AsmNode, Operand, Policy};
use std::collections::BTreeMap;

fn test(n: &AsmNode) -> Option<(usize, u8)> {
    let AsmNode::Instruction { mnemonic, operands } = n else {
        return None;
    };
    let [Operand::Memory(mem), Operand::Immediate(bit)] = operands.as_slice() else {
        return None;
    };
    let bit = u8::try_from(*bit).ok()?;
    if mnemonic != "test" || !bit.is_power_of_two() {
        return None;
    }
    Some((
        mem.strip_prefix("byte [esi+")?
            .strip_suffix(']')?
            .parse()
            .ok()?,
        bit,
    ))
}

fn branch<'a>(n: &'a AsmNode, op: &str) -> Option<&'a str> {
    if let AsmNode::Instruction { mnemonic, operands } = n
        && mnemonic == op
        && let [Operand::Reference(target)] = operands.as_slice()
        && target.starts_with(".at")
    {
        Some(target)
    } else {
        None
    }
}

struct Chain {
    start: usize,
    end: usize,
    offset: usize,
    tags: Vec<u8>,
    arms: Vec<Vec<AsmNode>>,
}

impl Chain {
    fn parse(nodes: &[AsmNode], start: usize, rows: &[Vec<u8>]) -> Option<Self> {
        let (offset, _) = test(&nodes[start])?;
        let mut arms = Vec::new();
        let mut masks = Vec::new();
        let mut pc = start;
        let mut entries = BTreeMap::new();
        let mut regions = Vec::new();
        let mut join = None;
        let mut end = 0;
        // Every conditional except the implicit last arm jumps over a
        // terminating JMP. The same label must end all of these paths.
        while let Some((col, mask)) = test(nodes.get(pc)?) {
            if col != offset {
                break;
            }
            if masks.contains(&mask) {
                return None;
            }
            let label = branch(nodes.get(pc + 1)?, "jz")?;
            let next = pc
                + 2
                + nodes
                    .get(pc + 2..)?
                    .iter()
                    .position(|n| matches!(n,AsmNode::Label(l) if l==label))?;
            if next <= pc + 2 {
                return None;
            }
            let exit = branch(&nodes[next - 1], "jmp")?;
            if let Some(old) = join {
                if old != exit || next >= end {
                    return None;
                }
            } else {
                join = Some(exit);
                end = next
                    + 1
                    + nodes
                        .get(next + 1..)?
                        .iter()
                        .position(|n| matches!(n,AsmNode::Label(l) if l==exit))?;
            }
            entries.insert(next, pc + 1);
            regions.push(pc + 2..next - 1);
            arms.push(nodes[pc + 2..next - 1].to_vec());
            masks.push(mask);
            pc = next + 1;
        }
        if arms.len() < 2 || pc >= end {
            return None;
        }
        regions.push(pc..end);
        arms.push(nodes[pc..end].to_vec());
        // The bit field must be private. No entry may bypass the selector
        // or enter another arm. Labels within an arm move with that arm.
        // The script ABI makes EAX scratch at exit. Decline if a path
        // could observe its incoming value, including through a back edge.
        let mut owners = BTreeMap::new();
        let byte = format!("byte [esi+{offset}]");
        for (i, n) in nodes.iter().enumerate() {
            if let AsmNode::Label(l) = n {
                owners.insert(l.as_str(), i);
            }
            if matches!(
                n,
                AsmNode::Data { .. }
                    | AsmNode::Directive(_)
                    | AsmNode::Template(_)
                    | AsmNode::Bytes(_)
            ) {
                return None;
            }
            if let AsmNode::Instruction { mnemonic, operands } = n {
                if operands
                    .iter()
                    .any(|op| matches!(op,Operand::Memory(m) if m==&byte))
                    && (!(start..end).contains(&i) || test(n).is_none())
                {
                    return None;
                }
                if i >= start
                    && (matches!(
                        mnemonic.as_str(),
                        "lodsd" | "lodsb" | "sahf" | "mul" | "imul" | "div" | "idiv"
                    ) || operands.iter().any(|op| match op {
                        Operand::Register(r) => matches!(r.as_str(), "eax" | "ax" | "al" | "ah"),
                        Operand::Memory(m) => m.contains("eax"),
                        Operand::Expression(_) => true,
                        _ => false,
                    }))
                {
                    return None;
                }
            }
        }
        if nodes[start..end]
            .iter()
            .filter(|n| test(n).is_some_and(|(col, _)| col == offset))
            .count()
            != masks.len()
        {
            return None;
        }
        for (i, n) in nodes.iter().enumerate() {
            let AsmNode::Instruction { mnemonic, operands } = n else {
                continue;
            };
            if !mnemonic.starts_with('j') && mnemonic != "loop" && mnemonic != "call" {
                continue;
            }
            let [Operand::Reference(label)] = operands.as_slice() else {
                return None;
            };
            let Some(&dest) = owners.get(label.as_str()) else {
                continue;
            };
            if i >= start && dest < start {
                return None;
            }
            if !(start..end).contains(&dest) {
                continue;
            }
            if let Some(&source) = entries.get(&dest) {
                if source != i {
                    return None;
                }
            } else if !regions.iter().any(|r| r.contains(&dest) && r.contains(&i)) {
                return None;
            }
        }
        let mut counts = vec![0usize; arms.len()];
        let mut tags = Vec::with_capacity(rows.len());
        for row in rows {
            let byte = *row.get(offset)?;
            let id = if byte == 0 {
                masks.len()
            } else {
                masks.iter().position(|m| *m == byte)?
            };
            counts[id] += 1;
            tags.push(id);
        }
        if counts.contains(&0) {
            return None;
        }
        let mut order: Vec<_> = (0..arms.len()).collect();
        order.sort_by_key(|&id| std::cmp::Reverse(counts[id]));
        let mut ids = vec![0; arms.len()];
        let arms = order
            .into_iter()
            .enumerate()
            .map(|(i, id)| {
                ids[id] = (i + 1) as u8;
                std::mem::take(&mut arms[id])
            })
            .collect();
        Some(Self {
            start,
            end,
            offset,
            tags: tags.into_iter().map(|n| ids[n]).collect(),
            arms,
        })
    }
}

// ST0 is about to be written. Replace one reload on every possible path.
// A leading constant may precede the reload, but never a branch or store.
fn reuse(store: &mut AsmNode, arms: &mut [Vec<AsmNode>]) {
    let AsmNode::Instruction { mnemonic, operands } = store else {
        return;
    };
    if mnemonic != "fstp"
        || !matches!(operands.as_slice(),[Operand::Memory(m)] if m.starts_with("dword [edi+") || m.starts_with("dword [edx"))
    {
        return;
    }
    let load = AsmNode::inst("fld", operands.clone());
    let mut edits = Vec::new();
    for arm in arms.iter() {
        let mut pos = 0;
        if matches!(arm.first(),Some(AsmNode::Instruction{mnemonic,..}) if matches!(mnemonic.as_str(),"fld1"|"fldpi"|"fldz"))
        {
            pos = 1;
            if arm.get(pos) == Some(&AsmNode::inst("fadd", ["st0".into(), "st0".into()])) {
                pos += 1;
            }
        }
        if arm.get(pos) != Some(&load) {
            return;
        }
        let swap = pos > 0
            && !matches!(arm.get(pos+1),Some(AsmNode::Instruction{mnemonic,operands}) if matches!(mnemonic.as_str(),"fmulp"|"faddp") && operands==&[Operand::from("st1"),Operand::from("st0")]);
        edits.push((pos, swap));
    }
    *mnemonic = "fst".into();
    for (arm, (pos, swap)) in arms.iter_mut().zip(edits) {
        if swap {
            arm[pos] = AsmNode::inst("fxch", ["st1".into()]);
        } else {
            arm.remove(pos);
        }
    }
}

impl AsmBlock {
    pub(crate) fn encode_choices(&mut self, rows: &mut [Vec<u8>]) {
        if self.policy != Policy::Full || rows.len() < 3 {
            return;
        }
        let mut i = 0;
        while i < self.nodes.len() {
            let Some(mut chain) = Chain::parse(&self.nodes, i, rows) else {
                i += 1;
                continue;
            };
            for (row, tag) in rows.iter_mut().zip(chain.tags) {
                row[chain.offset] = tag;
            }
            if i > 0 {
                reuse(&mut self.nodes[i - 1], &mut chain.arms);
            }
            let mut out = vec![AsmNode::inst(
                "movzx",
                ["eax".into(), format!("byte [esi+{}]", chain.offset).into()],
            )];
            let last = chain.arms.len() - 1;
            let AsmNode::Label(exit) = &self.nodes[chain.end] else {
                unreachable!()
            };
            for (id, arm) in chain.arms.into_iter().enumerate() {
                let next = format!(".choice_{}_{}", chain.offset, id);
                if id != last {
                    out.push(AsmNode::inst("dec", ["eax".into()]));
                    out.push(AsmNode::inst("jnz", [next.clone().into()]));
                }
                out.extend(arm);
                if id != last {
                    out.push(AsmNode::inst("jmp", [exit.as_str().into()]));
                    out.push(AsmNode::Label(next));
                }
            }
            i += out.len();
            self.nodes.splice(chain.start..chain.end, out);
        }
    }
}

// SPEC.md §102 – Frekvensordnade val i skriptnoder
#[test]
fn shared_bits_secondary_entries_and_live_registers_keep_the_old_stream() {
    use crate::export::templates::emit;
    let chain = "    test byte [esi+0], 1\n    jz .at1\n    fld1\n    jmp .at3\n.at1:\n    test byte [esi+0], 2\n    jz .at2\n    fldz\n    jmp .at3\n.at2:\n    fldpi\n.at3:\n";
    for code in [
        format!("    jz .at1\n{chain}"),
        format!("{chain}    test byte [esi+0], 4\n"),
        format!("{chain}    mov [edi], eax\n"),
        format!("{chain}    mov al, [edi+eax*4]\n"),
        format!("{chain}    test ah, 7\n"),
    ] {
        let mut b = AsmBlock::new(Policy::Full);
        emit(&mut b, &code);
        let before = b.clone();
        let mut bytes = vec![vec![2], vec![1], vec![0]];
        b.encode_choices(&mut bytes);
        assert_eq!(b, before);
        assert_eq!(bytes, [vec![2], vec![1], vec![0]]);
    }
    for policy in [Policy::Frozen, Policy::SizeOnly, Policy::Full] {
        let mut b = AsmBlock::new(policy);
        emit(&mut b, chain);
        let mut bytes = vec![
            vec![1],
            vec![2],
            vec![if policy == Policy::Full { 3 } else { 0 }],
        ];
        let before = (b.clone(), bytes.clone());
        b.encode_choices(&mut bytes);
        assert_eq!((b, bytes), before);
    }
}
