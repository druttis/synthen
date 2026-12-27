use super::{Bus, Designer, Tracker};
use crate::preview::Transport;
use std::{path::Path, time::Instant};

// SPEC.md §18.1 – Referensmätning, §18.8 – Belastningsprov
// Run alone in a fresh process for each backend. Player construction then
// starts at the same seed. No sound device or GUI thread participates.
#[test]
#[ignore = "offline editor benchmark, run separately with --release --ignored --nocapture"]
fn editor_buffer_deadlines() -> Result<(), String> {
    let Some(path) = std::env::var_os("SYNTHEN_BENCH_SONG") else {
        return Ok(());
    };
    const FRAMES: usize = 256;
    let path = Path::new(&path);
    let (project, models) = Tracker::load(path)?;
    let rate = project.sample_rate();
    let rows = project.sequence().len() * project.rows();
    let frames = project.sample_at_row(rows as u64).ok_or("song too long")?;
    // Finish the final callback at the same size, crossing the loop boundary.
    let blocks = usize::try_from(frames.div_ceil(FRAMES as u64)).map_err(|_| "too many blocks")?;
    let bus = Bus::new();
    let mut transport = Transport::default();
    let mut editor = Designer::default();
    let mut live = editor.model.build(rate)?;
    editor.install_song(project, models, &bus, rate)?;
    editor.tracker.play(&editor.model, &bus, rate)?;
    let programs = synthen::vm::native_ready()?;
    let expect_jit = cfg!(all(windows, target_arch = "x86_64"))
        && std::env::var_os("SYNTHEN_VM").as_deref() != Some(std::ffi::OsStr::new("1"));
    assert_eq!(programs > 0, expect_jit, "unexpected benchmark backend");
    let backend = if programs > 0 { "JIT" } else { "VM" };
    let mut pcm = [0f32; FRAMES * 2];
    let mut timings = Vec::with_capacity(blocks);
    let mut hash = 0xcbf29ce484222325u64;
    for _ in 0..blocks {
        let start = Instant::now();
        bus.render_with_transport(&mut live, &mut pcm, 2, &mut transport);
        timings.push(start.elapsed().as_secs_f64());
        for sample in pcm {
            hash = (hash ^ u64::from(sample.to_bits())).wrapping_mul(0x100000001b3);
        }
        while bus.scope.pop().is_some() {}
        bus.collect();
    }
    let budget = FRAMES as f64 / f64::from(rate);
    timings.sort_unstable_by(f64::total_cmp);
    let late = timings.iter().filter(|&&t| t > budget).count();
    let total = timings.iter().sum::<f64>();
    let p99 = timings[(blocks * 99).div_ceil(100) - 1];
    println!(
        "{backend} ({programs} native programs) {} {rate} Hz, {FRAMES} frames, {blocks} buffers, {total:.3} s render, mean {:.4} ms, p99 {:.4} ms, max {:.4} ms, {late} over {:.4} ms (offline), PCM {hash:016x}",
        path.display(),
        total * 1000.0 / blocks as f64,
        p99 * 1000.0,
        timings[blocks - 1] * 1000.0,
        budget * 1000.0,
    );
    Ok(())
}

// SPEC.md §18.9 – Subnormala tal i editorn
#[test]
#[ignore = "offline FX impulse measurement, set SYNTHEN_BENCH_FX"]
fn effect_tail() -> Result<(), String> {
    let Some(path) = std::env::var_os("SYNTHEN_BENCH_FX") else {
        return Ok(());
    };
    let model = crate::designer::model::Model::load(Path::new(&path))?;
    let mut fx = model.build_lanes(48000, 1)?.pop().unwrap();
    let programs = synthen::vm::native_ready()?;
    println!("{programs} native programs");
    let mut frame = synthen::vm::Frame {
        gate: true,
        audio: [0.5; 2],
        ..Default::default()
    };
    let mut pcm = [[0.0f32; 2]; 256];
    let mut hash = 0xcbf29ce484222325u64;
    for window in 0..15 {
        let mut elapsed = 0.0;
        let mut peak = 0.0f32;
        let mut tiny = 0;
        let mut worst = 0.0f64;
        for _ in 0..1125 {
            let start = Instant::now();
            synthen::vm::with_native_buffer(|| {
                for pair in &mut pcm {
                    *pair = fx.process(&mut frame).audio;
                    frame.audio = [0.0; 2];
                }
            });
            let duration = start.elapsed().as_secs_f64();
            elapsed += duration;
            worst = worst.max(duration);
            for &x in pcm.as_flattened() {
                assert!(x.is_finite());
                peak = peak.max(x.abs());
                tiny += usize::from(x.is_subnormal());
                hash = (hash ^ u64::from(x.to_bits())).wrapping_mul(0x100000001b3);
            }
        }
        assert_eq!(tiny, 0, "subnormal FX output");
        println!(
            "{}s mean {:.2} us max {:.2} us peak {peak:e} subnormal {tiny} PCM {hash:016x}",
            6 * (window + 1),
            elapsed * 1e6 / 1125.0,
            worst * 1e6
        );
    }
    Ok(())
}
