use super::*;
use std::path::Path;
use synthen::stack::Patch;

fn write_asm(project: &Project, models: &[Model], path: &Path) -> Result<String, String> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("asm"))
    {
        return Err("Choose an .asm output file".into());
    }
    let song = synthen::export::compile(project, |index, preserve| {
        let model = models.get(index).ok_or("Missing instrument")?;
        Patch::compile_song_graph(
            model.graph()?,
            project.sample_rate(),
            &model.editable_controls(),
            preserve,
        )
    })?;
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
    let (input, output) = match (flag, args.as_slice()) {
        ("--export-asm", [song, asm]) => (std::path::PathBuf::from(song), asm),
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
        _ => return Err("Use --export-asm SONG.json song.asm or --export-demo song.asm".into()),
    };
    let (project, models) =
        Tracker::load(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    println!("{}", write_asm(&project, &models, Path::new(output))?);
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
                .spawn(move || write_asm(&project, &models, &path))
                .map_err(|e| e.to_string())?,
        );
        Ok(())
    }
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

    // SPEC.md §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn demo_matches_native_player() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demos/songs/song.json");
        let (p, models) = Tracker::load(&path).unwrap();
        let mut reference = Vec::new();
        let song = synthen::export::compile_with_reference(
            &p,
            |id, keep| {
                let model = &models[id];
                Patch::compile_song_graph(
                    model.graph()?,
                    p.sample_rate(),
                    &model.editable_controls(),
                    keep,
                )
            },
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
            peak = peak.max(f64::from(*b).abs());
            let diff = (f64::from(*a) - f64::from(*b)).abs();
            if diff > maximum {
                maximum = diff;
                worst = i / 2;
            }
            error += diff * diff;
        }
        let rms = (error / (2 * reference.len()) as f64).sqrt();
        eprintln!(
            "{} stereo frames, reference peak {peak:.8}, max error {maximum:.9} at {worst}, RMS error {rms:.10}",
            reference.len()
        );
        assert!(peak > 0. && rms < 0.001);
    }
}
