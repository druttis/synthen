use super::{Bus, ControlBatch, Pool};
use crossbeam_queue::ArrayQueue;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use synthen::cell::Cell;
use synthen::project::{Project, TRACKER_ROWS, TRACKER_RPB};
use synthen::random::PlayerState as Random;
use synthen::vm::{Frame, Voice};

const ROW_MASK: u64 = u32::MAX as u64;
const GENERATION_STEP: u64 = ROW_MASK + 1;

type Columns = Vec<Vec<Cell>>;

#[cfg(test)]
use synthen::routing::delayed_lanes;

struct Feedback {
    from: usize,
    to: usize,
    previous: [f32; 2],
}

struct Routing {
    pre_sample: Option<Voice<()>>,
    returns: synthen::routing::Returns,
    random: Random,
    patches: Vec<Option<usize>>,
    voices: Vec<Option<Voice<()>>>,
    tracks: Vec<usize>,
    fx_routes: Vec<(usize, bool)>,
    sums: Vec<[f32; 2]>,
    sends: Vec<(usize, usize)>,
    feedback: Vec<Feedback>,
}

fn compile_pre_sample(project: &Project, rate: u32) -> Result<Option<Voice<()>>, String> {
    let Some(graph) = synthen::vm::Graph::pre_sample(project.project_code())? else {
        return Ok(None);
    };
    let graph = graph.with_bpm(project.bpm());
    Ok(Some(
        graph.compile_for_editor(rate, 1)?.voice().into_shared(),
    ))
}

impl Routing {
    fn set_bpm(&mut self, bpm: u32) {
        for voice in self.voices.iter_mut().flatten().chain(&mut self.pre_sample) {
            voice.set_bpm(bpm);
        }
    }

    #[cfg(test)]
    fn compile(project: &Project, voices: Vec<Option<Voice>>) -> Result<Self, String> {
        Self::compile_at_rate(project, voices, project.sample_rate())
    }

    fn compile_at_rate(
        project: &Project,
        voices: Vec<Option<Voice>>,
        rate: u32,
    ) -> Result<Self, String> {
        if project.tracks().is_empty() {
            return Err("Expected at least one track".into());
        }
        let lanes = project.lanes();
        if voices.len() != lanes.len()
            || lanes
                .iter()
                .zip(&voices)
                .any(|(lane, voice)| lane.patch.is_some() != voice.is_some())
        {
            return Err("Lane voices do not match routing".into());
        }
        let (order, delayed) = synthen::routing::lane_order(project);
        let mut feedback = Vec::new();
        let mut sends = Vec::new();
        for from in order.into_iter().filter(|&i| i != 0) {
            let to = lanes[from].destination.unwrap().index();
            if delayed[from] {
                feedback.push(Feedback {
                    from,
                    to,
                    previous: [0.; 2],
                });
            } else {
                sends.push((from, to));
            }
        }
        let mut random = Random::default();
        let lines = project.sequence().len() * project.rows();
        random.set_transport_row(
            project.rows_per_beat(),
            project.sequence().len(),
            project.rows(),
            project.sample_at_row(lines as u64).unwrap_or(0),
            0,
            0,
            0,
            1,
        );
        let mut fx_routes = Vec::new();
        if !project.fx_inputs().is_empty() {
            random.set_fx_words(&vec![0.; project.fx_words()]);
            fx_routes = (0..project.tracks().len())
                .map(|i| project.fx_route(i))
                .collect();
        }
        Ok(Self {
            fx_routes,
            pre_sample: compile_pre_sample(project, rate)?,
            returns: synthen::routing::Returns::new(project),
            random,
            patches: project
                .routing_patches()
                .map(|patch| patch.map(|id| id.index()))
                .collect(),
            voices: voices
                .into_iter()
                .map(|voice| voice.map(Voice::into_shared))
                .collect(),
            tracks: project
                .tracks()
                .iter()
                .map(|t| t.destination.index())
                .collect(),
            sums: vec![[0.; 2]; lanes.len()],
            sends,
            feedback,
        })
    }

    fn begin_sample(&mut self) {
        self.random.begin_sample();
        self.sums.fill([0.; 2]);
        self.random.fx_mix().fill(0.);
        if let Some(voice) = &mut self.pre_sample {
            voice.process_with_random(
                &mut Frame {
                    gate: true,
                    trigger: false,
                    note: 0,
                    velocity: 1.,
                    audio: [0.; 2],
                },
                &mut self.random,
            );
        }
    }

    fn process(
        voice: &mut Option<Voice<()>>,
        audio: [f32; 2],
        random: &mut Random,
        returns: &mut synthen::routing::Returns,
        lane: usize,
    ) -> [f32; 2] {
        let Some(voice) = voice else {
            returns.record(lane, audio);
            return audio;
        };
        voice.set_last_fx(returns.lane(lane));
        // A lane is always scheduled, regardless of the previous active output.
        let out = voice
            .process_with_random(
                &mut Frame {
                    gate: true,
                    trigger: false,
                    note: 0,
                    velocity: 1.,
                    audio,
                },
                random,
            )
            .audio;
        returns.record(lane, out);
        out
    }

    fn set_control(&mut self, patch: usize, node: usize, input: usize, value: f32) {
        for (&id, voice) in self.patches.iter().zip(&mut self.voices) {
            if id == Some(patch)
                && let Some(voice) = voice
            {
                voice.set_port(node, input, value);
            }
        }
    }

    fn send(&mut self, track: usize, audio: [f32; 2]) {
        // Preview selection can advance before a queued routing replacement.
        let Some(&lane) = self.tracks.get(track) else {
            return;
        };
        if let Some(&route) = self.fx_routes.get(track) {
            synthen::project::add_fx_pair(self.random.fx_mix(), route, audio);
            return;
        }
        let sum = &mut self.sums[lane];
        for (channel, sample) in sum.iter_mut().zip(audio) {
            if sample.is_finite() {
                *channel += sample;
            }
        }
    }

    fn master(&mut self) -> [f32; 2] {
        if !self.fx_routes.is_empty() {
            self.sums[0] = [self.random.fx_word(0), self.random.fx_word(1)];
        }
        for edge in &self.feedback {
            for ch in 0..2 {
                self.sums[edge.to][ch] += edge.previous[ch];
            }
        }
        for &(from, to) in &self.sends {
            let [l, r] = Self::process(
                &mut self.voices[from],
                self.sums[from],
                &mut self.random,
                &mut self.returns,
                from,
            );
            self.sums[to][0] += l;
            self.sums[to][1] += r;
        }
        // Delayed sources have no remaining same-sample successors.
        for edge in &mut self.feedback {
            edge.previous = Self::process(
                &mut self.voices[edge.from],
                self.sums[edge.from],
                &mut self.random,
                &mut self.returns,
                edge.from,
            );
        }
        let out = Self::process(
            &mut self.voices[0],
            self.sums[0],
            &mut self.random,
            &mut self.returns,
            0,
        );
        self.returns.publish();
        out
    }
}

struct Song {
    bpm: u32,
    routing: Routing,
    generation: u64,
    patches: Vec<usize>,
    // Keep held control values outside the replaceable DSP pools.
    values: Vec<Option<Frame>>,
    value_order: Vec<usize>,
    pools: Vec<Pool<Voice<()>, ()>>,
    columns: Vec<Columns>,
    rows: usize,
    sequence: Vec<usize>,
    rate: u32,
    rpb: u32,
    loop_start: u64,
    loop_length: u64,
    numerator: u64,
    denominator: u64,
    row: u64,
    sample: u64,
    next: u64,
}

struct Replacement {
    patch: usize,
    pools: Vec<Pool<Voice<()>, ()>>,
    voices: Vec<Voice<()>>,
}

struct ProjectUpdate {
    pre_sample: Option<Voice<()>>,
}

enum PatchEdit {
    Controls(usize, usize, ControlBatch),
    Replace(Vec<Replacement>, Option<Box<ProjectUpdate>>),
}

impl Song {
    // Signal routing is validated on the UI thread. A structural replacement
    // must not run with the previous order, even for one sample.
    fn changes_signals(&self, edit: &PatchEdit) -> bool {
        let PatchEdit::Replace(batch, _) = edit else {
            return false;
        };
        batch.iter().any(|next| {
            self.patches
                .iter()
                .zip(&self.pools)
                .filter(|(id, _)| **id == next.patch)
                .zip(&next.pools)
                .any(|((_, old), new)| !old.same_signal_bindings(new))
                || self
                    .routing
                    .patches
                    .iter()
                    .zip(&self.routing.voices)
                    .filter(|(id, _)| **id == Some(next.patch))
                    .zip(&next.voices)
                    .any(|((_, old), new)| {
                        old.as_ref().is_none_or(|v| !v.same_signal_bindings(new))
                    })
        })
    }

    fn boundary(&self, row: u64) -> u64 {
        (u128::from(row) * u128::from(self.numerator) / u128::from(self.denominator)) as u64
    }

