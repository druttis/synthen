mod transport;
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use midir::{MidiInput, MidiInputConnection};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed},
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
}

pub struct Bus {
    playback: transport::Playback,
    bpm: AtomicU32,
    edits: ArrayQueue<Edit>,
    retired: ArrayQueue<Pool>,
    events: ArrayQueue<(usize, Event)>,
    requested: AtomicUsize,
    applied: AtomicUsize,
    overflow: AtomicBool,
    pub scope: ArrayQueue<f32>,
    pub voices: AtomicUsize,
    pub track_voices: AtomicUsize,
    pub failed: AtomicBool,
}

impl Bus {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            playback: transport::Playback::new(),
            bpm: AtomicU32::new(synthen::dsp::DEFAULT_BPM),
            edits: ArrayQueue::new(64),
            retired: ArrayQueue::new(4),
            events: ArrayQueue::new(512),
            requested: AtomicUsize::new(0),
            applied: AtomicUsize::new(0),
            overflow: AtomicBool::new(false),
            scope: ArrayQueue::new(4096),
            voices: AtomicUsize::new(0),
            track_voices: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
        })
    }

    pub fn set_bpm(&self, bpm: u32) {
        self.bpm.store(bpm, Relaxed);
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
                Some(Edit::Switch(next, id)) => {
                    let old = std::mem::replace(pool, next);
                    assert!(self.retired.push(old).is_ok());
                    self.applied.store(id, Relaxed);
                }
                Some(Edit::Replace(mut next)) => {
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
        // All voices, including preview and routed effects, must observe
        // the same generation for every frame in this hardware block.
        synthen::vm::with_native_buffer(|| self.render_block(pool, data, channels, transport));
    }

    fn render_block<T: FromSample<f32>>(
        &self,
        pool: &mut Pool,
        data: &mut [T],
        channels: usize,
        transport: &mut Transport,
    ) {
        self.apply_edits(pool);
        transport.prepare(&self.playback);
        // A stopped tracker may change tempo while audition notes and FX are
        // still sounding. Update the whole preview at one block boundary.
        let bpm = self.bpm.load(Relaxed);
        pool.set_bpm(bpm);
        transport.set_preview_bpm(bpm);
        if self.overflow.swap(false, Relaxed) {
            for _ in 0..self.events.len() {
                self.events.pop();
            }
            pool.event(Event::Panic);
            transport.clear_preview_history();
        }
        static EMPTY: synthen::signals::Signals = synthen::signals::Signals::empty();
        for frame in data.chunks_exact_mut(channels) {
            // Preserve a trigger even when both edges arrived inside one buffer.
            if !self.events.is_empty()
                && self.edits.is_empty()
                && let Some((id, event)) = self.events.pop()
                && (event == Event::Panic || id == self.applied.load(Relaxed))
            {
                if event == Event::Panic {
                    transport.clear_preview_history();
                }
                pool.event(event);
            }
            let mix = transport.render(&self.playback, |signals, last_fx, state| {
                pool.set_last_fx(last_fx);
                pool.read_signals(signals.unwrap_or(&EMPTY));
                // An idle audition pool can still run global nodes. Keep
                // those away from the song's state until a note is active.
                match state {
                    Some(state) if pool.active() != 0 => pool.sample_with_random(state),
                    _ => pool.sample(),
                }
            });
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
        self.voices.store(pool.active(), Relaxed);
        self.track_voices.store(transport.voices(), Relaxed);
    }
}

// SPEC.md §18.3 – Språk och tillstånd, §18.5 – Realtidsbyte
#[test]
fn live_controls_preserve_running_state_and_never_replace_the_pool() {
    let mut graph = Graph::default();
    graph.add("out y; y = 0.125;").unwrap();
    graph
        .add(
            "param gain = 1; modin depth = 0.5; float x; audioout l,r;
               x += 0.015625; l = x*gain; r = depth;",
        )
        .unwrap();
    graph.connect(0, "y", 1, "depth").unwrap();
    let mut pool = Pool::new(&graph.compile(48000).unwrap(), 1).unwrap();
    let bus = Bus::new();
    bus.send(Event::On {
        key: 12,
        note: 58,
        velocity: 128,
    });
    for (block, gain) in [1., 0.25, 0., 0.5, 1.].into_iter().enumerate() {
        bus.edit(Edit::Set(1, 0, gain)).unwrap();
        bus.edit(Edit::Set(1, 1, -gain)).unwrap();
        let mut data = [0f32; 16];
        bus.render(&mut pool, &mut data, 2);
        for (frame, &pair) in data.as_chunks::<2>().0.iter().enumerate() {
            let elapsed = (block * 8 + frame + 1) as f32;
            assert_eq!(pair, [elapsed * gain / 64., -gain / 8.]);
        }
        assert_eq!(pool.active(), 1);
        assert!(bus.retired.is_empty());
    }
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
