use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use synthen::live::MonitorFrame;

const CAPACITY: u64 = 1024;

#[derive(Default)]
struct Slot {
    stamp: AtomicU64,
    generation: AtomicU64,
    signals: [AtomicU32; 4],
}

/// Single audio writer, single UI reader. The writer never touches the read
/// cursor. A stalled reader skips old frames instead of holding up the writer.
pub struct MonitorRing {
    slots: Box<[Slot]>,
    written: AtomicU64,
    read: AtomicU64,
}

impl MonitorRing {
    pub(super) fn new() -> Self {
        Self {
            slots: (0..CAPACITY).map(|_| Slot::default()).collect(),
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
        }
    }

    pub fn push(&self, (generation, signals): MonitorFrame) {
        let index = self.written.load(SeqCst);
        let slot = &self.slots[(index % CAPACITY) as usize];
        // Odd stamps denote an in-progress overwrite. All fields are atomic
        // and share a total order so the reader can reject torn frames.
        slot.stamp.store(index.wrapping_mul(2) | 1, SeqCst);
        slot.generation.store(generation, SeqCst);
        for (dst, sample) in slot.signals.iter().zip(signals) {
            dst.store(sample.to_bits(), SeqCst);
        }
        let end = index.wrapping_add(1);
        slot.stamp.store(end.wrapping_mul(2), SeqCst);
        self.written.store(end, SeqCst);
    }

    pub fn len(&self) -> usize {
        self.written
            .load(SeqCst)
            .wrapping_sub(self.read.load(SeqCst))
            .min(CAPACITY) as usize
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn pop(&self) -> Option<MonitorFrame> {
        let written = self.written.load(SeqCst);
        let available = written.wrapping_sub(self.read.load(SeqCst)).min(CAPACITY);
        if available == 0 {
            return None;
        }
        let index = written.wrapping_sub(available);
        let slot = &self.slots[(index % CAPACITY) as usize];
        let end = index.wrapping_add(1);
        let stamp = end.wrapping_mul(2);
        self.read.store(end, SeqCst);
        if slot.stamp.load(SeqCst) != stamp {
            return None;
        }
        let generation = slot.generation.load(SeqCst);
        let samples = slot
            .signals
            .each_ref()
            .map(|s| f32::from_bits(s.load(SeqCst)));
        (slot.stamp.load(SeqCst) == stamp).then_some((generation, samples))
    }
}

// SPEC.md §5 – XY och oscilloskop i Panel
#[test]
fn stalled_display_receives_latest_frames_in_order() {
    let ring = MonitorRing::new();
    for n in 0..3 * CAPACITY {
        ring.push((n, [n as f32; 4]));
    }
    for n in 2 * CAPACITY..3 * CAPACITY {
        assert_eq!(ring.pop(), Some((n, [n as f32; 4])));
    }
    assert!(ring.is_empty());
}
