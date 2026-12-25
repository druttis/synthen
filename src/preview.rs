mod monitor;
mod transport;
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use midir::{MidiInput, MidiInputConnection};
use monitor::MonitorRing;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};
use synthen::live::{Event, Pool};
#[cfg(test)]
use synthen::vm::Graph;
pub use transport::{Transport, delayed_lanes};

pub fn instrument(rate: u32) -> Result<Pool, String> {
    crate::designer::model::Model::default().build(rate)
}

pub enum Edit {
    Replace(Pool),
    Switch(Pool, usize),
    Set(usize, usize, f32),
    Pair(usize, (usize, f32), (usize, f32)),
    Monitor(u64, [Option<usize>; 4]),
}

pub struct Bus {
    playback: transport::Playback,
    edits: ArrayQueue<Edit>,
    retired: ArrayQueue<Pool>,
    events: ArrayQueue<(usize, Event)>,
    requested: AtomicUsize,
    applied: AtomicUsize,
    overflow: AtomicBool,
    pub scope: ArrayQueue<f32>,
    pub monitors: MonitorRing,
    pub voices: AtomicUsize,
    pub track_voices: AtomicUsize,
    pub failed: AtomicBool,
}

impl Bus {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            playback: transport::Playback::new(),
            edits: ArrayQueue::new(64),
            retired: ArrayQueue::new(4),
            events: ArrayQueue::new(512),
            requested: AtomicUsize::new(0),
            applied: AtomicUsize::new(0),
            overflow: AtomicBool::new(false),
            scope: ArrayQueue::new(4096),
            monitors: MonitorRing::new(),
            voices: AtomicUsize::new(0),
            track_voices: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
        })
    }

    pub fn send(&self, event: Event) {
        if event == Event::Panic {
            self.stop();
        }
        if self
            .events
            .push((self.requested.load(Relaxed), event))
            .is_err()
        {
            self.overflow.store(true, Relaxed);
        }
    }

    // The UI is the sole producer of patch switches. Old note events must
    // never start voices on a newly selected instrument.
    pub fn switch_patch(&self, pool: Pool) -> Result<(), String> {
        let id = self.requested.load(Relaxed).wrapping_add(1);
        self.edit(Edit::Switch(pool, id))?;
        self.requested.store(id, Relaxed);
        Ok(())
    }

    pub fn edit(&self, edit: Edit) -> Result<(), String> {
        self.edits.push(edit).map_err(|_| "Audio queue busy".into())
    }

    pub fn collect(&self) {
        self.playback.collect();
        while self.retired.pop().is_some() {}
    }

    fn apply_edits(&self, pool: &mut Pool) {
        // The audio thread is the sole producer of retired pools. Only pop
        // when there is space to hand the old pool back for UI-side cleanup.
        for _ in 0..self.edits.len() {
            if self.retired.is_full() {
                break;
            }
            match self.edits.pop() {
                Some(Edit::Set(node, input, value)) => {
                    pool.set_port(node, input, value);
                }
                Some(Edit::Pair(node, (x, a), (y, b))) => {
                    pool.set_port(node, x, a);
                    pool.set_port(node, y, b);
                }
                Some(Edit::Monitor(generation, nodes)) => pool.monitor(generation, nodes),
                Some(Edit::Switch(next, id)) => {
                    let old = std::mem::replace(pool, next);
                    assert!(self.retired.push(old).is_ok());
                    self.applied.store(id, Relaxed);
                }
                Some(Edit::Replace(mut next)) => {
                    next.monitor(0, [None; 4]);
                    next.resume_held(pool);
                    std::mem::swap(pool, &mut next);
                    assert!(self.retired.push(next).is_ok());
                }
                None => break,
            }
        }
    }

    #[cfg(test)]
    pub fn render<T: FromSample<f32>>(&self, pool: &mut Pool, data: &mut [T], channels: usize) {
        self.render_with_transport(pool, data, channels, &mut Transport::default());
    }

    pub fn render_with_transport<T: FromSample<f32>>(
        &self,
        pool: &mut Pool,
        data: &mut [T],
        channels: usize,
        transport: &mut Transport,
    ) {
        self.apply_edits(pool);
        transport.prepare(&self.playback);
        if self.overflow.swap(false, Relaxed) {
            for _ in 0..self.events.len() {
                self.events.pop();
            }
            pool.event(Event::Panic);
        }
        for frame in data.chunks_exact_mut(channels) {
            // Preserve a trigger even when both edges arrived inside one buffer.
            if !self.events.is_empty()
                && self.edits.is_empty()
                && let Some((id, event)) = self.events.pop()
                && id == self.applied.load(Relaxed)
            {
                pool.event(event);
            }
            let (mut mix, snapshot) = pool.sample_with_monitors();
            transport.mix(&self.playback, &mut mix);
            if let Some(snapshot) = snapshot {
                // If the UI stalls, retain recent samples including release tails.
                self.monitors.push(snapshot);
            }
            let [l, r] = mix.map(|x| if x.is_finite() { x.clamp(-1., 1.) } else { 0. });
            let _ = self.scope.push(l);
            for (index, sample) in frame.iter_mut().enumerate() {
                let x = match index {
                    0 if channels == 1 => (l + r) * 0.5,
                    0 => l,
                    1 => r,
                    _ => 0.,
                };
                *sample = T::from_sample_(x);
            }
        }
        transport.publish_peaks(&self.playback);
        self.voices.store(pool.active(), Relaxed);
        self.track_voices.store(transport.voices(), Relaxed);
    }
}

