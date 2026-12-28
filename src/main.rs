mod designer;
mod device;
mod keyboard;
mod preview;
mod screen;

use keyboard::Keyboard;
use minifb::{Key, ScaleMode, Window, WindowOptions};
use preview::Bus;
use screen::Screen;
use std::sync::atomic::Ordering::Relaxed;
use synthen::live::Event;

const START: (usize, usize) = (1280, 800);

#[cfg(windows)]
fn initial_size() -> (usize, usize) {
    use windows_sys::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{
            AdjustWindowRect, SPI_GETWORKAREA, SystemParametersInfoW, WS_OVERLAPPEDWINDOW,
        },
    };
    let mut work = RECT::default();
    let mut frame = RECT::default();
    // SAFETY: Both RECTs remain writable for the calls. minifb creates a
    // titled, resizable WS_OVERLAPPEDWINDOW with no native menu.
    unsafe {
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) == 0
            || AdjustWindowRect(&mut frame, WS_OVERLAPPEDWINDOW, 0) == 0
        {
            return START;
        }
    }
    let w = (work.right - work.left) - (frame.right - frame.left);
    let h = (work.bottom - work.top) - (frame.bottom - frame.top);
    (
        START.0.min(w.max(1) as usize),
        START.1.min(h.max(1) as usize),
    )
}

#[cfg(not(windows))]
fn initial_size() -> (usize, usize) {
    START
}

struct Viewport {
    width: usize,
    height: usize,
    scale: [f32; 2],
    offset: [f32; 2],
}

impl Viewport {
    fn new((w, h): (usize, usize)) -> Option<Self> {
        if w == 0 || h == 0 {
            return None;
        }
        // Bound the framebuffer even for unusually large virtual desktops.
        let width = w.clamp(screen::W, 8192);
        let height = h.clamp(screen::H, 4320);
        // Match minifb's Windows AspectRatioStretch integer rounding.
        let aspect = width as f32 / height as f32;
        let (draw_w, draw_h) = if aspect > w as f32 / h as f32 {
            (w, ((w as f32 / aspect) as usize).clamp(1, h))
        } else {
            (((h as f32 * aspect) as usize).clamp(1, w), h)
        };
        Some(Self {
            width,
            height,
            scale: [width as f32 / draw_w as f32, height as f32 / draw_h as f32],
            offset: [((w - draw_w) / 2) as f32, ((h - draw_h) / 2) as f32],
        })
    }
}

// Silent VM probe for IDE consoles and the initial oscilloscope trace.
fn probe() -> Result<Vec<f32>, String> {
    let mut pool = preview::instrument(48000)?;
    pool.event(Event::On {
        key: 1,
        note: 58,
        velocity: 128,
    });
    for _ in 0..480 {
        pool.sample();
    }
    let trace: Vec<_> = (0..640).map(|_| pool.sample()[0]).collect();
    let peak = trace.iter().map(|x| x.abs()).fold(0.0, f32::max);
    pool.event(Event::Off { key: 1 });
    let mut release = 0;
    while pool.active() > 0 && release < 48000 {
        pool.sample();
        release += 1;
    }
    println!("SYNTHEN  |  Reference VM  |  48000 Hz");
    println!(
        "OSC -> AMP  |  A-4  |  peak {peak:.4}  |  release {release} samples  |  active {}",
        pool.active()
    );
    if peak == 0.0 || pool.active() != 0 {
        return Err("VM probe failed".into());
    }
    Ok(trace)
}

