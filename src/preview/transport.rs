use super::{Bus, Pool};
use crossbeam_queue::ArrayQueue;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use synthen::cell::Cell;

const ROW_MASK: u64 = u32::MAX as u64;
const GENERATION_STEP: u64 = ROW_MASK + 1;

type Columns = [[Cell; 64]; 4];

struct Song {
    generation: u64,
    pools: Vec<Pool>,
    columns: Vec<Columns>,
    sequence: Vec<usize>,
    numerator: u64,
    denominator: u64,
    row: u64,
    sample: u64,
    next: u64,
}

pub(super) struct Playback {
    starts: ArrayQueue<Box<Song>>,
    retired: ArrayQueue<Box<Song>>,
    changes: ArrayQueue<(u64, usize, usize, usize, Cell)>,
    patterns: AtomicUsize,
    // Low 32 bits are the absolute row within the current loop. Zero stops even a queued start.
    position: AtomicU64,
    generation: AtomicU64,
}

impl Playback {
    pub(super) fn new() -> Self {
        Self {
            starts: ArrayQueue::new(1),
            retired: ArrayQueue::new(4),
            changes: ArrayQueue::new(512),
            position: AtomicU64::new(0),
            generation: AtomicU64::new(GENERATION_STEP),
            patterns: AtomicUsize::new(0),
        }
    }

    pub(super) fn collect(&self) {
        while self.retired.pop().is_some() {}
    }
}

impl Bus {
    pub fn play(
        &self,
        pools: Vec<Pool>,
        columns: Vec<Columns>,
        sequence: Vec<usize>,
        rate: u32,
        bpm: u32,
    ) -> Result<(), String> {
        if pools.len() != 4 || !(30..=300).contains(&bpm) || rate as u64 * 60 < bpm as u64 * 4 {
            return Err("Invalid track count or playback timing".into());
        }
        if sequence.is_empty()
            || sequence.len() as u64 > GENERATION_STEP / 64
            || sequence.iter().any(|&id| id >= columns.len())
        {
            return Err("Invalid pattern sequence".into());
        }
        let p = &self.playback;
        p.collect();
        let mut generation = p.generation.fetch_add(GENERATION_STEP, SeqCst);
        if generation == 0 {
            generation = p.generation.fetch_add(GENERATION_STEP, SeqCst);
        }
        p.patterns.store(columns.len(), SeqCst);
        let song = Box::new(Song {
            generation,
            pools,
            columns,
            sequence,
            numerator: u64::from(rate) * 60,
            denominator: u64::from(bpm) * 4,
            row: 0,
            sample: 0,
            next: 0,
        });
        // Only the UI issues play commands. A superseded pending song is
        // returned to this thread for destruction instead of reaching audio.
        p.position.store(generation, SeqCst);
        p.starts.force_push(song);
        Ok(())
    }

    pub fn stop(&self) {
        self.playback.position.store(0, SeqCst);
    }

    pub fn change(
        &self,
        pattern: usize,
        track: usize,
        row: usize,
        cell: Cell,
    ) -> Result<(), String> {
        if track >= 4 || row >= 64 {
            return Err("Invalid tracker cell".into());
        }
        let generation = self.playback.position.load(SeqCst) & !ROW_MASK;
        if generation != 0 {
            if pattern >= self.playback.patterns.load(SeqCst) {
                return Err("Unknown pattern".into());
            }
            self.playback
                .changes
                .push((generation, pattern, track, row, cell))
                .map_err(|_| "Tracker queue busy")?;
        }
        Ok(())
    }

    pub fn playing_row(&self) -> Option<usize> {
        let pos = self.playback.position.load(SeqCst);
        (pos != 0).then_some((pos & ROW_MASK) as usize)
    }
}

#[derive(Default)]
pub struct Transport {
    song: Option<Box<Song>>,
}

impl Transport {
    pub(super) fn voices(&self) -> usize {
        self.song
            .as_ref()
            .map_or(0, |song| song.pools.iter().map(Pool::active).sum())
    }

