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
    pub(super) fn export_dialog(&mut self, bus: &Bus) -> Result<(), String> {
        if self.exporting.is_some() {
            return Err("Export already in progress".into());
        }
        bus.send(Event::ReleaseKeyboard);
        let Some(mut path) = rfd::FileDialog::new()
            .add_filter("NASM source", &["asm"])
            .set_file_name("song.asm")
            .save_file()
        else {
            return Ok(());
        };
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