fn stack_probe() -> Result<(), String> {
    use synthen::{stack, vm};
    let trace = probe()?;
    for (label, source) in [
        ("THRU", "audioin a,b; audioout l,r; l=a; r=b;"),
        ("MONO", "audioin a,b; audioout l,r; l=(a+b)*0.5; r=l;"),
        (
            "ECHO",
            "audioin a,b; audioout l,r; float z; l=a+z*0.25; r=b-z*0.25; z=l;",
        ),
    ] {
        let patch = stack::Patch::compile(&[source], 48000)?;
        let mut graph = vm::Graph::default();
        graph.add(source)?;
        let mut reference = graph.compile(48000)?.voice();
        let mut player = patch.voice();
        for (i, &left) in trace.iter().enumerate() {
            let mut input = vm::Frame {
                audio: [left, trace[trace.len() - 1 - i]],
                ..Default::default()
            };
            let expected = reference.process(&mut input).audio;
            if player.process(&mut input) != expected {
                return Err(format!("Stack probe {label} differs at sample {i}"));
            }
        }
        println!(
            "STACK {label}  |  {} bytes  |  depth {}  |  {} slots  |  {} stereo samples match VM",
            patch.bytes().len(),
            patch.stack_depth(),
            patch.slots(),
            trace.len()
        );
    }
    let svf = include_str!("designer/model/svf.dsp");
    let build = || -> Result<vm::Graph, String> {
        let mut graph = vm::Graph::default();
        let filter = graph.add(svf)?;
        let source = graph.add("audioin l,r; out value; value=l;")?;
        graph.connect(source, "value", filter, "signal")?;
        Ok(graph)
    };
    let node = 0;
    let patch = stack::Patch::compile_graph(build()?, 48000)?;
    let mut reference = build()?.compile(48000)?.voice();
    let mut player = patch.voice();
    for (mode, label) in ["LP", "HP", "BP", "NOTCH"].into_iter().enumerate() {
        for (i, &sample) in trace.iter().enumerate() {
            let sweep = i as f32 / trace.len() as f32;
            for (name, value) in [
                ("cutoff", 100. + 12000. * sweep),
                ("q", 0.09375 + 0.5 * sweep),
                ("mode", mode as f32),
            ] {
                player.set_node_input(node, name, value)?;
                reference.set_input(node, name, value)?;
            }
            let mut frame = vm::Frame {
                audio: [sample, 0.],
                ..Default::default()
            };
            reference.process(&mut frame);
            player.process(&mut frame);
            let expected = reference
                .output(node, "value")
                .ok_or("Missing SVF output")?;
            if !expected.is_finite() || player.node_output(node, "value") != Some(expected) {
                return Err(format!("Stack SVF {label} differs at sample {i}"));
            }
        }
    }
    println!(
        "STACK SVF   |  {} bytes  |  depth {}  |  {} slots  |  LP HP BP NOTCH match VM ({} samples)",
        patch.bytes().len(),
        patch.stack_depth(),
        patch.slots(),
        trace.len() * 4
    );
    oscillator_probe()?;
    graph_probe()?;
    instrument_probe()?;
    delay_probe()
}

fn delay_probe() -> Result<(), String> {
    use synthen::{stack, vm};
    let source = "
        audioin a,b; audioout l,r;
        float buf[2400]; int pos;
        l = buf[pos]; r = buf[pos+1];
        for i in 0..2 { buf[pos+i] *= 0.5; }
        buf[pos] += a; buf[pos+1] += b;
        pos += 2;
        if (pos >= 2400) { pos = 0; }
    ";
    let patch = stack::Patch::compile_node(source, 48000)?;
    let mut graph = vm::Graph::default();
    graph.add(source)?;
    let mut reference = graph.compile(48000)?.voice();
    let mut player = patch.voice();
    for i in 0..4800 {
        let mut frame = vm::Frame {
            audio: if i == 0 { [1., -0.5] } else { [0.; 2] },
            ..Default::default()
        };
        let expected = reference.process(&mut frame).audio;
        let echo = match i {
            1200 => [1., -0.5],
            2400 => [0.5, -0.25],
            3600 => [0.25, -0.125],
            _ => [0.; 2],
        };
        if player.process(&mut frame) != expected || expected != echo {
            return Err(format!("Stereo delay mismatch at sample {i}"));
        }
    }
    println!(
        "STACK DELAY  |  {} bytes  |  depth {}  |  {} slots  |  {} array elements  |  4800 stereo samples match VM",
        patch.bytes().len(),
        patch.stack_depth(),
        patch.slots(),
        patch.array_elements()
    );
    Ok(())
}