    pub(super) fn prepare(&mut self, p: &Playback) {
        // Snapshot edits before fetching the pending song, so edits belonging
        // to a concurrent start cannot be consumed before that start.
        let changes = p.changes.len();
        if self.song.is_some() && p.retired.is_full() {
            return;
        }
        if let Some(song) = p.starts.pop()
            && let Some(old) = self.song.replace(song)
        {
            assert!(p.retired.push(old).is_ok());
        }
        if self
            .song
            .as_ref()
            .is_some_and(|s| s.generation != (p.position.load(SeqCst) & !ROW_MASK))
            && !p.retired.is_full()
            && let Some(old) = self.song.take()
        {
            assert!(p.retired.push(old).is_ok());
        }
        Self::apply_changes(p, changes, self.song.as_deref_mut());
    }

    fn apply_changes(p: &Playback, changes: usize, mut current: Option<&mut Song>) {
        for _ in 0..changes {
            if let Some((generation, pattern, track, row, cell)) = p.changes.pop()
                && let Some(song) = &mut current
                && song.generation == generation
            {
                song.columns[pattern][track][row] = cell;
            }
        }
    }

    pub(super) fn mix(&mut self, p: &Playback, mix: &mut [f32; 2]) {
        let Some(song) = &mut self.song else { return };
        let position = p.position.load(SeqCst);
        if position & !ROW_MASK != song.generation {
            return;
        }
        if song.sample == song.next {
            // Catch edits arriving after the start of this audio buffer.
            let changes = p.changes.len();
            if changes != 0 && p.position.load(SeqCst) == position {
                Self::apply_changes(p, changes, Some(song));
            }
            let row = (song.row % (song.sequence.len() as u64 * 64)) as usize;
            let pattern = song.sequence[row / 64];
            for (pool, column) in song.pools.iter_mut().zip(&song.columns[pattern]) {
                pool.row(column[row % 64]);
            }
            // A concurrent stop or restart must not be overwritten by audio.
            let _ =
                p.position
                    .compare_exchange(position, song.generation | row as u64, SeqCst, SeqCst);
            song.row += 1;
            song.next = (u128::from(song.row) * u128::from(song.numerator)
                / u128::from(song.denominator)) as u64;
        }
        for pool in &mut song.pools {
            let [l, r] = pool.sample();
            mix[0] += l;
            mix[1] += r;
        }
        song.sample += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synthen::{live::Event, vm::Graph};

    fn pools() -> Vec<Pool> {
        let mut graph = Graph::default();
        graph
            .add("gtin g, t; vin v; audioout l, r; l = g * v; r = t * v;")
            .unwrap();
        let patch = graph.compile(100).unwrap();
        (0..4).map(|_| Pool::new(&patch, 16).unwrap()).collect()
    }

    // SPEC.md §2 – Redigerbar låtsekvens, Projekt och tid, Noter och velocity
    #[test]
    fn shared_edits_follow_sequence_order_and_wrap_without_timing_drift() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut transport = Transport::default();
        let mut patterns = vec![[[Cell::default(); 64]; 4]; 2];
        patterns[1][1][0] = Cell::note(49, 64).unwrap();
        patterns[0][1][1] = Cell::OFF;
        bus.play(pools(), patterns, vec![1, 0, 1], 100, 127)
            .unwrap();
        let boundary = |row: usize| row * 100 * 60 / (127 * 4);
        for row in 0..=192 {
            let mut frames = vec![0f32; 2 * (boundary(row + 1) - boundary(row))];
            bus.render_with_transport(&mut preview, &mut frames, 2, &mut transport);
            assert_eq!(bus.playing_row(), Some(row % 192));
            let expected = match row {
                0..=64 => 0.5,
                65..=127 => 0.,
                _ => 0.25,
            };
            for frame in frames.as_chunks::<2>().0 {
                assert_eq!(frame[0], expected, "row {row}");
            }
            if row == 0 {
                bus.change(1, 1, 0, Cell::note(53, 32).unwrap()).unwrap();
            }
            if row == 64 {
                assert_eq!(frames[1], 0.);
            }
            if row == 192 {
                assert_eq!(frames[1], 0.5);
            }
        }
    }

