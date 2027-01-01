use super::{Lane, Patch, Pattern, PatternId, Project, Section, Track};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::Path;
use tempfile::NamedTempFile;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Document<T> {
    version: u32,
    project: T,
}

// Keep unvalidated data private until references and dimensions have been checked.
#[derive(Deserialize)]
struct StoredProject {
    sample_rate: u32,
    #[serde(default = "default_voice_management")]
    voice_management: bool,
    #[serde(default)]
    project_code: String,
    bpm: u32,
    rows_per_beat: u32,
    rows: usize,
    patches: Vec<Patch>,
    tracks: Vec<Track>,
    #[serde(default)]
    value_tracks: Vec<bool>,
    #[serde(default)]
    shared_fx: bool,
    #[serde(default)]
    fx_inputs: Vec<super::FxInput>,
    #[serde(default)]
    track_inputs: Vec<u32>,
    lanes: Vec<Lane>,
    #[serde(default)]
    globals: Vec<super::PatchId>,
    #[serde(default)]
    global_returns: Vec<Option<usize>>,
    #[serde(default)]
    track_returns: Vec<Option<usize>>,
    #[serde(default)]
    lane_returns: Vec<Option<usize>>,
    patterns: Vec<Pattern>,
    sequence: Vec<PatternId>,
    #[serde(default)]
    sections: Vec<Section>,
}

fn default_voice_management() -> bool {
    true
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn replace_file(
    path: &Path,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = NamedTempFile::new_in(directory)?;
    {
        let mut writer = BufWriter::new(file.as_file_mut());
        write(&mut writer)?;
        writer.flush()?;
    }
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

// SPEC.md §1 – Projektfiler
#[test]
fn failed_write_preserves_previous_project() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.json");
    Project::new(44100, 125, 4, 16)
        .unwrap()
        .save(&path)
        .unwrap();
    let previous = std::fs::read(&path).unwrap();
    let result = replace_file(&path, |writer| {
        writer.write_all(b"{")?;
        writer.flush()?;
        Err(io::Error::other("simulated write failure"))
    });
    assert!(result.is_err());
    assert_eq!(std::fs::read(path).unwrap(), previous);
}

// SPEC.md §36.4 – Automatisk pre_sample i projektkod
#[test]
fn rejects_expensive_hook_before_replacing_project_code() {
    let mut p = Project::new(44100, 125, 4, 16).unwrap();
    let original = "global float g;";
    p.set_project_code(original.into()).unwrap();
    let expensive = "global float g; fn pre_sample() { for i in 0..2000000 { g+=1; } }";
    assert!(p.set_project_code(expensive.into()).is_err());
    assert_eq!(p.project_code(), original);
    assert!(!p.needs_preview_routing());
    let mut doc = serde_json::to_value(&p).unwrap();
    doc["project_code"] = serde_json::json!(expensive);
    assert!(serde_json::from_value::<Project>(doc).is_err());
}

// SPEC.md §36.2 – Kompatibilitet och öppna frågor
#[test]
fn rejects_retired_song_routing_but_keeps_project_memory() {
    let mut p = Project::new(44100, 125, 4, 16).unwrap();
    p.add_patch("A");
    p.set_project_code("global float v; fn pre_sample() { v+=1; }".into())
        .unwrap();
    let doc = serde_json::to_value(&p).unwrap();
    assert!(
        serde_json::from_value::<Project>(doc.clone())
            .unwrap()
            .needs_preview_routing()
    );
    for key in ["globals", "global_returns"] {
        assert!(doc.get(key).is_none());
        let mut old = doc.clone();
        old[key] = serde_json::json!([0]);
        assert!(
            serde_json::from_value::<Project>(old)
                .unwrap_err()
                .to_string()
                .contains("Global")
        );
    }
}

// SPEC.md §12 – Rösthantering per låt
#[test]
fn voice_management_round_trips_and_defaults_on_for_legacy_files() {
    let mut p = Project::new(44100, 125, 4, 16).unwrap();
    assert!(p.voice_management());
    p.set_voice_management(false);
    let mut doc = serde_json::to_value(&p).unwrap();
    let loaded: Project = serde_json::from_value(doc.clone()).unwrap();
    assert!(!loaded.voice_management());
    doc.as_object_mut().unwrap().remove("voice_management");
    let legacy: Project = serde_json::from_value(doc).unwrap();
    assert!(legacy.voice_management());
}

impl<'de> Deserialize<'de> for Project {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::from_stored(StoredProject::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

impl Project {
    fn validate_cell_types(&self) -> io::Result<()> {
        for pattern in &self.patterns {
            for (column, &value) in pattern.columns.iter().zip(&self.value_tracks) {
                if column.iter().any(|cell| !cell.matches_track(value)) {
                    return Err(invalid("cell does not match track type"));
                }
            }
        }
        Ok(())
    }

    pub fn save(&self, path: impl AsRef<Path>) -> io::Result<()> {
        self.validate_cell_types()?;
        replace_file(path.as_ref(), |writer| {
            serde_json::to_writer(
                writer,
                &Document {
                    version: VERSION,
                    project: self,
                },
            )?;
            Ok(())
        })
    }

    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let reader = BufReader::new(File::open(path)?);
        let doc: Document<StoredProject> = serde_json::from_reader(reader)?;
        if doc.version != VERSION {
            return Err(invalid("unsupported project version"));
        }
        Self::from_stored(doc.project)
    }
    fn from_stored(data: StoredProject) -> io::Result<Self> {
        let mut project = Self::new(data.sample_rate, data.bpm, data.rows_per_beat, data.rows)
            .ok_or_else(|| invalid("invalid project timing or pattern length"))?;
        if data.lanes.is_empty() {
            return Err(invalid("missing master lane"));
        }
        project.patches = data.patches;
        project.set_voice_management(data.voice_management);
        project
            .set_project_code(data.project_code)
            .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))?;
        // Allocate all lane IDs first so forward references and feedback are legal.
        for _ in 1..data.lanes.len() {
            project.add_lane();
        }
        for (index, lane) in data.lanes.into_iter().enumerate() {
            project
                .configure_lane(super::LaneId(index), lane.patch, lane.destination)
                .ok_or_else(|| invalid("invalid lane routing or patch reference"))?;
        }
        if !data.globals.is_empty() || !data.global_returns.is_empty() {
            return Err(invalid("Song-level Global routing is no longer supported"));
        }
        for track in data.tracks {
            project
                .add_track(track)
                .ok_or_else(|| invalid("invalid track reference"))?;
        }
        if !data.value_tracks.is_empty() {
            if data.value_tracks.len() != project.tracks.len() {
                return Err(invalid("invalid track type count"));
            }
            project.value_tracks = data.value_tracks;
        }
        if data.shared_fx {
            if project.lanes.len() != 1 {
                return Err(invalid("Shared FX requires a single Master"));
            }
            project.enable_shared_fx();
            project
                .set_fx_inputs(data.fx_inputs)
                .map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))?;
            if !data.track_inputs.is_empty() && data.track_inputs.len() != project.tracks.len() {
                return Err(invalid("Invalid FX destination count"));
            }
            for (i, id) in data.track_inputs.into_iter().enumerate() {
                project
                    .set_track_input(i, id)
                    .ok_or_else(|| invalid("Unknown FX input"))?;
            }
        } else if !data.fx_inputs.is_empty() || !data.track_inputs.is_empty() {
            return Err(invalid("Missing shared FX layout"));
        }
        // Missing sources disconnect. Never silently substitute Master for a return.
        for (saved, bindings) in [
            (data.track_returns, &mut project.track_returns),
            (data.lane_returns, &mut project.lane_returns),
        ] {
            if !saved.is_empty() && saved.len() != bindings.len() {
                return Err(invalid("invalid Last FX binding count"));
            }
            for (slot, source) in bindings.iter_mut().zip(saved) {
                *slot = source.filter(|&i| i < project.lanes.len());
            }
        }
        for pattern in &data.patterns {
            if pattern.columns.len() != project.tracks.len()
                || pattern
                    .columns
                    .iter()
                    .any(|column| column.len() != project.rows)
            {
                return Err(invalid("incorrect pattern dimensions"));
            }
        }
        project.patterns = data.patterns;
        project.validate_cell_types()?;
        for id in data.sequence {
            project
                .append(id)
                .ok_or_else(|| invalid("invalid sequence reference"))?;
        }
        let mut sections = data.sections;
        sections.sort_unstable_by_key(|s| s.start);
        for section in sections {
            if project
                .sections
                .last()
                .is_some_and(|s| s.start == section.start)
            {
                return Err(invalid("duplicate section start"));
            }
            project
                .set_section(section)
                .ok_or_else(|| invalid("invalid section"))?;
        }
        Ok(project)
    }
}