// SPEC.md §7 – Arrayer och loopar i stackspelaren
#[test]
fn stereo_delay_matches_reference_and_impulse_response() {
    delay_probe().unwrap();
}

fn oscillator_probe() -> Result<(), String> {
    use synthen::{stack, vm};
    let source = include_str!("designer/model/osc.dsp");
    let patch = stack::Patch::compile_node(source, 48000)?;
    let mut graph = vm::Graph::default();
    let node = graph.add(source)?;
    let seed = 0x53594e5448454e;
    let mut reference = graph.compile(48000)?.voice_with_seed(seed);
    let mut player = patch.voice_with_seed(seed);
    const SAMPLES: usize = 4096;
    for i in 0..SAMPLES {
        let step = i / 512;
        let gate = i % 512 < 440;
        let mut frame = vm::Frame {
            note: [46, 58, 65, 70][step % 4],
            gate,
            trigger: matches!(i % 512, 0 | 256 | 440),
            ..Default::default()
        };
        let mut other = frame;
        for (name, value) in [
            ("wave", ((i / 173) % 2) as f32),
            ("ratio", [1., 0.5, 2., 1.5][step % 4] / 16.),
            ("level", 0.5 + 0.5 * (i as f32 / SAMPLES as f32)),
            ("semitones", step as f32 - 4.),
            ("cents", 25. - step as f32 * 8.),
            ("offset", [0., 0.5, 1., 1.][step % 4]),
        ] {
            reference.set_input(node, name, value)?;
            player.set_input(name, value)?;
        }
        reference.process(&mut frame);
        player.process(&mut other);
        let expected = reference
            .output(node, "value")
            .ok_or("Missing OSC output")?;
        if !expected.is_finite() || player.node_output(node, "value") != Some(expected) {
            return Err(format!("Stack OSC differs at sample {i}"));
        }
    }
    println!(
        "STACK OSC   |  {} bytes  |  depth {}  |  {} slots + {} RNG bytes  |  Sine Saw match VM ({SAMPLES} samples)",
        patch.bytes().len(),
        patch.stack_depth(),
        patch.slots(),
        patch.random_streams() * std::mem::size_of::<synthen::random::Random>()
    );
    Ok(())
}

struct FilterGraph {
    model: designer::model::Model,
    output: usize,
    filter: usize,
    osc: usize,
    gains: [usize; 4],
}

fn filter_graph() -> Result<FilterGraph, String> {
    use designer::model::{Model, Unit};
    let mut model = Model {
        project_code: Default::default(),
        nodes: vec![],
        wires: vec![],
    };
    // Insert the sink first to exercise scheduling independently of node IDs.
    let output = model.add(Unit::Output, 650., 100.);
    let filter = model.add(Unit::Filter, 360., 100.);
    let osc = model.add(Unit::Oscillator, 50., 100.);
    let lfo = model.add(Unit::Lfo, 50., 340.);
    // SPEC.md §37.5 – Fabriksnoder, editor och äldre patchar
    let mut gains = [0; 4];
    for (i, (dest, port)) in [(osc, 3), (osc, 7), (filter, 4), (filter, 5)]
        .into_iter()
        .enumerate()
    {
        let gain = model.add(Unit::Code, 360., 340. + i as f32 * 160.);
        model.set_code(
            gain,
            r#"in signal; nparam depth "Depth" [-1,1]; out scaled; scaled=signal*depth;"#,
        )?;
        if !model.connect(lfo, gain, 0) || !model.connect(gain, dest, port) {
            return Err("Missing gain connection".into());
        }
        gains[i] = gain;
    }
    if !model.connect(osc, filter, 0) || !model.connect(filter, output, 0) {
        return Err("Missing factory connection".into());
    }
    Ok(FilterGraph {
        model,
        output,
        filter,
        osc,
        gains,
    })
}

