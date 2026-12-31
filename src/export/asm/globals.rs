use super::{AsmBlock, AsmNode, Operand, Policy};

fn global(m: &str, lanes: usize) -> Option<String> {
    let (size, address) = m.split_once('[')?;
    let address = address.strip_suffix(']')?;
    let (symbol, offset) = match address.split_once('+') {
        Some((base, n)) => (base, n.parse::<usize>().ok()?),
        None => (address, 0),
    };
    match symbol {
        "frame_input" | "frame_output" if offset <= 4 => {}
        "frame_active" | "frame_gate" | "frame_trigger" | "frame_note" | "frame_velocity"
            if offset == 0 => {}
        // At most four scratch and RNG words and nine frame words.
        "project_data" if lanes < 19 && offset < (19 - lanes) * 4 => {}
        _ => return None,
    }
    Some(format!("{size}[ebx+{address}-vm_tmp]"))
}

impl AsmBlock {
    pub(crate) fn global_uses(&self) -> usize {
        self.nodes
            .iter()
            .filter(|node| {
                let AsmNode::Instruction { operands, .. } = node else {
                    return false;
                };
                operands.iter().any(|op| {
                    matches!(op, Operand::Memory(m)
                if m.contains("[frame_") && global(m, 0).is_some())
                })
            })
            .count()
    }
    pub(crate) fn select_global_base(&mut self, lanes: usize) {
        if self.policy != Policy::Full {
            return;
        }
        for node in &mut self.nodes {
            if let AsmNode::Instruction { operands, .. } = node {
                for op in operands {
                    if let Operand::Memory(m) = op
                        && let Some(short) = global(m, lanes)
                    {
                        *m = short;
                    }
                }
            }
        }
    }
}

// SPEC.md §96 – EBX-bas för globaler och konstanter
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_globals_respect_layout_and_frozen_code() {
        assert_eq!(
            global("byte [frame_gate]", 2).unwrap(),
            "byte [ebx+frame_gate-vm_tmp]"
        );
        assert!(global("dword [project_data+64]", 2).is_some());
        assert_eq!(global("dword [project_data+68]", 2), None);
        assert_eq!(global("dword [project_data+ecx*4]", 2), None);
        let mut b = AsmBlock::new(Policy::Frozen);
        b.inst("mov", ["eax".into(), "[frame_note]".into()]);
        let original = b.clone();
        b.select_global_base(2);
        assert_eq!(b, original);
    }
}
