use super::{Lane, Patch, Pattern, PatternId, Project, Section, Track, TrackMix};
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
    bpm: u32,
    rows_per_beat: u32,
    rows: usize,
    patches: Vec<Patch>,
    tracks: Vec<Track>,
    #[serde(default, deserialize_with = "present_track_mix")]
    track_mix: Option<Vec<TrackMix>>,
    lanes: Vec<Lane>,
    patterns: Vec<Pattern>,
    sequence: Vec<PatternId>,
    #[serde(default)]
    sections: Vec<Section>,
}

// Only an omitted mixer means a legacy file. A present field must be an array.
fn present_track_mix<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<TrackMix>>, D::Error> {
    Vec::deserialize(d).map(Some)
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
        // Allocate all lane IDs first so forward references and feedback are legal.
        for _ in 1..data.lanes.len() {
            project.add_lane();
        }
        for (index, lane) in data.lanes.into_iter().enumerate() {
            project
                .configure_lane(super::LaneId(index), lane.patch, lane.destination)
                .ok_or_else(|| invalid("invalid lane routing or patch reference"))?;
        }
        for track in data.tracks {
            project
                .add_track(track)
                .ok_or_else(|| invalid("invalid track reference"))?;
        }
        if let Some(mixes) = data.track_mix {
            if mixes.len() != project.tracks.len() {
                return Err(invalid("incorrect track mix count"));
            }
            for (index, mix) in mixes.into_iter().enumerate() {
                project
                    .set_track_mix(index, mix)
                    .ok_or_else(|| invalid("invalid track mix"))?;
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
