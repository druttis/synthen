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
        Self(if state == 0 { 1 } else { state })
    }

    pub fn sample(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(16807);
        self.0 as f32 * (1.0 / 2147483648.0)
    }
}
