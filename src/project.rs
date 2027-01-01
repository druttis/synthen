use crate::cell::Cell;
use serde::{Deserialize, Serialize};

mod file;
mod fx;
pub use fx::{FxInput, add_fx_pair, fx_offset};

pub const TRACKER_ROWS: [usize; 9] = [1, 2, 4, 8, 16, 32, 64, 128, 256];
pub const TRACKER_RPB: [u32; 6] = [1, 2, 4, 8, 16, 32];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchId(usize);
impl PatchId {
    pub fn index(self) -> usize {
        self.0
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatternId(usize);
impl PatternId {
    pub fn index(self) -> usize {
        self.0
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneId(usize);
impl LaneId {
    pub fn index(self) -> usize {
        self.0
    }
}
pub const MASTER: LaneId = LaneId(0);

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Label {
    pub name: String,
    pub rgb: [u8; 3],
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Section {
    pub start: usize,
    pub label: Label,
    pub collapsed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Patch {
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Track {
    pub label: Label,
    pub patch: PatchId,
    pub destination: LaneId,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Lane {
    pub patch: Option<PatchId>,
    pub destination: Option<LaneId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Pattern {
    pub label: Label,
    columns: Vec<Vec<Cell>>,
}

impl Pattern {
    pub fn column(&self, track: usize) -> Option<&[Cell]> {
        self.columns.get(track).map(Vec::as_slice)
    }

    pub fn cell_mut(&mut self, track: usize, row: usize) -> Option<&mut Cell> {
        self.columns.get_mut(track)?.get_mut(row)
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct Project {
    sample_rate: u32,
    voice_management: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    project_code: String,
    bpm: u32,
    rows_per_beat: u32,
    rows: usize,
    patches: Vec<Patch>,
    tracks: Vec<Track>,
    #[serde(skip_serializing_if = "all_notes")]
    value_tracks: Vec<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    shared_fx: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    fx_inputs: Vec<FxInput>,
    #[serde(skip_serializing_if = "all_default")]
    track_inputs: Vec<u32>,
    lanes: Vec<Lane>,
    #[serde(skip)]
    has_pre_sample: bool,
    // Last FX is a read tap per section, independent of the patch and send.
    #[serde(skip_serializing_if = "disconnected")]
    track_returns: Vec<Option<usize>>,
    #[serde(skip_serializing_if = "disconnected")]
    lane_returns: Vec<Option<usize>>,
    patterns: Vec<Pattern>,
    sequence: Vec<PatternId>,
    sections: Vec<Section>,
}

fn all_notes(types: &[bool]) -> bool {
    !types.contains(&true)
}

fn all_default(ids: &[u32]) -> bool {
    ids.iter().all(|&id| id == 0)
}

fn disconnected(sources: &[Option<usize>]) -> bool {
    sources.iter().all(Option::is_none)
}

fn after_removal(index: usize, removed: usize) -> Option<usize> {
    match index.cmp(&removed) {
        std::cmp::Ordering::Less => Some(index),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(index - 1),
    }
}

impl Project {
    pub fn new(sample_rate: u32, bpm: u32, rows_per_beat: u32, rows: usize) -> Option<Self> {
        if sample_rate == 0
            || bpm == 0
            || !rows_per_beat.is_power_of_two()
            || !rows.is_power_of_two()
        {
            return None;
        }
        std::alloc::Layout::array::<Cell>(rows).ok()?;
        Some(Self {
            sample_rate,
            voice_management: true,
            project_code: String::new(),
            bpm,
            rows_per_beat,
            rows,
            patches: vec![],
            tracks: vec![],
            value_tracks: vec![],
            shared_fx: false,
            fx_inputs: vec![],
            track_inputs: vec![],
            track_returns: vec![],
            lane_returns: vec![None],
            has_pre_sample: false,
            patterns: vec![],
            sequence: vec![],
            sections: vec![],
            lanes: vec![Lane {
                patch: None,
                destination: None,
            }],
        })
    }

    pub fn set_sample_rate(&mut self, rate: u32) -> Result<(), String> {
        if rate == 0 {
            return Err("Sample rate must be positive".into());
        }
        self.sample_rate = rate;
        Ok(())
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn project_code(&self) -> &str {
        &self.project_code
    }

    pub fn set_project_code(&mut self, code: String) -> Result<(), String> {
        self.has_pre_sample = crate::vm::Graph::pre_sample(&code)?.is_some();
        self.project_code = code;
        Ok(())
    }

    pub fn voice_management(&self) -> bool {
        self.voice_management
    }

    pub fn set_voice_management(&mut self, enabled: bool) {
        self.voice_management = enabled;
    }

    pub fn bpm(&self) -> u32 {
        self.bpm
    }
    pub fn set_bpm(&mut self, bpm: u32) {
        if bpm > 0 {
            self.bpm = bpm;
        }
    }
    pub fn rows_per_beat(&self) -> u32 {
        self.rows_per_beat
    }

    pub fn set_rows_per_beat(&mut self, rpb: u32) -> Option<()> {
        if !TRACKER_RPB.contains(&rpb) {
            return None;
        }
        self.rows_per_beat = rpb;
        Some(())
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Count lost events once per stored cell, including unreferenced patterns.
    pub fn truncated_cells(&self, rows: usize) -> usize {
        if rows >= self.rows {
            return 0;
        }
        self.patterns
            .iter()
            .flat_map(|pattern| &pattern.columns)
            .flat_map(|column| &column[rows..])
            .filter(|cell| cell.code() != 0)
            .count()
    }

    /// Call after confirming any data loss reported by `truncated_cells`.
    pub fn resize_patterns(&mut self, rows: usize) -> Option<()> {
        if !TRACKER_ROWS.contains(&rows) {
            return None;
        }
        for column in self
            .patterns
            .iter_mut()
            .flat_map(|pattern| &mut pattern.columns)
        {
            column.resize(rows, Cell::default());
        }
        self.rows = rows;
        Some(())
    }

    pub fn sample_at_row(&self, row: u64) -> Option<u64> {
        let numerator = u128::from(row) * u128::from(self.sample_rate) * 60;
        let denominator = u128::from(self.bpm) * u128::from(self.rows_per_beat);
        (numerator / denominator).try_into().ok()
    }

    pub fn add_patch(&mut self, name: impl Into<String>) -> PatchId {
        let id = PatchId(self.patches.len());
        self.patches.push(Patch { name: name.into() });
        id
    }

    pub fn remove_patch(&mut self, id: PatchId) -> Option<()> {
        if self.patches.len() <= 1 || id.0 >= self.patches.len() {
            return None;
        }
        self.patches.remove(id.0);
        let remap = |patch: PatchId| after_removal(patch.0, id.0).map(PatchId);
        for track in &mut self.tracks {
            track.patch = remap(track.patch).unwrap_or(PatchId(0));
        }
        for lane in &mut self.lanes {
            lane.patch = lane.patch.and_then(remap);
        }
        Some(())
    }

    pub fn patches(&self) -> &[Patch] {
        &self.patches
    }

    pub fn patch_id(&self, index: usize) -> Option<PatchId> {
        self.patches.get(index).map(|_| PatchId(index))
    }

    pub fn set_track_patch(&mut self, track: usize, id: PatchId) -> Option<()> {
        self.patch(id)?;
        self.tracks.get_mut(track)?.patch = id;
        Some(())
    }

    pub fn patch(&self, id: PatchId) -> Option<&Patch> {
        self.patches.get(id.0)
    }

    pub fn patch_mut(&mut self, id: PatchId) -> Option<&mut Patch> {
        self.patches.get_mut(id.0)
    }

    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    pub fn routing_patches(&self) -> impl Iterator<Item = Option<PatchId>> + '_ {
        self.lanes.iter().map(|lane| lane.patch)
    }

    pub fn lane_id(&self, index: usize) -> Option<LaneId> {
        self.lanes.get(index).map(|_| LaneId(index))
    }

    pub fn set_track_destination(&mut self, index: usize, id: LaneId) -> Option<()> {
        self.lanes.get(id.index())?;
        self.tracks.get_mut(index)?.destination = id;
        Some(())
    }

    pub fn track_return(&self, track: usize) -> Option<usize> {
        if self.shared_fx {
            return self.track_returns.get(track).map(|_| MASTER.index());
        }
        self.track_returns.get(track).copied().flatten()
    }

    pub fn lane_return(&self, lane: usize) -> Option<usize> {
        if self.shared_fx {
            return self.lane_returns.get(lane).map(|_| MASTER.index());
        }
        self.lane_returns.get(lane).copied().flatten()
    }

    pub fn set_track_return(&mut self, track: usize, source: Option<usize>) -> Option<()> {
        if let Some(i) = source {
            self.lanes.get(i)?;
        }
        *self.track_returns.get_mut(track)? = source;
        Some(())
    }

    pub fn set_lane_return(&mut self, lane: usize, source: Option<usize>) -> Option<()> {
        if let Some(i) = source {
            self.lanes.get(i)?;
        }
        *self.lane_returns.get_mut(lane)? = source;
        Some(())
    }

    /// An empty Master still provides a tap when auditioning a track.
    pub fn needs_preview_routing(&self) -> bool {
        self.shared_fx
            || self.has_pre_sample
            || self.lanes.len() > 1
            || self.lanes[0].patch.is_some()
            || !disconnected(&self.track_returns)
    }

    pub fn track_label_mut(&mut self, track: usize) -> Option<&mut Label> {
        Some(&mut self.tracks.get_mut(track)?.label)
    }

    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub fn sequence(&self) -> &[PatternId] {
        &self.sequence
    }

    pub fn add_lane(&mut self) -> LaneId {
        let id = LaneId(self.lanes.len());
        self.lane_returns.push(None);
        self.lanes.push(Lane {
            patch: None,
            destination: Some(MASTER),
        });
        id
    }

    pub fn remove_lane(&mut self, id: LaneId) -> Option<()> {
        if id == MASTER || id.0 >= self.lanes.len() {
            return None;
        }
        self.lanes.remove(id.0);
        self.lane_returns.remove(id.0);
        for source in self.track_returns.iter_mut().chain(&mut self.lane_returns) {
            *source = source.and_then(|i| after_removal(i, id.0));
        }
        let remap = |dest: LaneId| after_removal(dest.0, id.0).map(LaneId).unwrap_or(MASTER);
        for track in &mut self.tracks {
            track.destination = remap(track.destination);
        }
        for lane in &mut self.lanes {
            lane.destination = lane.destination.map(remap);
        }
        Some(())
    }

    pub fn configure_lane(
        &mut self,
        id: LaneId,
        patch: Option<PatchId>,
        destination: Option<LaneId>,
    ) -> Option<()> {
        if (id == MASTER) != destination.is_none() {
            return None;
        }
        if let Some(p) = patch {
            self.patches.get(p.0)?;
        }
        if let Some(d) = destination {
            self.lanes.get(d.0)?;
        }
        *self.lanes.get_mut(id.0)? = Lane { patch, destination };
        Some(())
    }

    pub fn add_track(&mut self, track: Track) -> Option<usize> {
        self.insert_track(self.tracks.len(), track)
    }

    pub fn insert_track(&mut self, index: usize, track: Track) -> Option<usize> {
        if index > self.tracks.len() {
            return None;
        }
        self.patches.get(track.patch.0)?;
        self.lanes.get(track.destination.0)?;
        self.tracks.insert(index, track);
        self.value_tracks.insert(index, false);
        self.track_returns.insert(index, None);
        self.track_inputs.insert(index, 0);
        for pattern in &mut self.patterns {
            pattern
                .columns
                .insert(index, vec![Cell::default(); self.rows]);
        }
        Some(index)
    }

    pub fn is_value(&self, track: usize) -> bool {
        self.value_tracks.get(track).copied().unwrap_or(false)
    }

    pub fn set_value_track(&mut self, track: usize, value: bool) -> Result<(), String> {
        if track >= self.tracks.len() {
            return Err("Unknown track".into());
        }
        if self.is_value(track) != value && self.track_has_events(track) {
            return Err("Clear all patterns on this track before changing its type".into());
        }
        self.value_tracks[track] = value;
        Ok(())
    }

    pub fn track_has_events(&self, index: usize) -> bool {
        self.patterns.iter().any(|pattern| {
            pattern
                .column(index)
                .is_some_and(|cells| cells.iter().any(|cell| cell.code() != 0))
        })
    }

    pub fn remove_track(&mut self, index: usize) -> Option<Track> {
        if self.tracks.len() <= 1 || index >= self.tracks.len() {
            return None;
        }
        for pattern in &mut self.patterns {
            pattern.columns.remove(index);
        }
        self.track_returns.remove(index);
        self.value_tracks.remove(index);
        self.track_inputs.remove(index);
        Some(self.tracks.remove(index))
    }

    pub fn add_pattern(&mut self, label: Label) -> PatternId {
        let id = PatternId(self.patterns.len());
        self.patterns.push(Pattern {
            label,
            columns: vec![vec![Cell::default(); self.rows]; self.tracks.len()],
        });
        id
    }

    pub fn pattern(&self, id: PatternId) -> Option<&Pattern> {
        self.patterns.get(id.0)
    }
    pub fn cell_mut(&mut self, id: PatternId, track: usize, row: usize) -> Option<&mut Cell> {
        self.patterns.get_mut(id.0)?.cell_mut(track, row)
    }

    pub fn pattern_label_mut(&mut self, id: PatternId) -> Option<&mut Label> {
        Some(&mut self.patterns.get_mut(id.0)?.label)
    }

    pub fn patterns(&self) -> &[Pattern] {
        &self.patterns
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    fn section_index(&self, start: usize) -> Result<usize, usize> {
        self.sections.binary_search_by_key(&start, |s| s.start)
    }

    pub fn set_section(&mut self, section: Section) -> Option<()> {
        if section.start >= self.sequence.len() || section.label.name.trim().is_empty() {
            return None;
        }
        match self.section_index(section.start) {
            Ok(i) => self.sections[i] = section,
            Err(i) => self.sections.insert(i, section),
        }
        Some(())
    }

    pub fn remove_section(&mut self, start: usize) {
        if let Ok(i) = self.section_index(start) {
            self.sections.remove(i);
        }
    }

    pub fn toggle_section(&mut self, start: usize) {
        if let Ok(i) = self.section_index(start) {
            let section = &mut self.sections[i];
            section.collapsed = !section.collapsed;
        }
    }

    pub fn insert_position(&mut self, at: usize, id: PatternId) -> Option<()> {
        self.pattern(id)?;
        if at > self.sequence.len() {
            return None;
        }
        self.sequence.insert(at, id);
        for section in &mut self.sections {
            if section.start >= at {
                section.start += 1;
            }
        }
        Some(())
    }
    pub fn remove_position(&mut self, at: usize) {
        if self.sequence.len() > 1 && at < self.sequence.len() {
            self.sequence.remove(at);
            if at == self.sequence.len() || self.section_index(at + 1).is_ok() {
                self.remove_section(at);
            }
            for section in &mut self.sections {
                if section.start > at {
                    section.start -= 1;
                }
            }
        }
    }
    pub fn swap_positions(&mut self, a: usize, b: usize) {
        if a < self.sequence.len() && b < self.sequence.len() {
            self.sequence.swap(a, b);
        }
    }

    pub fn append(&mut self, id: PatternId) -> Option<()> {
        self.pattern(id)?;
        self.sequence.push(id);
        Some(())
    }

    pub fn make_unique(&mut self, position: usize) -> Option<PatternId> {
        let entry = self.sequence.get_mut(position)?;
        let copy = self.patterns[entry.0].clone();
        *entry = PatternId(self.patterns.len());
        self.patterns.push(copy);
        Some(*entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §111 – Note Track och Value Track
    #[test]
    fn track_types_follow_edits_and_reject_mismatched_cells() {
        let mut p = Project::new(48000, 125, 4, 256).unwrap();
        let track = Track {
            label: Label::default(),
            patch: p.add_patch("Test"),
            destination: MASTER,
        };
        p.add_track(track.clone()).unwrap();
        let unused = p.add_pattern(Label::default());
        assert!(!p.is_value(0));
        assert!(p.set_value_track(1, true).is_err());
        *p.cell_mut(unused, 0, 0).unwrap() = Cell::OFF;
        assert!(p.set_value_track(0, true).is_err());
        *p.cell_mut(unused, 0, 0).unwrap() = Cell::default();
        p.set_value_track(0, true).unwrap();
        for raw in 0..=128 {
            let mut cell = Cell::value(raw).unwrap();
            assert_eq!(cell.code(), raw + 1);
            assert_eq!(cell.runtime_velocity(), 0);
            assert!(!cell.edit_nibble(false, 1));
            *p.cell_mut(unused, 0, usize::from(raw)).unwrap() = cell;
        }
        assert!(Cell::value(129).is_none());
        assert!(Cell::value(255).is_none());
        *p.cell_mut(unused, 0, 129).unwrap() = Cell::OFF;
        p.insert_track(0, track).unwrap();
        assert!(!p.is_value(0));
        assert!(p.is_value(1));
        assert!(p.set_value_track(1, false).is_err());
        p.set_value_track(1, true).unwrap();
        let doc = serde_json::to_value(&p).unwrap();
        let mut loaded: Project = serde_json::from_value(doc.clone()).unwrap();
        loaded.remove_track(0).unwrap();
        assert!(loaded.is_value(0));
        for row in 0..=130 {
            assert_eq!(loaded.cell_mut(unused, 0, row), p.cell_mut(unused, 1, row));
        }
        for types in [
            serde_json::json!([false]),
            serde_json::json!([false, false]),
        ] {
            let mut invalid = doc.clone();
            invalid["value_tracks"] = types;
            assert!(serde_json::from_value::<Project>(invalid).is_err());
        }
        for cell in [
            serde_json::json!({"code":1,"velocity":0}),
            serde_json::json!({"code":130,"value":true,"velocity":0}),
            serde_json::json!({"code":1,"value":true,"velocity":1}),
        ] {
            let mut invalid = doc.clone();
            invalid["patterns"][0]["columns"][1][0] = cell;
            assert!(serde_json::from_value::<Project>(invalid).is_err());
        }
    }

    // SPEC.md §2 – Lägg till och ta bort tracks
    #[test]
    fn track_edits_cover_shared_and_unused_patterns_once() {
        let mut p = Project::new(48000, 125, 4, 8).unwrap();
        let track = Track {
            label: Label::default(),
            patch: p.add_patch("Lead"),
            destination: MASTER,
        };
        p.add_track(track.clone()).unwrap();
        p.add_track(track.clone()).unwrap();
        let shared = p.add_pattern(Label::default());
        let unused = p.add_pattern(Label::default());
        p.append(shared).unwrap();
        p.append(shared).unwrap();
        let note = Cell::note(47, 86).unwrap();
        *p.cell_mut(shared, 0, 7).unwrap() = note;
        *p.cell_mut(unused, 1, 0).unwrap() = Cell::OFF;

        assert_eq!(p.insert_track(1, track), Some(1));
        assert!(p.track_has_events(0));
        assert!(!p.track_has_events(1));
        assert!(p.track_has_events(2));
        for pattern in p.patterns() {
            assert_eq!(pattern.column(1).unwrap(), &[Cell::default(); 8]);
            assert!(pattern.column(3).is_none());
        }
        assert_eq!(p.pattern(unused).unwrap().column(2).unwrap()[0], Cell::OFF);
        p.remove_track(1).unwrap();
        assert_eq!(p.sequence(), &[shared, shared]);
        assert_eq!(p.pattern(shared).unwrap().column(0).unwrap()[7], note);
        assert_eq!(p.pattern(unused).unwrap().column(1).unwrap()[0], Cell::OFF);
        p.remove_track(0).unwrap();
        assert!(p.remove_track(0).is_none());
        assert_eq!(p.tracks().len(), 1);
        assert_eq!(p.pattern(unused).unwrap().column(0).unwrap()[0], Cell::OFF);
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn routing_changes_are_per_track_and_require_existing_destinations() {
        let mut p = Project::new(48000, 125, 4, 64).unwrap();
        let patch = p.add_patch("Lead");
        for _ in 0..2 {
            p.add_track(Track {
                label: Label::default(),
                patch,
                destination: MASTER,
            })
            .unwrap();
        }
        let lane = p.add_lane();
        assert_eq!(p.lane_id(0), Some(MASTER));
        assert_eq!(p.lane_id(1), Some(lane));
        assert_eq!(p.lane_id(2), None);
        assert_eq!(p.lanes()[lane.index()].destination, Some(MASTER));
        p.set_track_destination(1, lane).unwrap();
        assert!(p.set_track_destination(1, LaneId(2)).is_none());
        assert!(p.set_track_destination(2, MASTER).is_none());
        assert_eq!(p.tracks()[0].destination, MASTER);
        assert_eq!(p.tracks()[1].destination, lane);
    }

    // SPEC.md §2 – Patchborttagning
    #[test]
    fn removing_first_patch_uses_first_survivor_and_preserves_last_patch() {
        let mut p = Project::new(48000, 125, 4, 64).unwrap();
        let first = p.add_patch("Lead");
        let second = p.add_patch("Bass");
        p.configure_lane(MASTER, Some(first), None).unwrap();
        for patch in [first, second] {
            p.add_track(Track {
                label: Label::default(),
                patch,
                destination: MASTER,
            })
            .unwrap();
        }
        assert!(p.remove_patch(PatchId(2)).is_none());
        p.remove_patch(first).unwrap();
        assert_eq!(p.lanes()[0].patch, None);
        for track in p.tracks() {
            assert_eq!(p.patch(track.patch).unwrap().name, "Bass");
        }
        assert!(p.remove_patch(PatchId(0)).is_none());
        assert_eq!(p.patches().len(), 1);
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn removing_a_lane_preserves_master_and_renumbers_feedback() {
        let mut p = Project::new(48000, 125, 4, 64).unwrap();
        let removed = p.add_lane();
        let feedback = p.add_lane();
        p.configure_lane(feedback, None, Some(feedback)).unwrap();
        assert!(p.remove_lane(MASTER).is_none());
        assert!(p.remove_lane(LaneId(3)).is_none());
        p.remove_lane(removed).unwrap();
        assert_eq!(p.lanes().len(), 2);
        assert_eq!(p.lanes()[0].destination, None);
        assert_eq!(p.lanes()[1].destination, Some(LaneId(1)));
    }

    // SPEC.md §2 – Tidsinställningar i trackern, Projekt och tid
    #[test]
    fn tracker_timing_choices_are_independent_and_reject_invalid_values() {
        let mut p = Project::new(44100, 127, 4, 64).unwrap();
        for rpb in [1, 2, 4, 8, 16, 32] {
            p.set_rows_per_beat(rpb).unwrap();
            assert_eq!(p.sample_at_row(127 * u64::from(rpb)), Some(44100 * 60));
            assert_eq!(p.rows(), 64);
        }
        for rows in [1, 2, 4, 8, 16, 32, 64, 128, 256] {
            p.resize_patterns(rows).unwrap();
            assert_eq!(p.rows(), rows);
            assert_eq!(p.rows_per_beat(), 32);
        }
        for invalid in [0, 3, 64] {
            assert!(p.set_rows_per_beat(invalid).is_none());
        }
        for invalid in [0, 63, 512] {
            assert!(p.resize_patterns(invalid).is_none());
        }
        assert_eq!((p.rows(), p.rows_per_beat()), (256, 32));
    }

    // SPEC.md §2 – Tidsinställningar i trackern
    #[test]
    fn resize_counts_shared_pattern_once_and_keeps_unused_patterns_in_sync() {
        let mut p = Project::new(48000, 125, 4, 64).unwrap();
        let patch = p.add_patch("Lead");
        for _ in 0..2 {
            p.add_track(Track {
                label: Label::default(),
                patch,
                destination: MASTER,
            })
            .unwrap();
        }
        let label = Label {
            name: "Intro".into(),
            rgb: [20, 40, 60],
        };
        let shared = p.add_pattern(label.clone());
        let unused = p.add_pattern(Label::default());
        p.append(shared).unwrap();
        p.append(shared).unwrap();
        p.set_section(Section {
            start: 1,
            label,
            collapsed: true,
        })
        .unwrap();
        let note = Cell::note(49, 47).unwrap();
        *p.cell_mut(shared, 0, 31).unwrap() = note;
        *p.cell_mut(shared, 1, 32).unwrap() = Cell::OFF;
        *p.cell_mut(unused, 1, 63).unwrap() = note;
        p.set_rows_per_beat(16).unwrap();
        assert_eq!(p.truncated_cells(128), 0);
        assert_eq!(p.truncated_cells(64), 0);
        assert_eq!(p.truncated_cells(32), 2);
        assert_eq!(*p.cell_mut(unused, 1, 63).unwrap(), note);
        assert_eq!(*p.cell_mut(shared, 1, 32).unwrap(), Cell::OFF);
        p.resize_patterns(32).unwrap();
        assert!(p.cell_mut(unused, 1, 32).is_none());
        p.resize_patterns(256).unwrap();
        assert_eq!(p.truncated_cells(32), 0);
        assert_eq!(*p.cell_mut(shared, 0, 31).unwrap(), note);
        for pattern in p.patterns() {
            for i in 0..2 {
                let column = pattern.column(i).unwrap();
                assert_eq!(column.len(), 256);
                assert!(column[32..].iter().all(|cell| *cell == Cell::default()));
            }
        }
        assert_eq!(p.sequence(), &[shared, shared]);
        assert_eq!(p.pattern(shared).unwrap().label.name, "Intro");
        assert_eq!(p.sections()[0].start, 1);
        assert!(p.sections()[0].collapsed);
    }

    // SPEC.md §2 – Sektioner i låtsekvensen
    #[test]
    fn section_boundaries_follow_edits_but_not_pattern_swaps() {
        let mut p = Project::new(48000, 125, 4, 64).unwrap();
        let a = p.add_pattern(Label::default());
        let b = p.add_pattern(Label::default());
        p.append(a).unwrap();
        p.append(a).unwrap();
        let section = |start, name: &str| Section {
            start,
            label: Label {
                name: name.into(),
                rgb: [1, 2, 3],
            },
            collapsed: false,
        };
        p.set_section(section(1, "B")).unwrap();
        p.set_section(section(0, "Intro")).unwrap();
        p.set_section(section(0, "A")).unwrap();
        assert!(p.set_section(section(2, "Outside")).is_none());
        assert!(p.set_section(section(0, " ")).is_none());
        p.toggle_section(0);
        p.insert_position(1, a).unwrap();
        p.insert_position(2, b).unwrap();
        p.swap_positions(2, 3);
        assert_eq!(p.sequence(), &[a, a, a, b]);
        assert_eq!(p.sections().len(), 2);
        assert_eq!(p.sections()[1].start, 3);
        p.remove_position(0);
        assert_eq!(p.sections()[0].start, 0);
        assert_eq!(p.sections()[0].label.name, "A");
        assert!(p.sections()[0].collapsed);
        assert_eq!(p.sections()[1].start, 2);
        p.remove_position(1);
        p.remove_position(0);
        assert_eq!(p.sections().len(), 1);
        assert_eq!(p.sections()[0].start, 0);
        assert_eq!(p.sections()[0].label.name, "B");
        p.append(a).unwrap();
        p.set_section(section(1, "C")).unwrap();
        p.remove_position(1);
        assert_eq!(p.sections().len(), 1);
        p.remove_section(0);
        assert!(p.sections().is_empty());
        assert_eq!(p.sequence(), &[b]);
    }

    // SPEC.md §2 – Projekt och tid
    #[test]
    fn absolute_row_timing_avoids_drift() {
        assert!(Project::new(44100, 127, 3, 64).is_none());
        assert!(Project::new(44100, 127, 4, 63).is_none());
        assert!(Project::new(44100, 127, 4, 1usize << (usize::BITS - 1)).is_none());
        let project = Project::new(44100, 127, 4, 64).unwrap();
        assert_eq!(project.sample_at_row(127 * 4), Some(44100 * 60));
    }

    // SPEC.md §1 – Projekt och delning, §2 – Projektvyn
    #[test]
    fn patterns_share_until_detached_and_tracks_route_independently() {
        let mut p = Project::new(44100, 125, 4, 64).unwrap();
        let patch = p.add_patch("Lead");
        let lane = p.add_lane();
        let id = p.add_pattern(Label::default());
        for destination in [MASTER, lane] {
            p.add_track(Track {
                label: Label::default(),
                patch,
                destination,
            })
            .unwrap();
            p.append(id).unwrap();
        }
        assert_eq!(p.tracks()[0].patch, p.tracks()[1].patch);
        assert_ne!(p.tracks()[0].destination, p.tracks()[1].destination);
        *p.cell_mut(id, 0, 63).unwrap() = Cell::OFF;
        let second = p.sequence()[1];
        assert_eq!(p.pattern(second).unwrap().column(0).unwrap()[63], Cell::OFF);
        let unique = p.make_unique(1).unwrap();
        *p.cell_mut(unique, 0, 63).unwrap() = Cell::default();
        assert_eq!(p.sequence(), &[id, unique]);
        assert_eq!(p.pattern(id).unwrap().column(0).unwrap()[63], Cell::OFF);
        assert_eq!(
            p.pattern(id).unwrap().column(1).unwrap()[63],
            Cell::default()
        );
    }

    // SPEC.md §4 – Effect lanes och sends
    #[test]
    fn feedback_is_allowed_but_only_master_has_physical_output() {
        let mut p = Project::new(44100, 125, 4, 64).unwrap();
        let a = p.add_lane();
        let b = p.add_lane();
        p.configure_lane(a, None, Some(b)).unwrap();
        p.configure_lane(b, None, Some(a)).unwrap();
        assert!(p.configure_lane(a, None, None).is_none());
        assert!(p.configure_lane(MASTER, None, Some(a)).is_none());
        assert_eq!(p.lanes()[0].destination, None);
    }
}
