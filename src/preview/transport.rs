use super::{Bus, Pool};
use crossbeam_queue::ArrayQueue;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use synthen::cell::Cell;
use synthen::project::{Project, TRACKER_ROWS, TRACKER_RPB, TrackMix};

const ROW_MASK: u64 = u32::MAX as u64;
const GENERATION_STEP: u64 = ROW_MASK + 1;

type Columns = [Vec<Cell>; 4];
type Levels = [[f32; 2]; 4];

// Each lane has at most one destination. Reaching a lane seen during this
// walk identifies exactly the cycle suffix, excluding all incoming branches.
pub fn delayed_lanes(project: &Project) -> Vec<bool> {
    let lanes = project.lanes();
    let mut delayed = vec![false; lanes.len()];
    let mut seen = vec![0; lanes.len()];
    for start in 1..lanes.len() {
        let mut lane = start;
        while lane != 0 && seen[lane] == 0 {
            seen[lane] = start;
            lane = lanes[lane].destination.unwrap().index();
        }
        if seen[lane] == start {
            let mut highest = lane;
            let mut next = lanes[lane].destination.unwrap().index();
            while next != lane {
                highest = highest.max(next);
                next = lanes[next].destination.unwrap().index();
            }
            delayed[highest] = true;
        }
    }
    delayed
}

struct Feedback {
    from: usize,
    to: usize,
    previous: [f32; 2],
}

struct Routing {
    tracks: [usize; 4],
    sums: Vec<[f32; 2]>,
    sends: Vec<(usize, usize)>,
    feedback: Vec<Feedback>,
}

impl Routing {
    fn compile(project: &Project) -> Result<Self, String> {
        if project.tracks().len() != 4 {
            return Err("Expected four tracker tracks".into());
        }
        let lanes = project.lanes();
        if lanes.iter().any(|lane| lane.patch.is_some()) {
            return Err("Lane effect patches are not supported yet".into());
        }
        let delayed = delayed_lanes(project);
        let mut feedback = Vec::new();
        let mut sends = Vec::new();
        let mut incoming = vec![0usize; lanes.len()];
        for (from, lane) in lanes.iter().enumerate().skip(1) {
            let to = lane.destination.unwrap().index();
            if delayed[from] {
                feedback.push(Feedback {
                    from,
                    to,
                    previous: [0.; 2],
                });
            } else {
                incoming[to] += 1;
            }
        }
        let mut ready: Vec<_> = (1..lanes.len()).filter(|&i| incoming[i] == 0).collect();
        while let Some(from) = ready.pop() {
            if !delayed[from] {
                let to = lanes[from].destination.unwrap().index();
                sends.push((from, to));
                incoming[to] -= 1;
                if to != 0 && incoming[to] == 0 {
                    ready.push(to);
                }
            }
        }
        Ok(Self {
            tracks: std::array::from_fn(|i| project.tracks()[i].destination.index()),
            sums: vec![[0.; 2]; lanes.len()],
            sends,
            feedback,
        })
    }

    fn master(&mut self) -> [f32; 2] {
        for edge in &self.feedback {
            for ch in 0..2 {
                self.sums[edge.to][ch] += edge.previous[ch];
            }
        }
        for &(from, to) in &self.sends {
            for ch in 0..2 {
                self.sums[to][ch] += self.sums[from][ch];
            }
        }
        for edge in &mut self.feedback {
            edge.previous = self.sums[edge.from];
        }
        self.sums[0]
    }
}

struct Song {
    routing: Routing,
    generation: u64,
    pools: Vec<Pool>,
    columns: Vec<Columns>,
    rows: usize,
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
    gains: ArrayQueue<Levels>,
    peaks: [[AtomicU64; 2]; 4],
    patterns: AtomicUsize,
    rows: AtomicUsize,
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
            gains: ArrayQueue::new(1),
            peaks: Default::default(),
            position: AtomicU64::new(0),
            generation: AtomicU64::new(GENERATION_STEP),
            patterns: AtomicUsize::new(0),
            rows: AtomicUsize::new(0),
        }
    }

    pub(super) fn collect(&self) {
        while self.retired.pop().is_some() {}
    }
}

