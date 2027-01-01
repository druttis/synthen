//! SPEC.md §122 – Variabla heltalsloopar i DSP
use synthen::{
    cell::Cell,
    export::{Precision, compile_countdown},
    project::{MASTER, Project, Track},
    random::Random,
    stack::Patch,
    vm::{Frame, Graph},
};

#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

const SHARED: &str = "param u8 count; int sum; audioout l,r;
    for i in 0..count { sum += 1; }
    l=sum; r=sum;";

// SPEC.md §6 – DSP-språk, §122 – Variabla heltalsloopar i DSP
const DRAWS: &str = "audioout l,r;
    for i in int(random()*8)..int(random()*8) step int(random()*8) { l+=i+10; }
    r=random();";

fn expected_draws() -> [[f32; 2]; 8] {
    let mut random = Random::new(1);
    std::array::from_fn(|_| {
        let mut i = (random.sample() * 8.) as i32;
        let end = (random.sample() * 8.) as i32;
        let step = (random.sample() * 8.) as i32;
        let mut sum = 0;
        while (step > 0 && i < end) || (step < 0 && i > end) {
            sum += i + 10;
            i += step;
        }
        [sum as f32, random.sample()]
    })
}

// Each pair gives the two outputs on every sample.
const CASES: &[(&str, [f32; 2])] = &[
    (
        "int a; int b; int step; audioout l,r;
        a=-2; b=6; step=3;
        for i in a..b step step { l+=i; a=0; b=0; step=0; }
        a=6; b=-2; step=-3;
        for i in a..b step step { r+=i; a=0; b=0; step=0; }",
        [3., 9.],
    ),
    (
        "int step; int end; audioout l,r;
        l=1; for i in 5..0 step step { l+=1; }
        for i in 0..5 step step { l+=1; }
        end=5000; for i in 0..end { r+=1; }",
        [1., 4096.],
    ),
    (
        "int stride=3; audioout l,r;
        for i in 2147483645..2147483647 step stride { l+=1; }
        for i in -2147483646..(-2147483647-1) step -stride { r+=1; }",
        [1., 1.],
    ),
    (
        "int start=16777217; audioout l,r;
        for i in start..16777220 { l+=(i-16777216); }
        for i in 16777221..16777216 step -2 { r+=(i-16777216); }",
        [6., 9.],
    ),
    (
        "int n=3; audioout l,r;
        for i in 0..4 { for j in 0..i { l+=1; } }
        for i in 0..n { for j in 1..4 { r+=i+j; } }",
        [6., 27.],
    ),
    (
        "param u8 n range 0,4 default 4; int terms[4]; audioout l,r;
        for i in 0..n {
            terms[i]=i;
            for j in 0..i { l+=terms[j]; }
            r+=1;
        }",
        [4., 4.],
    ),
];

#[test]
fn each_range_operand_draws_once_in_order_even_on_empty_ranges() {
    let patch = Patch::compile_node(DRAWS, 8).unwrap();
    let mut voice = patch.voice_with_seed(1);
    for frame in expected_draws() {
        assert_eq!(voice.process(&mut Frame::default()), frame);
    }
}

#[test]
fn stack_ranges_preserve_integer_values_and_saved_operands() {
    for &(source, expected) in CASES {
        let patch = Patch::compile_node(source, 8).unwrap();
        let mut voice = patch.voice();
        for _ in 0..8 {
            assert_eq!(voice.process(&mut Frame::default()), expected, "{source}");
        }
    }
    let patch = Patch::compile_node(SHARED, 8).unwrap();
    let mut voice = patch.voice();
    for (count, sum) in [(2., 2.), (0., 2.), (255., 257.), (1., 258.)] {
        voice.set_input("count", count).unwrap();
        assert_eq!(voice.process(&mut Frame::default()), [sum; 2]);
    }
}