fn graph_probe() -> Result<(), String> {
    use synthen::vm::Frame;
    let FilterGraph {
        mut model,
        output,
        filter,
        osc,
        gains,
    } = filter_graph()?;
    model.nodes[osc].values[6] = 0.75;
    model.nodes[output].values[1] = 0.25;
    let patch = model.build_stack(48000)?;
    let seed = 0x53594e5448454e;
    let mut reference = model.graph()?.compile(48000)?.voice_with_seed(seed);
    for (node, name, value) in model.editable_controls() {
        reference.set_input(node, name, value)?;
    }
    let mut player = patch.voice_with_seed(seed);
    const SAMPLES: usize = 4096;
    let mut peak = 0f32;
    for i in 0..SAMPLES {
        let mut frame = Frame {
            gate: true,
            trigger: i % 512 == 0,
            note: 46 + (i / 512) as u8,
            ..Default::default()
        };
        let mut other = frame;
        for (id, name, value) in [
            (filter, "cutoff", 100. + i as f32 * 3.),
            (gains[2], "depth", 0.5),
            (gains[3], "depth", -0.25),
            (gains[0], "depth", (i as f32 * 0.03).sin() * 0.1),
            (gains[1], "depth", if i < 2048 { 0.5 } else { -0.5 }),
            (filter, "mode", (i / 1024) as f32),
            (osc, "wave", ((i / 256) % 2) as f32),
        ] {
            reference.set_input(id, name, value)?;
            player.set_node_input(id, name, value)?;
        }
        let expected = reference.process(&mut frame).audio;
        let actual = player.process(&mut other);
        if actual != expected || !actual.iter().all(|v| v.is_finite()) {
            return Err(format!("Stack graph differs at sample {i}"));
        }
        peak = peak.max(actual[0].abs());
    }
    if peak == 0. {
        return Err("Silent stack graph".into());
    }
    println!(
        "STACK LFO -> OSC + SVF -> OUT  |  {} bytes  |  depth {}  |  {} slots + {} RNG bytes  |  {SAMPLES} stereo samples match VM",
        patch.bytes().len(),
        patch.stack_depth(),
        patch.slots(),
        patch.random_streams() * std::mem::size_of::<synthen::random::Random>()
    );
    Ok(())
}

// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn fixed_factory_graph_uses_edited_controls_and_live_modulation() {
    let FilterGraph {
        mut model,
        output,
        filter,
        osc,
        gains,
    } = filter_graph().unwrap();
    model.nodes[osc].values[2] = 1.;
    model.nodes[osc].values[4..7].copy_from_slice(&[-12., 13., 0.75]);
    model.nodes[filter].values[1..4].copy_from_slice(&[1731., 0.125, 2.]);
    for (gain, depth) in gains.into_iter().zip([-0.25, 0.125, 0.25, -0.125]) {
        model.nodes[gain].values[1] = depth;
    }
    model.nodes[output].values[1] = 0.375;
    let live = model.build_stack(48000).unwrap();
    let fixed = model.build_fixed_stack(48000).unwrap();
    let mut a = live.voice_with_seed(123);
    let mut b = fixed.voice_with_seed(123);
    let mut audible = false;
    for i in 0..4096 {
        let mut frame = synthen::vm::Frame {
            gate: true,
            trigger: i % 512 == 0,
            note: 49 + (i / 512) as u8,
            ..Default::default()
        };
        let mut other = frame;
        let expected = a.process(&mut frame);
        assert_eq!(b.process(&mut other), expected, "sample {i}");
        audible |= expected[0] != 0.;
    }
    assert!(audible);
    assert!(fixed.slots() < live.slots());
}

// SPEC.md §7 – Grafkopplingar i stackspelaren
#[test]
fn factory_graph_matches_reference() {
    graph_probe().unwrap();
}

