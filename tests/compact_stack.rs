//! SPEC.md §61.1 – Parameterbas, §61.2 – Heltalskod,
//! §61.3 – Jämförelser och villkor, §61.4 – Avrundning,
//! §61.5 – Integration och verifiering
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

fn players(tracks: usize, build: impl Fn(usize, bool) -> Result<Patch, String>) -> Vec<SongAsm> {
    let mut song = Project::new(8, 60, 1, 1).unwrap();
    song.set_voice_management(false);
    let pattern = song.add_pattern(Default::default());
    for i in 0..tracks {
        let patch = song.add_patch("Test");
        song.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
        *song.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    song.append(pattern).unwrap();
    export::compile_stack_ir(&song, build, |_| false, true).unwrap()
}

fn shared(id: usize, keep: bool) -> Result<Patch, String> {
    let mut graph = Graph::default();
    let node = graph.add_named(
        r#"gtin g,t; vin v; audioout l,r;
           nparam a "A" [-1,1]; nparam b "B" [-1,1];
           nparam c "C" [-1,1]; nparam d "D" [-1,1];
           float state;
           if t { state=a*v; } else { state+=b*g; }
           l=state+c*g;
           r=sin(state)*d;"#,
        "Curve",
    )?;
    let [a, b, c, d] = if id == 0 {
        [-1., 0.125, 0.25, -0.5]
    } else {
        [127. / 128., -0.25, -0.125, 0.375]
    };
    Patch::compile_song_graph(
        graph,
        8,
        &[
            (node, "a", a),
            (node, "b", b),
            (node, "c", c),
            (node, "d", d),
        ],
        keep,
    )
}

#[test]
fn shared_parameters_keep_the_reference_and_all_dispatch_layouts() {
    let songs = players(2, shared);
    assert_eq!(songs.len(), OpcodeOrder::ALL.len());
    for (song, order) in songs.into_iter().zip(OpcodeOrder::ALL) {
        let original = song.source.clone();
        let compact = song.compact_stack_ir().unwrap();
        assert_eq!(song.source, original);
        assert_eq!(
            compact.source.matches("%define OP_CURVE OP_NODE_").count(),
            1
        );
        assert_eq!(compact.source.matches("db OP_CURVE\n").count(), 2);
        assert!(original.matches("    syn_normalized ").count() >= 4);
        assert_eq!(
            compact
                .source
                .matches("lea ebp, [normalized+ebp*4]")
                .count(),
            1
        );
        // SPEC.md §64.1 – Flyttal
        for offset in [0, 4, 8, 12] {
            assert!(compact.source.contains(&format!(" dword [ebp+{offset}]")));
        }
        let layouts = |s: &SongAsm| {
            s.interpreter_variants(order)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };
        let expected = layouts(&song);
        assert!(expected.contains(&"relative") && expected.contains(&"split-relative"));
        assert_eq!(layouts(&compact), expected);
    }
}

#[cfg(windows)]
fn bits(player: &SongAsm) -> Vec<[u32; 2]> {
    win32::render(&player.source)
        .into_iter()
        .map(|f| f.map(f32::to_bits))
        .collect()
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn signed_parameters_survive_both_branches_and_helper_calls() {
    let songs = players(2, shared);
    let expected = bits(&songs[0]);
    assert_eq!(expected.len(), 8);
    for (i, sample) in expected.iter().enumerate() {
        assert_eq!(sample[0], (15. / 128. - i as f32 * 0.125).to_bits());
    }
    for (song, order) in songs.into_iter().zip(OpcodeOrder::ALL) {
        let compact = song.compact_stack_ir().unwrap();
        assert_eq!(bits(&compact), expected);
        for (layout, candidate) in compact.interpreter_variants(order) {
            assert_eq!(bits(&candidate), expected, "{layout}");
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn wrapping_math_bounds_unordered_tests_and_intermediate_rounds_match() {
    let reference = players(1, |_, keep| {
        let mut graph = Graph::default();
        graph.add(
            "nin n; vin v; audioout l,r;
            int x=2147483647; int step=1; int i=-1; int w; int buf[3];
            float zero; float nan; float flags;
            x=x+step; w=x*step; w=w-step;
            buf[i]=w; flags=0;
            if x<step { flags+=1; }
            if w>=step { flags+=2; }
            zero=n-n; nan=zero/zero;
            if nan!=zero { flags+=4; }
            if nan==zero { flags+=8; }
            if -zero { flags+=16; }
            l=flags+float(buf[i]==w);
            r=((16777216.0+v)-16777216.0)+float(w/step<0);
            i+=1; step+=1;",
        )?;
        Patch::compile_song_graph(graph, 8, &[], keep)
    })
    .remove(0);
    let expected = bits(&reference);
    assert_eq!(expected[0][0], 7f32.to_bits());
    let compact = reference.compact_stack_ir().unwrap();
    assert_ne!(compact.source, reference.source);
    assert_eq!(bits(&compact), expected);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn consecutive_parameterized_nodes_keep_independent_array_cursors() {
    let reference = players(1, |_, keep| {
        let mut graph = Graph::default();
        let delay = r#"vin v; out y; int i; float buf[2];
            nparam a "A" [-1,1]; nparam b "B" [-1,1]; nparam c "C" [-1,1];
            y=buf[i]*a+c*v; buf[i]=v*b;
            i+=1; if i>=2 { i=0; }"#;
        let first = graph.add_named(delay, "History")?;
        let second = graph.add_named(delay, "History")?;
        let sink = graph.add("in x; in y; audioout l,r; l=x; r=y;")?;
        graph.connect(first, "y", sink, "x")?;
        graph.connect(second, "y", sink, "y")?;
        Patch::compile_song_graph(
            graph,
            8,
            &[
                (first, "a", 0.5),
                (first, "b", -0.25),
                (first, "c", 0.375),
                (second, "a", -0.75),
                (second, "b", 0.5),
                (second, "c", -0.125),
            ],
            keep,
        )
    })
    .remove(0);
    let compact = reference.compact_stack_ir().unwrap();
    assert!(compact.source.contains("lea ebp, [normalized+ebp*4]"));
    let expected = bits(&reference);
    assert_eq!(expected[0], [0.375, -0.125].map(f32::to_bits));
    assert_eq!(expected[2], [0.25, -0.5].map(f32::to_bits));
    assert_eq!(bits(&compact), expected);
    for (layout, candidate) in compact.interpreter_variants(OpcodeOrder::Original) {
        assert_eq!(bits(&candidate), expected, "{layout}");
    }
}

// SPEC.md §64.1 – Flyttal, §64.2 – Villkor, §64.4 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn selections_keep_nan_order_and_signed_zero_in_the_player() {
    let reference = players(1, |_, keep| {
        let mut graph = Graph::default();
        graph.add(
            "nin n; vin v; audioout l,r;
            float z; float x; float flags;
            z=n-n; x=z/z; flags=0;
            if x { flags+=1; }
            if -z { flags+=2; }
            l=flags+min(x,v)+max(v,x);
            r=min(v,x)+max(x,v)+float(1.0/min(-z,z)<0)+float(1.0/max(z,-z)>0);",
        )?;
        Patch::compile_song_graph(graph, 8, &[], keep)
    })
    .remove(0);
    let compact = reference.compact_stack_ir().unwrap();
    assert!(compact.source.contains("    fcmov"));
    let expected = bits(&reference);
    assert_eq!(expected[0], [3f32, 4.].map(f32::to_bits));
    assert_eq!(bits(&compact), expected);
}

// SPEC.md §66.1 – Exakta flyttalsoperander, §66.4 – Integration och verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn repeated_float_parameters_survive_all_dispatch_orders() {
    let songs = players(16, |i, keep| {
        let mut graph = Graph::default();
        let node = graph.add_named(
            r#"vin v; audioout l,r;
            param gain "Gain" [0,128]; nparam bias "Bias" [-1,1];
            l=v*(gain/100.0); r=v+bias;"#,
            "Curve",
        )?;
        let gain = if i % 2 == 0 { 13. } else { 47. };
        Patch::compile_song_graph(
            graph,
            8,
            &[(node, "gain", gain), (node, "bias", i as f32 / 32.)],
            keep,
        )
    });
    let expected = bits(&songs[0]);
    for (song, order) in songs.into_iter().zip(OpcodeOrder::ALL) {
        let compact = song.compact_stack_ir().unwrap();
        assert!(compact.source.contains("operand_values_"));
        assert_eq!(
            compact.source.matches("%define OP_CURVE OP_NODE_").count(),
            1
        );
        assert_eq!(bits(&compact), expected);
        for (layout, candidate) in compact.interpreter_variants(order) {
            assert_eq!(bits(&candidate), expected, "{layout}");
        }
    }
}

// SPEC.md §68.4 – Precision och literaler
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn round_halfway_to_one_before_fract() {
    let song=players(1,|_,keep|{
        let mut graph=Graph::default();
        graph.add("vin v; audioout l,r; float ph; ph=v-0.000000059604644775390625; l=fract(ph+0.0000000298023223876953125); r=fract(v-0.0000000298023223876953125);")?;
        Patch::compile_song_graph(graph,8,&[],keep)
    }).remove(0);
    let compact = song.compact_stack_ir().unwrap();
    let expected = bits(&song);
    assert_eq!(expected[0], [0, 0]);
    assert_eq!(bits(&compact), expected);
    assert!(
        compact
            .source
            .contains("    fstp dword [ebx]\n    fld dword [ebx]\n    call vm_fract")
    );
}

// SPEC.md §70.4 – Osignerade byte
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_unsigned_controls_render_without_sign_extension() {
    let songs = players(3, |id, keep| {
        let mut graph = Graph::default();
        let node = graph.add_named(
            r#"param gain "Gain" [0,255]; vin v; audioout l,r; l=v*gain; r=v*(gain-128);"#,
            "Unsigned",
        )?;
        Patch::compile_song_graph(graph, 8, &[(node, "gain", [127., 128., 255.][id])], keep)
    });
    let song = &songs[0];
    let expected = [510f32, 126.].map(f32::to_bits);
    assert_eq!(bits(song)[0], expected);
    let compact = song.compact_stack_ir().unwrap();
    assert_eq!(bits(&compact)[0], expected);
}
