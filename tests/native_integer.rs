//! SPEC.md §103 – Direkt heltalskod i skriptnoder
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
param u8 limit;
int a=2147483647;
int b=3;
out v;
for i in 0..5 {
    if i < int(limit) {
        a = a + b;
        b = b - i;
        a = a * b;
    }
}
if a < b { v = -1; } else { v = 1; }
";
const LIMITS: &[u8] = &[1, 3, 4];
fn compile() -> Vec<(String, String)> {
    compile_with("", SCRIPT)
}

fn compile_with(project: &str, script: &str) -> Vec<(String, String)> {
    let choices = LIMITS;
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
            let unit = g.add_named_project(project, script, "Counter")?;
            let sink = g.add_named("in x; audioout l,r; l=x; r=x;", "Sink")?;
            g.connect(unit, "v", sink, "x")?;
            Patch::compile_song_graph(g, 8, &[(unit, "limit", choices[i] as f32)], keep)?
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

// SPEC.md §114 – Storleksgranskning och onödig exportkod
fn project_counter() -> Vec<(String, String)> {
    compile_with(
        "global int state = 2147483647;",
        "param u8 limit; out v; state=state*16007; state=state-int(limit);
         if state<0 {v=-1;} else {v=1;}",
    )
}

// SPEC.md §114 – Storleksgranskning och onödig exportkod
#[test]
fn shared_project_multiplier_uses_wrapping_integer_code() {
    let (_, asm) = project_counter()
        .into_iter()
        .find(|x| x.0 == "dec-inline-ret")
        .unwrap();
    let body = asm
        .split_once("CODE_COUNTER_node:")
        .unwrap()
        .1
        .split_once("CODE_COUNTER_skip:")
        .unwrap()
        .0;
    assert!(
        body.contains("imul eax,") && body.contains("project_data"),
        "{body}"
    );
    assert!(!body.contains("fmulp"), "{body}");
}

// SPEC.md §114 – Storleksgranskning och onödig exportkod
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn project_writes_are_visible_to_later_instances_and_samples() {
    let mut state = i32::MAX;
    let expected: [[f32; 2]; 8] = std::array::from_fn(|_| {
        let mut sum = 0.;
        for &limit in LIMITS {
            state = state.wrapping_mul(16007).wrapping_sub(i32::from(limit));
            sum += if state < 0 { -1. } else { 1. };
        }
        [sum; 2]
    });
    for (name, asm) in project_counter() {
        assert_eq!(win32::render(&asm), expected, "{name}");
    }
}
#[test]
fn shared_integer_loop_uses_native_arithmetic_and_signed_branches() {
    let (_, asm) = compile()
        .into_iter()
        .find(|x| x.0 == "dec-inline-ret")
        .unwrap();
    assert_eq!(asm.matches("CODE_COUNTER_node:").count(), 1);
    let body = asm
        .split_once("CODE_COUNTER_node:")
        .unwrap()
        .1
        .split_once("CODE_COUNTER_skip:")
        .unwrap()
        .0;
    for op in ["add ", "sub ", "imul ", "cmp "] {
        assert!(body.contains(op), "{body}");
    }
    assert!(body.contains("jl") || body.contains("jg"), "{body}");
    assert!(!body.contains("fild") && !body.contains("fist"), "{body}");
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn shared_instances_wrap_and_compare_signed_across_dispatch_layouts() {
    let mut states = [(i32::MAX, 3i32); LIMITS.len()];
    let expected: [[f32; 2]; 8] = std::array::from_fn(|_| {
        let mut sum = 0.;
        for ((a, b), &limit) in states.iter_mut().zip(LIMITS) {
            for i in 0..i32::from(limit) {
                *a = a.wrapping_add(*b);
                *b = b.wrapping_sub(i);
                *a = a.wrapping_mul(*b);
            }
            sum += if *a < *b { -1. } else { 1. };
        }
        [sum; 2]
    });
    for (name, asm) in compile() {
        assert_eq!(win32::render(&asm), expected, "{name}");
    }
}

// SPEC.md §117 – Kompakt fältordning och heltalsvägar i DSP
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn integer_array_successor_wraps_and_keeps_later_reads_live() {
    let source = "
        param u8 limit;
        int previous=2147483647;
        int memory[4];
        out v;
        v=0;
        for i in 0..4 {
            memory[i]=previous+1;
            if memory[i]<0 { v+=limit; }
        }
        previous=memory[1];";
    let mut optimized = false;
    for (name, asm) in compile_with("", source) {
        optimized |= asm.contains("inc ecx\n    mov [edi+eax*4+");
        assert_eq!(win32::render(&asm), [[32.; 2]; 8], "{name}");
    }
    assert!(optimized);
}
