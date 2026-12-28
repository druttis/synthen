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

struct ProjectMemory {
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