// SPEC.md §2 – Sektioner i låtsekvensen
#[test]
fn sections_round_trip_and_legacy_projects_have_none() {
    use super::Label;
    use serde_json::json;
    let mut p = Project::new(48000, 125, 4, 64).unwrap();
    let id = p.add_pattern(Label::default());
    p.append(id).unwrap();
    p.set_section(Section {
        start: 0,
        label: Label {
            name: "Vers".into(),
            rgb: [7, 8, 9],
        },
        collapsed: true,
    })
    .unwrap();
    let mut data = json!(p);
    let read = |value: &serde_json::Value| serde_json::from_value::<Project>(value.clone());
    let restored = read(&data).unwrap();
    let s = &restored.sections()[0];
    assert_eq!(s.start, 0);
    assert_eq!(s.label.name, "Vers");
    assert_eq!(s.label.rgb, [7, 8, 9]);
    assert!(s.collapsed);
    let entry = data["sections"][0].clone();
    data["sections"] = json!([entry, entry]);
    assert!(read(&data).is_err());
    data["sections"] = json!([entry]);
    data["sections"][0]["start"] = json!(1);
    assert!(read(&data).is_err());
    data["sections"][0] = entry;
    data["sections"][0]["label"]["name"] = json!("");
    assert!(read(&data).is_err());
    data.as_object_mut().unwrap().remove("sections");
    assert!(read(&data).unwrap().sections().is_empty());
}
