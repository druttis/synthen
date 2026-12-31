//! SPEC.md §105 – Registeråteranvändning för heltal och index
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
param i8 step range -2, 3;
float buf[4];
int a=-5;
int b=2;
int c;
out v;
c=a+b;
if c<b {v=1;} else {v=-1;}
a=c;
for i in 0..4 {
    buf[i]=buf[i]*2+step;
    v+=buf[i];
}
";
const STEPS: &[i8] = &[-1, 3];
fn compile() -> Vec<(String, String)> {
    let choices = STEPS;
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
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
            let unit = g.add_named(SCRIPT, "Window")?;
            let sink = g.add_named("in x; audioout l,r; l=x; r=x;", "Sink")?;
            g.connect(unit, "v", sink, "x")?;
            Patch::compile_song_graph(g, 8, &[(unit, "step", choices[i] as f32)], keep)?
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

#[test]
fn same_index_is_reused_for_a_read_modify_write() {
    let (_, asm) = compile()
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
    assert!(body.contains("], eax\n    cmp eax,"), "{body}");
    assert!(!body.contains(".miss"), "{body}");
    assert!(!body.contains("fistp dword [ebx]"), "{body}");
    let update = body
        .split_once("fld dword [edi+eax*4")
        .unwrap()
        .1
        .split_once("fstp dword [edi+eax*4")
        .unwrap()
        .0;
    assert!(!update.contains("mov eax,"), "{body}");
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_instances_update_all_cells_and_observe_the_new_integer() {
    let expected: [[f32; 2]; 8] = std::array::from_fn(|i| {
        let n = i as i32 + 1;
        let sign = if -5 + 2 * n < 2 { 1 } else { -1 };
        let sum = STEPS
            .iter()
            .map(|&step| sign + 4 * ((1 << n) - 1) * i32::from(step))
            .sum::<i32>();
        [sum as f32; 2]
    });
    for (name, asm) in compile() {
        assert_eq!(win32::render(&asm), expected, "{name}");
    }
}