fn compile(source: &str, counts: &[u8], precision: Precision) -> String {
    let mut p = Project::new(8, 60, 1, 1).unwrap();
    p.set_voice_management(false);
    for _ in 0..counts.len().max(1) {
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
    }
    let pattern = p.add_pattern(Default::default());
    for i in 0..counts.len().max(1) {
        *p.cell_mut(pattern, i, 0).unwrap() = Cell::note(49, 128).unwrap();
    }
    p.append(pattern).unwrap();
    let (_, _, programs) = compile_countdown(
        &p,
        |i, keep| {
            let mut graph = Graph::default();
            let node = graph.add_named(source, "Sum")?;
            let control = counts.get(i).map(|&n| (node, "count", n as f32));
            Patch::compile_song_graph(graph, 8, control.as_slice(), keep)?
                .with_type_ids(&[Some("common".into())])
        },
        |_| false,
        precision,
        None,
    )
    .unwrap();
    programs
        .into_iter()
        .find(|(name, _)| *name == "dec-inline-ret")
        .unwrap()
        .1
        .render()
}

#[test]
fn shared_positive_counts_use_one_short_next() {
    for (counts, short) in [([1, 255], true), ([0, 8], false)] {
        let asm = compile(SHARED, &counts, Precision::Extended);
        assert_eq!(asm.matches("CODE_SUM_node:").count(), 1);
        let body = asm
            .split_once("CODE_SUM_node:")
            .unwrap()
            .1
            .split_once("CODE_SUM_skip:")
            .unwrap()
            .0;
        assert_eq!(body.contains("jb .at"), short, "{body}");
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn win32_ranges_and_shared_guards() {
    for precision in [Precision::Extended, Precision::Float32] {
        let asm = compile(DRAWS, &[], precision);
        assert_eq!(win32::render(&asm), expected_draws());
        for &(source, expected) in CASES {
            let asm = compile(source, &[], precision);
            assert_eq!(win32::render(&asm), [expected; 8], "{source}");
        }
        for counts in [[1, 255], [0, 8]] {
            let asm = compile(SHARED, &counts, precision);
            let step = counts[0] as f32 + counts[1] as f32;
            let expected: [_; 8] = std::array::from_fn(|i| [step * (i + 1) as f32; 2]);
            assert_eq!(win32::render(&asm), expected, "{counts:?}");
        }
    }
}

// SPEC.md §124 – Längre registerlivslängder i skriptad DSP
const LIVE: &str = "param u8 count; float history[2]; float x; int positions[2];
    int limit; int pos; int next; audioout l,r;
    x += 1;
    limit = count;
    for k in 0..2 {
        pos = positions[k];
        if pos >= limit { pos = 0; }
        next = pos + 1;
        if next >= limit { next -= limit; }
        if next < pos { r += 1; }
        positions[k] = pos + 1;
        history[k] = history[k] + x;
        l = x*x + history[k]*x;
    }";

#[test]
fn shared_index_keeps_the_stored_value_live() {
    let asm = compile(LIVE, &[2, 3], Precision::Extended);
    let body = asm
        .split_once("CODE_SUM_node:")
        .unwrap()
        .1
        .split_once("CODE_SUM_skip:")
        .unwrap()
        .0;
    assert!(body.contains("fst dword [edi+eax*4+"), "{body}");
    assert!(body.contains("sub eax, ["), "{body}");
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn repeated_array_updates_preserve_both_instances_across_samples() {
    let expected: [_; 8] = std::array::from_fn(|i| {
        let n = (i + 1) as f32;
        let history = n * (n + 1.) / 2.;
        [
            2. * (n * n + history * n),
            2. * (f32::from((i + 1) % 2 == 0) + f32::from((i + 1) % 3 == 0)),
        ]
    });
    for precision in [Precision::Extended, Precision::Float32] {
        let asm = compile(LIVE, &[2, 3], precision);
        assert_eq!(win32::render(&asm), expected);
    }
}