    fn update_transport(&mut self) -> Option<(usize, usize)> {
        let event = if self.sample == self.next {
            let lines = self.sequence.len() as u64 * self.rows as u64;
            let line = (self.row % lines) as usize;
            if line == 0 {
                // Fractional row lengths may make consecutive loops differ by a sample.
                self.loop_start = self.sample;
                self.loop_length = self.boundary(self.row + lines) - self.loop_start;
            }
            self.row += 1;
            self.next = self.boundary(self.row);
            let pattern = self.sequence[line / self.rows];
            self.routing.random.set_transport_row(
                self.rpb,
                self.sequence.len(),
                self.rows,
                self.loop_length,
                line,
                pattern,
                self.sample - self.loop_start,
                self.next - self.loop_start,
            );
            Some((line, pattern))
        } else {
            None
        };
        self.routing
            .random
            .set_transport_sample(self.sample - self.loop_start, self.rate);
        event
    }

    fn edit_patch(&mut self, edit: &mut PatchEdit) {
        match edit {
            PatchEdit::Controls(patch, node, batch) => {
                for (input, value) in batch.changes() {
                    for (id, pool) in self.patches.iter().zip(&mut self.pools) {
                        if *id == *patch {
                            pool.set_port(*node, input, value);
                        }
                    }
                    self.routing.set_control(*patch, *node, input, value);
                }
            }
            PatchEdit::Replace(batch, reset_project) => {
                let lanes = &self.routing.patches;
                if batch.iter().any(|next| {
                    self.patches.iter().filter(|&&id| id == next.patch).count() != next.pools.len()
                        || lanes.iter().filter(|&&id| id == Some(next.patch)).count()
                            != next.voices.len()
                }) {
                    return;
                }
                if let Some(update) = reset_project {
                    if let Some(voice) = &mut update.pre_sample {
                        voice.set_bpm(self.bpm);
                    }
                    std::mem::swap(&mut self.routing.pre_sample, &mut update.pre_sample);
                    self.routing.random.reset_project();
                }
                for next in batch {
                    let patch = next.patch;
                    let tracks = self
                        .patches
                        .iter()
                        .zip(&mut self.pools)
                        .filter(|(id, _)| **id == patch);
                    for ((_, pool), replacement) in tracks.zip(&mut next.pools) {
                        replacement.set_bpm(self.bpm);
                        replacement.resume_held(pool);
                        std::mem::swap(pool, replacement);
                    }
                    let voices = lanes
                        .iter()
                        .zip(&mut self.routing.voices)
                        .filter(|(id, _)| **id == Some(patch));
                    for ((_, voice), replacement) in voices.zip(&mut next.voices) {
                        replacement.set_bpm(self.bpm);
                        std::mem::swap(voice.as_mut().expect("assigned FX voice"), replacement);
                    }
                    for edge in &mut self.routing.feedback {
                        if lanes[edge.from] == Some(patch) {
                            edge.previous = [0.; 2];
                        }
                    }
                }
            }
        }
    }
}

enum PreviewEdit {
    Replace(Option<Box<Routing>>),
    Controls(usize, usize, ControlBatch),
}

pub(super) struct Playback {
    starts: ArrayQueue<Box<Song>>,
    retired: ArrayQueue<Box<Song>>,
    changes: ArrayQueue<(u64, usize, usize, usize, Cell)>,
    patch_edits: ArrayQueue<(u64, PatchEdit)>,
    retired_patches: ArrayQueue<PatchEdit>,
    preview: ArrayQueue<PreviewEdit>,
    retired_preview: ArrayQueue<Box<Routing>>,
    preview_track: AtomicUsize,
    tracks: AtomicUsize,
    patterns: AtomicUsize,
    rows: AtomicUsize,
    // Low 32 bits are the absolute row within the current loop. Zero stops even a queued start.
    position: AtomicU64,
    generation: AtomicU64,
}

// Snapshot all UI queue bounds before checking the stream generation.
// A retiring stream must never consume the next project's pending start.
pub(super) struct Pending {
    preview: usize,
    changes: usize,
    edits: usize,
    start: bool,
}

impl Playback {
    pub(super) fn pending(&self) -> Pending {
        Pending {
            preview: self.preview.len(),
            changes: self.changes.len(),
            edits: self.patch_edits.len(),
            start: !self.starts.is_empty(),
        }
    }

    pub(super) fn new() -> Self {
        Self {
            starts: ArrayQueue::new(1),
            retired: ArrayQueue::new(4),
            changes: ArrayQueue::new(512),
            patch_edits: ArrayQueue::new(64),
            retired_patches: ArrayQueue::new(64),
            preview: ArrayQueue::new(64),
            retired_preview: ArrayQueue::new(65),
            preview_track: AtomicUsize::new(0),
            position: AtomicU64::new(0),
            generation: AtomicU64::new(GENERATION_STEP),
            tracks: AtomicUsize::new(0),
            patterns: AtomicUsize::new(0),
            rows: AtomicUsize::new(0),
        }
    }

    pub(super) fn collect(&self) {
        while self.retired.pop().is_some() {}
        while self.retired_patches.pop().is_some() {}
        while self.retired_preview.pop().is_some() {}
    }
}

impl Bus {
    // The UI is the only producer. A consumer can only make more room
    // between this check and the posts to the individual audio queues.
    pub fn check_patch_queues(&self, instrument: bool, fx: bool) -> Result<(), String> {
        if (instrument && self.edits.is_full())
            || (fx && self.playback.preview.is_full())
            || (self.playing_row().is_some() && self.playback.patch_edits.is_full())
        {
            return Err("Audio queue busy".into());
        }
        Ok(())
    }

    fn edit_song(&self, edit: PatchEdit) -> Result<(), String> {
        let generation = self.playback.position.load(SeqCst) & !ROW_MASK;
        if generation != 0 {
            self.playback
                .patch_edits
                .push((generation, edit))
                .map_err(|_| "Song patch queue busy")?;
        }
        Ok(())
    }

    pub fn song_control(
        &self,
        patch: usize,
        node: usize,
        input: usize,
        value: f32,
    ) -> Result<(), String> {
        self.song_controls(patch, node, ControlBatch::single(input, value))
    }

    pub fn song_controls(
        &self,
        patch: usize,
        node: usize,
        batch: ControlBatch,
    ) -> Result<(), String> {
        self.edit_song(PatchEdit::Controls(patch, node, batch))
    }

    #[cfg(test)]
    pub fn song_replace(
        &self,
        patch: usize,
        pools: Vec<Pool>,
        voices: Vec<Voice>,
    ) -> Result<(), String> {
        self.song_replace_many([(patch, pools, voices)])
    }

    // One generation and one audio callback for the entire project edit.
    pub fn song_replace_many(
        &self,
        patches: impl IntoIterator<Item = (usize, Vec<Pool>, Vec<Voice>)>,
    ) -> Result<(), String> {
        self.replace_bank(patches, None)
    }

    pub fn song_replace_project(
        &self,
        patches: impl IntoIterator<Item = (usize, Vec<Pool>, Vec<Voice>)>,
        project: &Project,
        rate: u32,
    ) -> Result<(), String> {
        self.replace_bank(
            patches,
            Some(Box::new(ProjectUpdate {
                pre_sample: compile_pre_sample(project, rate)?,
            })),
        )
    }

    fn replace_bank(
        &self,
        patches: impl IntoIterator<Item = (usize, Vec<Pool>, Vec<Voice>)>,
        reset_project: Option<Box<ProjectUpdate>>,
    ) -> Result<(), String> {
        self.playback.collect();
        let batch = patches
            .into_iter()
            .map(|(patch, pools, voices)| Replacement {
                patch,
                pools: pools.into_iter().map(Pool::into_shared).collect(),
                voices: voices.into_iter().map(Voice::into_shared).collect(),
            })
            .collect();
        self.edit_song(PatchEdit::Replace(batch, reset_project))
    }

    /// Compile and validate the entire replacement while the previous song
    /// is still live. The UI is the only producer of both edit queues.
    pub fn switch_project(
        &self,
        project: &Project,
        track: usize,
        pool: Pool,
        voices: Vec<Option<Voice>>,
    ) -> Result<(), String> {
        if track >= project.tracks().len() {
            return Err("Unknown preview track".into());
        }
        let rate = project.sample_rate();
        let routing = Box::new(Routing::compile_at_rate(project, voices, rate)?);
        self.collect();
        self.check_patch_queues(true, true)?;
        // An odd epoch prevents callbacks from observing a partial switch.
        self.project_epoch.fetch_add(1, SeqCst);
        self.set_song_rate(rate);
        self.stop();
        self.switch_patch(pool).expect("reserved instrument edit");
        self.push_preview(PreviewEdit::Replace(Some(routing)))
            .expect("reserved FX edit");
        self.set_bpm(project.bpm());
        self.select_preview_track(track);
        self.project_epoch.fetch_add(1, SeqCst);
        Ok(())
    }

    #[cfg(test)]
    pub fn set_preview_fx(
        &self,
        project: &Project,
        track: usize,
        voices: Vec<Option<Voice>>,
    ) -> Result<(), String> {
        self.set_preview_fx_at_rate(project, track, voices, project.sample_rate())
    }