// SPEC.md §5 – XY och oscilloskop i Panel
#[test]
fn paired_edit_and_four_monitors_share_a_sample_without_changing_audio() {
    let mut graph = Graph::default();
    graph
        .add("in x; in y; out sum; audioout l, r; sum=x+y; l=x; r=y;")
        .unwrap();
    for i in 1..4 {
        graph.add(&format!("out signal; signal={i};")).unwrap();
    }
    let patch = graph.compile(48000).unwrap();
    let mut pool = Pool::new(&patch, 2).unwrap();
    let bus = Bus::new();
    bus.edit(Edit::Monitor(7, [Some(0), Some(1), Some(2), Some(3)]))
        .unwrap();
    bus.edit(Edit::Pair(0, (0, 0.125), (1, 0.25))).unwrap();
    let mut frame = [0f32; 2];
    for key in [1, 2] {
        bus.send(Event::On {
            key,
            note: 49,
            velocity: 128,
        });
        bus.render(&mut pool, &mut frame, 2);
    }
    assert_eq!(frame, [0.25, 0.5]);
    assert_eq!(bus.monitors.pop(), Some((7, [0.375, 1., 2., 3.])));
    bus.send(Event::Off { key: 1 });
    bus.render(&mut pool, &mut frame, 2);
    assert_eq!(frame, [0.25, 0.5]);
    assert_eq!(bus.monitors.pop(), Some((7, [0.75, 2., 4., 6.])));
    bus.send(Event::Off { key: 2 });
    bus.render(&mut pool, &mut frame, 2);
    assert_eq!(bus.monitors.pop(), Some((7, [0.375, 1., 2., 3.])));
    bus.render(&mut pool, &mut [0f32; 32], 2);
    assert!(bus.monitors.is_empty());
}

// SPEC.md §5 – XY och oscilloskop i Panel
#[test]
fn replacing_patch_drops_old_monitors_and_preserves_playback() {
    let bus = Bus::new();
    let mut pool = instrument(48000).unwrap();
    let mut reference = instrument(48000).unwrap();
    let event = Event::On {
        key: 1,
        note: 58,
        velocity: 128,
    };
    bus.send(event);
    reference.event(event);
    bus.edit(Edit::Monitor(1, [Some(0), None, None, None]))
        .unwrap();
    bus.edit(Edit::Replace(instrument(48000).unwrap())).unwrap();
    let mut frame = [0f32; 2];
    bus.render(&mut pool, &mut frame, 2);
    assert_eq!(frame, reference.sample());
    assert!(bus.monitors.is_empty());
    bus.edit(Edit::Monitor(2, [Some(0), None, None, None]))
        .unwrap();
    for _ in 0..64 {
        bus.render(&mut pool, &mut frame, 2);
        assert_eq!(frame, reference.sample());
    }
    assert_eq!(bus.monitors.pop().unwrap().0, 2);
}

