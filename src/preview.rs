use cpal::{
    FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use crossbeam_queue::ArrayQueue;
use midir::{MidiInput, MidiInputConnection};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};
use synthen::{
    live::{Event, Pool},
    vm::Graph,
};

const OSC: &str = "
    nin note;
    state phase;
    out wave;
    phase = fract(phase + 440 * exp2((note - 58) / 12.0) * DT);
    wave = sin(TAU * phase);";

const AMP: &str = "
    gtin gate, trigger;
    vin velocity;
    in wave;
    state level;
    aout active;
    audioout left, right;
    if gate { level = min(1, level + 160 * DT); }
    else { level = max(0, level - 5 * DT); }
    active = gate || level > 0;
    left = wave * level * velocity * 0.1;
    right = left;";

pub fn instrument(rate: u32) -> Result<Pool, String> {
    let mut g = Graph::default();
    let osc = g.add(OSC)?;
    let amp = g.add(AMP)?;
    g.connect(osc, "wave", amp, "wave")?;
    Ok(Pool::new(&g.compile(rate)?, 16).unwrap())
}

pub struct Bus {
    events: ArrayQueue<Event>,
    overflow: AtomicBool,
    pub scope: ArrayQueue<f32>,
    pub voices: AtomicUsize,
    pub failed: AtomicBool,
}

impl Bus {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            events: ArrayQueue::new(512),
            overflow: AtomicBool::new(false),
            scope: ArrayQueue::new(4096),
            voices: AtomicUsize::new(0),
            failed: AtomicBool::new(false),
        })
    }

    pub fn send(&self, event: Event) {
        if self.events.push(event).is_err() {
            self.overflow.store(true, Relaxed);
        }
    }

    pub fn render<T: FromSample<f32>>(&self, pool: &mut Pool, data: &mut [T], channels: usize) {
        if self.overflow.swap(false, Relaxed) {
            for _ in 0..self.events.len() {
                self.events.pop();
            }
            pool.event(Event::Panic);
        }
        for frame in data.chunks_exact_mut(channels) {
            // Preserve a trigger even when both edges arrived inside one buffer.
            if let Some(event) = self.events.pop() {
                pool.event(event);
            }
            let [l, r] = pool
                .sample()
                .map(|x| if x.is_finite() { x.clamp(-1., 1.) } else { 0. });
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
    }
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
    let channels = config.channels as usize;
    let errors = bus.clone();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| bus.render(&mut pool, data, channels),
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
