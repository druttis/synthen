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

// SPEC.md §11 – Globala signaler, §1 – Projektfiler
#[test]
fn global_patch_references_and_returns_survive_removal() {
    let mut p = Project::new(44100, 125, 4, 16).unwrap();
    let removed = p.add_patch("A");
    let kept = p.add_patch("B");
    let fx = p.add_lane();
    let source = p.add_lane();
    p.add_global(removed).unwrap();
    p.add_global(kept).unwrap();
    p.add_global(removed).unwrap();
    p.set_global_return(1, Some(source.index())).unwrap();
    p.remove_patch(removed).unwrap();
    assert_eq!(p.globals(), &[p.patch_id(0).unwrap()]);
    p.remove_lane(fx).unwrap();
    assert_eq!(p.global_return(0), Some(1));
    p.remove_lane(p.lane_id(1).unwrap()).unwrap();
    assert_eq!(p.global_return(0), None);
    let mut doc = serde_json::to_value(&p).unwrap();
    doc["globals"] = serde_json::json!([1]);
    assert!(serde_json::from_value::<Project>(doc).is_err());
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
    pub fn save(&self, path: impl AsRef<Path>) -> io::Result<()> {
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
        for patch in data.globals {
            project
                .add_global(patch)
                .ok_or_else(|| invalid("invalid Global patch reference"))?;
        }
        for track in data.tracks {
            project
                .add_track(track)
                .ok_or_else(|| invalid("invalid track reference"))?;
        }
        // Missing sources disconnect. Never silently substitute Master for a return.
        for (saved, bindings) in [
            (data.track_returns, &mut project.track_returns),
            (data.lane_returns, &mut project.lane_returns),
            (data.global_returns, &mut project.global_returns),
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
