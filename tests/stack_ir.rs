//! SPEC.md §58.1 – Anrop och kontrakt, §58.2 – Stackplanering och routing,
//! §58.3 – Säker sänkning, §58.4 – Export och verifiering
//! §35.5 – Stackbudget och minne, §52.3 – Kod och bindningar,
//! §54.2 – Relativ hopptabell
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    cell::Cell,
    export::{self, OpcodeOrder, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

fn song(tracks: usize) -> Project {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..tracks {
        let patch = p.add_patch("Instrument");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..tracks {
        let velocity = if i == 1 { 64 } else { 128 };
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, velocity).unwrap();
    }
    p.append(pattern).unwrap();
    p
}

fn difference(id: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    // Both producers precede the consumer in execution order. Exchange
    // their input bindings without changing the order of the producers.
    let a = if id == 3 {
        g.add_named(
            "gtin g,t; out z; if t { z=0.5; } else { z=0.125; }",
            "Conditional",
        )?
    } else {
        g.add_named("gtin g,t; out z; z=g*0.75;", "Level")?
    };
    let b = if id == 2 {
        a
    } else {
        g.add_named("vin v; out z; z=v*0.25;", "Velocity")?
    };
    let sink = g.add_named("in x; in y; audioout l,r; l=x-y;", "Difference")?;
    let (x, y) = if id == 1 { (b, a) } else { (a, b) };
    g.connect(x, "z", sink, "x")?;
    g.connect(y, "z", sink, "y")?;
    Patch::compile_song_graph(g, 8, &[], keep)
}

fn links(asm: &str) -> Vec<usize> {
    asm.split("; stack links: ")
        .skip(1)
        .filter(|chunk| chunk.contains("db OP_DIFFERENCE\n"))
        .map(|chunk| chunk.lines().next().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn two_sources_need_no_signal_addresses_in_any_opcode_order() {
    let songs = export::compile_stack_ir(&song(1), difference, |_| false, true).unwrap();
    assert_eq!(songs.len(), OpcodeOrder::ALL.len());
    for (player, order) in songs.into_iter().zip(OpcodeOrder::ALL) {
        let asm = &player.source;
        assert!(asm.contains("; stack-ir: active"));
        assert!(asm.contains("%define VOICE_WORDS 0\n"));
        assert_eq!(links(asm), [2]);
        assert!(
            player
                .interpreter_variants(order)
                .iter()
                .any(|(name, variant)| {
                    *name == "relative" && variant.source.contains("dw node_end - node_table")
                })
        );
    }
}

#[test]
fn shared_subtraction_keeps_stack_inputs_despite_mixed_producers() {
    let songs = export::compile_stack_ir(&song(4), difference, |_| false, false).unwrap();
    assert_eq!(songs.len(), 1);
    let asm = &songs[0].source;
    assert!(asm.contains("; stack-ir: active"));
    assert_eq!(asm.matches("%define OP_DIFFERENCE OP_NODE_").count(), 1);
    assert_eq!(asm.matches("db OP_DIFFERENCE\n").count(), 4);
    assert!(!asm.contains("\ntail_"));
    let counts = links(asm);
    assert_eq!(counts.len(), 4);
    assert_eq!(&counts[..2], &[2, 2]);
    assert_eq!(counts[2], 1);
}

#[cfg(windows)]
fn protected() -> SongAsm {
    let mut p = song(1);
    p.set_voice_management(true);
    export::compile_stack_ir(
        &p,
        |_, keep| {
            let mut g = Graph::default();
            let clock = g.add("float n; out tick; n+=0.125; tick=n;")?;
            g.set_global(clock, true)?;
            let first = g.add("in old; out z; z=old+0.125;")?;
            let second = g.add("in now; out z; z=now*0.5;")?;
            g.connect(first, "z", second, "now")?;
            g.connect(second, "z", first, "old")?;
            let sink =
                g.add("in x; in y; gtin g,t; aout active; audioout l,r; active=g; l=x; r=y;")?;
            g.connect(first, "z", sink, "x")?;
            g.connect(clock, "tick", sink, "y")?;
            Patch::compile_song_graph(g, 8, &[], keep)
        },
        |_| true,
        false,
    )
    .unwrap()
    .remove(0)
}

fn crowded() -> SongAsm {
    export::compile_stack_ir(
        &song(1),
        |_, keep| {
            let mut g = Graph::default();
            // Nine distinct live results before the first consumer.
            let mut sources = Vec::new();
            for i in 1..=9 {
                sources.push(g.add(&format!("vin v; out z; z=v*{i}.0/64.0;"))?);
            }
            for src in sources {
                let sink = g.add("in x; audioout l,r; r=x;")?;
                g.connect(src, "z", sink, "x")?;
            }
            Patch::compile_song_graph(g, 8, &[], keep)
        },
        |_| false,
        false,
    )
    .unwrap()
    .remove(0)
}

#[test]
fn nine_simultaneous_signals_need_memory_or_a_safe_fallback() {
    let asm = crowded().source;
    assert!(asm.contains("; stack-ir: active") || asm.contains("; stack-ir: fallback"));
    assert!(!asm.contains("%define VOICE_WORDS 0\n"));
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn routed_subtraction_and_persistent_words_match_stereo_bit_for_bit() {
    let check = |asm: &str, expected: [[f32; 2]; 8]| {
        let frames = win32::render(asm);
        assert_eq!(frames.len(), expected.len());
        for (frame, want) in frames.iter().zip(expected) {
            assert_eq!(frame.map(f32::to_bits), want.map(f32::to_bits));
        }
    };
    // (0.75 - 0.25) + (0.125 - 0.75) + (0.75 - 0.75) + (triggered - 0.25).
    let mut expected = [[-0.25, 0.]; 8];
    expected[0][0] = 0.125;
    let songs = export::compile_stack_ir(&song(4), difference, |_| false, true).unwrap();
    for (player, order) in songs.into_iter().zip(OpcodeOrder::ALL) {
        check(&player.source, expected);
        let (_, relative) = player
            .interpreter_variants(order)
            .into_iter()
            .find(|(name, _)| *name == "relative")
            .unwrap();
        check(&relative.source, expected);
    }
    let mut previous = 0.;
    check(
        &protected().source,
        std::array::from_fn(|i| {
            previous = previous * 0.5 + 0.125;
            [previous, (i + 1) as f32 * 0.125]
        }),
    );
    check(&crowded().source, [[0., 45. / 64.]; 8]);
}

// SPEC.md §58.2 – Stackplanering och routing, §58.3 – Säker sänkning
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn early_result_cannot_hide_a_pending_input_or_sum() {
    for (expression, sum, expected_right) in [
        ("x", false, 0.5f32),
        ("1-x", false, 0.5),
        ("x", true, 0.625),
        ("1-x", true, 0.375),
    ] {
        let player = export::compile_stack_ir(
            &song(1),
            |_, keep| {
                let mut g = Graph::default();
                let first = g.add("vin v; out y; y=v*0.5;")?;
                let pair = g.add(&format!(
                    "gtin g,t; in x; out a; out b; a=g*0.25; b={expression};"
                ))?;
                g.connect(first, "y", pair, "x")?;
                if sum {
                    let second = g.add("gtin g,t; out y; y=g*0.125;")?;
                    g.connect(second, "y", pair, "x")?;
                }
                let sink = g.add("in x; in y; audioout l,r; l=x; r=y;")?;
                g.connect(pair, "a", sink, "x")?;
                g.connect(pair, "b", sink, "y")?;
                Patch::compile_song_graph(g, 8, &[], keep)
            },
            |_| false,
            false,
        )
        .unwrap()
        .remove(0);
        let frames = win32::render(&player.source);
        assert_eq!(frames.len(), 8);
        for frame in frames {
            assert_eq!(
                frame.map(f32::to_bits),
                [0.25, expected_right].map(f32::to_bits),
                "b={expression}, sum={sum}"
            );
        }
    }
}

// SPEC.md §81.1 – Patchprogram, §81.2 – Stack och minne
fn mixed_vm(_: usize, keep: bool) -> Result<Patch, String> {
    layered_vm(2, false, keep)
}

fn layered_vm(layers: usize, active: bool, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    let clock = g.add_named("float n; out tick; n+=0.125; tick=n;", "Clock")?;
    g.set_global(clock, true)?;
    let sink = if active {
        let id = g.add_named(
            "in x; in y; gtin g,t; aout active; audioout l,r; active=g; l=x; r=y;",
            "Stereo",
        )?;
        g.select_active(id, true)?;
        id
    } else {
        g.add_named("in x; in y; audioout l,r; l=x; r=y;", "Stereo")?
    };
    for _ in 0..layers {
        let a = g.add_named("gtin g,t; out z; z=g*0.75;", "Carrier")?;
        let b = g.add_named("vin v; out z; z=v*0.2;", "Level")?;
        let product = g.add_named("in x; in y; out z; z=x*y;", "Custom product")?;
        g.connect(a, "z", product, "x")?;
        g.connect(b, "z", product, "y")?;
        g.connect(product, "z", sink, "x")?;
    }
    g.connect(clock, "tick", sink, "y")?;
    Patch::compile_song_graph(g, 8, &[], keep)
}

// SPEC.md §81.3 – Verifiering
#[test]
fn dynamic_sources_dispatch_the_same_vm_product_in_all_orders() {
    let players = export::compile_vm(&song(1), mixed_vm, |_| true, true, None).unwrap();
    assert_eq!(players.len(), 3);
    for (player, order) in players.iter().zip(OpcodeOrder::ALL) {
        let asm = &player.source;
        assert!(asm.contains("db OP_CARRIER"));
        assert_eq!(
            asm.matches("db OP_MULP\n").count(),
            2,
            "{}",
            asm.split("patches_end:").next().unwrap()
        );
        assert_eq!(asm.matches("%define OP_MULP ").count(), 1);
        assert!(!asm.contains("OP_CUSTOM_PRODUCT"));
        assert!(!asm.contains("OP_SUBP"));
        assert!(
            player
                .interpreter_variants(order)
                .iter()
                .any(|(name, s)| *name == "split-relative" && s.source.contains("opcodes_data:"))
        );
    }
}

// SPEC.md §82.1 – Namn och ordning, §82.2 – Dispatch och val
fn countdown(variants: export::CountdownVariants) -> export::CountdownVariants {
    let mut names: Vec<_> = variants.iter().map(|(name, _)| *name).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "dec-dense",
            "dec-dense-ret",
            "dec-inline",
            "dec-inline-ret",
            "dec-mixed",
            "dec-mixed-ret",
            "dec-split-dense",
            "dec-split-dense-ret",
            "dec-split-inline",
            "dec-split-inline-ret",
            "dec-split-mixed",
            "dec-split-mixed-ret"
        ]
    );
    for (name, variant) in &variants {
        let asm = &variant.source;
        if name.ends_with("-ret") {
            let (fetch, dispatch) = asm.split_once("\nvm_dispatch:\n").unwrap();
            assert!(
                fetch.ends_with("    call vm_dispatch\n    jmp vm_next"),
                "{name}"
            );
            assert!(dispatch.starts_with("    dec eax\n"), "{name}");
            assert!(dispatch.contains("    pop ecx\n    ret\n"), "{name}");
        } else {
            assert!(!asm.contains("vm_dispatch"), "{name}");
        }
    }
    variants
}

fn active_song() -> Project {
    let mut p = song(2);
    p.set_voice_management(true);
    p
}

// SPEC.md §84.1 – Livslängd och kodgenerering, §84.2 – Verifiering
fn local_values(_: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    g.add_named(
        "vin v; audioout l,r; float a; float b; float c;
         a=v*0.125;
         b=a+a;
         l=0.5-b;
         c=16777216.0+v;
         r=c-16777216.0;",
        "Locals",
    )?;
    Patch::compile_song_graph(g, 8, &[], keep)
}

#[test]
fn shared_short_lived_locals_need_no_voice_storage() {
    let (_, variants) =
        export::compile_vm_with_countdown(&song(2), local_values, |_| false, false, None).unwrap();
    for (name, variant) in countdown(variants) {
        let asm = &variant.source;
        assert_eq!(asm.matches("%define CODE_LOCALS ").count(), 1, "{name}");
        assert!(asm.contains("%define VOICE_WORDS 0\n"), "{name}");
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn countdown_locals_preserve_subtraction_order_and_float32_rounding() {
    let (players, variants) =
        export::compile_vm_with_countdown(&song(2), local_values, |_| false, false, None).unwrap();
    let bits = |source: &str| {
        win32::render(source)
            .into_iter()
            .map(|frame| frame.map(f32::to_bits))
            .collect::<Vec<_>>()
    };
    let expected = bits(&players[0].source);
    // Both velocities round away at 2^24. Extended precision would retain them.
    assert_eq!(expected, vec![[0.625_f32.to_bits(), 0]; 8]);
    for (name, variant) in countdown(variants) {
        assert_eq!(bits(&variant.source), expected, "{name}");
    }
}

// SPEC.md §86.1 – Precision och livslängd, §86.2 – Verifiering
#[test]
fn compact_shares_locals_without_voice_storage() {
    let (_, _, variants) = export::compile_countdown(
        &song(2),
        local_values,
        |_| false,
        export::Precision::Extended,
        None,
    )
    .unwrap();
    assert!(!variants.is_empty());
    for (name, program) in variants {
        let asm = program.render();
        assert_eq!(asm.matches("%define CODE_LOCALS ").count(), 1, "{name}");
        assert!(asm.contains("%define VOICE_WORDS 0\n"), "{name}");
    }
}

// SPEC.md §86.1 – Precision och livslängd, §86.2 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_keeps_extra_precision_only_for_private_temporaries() {
    for (precision, left) in [
        (export::Precision::Float32, 0.0_f32),
        (export::Precision::Extended, 0.375_f32),
    ] {
        let (_, _, variants) = export::compile_countdown(
            &song(2),
            |_, keep| {
                let mut g = Graph::default();
                g.add_named(
                    "vin v; audioout l,r; float temp; float history;
                     temp=16777216.0+v;
                     l=(temp-16777216.0)*0.25;
                     history=history+v*0.0625;
                     r=history;",
                    "History",
                )?;
                Patch::compile_song_graph(g, 8, &[], keep)
            },
            |_| false,
            precision,
            None,
        )
        .unwrap();
        // Float32 loses both velocities at 2^24. History accumulates
        // (1 + 0.5) / 16 each frame across the two independent voices.
        let expected: Vec<_> = (1..=8)
            .map(|n| [left.to_bits(), (n as f32 * 0.09375).to_bits()])
            .collect();
        assert!(!variants.is_empty());
        for (name, program) in variants {
            let actual: Vec<_> = win32::render(&program.render())
                .into_iter()
                .map(|frame| frame.map(f32::to_bits))
                .collect();
            assert_eq!(actual, expected, "{name}");
        }
    }
}

// SPEC.md §87.1 – Direkt återläsning i Compact, §87.2 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn compact_keeps_the_register_but_rounds_the_persistent_copy() {
    for (precision, immediate) in [
        (export::Precision::Float32, 0.0_f32),
        (export::Precision::Extended, 0.375_f32),
    ] {
        let (_, _, variants) = export::compile_countdown(
            &song(2),
            |_, keep| {
                let mut g = Graph::default();
                g.add_named(
                    "vin v; audioout l,r; float history;
                     if history { r=0.125+(history-16777216.0)*0.25; }
                     else { r=0.0; }
                     history=16777216.0+v;
                     l=(history-16777216.0)*0.25;",
                    "Stored",
                )?;
                Patch::compile_song_graph(g, 8, &[], keep)
            },
            |_| false,
            precision,
            None,
        )
        .unwrap();
        // Only the immediate read can retain (1 + 0.5) / 4. Both stored
        // copies round to 2^24 and contribute 0.125 each from frame two.
        let mut expected = vec![[immediate.to_bits(), 0.25_f32.to_bits()]; 8];
        expected[0][1] = 0;
        assert!(!variants.is_empty());
        for (name, program) in variants {
            let actual: Vec<_> = win32::render(&program.render())
                .into_iter()
                .map(|frame| frame.map(f32::to_bits))
                .collect();
            assert_eq!(actual, expected, "{name}");
        }
    }
}

// SPEC.md §88.1 – Instruktionsval, §88.2 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn direct_memory_arithmetic_keeps_rhs_order_and_precision() {
    use export::asm::{AsmNode, Operand, Policy};

    for (precision, left) in [
        (export::Precision::Float32, 0.75_f32),
        (export::Precision::Extended, 0.875_f32),
    ] {
        let (_, _, variants) = export::compile_countdown(
            &song(1),
            |_, keep| {
                let mut g = Graph::default();
                g.add_named(
                    "vin v; audioout l,r;
                     l=(v-0.25)+((v+16777216.0)-16777216.0)*0.125;
                     r=v/4.0;",
                    "Arithmetic",
                )?;
                Patch::compile_song_graph(g, 8, &[], keep)
            },
            |_| false,
            precision,
            None,
        )
        .unwrap();
        // With v = 1, only Extended retains the unit added to 2^24.
        let expected = vec![[left.to_bits(), 0.25_f32.to_bits()]; 8];
        assert!(!variants.is_empty());
        for (name, program) in variants {
            let body = program.blocks().iter().find(|block| {
                block.policy() == Policy::Full &&
                    block.nodes().iter().any(|node| matches!(node, AsmNode::Label(label) if label=="CODE_ARITHMETIC_node"))
            }).unwrap();
            for op in ["fadd", "fsub", "fmul", "fdiv"] {
                assert!(
                    body.nodes().iter().any(|node| matches!(node,
                        AsmNode::Instruction { mnemonic, operands } if mnemonic == op &&
                        matches!(operands.as_slice(), [Operand::Memory(mem)] if mem.starts_with("dword ["))
                    )),
                    "{name}: {op}\n{body:?}"
                );
            }
            let actual: Vec<_> = win32::render(&program.render())
                .into_iter()
                .map(|frame| frame.map(f32::to_bits))
                .collect();
            assert_eq!(actual, expected, "{name}");
        }
    }
}

fn active_vm(id: usize, keep: bool) -> Result<Patch, String> {
    layered_vm(2 + id, true, keep)
}

// SPEC.md §82.1 – Namn och ordning, §82.3 – Verifiering
#[test]
fn countdown_ids_follow_stored_global_and_voice_commands() {
    let (_, variants) =
        export::compile_vm_with_countdown(&active_song(), active_vm, |_| true, false, None)
            .unwrap();
    let variants = countdown(variants);
    let mut orders = [None, None];
    for (name, variant) in &variants {
        let asm = &variant.source;
        let split = name.contains("-split-");
        assert_eq!(asm.contains("opcodes_data:"), split);
        assert!(!asm.contains("node_table") && !asm.contains("db OP_"));
        let mut uses = std::collections::BTreeMap::new();
        let mut ids = Vec::new();
        let opcode = |s: &str| s.starts_with("CODE_") || s.starts_with("VMOP_");
        for line in asm.lines() {
            if let Some(op) = line.trim().strip_prefix("db ").filter(|s| opcode(s)) {
                *uses.entry(op).or_insert(0usize) += 1;
            }
            if let Some((op, id)) = line
                .strip_prefix("%define ")
                .and_then(|s| s.split_once(' '))
                .filter(|(s, _)| opcode(s))
            {
                ids.push((id.parse::<usize>().unwrap(), op));
            }
        }
        // The Global command stream is common to both instruments. Their
        // Voice streams have different layer counts and cannot be interned.
        // The default FX pass-through also has its own END.
        assert_eq!(uses["CODE_CLOCK"], if split { 1 } else { 2 });
        assert_eq!(uses["VMOP_END"], if split { 4 } else { 5 });
        assert_eq!(uses["VMOP_ACTIVE"], 2);
        assert_eq!(uses["CODE_CARRIER"], 5);
        assert_eq!(uses["VMOP_MULP"], 5);
        ids.sort_unstable();
        assert_eq!(ids[0], (0, "VMOP_END"));
        assert_eq!(ids.len(), uses.len());
        let mut previous = usize::MAX;
        for (wire, &(id, op)) in ids.iter().enumerate().skip(1) {
            assert_eq!(id, wire);
            assert!(uses[op] <= previous, "{name} {ids:?} {uses:?}");
            previous = uses[op];
            assert_eq!(asm.matches(&format!("\n{op}_node:\n")).count(), 1);
            assert!(
                asm.contains(&format!("dec eax\n    jz {op}_node\n"))
                    || asm.contains(&format!("dec eax\n    jnz {op}_skip\n"))
            );
        }
        let order = &mut orders[usize::from(split)];
        assert_eq!(order.get_or_insert_with(|| ids.clone()), &ids);
    }
}

// SPEC.md §82.3 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn countdown_active_matches_reference_with_shared_global_stream() {
    let p = active_song();
    let mut reference = Vec::new();
    export::compile_scoped_with_reference(
        &p,
        active_vm,
        |_| true,
        Some(&mut |f| reference.push(f.map(f32::to_bits))),
    )
    .unwrap();
    assert_eq!(reference.len(), 8);
    let (_, variants) =
        export::compile_vm_with_countdown(&p, active_vm, |_| true, false, None).unwrap();
    for (name, variant) in countdown(variants) {
        let bits: Vec<_> = win32::render(&variant.source)
            .into_iter()
            .map(|f| f.map(f32::to_bits))
            .collect();
        assert_eq!(bits, reference, "{name}");
    }
}

