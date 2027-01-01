//! SPEC.md §104 – Intervallanalys för arrayindex
use synthen::{
    cell::Cell,
    export::{Precision, compile_countdown},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;
const SCRIPT: &str = "
param i8 shift range -2, 3;
float buf[5];
out v;
v=0;
for i in 0..4 {
    buf[i]=float(i+1);
    buf[i+int(shift)]=float(i+10);
    v+=buf[i+int(shift)]+buf[i];
}
";
fn compile(choices: &[i8]) -> Vec<(String, String)> {
    compile_with(choices, "", SCRIPT)
}

fn compile_with(choices: &[i8], project: &str, script: &str) -> Vec<(String, String)> {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    p.set_project_code(project.into()).unwrap();
    for _ in choices {
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..choices.len() {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    let (_, _, programs) = compile_countdown(
        &p,
        |i, keep| {
            let mut g = Graph::default();
            let unit = g.add_named_project(project, script, "Window")?;
            let sink = g.add_named("in x; audioout l,r; l=x; r=x;", "Sink")?;
            g.connect(unit, "v", sink, "x")?;
            Patch::compile_song_graph(g, 8, &[(unit, "shift", choices[i] as f32)], keep)?
                .with_type_ids(&[Some("common".into()), Some("output".into())])
        },
        |_| false,
        Precision::Extended,
        None,
    )
    .unwrap();
    programs
        .into_iter()
        .map(|(n, p)| (n.to_owned(), p.render()))
        .collect()
}

// SPEC.md §120 – Kompakt kod för loopar och vågformer
const GUARDED: &str = "
param i8 shift;
int value;
int cap;
out v;
v=0;
for i in 0..4 {
    if i < 5 - int(shift) {
        value=times[int(shift)+i];
        cap=12;
        if int(shift)==4 { cap=8; }
        if value>0 && value<=cap { v+=float(value); }
    }
}
";

fn guarded(choices: &[i8], values: &str, script: &str) -> Vec<(String, String)> {
    compile_with(
        choices,
        &format!("const uint16 times[] = {{{values}}};"),
        script,
    )
}

#[test]
fn guarded_table_requires_valid_indices_and_values_in_all_calls() {
    for (choices, values, index, range) in [
        (&[1, 4][..], "0,12,1,7,8", false, false),
        (&[1, 4], "0,12,1,7,9", false, true),
        (&[1, 4], "0,12,0,7,8", false, true),
        (&[1, 4], "0,12,1,7", true, true),
        (&[-1, 4], "0,12,1,7,8", true, true),
    ] {
        let (_, asm) = guarded(choices, values, GUARDED)
            .into_iter()
            .find(|x| x.0 == "dec-inline-ret")
            .unwrap();
        let body = asm
            .split_once("CODE_WINDOW_node:")
            .unwrap()
            .1
            .split_once("CODE_WINDOW_skip:")
            .unwrap()
            .0;
        assert!(body.contains("project_u16_"), "{body}");
        assert_eq!(body.contains(".miss"), index, "{body}");
        assert_eq!(body.contains("jle .at"), range, "{body}");
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn guarded_table_and_observable_bounds_render_correctly() {
    for (values, script, sum) in [
        ("0,12,1,7,8", GUARDED, 36.0),
        ("0,12,1,7,9", GUARDED, 29.0),
        ("0,12,1,7", GUARDED, 20.0),
        ("0,12,1,7,8", &format!("{GUARDED} v+=float(cap);"), 56.0),
    ] {
        for (name, asm) in guarded(&[1, 4], values, script) {
            assert_eq!(win32::render(&asm), [[sum; 2]; 8], "{name} {values}");
        }
    }
}

#[test]
fn each_access_must_be_safe_for_every_instance() {
    for (choices, guards) in [(&[0, 1][..], 0), (&[0, -1][..], 2), (&[1, 2][..], 2)] {
        let (_, asm) = compile(choices)
            .into_iter()
            .find(|x| x.0 == "dec-inline-ret")
            .unwrap();
        assert_eq!(asm.matches("CODE_WINDOW_node:").count(), 1);
        let body = asm
            .split_once("CODE_WINDOW_node:")
            .unwrap()
            .1
            .split_once("CODE_WINDOW_skip:")
            .unwrap()
            .0;
        assert_eq!(
            body.matches("jae .miss").count(),
            guards,
            "{choices:?} {body}"
        );
        if guards == 0 {
            assert!(!body.contains(".miss"), "{body}");
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn invalid_reads_return_zero_and_invalid_writes_are_discarded() {
    for shifts in [&[0, 1][..], &[0, -1, 1, 2][..]] {
        // A zero shift overwrites the first write. Nonzero shifts leave
        // the current cell intact and can miss the first or last element.
        let mut sum = 0.;
        for &shift in shifts {
            for i in 0..4 {
                let read = if (0..5).contains(&(i + shift)) {
                    i + 10
                } else {
                    0
                };
                let current = if shift == 0 { i + 10 } else { i + 1 };
                sum += f32::from(read + current);
            }
        }
        for (name, asm) in compile(shifts) {
            assert_eq!(win32::render(&asm), [[sum; 2]; 8], "{name} {shifts:?}");
        }
    }
}

// SPEC.md §120 – Kompakt kod för loopar och vågformer
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_wave_branches_reach_the_clamp_on_the_stack() {
    let source = "
        param i8 shift;
        float wave;
        out v;
        if $gate {
            if $trigger { wave=$note+shift; }
            else { wave=shift-$note; }
        } else {
            if $trigger { wave=$note+$gate; }
            else { wave=$velocity+$note; }
        }
        wave=max(-1,min(1,wave));
        v=wave*float(shift);
    ";
    let (_, asm) = compile_with(&[1, 2], "", source)
        .into_iter()
        .find(|x| x.0 == "dec-inline-ret")
        .unwrap();
    let body = asm
        .split_once("CODE_WINDOW_node:")
        .unwrap()
        .1
        .split_once("CODE_WINDOW_skip:")
        .unwrap()
        .0;
    assert!(body.contains("fxch st2"), "{body}");
    let mut expected = [[-3.; 2]; 8];
    expected[0] = [3.; 2];
    assert_eq!(win32::render(&asm), expected);
}

// SPEC.md §121 – Kortare loopar och säkra buffertindex
const BANK: &str = "
param i8 shift;
float buf[4]; int heads[2];
int length; int cap; int base; int pos; int read; float tap;
out v;
v=0;
for k in 0..2 {
    if k<int(shift) {
        length=times[int(shift)+k];
        cap=2;
        base=k*2;
        if int(shift)==1 { cap=4; }
        if length>0 && length<=cap {
            pos=heads[k];
            if pos>=length { pos=0; }
            read=pos-1;
            if read>=length { tap=0; } else { tap=buf[base+read]; }
            v+=tap;
            buf[base+pos]=float(k+1);
            heads[k]=pos+1;
        }
    }
}
";

fn bank(script: &str) -> String {
    let asm = guarded(&[1, 2], "0,2,2,2", script)
        .into_iter()
        .find(|x| x.0 == "dec-inline-ret")
        .unwrap()
        .1;
    asm
}

#[test]
fn each_persistent_head_requires_a_nonnegative_initial_value_and_a_single_writer() {
    for (script, sign, checks) in [
        (BANK.to_string(), true, 0),
        (BANK.replace("heads[2];", "heads[2]=-1;"), true, 1),
        (BANK.replace("v=0;", "v=0; heads[0]=-1;"), true, 1),
        (format!("{BANK} heads[0]=-1;"), true, 1),
        (BANK.replace("pos+1;", "pos-1;"), true, 1),
        (BANK.replace("k*2;", "k*3;"), false, 2),
        (BANK.replace("k*2;", "k*2147483647;"), false, 2),
        (BANK.replace("buf[4];", "buf[3];"), false, 2),
    ] {
        let asm = bank(&script);
        let body = asm
            .split_once("CODE_WINDOW_node:")
            .unwrap()
            .1
            .split_once("CODE_WINDOW_skip:")
            .unwrap()
            .0;
        assert_eq!(body.contains("js .miss"), sign, "{script}\n{body}");
        assert_eq!(
            body.matches("jae .miss").count(),
            checks,
            "{script}\n{body}"
        );
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn negative_offsets_are_checked_after_adding_the_bank_base() {
    // At pos=0, bank 0 reads outside the buffer. Bank 1 reads the last
    // element of bank 0, filled on its second sample. At pos=1 the two
    // instances contribute 1 and (1+2), respectively.
    let asm = bank(BANK);
    assert_eq!(
        win32::render(&asm),
        [0., 4., 1., 4., 1., 4., 1., 4.].map(|v| [v; 2])
    );
    let reset = bank(&BANK.replace("v=0;", "v=0; heads[0]=-1;"));
    assert_eq!(
        win32::render(&reset),
        [0., 2., 0., 2., 0., 2., 0., 2.].map(|v| [v; 2])
    );
}
