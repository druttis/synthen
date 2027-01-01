//! Preallocated voice pool shared by tracker playback and keyboard preview.
use crate::{
    cell::Cell,
    random::{PlayerState as Random, fresh_seed},
    vm::{Frame, History, HistoryUse, Patch, Voice, history},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    On { key: u16, note: u8, velocity: u8 },
    Off { key: u16 },
    ReleaseKeyboard,
    Panic,
}

impl Event {
    pub fn midi(bytes: &[u8]) -> Option<Self> {
        let &[status, pitch @ 12..=127, velocity @ 0..=127] = bytes else {
            return None;
        };
        let key = 256 + u16::from(status & 15) * 128 + u16::from(pitch);
        match status & 0xf0 {
            0x80 => Some(Self::Off { key }),
            0x90 if velocity == 0 => Some(Self::Off { key }),
            0x90 => Some(Self::On {
                key,
                note: pitch - 11,
                velocity,
            }),
            _ => None,
        }
    }
}

struct Player<V> {
    voice: V,
    frame: Frame,
    held: Option<u16>,
    active: bool,
    reset_history: bool,
}

impl<V> Player<V> {
    fn release(&mut self) {
        self.held = None;
        self.frame.gate = false;
        self.frame.trigger = true;
    }
}

pub struct Pool<V = Voice<()>, R = Random> {
    reads: HistoryUse,
    random: R,
    players: Vec<Player<V>>,
    next: usize,
    last_track: [f32; 2],
    last_fx: [f32; 2],
}

impl Pool {
    pub fn new(patch: &Patch, capacity: usize) -> Option<Self> {
        Self::with_seed(patch, capacity, fresh_seed())
    }

    pub fn with_seed(patch: &Patch, capacity: usize, seed: u64) -> Option<Self> {
        patch.check_capacity(capacity).ok()?;
        Self::create(capacity, seed, patch.reads, |i| patch.pooled_voice(i == 0))
    }

    /// Tracks share the song's generator rather than owning private streams.
    pub fn into_shared(self) -> Pool<Voice<()>, ()> {
        Pool {
            reads: self.reads,
            random: (),
            players: self.players,
            next: self.next,
            last_track: self.last_track,
            last_fx: self.last_fx,
        }
    }
}

impl<'a> Pool<crate::stack::Voice<'a, ()>> {
    pub fn from_stack(patch: &'a crate::stack::Patch, capacity: usize) -> Option<Self> {
        Self::from_stack_with_seed(patch, capacity, fresh_seed())
    }

    pub fn from_stack_with_seed(
        patch: &'a crate::stack::Patch,
        capacity: usize,
        seed: u64,
    ) -> Option<Self> {
        patch.budget.check_capacity(capacity).ok()?;
        Self::create(capacity, seed, patch.reads, |i| {
            patch.stack_pool_voice(i == 0)
        })
    }

    pub fn sample(&mut self) -> [f32; 2] {
        let mut random = self.random.take();
        random.begin_sample();
        let mix = self.sample_with_random(&mut random);
        self.random = random;
        mix
    }

    pub(crate) fn sample_with_random(&mut self, random: &mut Random) -> [f32; 2] {
        let mut mix = [0.; 2];
        self.prepare_history(|v| &mut v.history);
        self.players[0].voice.process_globals(random);
        self.render_players(|player, shared| {
            let [left, right] = player
                .voice
                .process_local(&mut player.frame, random, shared);
            player.active = player.voice.active();
            mix[0] += left;
            mix[1] += right;
        });
        if self.reads.track {
            self.last_track = history(mix);
        }
        mix
    }

    /// Run the persistent control voice even while its gate is closed.
    pub(crate) fn sample_value(&mut self, frame: &mut Frame, random: &mut Random) {
        self.prepare_history(|v| &mut v.history);
        self.players[0].voice.process_with_random(frame, random);
    }

    /// Oldest surviving note, counted in round-robin allocations, plus
    /// the incoming note. An inactive slot in between must still be counted.
    pub(crate) fn capacity_for_next_note(&self) -> usize {
        let n = self.players.len();
        (0..n)
            .find(|&offset| self.players[(self.next + offset) % n].active)
            .map_or(1, |offset| n - offset + 1)
    }
}

impl<V> Pool<V> {
    fn create(
        capacity: usize,
        seed: u64,
        reads: HistoryUse,
        mut voice: impl FnMut(usize) -> V,
    ) -> Option<Self> {
        if !(1..=16).contains(&capacity) {
            return None;
        }
        let players = (0..capacity)
            .map(|i| Player {
                voice: voice(i),
                frame: Frame::default(),
                held: None,
                active: false,
                reset_history: false,
            })
            .collect();
        Some(Self {
            reads,
            random: Random::new(seed),
            players,
            next: 0,
            last_track: [0.; 2],
            last_fx: [0.; 2],
        })
    }
}

impl<V, R> Pool<V, R> {
    pub fn set_last_fx(&mut self, audio: [f32; 2]) {
        if self.reads.fx {
            self.last_fx = history(audio);
        }
    }

    pub fn clear_history(&mut self) {
        self.last_track = [0.; 2];
        self.last_fx = [0.; 2];
        for player in &mut self.players {
            player.reset_history = true;
        }
    }

    // Slot zero runs globals even during silence. Freeze both shared taps
    // before globals and all active voices, then publish the complete mix.
    fn prepare_history(&mut self, get: impl Fn(&mut V) -> &mut History) {
        if !self.reads.track && !self.reads.fx && !self.reads.voice {
            return;
        }
        for (i, player) in self.players.iter_mut().enumerate() {
            if i == 0 || player.active {
                let taps = get(&mut player.voice);
                taps.track = self.last_track;
                taps.fx = self.last_fx;
                if std::mem::take(&mut player.reset_history) {
                    taps.voice = [0.; 2];
                }
            }
        }
    }