// SPEC.md §81.3 – Verifiering, §35.6 – Kanalhantering och summering, §82.3 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn mixed_vm_matches_reference_with_global_and_voice_routing() {
    let p = song(1);
    let mut reference = Vec::new();
    export::compile_scoped_with_reference(
        &p,
        mixed_vm,
        |_| true,
        Some(&mut |f| reference.push(f.map(f32::to_bits))),
    )
    .unwrap();
    assert_eq!(reference.len(), 8);
    assert_eq!(reference[0], [0.3f32.to_bits(), 0.125f32.to_bits()]);
    let (players, variants) =
        export::compile_vm_with_countdown(&p, mixed_vm, |_| true, true, None).unwrap();
    let mut variants = countdown(variants).into_iter();
    for (player, order) in players.iter().zip(OpcodeOrder::ALL) {
        let check = |s: &str| {
            assert_eq!(
                win32::render(s)
                    .into_iter()
                    .map(|f| f.map(f32::to_bits))
                    .collect::<Vec<_>>(),
                reference
            )
        };
        check(&player.source);
        for (_, variant) in player.interpreter_variants(order) {
            check(&variant.source);
        }
        if order == OpcodeOrder::Original {
            for (_, variant) in variants.by_ref() {
                check(&variant.source);
            }
        }
    }
}

