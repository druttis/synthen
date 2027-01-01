//! Assign command IDs once the stored streams are known. Keep addresses,
//! command names and handler bodies separate until final assembly emission.
use super::chain::{Addressing, Layout};
use crate::export::{
    asm::{AsmBlock, AsmNode, AsmProgram, Operand, Policy},
    templates::emit,
};
use crate::stack::nodes::Countdown;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(crate) struct Wire {
    pub flags: AsmBlock,
    pub data: AsmBlock,
    pub sizes: Vec<(usize, usize)>,
    pub width: usize,
    pub(super) order: Vec<usize>,
    pub(super) implicit: Option<usize>,
    pub decoder: Option<AsmBlock>,
    pub startup: crate::export::startup::Plan,
    pub stored_bytes: usize,
    pub opcode_bytes: usize,
    pub(super) input_words: usize,
}

fn data(out: &mut AsmBlock, width: usize, values: Vec<Operand>) {
    out.push(AsmNode::Data {
        directive: crate::export::directive(width).into(),
        values,
    });
}

pub(super) fn args(out: &mut AsmBlock, bytes: &[u8]) {
    for chunk in bytes.chunks(16) {
        data(
            out,
            1,
            chunk
                .iter()
                .map(|&x| Operand::Immediate(x.into()))
                .collect(),
        );
    }
}

impl Wire {
    pub fn new(vm: &Countdown, links: &[usize], split: bool) -> Option<Self> {
        Self::encode(vm, links, split, None)
    }

    pub(super) fn implicit(vm: &Countdown, links: &[usize], name: &str) -> Option<Self> {
        if !matches!(name, "VMOP_FSTO" | "VMOP_FLD") || vm.names.len() > 255 {
            return None;
        }
        let id = vm.names.iter().position(|s| s == name)?;
        // A shared STORE/ADD tail is indivisible. The extra range is
        // assigned before serializing any entry offsets or freezing code.
        if id == 0
            || !vm
                .handlers
                .iter()
                .any(|h| h.id == id && !h.shared && h.block.policy() == Policy::Frozen)
        {
            return None;
        }
        Self::encode(vm, links, false, Some(id))
    }

