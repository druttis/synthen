//! Preallocated voice pool shared by tracker playback and keyboard preview.
use crate::{
    cell::Cell,
    random::{Random, fresh_seed},
    vm::{Frame, Patch, Voice},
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
}

impl<V> Player<V> {
    fn release(&mut self) {
        self.held = None;
        self.frame.gate = false;
        self.frame.trigger = true;
    }
}

pub type MonitorFrame = (u64, [f32; 4]);

pub struct Pool<V = Voice<()>, R = Random> {
    random: R,
    players: Vec<Player<V>>,
    next: usize,
    monitors: [Option<(usize, usize)>; 4],
    generation: u64,
    countdown: u8,
}

impl Pool {
    pub fn new(patch: &Patch, capacity: usize) -> Option<Self> {
        Self::with_seed(patch, capacity, fresh_seed())
    }

    pub fn with_seed(patch: &Patch, capacity: usize, seed: u64) -> Option<Self> {
        Self::create(capacity, seed, || patch.pooled_voice())
    }

    /// Tracks share the song's generator rather than owning private streams.
    pub fn into_shared(self) -> Pool<Voice<()>, ()> {
        Pool {
            random: (),
            players: self.players,
            next: self.next,
            monitors: self.monitors,
            generation: self.generation,
            countdown: self.countdown,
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
        Self::create(capacity, seed, || patch.pooled_voice())
    }

    pub fn sample(&mut self) -> [f32; 2] {
        let mut mix = [0.; 2];
        for player in &mut self.players {
            if player.active {
                let [left, right] = player
                    .voice
                    .process_with_random(&mut player.frame, &mut self.random);
                player.active = player.voice.active();
                mix[0] += left;
                mix[1] += right;
            }
        }
        mix
    }
}

impl<V> Pool<V> {
    fn create(capacity: usize, seed: u64, mut voice: impl FnMut() -> V) -> Option<Self> {
        if !(1..=16).contains(&capacity) {
            return None;
        }
        let players = (0..capacity)
            .map(|_| Player {
                voice: voice(),
                frame: Frame::default(),
                held: None,
                active: false,
            })
            .collect();
        Some(Self {
            random: Random::new(seed),
            players,
            next: 0,
            monitors: [None; 4],
            generation: 0,
            countdown: 0,
        })
    }
}

impl<V, R> Pool<V, R> {
    /// A tracker column has one held key, even when prior voices are releasing.
    pub fn row(&mut self, cell: Cell) {
        match cell.code() {
            0 => {}
            121 => self.event(Event::Off { key: 0 }),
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
        self.sample_with_monitors().0
    }

    pub fn monitor(&mut self, generation: u64, nodes: [Option<usize>; 4]) {
        self.monitors = nodes.map(|node| {
            let id = node?;
            Some((id, self.players[0].voice.signal_slot(id)?))
        });
        self.generation = generation;
        self.countdown = 0;
    }

    /// Decimate the UI stream, but always report a voice's final sample.
    pub fn sample_with_monitors(&mut self) -> ([f32; 2], Option<MonitorFrame>) {
        let mut random = self.random;
        let output = self.sample_with_random(&mut random);
        self.random = random;
        output
    }
}

impl<R> Pool<Voice<()>, R> {
    pub fn sample_with_random(&mut self, random: &mut Random) -> ([f32; 2], Option<MonitorFrame>) {
        let mut mix = [0.0; 2];
        let monitoring = self.monitors.iter().any(Option::is_some);
        let mut signals = [0.; 4];
        let mut played = false;
        let mut ended = false;
        for player in &mut self.players {
            if !player.active {
                continue;
            }
            let output = player.voice.process_with_random(&mut player.frame, random);
            if monitoring {
                played = true;
                ended |= !output.active;
                for (sum, port) in signals.iter_mut().zip(&self.monitors) {
                    if let Some((node, slot)) = *port {
                        *sum += player.voice.signal(node, slot);
                    }
                }
            }
            player.active = output.active;
            mix[0] += output.audio[0];
            mix[1] += output.audio[1];
        }
        let snapshot = if !played {
            self.countdown = 0;
            None
        } else if ended || self.countdown == 0 {
            self.countdown = 3;
            Some((self.generation, signals))
        } else {
            self.countdown -= 1;
            None
        };
        (mix, snapshot)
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
