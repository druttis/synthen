//! SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
//! SPEC.md §51.4 – Stegad arraybas
use synthen::{
    cell::Cell,
    export::{
        CountdownAlternatives, Precision, compile_countdown_layouts, measure_array_layouts,
        measure_render_layouts,
    },
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

// Each sweep visits -1, the first and last elements and one past the end.
// The two short arrays follow a buffer larger than the disp8 address range.
const PROBE: &str = "
    uparam gain; out y;
    float ring[33]=3; int pos[2]=5; float tap[3]=-2;
    int i=-1;
    y=ring[i]+float(pos[i])+tap[i];
    ring[i]+=gain;
    pos[i]+=1;
    tap[i]+=gain;
    y+=ring[0]+ring[32]+float(pos[1])+tap[2];
    i+=1;
    if i>33 { i=-1; }
";

const MIX: &str = "
    audioin a,b; audioout l,r;
    float ring[33]=0.5; int pos[2]=4; float tap[3]=-3;
    int previous;
    for k in 0..2 {
        previous=pos[k];
        pos[k]=previous+1;
    }
    l=a+ring[0];
    r=b+float(pos[1])+tap[2]+float(ticks);
    ring[0]+=0.5;
    ticks+=1;
";

fn song() -> Project {
    let mut p = Project::new(40, 60, 1, 2).unwrap();
    p.set_project_code("global int ticks=1;".into()).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Shared");
    for _ in 0..2 {
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let master = p.add_patch("Mix");
    p.configure_lane(MASTER, Some(master), None).unwrap();
    let pattern = p.add_pattern(Default::default());
    // The second track starts a row later with its own unmodified state.
    for track in 0..2 {
        *p.cell_mut(pattern, track, track).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    p
}

fn build(p: &Project, master: &str, id: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    if id != 0 {
        g.add_project(p.project_code(), master)?;
        return Patch::compile_song_graph(g, p.sample_rate(), &[], keep);
    }
    let left = g.add_named_project(p.project_code(), PROBE, "Probe")?;
    let right = g.add_named_project(p.project_code(), PROBE, "Probe")?;
    let out = g.add_project(p.project_code(), "in x; in y; audioout l,r; l=x; r=y;")?;
    g.connect(left, "y", out, "x")?;
    g.connect(right, "y", out, "y")?;
    let controls = [(left, "gain", 0.25), (right, "gain", 0.75)];
    Patch::compile_song_graph(g, p.sample_rate(), &controls, keep)?.with_type_ids(&[
        Some("probe".into()),
        Some("probe".into()),
        None,
    ])
}

fn layouts() -> Vec<(&'static str, String)> {
    let p = song();
    measure_array_layouts(&p, |id, keep| build(&p, MIX, id, keep), |_| false).unwrap()
}

#[test]
fn address_units_and_storage_order_are_independent() {
    let probes = layouts();
    assert_eq!(probes.len(), 13);
    for (name, pointer, short) in [
        ("base", false, false),
        ("pointer", true, false),
        ("short", false, true),
        ("combined", true, true),
    ] {
        let (_, source) = probes.iter().find(|(n, _)| *n == name).expect(name);
        assert_eq!(source.matches("CODE_PROBE_node:").count(), 1, "{name}");
        let body = source
            .split_once("CODE_PROBE_node:")
            .unwrap()
            .1
            .split_once("CODE_PROBE_skip:")
            .unwrap()
            .0;
        // A group has 38 elements. Only the cursor changes units. The
        // address of each array still uses a scaled index and byte offset.
        let step = (33 + 2 + 3) * if pointer { 4 } else { 1 };
        assert_eq!(
            body.matches(&format!("add ebp, {step}\n")).count(),
            1,
            "{name}"
        );
        let offsets = if short { [0, 2, 5] } else { [0, 33, 35] };
        for offset in offsets {
            assert!(
                body.contains(&format!("*4+{}]", offset * 4)),
                "{name}: {offset}"
            );
        }
    }
}

#[test]
fn packed_trial_keeps_baseline_and_requires_proven_arrays() {
    let p = song();
    let wrong = MIX.replace("ring[33]", "ring[34]");
    for (master, precision, expected) in [
        (MIX, Precision::Extended, true),
        (wrong.as_str(), Precision::Extended, false),
        (MIX, Precision::Float32, false),
    ] {
        let mut extra = CountdownAlternatives {
            compare_bases: true,
            ..Default::default()
        };
        compile_countdown_layouts(
            &p,
            |id, keep| build(&p, master, id, keep),
            |_| false,
            precision,
            Some(&mut extra),
            None,
        )
        .unwrap();
        let normal = extra
            .math
            .iter()
            .any(|(name, _)| name.contains("-mono-render-"));
        assert_eq!(normal, precision == Precision::Extended);
        let trials = extra
            .math
            .iter()
            .filter(|(name, _)| name.contains("-mono-arrays-"))
            .count();
        assert_eq!(trials, usize::from(expected));
    }
}

#[test]
fn incompatible_master_groups_keep_the_regular_player_available() {
    let p = song();
    for master in [
        MIX.replace("ring[33]", "ring[34]"),
        MIX.replace("float tap[3]=-3;", "int tap[3]=-3;")
            .replace("+tap[2]", "+float(tap[2])"),
    ] {
        let compile = |id, keep| build(&p, &master, id, keep);
        measure_render_layouts(&p, compile, |_| false).unwrap();
        assert!(measure_array_layouts(&p, compile, |_| false).is_err());
    }
}

// SPEC.md §121 – Kortare loopar och säkra buffertindex
// SPEC.md §94 – Naturlig x87-precision i exporten
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_calls_and_sections_keep_their_own_buffers_on_every_render() {
    // Compute a sweep independently with checked indexing. Invalid reads
    // yield zero and invalid writes must leave all neighbouring cells intact.
    fn sweep(gain: f32) -> Vec<f32> {
        let mut ring = [3.; 33];
        let mut pos = [5; 2];
        let mut tap = [-2.; 3];
        (0usize..80)
            .map(|n| {
                let i = (n % 35).wrapping_sub(1);
                let mut value = 0.;
                if let Some(v) = ring.get_mut(i) {
                    value += *v;
                    *v += gain;
                }
                if let Some(v) = pos.get_mut(i) {
                    value += *v as f32;
                    *v += 1;
                }
                if let Some(v) = tap.get_mut(i) {
                    value += *v;
                    *v += gain;
                }
                value + ring[0] + ring[32] + pos[1] as f32 + tap[2]
            })
            .collect()
    }
    let left = sweep(0.25);
    let right = sweep(0.75);
    let expected: [[f32; 2]; 80] = std::array::from_fn(|n| {
        let mix = |v: &[f32]| v[n] + if n >= 40 { v[n - 40] } else { 0. };
        [
            mix(&left) + (n + 1) as f32 * 0.5,
            mix(&right) + (3 + 2 * n) as f32,
        ]
    });
    for (name, source) in layouts() {
        // The Win32 harness also checks a second render, register and buffer guards.
        let pcm = win32::render(&source);
        assert!(pcm.iter().flatten().all(|v| v.is_finite()));
        assert_eq!(pcm, expected, "{name}");
    }
}
