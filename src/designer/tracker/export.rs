use super::*;
use std::path::Path;
use synthen::{export::Precision, stack::Patch};

fn compile_patch(
    models: &[Model],
    project: &Project,
    index: usize,
    preserve: bool,
) -> Result<Patch, String> {
    let model = models.get(index).ok_or("Missing instrument")?;
    Patch::compile_song_graph(
        model.graph()?.with_bpm(project.bpm()),
        project.sample_rate(),
        &model.editable_controls(),
        preserve,
    )
}

fn write_asm(
    project: &Project,
    models: &[Model],
    path: &Path,
    precision: Precision,
) -> Result<String, String> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("asm"))
    {
        return Err("Choose an .asm output file".into());
    }
    let song = synthen::export::compile_scoped(
        project,
        |index, preserve| compile_patch(models, project, index, preserve),
        precision,
        |index| models[index].nodes.iter().any(|node| node.global),
    )?;
    save_source(&song, path)
}

fn save_source(song: &synthen::export::SongAsm, path: &Path) -> Result<String, String> {
    Model::write_document(path, song.source.as_bytes())?;
    let warning = if song.stolen {
        "WARNING: voice stolen at 16 / "
    } else {
        ""
    };
    Ok(format!(
        "{warning}Exported {} voices per track to {}",
        song.voices,
        path.display()
    ))
}