    // SPEC.md §2 – Redigerbar låtsekvens
    #[test]
    fn invalid_pattern_references_cannot_start_or_corrupt_playback() {
        let bus = Bus::new();
        let pattern = [[Cell::default(); 64]; 4];
        for sequence in [vec![], vec![0, 1]] {
            assert!(
                bus.play(pools(), vec![pattern], sequence, 100, 125)
                    .is_err()
            );
            assert_eq!(bus.playing_row(), None);
        }
        bus.play(pools(), vec![pattern], vec![0], 100, 125).unwrap();
        assert!(bus.change(1, 0, 0, Cell::OFF).is_err());
    }

    // SPEC.md §2 – Första spelbara trackervyn, Projekt och tid
    #[test]
    fn loop_timing_is_absolute_and_empty_first_row_keeps_gate() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut t = Transport::default();
        let mut columns = [[Cell::default(); 64]; 4];
        columns[2][63] = Cell::note(49, 64).unwrap();
        columns[2][1] = Cell::OFF;
        bus.play(pools(), vec![columns], vec![0], 100, 127).unwrap();
        assert_eq!(bus.playing_row(), Some(0));
        let boundary = |row: usize| row * 100 * 60 / (127 * 4);
        let mut frames = vec![0f32; 2 * boundary(129)];
        bus.render_with_transport(&mut preview, &mut frames, 2, &mut t);
        for (sample, frame) in frames.as_chunks::<2>().0.iter().enumerate() {
            let held = (boundary(63)..boundary(65)).contains(&sample) || sample >= boundary(127);
            assert_eq!(frame[0], if held { 0.5 } else { 0.0 }, "sample {sample}");
        }
        assert_eq!(bus.playing_row(), Some(0));
        assert_eq!(frames[2 * boundary(64) + 1], 0.);
    }

    // SPEC.md §2 – Första spelbara trackervyn, Noter och velocity
    #[test]
    fn cell_edits_apply_at_next_boundary_and_preview_survives_stop() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut t = Transport::default();
        let mut columns = [[Cell::default(); 64]; 4];
        columns[0][0] = Cell::note(49, 32).unwrap();
        columns[3][0] = Cell::note(53, 16).unwrap();
        bus.play(pools(), vec![columns], vec![0], 100, 125).unwrap();
        bus.send(Event::On {
            key: 1,
            note: 60,
            velocity: 32,
        });
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame[0], 0.625);
        bus.change(0, 0, 0, Cell::OFF).unwrap();
        bus.change(0, 3, 1, Cell::OFF).unwrap();
        let mut rest = [0f32; 24];
        bus.render_with_transport(&mut preview, &mut rest, 2, &mut t);
        assert_eq!(rest[20], 0.625);
        assert_eq!(rest[22], 0.5);
        assert_eq!(bus.playing_row(), Some(1));
        bus.stop();
        assert_eq!(bus.playing_row(), None);
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame[0], 0.25);
        assert!(t.song.is_none());
        assert_eq!(bus.playback.retired.len(), 1);
        bus.collect();
        assert!(bus.playback.retired.is_empty());
        bus.play(pools(), vec![columns], vec![0], 100, 125).unwrap();
        bus.send(Event::Panic);
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame, [0.; 2]);
        assert_eq!(bus.playing_row(), None);
    }

    // SPEC.md §2 – Första spelbara trackervyn
    #[test]
    fn rapid_restarts_discard_stale_edits_and_stop_works_with_full_queue() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut t = Transport::default();
        let mut columns = [[Cell::default(); 64]; 4];
        columns[0][0] = Cell::note(49, 0).unwrap();
        bus.play(pools(), vec![columns], vec![0], 100, 125).unwrap();
        bus.change(0, 0, 0, Cell::OFF).unwrap();
        bus.stop();
        bus.play(pools(), vec![columns], vec![0], 100, 125).unwrap();
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame[0], 1.);
        for _ in 0..bus.playback.changes.capacity() {
            bus.change(0, 0, 0, Cell::OFF).unwrap();
        }
        assert!(bus.change(0, 0, 0, Cell::OFF).is_err());
        bus.stop();
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame, [0.; 2]);
    }
}
