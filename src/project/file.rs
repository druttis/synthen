use super::{Lane, Patch, Pattern, PatternId, Project, Track};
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
    lanes: Vec<Lane>,
    patterns: Vec<Pattern>,
    sequence: Vec<PatternId>,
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
        Ok(project)
    }
}