pub fn export_cli(flag: &str, args: Vec<String>) -> Result<(), String> {
    let (args, precision) = match args.as_slice() {
        [rest @ .., last] if last == "--extended" => (rest, Precision::Extended),
        args => (args, Precision::Float32),
    };
    let (args, byte_pool) = match (flag, args) {
        ("--export-variants", [rest @ .., last]) if rest.len() >= 2 && last == "--byte-pool" => {
            (rest, true)
        }
        _ => (args, false),
    };
    let (args, outline) = match (flag, args) {
        ("--export-variants", [rest @ .., last]) if last == "--outline" => (rest, true),
        _ => (args, false),
    };
    let (input, output) = match (flag, args) {
        ("--export-asm" | "--export-variants", [song, out]) => (std::path::PathBuf::from(song), out),
        ("--export-demo", [asm]) => {
            let demo = Path::new("demos/songs/song.json");
            (
                if demo.is_file() {
                    demo.to_owned()
                } else {
                    Path::new(env!("CARGO_MANIFEST_DIR")).join(demo)
                },
                asm,
            )
        }
        _ => return Err("Use --export-asm SONG.json song.asm, --export-demo song.asm or --export-variants SONG.json DIR [--outline] [--byte-pool] (optionally followed by --extended)".into()),
    };
    let (project, models) =
        Tracker::load(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    let output = Path::new(output);
    if flag == "--export-variants" {
        let (songs, original) = synthen::export::compile_packing_candidates(
            &project,
            |index, preserve| compile_patch(&models, &project, index, preserve),
            precision,
            |index| models[index].nodes.iter().any(|node| node.global),
        )?;
        std::fs::create_dir_all(output).map_err(|e| format!("{}: {e}", output.display()))?;
        let bases = ["specialized", "shared", "hybrid", "compact"]
            .into_iter()
            .zip(songs)
            .chain(original.map(|song| ("compact-original", song)));
        let mut seen = std::collections::BTreeSet::new();
        let mut packed = std::collections::BTreeSet::new();
        let mut save_bytes = |name: &str, song: &synthen::export::SongAsm| -> Result<(), String> {
            if !byte_pool {
                return Ok(());
            }
            for (suffix, candidate) in [
                ("byte", song.byte_pool()),
                ("bss-byte", song.byte_pool_bss()),
            ] {
                let Some(candidate) = candidate else {
                    continue;
                };
                if packed.contains(&candidate.source) {
                    continue;
                }
                let path = output.join(format!("{name}-{suffix}.asm"));
                println!("{}", save_source(&candidate, &path)?);
                packed.insert(candidate.source);
            }
            Ok(())
        };
        for (name, song) in bases {
            println!(
                "{}",
                save_source(&song, &output.join(format!("{name}.asm")))?
            );
            save_bytes(name, &song)?;
            // Project functions are expanded before specialization. Compare
            // repeated surviving bodies across all patches without requiring
            // the caller to opt into the general outlining experiment.
            if outline || !project.project_code().trim().is_empty() {
                use synthen::export::OutlineMode;
                for (suffix, mode) in [
                    ("outline", OutlineMode::Exact),
                    ("param", OutlineMode::Parameterized),
                ] {
                    if let Some(candidate) = song.outlined(mode) {
                        if seen.contains(&candidate.source) {
                            continue;
                        }
                        let path = output.join(format!("{name}-{suffix}.asm"));
                        println!("{}", save_source(&candidate, &path)?);
                        save_bytes(&format!("{name}-{suffix}"), &candidate)?;
                        seen.insert(candidate.source);
                    }
                }
            }
        }
    } else {
        println!("{}", write_asm(&project, &models, output, precision)?);
    }
    Ok(())
}

impl Designer {
    pub(super) fn export_dialog(&mut self) -> Result<(), String> {
        if self.exporting.is_some() {
            return Err("Export already in progress".into());
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("NASM source", &["asm"])
            .set_file_name("song.asm")
            .save_file()
        else {
            return Ok(());
        };
        self.start_export(path)
    }

    fn start_export(&mut self, mut path: std::path::PathBuf) -> Result<(), String> {
        if path.extension().is_none() {
            path.set_extension("asm");
        }
        let project = self.tracker.project.clone();
        let models: Vec<_> = self
            .tracker
            .instruments
            .iter()
            .map(|m| m.as_ref().unwrap_or(&self.model).clone())
            .collect();
        self.message = "Analyzing voices and exporting NASM data...".into();
        self.exporting = Some(
            std::thread::Builder::new()
                .name("song-export".into())
                .spawn(move || write_asm(&project, &models, &path, Precision::Float32))
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }
}

// SPEC.md §17.5 – Ersättning, §17.8 – Anrop vid packning
#[test]
fn project_code_automatically_compares_call_candidates() {
    let dir = tempfile::tempdir().unwrap();
    let mut song: serde_json::Value =
        serde_json::from_str(include_str!("../../../demos/songs/song.json")).unwrap();
    song["project"]["project_code"] = include_str!("../../../demos/project-dsp.dsp").into();
    let input = dir.path().join("custom.json");
    std::fs::write(&input, song.to_string()).unwrap();
    export_cli(
        "--export-variants",
        vec![
            input.display().to_string(),
            dir.path().display().to_string(),
        ],
    )
    .unwrap();
    let asm = |file: &str| std::fs::read_to_string(dir.path().join(file)).unwrap();
    let base = asm("specialized.asm");
    assert!(!base.contains("%define USE_RANDOM 1"));
    assert!(base.contains("project_data:"));
    assert!(!base.contains("call outline_"));
    assert!(asm("specialized-outline.asm").contains("call outline_"));
    assert!(asm("specialized-param.asm").contains("call outline_"));
}

// SPEC.md §14 – DSP-patternmatchning och automatisk outlining
// SPEC.md §15 – Normaliserade konstanter vid packning
#[test]
fn outlining_and_byte_pools_preserve_ordinary_variants() {
    let temp = tempfile::tempdir().unwrap();
    let plain = temp.path().join("plain");
    let extra = temp.path().join("extra");
    for dir in [&plain, &extra] {
        let mut args = vec!["demos/songs/song.json".into(), dir.display().to_string()];
        if dir == &extra {
            args.push("--outline".into());
            args.push("--byte-pool".into());
        }
        args.push("--extended".into());
        export_cli("--export-variants", args).unwrap();
    }
    for file in std::fs::read_dir(&plain).unwrap() {
        let file = file.unwrap();
        assert_eq!(
            std::fs::read(file.path()).unwrap(),
            std::fs::read(extra.join(file.file_name())).unwrap()
        );
    }
    let mut seen = std::collections::BTreeSet::new();
    for file in std::fs::read_dir(&extra).unwrap() {
        let file = file.unwrap();
        if !plain.join(file.file_name()).exists() {
            assert!(seen.insert(std::fs::read(file.path()).unwrap()));
        }
    }
    for suffix in [
        "outline",
        "byte",
        "bss-byte",
        "outline-byte",
        "outline-bss-byte",
    ] {
        assert!(
            extra.join(format!("specialized-{suffix}.asm")).exists(),
            "{suffix}"
        );
    }
}

// SPEC.md §6 – DSP-språk, §7 – NASM-data för en låt
#[test]
fn export_bakes_in_project_bpm() {
    let mut project = Project::new(48000, 173, 4, 64).unwrap();
    project.add_patch("Tempo");
    let mut m = Model {
        project_code: Default::default(),
        nodes: vec![],
        wires: vec![],
    };
    m.add(model::Unit::Code, 0., 0.);
    m.set_code(0, "audioout l,r; l=BPM/512; r=l;").unwrap();
    let patch = compile_patch(&[m], &project, 0, false).unwrap();
    assert_eq!(
        patch.voice().process(&mut Default::default()),
        [173. / 512.; 2]
    );
}

// SPEC.md §7 – NASM-data för en låt
#[test]
fn demo_f6_release_during_dialog_then_cancel_and_export() {
    use crate::keyboard::Input;
    use minifb::InputCallback;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demos/songs/song.json");
    let (project, models) = Tracker::load(&path).unwrap();
    let mut d = Designer::default();
    let bus = Bus::new();
    d.install_song(project, models, &bus, 48000).unwrap();
    let mut keys = Keyboard::default();
    let mut callback = keys.test_callback();
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("song.asm");
    let mut calls = 0;
    for save in [false, true] {
        keys.inject(&[Input::Key(Key::F6, true)]);
        d.route_tracker_keys(&mut keys, true, &bus, 48000, |ui| {
            calls += 1;
            // Windows can dispatch key-up inside the modal dialog's event loop.
            callback.set_key_state(Key::F6, false);
            if save {
                ui.start_export(out.clone())?;
            }
            Ok(())
        });
        if !save {
            assert!(d.exporting.is_none());
        }
    }
    assert_eq!(calls, 2);
    d.exporting.take().unwrap().join().unwrap().unwrap();
    let asm = std::fs::read_to_string(out).unwrap();
    assert!(asm.contains("patches_data:"));
    assert!(asm.contains("section .bss"));
}

#[cfg(all(test, windows))]
mod native {
    use super::*;
    mod win32 {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/win32.rs"
        ));
    }

    // SPEC.md §7 – Jämförelse av packade nodrutiner
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn demo_variants_are_bit_identical() {
        check_variants("song.json", false);
    }

    // SPEC.md §12 – Exportoptimering
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn global_variants_are_bit_identical() {
        check_variants("Shared-Motion.json", true);
    }

    // SPEC.md §13 – Tidig konstantvikning och färre röstplatser
    fn check_variants(song: &str, with_original: bool) {
        let input = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("demos/songs")
            .join(song);
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("variants");
        export_cli(
            "--export-variants",
            vec![input.display().to_string(), dir.display().to_string()],
        )
        .unwrap();
        let render = |name| win32::render(&std::fs::read_to_string(dir.join(name)).unwrap());
        let specialized = render("specialized.asm");
        assert!(!specialized.is_empty());
        assert_eq!(dir.join("compact-original.asm").exists(), with_original);
        let mut variants = vec!["shared.asm", "hybrid.asm", "compact.asm"];
        if with_original {
            variants.push("compact-original.asm");
        }
        for name in variants {
            let actual = render(name);
            assert_eq!(actual.len(), specialized.len(), "{name}");
            for (i, (&a, &b)) in actual.iter().zip(&specialized).enumerate() {
                assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "{name} frame {i}");
            }
        }
    }

    // SPEC.md §7 – Valfri utökad x87-precision
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn extended_demo_is_finite_and_close_to_default() {
        let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("demos/songs/song.json");
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let path = dir.join("default.asm");
        export_cli(
            "--export-asm",
            vec![input.display().to_string(), path.display().to_string()],
        )
        .unwrap();
        let normal = std::fs::read_to_string(path).unwrap();
        assert!(!normal.contains("%define EXTENDED_PRECISION"));
        let reference = win32::render(&normal);
        export_cli(
            "--export-variants",
            vec![
                input.display().to_string(),
                dir.display().to_string(),
                "--extended".into(),
            ],
        )
        .unwrap();
        let mut baseline: Option<Vec<[f32; 2]>> = None;
        for name in ["specialized.asm", "shared.asm", "hybrid.asm", "compact.asm"] {
            let extended = std::fs::read_to_string(dir.join(name)).unwrap();
            assert!(extended.contains("%define EXTENDED_PRECISION 1"));
            let frames = win32::render(&extended);
            assert_eq!(frames.len(), reference.len());
            let squared: f64 = frames
                .iter()
                .flatten()
                .zip(reference.iter().flatten())
                .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
                .sum();
            let rms = (squared / (frames.len() * 2) as f64).sqrt();
            assert!(rms < 0.001, "{name} RMS {rms}");
            if let Some(original) = &baseline {
                for (i, (&a, &b)) in frames.iter().zip(original).enumerate() {
                    assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "{name} frame {i}");
                }
            } else {
                baseline = Some(frames);
            }
        }
    }

    // SPEC.md §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn demo_matches_native_player() {
        compare_native_song("song.json");
    }

    // SPEC.md §10 – Bibliotekskategorier och fabriksbank, §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn factory_songs_match_native_player_without_clipping() {
        for name in ["Relay-Room.json", "Glass-Harbor.json"] {
            let peak = compare_native_song(name);
            assert!(peak <= 1., "{name} peak {peak}");
        }
    }

    // SPEC.md §10 – Exempel på fysisk modellering, §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn soundboard_matches_native_player() {
        assert!(compare_native_song("Soundboard.json") <= 1.);
    }

    // SPEC.md §10 – Kompilering och verifiering, §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn earlier_tracker_songs_match_native_player() {
        for name in ["Side-Street.json", "Switchyard.json", "Pale-Orbit.json"] {
            compare_native_song(name);
        }
    }

    // SPEC.md §11 – Globala signaler
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn shared_motion_matches_native_player() {
        compare_native_song("Shared-Motion.json");
    }

    fn compare_native_song(name: &str) -> f64 {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("demos/songs")
            .join(name);
        let (p, models) = Tracker::load(&path).unwrap();
        let mut reference = Vec::new();
        let song = synthen::export::compile_scoped_with_reference(
            &p,
            |id, keep| compile_patch(&models, &p, id, keep),
            |id| models[id].nodes.iter().any(|node| node.global),
            Some(&mut |frame| reference.push(frame)),
        )
        .unwrap();
        let native = win32::render(&song.source);
        assert_eq!(native.len(), reference.len());
        let mut peak = 0f64;
        let mut error = 0f64;
        let mut maximum = 0f64;
        let mut worst = 0;
        for (i, (a, b)) in native
            .iter()
            .flatten()
            .zip(reference.iter().flatten())
            .enumerate()
        {
            assert!(a.is_finite() && b.is_finite(), "Invalid sample {i}");
            peak = peak.max(f64::from(*b).abs()).max(f64::from(*a).abs());
            let diff = (f64::from(*a) - f64::from(*b)).abs();
            if diff > maximum {
                maximum = diff;
                worst = i / 2;
            }
            error += diff * diff;
        }
        let rms = (error / (2 * reference.len()) as f64).sqrt();
        eprintln!(
            "{name}: {} stereo frames, peak {peak:.8}, max error {maximum:.9} at {worst}, RMS error {rms:.10}",
            reference.len()
        );
        assert!(peak > 0. && rms < 0.001);
        peak
    }
}