fn instrument_probe() -> Result<(), String> {
    use synthen::{cell::Cell, live::Pool};
    const RATE: u32 = 48000;
    let model = designer::model::Model::default();
    let patch = model.build_stack(RATE)?;
    let fixed = model.build_fixed_stack(RATE)?;
    let mut exported = Pool::from_stack(&fixed, 16).ok_or("Invalid fixed pool size")?;
    let mut reference = model.build(RATE)?;
    let mut player = Pool::from_stack(&patch, 16).ok_or("Invalid pool size")?;
    let off = 12000;
    let release = 12000;
    let mut peak = 0f32;
    for i in 0..off + release {
        let event = match i {
            0 => Cell::note(58, 128),
            6000 => Cell::note(65, 96),
            12000 => Some(Cell::OFF),
            _ => None,
        };
        if let Some(cell) = event {
            reference.row(cell);
            player.row(cell);
            exported.row(cell);
        }
        let expected = reference.sample();
        let audio = player.sample();
        if exported.sample() != expected || exported.active() != reference.active() {
            return Err(format!("Fixed instrument differs at sample {i}"));
        }
        if audio != expected
            || player.active() != reference.active()
            || !audio.iter().all(|v| v.is_finite())
        {
            return Err(format!("Stack instrument differs at sample {i}"));
        }
        peak = peak.max(audio[0].abs());
        if (i == 6000 && player.active() != 2) || (player.active() == 0) != (i == off + release - 1)
        {
            return Err(format!("Unexpected voice lifetime at sample {i}"));
        }
    }
    if peak == 0. {
        return Err("Silent stack instrument".into());
    }
    println!(
        "STACK OSC + ADSR -> MUL -> OUT  |  {} bytes  |  depth {}  |  {} slots + {} RNG bytes  |  {} stereo samples and voice counts match VM  |  release {release} samples",
        patch.bytes().len(),
        patch.stack_depth(),
        patch.slots(),
        patch.random_streams() * std::mem::size_of::<synthen::random::Random>(),
        off + release
    );
    println!(
        "FIXED START  |  {} -> {} bytes  |  {} -> {} slots per voice  |  {} -> {} RNG bytes  |  {} stereo samples and voice counts match VM",
        patch.bytes().len(),
        fixed.bytes().len(),
        patch.slots(),
        fixed.slots(),
        patch.random_streams() * std::mem::size_of::<synthen::random::Random>(),
        fixed.random_streams() * std::mem::size_of::<synthen::random::Random>(),
        off + release
    );
    Ok(())
}

// SPEC.md §7 – ADSR och röstlivslängd i stackspelaren
// SPEC.md §7 – Konstantvikning och eliminering av död kod vid export
#[test]
fn start_patch_matches_through_overlapping_releases() {
    instrument_probe().unwrap();
}

fn window_options() -> WindowOptions {
    WindowOptions {
        resize: true,
        scale_mode: ScaleMode::AspectRatioStretch,
        ..WindowOptions::default()
    }
}

// The window loop targets 60 Hz. Carry fractional samples between ticks
// and use fixed-size chunks so a song file never controls a buffer allocation.
#[derive(Default)]
struct SilentClock {
    remainder: u32,
}