    fn encode(
        vm: &Countdown,
        links: &[usize],
        split: bool,
        implicit: Option<usize>,
    ) -> Option<Self> {
        let n = vm.names.len();
        if n == 0
            || vm.rows.len() != links.len()
            || vm.rows.iter().any(|row| {
                row.last().is_none_or(|(id, _)| *id != 0) || row.iter().any(|(id, _)| *id >= n)
            })
        {
            return None;
        }
        let mut pending = vm.names[1..]
            .iter()
            .map(|name| format!("{name}_node"))
            .collect::<std::collections::BTreeSet<_>>();
        if pending.len() != n - 1 {
            return None;
        }
        for handler in &vm.handlers {
            let name = vm.names.get(handler.id)?;
            if !matches!(handler.block.nodes().first(), Some(AsmNode::Label(label)) if label == &format!("{name}_node"))
            {
                return None;
            }
            for node in handler.block.nodes() {
                if let AsmNode::Label(label) = node
                    && !label.starts_with('.')
                    && label.ends_with("_node")
                    && !pending.remove(label)
                {
                    return None;
                }
            }
        }
        if !pending.is_empty() {
            return None;
        }
        if split && n > 255 {
            return None;
        }
        let mut frequencies = vec![0usize; n];
        let mut runs = BTreeMap::new();
        let mut segments = Vec::new();
        let mut code = Vec::new();
        for row in &vm.rows {
            if split {
                let mut patch = Vec::new();
                for segment in row.split_inclusive(|(id, _)| *id == 0) {
                    let ids = segment.iter().map(|&(id, _)| id).collect::<Vec<_>>();
                    let start = *runs.entry(ids).or_insert_with(|| {
                        let start = code.len();
                        for &(id, _) in segment {
                            frequencies[id] += 1;
                            code.push(id);
                        }
                        start
                    });
                    patch.push((
                        start,
                        segment
                            .iter()
                            .flat_map(|(_, a)| a.iter().copied())
                            .collect::<Vec<_>>(),
                    ));
                }
                segments.push(patch);
            } else {
                for &(id, _) in row {
                    frequencies[id] += 1;
                }
            }
        }
        let width = if split {
            match runs.values().max()? {
                0..=255 => 1,
                256..=65535 => 2,
                _ => return None,
            }
        } else {
            0
        };
        let mut order: Vec<_> = (0..n).collect();
        order[1..].sort_by_key(|&id| std::cmp::Reverse(frequencies[id]));
        if let Some(id) = implicit {
            if frequencies[id] == 0 {
                return None;
            }
            order.retain(|&other| other != id);
            order.push(id);
        }
        let mut flags = AsmBlock::new(Policy::Frozen);
        let mut ids = vec![0; n];
        let mut histogram = "opcode-histogram:".to_owned();
        for (wire, &id) in order.iter().enumerate() {
            ids[id] = wire;
            flags.push(AsmNode::Directive(format!(
                "%define {} {wire}",
                vm.names[id]
            )));
            histogram.push_str(&format!(" {wire}={}", frequencies[id]));
        }
        flags.push(AsmNode::Comment(format!("vm builtins: {}", vm.fixed)));
        flags.extend(vm.flags.nodes().iter().cloned());
        flags.push(AsmNode::Comment(histogram));

        let mut patch = AsmBlock::new(Policy::SizeOnly);
        if split {
            patch.label("opcodes_data");
            for &id in &code {
                data(
                    &mut patch,
                    1,
                    vec![Operand::Reference(vm.names[id].clone())],
                );
            }
        }
        patch.label("patches_data");
        let mut sizes = Vec::new();
        let mut bytes = code.len();
        for (i, row) in vm.rows.iter().enumerate() {
            patch.push(AsmNode::Comment(format!("stack links: {}", links[i])));
            patch.label(format!("patch_{i}"));
            let mut size = 0;
            let mut prefix = 0;
            if split {
                for (offset, operands) in &segments[i] {
                    prefix = size;
                    data(&mut patch, width, vec![Operand::Immediate(*offset as i64)]);
                    args(&mut patch, operands);
                    size += width + operands.len();
                }
            } else {
                for (pos, (id, operands)) in row.iter().enumerate() {
                    if implicit == Some(*id) {
                        let [slot] = operands.as_slice() else {
                            return None;
                        };
                        if ids[*id] + usize::from(*slot) > 255 {
                            return None;
                        }
                        data(
                            &mut patch,
                            1,
                            vec![Operand::Expression(format!("{}+{slot}", vm.names[*id]))],
                        );
                        size += 1;
                        continue;
                    }
                    let wide = ids[*id] >= 255;
                    if wide {
                        data(&mut patch, 1, vec![Operand::Immediate(255)]);
                    }
                    data(
                        &mut patch,
                        if wide { 4 } else { 1 },
                        vec![Operand::Reference(vm.names[*id].clone())],
                    );
                    args(&mut patch, operands);
                    size += (if wide { 5 } else { 1 }) + operands.len();
                    if *id == 0 && pos + 1 < row.len() {
                        prefix = size;
                    }
                }
            }
            bytes += size;
            sizes.push((size, prefix));
        }
        patch.label("patches_end");
        Some(Self {
            flags,
            stored_bytes: bytes,
            opcode_bytes: code.len(),
            data: patch,
            sizes,
            width,
            order,
            implicit,
            decoder: None,
            startup: Default::default(),
            input_words: 0,
        })
    }

    pub fn call(&self, out: &mut AsmBlock) {
        if self.width > 0 {
            let size = if self.width == 1 { "byte" } else { "word" };
            out.inst("movzx", ["eax".into(), format!("{size} [esi]").into()]);
            out.inst("add", ["esi".into(), Operand::Immediate(self.width as i64)]);
            out.inst("push", ["eax".into()]);
        }
        out.inst("call", ["vm_run".into()]);
        if self.width > 0 {
            out.inst("pop", ["eax".into()]);
        }
    }

