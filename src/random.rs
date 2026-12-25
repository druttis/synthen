use std::sync::atomic::{AtomicU64, Ordering};

// Only voice construction touches the shared counter.
pub(crate) fn fresh_seed() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) struct Random(u64);

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

impl Random {
    pub(crate) fn new(seed: u64, node: usize) -> Self {
        // Separate the two indices before mixing so adjacent voices and
        // nodes don't reuse each other's starting points or sample strides.
        Self(mix(seed ^ mix(node as u64)))
    }

    pub(crate) fn sample(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        // Exactly 24 bits so f32 rounding cannot produce 1.0.
        (mix(self.0) >> 40) as f32 * (1.0 / 16777216.0)
    }
}