impl Bus {
    pub fn set_mix(&self, settings: [TrackMix; 4]) {
        let solo = settings.iter().any(|s| s.solo);
        let gains = settings.map(|s| {
            if s.mute || (solo && !s.solo) {
                return [0.; 2];
            }
            let volume = f32::from(s.volume) / 128.;
            let pan = f32::from(s.pan) / 128.;
            [volume * (1. - pan.max(0.)), volume * (1. + pan.min(0.))]
        });
        // All four tracks change together even when the UI outruns audio.
        self.playback.gains.force_push(gains);
    }

    pub fn take_peaks(&self) -> Levels {
        let p = &self.playback;
        let generation = p.position.load(SeqCst) & !ROW_MASK;
        if generation == 0 {
            return [[0.; 2]; 4];
        }
        p.peaks.each_ref().map(|pair| {
            pair.each_ref().map(|peak| {
                let value = peak.swap(generation, SeqCst);
                if value & !ROW_MASK == generation {
                    f32::from_bits(value as u32)
                } else {
                    0.
                }
            })
        })
    }

    #[cfg(test)]
    pub fn play(
        &self,
        pools: Vec<Pool>,
        columns: Vec<Columns>,
        sequence: Vec<usize>,
        rate: u32,
        bpm: u32,
        rpb: u32,
    ) -> Result<(), String> {
        self.play_routed(
            pools,
            columns,
            sequence,
            rate,
            bpm,
            rpb,
            &Self::test_project(),
        )
    }

    #[cfg(test)]
    fn test_project() -> Project {
        use synthen::project::{Label, MASTER, Track};
        let mut project = Project::new(48000, 125, 4, 64).unwrap();
        let patch = project.add_patch("Test");
        for _ in 0..4 {
            project
                .add_track(Track {
                    label: Label::default(),
                    patch,
                    destination: MASTER,
                })
                .unwrap();
        }
        project
    }

