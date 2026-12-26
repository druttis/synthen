use std::{fs, io, process::Command};
use synthen::{
    cell::Cell,
    export::{self, SongAsm},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

fn song(feedback: bool) -> Project {
    let mut p = Project::new(48000, 125, 4, 1).unwrap();
    let instrument = p.add_patch("Instrument");
    let fx = p.add_patch("Stereo");
    p.add_patch("Unused");
    let a = p.add_lane();
    let b = p.add_lane();
    p.configure_lane(a, Some(fx), Some(if feedback { b } else { MASTER }))
        .unwrap();
    p.configure_lane(b, Some(fx), Some(a)).unwrap();
    p.configure_lane(MASTER, Some(fx), None).unwrap();
    for destination in [b, a] {
        p.add_track(Track {
            patch: instrument,
            destination,
            label: Default::default(),
        })
        .unwrap();
    }
    let id = p.add_pattern(Default::default());
    for track in 0..2 {
        *p.cell_mut(id, track, 0).unwrap() = Cell::note(58, 64).unwrap();
    }
    p.append(id).unwrap();
    p
}

fn patch(source: &str, keep_random: bool) -> Result<Patch, String> {
    let mut graph = Graph::default();
    graph.add(source)?;
    Patch::compile_song_graph(graph, 48000, &[], keep_random)
}

fn compile(project: &Project, sources: [&str; 2]) -> SongAsm {
    export::compile(project, |id, keep| patch(sources[id], keep)).unwrap()
}

// SPEC.md §7 – NASM-data för en låt, §2 – Två patternpooler vid export
#[test]
fn referenced_instruments_alone_decide_velocity_storage() {
    let p = song(false);
    let fx = "vin v; audioout l,r; l=v; r=v;";
    let plain = ["nin n; audioout l,r; l=n/120.0; r=l;", fx];
    let asm = compile(&p, plain).source;
    assert_eq!(asm, compile(&p, plain).source);
    assert!(asm.contains("%define OP_VELOCITY "));
    assert!(asm.contains("note_pattern_pool:"));
    assert!(!asm.contains("full_pattern_pool:"));
    assert!(!asm.contains("delayed_lanes:"));
    let with_velocity = compile(&p, ["vin v; audioout l,r; l=v; r=v;", fx]).source;
    assert!(!with_velocity.contains("note_pattern_pool:"));
    assert!(with_velocity.contains("full_pattern_pool:"));
}

// SPEC.md §7 – Återanvändning av DSP-kod
#[test]
fn same_code_different_initial_state() {
    let asm = compile(
        &song(false),
        [
            "float x=0.25; audioout l,r; x=x*0.5; l=x; r=x;",
            "float y=0.75; audioout l,r; y=y*0.5; l=y; r=y;",
        ],
    )
    .source;
    assert!(asm.contains("%define NUM_PATCHES 1\n"));
    assert_eq!(asm.matches("patch_0 - patches_data").count(), 5);
    assert_eq!(asm.matches("meta_0 - patch_metadata").count(), 2);
    assert_eq!(asm.matches("meta_1 - patch_metadata").count(), 3);
    assert!(!asm.contains("%define OP_CALL "));
}

// SPEC.md §7 – Återanvändning av DSP-kod
#[test]
fn large_nodes_share_across_patches_only_when_constants_match() {
    let body = "x=x*0.99+random();".repeat(32);
    let a = format!("out v; float x; {body} v=x;");
    let b = format!("out v; float x; {body} v=x; // renamed");
    let render = |source: &str| {
        export::compile(&song(false), |id, keep| {
            let mut graph = Graph::default();
            let node = graph.add(if id == 0 { &a } else { source })?;
            let out = graph.add(if id == 0 {
                "in y; audioout l,r; l=y; r=0;"
            } else {
                "in y; audioout l,r; l=0; r=y;"
            })?;
            graph.connect(node, "v", out, "y")?;
            Patch::compile_song_graph(graph, 48000, &[], keep)
        })
        .unwrap()
        .source
    };
    let shared = render(&b);
    assert!(shared.contains("%define OP_CALL "));
    assert_eq!(shared.matches("routine_0:").count(), 1);
    assert!(!render(&b.replace("0.99", "0.75")).contains("%define OP_CALL "));
}

// Return the raw bytes of the requested section in a Win32 COFF object.
fn section<'a>(object: &'a [u8], name: &[u8]) -> &'a [u8] {
    assert_eq!(&object[..2], &0x14cu16.to_le_bytes());
    let count = u16::from_le_bytes(object[2..4].try_into().unwrap()) as usize;
    let headers = &object[20..20 + 40 * count];
    let header = headers
        .as_chunks::<40>()
        .0
        .iter()
        .find(|h| h.starts_with(name))
        .unwrap();
    let len = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
    let start = u32::from_le_bytes(header[20..24].try_into().unwrap()) as usize;
    &object[start..start + len]
}

