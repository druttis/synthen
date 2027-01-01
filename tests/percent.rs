//! SPEC.md §75.1 – Exakta byteoperander, §75.2 – Gemensam avkodning och urval,
//! §75.3 – Verifiering
#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

use synthen::{
    cell::Cell,
    export::{self, Precision, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

const CASES: [(&str, usize); 2] = [("small", 16), ("large", 48)];
const UNIT: &str = r#"
    param f32 a range -1, 1;
    param f32 b range -1, 1;
    param f32 c;
    param f32 d;
    param f32 fine;
    nparam legacy "Legacy" [-1, 1];
    vin v;
    float phase;
    audioout l,r;
    phase = fract(phase + v * 0.03125);
    l = (a * phase + c * v + legacy * phase) * 0.0078125;
    r = (b * phase + d * v + fine * phase) * 0.0078125;
"#;

// Together the two projects cover all 201 hundredths. The last fine value
// differs by one ULP from a valid hundredth, disqualifying that column.
fn controls(id: usize, tracks: usize) -> [f32; 6] {
    let i = (id * 17 % tracks) as i32;
    let raw = if tracks == 48 {
        [i - 100, i - 52, i, 95 - i]
    } else {
        [i - 4, 9 - i, 100 - i, 3 * i + 1]
    };
    let [a, b, c, d] = raw.map(|x| x as f32 / 100.);
    let fine = (i + 19) as f32 / 100.;
    let fine = if id + 1 == tracks {
        fine.next_up()
    } else {
        fine
    };
    [a, b, c, d, fine, (i - 21) as f32 / 128.]
}

fn project(tracks: usize, precision: Precision) -> SongAsm {
    let mut p = Project::new(48000, 125, 4, 1).unwrap();
    p.set_voice_management(false);
    let pattern = p.add_pattern(Default::default());
    for id in 0..tracks {
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
        *p.cell_mut(pattern, id, 0).unwrap() = Cell::note(49, 64 + id as u8).unwrap();
    }
    p.append(pattern).unwrap();
    export::compile_scoped(
        &p,
        |id, keep| {
            let mut graph = Graph::default();
            let node = graph.add_named(UNIT, "Probe")?;
            let values = controls(id, tracks);
            let fields = ["a", "b", "c", "d", "fine", "legacy"];
            let inputs: [_; 6] = std::array::from_fn(|i| (node, fields[i], values[i]));
            Patch::compile_song_graph(graph, p.sample_rate(), &inputs, keep)
        },
        precision,
        |_| false,
    )
    .unwrap()
}

fn candidate(song: &SongAsm) -> Option<String> {
    let mut variants = song
        .dsp_variants(false, &false.into())
        .unwrap()
        .into_iter()
        .filter(|(name, _)| name == "dsp-percent");
    let result = variants.next().map(|(_, source)| source);
    assert!(variants.next().is_none());
    result
}

fn patch_bytes(asm: &str) -> usize {
    asm.lines()
        .find_map(|s| s.strip_prefix("; patch-bytes: "))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn only_the_four_exact_columns_shrink() {
    let mut seen = [false; 201];
    for (_, tracks) in CASES {
        for id in 0..tracks {
            for value in &controls(id, tracks)[..4] {
                seen[((value * 100.).round() as i32 + 100) as usize] = true;
            }
        }
        let song = project(tracks, Precision::Float32);
        let packed = candidate(&song).expect("profitable hundredths");
        assert!(!song.source.contains("percent_table"));
        assert_eq!(packed.matches("percent_table:").count(), 1);
        assert_eq!(
            patch_bytes(&song.source) - patch_bytes(&packed),
            4 * 3 * tracks
        );
        for asm in [&song.source, &packed] {
            assert_eq!(asm.matches("%define OP_PROBE OP_NODE_").count(), 1);
            assert_eq!(asm.matches("    syn_normalized ").count(), 1);
        }
    }
    assert!(seen.into_iter().all(|v| v));
}

#[test]
fn tiny_and_extended_exports_do_not_add_a_table() {
    for song in [
        project(2, Precision::Float32),
        project(16, Precision::Extended),
    ] {
        assert!(!song.source.contains("percent_table"));
        assert!(candidate(&song).is_none());
    }
}

#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
fn full_stereo_stream_is_bit_identical() {
    for (name, tracks) in CASES {
        let song = project(tracks, Precision::Float32);
        let packed = candidate(&song).unwrap();
        let reference = win32::render(&song.source);
        let actual = win32::render(&packed);
        assert!(reference.iter().any(|[l, r]| l != r));
        assert!(reference.windows(2).any(|pair| pair[0] != pair[1]));
        assert_eq!(actual.len(), reference.len());
        for (i, (frame, expected)) in actual.into_iter().zip(reference).enumerate() {
            assert!(expected.into_iter().all(f32::is_finite));
            assert_eq!(
                frame.map(f32::to_bits),
                expected.map(f32::to_bits),
                "{name} sample {i}"
            );
        }
        if let Some(dir) = std::env::var_os("SYNTHEN_PERCENT_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            for (variant, asm) in [("base", song.source), ("percent", packed)] {
                std::fs::write(dir.join(format!("{name}-{variant}.asm")), asm).unwrap();
            }
        }
    }
}