    pub fn set_preview_fx_at_rate(
        &self,
        project: &Project,
        track: usize,
        voices: Vec<Option<Voice>>,
        rate: u32,
    ) -> Result<(), String> {
        if track >= project.tracks().len() {
            return Err("Unknown preview track".into());
        }
        let routing = Routing::compile_at_rate(project, voices, rate)?;
        self.playback.collect();
        self.push_preview(PreviewEdit::Replace(Some(Box::new(routing))))?;
        self.set_bpm(project.bpm());
        self.select_preview_track(track);
        Ok(())
    }

    pub fn clear_preview_fx(&self) -> Result<(), String> {
        self.playback.collect();
        self.push_preview(PreviewEdit::Replace(None))
    }

    pub fn set_preview_control(
        &self,
        patch: usize,
        node: usize,
        input: usize,
        value: f32,
    ) -> Result<(), String> {
        self.set_preview_controls(patch, node, ControlBatch::single(input, value))
    }

    pub fn set_preview_controls(
        &self,
        patch: usize,
        node: usize,
        batch: ControlBatch,
    ) -> Result<(), String> {
        self.push_preview(PreviewEdit::Controls(patch, node, batch))
    }

    fn push_preview(&self, edit: PreviewEdit) -> Result<(), String> {
        self.playback
            .preview
            .push(edit)
            .map_err(|_| "Preview FX queue busy".into())
    }

