mod designer;
mod keyboard;
mod preview;
mod screen;

use keyboard::Keyboard;
use minifb::{Key, Window, WindowOptions};
use preview::Bus;
use screen::Screen;
use std::sync::atomic::Ordering::Relaxed;
use synthen::live::Event;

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

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let midi_index = match args.next().as_deref() {
        Some("--devices") => return preview::list_devices(),
        Some("--probe") => return probe().map(|_| ()),
        Some("--midi") => args
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or("expected MIDI input number")?,
        None => 0,
        _ => return Err("Usage: synthen [--devices | --probe | --midi INDEX]".into()),
    };
    let trace = probe()?;
    let mut window = Window::new(
        "Synthen   /   Patch designer",
        screen::W,
        screen::H,
        WindowOptions::default(),
    )
    .map_err(|e| e.to_string())?;
    window.set_target_fps(60);
    let mut screen = Screen::new(trace);
    let mut designer = designer::Designer::default();
    let mut keyboard = Keyboard::default();
    keyboard.attach(&mut window);
    let bus = Bus::new();
    let mut audio = preview::audio(bus.clone())
        .map_err(|e| eprintln!("Audio unavailable: {e}"))
        .ok();
    let midi = preview::midi(bus.clone(), midi_index)
        .map_err(|e| eprintln!("MIDI: {e}"))
        .ok();
    let midi_name = midi
        .as_ref()
        .map_or("Not connected", |(_, name)| name.as_str());
    let mut silent = preview::instrument(48000)?;
    let mut buffer = [0f32; 1600];
    while window.is_open() {
        keyboard.editing = designer.editing();
        if !keyboard.editing
            && !designer.picking()
            && !designer.inside_group()
            && keyboard.pressed(Key::Escape)
        {
            break;
        }
        if bus.failed.swap(false, Relaxed) {
            audio = None;
            designer.fallback(&bus)?;
        }
        let rate = audio.as_ref().map(|(_, rate)| *rate);
        designer.update(&mut window, &bus, rate.unwrap_or(48000), &mut keyboard);
        keyboard.editing |= designer.editing();
        keyboard.update(&mut window, |event| bus.send(event));
        if audio.is_none() {
            bus.render(&mut silent, &mut buffer, 2);
        }
        designer.draw(&mut screen);
        screen.footer(&keyboard, &bus, rate, midi_name);
        window
            .update_with_buffer(&screen.pixels, screen::W, screen::H)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