// SPEC.md §81.2 – Stack och minne, §81.3 – Verifiering
fn global_mix(_: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    let sink = g.add("in x; audioout l,r; l=x; r=-x;")?;
    for increment in [0.03125, 0.0625, 0.015625] {
        let clock = g.add(&format!("float n; out tick; n+={increment}; tick=n;"))?;
        g.set_global(clock, true)?;
        g.connect(clock, "tick", sink, "x")?;
    }
    Patch::compile_song_graph(g, 8, &[], keep)
}

#[test]
fn global_mix_uses_shared_store_and_add_entries() {
    let (mut players, variants) =
        export::compile_vm_with_countdown(&song(1), global_mix, |_| true, false, None).unwrap();
    let program = players.remove(0);
    let asm = &program.source;
    assert!(
        asm.contains("db OP_FSTO\n") && asm.contains("db OP_FADD\n"),
        "{}",
        asm.split("patches_end:").next().unwrap()
    );
    assert!(asm.contains("clc\n    db 0xb0\n"));
    // SPEC.md §82.2 – Dispatch och val
    for (name, variant) in countdown(variants) {
        assert!(
            variant
                .source
                .contains("VMOP_FSTO_node:\n    clc\n    db 0xb0\nVMOP_FADD_node:\n    stc\n"),
            "{name}"
        );
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_vm_store_and_add_render_both_channels() {
    let (mut players, variants) =
        export::compile_vm_with_countdown(&song(1), global_mix, |_| true, false, None).unwrap();
    let program = players.remove(0);
    let expected: Vec<_> = (1..=8)
        .map(|i| {
            let x = i as f32 * 0.109375;
            [x, -x]
        })
        .collect();
    assert_eq!(win32::render(&program.source), expected);
    for (_, variant) in program.interpreter_variants(OpcodeOrder::Original) {
        assert_eq!(win32::render(&variant.source), expected);
    }
    // SPEC.md §82.3 – Verifiering
    let bits = |frames: Vec<[f32; 2]>| {
        frames
            .into_iter()
            .map(|f| f.map(f32::to_bits))
            .collect::<Vec<_>>()
    };
    let expected = bits(expected);
    for (name, variant) in countdown(variants) {
        assert_eq!(bits(win32::render(&variant.source)), expected, "{name}");
    }
}