    pub fn select_preview_track(&self, track: usize) {
        self.playback.preview_track.store(track, SeqCst);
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
            vec![None],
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
        voices: Vec<Option<Voice>>,
    ) -> Result<(), String> {
        let numerator = u64::from(rate) * 60;
        let denominator = u64::from(bpm) * u64::from(rpb);
        if pools.is_empty()
            || pools.len() != project.tracks().len()
            || !(30..=300).contains(&bpm)
            || !TRACKER_RPB.contains(&rpb)
            || numerator < denominator
        {
            return Err("Invalid track count or playback timing".into());
        }
        let rows = columns
            .first()
            .and_then(|pattern| pattern.first())
            .map_or(0, Vec::len);
        if !TRACKER_ROWS.contains(&rows)
            || columns.iter().any(|pattern| pattern.len() != pools.len())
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
        let ports: Vec<_> = pools.iter().map(Pool::signal_ports).collect();
        let value_order = synthen::live::value_order(project, &ports)?;
        if voices
            .iter()
            .flatten()
            .any(|v| v.signal_ports().iter().any(|p| p.1))
        {
            return Err("Only Value tracks may publish signals".into());
        }
        let routing = Routing::compile_at_rate(project, voices, rate)?;
        let p = &self.playback;
        p.collect();
        let mut generation = p.generation.fetch_add(GENERATION_STEP, SeqCst);
        if generation == 0 {
            generation = p.generation.fetch_add(GENERATION_STEP, SeqCst);
        }
        p.tracks.store(pools.len(), SeqCst);
        p.patterns.store(columns.len(), SeqCst);
        p.rows.store(rows, SeqCst);
        let mut song = Box::new(Song {
            value_order,
            bpm,
            routing,
            generation,
            patches: project.tracks().iter().map(|t| t.patch.index()).collect(),
            values: (0..pools.len())
                .map(|track| project.is_value(track).then(Frame::default))
                .collect(),
            pools: pools.into_iter().map(Pool::into_shared).collect(),
            columns,
            sequence,
            rows,
            rate,
            rpb,
            loop_start: 0,
            loop_length: 0,
            numerator,
            denominator,
            row: 0,
            sample: 0,
            next: 0,
        });
        for pool in &mut song.pools {
            pool.set_bpm(bpm);
        }
        song.routing.set_bpm(bpm);
        self.set_bpm(bpm);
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
        if row >= TRACKER_ROWS[TRACKER_ROWS.len() - 1] {
            return Err("Invalid tracker cell".into());
        }
        let generation = self.playback.position.load(SeqCst) & !ROW_MASK;
        if generation != 0 {
            if track >= self.playback.tracks.load(SeqCst) || row >= self.playback.rows.load(SeqCst)
            {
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

#[derive(Default)]
pub struct Transport {
    song: Option<Box<Song>>,
    preview: Option<Box<Routing>>,
    preview_track: usize,
}

impl Transport {
    pub(super) fn clear_preview_history(&mut self) {
        if let Some(fx) = &mut self.preview {
            fx.returns.clear();
            for edge in &mut fx.feedback {
                edge.previous = [0.; 2];
            }
            for voice in fx.voices.iter_mut().flatten() {
                voice.clear_history();
            }
        }
    }

    pub(super) fn set_preview_bpm(&mut self, bpm: u32) {
        if let Some(fx) = &mut self.preview {
            fx.set_bpm(bpm);
        }
    }

    pub(super) fn voices(&self) -> usize {
        self.song
            .as_ref()
            .map_or(0, |song| song.pools.iter().map(Pool::active).sum())
    }

    #[cfg(test)]
    pub(super) fn prepare(&mut self, p: &Playback) {
        self.prepare_pending(p, p.pending());
    }

    pub(super) fn prepare_pending(&mut self, p: &Playback, pending: Pending) {
        // Consume replacements and edits in order. Never pop a replacement
        // unless its predecessor can be returned to the UI for destruction.
        for _ in 0..pending.preview {
            if p.retired_preview.is_full() {
                break;
            }
            match p.preview.pop() {
                Some(PreviewEdit::Replace(next)) => {
                    if let Some(old) = std::mem::replace(&mut self.preview, next) {
                        assert!(p.retired_preview.push(old).is_ok());
                    }
                }
                Some(PreviewEdit::Controls(patch, node, batch)) => {
                    if let Some(fx) = &mut self.preview {
                        for (input, value) in batch.changes() {
                            fx.set_control(patch, node, input, value);
                        }
                    }
                }
                None => break,
            }
        }
        self.preview_track = p.preview_track.load(SeqCst);
        let changes = pending.changes;
        let edits = pending.edits;
        if self.song.is_some() && p.retired.is_full() {
            return;
        }
        if pending.start
            && let Some(song) = p.starts.pop()
        {
            // The preview routing is parked while the song runs. Its old
            // return must not reappear on the first frame after Stop.
            self.clear_preview_history();
            if let Some(old) = self.song.replace(song) {
                assert!(p.retired.push(old).is_ok());
            }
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
        // Even obsolete replacements own allocations. Return them to the UI
        // in the same containers used to deliver the freshly compiled graphs.
        for _ in 0..edits {
            if p.retired_patches.is_full() {
                break;
            }
            let Some((generation, mut edit)) = p.patch_edits.pop() else {
                break;
            };
            if let Some(song) = &mut self.song
                && song.generation == generation
            {
                if song.changes_signals(&edit) {
                    let position = p.position.load(SeqCst);
                    if position & !ROW_MASK == generation {
                        let _ = p.position.compare_exchange(position, 0, SeqCst, SeqCst);
                    }
                } else {
                    song.edit_patch(&mut edit);
                }
            }
            if matches!(edit, PatchEdit::Replace(..)) {
                assert!(p.retired_patches.push(edit).is_ok());
            }
        }
    }

    fn apply_changes(p: &Playback, changes: usize, mut current: Option<&mut Song>) {
        for _ in 0..changes {
            if let Some((generation, pattern, track, row, cell)) = p.changes.pop()
                && let Some(song) = &mut current
                && song.generation == generation
                && let Some(columns) = song.columns.get_mut(pattern)
                && let Some(target) = columns.get_mut(track).and_then(|c| c.get_mut(row))
            {
                *target = cell;
            }
        }
    }

    #[cfg(test)]
    fn mix(&mut self, p: &Playback, mix: &mut [f32; 2]) {
        *mix = self.render(p, |_, _| *mix);
    }

    pub(super) fn render(
        &mut self,
        p: &Playback,
        preview: impl FnOnce([f32; 2], Option<&mut Random>) -> [f32; 2],
    ) -> [f32; 2] {
        let position = p.position.load(SeqCst);
        let Some(song) = self
            .song
            .as_mut()
            .filter(|s| position & !ROW_MASK == s.generation)
        else {
            if let Some(fx) = &mut self.preview {
                fx.begin_sample();
                let mix = preview(fx.returns.track(self.preview_track), Some(&mut fx.random));
                fx.send(self.preview_track, mix);
                return fx.master();
            }
            return preview([0.; 2], None);
        };
        let event = song.update_transport();
        song.routing.begin_sample();
        if let Some((row, pattern)) = event {
            // Catch edits arriving after the start of this audio buffer.
            let changes = p.changes.len();
            if changes != 0 && p.position.load(SeqCst) == position {
                Self::apply_changes(p, changes, Some(song));
            }
            for (track, column) in song.columns[pattern].iter().enumerate() {
                let cell = column[row % song.rows];
                if let Some(frame) = &mut song.values[track] {
                    match cell.code() {
                        Cell::OFF_CODE => *frame = Frame::default(),
                        code @ 1..=129 => {
                            frame.velocity = f32::from(code - 1) / 128.;
                            frame.gate = true;
                            frame.trigger = true;
                        }
                        _ => {}
                    }
                } else {
                    song.pools[track].row(cell);
                }
            }
            // A concurrent stop or restart must not be overwritten by audio.
            let _ =
                p.position
                    .compare_exchange(position, song.generation | row as u64, SeqCst, SeqCst);
        }
        for &track in &song.value_order {
            let frame = song.values[track].as_mut().expect("Value track");
            let pool = &mut song.pools[track];
            pool.set_last_fx(song.routing.returns.track(track));
            pool.sample_value(frame, &mut song.routing.random);
        }
        let mix = preview(
            song.routing.returns.track(self.preview_track),
            Some(&mut song.routing.random),
        );
        for (track, pool) in song.pools.iter_mut().enumerate() {
            if song.values[track].is_some() {
                continue;
            }
            pool.set_last_fx(song.routing.returns.track(track));
            let audio = pool.sample_with_random(&mut song.routing.random);
            song.routing.send(track, audio);
        }
        song.routing.send(self.preview_track, mix);
        song.sample += 1;
        song.routing.master()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use synthen::{live::Event, vm::Graph};

    // SPEC.md §39.2 – En gemensam DSP-frekvens, §39.3 – Matchande ljudström utan omsampling
    #[test]
    fn retired_stream_cannot_steal_a_new_project_or_its_notes() {
        use synthen::project::{MASTER, Track};
        let rate = 44100;
        let mut p = Project::new(rate, 125, 4, 4).unwrap();
        let patch = p.add_patch("Test");
        p.add_track(Track {
            patch,
            destination: MASTER,
            label: Default::default(),
        })
        .unwrap();
        let fx = p.add_patch("FX");
        p.configure_lane(MASTER, Some(fx), None).unwrap();
        p.enable_shared_fx();
        p.set_project_code("global float delta; fn pre_sample() { delta=DT; }".into())
            .unwrap();
        let live = |rate| {
            let mut g = Graph::default();
            g.add("audioout l,r; float phase; phase=fract(phase+440*DT); l=phase; r=DT;")
                .unwrap();
            Pool::new(&g.compile_for_editor(rate, 1).unwrap(), 1).unwrap()
        };
        let mut master = Graph::default();
        master
            .add_project(
                p.project_code(),
                "audioin a,b; audioout l,r; l=a; r=b+delta+DT;",
            )
            .unwrap();
        let bus = Bus::new();
        let mut old = live(48000);
        let mut transport = Transport::default();
        // Queue enough old instruments that the next callback must drain
        // a backlog before it can apply the new project.
        for _ in 0..6 {
            bus.switch_patch(live(48000)).unwrap();
        }
        bus.switch_project(
            &p,
            0,
            live(rate),
            vec![Some(master.compile_for_editor(rate, 1).unwrap().voice())],
        )
        .unwrap();
        bus.send(Event::On {
            key: 1,
            note: 49,
            velocity: 128,
        });
        let mut stale = [1f32; 64];
        bus.render_stream(&mut old, &mut stale, 2, &mut transport, 48000);
        assert_eq!(stale, [0.; 64]);
        let mut output = vec![0f32; 2 * rate as usize];
        let mut next = live(rate);
        for block in output.chunks_mut(254) {
            bus.render_stream(&mut next, block, 2, &mut transport, rate);
        }
        let dt = 1. / rate as f32;
        let mut prev = 0.;
        let mut cycles = 0;
        for &[phase, period] in output.as_chunks::<2>().0 {
            assert_eq!(period, dt + dt + dt);
            cycles += usize::from(phase < prev);
            prev = phase;
        }
        assert!(((cycles as f32 + prev) - 440.).abs() < 0.01);
        assert_eq!(bus.playing_row(), None);
    }

    // SPEC.md §39.2 – En gemensam DSP-frekvens
    #[test]
    fn invalid_routing_or_full_edit_queue_leaves_audio_unchanged() {
        let p = Bus::test_project();
        let pool = || super::super::instrument(44100).unwrap();
        let bus = Bus::new();
        bus.set_song_rate(44100);
        assert!(bus.switch_project(&p, 0, pool(), vec![]).is_err());
        assert_eq!(bus.song_rate.load(SeqCst), 44100);
        assert!(bus.edits.is_empty());
        for _ in 0..bus.edits.capacity() {
            bus.edit(super::super::Edit::Set(0, 0, 0.)).unwrap();
        }
        assert!(bus.switch_project(&p, 0, pool(), vec![None]).is_err());
        assert_eq!(bus.song_rate.load(SeqCst), 44100);
        assert!(bus.playback.preview.is_empty());
    }

    // SPEC.md §38.3 – Ljudväg och export, §38.4 – Last FX och återkoppling
    #[test]
    fn shared_fx_reads_finished_track_mixes_and_publishes_one_previous_pair() {
        use synthen::project::{FxInput, MASTER};
        let mut p = Bus::test_project();
        let master = p.add_patch("Master");
        p.configure_lane(MASTER, Some(master), None).unwrap();
        p.set_fx_inputs(vec![
            FxInput {
                id: 9,
                name: "Wide".into(),
                mono: false,
            },
            FxInput {
                id: 3,
                name: "Room".into(),
                mono: true,
            },
        ])
        .unwrap();
        for (i, id) in [3, 9, 3, 0].into_iter().enumerate() {
            p.set_track_input(i, id).unwrap();
        }
        let mut g = Graph::default();
        for (offset, mono) in [(2, true), (3, false)] {
            let node = g.add("audioin a,b; audioout l,r; l=a; r=b;").unwrap();
            g.set_fx_input(node, offset, mono).unwrap();
        }
        g.add("audioin a,b; lastfx x,y; audioout l,r; l=a+x*0.5; r=b+y*0.5;")
            .unwrap();
        let voice = g.compile_for_editor(48000, 1).unwrap().voice();
        let mut fx = Routing::compile(&p, vec![Some(voice)]).unwrap();
        fx.begin_sample();
        fx.send(0, [0.25, 0.75]);
        fx.send(1, [0.25, -0.5]);
        fx.send(2, [f32::NAN, 0.25]);
        fx.send(3, [0.5, -0.25]);
        assert_eq!(fx.returns.track(0), [0.; 2]);
        assert_eq!(fx.master(), [1.375, -0.125]);
        for i in 0..4 {
            assert_eq!(fx.returns.track(i), [1., -0.125]);
        }
        fx.begin_sample();
        assert_eq!(fx.master(), [0.5, -0.0625]);
        let mut transport = Transport {
            preview: Some(Box::new(fx)),
            ..Default::default()
        };
        transport.clear_preview_history();
        let fx = transport.preview.as_mut().unwrap();
        fx.begin_sample();
        assert_eq!(fx.master(), [0.; 2]);
    }

    // SPEC.md §17.3 – Sidoeffekter, §17.9 – Verifiering
    #[test]
    fn audition_shares_the_pre_and_post_bank_only_while_active() {
        let mut project = Bus::test_project();
        let code = "global float shared; fn pre_sample() { shared=0.125; }";
        project.set_project_code(code.into()).unwrap();
        let id = project.patch_id(0).unwrap();
        project
            .configure_lane(synthen::project::MASTER, Some(id), None)
            .unwrap();
        let patch = |source| {
            let mut graph = Graph::default();
            graph.add_project(code, source).unwrap();
            graph.compile(100).unwrap()
        };
        let post = patch("audioout l,r; l=shared; r=shared;");
        let mut graph = Graph::default();
        let global = graph.add_project(code, "shared+=0.25;").unwrap();
        graph.set_global(global, true).unwrap();
        graph.add_project(code, "shared+=0.5;").unwrap();
        let mut preview = Pool::new(&graph.compile(100).unwrap(), 1).unwrap();
        let bus = Bus::new();
        let routing = || vec![Some(post.voice())];
        bus.set_preview_fx(&project, 0, routing()).unwrap();
        let mut transport = Transport::default();
        let mut render = || {
            let mut frame = [0f32; 2];
            bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
            frame
        };
        let press = Event::On {
            key: 1,
            note: 49,
            velocity: 128,
        };
        bus.send(press);
        assert_eq!(render(), [0.875; 2]);
        bus.send(Event::Panic);
        let empty_voice = patch("audioout l,r; l=0; r=0;");
        bus.play_routed(
            (0..4)
                .map(|_| Pool::new(&empty_voice, 1).unwrap())
                .collect(),
            vec![empty(4)],
            vec![0],
            100,
            125,
            4,
            &project,
            routing(),
        )
        .unwrap();
        assert_eq!(render(), [0.125; 2]);
        bus.send(press);
        assert_eq!(render(), [0.875; 2]);
    }

    // SPEC.md §36.4 – Automatisk pre_sample i projektkod
    // SPEC.md §34.1 – Projektminne per sample, §34.4 – Verifiering
    #[test]
    fn pre_tracks_and_fx_share_one_accumulator_across_buffer_boundaries() {
        let mut project = Bus::test_project();
        let code = "accum float send; global float saved; fn pre_sample() {saved+=send+0.125; send=0.0625;}";
        project.set_project_code(code.into()).unwrap();
        let id = project.patch_id(0).unwrap();
        project
            .configure_lane(synthen::project::MASTER, Some(id), None)
            .unwrap();
        let patch = |source| {
            let mut graph = Graph::default();
            graph.add_project(code, source).unwrap();
            graph.compile(100).unwrap()
        };
        let post = patch("audioout l,r; l=send; r=saved;");
        let instrument = patch("gtin g,t; vin v; if t {send+=v;}");
        let mut pattern = empty(4);
        pattern[0][0] = Cell::note(49, 32).unwrap();
        pattern[1][0] = Cell::note(49, 64).unwrap();
        let bus = Bus::new();
        bus.play_routed(
            (0..4).map(|_| Pool::new(&instrument, 1).unwrap()).collect(),
            vec![pattern],
            vec![0],
            100,
            125,
            4,
            &project,
            vec![Some(post.voice())],
        )
        .unwrap();
        let mut transport = Transport::default();
        let mut preview = Pool::new(&instrument, 1).unwrap();
        let mut first = [0f32; 4];
        bus.render_with_transport(&mut preview, &mut first, 2, &mut transport);
        assert_eq!(
            first.map(f32::to_bits),
            [0.8125f32, 0.125, 0.0625, 0.25].map(f32::to_bits)
        );
        bus.send(Event::On {
            key: 1,
            note: 49,
            velocity: 32,
        });
        let mut next = [0f32; 4];
        bus.render_with_transport(&mut preview, &mut next, 2, &mut transport);
        assert_eq!(
            next.map(f32::to_bits),
            [0.3125f32, 0.375, 0.0625, 0.5].map(f32::to_bits)
        );
    }

    // SPEC.md §111 – Note Track och Value Track
    #[test]
    fn value_runs_before_notes_and_holds_until_reset() {
        let mut project = Bus::test_project();
        project.set_value_track(3, true).unwrap();
        let code = "global float level; global float pulse;";
        project.set_project_code(code.into()).unwrap();
        let patch = |source| {
            let mut graph = Graph::default();
            graph.add_project(code, source).unwrap();
            graph.compile(100).unwrap()
        };
        let note = patch("audioout l,r; l=level; r=pulse;");
        let value =
            patch("audioout l,r; level=$value; pulse=0.125+$gate*0.25+$trigger*0.5; l=1; r=1;");
        let mut pattern = empty(4);
        pattern[0][0] = Cell::note(49, 128).unwrap();
        pattern[3][0] = Cell::value(64).unwrap();
        pattern[3][2] = Cell::value(64).unwrap();
        pattern[3][3] = Cell::OFF;
        let bus = Bus::new();
        bus.play_routed(
            [&note, &note, &note, &value]
                .map(|p| Pool::new(p, 2).unwrap())
                .into(),
            vec![pattern],
            vec![0],
            100,
            125,
            4,
            &project,
            vec![None],
        )
        .unwrap();
        let mut transport = Transport::default();
        transport.prepare(&bus.playback);
        for sample in 0..48 {
            let audio = transport.render(&bus.playback, |_, _| [0.; 2]);
            let expected = match sample {
                0 | 24 => [0.5, 0.875],
                36.. => [0., 0.125],
                _ => [0.5, 0.375],
            };
            assert_eq!(audio, expected, "sample {sample}");
        }
    }

    // SPEC.md §112 – Publicerade styrsignaler och Track Input
    #[test]
    fn value_signals_are_ordered_before_instruments_and_fx() {
        let mut project = Bus::test_project();
        project.set_value_track(2, true).unwrap();
        project.set_value_track(3, true).unwrap();
        let master = project.add_patch("Master");
        project
            .configure_lane(synthen::project::MASTER, Some(master), None)
            .unwrap();
        let mut source = Graph::default();
        let value = source.add("out x; out y; x=$value; y=1-$value;").unwrap();
        for (slot, name) in [(7, "x"), (2, "y")] {
            let publish = source.add_signal_project("", slot, true, name).unwrap();
            source.connect(value, name, publish, "port").unwrap();
        }
        let source = source.compile(100).unwrap();
        let relay = |input, output| {
            let mut graph = Graph::default();
            let read = graph.add_signal_project("", input, false, "Read").unwrap();
            let write = graph.add_signal_project("", output, true, "Write").unwrap();
            graph.connect(read, "port", write, "port").unwrap();
            graph.compile(100).unwrap()
        };
        let forward = relay(7, 4);
        let cycle = relay(4, 7);
        let receiver = |slot, code| {
            let mut graph = Graph::default();
            let read = graph.add_signal_project("", slot, false, "Read").unwrap();
            let sink = graph.add(code).unwrap();
            graph.connect(read, "port", sink, "x").unwrap();
            graph.compile(100).unwrap()
        };
        let note = receiver(4, "in x; audioout l,r; l=x; r=0;");
        let fx = receiver(2, "in x; audioin a,b; audioout l,r; l=a; r=x;");
        let bus = Bus::new();
        let play = |last: &synthen::vm::Patch| {
            let mut pattern = empty(4);
            pattern[0][0] = Cell::note(49, 128).unwrap();
            pattern[3][0] = Cell::value(32).unwrap();
            pattern[3][1] = Cell::value(128).unwrap();
            bus.play_routed(
                [&note, &note, &forward, last]
                    .map(|p| Pool::new(p, 1).unwrap())
                    .into(),
                vec![pattern],
                vec![0],
                100,
                125,
                4,
                &project,
                vec![Some(fx.voice())],
            )
        };
        play(&source).unwrap();
        assert!(play(&cycle).is_err());
        assert!(play(&forward).is_err());
        let mut transport = Transport::default();
        transport.prepare(&bus.playback);
        for sample in 0..13 {
            let audio = transport.render(&bus.playback, |_, _| [0.; 2]);
            assert_eq!(audio, if sample < 12 { [0.25, 0.75] } else { [1., 0.] });
        }
    }

    fn empty(rows: usize) -> Columns {
        vec![vec![Cell::default(); rows]; 4]
    }

    fn fx(source: &str) -> synthen::vm::Patch {
        let mut graph = Graph::default();
        graph.add(source).unwrap();
        graph.compile(100).unwrap()
    }

    // SPEC.md §73.3 – Lägen
    #[test]
    // SPEC.md §107 – Gemensam normalisering
    fn selector_and_corrected_value_reach_every_audio_queue_together() {
        use super::super::Edit;
        use synthen::project::MASTER;

        let patch = fx("enum Mode { MS, SYNC };
            param Mode mode;
            param f32 amount default 0.5;
            uparam duration default 64 {
                when mode == Mode.SYNC { range 1, 16 default 4 }
            };
            audioout l,r;
            if (mode == Mode.SYNC) { l = amount; }
            r = duration;");
        let mut batch = ControlBatch::default();
        batch.insert(0, 1.);
        batch.insert(2, 4. / 128.);
        let bus = Bus::new();
        let mut pool = Pool::new(&patch, 1).unwrap();
        bus.send(Event::On {
            key: 1,
            note: 49,
            velocity: 128,
        });
        let mut transport = Transport::default();
        let mut render = || {
            let mut frame = [0f32; 2];
            bus.render_with_transport(&mut pool, &mut frame, 2, &mut transport);
            frame
        };
        assert_eq!(render(), [0., 0.5]);
        bus.edit(Edit::SetBatch(0, batch)).unwrap();
        assert_eq!(render(), [0.5, 4. / 128.]);

        let mut project = Bus::test_project();
        let id = project.add_patch("Master");
        project.configure_lane(MASTER, Some(id), None).unwrap();
        bus.set_preview_fx(&project, 0, vec![Some(patch.voice())])
            .unwrap();
        assert_eq!(render(), [0., 0.5]);
        bus.set_preview_controls(id.index(), 0, batch).unwrap();
        assert_eq!(bus.playback.preview.len(), 1);
        assert_eq!(render(), [0.5, 4. / 128.]);

        bus.play_routed(
            pools(),
            vec![empty(4)],
            vec![0],
            100,
            300,
            4,
            &project,
            vec![Some(patch.voice())],
        )
        .unwrap();
        assert_eq!(render(), [0., 0.5]);
        bus.song_controls(id.index(), 0, batch).unwrap();
        assert_eq!(bus.playback.patch_edits.len(), 1);
        assert_eq!(render(), [0.5, 4. / 128.]);
    }

    // SPEC.md §10 – Kompilering och verifiering, §3 – Liveförhandslyssning
    #[test]
    fn last_frame_impulse_reaches_each_preview_tap_with_sixteen_voices() {
        // Only one voice excites the loop. Each shared return is summed 16 times.
        // The lane halves the signal, so Last FX must differ from Last Track.
        for (tap, gain, tail) in [
            ("lastvoice", "0.5", [0.25, 0.125, 0.0625]),
            ("lasttrack", "0.03125", [0.25, 0.125, 0.0625]),
            ("lastfx", "0.03125", [0.125, 0.03125, 0.0078125]),
        ] {
            let instrument = fx(&format!(
                "nin note; {tap} x,y; audioout l,r; int n;
                 n+=1; l=x*{gain}; r=y*{gain};
                 if n==8 && note==58 {{ l+=1; }}"
            ));
            let mut pool = Pool::new(&instrument, 16).unwrap();
            for key in 0..16 {
                pool.event(Event::On {
                    key,
                    note: 50 + key as u8,
                    velocity: 128,
                });
            }
            let mut project = Bus::test_project();
            let lane = project.add_lane();
            project
                .configure_lane(lane, project.patch_id(0), Some(synthen::project::MASTER))
                .unwrap();
            project.set_track_destination(0, lane).unwrap();
            project.set_track_return(0, Some(lane.index())).unwrap();
            let half = fx("audioin a,b; audioout l,r; l=a*0.5; r=b*0.5;");
            let bus = Bus::new();
            bus.set_preview_fx(&project, 0, vec![None, Some(half.voice())])
                .unwrap();
            let mut transport = Transport::default();
            let mut first = [0f32; 16];
            bus.render_with_transport(&mut pool, &mut first, 2, &mut transport);
            assert_eq!(pool.active(), 16);
            assert_eq!(&first[..14], &[0.; 14], "{tap}");
            assert_eq!(&first[14..], &[0.5, 0.], "{tap}");
            let mut second = [0f32; 6];
            bus.render_with_transport(&mut pool, &mut second, 2, &mut transport);
            assert_eq!(second, [tail[0], 0., tail[1], 0., tail[2], 0.], "{tap}");
        }
    }

    // SPEC.md §10 – Kompilering och verifiering, §4 – Renderingsordning per sample
    #[test]
    fn last_fx_crosses_a_block_boundary_upstream_and_downstream() {
        use synthen::project::MASTER;
        let impulse = fx("audioout l,r; int n; n+=1; l=n==8; r=0;");
        let source_fx = fx("audioin a,b; audioout l,r; l=a*0.5; r=b*0.5;");
        let reader_fx = fx("audioin a,b; lastfx x,y; audioout l,r; l=a+x; r=b+y;");
        for source_first in [true, false] {
            let mut project = Bus::test_project();
            let source = project.add_lane();
            let reader = project.add_lane();
            let (first, last) = if source_first {
                (source, reader)
            } else {
                (reader, source)
            };
            project.set_track_destination(0, first).unwrap();
            project
                .configure_lane(first, project.patch_id(0), Some(last))
                .unwrap();
            project
                .configure_lane(last, project.patch_id(0), Some(MASTER))
                .unwrap();
            project
                .set_lane_return(reader.index(), Some(source.index()))
                .unwrap();
            let bus = Bus::new();
            bus.set_preview_fx(
                &project,
                0,
                vec![None, Some(source_fx.voice()), Some(reader_fx.voice())],
            )
            .unwrap();
            let mut pool = Pool::new(&impulse, 1).unwrap();
            bus.send(Event::On {
                key: 1,
                note: 58,
                velocity: 128,
            });
            let mut transport = Transport::default();
            let mut block = [0f32; 16];
            bus.render_with_transport(&mut pool, &mut block, 2, &mut transport);
            assert_eq!(&block[..14], &[0.; 14]);
            assert_eq!(&block[14..], &[0.5, 0.]);
            let mut next = [0f32; 6];
            bus.render_with_transport(&mut pool, &mut next, 2, &mut transport);
            if source_first {
                // The downstream reader adds one echo and the source goes silent.
                assert_eq!(next, [0.5, 0., 0., 0., 0., 0.]);
            } else {
                // The upstream reader sends each echo through the source again.
                assert_eq!(next, [0.25, 0., 0.125, 0., 0.0625, 0.]);
            }
        }
    }

    // SPEC.md §10 – Audio Input och föregående utgång
    #[test]
    fn panic_clears_self_feeding_lane_even_when_preview_patch_changes() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        project
            .configure_lane(MASTER, project.patch_id(0), None)
            .unwrap();
        let hold = fx("audioin x,y; lastvoice a,b; audioout l,r; l=x+a; r=y+b;");
        let bus = Bus::new();
        bus.set_preview_fx(&project, 0, vec![Some(hold.voice())])
            .unwrap();
        let mut pool = pools().pop().unwrap();
        let mut transport = Transport::default();
        let mut frame = [0f32; 2];
        bus.send(Event::On {
            key: 1,
            note: 58,
            velocity: 64,
        });
        bus.render_with_transport(&mut pool, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.5, 0.5]);
        bus.send(Event::Panic);
        bus.switch_patch(pools().pop().unwrap()).unwrap();
        bus.render_with_transport(&mut pool, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.; 2]);
    }

    // SPEC.md §10 – Audio Input och föregående utgång
    #[test]
    fn preview_taps_empty_master_across_blocks_and_clears_on_panic() {
        let mut project = Bus::test_project();
        project.set_track_return(1, Some(0)).unwrap();
        let bus = Bus::new();
        bus.set_preview_fx(&project, 1, vec![None]).unwrap();
        let patch = fx("gtin g,t; lastfx a,b; audioout l,r; l=t+a*0.5; r=b;");
        let mut pool = Pool::new(&patch, 2).unwrap();
        let mut transport = Transport::default();
        let mut render = || {
            let mut out = [0f32; 2];
            bus.render_with_transport(&mut pool, &mut out, 2, &mut transport);
            out
        };
        bus.send(Event::On {
            key: 1,
            note: 58,
            velocity: 128,
        });
        for expected in [1., 0.5, 0.25, 0.125] {
            assert_eq!(render(), [expected, 0.]);
        }
        bus.select_preview_track(0);
        assert_eq!(render(), [0.; 2]);
        bus.select_preview_track(1);
        assert_eq!(render(), [0.; 2]);
        bus.send(Event::On {
            key: 2,
            note: 58,
            velocity: 128,
        });
        assert_eq!(render(), [1., 0.]);
        bus.send(Event::Panic);
        assert_eq!(render(), [0.; 2]);
        assert_eq!(
            transport.preview.as_ref().unwrap().returns.track(1),
            [0.; 2]
        );
    }

    // SPEC.md §10 – Audio Input och föregående utgång
    #[test]
    fn lane_returns_are_frozen_even_when_the_source_runs_first() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        let a = project.add_lane();
        let b = project.add_lane();
        for lane in [a, b] {
            project
                .configure_lane(lane, project.patch_id(0), Some(MASTER))
                .unwrap();
        }
        // Same patch, opposite bindings. Neither reader may see a partial sample.
        project.set_lane_return(a.index(), Some(b.index())).unwrap();
        project.set_lane_return(b.index(), Some(a.index())).unwrap();
        project.set_track_return(0, Some(a.index())).unwrap();
        project.set_track_return(1, Some(b.index())).unwrap();
        let patch = fx("audioin x,y; lastfx a,b; audioout l,r; l=x+a*0.5; r=y+b*0.5;");
        let mut routing = Routing::compile(
            &project,
            vec![None, Some(patch.voice()), Some(patch.voice())],
        )
        .unwrap();
        routing.sums[a.index()] = [1., 0.];
        routing.sums[b.index()] = [0., -0.5];
        assert_eq!(routing.master(), [1., -0.5]);
        routing.sums.fill([0.; 2]);
        assert_eq!(routing.master(), [0.5, -0.25]);
        assert_eq!(routing.returns.track(0), [0., -0.25]);
        assert_eq!(routing.returns.track(1), [0.5, 0.]);
        routing.sums.fill([0.; 2]);
        assert_eq!(routing.master(), [0.25, -0.125]);
        assert_eq!(routing.returns.track(0), [0.25, 0.]);
        assert_eq!(routing.returns.track(1), [0., -0.125]);
    }

    // SPEC.md §10 – Audio Input och föregående utgång
    #[test]
    fn track_return_and_self_return_keep_the_normal_send_and_restart_at_zero() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        let lane = project.add_lane();
        project
            .configure_lane(lane, project.patch_id(0), Some(MASTER))
            .unwrap();
        project.set_track_destination(0, lane).unwrap();
        project.set_track_return(0, Some(lane.index())).unwrap();
        project
            .set_lane_return(lane.index(), Some(lane.index()))
            .unwrap();
        let instrument = fx("gtin g,t; lastfx a,b; audioout l,r; l=t+a*0.25; r=b;");
        let effect = fx("audioin x,y; lastfx a,b; audioout l,r; l=x+a*0.25; r=y;");
        let bus = Bus::new();
        let mut transport = Transport::default();
        for _ in 0..2 {
            let mut pattern = empty(4);
            pattern[0][0] = Cell::note(49, 128).unwrap();
            bus.play_routed(
                (0..4).map(|_| Pool::new(&instrument, 1).unwrap()).collect(),
                vec![pattern],
                vec![0],
                100,
                300,
                4,
                &project,
                vec![None, Some(effect.voice())],
            )
            .unwrap();
            transport.prepare(&bus.playback);
            for expected in [1., 0.5, 0.25, 0.125] {
                let mut out = [0.; 2];
                transport.mix(&bus.playback, &mut out);
                assert_eq!(out, [expected, 0.]);
            }
            bus.stop();
            transport.prepare(&bus.playback);
            bus.collect();
        }
    }

    // SPEC.md §2 – Första spelbara trackervyn
    #[test]
    fn song_edits_reach_shared_tracks_and_lanes_without_restarting_transport() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        let lane = project.add_lane();
        let shared = project.patch_id(0);
        project.configure_lane(lane, shared, Some(MASTER)).unwrap();
        project.configure_lane(MASTER, shared, None).unwrap();
        let separate = project.add_patch("Independent");
        for i in [1, 3] {
            project.set_track_patch(i, separate).unwrap();
        }
        let counter = fx(
            "param gain=1; float count; audioin a,b; audioout l,r; count+=1; l=a+gain*count; r=b;",
        );
        let other = fx("float count; audioout l,r; count+=1; r=count;");
        let pools = [&counter, &other, &counter, &other].map(|p| Pool::new(p, 1).unwrap());
        let mut pattern = empty(4);
        for col in &mut pattern[..3] {
            col[0] = Cell::note(49, 128).unwrap();
        }
        let bus = Bus::new();
        bus.play_routed(
            Vec::from(pools),
            vec![pattern],
            vec![0],
            100,
            300,
            4,
            &project,
            vec![Some(counter.voice()), Some(counter.voice())],
        )
        .unwrap();
        let mut transport = Transport::default();
        let mut render = || {
            transport.prepare(&bus.playback);
            let mut frame = [0.; 2];
            transport.mix(&bus.playback, &mut frame);
            frame
        };
        for i in 1..=6 {
            assert_eq!(render(), [4. * i as f32, i as f32]);
        }
        assert_eq!(bus.playing_row(), Some(1));
        bus.song_control(0, 0, 0, 0.5).unwrap();
        assert_eq!(render(), [14., 7.]);
        let fresh = fx(
            "param gain=2; float count; audioin a,b; audioout l,r; count+=1; l=a+gain*count; r=b;",
        );
        bus.song_replace(
            0,
            (0..2).map(|_| Pool::new(&fresh, 1).unwrap()).collect(),
            vec![fresh.voice(), fresh.voice()],
        )
        .unwrap();
        assert_eq!(render(), [8., 8.]);
        assert_eq!(bus.playing_row(), Some(1));
        assert_eq!(bus.playback.retired_patches.len(), 1);
        bus.collect();
        assert!(bus.playback.retired_patches.is_empty());
        assert_eq!(render(), [16., 9.]);
    }

    // SPEC.md §2 – Första spelbara trackervyn
    #[test]
    fn pending_song_edits_are_retired_on_restart() {
        let bus = Bus::new();
        let patch = fx("param gain=1; audioout l,r; l=gain;");
        let pools = || (0..4).map(|_| Pool::new(&patch, 1).unwrap()).collect();
        let play = || {
            let mut pattern = empty(4);
            pattern[0][0] = Cell::note(49, 128).unwrap();
            bus.play(pools(), vec![pattern], vec![0], 100, 300, 4)
                .unwrap();
        };
        play();
        let stale = fx("audioout l,r; l=9;");
        bus.song_replace(
            0,
            (0..4).map(|_| Pool::new(&stale, 1).unwrap()).collect(),
            vec![],
        )
        .unwrap();
        bus.song_control(0, 0, 0, 0.25).unwrap();
        bus.stop();
        play();
        let mut transport = Transport::default();
        transport.prepare(&bus.playback);
        let mut frame = [0.; 2];
        transport.mix(&bus.playback, &mut frame);
        assert_eq!(frame, [1., 0.]);
        assert_eq!(bus.playback.retired_patches.len(), 1);
    }

    // SPEC.md §6 – DSP-språk, §4 – Renderingsordning per sample
    #[test]
    fn tracks_lane_and_master_draw_in_order_from_one_song_generator() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        let lane = project.add_lane();
        project
            .configure_lane(lane, project.patch_id(0), Some(MASTER))
            .unwrap();
        project
            .configure_lane(MASTER, project.patch_id(0), None)
            .unwrap();
        let instrument = fx("nin note; audioout l,r; l=random(); if note == 50 { l *= 0.5; }");
        let tracks = (0..4).map(|_| Pool::new(&instrument, 1).unwrap()).collect();
        let mut pattern = empty(64);
        pattern[0][0] = Cell::note(49, 128).unwrap();
        pattern[1][0] = Cell::note(50, 128).unwrap();
        let effect = fx("audioout l,r; r=random();");
        let master = fx("audioin a,b; audioout l,r; l=a; r=b-random();");
        let bus = Bus::new();
        bus.play_routed(
            tracks,
            vec![pattern],
            vec![0],
            100,
            125,
            4,
            &project,
            vec![Some(master.voice()), Some(effect.voice())],
        )
        .unwrap();
        let mut transport = Transport::default();
        transport.prepare(&bus.playback);
        let mut expected = Random::new(89);
        transport.song.as_mut().unwrap().routing.random = Random::new(89);
        for _ in 0..16 {
            let mut frame = [0.; 2];
            transport.mix(&bus.playback, &mut frame);
            assert_eq!(
                frame,
                [
                    expected.sample() + expected.sample() * 0.5,
                    expected.sample() - expected.sample()
                ]
            );
        }
    }