    #[allow(clippy::too_many_arguments)]
    pub fn play_routed(
        &self,
        pools: Vec<Pool>,
        columns: Vec<Columns>,
        sequence: Vec<usize>,
        rate: u32,
        bpm: u32,
        rpb: u32,
        project: &Project,
    ) -> Result<(), String> {
        let numerator = u64::from(rate) * 60;
        let denominator = u64::from(bpm) * u64::from(rpb);
        if pools.len() != 4
            || !(30..=300).contains(&bpm)
            || !TRACKER_RPB.contains(&rpb)
            || numerator < denominator
        {
            return Err("Invalid track count or playback timing".into());
        }
        let rows = columns.first().map_or(0, |pattern| pattern[0].len());
        if !TRACKER_ROWS.contains(&rows)
            || columns.iter().flatten().any(|column| column.len() != rows)
        {
            return Err("Invalid pattern dimensions".into());
        }
        if sequence.is_empty()
            || sequence.len() as u64 > GENERATION_STEP / rows as u64
            || sequence.iter().any(|&id| id >= columns.len())
        {
            return Err("Invalid pattern sequence".into());
        }
        let routing = Routing::compile(project)?;
        let p = &self.playback;
        p.collect();
        let mut generation = p.generation.fetch_add(GENERATION_STEP, SeqCst);
        if generation == 0 {
            generation = p.generation.fetch_add(GENERATION_STEP, SeqCst);
        }
        p.patterns.store(columns.len(), SeqCst);
        p.rows.store(rows, SeqCst);
        for peak in p.peaks.iter().flatten() {
            peak.store(generation, SeqCst);
        }
        let song = Box::new(Song {
            routing,
            generation,
            pools,
            columns,
            sequence,
            rows,
            numerator,
            denominator,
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
        if track >= 4 || row >= TRACKER_ROWS[TRACKER_ROWS.len() - 1] {
            return Err("Invalid tracker cell".into());
        }
        let generation = self.playback.position.load(SeqCst) & !ROW_MASK;
        if generation != 0 {
            if row >= self.playback.rows.load(SeqCst) {
                return Err("Invalid tracker row".into());
            }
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

pub struct Transport {
    song: Option<Box<Song>>,
    gains: Levels,
    peaks: Levels,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            song: None,
            gains: [[1.; 2]; 4],
            peaks: [[0.; 2]; 4],
        }
    }
}

impl Transport {
    pub(super) fn voices(&self) -> usize {
        self.song
            .as_ref()
            .map_or(0, |song| song.pools.iter().map(Pool::active).sum())
    }

    pub(super) fn prepare(&mut self, p: &Playback) {
        self.peaks = [[0.; 2]; 4];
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
        if let Some(gains) = p.gains.pop() {
            self.gains = gains;
        }
    }

    pub(super) fn publish_peaks(&self, p: &Playback) {
        let Some(song) = &self.song else { return };
        // Positive IEEE floats sort by their bit patterns. The high word
        // prevents a late block from a previous song raising new meters.
        for (target, peak) in p.peaks.iter().flatten().zip(self.peaks.iter().flatten()) {
            if *peak > 0. {
                let value = song.generation | u64::from(peak.to_bits());
                let _ = target.try_update(SeqCst, SeqCst, |old| {
                    (old & !ROW_MASK == song.generation && old < value).then_some(value)
                });
            }
        }
    }

    fn apply_changes(p: &Playback, changes: usize, mut current: Option<&mut Song>) {
        for _ in 0..changes {
            if let Some((generation, pattern, track, row, cell)) = p.changes.pop()
                && let Some(song) = &mut current
                && song.generation == generation
                && let Some(columns) = song.columns.get_mut(pattern)
                && let Some(target) = columns[track].get_mut(row)
            {
                *target = cell;
            }
        }
    }

    pub(super) fn mix(&mut self, p: &Playback, mix: &mut [f32; 2]) {
        let Some(song) = &mut self.song else { return };
        let position = p.position.load(SeqCst);
        if position & !ROW_MASK != song.generation {
            return;
        }
        song.routing.sums.fill([0.; 2]);
        if song.sample == song.next {
            // Catch edits arriving after the start of this audio buffer.
            let changes = p.changes.len();
            if changes != 0 && p.position.load(SeqCst) == position {
                Self::apply_changes(p, changes, Some(song));
            }
            let row = (song.row % (song.sequence.len() as u64 * song.rows as u64)) as usize;
            let pattern = song.sequence[row / song.rows];
            for (pool, column) in song.pools.iter_mut().zip(&song.columns[pattern]) {
                pool.row(column[row % song.rows]);
            }
            // A concurrent stop or restart must not be overwritten by audio.
            let _ =
                p.position
                    .compare_exchange(position, song.generation | row as u64, SeqCst, SeqCst);
            song.row += 1;
            song.next = (u128::from(song.row) * u128::from(song.numerator)
                / u128::from(song.denominator)) as u64;
        }
        for (track, pool) in song.pools.iter_mut().enumerate() {
            for (ch, sample) in pool.sample().into_iter().enumerate() {
                let output = sample * self.gains[track][ch];
                if output.is_finite() {
                    self.peaks[track][ch] = self.peaks[track][ch].max(output.abs());
                    song.routing.sums[song.routing.tracks[track]][ch] += output;
                }
            }
        }
        let [left, right] = song.routing.master();
        mix[0] += left;
        mix[1] += right;
        song.sample += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synthen::{live::Event, vm::Graph};

    fn empty(rows: usize) -> Columns {
        std::array::from_fn(|_| vec![Cell::default(); rows])
    }

    // SPEC.md §4 – Routing i trackern, Renderingsordning per sample
    #[test]
    fn empty_lanes_sum_stereo_in_dependency_order_and_reset_each_sample() {
        let mut p = Bus::test_project();
        let a = p.add_lane();
        let b = p.add_lane();
        let c = p.add_lane();
        p.configure_lane(a, None, Some(c)).unwrap();
        p.configure_lane(c, None, Some(b)).unwrap();
        for (track, destination) in [a, c, b].into_iter().enumerate() {
            p.set_track_destination(track, destination).unwrap();
        }
        let bus = Bus::new();
        let pattern = std::array::from_fn(|_| vec![Cell::note(49, 16).unwrap()]);
        bus.play_routed(pools(), vec![pattern], vec![0], 100, 125, 4, &p)
            .unwrap();
        let mut preview = pools().pop().unwrap();
        let mut frames = [0f32; 4];
        bus.render_with_transport(&mut preview, &mut frames, 2, &mut Transport::default());
        assert_eq!(frames, [0.5, 0.5, 0.5, 0.]);
        p.configure_lane(a, p.patch_id(0), Some(c)).unwrap();
        assert!(
            bus.play_routed(pools(), vec![empty(1)], vec![0], 100, 125, 4, &p)
                .is_err()
        );
    }

    // SPEC.md §4 – Routing i trackern, Renderingsordning per sample
    #[test]
    fn cycles_delay_only_the_highest_lane_and_never_reach_master() {
        let mut p = Bus::test_project();
        let branch = p.add_lane();
        let a = p.add_lane();
        let b = p.add_lane();
        let self_send = p.add_lane();
        let feeder = p.add_lane();
        for (from, to) in [
            (branch, b),
            (a, b),
            (b, a),
            (self_send, self_send),
            (feeder, a),
        ] {
            p.configure_lane(from, None, Some(to)).unwrap();
        }
        assert_eq!(delayed_lanes(&p), [false, false, false, true, true, false]);
        p.set_track_destination(0, branch).unwrap();
        p.set_track_destination(1, self_send).unwrap();
        let mut pattern = empty(64);
        pattern[0][0] = Cell::note(49, 64).unwrap();
        pattern[1][0] = Cell::note(49, 32).unwrap();
        let bus = Bus::new();
        bus.play_routed(pools(), vec![pattern], vec![0], 100, 125, 4, &p)
            .unwrap();
        let mut preview = pools().pop().unwrap();
        let mut transport = Transport::default();
        for i in 0..3 {
            let mut frame = [0f32; 2];
            bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
            assert_eq!(frame, [0.; 2]);
            let sums = &transport.song.as_ref().unwrap().routing.sums;
            assert_eq!(
                sums[a.index()],
                [0.5 * i as f32, if i == 0 { 0. } else { 0.5 }]
            );
            assert_eq!(sums[b.index()], [0.5 * (i + 1) as f32, 0.5]);
            assert_eq!(sums[self_send.index()], [0.25 * (i + 1) as f32, 0.25]);
        }
    }

    // SPEC.md §2 – Spårmixer
    #[test]
    fn solo_mute_and_balance_apply_next_block_while_silent_voices_advance() {
        let bus = Bus::new();
        let mut graph = Graph::default();
        graph
            .add("state float x; audioout l,r; x += 0.125; l = x; r = -x;")
            .unwrap();
        let patch = graph.compile(48000).unwrap();
        let tracks = (0..4).map(|_| Pool::new(&patch, 1).unwrap()).collect();
        let mut settings = [TrackMix::default(); 4];
        settings[0].volume = 64;
        settings[0].pan = -64;
        settings[1].pan = 128;
        settings[2].mute = true;
        for s in &mut settings[..3] {
            s.solo = true;
        }
        bus.set_mix(settings);
        let pattern = std::array::from_fn(|_| vec![Cell::note(49, 128).unwrap()]);
        bus.play(tracks, vec![pattern], vec![0], 48000, 125, 4)
            .unwrap();
        let mut preview = pools().pop().unwrap();
        let mut t = Transport::default();
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame, [0.0625, -0.15625]);
        assert_eq!(
            bus.take_peaks(),
            [[0.0625, 0.03125], [0., 0.125], [0.; 2], [0.; 2]]
        );
        assert_eq!(bus.take_peaks(), [[0.; 2]; 4]);

        settings = [TrackMix::default(); 4];
        settings[2].solo = true;
        settings[2].pan = -128;
        settings[3].solo = true;
        settings[3].pan = 64;
        bus.set_mix(settings);
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame, [0.375, -0.25]);
        assert_eq!(
            bus.take_peaks(),
            [[0.; 2], [0.; 2], [0.25, 0.], [0.125, 0.25]]
        );
    }

    // SPEC.md §2 – Spårmixer
    #[test]
    fn peaks_accumulate_across_blocks_and_exclude_preview_and_old_songs() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut t = Transport::default();
        let mut pattern = empty(64);
        pattern[0][0] = Cell::note(49, 128).unwrap();
        bus.play(pools(), vec![pattern], vec![0], 100, 125, 4)
            .unwrap();
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        bus.set_mix(
            [TrackMix {
                volume: 0,
                ..TrackMix::default()
            }; 4],
        );
        bus.send(Event::On {
            key: 1,
            note: 60,
            velocity: 32,
        });
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        assert_eq!(frame, [0.25, 0.25]);
        assert_eq!(bus.take_peaks(), [[1.; 2], [0.; 2], [0.; 2], [0.; 2]]);
        bus.set_mix([TrackMix::default(); 4]);
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut t);
        bus.stop();
        assert_eq!(bus.take_peaks(), [[0.; 2]; 4]);
        bus.play(pools(), vec![empty(64)], vec![0], 100, 125, 4)
            .unwrap();
        t.publish_peaks(&bus.playback);
        assert_eq!(bus.take_peaks(), [[0.; 2]; 4]);
    }

