use super::{Bus, Pool};
use crossbeam_queue::ArrayQueue;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use synthen::cell::Cell;

type Columns = [[Cell; 64]; 4];

struct Song {
    generation: u64,
    pools: Vec<Pool>,
    columns: Columns,
    numerator: u64,
    denominator: u64,
    row: u64,
    sample: u64,
    next: u64,
}

pub(super) struct Playback {
    starts: ArrayQueue<Box<Song>>,
    retired: ArrayQueue<Box<Song>>,
    changes: ArrayQueue<(u64, usize, usize, Cell)>,
    // Low six bits are the visible row. Zero stops even a queued start.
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
            generation: AtomicU64::new(64),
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
        columns: Columns,
        rate: u32,
        bpm: u32,
    ) -> Result<(), String> {
        if pools.len() != 4 || !(30..=300).contains(&bpm) || rate as u64 * 60 < bpm as u64 * 4 {
            return Err("Invalid track count or playback timing".into());
        }
        let p = &self.playback;
        p.collect();
        let generation = p.generation.fetch_add(64, SeqCst);
        let song = Box::new(Song {
            generation,
            pools,
            columns,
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

    pub fn change(&self, track: usize, row: usize, cell: Cell) -> Result<(), String> {
        if track >= 4 || row >= 64 {
            return Err("Invalid tracker cell".into());
        }
        let generation = self.playback.position.load(SeqCst) & !63;
        if generation != 0 {
            self.playback
                .changes
                .push((generation, track, row, cell))
                .map_err(|_| "Tracker queue busy")?;
        }
        Ok(())
    }

    pub fn playing_row(&self) -> Option<usize> {
        let pos = self.playback.position.load(SeqCst);
        (pos != 0).then_some((pos & 63) as usize)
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
            .is_some_and(|s| s.generation != (p.position.load(SeqCst) & !63))
            && !p.retired.is_full()
            && let Some(old) = self.song.take()
        {
            assert!(p.retired.push(old).is_ok());
        }
        Self::apply_changes(p, changes, self.song.as_deref_mut());
    }

    fn apply_changes(p: &Playback, changes: usize, mut current: Option<&mut Song>) {
        for _ in 0..changes {
            if let Some((generation, track, row, cell)) = p.changes.pop()
                && let Some(song) = &mut current
                && song.generation == generation
            {
                song.columns[track][row] = cell;
            }
        }
    }

    pub(super) fn mix(&mut self, p: &Playback, mix: &mut [f32; 2]) {
        let Some(song) = &mut self.song else { return };
        let position = p.position.load(SeqCst);
        if position & !63 != song.generation {
            return;
        }
        if song.sample == song.next {
            // Catch edits arriving after the start of this audio buffer.
            let changes = p.changes.len();
            if changes != 0 && p.position.load(SeqCst) == position {
                Self::apply_changes(p, changes, Some(song));
            }
            let row = (song.row % 64) as usize;
            for (pool, column) in song.pools.iter_mut().zip(&song.columns) {
                pool.row(column[row]);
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

    // SPEC.md §2 – Första spelbara trackervyn, Projekt och tid
    #[test]
    fn loop_timing_is_absolute_and_empty_first_row_keeps_gate() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut t = Transport::default();
        let mut columns = [[Cell::default(); 64]; 4];
        columns[2][63] = Cell::note(49, 64).unwrap();
        columns[2][1] = Cell::OFF;
        bus.play(pools(), columns, 100, 127).unwrap();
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
        bus.play(pools(), columns, 100, 125).unwrap();
        bus.send(Event::On {
            key: 1,
            note: 60,
            velocity: 32,
        });
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame[0], 0.625);
        bus.change(0, 0, Cell::OFF).unwrap();
        bus.change(3, 1, Cell::OFF).unwrap();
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
        bus.play(pools(), columns, 100, 125).unwrap();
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
        bus.play(pools(), columns, 100, 125).unwrap();
        bus.change(0, 0, Cell::OFF).unwrap();
        bus.stop();
        bus.play(pools(), columns, 100, 125).unwrap();
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame[0], 1.);
        for _ in 0..bus.playback.changes.capacity() {
            bus.change(0, 0, Cell::OFF).unwrap();
        }
        assert!(bus.change(0, 0, Cell::OFF).is_err());
        bus.stop();
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame, [0.; 2]);
    }
}
