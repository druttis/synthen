//! SPEC.md §126 – Kompakt initiering av Win32-spelaren
use synthen::{
    cell::Cell,
    export::{
        CountdownAlternatives, Precision, compile_countdown_layouts, measure_startup_layouts,
    },
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

fn song() -> Project {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    p.set_project_code("global int visits=1;".into()).unwrap();
    let patch = p.add_patch("Test");
    p.add_track(Track {
        patch,
        destination: MASTER,
        label: Default::default(),
    })
    .unwrap();
    let pat = p.add_pattern(Default::default());
    *p.cell_mut(pat, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    p.append(pat).unwrap();
    p
}

fn build(p: &Project, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    let mut src = g.add_project(
        p.project_code(),
        "float buf[6]=0.5; int k=2; out y;
         y=float(visits)+buf[k]; buf[k]+=0.25; visits+=1;",
    )?;
    let mut settings = vec![];
    let mut ids = vec![Some("state".into())];
    for (a, b) in [(0.25, 0.5), (0.5, 0.75)] {
        let n = g.add_project(
            p.project_code(),
            "in x; out y; param f32 gain range 0,1; param f32 bias range 0,1; y=x*gain+bias;",
        )?;
        ids.push(Some("level".into()));
        g.connect(src, "y", n, "x")?;
        settings.extend([(n, "gain", a), (n, "bias", b)]);
        src = n;
    }
    let sink = g.add_project(
        p.project_code(),
        "in x; audioout l,r; l=x+($note+$trigger+$gate+$note)*0.0078125;
         r=($note+$gate+$trigger+$note)*random()*0.001;",
    )?;
    ids.push(Some("mix".into()));
    g.connect(src, "y", sink, "x")?;
    Patch::compile_song_graph(g, p.sample_rate(), &settings, keep)?.with_type_ids(&ids)
}

fn candidates(precision: Precision) -> Vec<(String, String)> {
    let p = song();
    let mut extra = CountdownAlternatives {
        compare_bases: true,
        ..Default::default()
    };
    let (_, _, normal) = compile_countdown_layouts(
        &p,
        |_, keep| build(&p, keep),
        |_| false,
        precision,
        Some(&mut extra),
        None,
    )
    .unwrap();
    assert!(normal.iter().all(|(_, p)| {
        !p.render()
            .contains("rep movsd\n    xor eax, eax\n    mov ecx, syn_bss_end - vm_tmp")
    }));
    extra
        .math
        .into_iter()
        .filter(|(name, _)| name.contains("-startup-"))
        .map(|(name, p)| (name, p.render()))
        .collect()
}

#[test]
fn compact_layout_is_additional_and_only_for_extended_packing() {
    assert!(candidates(Precision::Float32).is_empty());
    let choices = candidates(Precision::Extended);
    assert_eq!(choices.len(), 1);
    let source = &choices[0].1;
    assert!(source.contains("patches_end:\nvm_literal_source:"));
    assert!(source.contains("syn_scale equ vm_literal_source+"));
    assert_eq!(source.matches("    rep movsd").count(), 1);
    assert!(source.contains("mov ecx, syn_bss_end - vm_tmp"));
    assert!(source.contains("inc dword [project_data+0]"));
    assert!(source.contains("rep stosd"));
    let p = song();
    let probes = measure_startup_layouts(&p, |_, keep| build(&p, keep), |_| false).unwrap();
    for layout in [
        "mixed", "direct", "table", "reverse", "forward", "joined", "wide",
    ] {
        assert!(probes.iter().any(|(name, _)| *name == layout), "{layout}");
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn repeated_render_restores_initial_arrays_project_rng_and_scaling() {
    let p = song();
    let probes = measure_startup_layouts(&p, |_, keep| build(&p, keep), |_| false).unwrap();
    let reference = win32::render(&probes[0].1);
    for (i, [left, _]) in reference.iter().enumerate() {
        let state = 1.5 + 1.25 * i as f32;
        let note = if i == 0 { 100. } else { 99. };
        assert_eq!(*left, (state * 0.25 + 0.5) * 0.5 + 0.75 + note / 128.);
    }
    assert!(reference.windows(2).any(|w| w[0][1] != w[1][1]));
    for (name, source) in probes.iter().skip(1) {
        assert_eq!(win32::render(source), reference, "{name}");
    }
    for (name, source) in candidates(Precision::Extended) {
        assert_eq!(win32::render(&source), reference, "{name}");
    }
}