// SPEC.md §7 – NASM-data för en låt, Gemensam patchström och sektioner
#[test]
fn nasm_resolves_shared_offsets_destinations_and_delayed_edges() {
    // Both patches exceed 255 bytes, forcing a word reference regardless
    // of which one is placed first. Each contains zero-valued operands.
    let inst = format!(
        "nin n; audioout l,r; state x=0.25; x+=n; {} r=l+random()*0.0;",
        "l+=x*0.001;".repeat(48)
    );
    let fx = format!(
        "audioin a,b; audioout l,r; {} r=b+random();",
        "l+=a*0.01;".repeat(48)
    );
    let sources = [inst.as_str(), fx.as_str()];
    // The muted draw in the instrument affects the audible FX draw.
    let patches = sources.map(|s| patch(s, true).unwrap());
    assert!(patches.iter().all(|p| p.bytes().len() > 255));
    for feedback in [false, true] {
        let mut src = compile(&song(feedback), sources).source;
        // Ask NASM to measure the labels instead of inferring offsets from
        // textual directives or looking for END bytes inside operands.
        src.push_str(
            "\nsection .verify\n\
            dd sequences - sections, note_pattern_pool - sections\n\
            dd section_metadata - sections, patch_metadata - sections\n\
            dd patches_data - sections, patches_end - sections\n",
        );
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("song.asm"), src).unwrap();
        let result = Command::new("nasm")
            .current_dir(dir.path())
            .args(["-Werror", "-f", "win32", "song.asm", "-o", "song.obj"])
            .output();
        let result = match result {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                eprintln!("NASM unavailable, skipping Win32 assembly");
                return;
            }
            other => other.unwrap(),
        };
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let object = fs::read(dir.path().join("song.obj")).unwrap();
        let data = section(&object, b".data");
        let offsets = section(&object, b".verify")
            .as_chunks::<4>()
            .0
            .iter()
            .map(|a| u32::from_le_bytes(*a) as usize)
            .collect::<Vec<_>>();
        let &[seq, notes, refs, meta, code, end] = offsets.as_slice() else {
            panic!("missing offsets");
        };
        assert_eq!(&data[seq..notes], &[0, 0]);
        assert_eq!(&data[notes..refs], &[58]);
        assert_eq!(
            end - code,
            patches.iter().map(|p| p.bytes().len()).sum::<usize>()
        );
        // In the cycle, lane 2 sends to lane 1 one sample later. Without
        // feedback, lane 2 precedes lane 1 and lane 1 feeds Master.
        let destinations = if feedback { [1, 0, 1, 0] } else { [0, 1, 1, 2] };
        assert_eq!(seq, 5 * 3 + usize::from(feedback));
        if feedback {
            assert_eq!(data[seq - 1], 1);
        }
        for i in 0..5 {
            let entry = i * 3;
            let id = usize::from(i >= 2);
            let patch = &patches[id];
            let offset = u16::from_le_bytes(data[entry..entry + 2].try_into().unwrap()) as usize;
            assert_eq!(
                &data[code + offset..code + offset + patch.bytes().len()],
                patch.bytes()
            );
            let init = meta + data[refs + i] as usize;
            assert_eq!(&data[init..init + patch.metadata().len()], patch.metadata());
            if let Some(&dest) = destinations.get(i) {
                assert_eq!(data[entry + 2], dest);
            }
        }
    }
}
