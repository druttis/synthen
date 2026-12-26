use synthen::{
    cell::Cell,
    export,
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::{Frame, Graph},
};

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

// SPEC.md §17.2 – Projektminne, §17.3 – Sidoeffekter, §17.5 – Ersättning
#[test]
fn nested_arguments_capture_previous_global_values_and_players_are_independent() {
    let code = "
        global int count = 16777217;
        global int table[2];
        fn random() {
            count += 1;
            table[1] = count - 16777217;
            return float(table[1]);
        }
        fn pair(x,y) { return x*10+y; }
        fn first(x,y) { return x; }";
    let node = "
        audioout l,r;
        l=pair(float(table[1]),random());
        r=first(random(),random());";
    let graph = || {
        let mut g = Graph::default();
        g.add_project(code, node).unwrap();
        g
    };
    let vm = graph().compile(48000).unwrap();
    let mut native = vm.voice();
    let stack = Patch::compile_song_graph(graph(), 48000, &[], false).unwrap();
    assert_eq!(stack.random_streams(), 0);
    let mut a = stack.voice();
    let mut b = stack.voice();
    let mut f = Frame::default();
    for expected in [[1., 2.], [34., 5.], [67., 8.]] {
        assert_eq!(native.process(&mut f).audio, expected);
        assert_eq!(a.process(&mut f), expected);
    }
    assert_eq!(b.process(&mut f), [1., 2.]);
}

// SPEC.md §17.2 – Projektminne, §17.3 – Sidoeffekter, §17.7 – Gemensam optimering
fn project() -> Project {
    let mut p = Project::new(1, 60, 1, 4).unwrap();
    p.set_project_code(
        "
        global int tick=2;
        global float sum=0.25;
        global float buf[1022];
        fn step() { tick+=1; return float(tick); }
        fn random() { sum+=0.125; return sum; }
    "
        .into(),
    )
    .unwrap();
    let pre = p.add_patch("Pre");
    let instrument = p.add_patch("Voice");
    let post = p.add_patch("Post");
    p.add_global(pre).unwrap();
    p.configure_lane(MASTER, Some(post), None).unwrap();
    for _ in 0..2 {
        p.add_track(Track {
            patch: instrument,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let id = p.add_pattern(Default::default());
    for track in 0..2 {
        for row in [0, 2] {
            *p.cell_mut(id, track, row).unwrap() = Cell::note(49, 128).unwrap();
        }
    }
    p.append(id).unwrap();
    p
}

fn build(p: &Project, id: usize, keep: bool) -> Result<Patch, String> {
    let mut graph = Graph::default();
    let source = [
        "float unused; unused=step(); buf[1021]=sum; buf[tick+1022]=17; buf[-tick]=17;",
        "audioout l,r; l=random(); r=float(tick);",
        "audioin a,b; audioout l,r; l=a+buf[1021]+buf[-tick]; r=b+buf[tick+1022];",
    ][id];
    graph.add_project(p.project_code(), source)?;
    Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)
}

// SPEC.md §3 – Voice management. The third frame includes both the two
// released and two newly triggered voices. All four advance sum by 1/8,
// so Pre captures 1.25 in the fourth frame before two more draws.
const EXPECTED: [[f32; 2]; 4] = [[1.125, 6.], [1.875, 8.], [5., 20.], [4.125, 12.]];

// SPEC.md §17.3 – Sidoeffekter, §17.9 – Verifiering
#[test]
fn pre_voice_post_share_one_table_across_tracks_and_retriggers() {
    let p = project();
    let mut frames = Vec::new();
    export::compile_with_reference(
        &p,
        |id, keep| build(&p, id, keep),
        Some(&mut |f| frames.push(f)),
    )
    .unwrap();
    assert_eq!(frames, EXPECTED);
}

// SPEC.md §17.3 – Sidoeffekter, §17.9 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn native_players_reset_project_memory_and_preserve_shared_state_in_both_precisions() {
    let p = project();
    for precision in [export::Precision::Float32, export::Precision::Extended] {
        let candidates = export::compile_candidates_with_precision(
            &p,
            |id, keep| build(&p, id, keep),
            precision,
        )
        .unwrap();
        for candidate in candidates {
            assert_eq!(win32::render(&candidate.source), EXPECTED);
        }
    }
}

// SPEC.md §17.3 – Sidoeffekter
#[test]
fn nested_compound_updates_preserve_the_outer_array_index() {
    let graph = || {
        let mut g = Graph::default();
        g.add_project(
            "global int i; global float a[4]; fn f(){a[i+2]+=2;return 3;}",
            "audioout l,r; a[i+1]+=f(); l=a[1];r=a[2];",
        )
        .unwrap();
        g
    };
    let vm = graph().compile(48000).unwrap();
    let mut voice = vm.voice();
    let stack = Patch::compile_song_graph(graph(), 48000, &[], false).unwrap();
    let mut player = stack.voice();
    let mut frame = Frame::default();
    for expected in [[3., 2.], [6., 4.]] {
        assert_eq!(voice.process(&mut frame).audio, expected);
        assert_eq!(player.process(&mut frame), expected);
    }
}
