//! SPEC.md §110 – Transport och låtkonstanter
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;
use synthen::{
    cell::Cell,
    export,
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};
fn song() -> Project {
    let mut p = Project::new(31, 60, 4, 2).unwrap();
    p.set_voice_management(false);
    let patch = p.add_patch("Clock");
    p.add_track(Track {
        patch,
        destination: MASTER,
        label: Default::default(),
    })
    .unwrap();
    let a = p.add_pattern(Default::default());
    let b = p.add_pattern(Default::default());
    *p.cell_mut(b, 0, 0).unwrap() = Cell::note(58, 128).unwrap();
    for id in [b, a, b] {
        p.append(id).unwrap();
    }
    p
}
fn build(_: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    g.add("audioout l,r; l=RPB+SONGLEN+PATLEN+LINELEN+SAMPLELEN+$sample+$songpos*10+$pat*100+$patpos*1000+$line*10000; r=$time+$rowphase+$beat+$progress;")?;
    Patch::compile_song_graph(g, 31, &[], keep)
}
fn check(frames: &[[f32; 2]]) {
    assert_eq!(frames.len(), 46);
    for line in 0..6 {
        let start = line * 31 / 4;
        let end = (line + 1) * 31 / 4;
        for i in start..end {
            let phase = (i - start) as f32 / (end - start) as f32;
            let l = 4
                + 3
                + 2
                + 6
                + 46
                + i
                + line / 2 * 10
                + [1, 0, 1][line / 2] * 100
                + line % 2 * 1000
                + line * 10000;
            let r = i as f32 / 31. + phase + (line as f32 + phase) / 4. + i as f32 / 45.;
            assert_eq!(frames[i][0], l as f32, "sample {i}");
            assert!(
                (frames[i][1] - r).abs() < 0.00001,
                "sample {i}: {:?} expected {r}",
                frames[i]
            );
        }
    }
}
#[test]
fn transport_reference() {
    let mut frames = vec![];
    export::compile_with_reference(&song(), build, Some(&mut |f| frames.push(f))).unwrap();
    check(&frames);
}
#[cfg(windows)]
#[test]
#[ignore = "Requires NASM and Windows SDK"]
fn transport_native() {
    let p = song();
    let asm = export::compile_with_reference(&p, build, None).unwrap();
    check(&win32::render(&asm.source));
    let (_, _, programs) =
        export::compile_countdown(&p, build, |_| false, export::Precision::Extended, None).unwrap();
    assert!(!programs.is_empty());
    for (_, program) in programs {
        check(&win32::render(&program.render()));
    }
}