impl SilentClock {
    fn render(
        &mut self,
        bus: &Bus,
        pool: &mut synthen::live::Pool,
        transport: &mut preview::Transport,
        rate: u32,
    ) {
        let total = u64::from(self.remainder) + u64::from(rate);
        self.remainder = (total % 60) as u32;
        // Bound catch-up for corrupt or extraordinarily high file rates.
        let mut frames = (total / 60).min(32768) as usize;
        let mut buffer = [0f32; 2048];
        while frames > 0 {
            let count = frames.min(buffer.len() / 2);
            bus.render_with_transport(pool, &mut buffer[..count * 2], 2, transport);
            frames -= count;
        }
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let midi_index = match args.next().as_deref() {
        Some("--devices") => return preview::list_devices(),
        Some("--probe") => return stack_probe(),
        Some(flag @ ("--export-asm" | "--export-demo" | "--export-variants" | "--size-variants" | "--pack-asm" | "--pack-exe")) => {
            return designer::export_cli(flag, args.collect());
        }
        Some("--midi") => args
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or("expected MIDI input number")?,
        None => 0,
        _ => return Err("Usage: synthen [--devices | --probe | --midi INDEX | --export-asm SONG.json song.asm | --export-demo song.asm | --pack-asm SONG.json song.asm | --pack-exe SONG.json song.exe | --size-variants song.asm DIR | --export-variants SONG.json DIR [--outline] [--byte-pool] [--extended] [--opcode-orders]]".into()),
    };
    let trace = probe()?;
    let (width, height) = initial_size();
    let mut window = Window::new(
        "Synthen   /   Tracker + Patch",
        width,
        height,
        window_options(),
    )
    .map_err(|e| e.to_string())?;
    window.set_target_fps(60);
    let mut screen = Screen::new(trace);
    let mut designer = designer::Designer::default();
    let mut keyboard = Keyboard::default();
    keyboard.attach(&mut window);
    let bus = Bus::new();
    designer.follow_output(device::output_rates);
    let mut connected = designer.output_rates().clone();
    let mut song_rate = connected.preferred();
    designer.toggle_tracker(&bus);
    if song_rate == designer.song_rate() {
        designer.refresh_preview_fx(&bus, song_rate)?;
    } else {
        designer.change_sample_rate(song_rate, &bus)?;
    }
    let open_audio = |rate| {
        preview::audio(bus.clone(), rate)
            .map_err(|e| eprintln!("Audio unavailable at {rate} Hz: {e}"))
            .ok()
    };
    let mut audio = open_audio(song_rate);
    let midi = preview::midi(bus.clone(), midi_index)
        .map_err(|e| eprintln!("MIDI: {e}"))
        .ok();
    let midi_name = midi
        .as_ref()
        .map_or("Not connected", |(_, name)| name.as_str());
    let mut silent = preview::instrument(song_rate)?;
    let mut transport = preview::Transport::default();
    let mut clock = SilentClock::default();
    while window.is_open() {
        let node_dialog = designer.node_dialog_open();
        keyboard.editing = designer.editing();
        if !node_dialog
            && !keyboard.editing
            && !designer.tracking()
            && !keyboard.pressed(Key::F2)
            && keyboard.pressed(Key::Escape)
        {
            break;
        }
        let reconnect = bus.playing_row().is_none() && connected != *designer.output_rates();
        if song_rate != designer.song_rate() || reconnect {
            // Disconnect before queuing a fresh instrument and FX. A retiring
            // stream at the same rate could otherwise consume both edits.
            drop(audio.take());
            if song_rate == designer.song_rate() {
                designer.fallback(&bus)?;
            }
            bus.failed.store(false, Relaxed);
            song_rate = designer.song_rate();
            connected = designer.output_rates().clone();
            audio = open_audio(song_rate);
            transport = preview::Transport::default();
            clock = SilentClock::default();
        }
        if bus.failed.swap(false, Relaxed) {
            bus.stop();
            audio = None;
            designer.set_output_rates(device::output_rates());
            designer.fallback(&bus)?;
        }
        let rate = audio.as_ref().map(|(_, rate)| *rate);
        designer.set_output_rate(rate);
        let Some(view) = Viewport::new(window.get_size()) else {
            // A minimized Windows client has no drawable area. Keep pumping
            // focus, release and audio events until the window is restored.
            designer.cancel_drag();
            keyboard.update(&mut window, |event| bus.send(event));
            if audio.is_none() {
                clock.render(&bus, &mut silent, &mut transport, song_rate);
            }
            // minifb requires the same update API for the window's lifetime.
            window
                .update_with_buffer(&screen.pixels, screen.width, screen.height)
                .map_err(|e| e.to_string())?;
            continue;
        };
        designer.viewport(view.width, view.height, view.scale, view.offset);
        designer.update(&mut window, &bus, song_rate, &mut keyboard);
        keyboard.editing |= designer.editing();
        if node_dialog || designer.node_dialog_open() {
            // Keep note preview and panic live, including the frame that dismisses the modal.
            keyboard.node_dialog(window.is_active(), |event| bus.send(event));
        } else if (designer.tracking() && !designer.code_open())
            || (!keyboard.editing
                && (keyboard.pressed(Key::F2)
                    || keyboard.pressed(Key::F4)
                    || keyboard.pressed(Key::F5)))
        {
            designer.tracker_keys(
                &mut keyboard,
                window.is_active(),
                &bus,
                designer.song_rate(),
            );
        } else {
            keyboard.update(&mut window, |event| bus.send(event));
        }
        if audio.is_none() && song_rate == designer.song_rate() {
            clock.render(&bus, &mut silent, &mut transport, song_rate);
        }
        screen.resize(view.width, view.height);
        designer.draw(&mut screen);
        if !designer.code_open() {
            screen.footer(&keyboard, &bus, rate, midi_name);
        }
        window
            .update_with_buffer(&screen.pixels, screen.width, screen.height)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §5 – Fönster och arbetsyta
    #[test]
    #[cfg(windows)]
    #[ignore = "opens a native Windows test window"]
    fn native_window_resizes_maximizes_minimizes_and_restores() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut win = Window::new("Synthen window test", 640, 400, window_options()).unwrap();
        let pixels = vec![screen::BG; screen::W * screen::H];
        win.update_with_buffer(&pixels, screen::W, screen::H)
            .unwrap();

        let handle = win.get_window_handle();
        // SAFETY: this test owns the live window on this thread.
        unsafe {
            let style = GetWindowLongW(handle, GWL_STYLE) as u32;
            let controls = WS_MAXIMIZEBOX | WS_MINIMIZEBOX | WS_THICKFRAME;
            assert_eq!(style & controls, controls);
            assert_ne!(
                SetWindowPos(
                    handle,
                    std::ptr::null_mut(),
                    0,
                    0,
                    760,
                    480,
                    SWP_NOMOVE | SWP_NOZORDER
                ),
                0
            );
            let restored = win.get_size();
            assert_ne!(restored, (640, 400));
            ShowWindow(handle, SW_MAXIMIZE);
            assert_ne!(IsZoomed(handle), 0);
            win.update_with_buffer(&pixels, screen::W, screen::H)
                .unwrap();
            ShowWindow(handle, SW_RESTORE);
            assert_eq!(win.get_size(), restored);
            ShowWindow(handle, SW_MINIMIZE);
            assert_ne!(IsIconic(handle), 0);
            win.update_with_buffer(&pixels, screen::W, screen::H)
                .unwrap();
            ShowWindow(handle, SW_RESTORE);
            assert_eq!(win.get_size(), restored);
        }
    }

    // SPEC.md §5 – Fönster och arbetsyta
    #[test]
    fn larger_windows_use_native_pixels_and_small_windows_fit_proportionally() {
        for size in [START, (1920, 1080), (screen::W, screen::H)] {
            let view = Viewport::new(size).unwrap();
            assert_eq!((view.width, view.height), size);
            assert_eq!(view.scale, [1., 1.]);
            assert_eq!(view.offset, [0., 0.]);
        }
        for (size, offset) in [((560, 445), [0., 50.]), ((660, 345), [50., 0.])] {
            let v = Viewport::new(size).unwrap();
            assert_eq!((v.width, v.height), (screen::W, screen::H));
            assert_eq!(v.offset, offset);
            assert_eq!(v.scale, [2., 2.]);
        }
        assert!(Viewport::new((0, 0)).is_none());
        for size in [(1, 65000), (65000, 1)] {
            let v = Viewport::new(size).unwrap();
            assert!(v.scale.iter().all(|n| n.is_finite() && *n > 0.));
        }
    }
}