    // SPEC.md §2 – Tidsinställningar i trackern, Projekt och tid
    #[test]
    fn live_edits_at_last_row_and_loop_boundaries_follow_project_timing() {
        for (rows, rpb, bpm) in [(1usize, 1usize, 137usize), (8, 8, 173), (256, 32, 127)] {
            let bus = Bus::new();
            let mut preview = pools().pop().unwrap();
            let mut transport = Transport::default();
            let mut patterns = vec![empty(rows); 2];
            patterns[1][2][0] = Cell::OFF;
            bus.play(pools(), patterns, vec![0, 1], 100, bpm as u32, rpb as u32)
                .unwrap();
            assert!(bus.change(0, 2, rows, Cell::OFF).is_err());
            bus.change(0, 2, rows - 1, Cell::note(49, 64).unwrap())
                .unwrap();
            let boundary = |row: usize| row * 100 * 60 / (bpm * rpb);
            for row in 0..=rows * 6 {
                let mut frames = vec![0f32; 2 * (boundary(row + 1) - boundary(row))];
                bus.render_with_transport(&mut preview, &mut frames, 2, &mut transport);
                let pos = row % (2 * rows);
                assert_eq!(bus.playing_row(), Some(pos));
                let level = if pos == rows - 1 { 0.5 } else { 0. };
                assert!(
                    frames.as_chunks::<2>().0.iter().all(|f| f[0] == level),
                    "row {row}, length {rows}"
                );
            }
        }
    }