    // SPEC.md §8 – Verifieringsfall för första prototypen, Release efter OFF
    #[test]
    fn delay_lane_keeps_playing_after_release_ends() {
        let mut p = Bus::test_project();
        let lane = p.add_lane();
        let patch = p.add_patch("Delay");
        p.configure_lane(lane, Some(patch), Some(synthen::project::MASTER))
            .unwrap();
        p.set_track_destination(0, lane).unwrap();
        let instrument = fx("gtin g,t; float level; audioout l,r; aout live;
            if (g) { level = 0.75; } else { level -= 0.25; }
            l = level; live = level > 0.25;");
        let tracks = (0..4).map(|_| Pool::new(&instrument, 1).unwrap()).collect();
        let delay = fx("audioin x,y; float last; audioout l,r;
            l = x; r = last; last = x + last * 0.5;");
        let mut pattern = empty(64);
        pattern[0][0] = Cell::note(49, 128).unwrap();
        pattern[0][1] = Cell::OFF;
        let bus = Bus::new();
        bus.play_routed(
            tracks,
            vec![pattern],
            vec![0],
            100,
            125,
            16,
            &p,
            vec![None, Some(delay.voice())],
        )
        .unwrap();
        let mut preview = pools().pop().unwrap();
        let mut transport = Transport::default();
        // Three samples per row. The second release sample clears aout.
        let mut frames = [0f32; 6];
        bus.render_with_transport(&mut preview, &mut frames, 2, &mut transport);
        assert_eq!(frames[0], 0.75);
        let mut frame = [0f32; 2];
        for (dry, active) in [(0.5, 1), (0.25, 0), (0., 0), (0., 0)] {
            bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
            assert_eq!(transport.voices(), active);
            assert_eq!(frame[0], dry);
            assert!(frame[1] > 0.);
        }
    }

    // SPEC.md §4 – Renderingsordning per sample, §8 – Verifieringsfall för första prototypen
    #[test]
    fn two_tracks_sum_before_serial_effects_and_master_in_one_sample() {
        use synthen::project::MASTER;
        let mut p = Bus::test_project();
        let a = p.add_lane();
        let b = p.add_lane();
        p.set_track_destination(0, a).unwrap();
        p.set_track_destination(1, a).unwrap();
        p.configure_lane(a, p.patch_id(0), Some(b)).unwrap();
        p.configure_lane(b, p.patch_id(0), Some(MASTER)).unwrap();
        let master = p.add_patch("Master");
        p.configure_lane(MASTER, Some(master), None).unwrap();
        let half = fx("audioin x,y; audioout l,r; l=x*0.5; r=y;");
        let swap = fx("audioin x,y; audioout l,r; l=y; r=x;");
        let mut pattern = empty(64);
        pattern[0][0] = Cell::note(49, 32).unwrap();
        pattern[1][0] = Cell::note(49, 64).unwrap();
        let bus = Bus::new();
        bus.play_routed(
            pools(),
            vec![pattern],
            vec![0],
            100,
            125,
            4,
            &p,
            vec![Some(swap.voice()), Some(half.voice()), Some(half.voice())],
        )
        .unwrap();
        let mut frames = [0f32; 4];
        bus.render_with_transport(
            &mut pools().pop().unwrap(),
            &mut frames,
            2,
            &mut Transport::default(),
        );
        assert_eq!(frames, [0.75, 0.1875, 0., 0.1875]);
    }

    // SPEC.md §4 – Renderingsordning per sample, §8 – Verifieringsfall för första prototypen
    #[test]
    fn silent_master_keeps_running_with_gate_even_when_aout_clears() {
        use synthen::project::MASTER;
        let mut p = Bus::test_project();
        p.configure_lane(MASTER, p.patch_id(0), None).unwrap();
        let effect = fx("gtin g,t; nin n; vin v; float x; aout live; audioout l,r;
            x += g * v; l=x; r=n+t; live=0;");
        for _ in 0..2 {
            let mut routing = Routing::compile(&p, vec![Some(effect.voice())]).unwrap();
            for i in 1..4 {
                assert_eq!(routing.master(), [i as f32, 0.]);
            }
        }
        let mut silent = Routing::compile(&p, vec![Some(fx("out x; x=1;").voice())]).unwrap();
        silent.sums[0] = [1., 2.];
        assert_eq!(silent.master(), [0.; 2]);
    }

    // SPEC.md §4 – Renderingsordning per sample, §8 – Verifieringsfall för första prototypen
    #[test]
    fn shared_patch_has_isolated_memory_and_feedback_delays_processed_audio() {
        use synthen::project::MASTER;
        let mut p = Bus::test_project();
        let a = p.add_lane();
        let b = p.add_lane();
        p.configure_lane(a, p.patch_id(0), Some(MASTER)).unwrap();
        p.configure_lane(b, p.patch_id(0), Some(b)).unwrap();
        let fx = fx("audioin x,y; audioout l,r; float z; l=z; z=x; r=y*0.5;");
        let mut routing =
            Routing::compile(&p, vec![None, Some(fx.voice()), Some(fx.voice())]).unwrap();
        routing.sums[a.index()] = [1., 0.];
        routing.sums[b.index()] = [0., 1.];
        assert_eq!(routing.master(), [0., 0.]);
        routing.sums.fill([0.; 2]);
        assert_eq!(routing.master(), [1., 0.]);
        assert_eq!(routing.sums[b.index()], [0., 0.5]);
        routing.sums.fill([0.; 2]);
        assert_eq!(routing.master(), [0., 0.]);
        assert_eq!(routing.sums[b.index()], [0., 0.25]);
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
        let pattern = vec![vec![Cell::note(49, 16).unwrap()]; 4];
        bus.play_routed(
            pools(),
            vec![pattern],
            vec![0],
            100,
            125,
            4,
            &p,
            vec![None, None, None, None],
        )
        .unwrap();
        let mut preview = pools().pop().unwrap();
        let mut frames = [0f32; 4];
        bus.render_with_transport(&mut preview, &mut frames, 2, &mut Transport::default());
        assert_eq!(frames, [0.5, 0.5, 0.5, 0.]);
        p.configure_lane(a, p.patch_id(0), Some(c)).unwrap();
        assert!(
            bus.play_routed(
                pools(),
                vec![empty(1)],
                vec![0],
                100,
                125,
                4,
                &p,
                vec![None, None, None, None]
            )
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
        bus.play_routed(
            pools(),
            vec![pattern],
            vec![0],
            100,
            125,
            4,
            &p,
            p.lanes().iter().map(|_| None).collect(),
        )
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

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn stopped_preview_follows_track_changes_and_replaced_effects() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        let lane = project.add_lane();
        project.set_track_destination(1, lane).unwrap();
        project
            .configure_lane(lane, project.patch_id(0), Some(MASTER))
            .unwrap();
        project
            .configure_lane(MASTER, project.patch_id(0), None)
            .unwrap();

        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut transport = Transport::default();
        let mut render = || {
            let mut frame = [0f32; 2];
            bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
            frame
        };
        let swap = fx("audioin x,y; audioout l,r; l=y; r=x;");
        let half = fx("audioin x,y; audioout l,r; l=x*0.5; r=y*0.5;");
        bus.set_preview_fx(&project, 1, vec![Some(swap.voice()), Some(half.voice())])
            .unwrap();
        bus.send(Event::On {
            key: 1,
            note: 49,
            velocity: 64,
        });
        assert_eq!(render(), [0.25, 0.25]);
        assert_eq!(render(), [0., 0.25]);
        bus.select_preview_track(0);
        assert_eq!(render(), [0., 0.5]);
        bus.set_preview_fx(&project, 1, vec![Some(half.voice()), Some(half.voice())])
            .unwrap();
        assert_eq!(render(), [0.125, 0.]);
        assert_eq!(bus.playback.retired_preview.len(), 1);
        bus.clear_preview_fx().unwrap();
        assert_eq!(render(), [0.5, 0.]);
        bus.collect();
        assert!(bus.playback.retired_preview.is_empty());
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn preview_control_reaches_shared_fx_without_resetting_independent_delays() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        let lane = project.add_lane();
        project.set_track_destination(0, lane).unwrap();
        let id = project.add_patch("Delay");
        project
            .configure_lane(lane, Some(id), Some(MASTER))
            .unwrap();
        project.configure_lane(MASTER, Some(id), None).unwrap();
        let patch = fx("audioin x,y; param level=1; float last; audioout l,r;
            l=x*level; r=last; last=x;");
        let bus = Bus::new();
        bus.set_preview_fx(&project, 0, vec![Some(patch.voice()), Some(patch.voice())])
            .unwrap();
        bus.send(Event::On {
            key: 1,
            note: 49,
            velocity: 64,
        });
        let mut preview = pools().pop().unwrap();
        let mut transport = Transport::default();
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.5, 0.]);
        bus.set_preview_control(id.index(), 0, 0, 0.5).unwrap();
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.125, 0.5]);
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.125, 0.25]);
    }

    // SPEC.md §4 – Routing i trackern
    #[test]
    fn preview_and_tracks_share_one_nonlinear_effect_before_master() {
        use synthen::project::MASTER;
        let mut project = Bus::test_project();
        let lane = project.add_lane();
        project.set_track_destination(1, lane).unwrap();
        project
            .configure_lane(lane, project.patch_id(0), Some(MASTER))
            .unwrap();
        project
            .configure_lane(MASTER, project.patch_id(0), None)
            .unwrap();
        let effect = fx("audioin x,y; audioout l,r; l=x*x; r=y*y;");
        let master = fx("audioin x,y; audioout l,r; l=x*0.5; r=y*0.5;");
        let voices = || vec![Some(master.voice()), Some(effect.voice())];
        let bus = Bus::new();
        bus.set_preview_fx(&project, 1, voices()).unwrap();
        let mut pattern = empty(64);
        pattern[1][0] = Cell::note(49, 64).unwrap();
        bus.play_routed(
            pools(),
            vec![pattern],
            vec![0],
            100,
            125,
            4,
            &project,
            voices(),
        )
        .unwrap();
        bus.send(Event::On {
            key: 1,
            note: 60,
            velocity: 64,
        });
        let mut preview = pools().pop().unwrap();
        let mut transport = Transport::default();
        let mut frame = [0f32; 2];
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.5, 0.5]);
        bus.select_preview_track(0);
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.375, 0.]);
        bus.stop();
        bus.render_with_transport(&mut preview, &mut frame, 2, &mut transport);
        assert_eq!(frame, [0.25, 0.]);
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

    // SPEC.md §110 – Transport och låtkonstanter
    #[test]
    fn stopped_preview_has_song_constants() {
        let p = Bus::test_project();
        let routing = Routing::compile(&p, vec![None]).unwrap();
        let lines = p.sequence().len() * p.rows();
        assert_eq!(routing.random.transport_word(0), p.rows_per_beat());
        assert_eq!(routing.random.transport_word(2), p.rows() as u32);
        assert_eq!(
            routing.random.transport_word(4),
            p.sample_at_row(lines as u64).unwrap() as u32
        );
        assert_eq!(routing.random.transport_word(5), 0);
    }

    // SPEC.md §110 – Transport och låtkonstanter
    #[test]
    fn dsp_transport_follows_pattern_ids_and_actual_loop_boundaries() {
        let bus = Bus::new();
        let mut preview = pools().pop().unwrap();
        let mut transport = Transport::default();
        let sequence = [1, 0, 1];
        let boundary = |row: usize| row * 100 * 60 / (127 * 4);
        for rows in [2, 8] {
            bus.play(
                pools(),
                vec![empty(rows); 2],
                sequence.to_vec(),
                100,
                127,
                4,
            )
            .unwrap();
            let lines = rows * sequence.len();
            for row in 0..lines * 2 {
                let line = row % lines;
                let origin = boundary(row - line);
                let length = boundary(row - line + lines) - origin;
                let start = boundary(row);
                let end = boundary(row + 1);
                for index in start..end {
                    bus.render_with_transport(&mut preview, &mut [0.; 2], 2, &mut transport);
                    let state = &transport.song.as_ref().unwrap().routing.random;
                    let sample = index - origin;
                    let phase = (index - start) as f32 / (end - start) as f32;
                    let ints = [
                        4,
                        sequence.len(),
                        rows,
                        lines,
                        length,
                        sample,
                        line / rows,
                        sequence[line / rows],
                        line % rows,
                        line,
                    ];
                    for (slot, expected) in ints.into_iter().enumerate() {
                        assert_eq!(state.transport_word(slot as u8), expected as u32);
                    }
                    let floats = [
                        sample as f32 / 100.,
                        phase,
                        (line as f32 + phase) / 4.,
                        sample as f32 / (length - 1) as f32,
                    ];
                    for (slot, expected) in floats.into_iter().enumerate() {
                        assert_eq!(
                            f32::from_bits(state.transport_word(10 + slot as u8)),
                            expected
                        );
                    }
                }
            }
        }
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