// SPEC.md §5 – Moduler
#[test]
fn live_edits_keep_phase_and_patch_swaps_preserve_key_ownership() {
    let bus = Bus::new();
    let mut pool = instrument(48000).unwrap();
    let mut reference = instrument(48000).unwrap();
    let press = Event::On {
        key: 12,
        note: 58,
        velocity: 128,
    };
    bus.send(press);
    reference.event(press);
    let mut first = [0f32; 128];
    bus.render(&mut pool, &mut first, 1);
    for _ in first {
        reference.sample();
    }
    bus.edit(Edit::Set(0, 1, 0.5)).unwrap();
    let mut frame = [0f32; 2];
    bus.render(&mut pool, &mut frame, 2);
    assert_eq!(frame, reference.sample().map(|x| x * 0.5));
    bus.edit(Edit::Replace(instrument(48000).unwrap())).unwrap();
    bus.render(&mut pool, &mut frame, 2);
    assert_eq!(pool.active(), 1);
    assert_eq!(bus.retired.len(), 1);
    bus.collect();
    assert!(bus.retired.is_empty());
    bus.send(Event::Off { key: 12 });
    bus.render(&mut pool, &mut [0f32; 16000], 1);
    assert_eq!(pool.active(), 0);
}

// SPEC.md §3 – Liveförhandslyssning, §8 – Verifieringsfall för första prototypen
#[test]
fn short_press_keeps_both_trigger_edges_in_one_buffer() {
    let mut graph = Graph::default();
    graph
        .add("gtin g, t; audioout l, r; l = g; r = t;")
        .unwrap();
    let mut pool = Pool::new(&graph.compile(48000).unwrap(), 1).unwrap();
    let bus = Bus::new();
    bus.send(Event::midi(&[0x90, 60, 64]).unwrap());
    bus.send(Event::midi(&[0x80, 60, 0]).unwrap());
    let mut samples = [0f32; 6];
    bus.render(&mut pool, &mut samples, 2);
    assert_eq!(samples, [1., 1., 0., 1., 0., 0.]);
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    bus: Arc<Bus>,
) -> Result<Stream, String> {
    let mut pool = instrument(config.sample_rate.0)?;
    let mut transport = Transport::default();
    let channels = config.channels as usize;
    let errors = bus.clone();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                bus.render_with_transport(&mut pool, data, channels, &mut transport)
            },
            move |_| errors.failed.store(true, Relaxed),
            None,
        )
        .map_err(|e| e.to_string())
}

pub fn audio(bus: Arc<Bus>) -> Result<(Stream, u32), String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no audio output")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, &config, bus),
        SampleFormat::I16 => build::<i16>(&device, &config, bus),
        SampleFormat::U16 => build::<u16>(&device, &config, bus),
        SampleFormat::I32 => build::<i32>(&device, &config, bus),
        format => Err(format!("unsupported audio format {format}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, config.sample_rate.0))
}

pub fn midi(bus: Arc<Bus>, index: usize) -> Result<(MidiInputConnection<()>, String), String> {
    let input = MidiInput::new("Synthen").map_err(|e| e.to_string())?;
    let ports = input.ports();
    let port = ports.get(index).ok_or("no MIDI input")?;
    let name = input.port_name(port).map_err(|e| e.to_string())?;
    let connection = input
        .connect(
            port,
            "Synthen",
            move |_, bytes, _| {
                if let Some(event) = Event::midi(bytes) {
                    bus.send(event);
                }
            },
            (),
        )
        .map_err(|e| e.to_string())?;
    Ok((connection, name))
}

pub fn list_devices() -> Result<(), String> {
    match cpal::default_host().default_output_device() {
        Some(d) => println!(
            "Audio: {} / {:?}",
            d.name().unwrap_or_default(),
            d.default_output_config()
        ),
        None => println!("No audio output"),
    }
    let input = MidiInput::new("Synthen").map_err(|e| e.to_string())?;
    println!("MIDI inputs: {}", input.port_count());
    for (i, p) in input.ports().iter().enumerate() {
        println!("{i}  {}", input.port_name(p).unwrap_or_default());
    }
    Ok(())
}
