#[cfg(windows)]
#[path = "support/win32.rs"]
mod win32;

#[cfg(windows)]
use std::{path::Path, sync::atomic::AtomicBool};
#[cfg(windows)]
use synthen::packing::Tools;
use synthen::{
    cell::Cell,
    export::{self, Precision},
    project::{MASTER, Project, Track},
    stack::Patch,
    vm::Graph,
};

const RATE: u32 = 48000;

// SPEC.md §35.4 – Livslängd över nodgränser, §35.6 – Kanalhantering och summering
fn build(id: usize, keep: bool) -> Result<Patch, String> {
    let mut g = Graph::default();
    if id == 0 {
        let src = g.add("vin velocity; out level; level=velocity;")?;
        for source in [
            "in x; audioout l,r; l=x*0.25;",
            "in x; audioout l,r; r=0.125+x;",
            "in x; audioout l,r; l=x*0.5; r=l;",
        ] {
            let node = g.add(source)?;
            g.connect(src, "level", node, "x")?;
        }
    } else {
        g.add("audioin a,b; audioout l,r; l=b; r=(a+b)*0.5;")?;
    }
    Patch::compile_song_graph(g, RATE, &[], keep)
}

// SPEC.md §35.8 – Verifiering, §22.1 – Reproducerbar tidmätning och profilering
#[cfg(windows)]
fn timed(asm: &str) -> (f64, Vec<[f32; 2]>) {
    const RUNS: usize = 7;
    // The test host emits a QPC frequency and RUNS + 1 timestamps as u64s
    // after two warmup renders. Decode the header without any FP conversions.
    let mut frames = win32::render(&format!("%define BENCH_RUNS {RUNS}\n{asm}"));
    let counters: Vec<_> = frames
        .drain(..RUNS + 2)
        .map(|[lo, hi]| u64::from(lo.to_bits()) | (u64::from(hi.to_bits()) << 32))
        .collect();
    let mut ticks: Vec<_> = counters[1..].windows(2).map(|p| p[1] - p[0]).collect();
    ticks.sort_unstable();
    assert!(counters[0] > 0 && ticks[0] > 0);
    (1000. * ticks[RUNS / 2] as f64 / counters[0] as f64, frames)
}

fn song() -> Project {
    let mut p = Project::new(RATE, 60, 1, 4).unwrap();
    let patch = p.add_patch("Voice");
    let fx = p.add_patch("Stereo");
    p.add_track(Track {
        label: Default::default(),
        patch,
        destination: MASTER,
    })
    .unwrap();
    p.configure_lane(MASTER, Some(fx), None).unwrap();
    let pattern = p.add_pattern(Default::default());
    *p.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 64).unwrap();
    p.append(pattern).unwrap();
    p
}

// SPEC.md §35.4 – Livslängd över nodgränser, §35.5 – Stackbudget och minne
// SPEC.md §35.7 – Exportlokala opkoder och packning
#[test]
fn three_consumers_share_one_stack_value_without_voice_storage() {
    let orders =
        export::compile_opcode_orders(&song(), build, Precision::Float32, |_| false).unwrap();
    assert_eq!(orders.len(), 3);
    for (variants, _) in &orders {
        for variant in variants {
            // Velocity is the only signal crossing nodes. The first readers
            // use it at depths 0 and 1, the last consumes the original.
            assert!(
                variant
                    .source
                    .lines()
                    .any(|line| line == "%define VOICE_WORDS 0")
            );
        }
    }
    // END occurs twice (voice and FX), each node exactly once.
    assert!(orders[1].0[0].source.contains("%define OP_END 0\n"));
    assert!(orders[2].0[0].source.contains("%define OP_END 5\n"));
}

#[cfg(windows)]
// SPEC.md §35.7 – Exportlokala opkoder och packning, §35.8 – Verifiering
#[test]
#[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries, optional SYNTHEN_TEST_CRINKLER"]
fn fanout_stereo_dispatch_benchmark() {
    let p = song();
    let tools = std::env::var_os("SYNTHEN_TEST_CRINKLER")
        .map(|path| Tools::detect(Some(Path::new(&path))).unwrap());
    let tmp = tempfile::tempdir().unwrap();
    for precision in [Precision::Float32, Precision::Extended] {
        let orders = export::compile_opcode_orders(&p, build, precision, |_| false).unwrap();
        assert_eq!(orders.len(), 3);
        for (i, (variants, _)) in orders.into_iter().enumerate() {
            let asm = &variants[0].source;
            let (ms, frames) = timed(asm);
            assert_eq!(frames.len(), 4 * RATE as usize);
            // Velocity 0.5 gives (0.375,0.875) before swap and downmix.
            for frame in frames {
                assert_eq!(frame.map(f32::to_bits), [0.875f32, 0.625].map(f32::to_bits));
            }
            let bytes = tools.as_ref().map(|t| {
                t.build(tmp.path(), asm, &AtomicBool::new(false))
                    .unwrap()
                    .len()
            });
            eprintln!("{precision:?} order={i} bytes={bytes:?} median={ms:.3} ms");
        }
    }
}

// SPEC.md §35.6 – Kanalhantering och summering, §35.8 – Verifiering
#[cfg(windows)]
#[test]
#[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
fn stereo_average_rounds_the_sum_before_scaling_only_in_float32() {
    // At 2^127 both channels are finite, but adding them overflows f32.
    // Observe the comparison inside the patch, before output saturation.
    let p = song();
    for precision in [Precision::Float32, Precision::Extended] {
        let asm = export::compile_with_precision(
            &p,
            |id, keep| {
                let mut graph = Graph::default();
                graph.add(if id == 0 {
                    "vin v; audioout l,r; l=v*2; r=l;"
                } else {
                    "audioin a,b; audioout l,r; float x; float y;
                x=exp2(a*127); y=exp2(b*127);
                if (x+y)*0.5 > x { l=0.75; } else { l=0.25; } r=l;"
                })?;
                Patch::compile_song_graph(graph, RATE, &[], keep)
            },
            precision,
        )
        .unwrap();
        let frames = win32::render(&asm.source);
        let expected = if precision == Precision::Float32 {
            0.75
        } else {
            0.25
        };
        assert_eq!(frames.len(), 4 * RATE as usize);
        assert!(
            frames.iter().all(|f| *f == [expected; 2]),
            "{precision:?} {:?}",
            frames[0]
        );
    }
}
