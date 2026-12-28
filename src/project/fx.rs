use super::{MASTER, Patch, PatchId, Project};
use serde::{Deserialize, Serialize};

/// The permanent stereo pair uses words 0 and 1. Stable IDs are never
/// physical addresses. Resolve them once when building a player.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FxInput {
    pub id: u32,
    pub name: String,
    pub mono: bool,
}

fn width(input: &FxInput) -> usize {
    if input.mono { 1 } else { 2 }
}

pub fn fx_offset(inputs: &[FxInput], id: u32) -> Option<usize> {
    if id == 0 {
        return Some(0);
    }
    let mut offset = 2;
    for input in inputs {
        if input.id == id {
            return Some(offset);
        }
        offset += width(input);
    }
    None
}

/// Add a *finished* track, after its Last Track tap. Keep f32 rounding
/// between the horizontal sum, downmix and destination accumulation.
pub fn add_fx_pair(words: &mut [f32], (offset, mono): (usize, bool), audio: [f32; 2]) {
    let [l, r] = audio.map(|v| if v.is_finite() { v } else { 0. });
    if mono {
        words[offset] += (l + r) * 0.5;
    } else {
        words[offset] += l;
        words[offset + 1] += r;
    }
}

impl Project {
    pub fn fx_route(&self, track: usize) -> (usize, bool) {
        let id = self.track_input(track);
        let offset = fx_offset(&self.fx_inputs, id).expect("validated FX input");
        (offset, self.fx_inputs.iter().any(|i| i.id == id && i.mono))
    }

    pub fn enable_shared_fx(&mut self) {
        self.shared_fx = true;
        self.track_returns.fill(None);
        self.lane_returns.fill(None);
    }

    pub fn shared_fx(&self) -> bool {
        self.shared_fx
    }

    pub fn insert_patch_before_master(&mut self, name: impl Into<String>) -> PatchId {
        let Some(id) = self.lanes[MASTER.index()].patch.filter(|_| self.shared_fx) else {
            return self.add_patch(name);
        };
        self.patches.insert(id.index(), Patch { name: name.into() });
        for patch in self
            .tracks
            .iter_mut()
            .map(|t| &mut t.patch)
            .chain(self.lanes.iter_mut().filter_map(|l| l.patch.as_mut()))
        {
            if patch.0 >= id.0 {
                patch.0 += 1;
            }
        }
        id
    }

    pub fn fx_inputs(&self) -> &[FxInput] {
        &self.fx_inputs
    }

    pub fn fx_words(&self) -> usize {
        2 + self.fx_inputs.iter().map(width).sum::<usize>()
    }

    pub fn set_fx_inputs(&mut self, mut inputs: Vec<FxInput>) -> Result<(), String> {
        if self.lanes.len() != 1 {
            return Err("Shared FX requires a single Master".into());
        }
        inputs.sort_by_key(|input| input.id);
        let mut last_id = 0;
        let mut words = 2;
        let mut names = std::collections::BTreeSet::from(["stereo in".to_string()]);
        for input in &mut inputs {
            if input.id == last_id {
                return Err("Duplicate or reserved FX input ID".into());
            }
            input.name = input.name.trim().to_owned();
            if input.name.is_empty()
                || input.name.chars().count() > 24
                || input.name.chars().any(char::is_control)
            {
                return Err("FX input name must have 1–24 printable characters".into());
            }
            if !names.insert(input.name.to_lowercase()) {
                return Err("FX input name already in use".into());
            }
            last_id = input.id;
            words += width(input);
        }
        if words > u16::MAX as usize {
            return Err("Too many FX input channels".into());
        }
        self.enable_shared_fx();
        for dest in &mut self.track_inputs {
            if *dest != 0 && inputs.binary_search_by_key(dest, |input| input.id).is_err() {
                *dest = 0;
            }
        }
        self.fx_inputs = inputs;
        Ok(())
    }

    pub fn track_input(&self, track: usize) -> u32 {
        self.track_inputs[track]
    }

    pub fn set_track_input(&mut self, track: usize, id: u32) -> Option<()> {
        fx_offset(&self.fx_inputs, id)?;
        *self.track_inputs.get_mut(track)? = id;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Track;
    fn input(id: u32, name: &str) -> FxInput {
        FxInput {
            id,
            name: name.into(),
            mono: id == 5,
        }
    }
    // SPEC.md §38.2 – Spårbindningar
    #[test]
    fn ids_survive_editing_and_roundtrip_without_following_instruments() {
        let mut p = Project::new(48000, 125, 4, 16).unwrap();
        let patch = p.add_patch("Shared");
        let track = Track {
            patch,
            label: Default::default(),
            destination: MASTER,
        };
        p.add_track(track.clone()).unwrap();
        p.add_track(track.clone()).unwrap();
        p.set_fx_inputs(vec![input(9, "Wide"), input(5, "Room")])
            .unwrap();
        p.set_track_input(0, 9).unwrap();
        p.set_track_input(1, 5).unwrap();
        p.insert_track(1, track).unwrap();
        assert_eq!(p.track_inputs, [9, 0, 5]);
        let second = p.insert_patch_before_master("Other");
        p.set_track_patch(2, second).unwrap();
        p.remove_track(1).unwrap();
        p.set_fx_inputs(vec![input(5, "Delay"), input(9, "Wide")])
            .unwrap();
        let doc = serde_json::to_value(&p).unwrap();
        let mut saved: Project = serde_json::from_value(doc.clone()).unwrap();
        assert_eq!(saved.fx_route(0), (3, false));
        assert_eq!(saved.fx_route(1), (2, true));
        assert_eq!(saved.fx_words(), 5);
        saved.set_fx_inputs(vec![input(9, "Wide")]).unwrap();
        assert_eq!(saved.track_inputs, [9, 0]);
        assert_eq!(saved.fx_route(0), (2, false));
        let mut invalid = doc;
        invalid["track_inputs"][0] = serde_json::json!(12);
        assert!(serde_json::from_value::<Project>(invalid).is_err());
    }
    // SPEC.md §38.2 – Spårbindningar
    #[test]
    fn bad_names_or_ids_leave_previous_inputs_untouched() {
        let mut p = Project::new(48000, 125, 4, 16).unwrap();
        p.set_fx_inputs(vec![input(7, "  Delay  ")]).unwrap();
        for extra in [
            input(7, "Room"),
            input(0, "Extra"),
            input(8, "stereo IN"),
            input(8, "DELAY"),
            input(8, "	"),
            input(
                8, "a
b",
            ),
            input(8, &"å".repeat(25)),
        ] {
            assert!(p.set_fx_inputs(vec![input(7, "Delay"), extra]).is_err());
            assert_eq!(p.fx_inputs(), [input(7, "Delay")]);
        }
    }
}
