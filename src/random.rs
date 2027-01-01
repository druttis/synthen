use std::sync::atomic::{AtomicU32, Ordering};

// Only player construction touches the shared counter. Odd seeds stay odd.
pub(crate) fn fresh_seed() -> u64 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(2, Ordering::Relaxed).into()
}

#[derive(Clone, Copy)]
pub struct Random(i32);

impl Default for Random {
    fn default() -> Self {
        Self::new(fresh_seed())
    }
}

impl Random {
    pub fn new(seed: u64) -> Self {
        let state = (seed ^ (seed >> 32)) as i32;
        Self((if state == 0 { 1 } else { state }).wrapping_mul(0x9e37_79b9_u32 as i32))
    }

    pub fn sample(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(125).wrapping_add(1);
        (self.0 >> 16) as f32 * (1.0 / 32768.0)
    }
}

/// Shared by the Pre, Voice and Post stages of one render. Allocate on the
/// control thread, before processing audio. A new player resets both streams.
pub struct PlayerState {
    rng: Random,
    project: Option<Box<ProjectMemory>>,
}

pub const PROJECT_WORDS: usize = 1024;

#[derive(Default)]
struct Transport {
    words: [u32; 14],
    row_start: u64,
    row_length: u64,
    sample_length: u64,
}

struct ProjectMemory {
    transport: Transport,
    fx: Vec<f32>,
    words: [u32; PROJECT_WORDS],
    written: [u64; PROJECT_WORDS / 64],
    // Bit masks of accumulator words to invalidate at the next sample boundary.
    accum: [u64; PROJECT_WORDS / 64],
    accum_groups: u32,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self::new(fresh_seed())
    }
}

impl PlayerState {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Random::new(seed),
            project: Some(Box::new(ProjectMemory {
                transport: Transport::default(),
                fx: Vec::new(),
                words: [0; PROJECT_WORDS],
                written: [0; PROJECT_WORDS / 64],
                accum: [0; PROJECT_WORDS / 64],
                accum_groups: 0,
            })),
        }
    }

    // Temporarily detach the owner when a voice processes its own stream.
    // Moving the box never copies the word bank or allocates on the audio thread.
    pub(crate) fn take(&mut self) -> Self {
        Self {
            rng: self.rng,
            project: self.project.take(),
        }
    }

    pub fn sample(&mut self) -> f32 {
        self.rng.sample()
    }

    pub fn transport_word(&self, slot: u8) -> u32 {
        self.project.as_ref().unwrap().transport.words[usize::from(slot)]
    }

    /// Row boundaries and sample indices are relative to the current loop.
    /// The caller supplies the original pattern ID, before any export blocking.
    #[allow(clippy::too_many_arguments)]
    pub fn set_transport_row(
        &mut self,
        rpb: u32,
        song_len: usize,
        pat_len: usize,
        sample_len: u64,
        line: usize,
        pattern: usize,
        start: u64,
        end: u64,
    ) {
        let t = &mut self.project.as_mut().unwrap().transport;
        t.row_start = start;
        t.row_length = end - start;
        t.sample_length = sample_len;
        t.words[..5].copy_from_slice(&[
            rpb,
            song_len as u32,
            pat_len as u32,
            (song_len * pat_len) as u32,
            sample_len as u32,
        ]);
        t.words[6..10].copy_from_slice(&[
            (line / pat_len) as u32,
            pattern as u32,
            (line % pat_len) as u32,
            line as u32,
        ]);
    }

    /// Update before pre_sample so all stages read the same transport frame.
    pub fn set_transport_sample(&mut self, sample: u64, rate: u32) {
        let t = &mut self.project.as_mut().unwrap().transport;
        let phase =
            (((sample - t.row_start) as f64 / t.row_length as f64) as f32).min(1.0f32.next_down());
        let progress = if t.sample_length <= 1 {
            0.
        } else {
            (sample as f64 / (t.sample_length - 1) as f64) as f32
        };
        t.words[5] = sample as u32;
        t.words[10] = (sample as f32 / rate as f32).to_bits();
        t.words[11] = phase.to_bits();
        t.words[12] = ((t.words[9] as f32 + phase) / t.words[0] as f32).to_bits();
        t.words[13] = progress.to_bits();
    }

    /// Reserve the input bank on the control thread, before processing audio.
    pub fn set_fx_words(&mut self, words: &[f32]) {
        let fx = &mut self.project.as_mut().unwrap().fx;
        fx.resize(words.len(), 0.);
        fx.copy_from_slice(words);
    }

    pub fn fx_mix(&mut self) -> &mut [f32] {
        &mut self.project.as_mut().unwrap().fx
    }

    pub fn fx_word(&self, offset: usize) -> f32 {
        self.project
            .as_ref()
            .unwrap()
            .fx
            .get(offset)
            .copied()
            .unwrap_or(0.)
    }

    /// Invalidate the previous layout as one atomic patch-bank replacement.
    pub fn reset_project(&mut self) {
        let memory = self.project.as_mut().unwrap();
        memory.written.fill(0);
        memory.accum.fill(0);
        memory.accum_groups = 0;
    }

    /// Call once before running the first patch of a shared stereo frame.
    /// Invalid accumulator words read as their declared initial value (+0).
    pub fn begin_sample(&mut self) {
        let memory = self.project.as_mut().unwrap();
        let mut groups = memory.accum_groups;
        while groups != 0 {
            let group = groups.trailing_zeros() as usize;
            memory.written[group] &= !memory.accum[group];
            groups &= groups - 1;
        }
    }

    pub(crate) fn accum_write(&mut self, offset: usize, bits: u32) {
        self.project_write(offset, bits);
        let memory = self.project.as_mut().unwrap();
        memory.accum[offset / 64] |= 1 << (offset % 64);
        memory.accum_groups |= 1 << (offset / 64);
    }

    pub(crate) fn project_read(&self, offset: usize, initial: u32) -> u32 {
        let memory = self.project.as_ref().unwrap();
        if memory.written[offset / 64] & (1 << (offset % 64)) == 0 {
            initial
        } else {
            memory.words[offset]
        }
    }

    pub(crate) fn project_write(&mut self, offset: usize, bits: u32) {
        let memory = self.project.as_mut().unwrap();
        memory.words[offset] = bits;
        memory.written[offset / 64] |= 1 << (offset % 64);
    }
}

// SPEC.md §110 – Transport och låtkonstanter
#[test]
fn transport_can_seek_without_replaying_samples() {
    let mut state = PlayerState::new(1);
    assert!((0..14).all(|slot| state.transport_word(slot) == 0));
    state.set_transport_row(4, 3, 8, 240, 20, 7, 200, 210);
    state.set_transport_sample(205, 100);
    assert_eq!(state.transport_word(6), 2);
    assert_eq!(state.transport_word(7), 7);
    assert_eq!(state.transport_word(8), 4);
    assert_eq!(state.transport_word(11), 0.5f32.to_bits());
    state.set_transport_row(4, 1, 1, 1, 0, 0, 0, 1);
    state.set_transport_sample(0, 100);
    assert!((5..14).all(|slot| state.transport_word(slot) == 0));
}