    pub(super) fn dispatch(
        &self,
        vm: &Countdown,
        layout: Layout,
        calls: bool,
        addressing: Addressing,
    ) -> AsmProgram {
        let mut program = AsmProgram::default();
        let mut block = AsmBlock::new(Policy::Frozen);
        if !self.startup.joined() {
            block.extend(vm.constants.nodes().iter().cloned());
        }
        block.push(AsmNode::Blank);
        block.push(AsmNode::Section(".text".into()));
        block.label("vm_run");
        block.inst("mov", ["ebx".into(), "vm_tmp".into()]);
        block.label("vm_next");
        if self.width > 0 {
            emit(
                &mut block,
                "    mov ecx, [esp+4]\n    movzx eax, byte [opcodes_data + ecx]\n    inc dword [esp+4]\n",
            );
        } else {
            emit(&mut block, "    movzx eax, byte [esi]\n    inc esi\n");
            if self.order.len() > 255 {
                emit(
                    &mut block,
                    "    cmp al, 255\n    jne .dispatch\n    lodsd\n.dispatch:\n",
                );
            }
        }
        if calls {
            block.inst("call", ["vm_dispatch".into()]);
            block.inst("jmp", ["vm_next".into()]);
            block.label("vm_dispatch");
        }
        // Two independent readers guarantee USE_NORMALIZED. Keep this
        // script setup separate from both frozen dispatch fragments.
        let shared = matches!(addressing, Addressing::SharedDirect)
            && vm
                .handlers
                .iter()
                .filter(|h| h.block.accepts_shared_base())
                .take(2)
                .count()
                == 2;
        program.push(block);
        let mut setup = AsmBlock::new(Policy::Full);
        if shared {
            setup.setup_normalized("ecx");
        }
        program.push(setup);
        block = AsmBlock::new(Policy::Frozen);
        let mut inline = vec![None; self.order.len()];
        let mut external = Vec::new();
        for handler in &vm.handlers {
            if self.implicit == Some(handler.id) {
                continue;
            }
            let mut body = handler.block.clone();
            // Two or more reads imply USE_NORMALIZED in the countdown emitter.
            if matches!(
                addressing,
                Addressing::SharedDirect | Addressing::LocalDirect | Addressing::SharedLoads
            ) {
                if matches!(
                    addressing,
                    Addressing::SharedDirect | Addressing::LocalDirect
                ) {
                    body.canonical_slots();
                }
                if shared {
                    body.lower_normalized(true);
                } else {
                    body.select_normalized_base();
                }
            }
            if matches!(
                addressing,
                Addressing::SharedDirect | Addressing::LocalDirect | Addressing::PlainDirect
            ) {
                body.select_x87_memory_operands();
                body.canonical_literals();
            }
            body.compact_conditions();
            body.compact_integer();
            body.compact_boolean();
            if vm.mirror.is_some() {
                body.select_global_base(self.input_words);
            }
            if calls {
                body.inst("ret", []);
            } else {
                body.inst("jmp", ["vm_next".into()]);
            }
            let small = body.policy() == Policy::Frozen && vm.names[handler.id] != "VMOP_ACTIVE";
            if !handler.shared && (layout == Layout::Inline || (layout == Layout::Mixed && small)) {
                inline[handler.id] = Some(body);
            } else {
                external.push(body);
            }
        }
        for &id in &self.order[1..] {
            let name = &vm.names[id];
            block.inst("dec", ["eax".into()]);
            if self.implicit == Some(id) {
                // All lower nonzero IDs have already returned. END has
                // become negative and every remaining EAX is the exact slot.
                block.inst("js", ["VMOP_END_node".into()]);
                block.label(format!("{name}_node"));
                block.inst(
                    if name == "VMOP_FSTO" { "fstp" } else { "fld" },
                    ["dword [edi+eax*4]".into()],
                );
                if calls {
                    block.inst("ret", []);
                } else {
                    block.inst("jmp", ["vm_next".into()]);
                }
                block.label("VMOP_END_node");
                break;
            }
            if let Some(body) = inline[id].take() {
                let skip = format!("{name}_skip");
                block.inst("jnz", [Operand::Reference(skip.clone())]);
                program.push(block);
                program.push(body);
                block = AsmBlock::new(Policy::Frozen);
                block.label(skip);
            } else {
                block.inst("jz", [Operand::Reference(format!("{name}_node"))]);
            }
        }
        if calls {
            block.inst("pop", ["ecx".into()]);
        }
        block.inst("ret", []);
        program.push(block);
        program.extend(external);
        program
    }
}