    // Slot zero owns the instrument's global state even when its note is off.
    // No extra voice or per-sample copy of a graph is needed.
    fn render_players(&mut self, mut render: impl FnMut(&mut Player<V>, Option<&V>)) {
        let (first, rest) = self.players.split_first_mut().unwrap();
        if first.active {
            render(first, None);
        }
        for player in rest {
            if player.active {
                render(player, Some(&first.voice));
            }
        }
    }

    /// A tracker column has one held key, even when prior voices are releasing.
    pub fn row(&mut self, cell: Cell) {
        match cell.code() {
            0 => {}
            Cell::OFF_CODE => self.event(Event::Off { key: 0 }),
            note => self.event(Event::On {
                key: 0,
                note,
                velocity: cell.runtime_velocity(),
            }),
        }
    }

    pub fn event(&mut self, event: Event) {
        match event {
            Event::On {
                key,
                note,
                velocity,
            } => {
                if !(1..=120).contains(&note) || !(1..=128).contains(&velocity) {
                    return;
                }
                self.event(Event::Off { key });
                let player = &mut self.players[self.next];
                player.frame = Frame {
                    gate: true,
                    trigger: true,
                    note,
                    velocity: f32::from(velocity) / 128.0,
                    audio: [0.0; 2],
                };
                player.held = Some(key);
                player.active = true;
                // A key-up can replace the gate before this note renders.
                player.reset_history = true;
                self.next = (self.next + 1) % self.players.len();
            }
            Event::Off { key } => {
                if let Some(player) = self.players.iter_mut().find(|p| p.held == Some(key)) {
                    player.release();
                }
            }
            Event::ReleaseKeyboard => {
                for player in &mut self.players {
                    if player.held.is_some_and(|k| k < 256) {
                        player.release();
                    }
                }
            }
            Event::Panic => {
                self.clear_history();
                for player in &mut self.players {
                    player.held = None;
                    player.active = false;
                }
            }
        }
    }

    pub fn active(&self) -> usize {
        self.players.iter().filter(|player| player.active).count()
    }
}

impl Pool {
    pub fn sample(&mut self) -> [f32; 2] {
        let mut random = self.random.take();
        random.begin_sample();
        let output = self.sample_with_random(&mut random);
        self.random = random;
        output
    }
}

impl<R> Pool<Voice<()>, R> {
    pub fn signal_ports(&self) -> Vec<(u16, bool)> {
        self.players[0].voice.signal_ports()
    }

    pub fn same_signal_bindings(&self, other: &Self) -> bool {
        self.players[0]
            .voice
            .same_signal_bindings(&other.players[0].voice)
    }

    /// Value tracks keep one processor running even between events and after OFF.
    pub fn sample_value(&mut self, frame: &mut Frame, random: &mut Random) {
        self.prepare_history(|v| &mut v.history);
        self.players[0].voice.process_with_random(frame, random);
    }

    pub fn set_bpm(&mut self, bpm: u32) {
        for player in &mut self.players {
            player.voice.set_bpm(bpm);
        }
    }

    pub fn sample_with_random(&mut self, random: &mut Random) -> [f32; 2] {
        let mut mix = [0.0; 2];
        self.prepare_history(|v| &mut v.history);
        self.players[0].voice.process_globals(random);
        self.render_players(|player, shared| {
            let output = player
                .voice
                .process_local(&mut player.frame, random, shared);
            player.active = output.active;
            mix[0] += output.audio[0];
            mix[1] += output.audio[1];
        });
        if self.reads.track {
            self.last_track = history(mix);
        }
        mix
    }

    pub fn set_input(&mut self, node: usize, name: &str, value: f32) -> Result<(), String> {
        for player in &mut self.players {
            player.voice.set_input(node, name, value)?;
        }
        Ok(())
    }

    pub fn set_port(&mut self, node: usize, input: usize, value: f32) {
        for player in &mut self.players {
            player.voice.set_port(node, input, value);
        }
    }

    /// Restart held keys on a freshly compiled instrument, retaining key ownership.
    pub fn resume_held(&mut self, old: &Self) {
        for player in &old.players {
            if let Some(key) = player.held {
                self.event(Event::On {
                    key,
                    note: player.frame.note,
                    velocity: (player.frame.velocity * 128.0) as u8,
                });
            }
        }
    }
}

/// Stable order for same-sample control signals. Missing sources produce zero.
pub fn value_order(
    project: &crate::project::Project,
    ports: &[Vec<(u16, bool)>],
) -> Result<Vec<usize>, String> {
    if ports.len() != project.tracks().len() {
        return Err("Missing track signal bindings".into());
    }
    let mut writers = std::collections::BTreeMap::new();
    let mut pending = Vec::new();
    for (track, bindings) in ports.iter().enumerate() {
        if project.is_value(track) {
            pending.push(track);
        }
        for &(slot, output) in bindings {
            if output && (!project.is_value(track) || writers.insert(slot, track).is_some()) {
                return Err("Each published signal needs one Value track".into());
            }
        }
    }
    let mut ordered = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let next = pending
            .iter()
            .position(|&track| {
                ports[track].iter().all(|(slot, output)| {
                    *output
                        || writers
                            .get(slot)
                            .is_none_or(|source| ordered.contains(source))
                })
            })
            .ok_or("Cyclic Value track signals")?;
        ordered.push(pending.remove(next));
    }
    Ok(ordered)
}
