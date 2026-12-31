use super::{AsmBlock, AsmNode, Policy};

fn frame_pair() -> [AsmNode; 7] {
    [
        AsmNode::inst("fild", ["dword [frame_trigger]".into()]),
        AsmNode::inst("fild", ["dword [frame_gate]".into()]),
        AsmNode::inst("call", ["vm_truth".into()]),
        AsmNode::inst("setnz", ["cl".into()]),
        AsmNode::inst("call", ["vm_truth".into()]),
        AsmNode::inst("setnz", ["al".into()]),
        AsmNode::inst("and", ["al".into(), "cl".into()]),
    ]
}
fn to_cl() -> [AsmNode; 6] {
    [
        AsmNode::inst("movzx", ["eax".into(), "al".into()]),
        AsmNode::inst("mov", ["[ebx]".into(), "eax".into()]),
        AsmNode::inst("fild", ["dword [ebx]".into()]),
        AsmNode::inst("call", ["vm_truth".into()]),
        AsmNode::inst("setnz", ["cl".into()]),
        AsmNode::inst("call", ["vm_truth".into()]),
    ]
}

impl AsmBlock {
    pub(crate) fn compact_boolean(&mut self) {
        if self.policy != Policy::Full || self.nodes.len() < 13 {
            return;
        }
        let pair = frame_pair();
        let tail = to_cl();
        // Both frame fields are bits. The final vm_truth consumes the
        // remaining x87 operand and replaces AX and the condition flags.
        let mut i = 0;
        while i + 13 <= self.nodes.len() {
            if self.nodes[i..].starts_with(&pair) && self.nodes[i + 7..].starts_with(&tail) {
                self.nodes.splice(
                    i..i + 12,
                    [
                        AsmNode::inst("mov", ["cl".into(), "[frame_trigger]".into()]),
                        AsmNode::inst("and", ["cl".into(), "[frame_gate]".into()]),
                        AsmNode::inst("xor", ["eax".into(), "eax".into()]),
                    ],
                );
            }
            i += 1;
        }
    }
}

// SPEC.md §97 – Heltalsoperationer och booleska uttryck
#[test]
fn nested_frame_bits_keep_outer_truth() {
    for policy in [Policy::Full, Policy::Frozen, Policy::SizeOnly] {
        let mut b = AsmBlock::new(policy);
        b.extend(frame_pair());
        b.extend(to_cl());
        let original = b.clone();
        b.compact_boolean();
        if policy == Policy::Full {
            assert_eq!(b.nodes.len(), 4);
            assert_eq!(
                b.nodes[0],
                AsmNode::inst("mov", ["cl".into(), "[frame_trigger]".into()])
            );
            assert_eq!(
                b.nodes[1],
                AsmNode::inst("and", ["cl".into(), "[frame_gate]".into()])
            );
            let mut split = AsmBlock::new(policy);
            split.extend(frame_pair());
            split.label(".join");
            split.extend(to_cl());
            let untouched = split.clone();
            split.compact_boolean();
            assert_eq!(split, untouched);
            assert_eq!(b.nodes.last(), original.nodes.last());
        } else {
            assert_eq!(b, original)
        }
    }
}
