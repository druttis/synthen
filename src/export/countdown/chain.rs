#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Layout {
    Inline,
    Dense,
    Mixed,
}

#[derive(Clone, Copy)]
pub(super) enum Addressing {
    SharedDirect,
    LocalDirect,
    SharedLoads,
    PlainDirect,
    PlainLoads,
}

#[cfg(test)]
mod tests {
    use super::{super::Wire, Addressing, Layout};
    use crate::{
        export::{
            asm::{AsmBlock, AsmNode, AsmProgram, Policy},
            templates::emit,
        },
        stack::nodes::{Countdown, Handler},
    };

    fn fixture(names: &[&str], rows: &[usize]) -> Countdown {
        let mut names: Vec<_> = names.iter().map(|s| s.to_string()).collect();
        names.insert(0, "VMOP_END".into());
        Countdown {
            rows: vec![rows.iter().map(|&id| (id, vec![])).collect()],
            names,
            handlers: Vec::new(),
            fixed: 0,
            flags: AsmBlock::new(Policy::Frozen),
            constants: AsmBlock::new(Policy::Frozen),
            saved: 0,
            mirror: None,
        }
    }

    fn handler(vm: &mut Countdown, id: usize, body: &str, shared: bool) {
        let policy = if vm.names[id].starts_with("CODE_") {
            Policy::Full
        } else {
            Policy::Frozen
        };
        let mut block = AsmBlock::new(policy);
        block.label(format!("{}_node", vm.names[id]));
        emit(&mut block, body);
        vm.handlers.push(Handler { id, shared, block });
    }

    // SPEC.md §106 – Implicit slotadress i patchströmmen
    #[test]
    fn implicit_slot_range_ends_at_255_and_counts_prefixes() {
        for (name, op) in [("VMOP_FSTO", "fstp"), ("VMOP_FLD", "fld")] {
            let mut vm = fixture(&[name, "VMOP_ONE"], &[1, 0, 2, 1, 0]);
            handler(
                &mut vm,
                1,
                &format!("    movzx eax, byte [esi]\n    inc esi\n    {op} dword [edi+eax*4]\n"),
                false,
            );
            handler(&mut vm, 2, "    fld1\n", false);
            vm.rows[0][0].1 = vec![0];
            vm.rows[0][3].1 = vec![253];
            assert_eq!(Wire::new(&vm, &[0], false).unwrap().sizes, [(7, 3)]);
            let wire = Wire::implicit(&vm, &[0], name).unwrap();
            assert_eq!(wire.sizes, [(5, 2)]);
            let mut header = AsmProgram::default();
            header.push(wire.flags.clone());
            header.push(wire.data.clone());
            let text = header.render();
            assert!(text.contains(&format!("%define {name} 2")));
            assert!(text.contains("%define VMOP_ONE 1"));
            assert!(text.contains(&format!("db {name}+0")));
            assert!(text.contains(&format!("db {name}+253")));
            let player = wire.dispatch(&vm, Layout::Inline, true, Addressing::SharedDirect);
            assert!(player.render().contains(&format!("    dec eax\n    js VMOP_END_node\n{name}_node:\n    {op} dword [edi+eax*4]\n    ret\nVMOP_END_node:\n    pop ecx\n    ret")));
            for operands in [vec![254], vec![], vec![0, 1]] {
                vm.rows[0][3].1 = operands;
                assert!(Wire::implicit(&vm, &[0], name).is_none());
                assert!(Wire::new(&vm, &[0], false).is_some());
            }
            vm.rows[0][3].1 = vec![1];
            vm.handlers[0].shared = true;
            assert!(Wire::implicit(&vm, &[0], name).is_none());
            vm.handlers[0].shared = false;
            for id in 3..=255 {
                vm.names.push(format!("CODE_{id}"));
                handler(&mut vm, id, "    fld1\n", false);
            }
            assert!(Wire::implicit(&vm, &[0], name).is_none());
            assert!(Wire::new(&vm, &[0], false).is_some());
        }
    }