    // SPEC.md §2 – Tidsinställningar i trackern
    #[test]
    fn invalid_timing_and_mismatched_columns_are_rejected() {
        let bus = Bus::new();
        for (rows, rpb) in [(0, 4), (3, 4), (512, 4), (16, 0), (16, 3), (16, 64)] {
            assert!(
                bus.play(pools(), vec![empty(rows)], vec![0], 48000, 125, rpb)
                    .is_err()
            );
        }
        let mut patterns = vec![empty(8); 2];
        patterns[1][3].pop();
        assert!(bus.play(pools(), patterns, vec![0], 48000, 125, 4).is_err());
        assert_eq!(bus.playing_row(), None);
    }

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
        let mut patterns = vec![empty(64); 2];
        patterns[1][1][0] = Cell::note(49, 64).unwrap();
        patterns[0][1][1] = Cell::OFF;
        bus.play(pools(), patterns, vec![1, 0, 1], 100, 127, 4)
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
        let pattern = empty(64);
        for sequence in [vec![], vec![0, 1]] {
            assert!(
                bus.play(pools(), vec![pattern.clone()], sequence, 100, 125, 4)
                    .is_err()
            );
            assert_eq!(bus.playing_row(), None);
        }
        bus.play(pools(), vec![pattern], vec![0], 100, 125, 4)
            .unwrap();
        assert!(bus.change(1, 0, 0, Cell::OFF).is_err());
    }

    // SPEC.md §2 – Första spelbara trackervyn, Projekt och tid
    #[test]
    fn loop_timing_is_absolute_and_empty_first_row_keeps_gate() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut t = Transport::default();
        let mut columns = empty(64);
        columns[2][63] = Cell::note(49, 64).unwrap();
        columns[2][1] = Cell::OFF;
        bus.play(pools(), vec![columns], vec![0], 100, 127, 4)
            .unwrap();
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
        let mut columns = empty(64);
        columns[0][0] = Cell::note(49, 32).unwrap();
        columns[3][0] = Cell::note(53, 16).unwrap();
        bus.play(pools(), vec![columns.clone()], vec![0], 100, 125, 4)
            .unwrap();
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
        bus.play(pools(), vec![columns], vec![0], 100, 125, 4)
            .unwrap();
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
        let mut columns = empty(64);
        columns[0][0] = Cell::note(49, 0).unwrap();
        bus.play(pools(), vec![columns.clone()], vec![0], 100, 125, 4)
            .unwrap();
        bus.change(0, 0, 0, Cell::OFF).unwrap();
        bus.stop();
        bus.play(pools(), vec![columns], vec![0], 100, 125, 4)
            .unwrap();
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
