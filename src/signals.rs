//! Song-wide scalar signals. Only compilation looks at DSP identifiers.
use crate::dsp::{Binding, Kind};
use std::hash::{DefaultHasher, Hash, Hasher};

pub const LIMIT: usize = 256;

/// One preallocated table per renderer. A lane reads the completed prefix
/// before its own outputs become visible to subsequent lanes.
pub struct Signals {
    // One-based links keep zero available for the empty bucket.
    heads: [u16; LIMIT],
    next: [u16; LIMIT],
    keys: [u64; LIMIT],
    values: [f32; LIMIT],
    len: usize,
}

impl Default for Signals {
    fn default() -> Self {
        Self::empty()
    }
}

impl Signals {
    pub const fn empty() -> Self {
        Self {
            heads: [0; LIMIT],
            next: [0; LIMIT],
            keys: [0; LIMIT],
            values: [0.; LIMIT],
            len: 0,
        }
    }

    pub fn clear(&mut self) {
        if self.len > 0 {
            self.heads.fill(0);
        }
        self.len = 0;
    }

    fn index(&self, key: u64) -> Option<usize> {
        let mut link = self.heads[key as usize % LIMIT];
        while link != 0 {
            let i = link as usize - 1;
            if self.keys[i] == key {
                return Some(i);
            }
            link = self.next[i];
        }
        None
    }

    fn write(&mut self, key: u64, value: f32) {
        if let Some(i) = self.index(key) {
            self.values[i] = value;
        } else if self.len < LIMIT {
            let i = self.len;
            let head = &mut self.heads[key as usize % LIMIT];
            self.next[i] = *head;
            self.len += 1;
            *head = self.len as u16;
            self.keys[i] = key;
            self.values[i] = value;
        }
    }
}

/// Slots differ between the reference graph (node and binding) and
/// the compiled stack player (linear memory address).
#[derive(Debug, Default)]
pub(crate) struct Ports<S> {
    inputs: Vec<(u64, S)>,
    outputs: Vec<(u64, S)>,
}

impl<S: Copy> Ports<S> {
    pub fn add(&mut self, binding: &Binding, slot: S) {
        let ports = match binding.kind {
            Kind::GlobalIn => &mut self.inputs,
            Kind::GlobalOut => &mut self.outputs,
            _ => return,
        };
        let mut hash = DefaultHasher::new();
        binding.name.hash(&mut hash);
        ports.push((hash.finish(), slot));
    }

    pub fn read(&self, signals: &Signals, mut set: impl FnMut(S, f32)) {
        for &(key, slot) in &self.inputs {
            let value = signals.index(key).map_or(0., |i| signals.values[i]);
            set(slot, value);
        }
    }

    pub fn publish(&self, signals: &mut Signals, get: impl Fn(S) -> f32) {
        for &(key, slot) in &self.outputs {
            signals.write(key, get(slot));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dsp,
        live::{Event, Pool},
        stack,
        vm::{Frame, Graph},
    };

    fn graph(source: &str) -> Graph {
        let mut graph = Graph::default();
        graph.add(source).unwrap();
        graph
    }

    // SPEC.md §11 – Globala signaler
    #[test]
    fn named_signals_are_scalar_and_input_is_read_only() {
        assert!(dsp::compile("globalin rate; rate = 1;").is_err());
        assert!(dsp::compile("globalout rate[2];").is_err());
        // Existing identifiers remain legal.
        assert!(
            dsp::compile("float globalin; out globalout; globalin = 1; globalout = globalin;")
                .is_ok()
        );
    }

    // SPEC.md §11 – Globala signaler
    #[test]
    fn full_table_keeps_first_256_distinct_names_and_accepts_replacement() {
        let mut signals = Signals::default();
        let mut outputs = Graph::default();
        for i in 0..=256 {
            outputs
                .add(&format!("globalout signal{i}; signal{i}=1;"))
                .unwrap();
        }
        outputs.add("globalout signal255; signal255=2;").unwrap();
        let mut publisher = outputs.compile(44100).unwrap().voice();
        publisher.process(&mut Frame::default());
        publisher.publish_signals(&mut signals);
        let mut reader = graph(
            "globalin signal255; globalin signal256; audioout l,r; l=signal255; r=signal256;",
        )
        .compile(44100)
        .unwrap()
        .voice();
        reader.read_signals(&signals);
        assert_eq!(reader.process(&mut Frame::default()).audio, [2., 0.]);
    }

    // SPEC.md §11 – Globala signaler
    #[test]
    fn ordered_lanes_publish_to_both_players_and_clear_between_samples() {
        let mut signals = Signals::default();
        let source = "globalout a; globalout b; a=0.25; b=-0.5;";
        let transform = "globalin b; globalout a; a=b*1.5;";
        let reader = "globalin a; globalin b; globalin absent; audioout l,r; l=a; r=b+absent;";
        let mut first = graph(source).compile(44100).unwrap().voice();
        let next = stack::Patch::compile_fixed_graph(graph(transform), 44100, &[]).unwrap();
        let mut second = next.voice();
        let mut vm = graph(reader).compile(44100).unwrap().voice();
        let fixed = stack::Patch::compile_fixed_graph(graph(reader), 44100, &[]).unwrap();
        let mut stack = fixed.voice();
        let mut check = |signals: &Signals, expected| {
            vm.read_signals(signals);
            stack.read_signals(signals);
            assert_eq!(vm.process(&mut Frame::default()).audio, expected);
            assert_eq!(stack.process(&mut Frame::default()), expected);
        };
        check(&signals, [0.; 2]);
        first.process(&mut Frame::default());
        first.publish_signals(&mut signals);
        check(&signals, [0.25, -0.5]);
        second.read_signals(&signals);
        second.process(&mut Frame::default());
        second.publish_signals(&mut signals);
        check(&signals, [-0.75, -0.5]);
        signals.clear();
        check(&signals, [0.; 2]);
    }

    // SPEC.md §11 – Globala signaler, §10 – Voice och Global
    #[test]
    fn polyphonic_readers_share_song_input_including_legacy_global_nodes() {
        let mut signals = Signals::default();
        let source = "globalout depth; depth=0.25;";
        let mut first = graph(source).compile(44100).unwrap().voice();
        first.process(&mut Frame::default());
        first.publish_signals(&mut signals);
        let instrument = || {
            let mut g = graph("globalin depth; out x; x = depth * 2;");
            g.set_global(0, true).unwrap();
            g.add("globalin depth; in x; audioout l,r; l=x; r=depth;")
                .unwrap();
            g.connect(0, "x", 1, "x").unwrap();
            g
        };
        let mut vm = Pool::new(&instrument().compile(44100).unwrap(), 2).unwrap();
        let patch = stack::Patch::compile_fixed_graph(instrument(), 44100, &[]).unwrap();
        let mut stack = Pool::from_stack(&patch, 2).unwrap();
        for key in 0..2 {
            let event = Event::On {
                key,
                note: 60,
                velocity: 128,
            };
            vm.event(event);
            stack.event(event);
        }
        vm.read_signals(&signals);
        stack.read_signals(&signals);
        assert_eq!(vm.sample(), [1., 0.5]);
        assert_eq!(stack.sample(), [1., 0.5]);
    }
}