    // SPEC.md §99 – Gemensam nodprolog och registerskydd
    #[test]
    fn shared_base_follows_the_complete_fetch_and_preserves_array_cursor() {
        let mut vm = fixture(&["CODE_A", "CODE_B", "CODE_C"], &[1, 2, 3, 0]);
        emit(
            &mut vm.flags,
            "%define USE_SCALE 1\n%define USE_NORMALIZED 1\n",
        );
        for (i, size) in [1, 3, 2].into_iter().enumerate() {
            vm.rows[0][i].1 = vec![0; size];
        }
        handler(&mut vm, 1, "    syn_normalized 0\n    add esi, 1\n", false);
        handler(&mut vm, 2, "    syn_normalized 2\n    add esi, 3\n", false);
        handler(
            &mut vm,
            3,
            "    movzx ecx, byte [esi+0]\n    fild dword [edi+ecx*4]\n    syn_normalized 1\n    add esi, 2\n",
            false,
        );
        for (split, wide, fetch) in [
            (true, false, "    inc dword [esp+4]\n"),
            (false, false, "    inc esi\n"),
            (false, true, "    lodsd\n.dispatch:\n"),
        ] {
            if wide {
                for id in 4..=256 {
                    vm.names.push(format!("CODE_WIDE_{id}"));
                    handler(&mut vm, id, "    fldz\n", false);
                    vm.rows[0].insert(id - 1, (id, vec![]));
                }
            }
            let wire = Wire::new(&vm, &[0], split).unwrap();
            for calls in [false, true] {
                for layout in [Layout::Inline, Layout::Dense, Layout::Mixed] {
                    let text = wire
                        .dispatch(&vm, layout, calls, Addressing::SharedDirect)
                        .render();
                    let (prolog, _) = text.split_once("    dec eax\n").unwrap();
                    assert_eq!(text.matches("    mov ecx, esi\n").count(), 1);
                    let (_, fetched) = prolog.split_once(fetch).unwrap();
                    assert!(fetched.contains("    mov ecx, esi\n    sub ecx, patches_data\n    lea ecx, [normalized+ecx*4]\n"));
                    assert!(text.contains("CODE_A_node:\n    fld dword [ecx+0]\n"));
                    assert!(text.contains("CODE_B_node:\n    fld dword [ecx+8]\n"));
                    assert!(text.contains("CODE_C_node:\n    push ebp\n    mov ebp, ecx\n"));
                    assert!(text.contains("    fld dword [ebp+4]\n    add esi, 2\n    pop ebp\n"));
                    assert_eq!(text.matches("    push ebp\n").count(), 1);
                    assert!(!text.contains("    syn_normalized "));
                }
            }
        }
    }

    // SPEC.md §99 – Gemensam nodprolog och registerskydd
    #[test]
    fn single_read_without_a_mirror_keeps_direct_normalization() {
        let mut vm = fixture(&["CODE_A", "CODE_B"], &[1, 2, 0]);
        emit(&mut vm.flags, "%define USE_SCALE 1\n");
        vm.rows[0][0].1.push(0);
        handler(&mut vm, 1, "    syn_normalized 0\n    add esi, 1\n", false);
        handler(&mut vm, 2, "    fldz\n", false);
        for split in [true, false] {
            let wire = Wire::new(&vm, &[0], split).unwrap();
            for calls in [false, true] {
                let text = wire
                    .dispatch(&vm, Layout::Inline, calls, Addressing::SharedDirect)
                    .render();
                assert!(text.contains("CODE_A_node:\n    syn_normalized 0\n"));
                assert!(!text.contains("    mov ecx, esi\n"));
                assert!(!text.contains("[normalized+"));
            }
        }
    }

    // SPEC.md §90.2 – Verifiering
    #[test]
    fn mirror_base_and_arithmetic_addressing_are_independent() {
        let mut vm = fixture(&["CODE_GAIN"], &[1, 0]);
        handler(
            &mut vm,
            1,
            "    syn_normalized 0\n    syn_normalized 1\n    fmulp st1, st0\n    add esi, 2\n",
            false,
        );
        let wire = Wire::new(&vm, &[0], false).unwrap();
        for (mode, shared, direct) in [
            (Addressing::SharedDirect, true, true),
            (Addressing::SharedLoads, true, false),
            (Addressing::PlainDirect, false, true),
            (Addressing::PlainLoads, false, false),
        ] {
            let text = wire.dispatch(&vm, Layout::Inline, true, mode).render();
            assert_eq!(text.contains("CODE_GAIN_node:\n    mov ecx, esi"), shared);
            assert_eq!(
                text.matches("    syn_normalized ").count(),
                if shared { 0 } else { 2 }
            );
            assert_eq!(text.contains("fmul dword [ecx+4]"), shared && direct);
        }
    }

    // SPEC.md §82.2 – Dispatch och val
    #[test]
    fn dec_order_and_local_labels_survive_all_layouts() {
        let mut vm = fixture(&["VMOP_MULP", "CODE_OSC", "VMOP_ACTIVE"], &[1, 2, 3, 0]);
        handler(&mut vm, 3, ".collect:\n    loop .collect\n", false);
        handler(&mut vm, 2, "    jz .collect\n.collect:\n    fldz\n", false);
        handler(&mut vm, 1, "    fmulp st1, st0\n", false);
        let wire = Wire::new(&vm, &[0], false).unwrap();
        for layout in [Layout::Inline, Layout::Dense, Layout::Mixed] {
            let asm = wire
                .dispatch(&vm, layout, false, Addressing::SharedDirect)
                .render();
            let (dispatch, external) = asm.split_once("    ret\n").unwrap();
            assert_eq!(dispatch.matches("    dec eax\n").count(), 3);
            assert!(dispatch.find("VMOP_MULP").unwrap() < dispatch.find("CODE_OSC").unwrap());
            assert!(dispatch.find("CODE_OSC").unwrap() < dispatch.find("VMOP_ACTIVE").unwrap());
            assert_eq!(
                external.contains("VMOP_MULP_node:"),
                layout == Layout::Dense
            );
            assert_eq!(
                external.contains("CODE_OSC_node:"),
                layout != Layout::Inline
            );
            assert_eq!(
                external.contains("VMOP_ACTIVE_node:"),
                layout != Layout::Inline
            );
            assert!(asm.contains("VMOP_ACTIVE_node:\n.collect:\n    loop .collect\n"));
            assert!(asm.contains("CODE_OSC_node:\n    jz .collect\n.collect:\n"));
            assert_eq!(asm.matches("    jmp vm_next\n").count(), 3);
        }
    }

