use synthen::{
    project::Project,
    random::PlayerState,
    vm::{Frame, Graph},
};

// SPEC.md §17.1 – Projektkod, §17.6 – Project DSP-editor
#[test]
fn project_code_round_trips_and_invalid_edits_are_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.json");
    let mut project = Project::new(48000, 120, 4, 16).unwrap();
    project.save(&path).unwrap();
    let legacy = std::fs::read_to_string(&path).unwrap();
    assert!(!legacy.contains("project_code"));
    assert_eq!(Project::open(&path).unwrap().project_code(), "");
    let code = "global int serial = 7; fn draw() { serial += 1; return float(serial); }";
    project.set_project_code(code.into()).unwrap();
    assert!(
        project
            .set_project_code("fn draw() { return draw(); }".into())
            .is_err()
    );
    assert_eq!(project.project_code(), code);
    project.save(&path).unwrap();
    assert_eq!(Project::open(&path).unwrap().project_code(), code);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    saved["project"]["project_code"] = "global float tooBig[1025];".into();
    std::fs::write(&path, saved.to_string()).unwrap();
    assert!(Project::open(&path).is_err());
}

// SPEC.md §17.2 – Projektminne, §17.3 – Sidoeffekter, §17.5 – Ersättning
#[test]
fn stages_share_one_bank_but_players_and_new_layouts_do_not() {
    let code = "global float buf[4]; global int counter = 42;
        fn random() { counter += 1; return float(counter); }";
    let stage = |source| {
        let mut graph = Graph::default();
        graph.add_project(code, source).unwrap();
        graph.compile(48000).unwrap().voice().into_shared()
    };
    let mut pre = stage("nin pitch; buf[0]=random(); buf[int(pitch)-1]=99; buf[int(pitch)+4]=100;");
    let mut voice = stage("buf[1]=buf[0]+random();");
    let mut post = stage(
        "nin pitch; audioout l,r; l=buf[1]+buf[int(pitch)-1]+buf[int(pitch)+4]; r=float(counter);",
    );
    let mut a = PlayerState::new(1);
    let mut b = PlayerState::new(1);
    let mut f = Frame::default();
    for expected in [[87., 44.], [91., 46.]] {
        pre.process_with_random(&mut f, &mut a);
        f.trigger = true;
        f.gate = true;
        voice.process_with_random(&mut f, &mut a);
        assert_eq!(post.process_with_random(&mut f, &mut a).audio, expected);
        assert_eq!(post.process_with_random(&mut f, &mut b).audio, [0., 42.]);
    }
    a.reset_project();
    assert_eq!(post.process_with_random(&mut f, &mut a).audio, [0., 42.]);
}

// SPEC.md §17.7 – Gemensam optimering, §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn signed_zero_in_a_project_word_is_observable_in_other_nodes() {
    let code = "global float x;";
    let graph = || {
        let mut graph = Graph::default();
        graph.add_project(code, "x=random()*0.0;").unwrap();
        graph
            .add_project(code, "audioout l,r; if 1.0/x<0 { l=1; } r=l;")
            .unwrap();
        graph
    };
    let patch = graph().compile(48000).unwrap();
    let mut vm = patch.voice_with_seed(1);
    let frozen = synthen::stack::Patch::compile_song_graph(graph(), 48000, &[], false).unwrap();
    let mut stack = frozen.voice_with_seed(1);
    for expected in [0., 1., 1., 0.] {
        assert_eq!(vm.process(&mut Frame::default()).audio, [expected; 2]);
        assert_eq!(stack.process(&mut Frame::default()), [expected; 2]);
    }
}
