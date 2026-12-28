//! SPEC.md §38.3 – Ljudväg och export, §38.4 – Last FX och återkoppling
use synthen::{
    cell::Cell,
    export,
    project::{FxInput, MASTER, Project, Track, fx_offset},
    stack::Patch,
    vm::Graph,
};
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

fn slot(id: u32, mono: bool) -> FxInput {
    FxInput {
        id,
        mono,
        name: format!("Bus {id}"),
    }
}

fn project(slots: Vec<FxInput>, routes: &[(u32, u8)], retrigger: bool) -> Project {
    let mut p = Project::new(2, 60, 1, 2).unwrap();
    p.set_fx_inputs(slots).unwrap();
    let patch = p.add_patch("Shared instrument");
    for &(id, _) in routes {
        let i = p
            .add_track(Track {
                label: Default::default(),
                patch,
                destination: MASTER,
            })
            .unwrap();
        p.set_track_input(i, id).unwrap();
    }
    let master = p.add_patch("FX");
    p.configure_lane(MASTER, Some(master), None).unwrap();
    let pat = p.add_pattern(Default::default());
    for (i, &(_, v)) in routes.iter().enumerate() {
        *p.cell_mut(pat, i, 0).unwrap() = Cell::note(49, v).unwrap();
        if retrigger {
            *p.cell_mut(pat, i, 1).unwrap() = Cell::note(51, v).unwrap();
        }
    }
    p.append(pat).unwrap();
    p
}

fn input(p: &Project, g: &mut Graph, id: u32) -> Result<usize, String> {
    let bus = p.fx_inputs().iter().find(|f| f.id == id).unwrap();
    let n = g.add("audioin a,b; out left; out right; left=a; right=b;")?;
    g.set_fx_input(n, fx_offset(p.fx_inputs(), id).unwrap(), bus.mono)?;
    Ok(n)
}

fn compare(
    p: &Project,
    voice: &str,
    fx: impl Fn(&mut Graph) -> Result<(), String>,
    frames: &[[f32; 2]],
    native: bool,
) {
    let build = |id, keep| {
        let mut g = Graph::default();
        if id == 0 {
            g.add(voice)?;
        } else {
            fx(&mut g)?;
        }
        Patch::compile_song_graph(g, p.sample_rate(), &[], keep)
    };
    let check = |actual: &[[f32; 2]]| {
        assert_eq!(actual.len(), frames.len());
        for (i, (&a, &b)) in actual.iter().zip(frames).enumerate() {
            assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "sample {i}");
        }
    };
    let mut reference = Vec::new();
    let song = export::compile_with_reference(p, build, Some(&mut |f| reference.push(f))).unwrap();
    check(&reference);
    if p.fx_inputs().is_empty() {
        assert!(!song.source.contains("%define FX_SEND"));
    }
    if native {
        #[cfg(windows)]
        for asm in
            export::compile_candidates_with_precision(p, build, export::Precision::Float32).unwrap()
        {
            check(&win32::render(&asm.source));
        }
    }
}

fn cases(native: bool) {
    // SPEC.md §38.2 – Spårbindningar, §38.3 – Ljudväg och export
    // Identical reader nodes must retain distinct displacements when shared.
    // The unused bus is silent. The second row overlaps each release with
    // another trigger. All inputs clear between samples.
    let p = project(
        vec![slot(84, false), slot(15, true), slot(31, false)],
        &[(15, 32), (15, 64), (84, 16), (0, 8)],
        true,
    );
    compare(
        &p,
        "gtin g,t; vin v; audioout l,r; if g {l=v*t;} else {l=v;} r=l*0.5;",
        |g| {
            let mix=g.add("audioin a,b; in x; in y; in m; in silent; audioout l,r; l=a+x+m+silent; r=b+y+m+silent;")?;
            let mono = input(&p, g, 15)?;
            let stereo = input(&p, g, 84)?;
            let empty = input(&p, g, 31)?;
            g.connect(mono, "left", mix, "m")?;
            g.connect(stereo, "left", mix, "x")?;
            g.connect(stereo, "right", mix, "y")?;
            g.connect(empty, "left", mix, "silent")
        },
        &[[0.75, 0.65625], [0., 0.], [1.5, 1.3125], [0., 0.]],
        native,
    );

    // SPEC.md §35.6 – Kanalhantering och summering
    // 2^24 + 1 rounds to 2^24, but -2^24 + 1 is exact. Mixing the tracks
    // before downmixing instead would produce 1.0. Exercise a wide operand.
    let p = project(
        (1..=140).map(|id| slot(id, true)).collect(),
        &[(140, 128), (140, 32)],
        false,
    );
    compare(
        &p,
        "vin v; audioout l,r; if v>0.5 { l=16777216; } else { l=-16777216; } r=1;",
        |g| {
            let n = g.add("audioin a,b; audioout l,r; l=a; r=b;")?;
            g.set_fx_input(n, 141, true)
        },
        &[[0.5; 2]; 4],
        native,
    );

    // SPEC.md §38.3 – Ljudväg och export, §36.4 – Automatisk pre_sample i projektkod
    // The non-finite left channel is ignored before the mono conversion.
    // Last Track still exposes the original right channel at sample 1.
    // The adjacent accumulator must clear before pre_sample on every frame.
    let mut p = project(vec![slot(5, true)], &[(5, 128)], false);
    p.set_project_code("accum float send; fn pre_sample() { send+=0.125; }".into())
        .unwrap();
    compare(
        &p,
        "vin v; gtin g,t; lasttrack x,y; audioout l,r; if t { l=exp2(v*160); r=0.5; } else { l=y; r=0; }",
        |g| {
            let n = g.add_project(
                p.project_code(),
                "audioin a,b; audioout l,r; l=a+send; r=b;",
            )?;
            g.set_fx_input(n, 2, true)
        },
        &[[0.375, 0.25], [0.375, 0.25], [0.125, 0.], [0.125, 0.]],
        native,
    );

    // SPEC.md §38.4 – Last FX och återkoppling
    // Both instrument and Master see the same bounded preceding sample,
    // while the actual output at sample zero remains outside [-1,1].
    let p = project(vec![], &[(0, 128)], false);
    compare(
        &p,
        "gtin g,t; lastfx x,y; audioout l,r; l=t*2+x*0.25; r=-t*2+y*0.25;",
        |g| {
            g.add("audioin a,b; lastfx x,y; audioout l,r; l=a+x*0.5; r=b+y*0.5;")?;
            Ok(())
        },
        &[
            [2., -2.],
            [0.75, -0.75],
            [0.5625, -0.5625],
            [0.421875, -0.421875],
        ],
        native,
    );
}

#[test]
fn shared_fx_stack() {
    cases(false);
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
fn shared_fx_win32() {
    cases(true);
}