// SPEC.md §83.2 – Gemensam ASM och en enda skrivare
// SPEC.md §83.3 – Skydd per ASM-block
// SPEC.md §82.1 – Namn och ordning
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cell::Cell,
        export::{Precision, compile_countdown},
        project::{MASTER, Project, Track},
        stack::Patch,
        vm::Graph,
    };

    // SPEC.md §96 – EBX-bas för globaler och konstanter
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn mirrored_literals_survive_rng_and_repeated_rendering() {
        let mut p = Project::new(8, 60, 1, 1).unwrap();
        let patch = p.add_patch("Instrument");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
        let pat = p.add_pattern(Default::default());
        *p.cell_mut(pat, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        p.append(pat).unwrap();
        let (_, _, variants) = compile_countdown(
            &p,
            |_, keep| {
                let mut g = Graph::default();
                g.add_named(
                    "nin n; gtin g,t; audioout l,r; l=(n+g+t+n)*0.001; r=(n+t+g+n)*random()*0.001;",
                    "Frame",
                )?;
                Patch::compile_song_graph(g, 8, &[], keep)
            },
            |_| false,
            Precision::Extended,
            None,
        )
        .unwrap();
        let source = variants[0].1.render();
        assert!(source.contains("vm_literal_source:"));
        assert!(source.contains("[ebx+frame_note-vm_tmp]"));
        let frames = crate::export::win32::render(&source);
        assert!(frames.iter().all(|f| f[0] > 0. && f[0] < 1.));
        assert!(frames.windows(2).any(|p| p[0][1] != p[1][1]));
    }

    #[test]
    fn production_layout_assigns_policies_before_rendering() {
        let mut p = Project::new(8, 60, 1, 1).unwrap();
        let patch = p.add_patch("Instrument");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
        let pat = p.add_pattern(Default::default());
        *p.cell_mut(pat, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        p.append(pat).unwrap();
        for precision in [Precision::Float32, Precision::Extended] {
            let (_, _, variants) = compile_countdown(
                &p,
                |_, keep| {
                    let mut g = Graph::default();
                    g.add_named("vin v; audioout l,r; l=v*0.75; r=l;", "Level")?;
                    Patch::compile_song_graph(g, 8, &[], keep)
                },
                |_| false,
                precision,
                None,
            )
            .unwrap();
            assert_eq!(variants.len(), 12);
            for (name, program) in variants {
                let mut code = false;
                let mut data = false;
                let mut dispatch = false;
                for block in program.blocks() {
                    for node in block.nodes() {
                        assert!(!matches!(node, AsmNode::Template(_)));
                        if let AsmNode::Label(label) = node {
                            if label.starts_with("CODE_") && label.ends_with("_node") {
                                assert_eq!(block.policy(), Policy::Full);
                                code = true;
                            } else if label == "vm_dispatch" || label.starts_with("VMOP_") {
                                assert_eq!(block.policy(), Policy::Frozen);
                                dispatch |= label == "vm_dispatch";
                            } else if label == "patches_data" || label == "opcodes_data" {
                                assert_eq!(block.policy(), Policy::SizeOnly);
                                data = true;
                            }
                        }
                    }
                }
                assert!(code && data);
                assert_eq!(dispatch, name.ends_with("-ret"));
                let text = program.render();
                assert!(!text.contains("node_table"));
                // SPEC.md §94 – Naturlig x87-precision i exporten
                assert_eq!(
                    text.contains("%define EXTENDED_PRECISION 1"),
                    precision == Precision::Extended
                );
                assert!(text.contains("%define VMOP_END 0"));
                assert_eq!(
                    text.contains("opcodes_data:"),
                    name.starts_with("dec-split-")
                );
            }
        }
    }
}