    // SPEC.md §82.3 – Verifiering, §81.3 – Verifiering
    #[test]
    fn nonadjacent_ids_keep_overlapping_carry_entries_together() {
        let mut vm = fixture(&["VMOP_FADD", "VMOP_ONE", "VMOP_FSTO"], &[1, 2, 3, 0]);
        handler(
            &mut vm,
            3,
            "    clc\n    db 0xb0\nVMOP_FADD_node:\n    stc\n    jnc .save\n    fadd dword [edi]\n.save:\n    fstp dword [edi]\n",
            true,
        );
        handler(&mut vm, 2, "    fld1\n", false);
        let wire = Wire::new(&vm, &[0], false).unwrap();
        for layout in [Layout::Inline, Layout::Dense, Layout::Mixed] {
            let asm = wire
                .dispatch(&vm, layout, false, Addressing::SharedDirect)
                .render();
            assert!(asm.contains("    dec eax\n    jz VMOP_FADD_node\n"));
            assert!(asm.contains("    dec eax\n    jz VMOP_FSTO_node\n    ret\n"));
            assert!(asm.contains(
                "VMOP_FSTO_node:\n    clc\n    db 0xb0\nVMOP_FADD_node:\n    stc\n    jnc .save\n"
            ));
            assert_eq!(asm.matches(".save:").count(), 1);
        }
    }

    // SPEC.md §82.2 – Dispatch och val
    #[test]
    fn empty_program_returns_and_unmatched_handlers_are_rejected() {
        let mut vm = fixture(&[], &[0]);
        assert!(
            Wire::new(&vm, &[0], false)
                .unwrap()
                .dispatch(&vm, Layout::Dense, false, Addressing::SharedDirect)
                .render()
                .ends_with("    ret\n")
        );
        vm.names.push("VMOP_ZERO".into());
        assert!(Wire::new(&vm, &[0], false).is_none());
        handler(&mut vm, 1, "    fldz\n", false);
        assert!(Wire::new(&vm, &[0], false).is_some());
        handler(&mut vm, 1, "    fldz\n", false);
        assert!(Wire::new(&vm, &[0], false).is_none());
        vm.names.pop();
        assert!(Wire::new(&vm, &[0], false).is_none());
    }

    // SPEC.md §82.3 – Verifiering
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn full_eax_dispatch_distinguishes_256_from_end() {
        let mut vm = fixture(&[], &(1..=256).chain([0]).collect::<Vec<_>>());
        for id in 1..=256 {
            vm.names.push(format!("CODE_NODE_{id}"));
            handler(&mut vm, id, &format!("    add dword [edx], {id}\n"), false);
        }
        assert!(Wire::new(&vm, &[0], true).is_none());
        let wire = Wire::new(&vm, &[0], false).unwrap();
        assert_eq!(wire.sizes, [(265, 0)]);
        let mut header = AsmBlock::new(Policy::Frozen);
        emit(
            &mut header,
            "bits 32\n%define SONG_SAMPLES 1\nsection .data\nvm_tmp: dq 0\n",
        );
        header.extend(wire.flags.nodes().iter().cloned());
        let mut render = AsmBlock::new(Policy::Frozen);
        render.push(AsmNode::Section(".text".into()));
        emit(
            &mut render,
            "_synthen_render:\n    mov edx, [esp+4]\n    push esi\n    push ebx\n    mov esi, patches_data\n    mov dword [edx], 0\n    call vm_run\n    pop ebx\n    pop esi\n    mov dword [edx+4], 0\n    ret\n",
        );
        for layout in [Layout::Dense, Layout::Inline, Layout::Mixed] {
            for calls in [false, true] {
                let mut asm = AsmProgram::default();
                asm.extend([header.clone(), wire.data.clone(), render.clone()]);
                asm.extend(
                    wire.dispatch(&vm, layout, calls, Addressing::SharedDirect)
                        .blocks()
                        .iter()
                        .cloned(),
                );
                assert_eq!(
                    crate::export::win32::render(&asm.render())[0].map(f32::to_bits),
                    [256 * 257 / 2, 0]
                );
            }
        }
    }
}
