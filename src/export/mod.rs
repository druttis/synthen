//! Song data for a 32-bit NASM player. All addresses are section-relative.
//!
//! All compilation callbacks return already compiled patches. Pass
//! `graph.with_bpm(project.bpm())` and `project.sample_rate()` to
//! [`Patch::compile_song_graph`] inside the callback. Otherwise a standalone
//! graph will bake in the default tempo of 125 BPM before export.
//!
//! The original entry points skip tracks without notes before calling the
//! builder. For graphs with Global nodes, use [`compile_scoped`],
//! [`compile_scoped_with_reference`] or [`compile_variants_scoped`] so
//! even silent tracks can advance shared random state.
#[cfg(all(test, windows))]
#[path = "../../tests/support/win32.rs"]
pub(crate) mod win32;

pub(crate) mod activity;
pub(crate) mod arithmetic;
pub use arithmetic::{precision_trials, render_precision};
pub mod asm;
mod byte_pool;
mod capacity;
mod codecs;
mod compact_active;
mod compact_stack;
mod countdown;
pub use countdown::{
    measure_array_layouts, measure_branch_comparisons, measure_loop_temporaries,
    measure_patch_layouts, measure_render_layouts, measure_startup_layouts,
};
mod direct;
mod dispatch;
mod dsp;
mod history;
mod implicit;
mod layout;
mod mono;
mod outline;
mod patterns;
mod relative_state;
mod size;
mod specialize;
mod split_streams;
mod startup;
pub(crate) mod templates;
mod transport;
use crate::{project::Project, routing::lane_order, stack::Patch};
pub use size::size_variants;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

fn width(max: usize) -> usize {
    if max <= 255 {
        1
    } else if max <= 65535 {
        2
    } else {
        4
    }
}
fn directive(bytes: usize) -> &'static str {
    match bytes {
        1 => "db",
        2 => "dw",
        4 => "dd",
        _ => unreachable!(),
    }
}
fn emit<T: std::fmt::Display>(out: &mut impl templates::Sink, size: usize, data: &[T]) {
    for line in data.chunks(16) {
        write!(out, "    {} ", directive(size)).unwrap();
        for (i, x) in line.iter().enumerate() {
            if i != 0 {
                out.push_str(", ");
            }
            write!(out, "{x}").unwrap();
        }
        out.push_str("\n");
    }
}

pub struct SongAsm {
    pub source: String,
    pub voices: usize,
    pub stolen: bool,
    // Only the routines emitted by the node planner may be outlined.
    dsp: std::ops::Range<usize>,
    facts: crate::stack::nodes::SlotFacts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineMode {
    Exact,
    Parameterized,
    /// Share a sequence with multiple variable operands per invocation.
    Stream,
}

impl SongAsm {
    /// Build a separate packing candidate without changing the reference.
    /// No candidate is returned for an empty match or an already outlined song.
    pub fn outlined(&self, mode: OutlineMode) -> Option<Self> {
        let body = self.source.get(self.dsp.clone())?;
        if body.is_empty() {
            return None;
        }
        let replacement = if mode == OutlineMode::Stream {
            // nodes.rs inserts at most four temporary/RNG words after
            // min(count/2, 32) literals. All displacements then fit in
            // a biased byte for pools of at most 252 words.
            let indexed = !self.source.contains("\nliteral_252:");
            outline::stream::transform(body, indexed)?
        } else {
            outline::transform(body, mode)?
        };
        if replacement == body {
            return None;
        }
        let mut source = self.source.clone();
        source.replace_range(self.dsp.clone(), &replacement);
        Some(Self {
            source,
            voices: self.voices,
            stolen: self.stolen,
            dsp: 0..0,
            facts: Default::default(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    Specialized,
    Shared,
    Hybrid,
    /// Packed trial with additional right-hand x87 signal links.
    StackSwap,
    /// Float32 candidate with caller-side routing of ordered signal inputs.
    StackIr,
    /// Explicit Float32 VM instructions alongside dynamic DSP calls.
    Vm,
    /// Pin END and sort before emitting variable-width instructions.
    Countdown,
}

/// Extended retains x87 temporaries until a real store. This can change the audio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Precision {
    Float32,
    #[default]
    Extended,
}

// None is the FX pass-through. A real patch index is always below the
// length of the patch pool, so reserve the unreachable final key for DSP.
const PRE_SAMPLE: Option<usize> = Some(usize::MAX);

struct Analysis {
    rows: usize,
    samples: u64,
    order: Vec<usize>,
    delayed: Vec<bool>,
    track_ids: Vec<usize>,
    pool: BTreeMap<Option<usize>, Patch>,
    blocks: patterns::Patterns,
    voices: usize,
    stolen: bool,
}

/// Specialized, shared and hybrid sources from the same frozen patches,
/// pattern pools and voice allocation.
pub fn compile_variants(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
) -> Result<[SongAsm; 3], String> {
    compile_variants_with_precision(p, build, Precision::Extended)
}

pub fn compile_variants_with_precision(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
) -> Result<[SongAsm; 3], String> {
    compile_variants_scoped(p, build, precision, |_| false)
}

/// Include autonomous patches even on tracks that never receive a note.
pub fn compile_variants_scoped(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
) -> Result<[SongAsm; 3], String> {
    let analysis = analyze(p, build, None, has_globals, None)?;
    Ok([
        generate(p, &analysis, Strategy::Specialized, precision)?,
        generate(p, &analysis, Strategy::Shared, precision)?,
        generate(p, &analysis, Strategy::Hybrid, precision)?,
    ])
}

/// The legacy three strategies followed by a compact specialized candidate.
pub fn compile_candidates_with_precision(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
) -> Result<[SongAsm; 4], String> {
    compile_candidates_scoped(p, build, precision, |_| false)
}

pub fn compile_candidates_scoped(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
) -> Result<[SongAsm; 4], String> {
    let analysis = analyze(p, build, None, has_globals, None)?;
    candidates(p, &analysis, precision, OpcodeOrder::Original)
}

/// Keep the optional extra layout slot for callers comparing older exports.
pub fn compile_packing_candidates(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
) -> Result<([SongAsm; 4], Option<SongAsm>), String> {
    let analysis = analyze(p, build, None, has_globals, None)?;
    Ok((
        candidates(p, &analysis, precision, OpcodeOrder::Original)?,
        None,
    ))
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum OpcodeOrder {
    #[default]
    Original,
    Descending,
    Ascending,
}

impl OpcodeOrder {
    pub const ALL: [Self; 3] = [Self::Original, Self::Descending, Self::Ascending];
}

/// Candidates in original, descending and ascending opcode order, respectively.
/// Capacity, pattern selection and project specialization are computed only once.
pub fn compile_opcode_orders(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
) -> Result<Vec<PackingCandidates>, String> {
    compile_opcode_orders_cancellable(p, build, precision, has_globals, None)
}

pub fn compile_opcode_orders_cancellable(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<PackingCandidates>, String> {
    let analysis = analyze(p, build, None, has_globals, cancel)?;
    OpcodeOrder::ALL
        .into_iter()
        .map(|order| {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err("Avbruten".into());
            }
            let regular = candidates(p, &analysis, precision, order)?;
            let trial = (precision == Precision::Float32)
                .then(|| {
                    generate_inner(
                        p,
                        &analysis,
                        Strategy::Specialized,
                        precision,
                        true,
                        order,
                        true,
                    )
                    .ok()
                })
                .flatten();
            Ok((regular, trial))
        })
        .collect()
}

pub type PackingCandidates = ([SongAsm; 4], Option<SongAsm>);

fn candidates(
    p: &Project,
    analysis: &Analysis,
    precision: Precision,
    order: OpcodeOrder,
) -> Result<[SongAsm; 4], String> {
    let emit =
        |strategy, compact| generate_inner(p, analysis, strategy, precision, compact, order, false);
    Ok([
        emit(Strategy::Specialized, false)?,
        emit(Strategy::Shared, false)?,
        emit(Strategy::Hybrid, false)?,
        emit(Strategy::Specialized, true)?,
    ])
}

fn through(rate: u32) -> Result<Patch, String> {
    Patch::compile(&["audioin a,b; audioout l,r; l=a; r=b;"], rate)
}

/// Build a specialized song using a patch callback. For DSP that reads
/// `BPM`, set [`crate::vm::Graph::with_bpm`] inside the callback before
/// compiling either instruments or effects.
pub fn compile(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
) -> Result<SongAsm, String> {
    compile_with_precision(p, build, Precision::Extended)
}

/// Optionally render the exact chosen layout in Rust for comparison with
/// the generated native player. Normal export never buffers a stereo song.
pub fn compile_with_reference(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    reference: Option<&mut dyn FnMut([f32; 2])>,
) -> Result<SongAsm, String> {
    compile_scoped_with_reference(p, build, |_| false, reference)
}

/// Render and export the same scoped arrangement, including silent clocks.
pub fn compile_scoped_with_reference(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    reference: Option<&mut dyn FnMut([f32; 2])>,
) -> Result<SongAsm, String> {
    generate(
        p,
        &analyze(p, build, reference, has_globals, None)?,
        Strategy::Specialized,
        Precision::Float32,
    )
}

pub fn compile_with_precision(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
) -> Result<SongAsm, String> {
    compile_scoped(p, build, precision, |_| false)
}

/// Report global patches by patch index before unused instruments are
/// removed. A global random draw can affect the song even on a silent track.
pub fn compile_scoped(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
) -> Result<SongAsm, String> {
    compile_scoped_cancellable(p, build, precision, has_globals, None)
}

pub fn compile_scoped_cancellable(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<SongAsm, String> {
    generate(
        p,
        &analyze(p, build, None, has_globals, cancel)?,
        Strategy::Specialized,
        precision,
    )
}

/// Generate the mixed VM with the same voice allocation for each opcode order.
pub fn compile_vm(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    orders: bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<SongAsm>, String> {
    let analysis = analyze(p, build, None, has_globals, cancel)?;
    vm_orders(p, &analysis, orders, cancel)
}

pub type CountdownVariants = Vec<(&'static str, SongAsm)>;

/// Preserve the original VM for size comparison even when an instruction
/// moves across the wide-ID boundary during countdown ordering.
pub fn compile_vm_with_countdown(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    orders: bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(Vec<SongAsm>, CountdownVariants), String> {
    let analysis = analyze(p, build, None, has_globals, cancel)?;
    let players = vm_orders(p, &analysis, orders, cancel)?;
    let variants = countdown::build(p, &analysis, Precision::Float32, None, cancel)?
        .into_iter()
        .map(|(name, program)| {
            (
                name,
                SongAsm {
                    source: program.render(),
                    voices: analysis.voices,
                    stolen: analysis.stolen,
                    dsp: 0..0,
                    facts: Default::default(),
                },
            )
        })
        .collect();
    Ok((players, variants))
}

/// Compile production candidates directly from the logical instruction streams.
/// The caller selects a layout and runs structural passes before NASM emission.
pub type CountdownPrograms = Vec<(&'static str, asm::AsmProgram)>;

pub fn compile_countdown(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    precision: Precision,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(usize, bool, CountdownPrograms), String> {
    compile_countdown_candidates(p, build, has_globals, precision, None, cancel)
}

/// Optionally collect the unfused CALL/RET alternatives from the same analysis.
pub fn compile_countdown_candidates(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    precision: Precision,
    separate_loads: Option<&mut CountdownPrograms>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(usize, bool, CountdownPrograms), String> {
    let mut extra = CountdownAlternatives::default();
    let result = compile_countdown_layouts(
        p,
        build,
        has_globals,
        precision,
        separate_loads.as_ref().map(|_| &mut extra),
        cancel,
    )?;
    if let Some(loads) = separate_loads {
        loads.extend(extra.loads);
    }
    Ok(result)
}

#[derive(Default)]
pub struct CountdownAlternatives {
    pub compare_bases: bool,
    pub absolute: Vec<(String, asm::AsmProgram)>,
    pub prolog: CountdownPrograms,
    pub math: Vec<(String, asm::AsmProgram)>,
    pub loads: CountdownPrograms,
    pub plain: CountdownPrograms,
    pub plain_loads: CountdownPrograms,
}

/// Compare operand layouts without specializing the project again.
pub fn compile_countdown_layouts(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    precision: Precision,
    alternatives: Option<&mut CountdownAlternatives>,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<(usize, bool, CountdownPrograms), String> {
    let analysis = analyze(p, build, None, has_globals, cancel)?;
    let variants = countdown::build(p, &analysis, precision, alternatives, cancel)?;
    Ok((analysis.voices, analysis.stolen, variants))
}

fn vm_orders(
    p: &Project,
    analysis: &Analysis,
    orders: bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<SongAsm>, String> {
    OpcodeOrder::ALL
        .into_iter()
        .take(if orders { 3 } else { 1 })
        .map(|order| {
            if cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed)) {
                return Err("Avbruten".into());
            }
            generate_inner(
                p,
                analysis,
                Strategy::Vm,
                Precision::Float32,
                true,
                order,
                true,
            )
        })
        .collect()
}

/// Compile the Float32 signal-stack candidate in original opcode order, or
/// in all three orders if requested. This is separate from the packing search.
pub fn compile_stack_ir(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    has_globals: impl Fn(usize) -> bool,
    orders: bool,
) -> Result<Vec<SongAsm>, String> {
    let analysis = analyze(p, build, None, has_globals, None)?;
    let orders = if orders {
        &OpcodeOrder::ALL[..]
    } else {
        &[OpcodeOrder::Original]
    };
    orders
        .iter()
        .map(|&order| {
            generate_inner(
                p,
                &analysis,
                Strategy::StackIr,
                Precision::Float32,
                true,
                order,
                true,
            )
        })
        .collect()
}

/// Optional packing candidate. Keep the ordinary specialized player as reference.
pub fn compile_stack_trials(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    precision: Precision,
    has_globals: impl Fn(usize) -> bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Vec<SongAsm>, String> {
    let analysis = analyze(p, build, None, has_globals, cancel)?;
    OpcodeOrder::ALL
        .into_iter()
        .map(|order| {
            generate_inner(
                p,
                &analysis,
                Strategy::StackSwap,
                precision,
                false,
                order,
                false,
            )
        })
        .collect()
}

fn analyze(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    reference: Option<&mut dyn FnMut([f32; 2])>,
    has_globals: impl Fn(usize) -> bool,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Analysis, String> {
    if p.tracks().is_empty() || p.sequence().is_empty() {
        return Err("Empty song".into());
    }
    let rows = p
        .rows()
        .checked_mul(p.sequence().len())
        .ok_or("Too many rows")?;
    let samples = p.sample_at_row(rows as u64).ok_or("Too many samples")?;
    if samples > u32::MAX as u64 / 8 || rows as u64 > samples || p.sample_at_row(1) == Some(0) {
        return Err("Song timing exceeds Win32 limits".into());
    }
    if !p.fx_inputs().is_empty() && p.lanes().len() != 1 {
        return Err("Shared FX inputs require a single Master".into());
    }
    let (order, delayed) = lane_order(p);
    // Keep global clocks and FX even with no instrument notes at all.
    let mut track_ids: Vec<_> = (0..p.tracks().len())
        .filter(|&track| {
            p.is_value(track)
                || has_globals(p.tracks()[track].patch.index())
                || p.sequence().iter().any(|&id| {
                    p.pattern(id)
                        .unwrap()
                        .column(track)
                        .unwrap()
                        .iter()
                        .any(|c| matches!(c.code(), 1..=120))
                })
        })
        .collect();
    let used: BTreeSet<_> = track_ids
        .iter()
        .map(|&i| Some(p.tracks()[i].patch.index()))
        .chain(p.lanes().iter().map(|l| l.patch.map(|x| x.index())))
        .collect();
    let pre = crate::dsp::compile_pre_sample(p.project_code()).map_err(|e| e.to_string())?;
    let compile_all = |preserve| {
        let mut pool = used
            .iter()
            .map(|&id| {
                let patch = match id {
                    Some(i) => build(i, preserve).map_err(|e| format!("Patch {}: {e}", i + 1))?,
                    None => through(p.sample_rate())?,
                };
                Ok((id, patch))
            })
            .collect::<Result<BTreeMap<_, _>, String>>()?;
        if let Some(program) = &pre {
            let mut graph = crate::vm::Graph::default().with_bpm(p.bpm());
            graph.add_program(program.clone())?;
            let patch = Patch::compile_song_graph(graph, p.sample_rate(), &[], preserve)?;
            pool.insert(PRE_SAMPLE, patch);
        }
        Ok::<_, String>(pool)
    };
    let mut pool = compile_all(false)?;
    if pool.values().any(|patch| patch.random_streams() != 0) {
        pool = compile_all(true)?;
    }
    let has_values = track_ids.iter().any(|&i| p.is_value(i));
    if has_values {
        let ports = p
            .tracks()
            .iter()
            .map(|track| {
                pool.get(&Some(track.patch.index()))
                    .map(Patch::signal_ports)
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        let mut ordered = crate::live::value_order(p, &ports)?;
        ordered.extend(track_ids.iter().copied().filter(|&i| !p.is_value(i)));
        track_ids = ordered;
    }
    let constants = [
        p.rows_per_beat() as i32,
        p.sequence().len() as i32,
        p.rows() as i32,
        rows as i32,
        samples as i32,
    ];
    for patch in pool.values_mut() {
        patch.bind_song_constants(constants)?;
    }
    // A patch shared with an instrument or FX must keep its audio roots.
    let mut value_only = BTreeSet::new();
    if has_values {
        for &i in &track_ids {
            let id = Some(p.tracks()[i].patch.index());
            if p.is_value(i) {
                value_only.insert(id);
            } else {
                value_only.remove(&id);
            }
        }
        for lane in p.routing_patches().flatten() {
            value_only.remove(&Some(lane.index()));
        }
    }
    Patch::unify_song_definitions(&mut pool, &value_only)?;
    Patch::specialize_project(&mut pool)?;
    if has_values {
        track_ids.retain(|&i| {
            !p.is_value(i) || pool[&Some(p.tracks()[i].patch.index())].needs_value_track()
        });
        let live = track_ids
            .iter()
            .map(|&i| Some(p.tracks()[i].patch.index()))
            .chain(p.lanes().iter().map(|l| l.patch.map(|x| x.index())))
            .chain([PRE_SAMPLE])
            .collect::<BTreeSet<_>>();
        pool.retain(|id, _| live.contains(id));
    }
    // Only the END byte remains when pruning removed all side effects.
    if pool
        .get(&PRE_SAMPLE)
        .is_some_and(|patch| patch.bytes().len() == 1)
    {
        pool.remove(&PRE_SAMPLE);
    }
    let tracks: Vec<_> = track_ids
        .iter()
        .map(|&i| (i, &pool[&Some(p.tracks()[i].patch.index())]))
        .collect();
    let lanes: Vec<_> = p
        .lanes()
        .iter()
        .map(|l| &pool[&l.patch.map(|x| x.index())])
        .chain(pool.get(&PRE_SAMPLE))
        .collect();
    for (_, patch) in &tracks {
        patch.check_fx_inputs(0)?;
    }
    for patch in &lanes {
        patch.check_fx_inputs(p.fx_words())?;
    }
    let velocity = tracks.iter().any(|(i, patch)| {
        !p.is_value(*i) && patch.opcodes().iter().any(|&(_, name)| name == "VELOCITY")
    });
    let blocks = patterns::pack(p, velocity, &track_ids)?;
    let (voices, stolen) = capacity::analyze(p, &tracks, &lanes, &order, &delayed, cancel)?;
    if let Some(output) = reference {
        capacity::simulate(
            p,
            &tracks,
            &lanes,
            &order,
            &delayed,
            voices,
            capacity::Pass::Reference(output),
        )?;
    }
    Ok(Analysis {
        rows,
        samples,
        order,
        delayed,
        track_ids,
        pool,
        blocks,
        voices,
        stolen,
    })
}

fn generate(
    p: &Project,
    analysis: &Analysis,
    strategy: Strategy,
    precision: Precision,
) -> Result<SongAsm, String> {
    generate_inner(
        p,
        analysis,
        strategy,
        precision,
        false,
        OpcodeOrder::Original,
        false,
    )
}

fn generate_inner(
    p: &Project,
    analysis: &Analysis,
    strategy: Strategy,
    precision: Precision,
    compact: bool,
    opcode_order: OpcodeOrder,
    operands: bool,
) -> Result<SongAsm, String> {
    let patches = analysis.pool.values().collect::<Vec<_>>();
    let streams = if operands {
        crate::stack::nodes::build_with_operands(
            &patches,
            strategy,
            precision,
            compact,
            opcode_order,
            true,
        )
    } else {
        crate::stack::nodes::build(&patches, strategy, precision, compact, opcode_order)
    }?;
    let (header, tail) = player(p, analysis, &streams, compact, None, precision, None)?;
    let mut out = header.render();
    let start = out.len() + streams.dsp_start;
    out.push_str(&streams.asm);
    let dsp = start..out.len();
    let mut trailer = asm::AsmProgram::default();
    trailer.push(tail);
    out.push_str(&trailer.render());
    Ok(SongAsm {
        source: out,
        dsp,
        facts: streams.facts,
        voices: analysis.voices,
        stolen: analysis.stolen,
    })
}

fn player(
    p: &Project,
    analysis: &Analysis,
    streams: &crate::stack::nodes::Program,
    compact: bool,
    wire: Option<&countdown::Wire>,
    precision: Precision,
    mono: Option<mono::Plan>,
) -> Result<(asm::AsmProgram, asm::AsmBlock), String> {
    use asm::{AsmBlock, AsmNode, AsmProgram, Policy};
    use templates::{Builder, Sink};
    let Analysis {
        rows,
        samples,
        ref order,
        ref delayed,
        track_ids: ref tracks,
        ref pool,
        ref blocks,
        voices,
        stolen,
    } = *analysis;
    let lanes = p.lanes();
    // Code and initial state have independent section references.
    let patches = pool.values().collect::<Vec<_>>();
    let stepped = streams.array_starts.is_some();
    let layouts = &streams.layouts;
    let mut ids = BTreeMap::new();
    let mut ops = BTreeMap::new();
    for ((&id, patch), &code) in pool.iter().zip(&streams.ids) {
        ops.extend(patch.opcodes());
        ids.insert(id, (code, ids.len()));
    }
    let mut max_code = 0;
    let mut code_len = 0usize;
    let mut prefix = vec![0; streams.patches.len()];
    for (&code, &(len, _)) in streams.ids.iter().zip(&streams.globals) {
        prefix[code] = len;
    }
    for (i, body) in streams.patches.iter().enumerate() {
        let (size, len) = wire.map_or((body.len(), prefix[i]), |w| w.sizes[i]);
        prefix[i] = len;
        max_code = code_len + len;
        code_len = code_len.checked_add(size).ok_or("Code too large")?;
    }

    let mut lane_id = vec![0; lanes.len()];
    for (i, &lane) in order.iter().enumerate() {
        lane_id[lane] = i;
    }
    let sections: Vec<_> = tracks
        .iter()
        .map(|&i| {
            let t = &p.tracks()[i];
            let destination = if p.fx_inputs().is_empty() {
                lane_id[t.destination.index()]
            } else {
                // In the one-graph player the destination encodes a word
                // offset and a low bit that selects stereo-to-mono conversion.
                let (offset, mono) = p.fx_route(i);
                (offset << 1) | usize::from(mono)
            };
            (ids[&Some(t.patch.index())], destination)
        })
        .chain(order.iter().map(|&i| {
            let lane = &p.lanes()[i];
            (
                ids[&lane.patch.map(|x| x.index())],
                lane.destination.map_or(0, |d| lane_id[d.index()]),
            )
        }))
        .chain(ids.get(&PRE_SAMPLE).map(|&id| (id, 0)))
        .collect();
    let feedback: Vec<_> = order
        .iter()
        .enumerate()
        .filter_map(|(i, &lane)| delayed[lane].then_some(i))
        .collect();

    let cw = width(max_code);
    let max_destination = sections.iter().map(|&(_, dest)| dest).max().unwrap_or(0);
    let lw = width((lanes.len() - 1).max(max_destination));
    let input_words = (lanes.len() * 2).max(p.fx_words());
    let sw = width((blocks.notes.len() + blocks.full.len()).saturating_sub(1));
    let mut words = 0usize;
    let mut bases = Vec::new();
    let mut largest = (0, 0);
    let polyphonic = |section: usize| section < tracks.len() && !p.is_value(tracks[section]);
    let mut strides = Vec::new();
    let mut array_bases = Vec::new();
    let mut descriptors = Vec::new();
    let mut array_offsets = BTreeMap::new();
    for (i, &((_, id), _)) in sections.iter().enumerate() {
        let layout = &layouts[id];
        bases.push(words);
        strides.push(if polyphonic(i) { layout.stride } else { 0 });
        array_bases.push(if let Some(starts) = &streams.array_starts {
            starts[id]
        } else if layout.arrays.is_empty() {
            0
        } else {
            *array_offsets.entry(&layout.arrays).or_insert_with(|| {
                let offset = descriptors.len() * 9;
                descriptors.extend_from_slice(&layout.arrays);
                offset
            })
        });
        let count = if polyphonic(i) { voices } else { 1 };
        let size = layout
            .words
            .saturating_add(layout.stride.saturating_mul(count - 1));
        if size > largest.1 {
            largest = (i, size);
        }
        words = words.saturating_add(size);
    }
    // A long delay can force every base to 32 bits. Put its storage last
    // when that narrows the table, preserving execution and routing order.
    let (index, size) = largest;
    if let Some(plan) = mono {
        let total = bases
            .len()
            .checked_mul(plan.stride)
            .ok_or("Section size overflow")?;
        let padding = total.checked_sub(words).ok_or("Invalid section stride")?;
        if size != plan.stride || !plan.loops.accepts(tracks.len(), &blocks.notes, padding) {
            return Err("Unsupported compact render layout".into());
        }
        for (i, base) in bases.iter_mut().enumerate() {
            *base = i * plan.stride;
        }
        words = total;
    } else if width(words - size) < width(*bases.last().unwrap()) {
        for base in &mut bases[index + 1..] {
            *base -= size;
        }
        bases[index] = words - size;
    }
    let bw = width(*bases.iter().max().unwrap());
    let stride_width = width(*strides.iter().max().unwrap());
    let aw = width(*array_bases.iter().max().unwrap());
    // Upper bound in dwords, including player, VM and sequencer scratch space.
    let slot_words = if blocks.full.is_empty() && !tracks.iter().any(|&i| p.is_value(i)) {
        1
    } else {
        2
    };
    let history = history::History::new(p, analysis);
    let mirror = streams.countdown.as_ref().and_then(|vm| vm.mirror);
    let decoder = wire.and_then(|w| w.decoder.as_ref());
    let loops = mono.map(|p| p.loops).unwrap_or_default();
    let init = wire.map(|w| w.startup).unwrap_or_default();
    let bss = words
        .saturating_add(mirror.unwrap_or(0))
        .saturating_add(history.words())
        // Frame, scratch, spills, sequencer and up to ten clock words.
        .saturating_add(11 + 5 + 6 + 10 + usize::from(loops.sample))
        .saturating_add(tracks.len().saturating_mul(2 + voices * slot_words))
        .saturating_add(code_len)
        .saturating_add(if decoder.is_some() {
            code_len.div_ceil(4)
        } else {
            0
        })
        .saturating_add(input_words)
        .saturating_add(2 * feedback.len());
    if bss > u32::MAX as usize / 4 || descriptors.len() > u32::MAX as usize / 9 {
        return Err("Song exceeds Win32 limits".into());
    }
    let mut header = AsmProgram::default();
    let mut front = AsmBlock::new(Policy::Frozen);
    let mut out = Builder::new(&mut front);
    out.push_str(
        "; Synthen / Win32 song data. Assemble with nasm -f win32 song.asm\n; cdecl void synthen_render(float *stereo) - 2 * SONG_SAMPLES floats. Master last.\n",
    );
    for (name, n) in [
        ("SAMPLE_RATE", p.sample_rate() as usize),
        ("BEATS_PER_MINUTE", p.bpm() as usize),
        ("ROWS_PER_BEAT", p.rows_per_beat() as usize),
        ("SONG_ROWS", rows),
        ("SONG_SAMPLES", samples as usize),
        ("NUM_TRACKS", tracks.len()),
        ("MAX_VOICES", voices),
        ("VOICE_WORDS", words),
        ("BASE_BYTES", bw),
        ("STRIDE_BYTES", stride_width),
        (
            "ARRAY_BYTES",
            if stepped || array_offsets.len() > 1 {
                aw
            } else {
                0
            },
        ),
        ("NUM_NOTE_PATTERNS", blocks.notes.len()),
        ("NUM_FULL_PATTERNS", blocks.full.len()),
        ("BLOCK_ROWS", blocks.rows),
        ("BLOCK_SHIFT", blocks.rows.trailing_zeros() as usize),
        (
            "SEQUENCE_LENGTH",
            blocks.sequences.first().map_or(0, Vec::len),
        ),
        ("NUM_PATCHES", streams.patches.len()),
        ("NUM_LANES", lanes.len()),
        ("NUM_FEEDBACK", feedback.len()),
        ("PATTERN_BYTES", sw),
        ("PATCH_BYTES", cw),
        ("LANE_BYTES", lw),
        ("RANDOM_SEED", 0x9e37_79b9),
    ] {
        writeln!(out, "%define {name} {n}").unwrap();
    }
    if let Some(plan) = mono {
        writeln!(
            out,
            "%define MONO_STRIDE {}\n%define MONO_WHOLE {}\n%define MONO_INC {}",
            plan.stride, plan.whole, plan.inc
        )
        .unwrap();
    }
    for (flag, enabled) in [
        ("MONO_SECTION", loops.section),
        ("MONO_CLEAR", loops.clear),
        ("MONO_ROWS", loops.rows),
        ("MONO_SAMPLE", loops.sample),
        ("MONO_NEAR", loops.near),
    ] {
        if enabled {
            writeln!(out, "%define {flag} 1").unwrap();
        }
    }
    let values = tracks.iter().take_while(|&&i| p.is_value(i)).count();
    if values != 0 {
        writeln!(out, "%define VALUE_TRACKS {values}").unwrap();
    }
    if !p.fx_inputs().is_empty() && max_destination != 0 {
        out.push_str("%define FX_SEND 1\n");
        if sections.iter().any(|&(_, d)| d & 1 != 0) {
            out.push_str("%define FX_MONO 1\n");
        }
    }
    if stolen {
        out.push_str("; WARNING: active voice replaced at 16 voices\n");
    }
    if tracks.iter().any(|&i| {
        pool[&Some(p.tracks()[i].patch.index())]
            .opcodes()
            .iter()
            .any(|&(_, name)| matches!(name, "LEFT" | "RIGHT"))
    }) {
        out.push_str("%define TRACK_AUDIO_IN 1\n");
    }
    if compact && voices == 1 && !tracks.is_empty() {
        out.push_str("%define SINGLE_VOICE 1\n");
    }
    if let Some(wire) = wire {
        drop(out);
        front.extend(wire.flags.nodes().iter().cloned());
        front.push(AsmNode::Comment(format!(
            "patch-bytes: {}",
            wire.stored_bytes
        )));
        if wire.opcode_bytes != 0 {
            front.push(AsmNode::Comment(format!(
                "opcode-bytes: {}",
                wire.opcode_bytes
            )));
        }
        if let Some(vm) = &streams.countdown
            && vm.saved != 0
        {
            front.push(AsmNode::Comment(format!(
                "destination layout saved: {}",
                vm.saved
            )));
        }
        out = Builder::new(&mut front);
    } else {
        out.push_str(&streams.defines);
    }
    if ops.values().any(|&op| op == "CEIL") && !ops.values().any(|&op| op == "FLOOR") {
        out.push_str("%define USE_FLOOR 1\n");
    }
    for name in ops.values() {
        if matches!(
            *name,
            "SIN" | "EXP2" | "TO_INT" | "FLOOR" | "FRACT" | "VELOCITY" | "NOTE" | "TRIGGER"
        ) {
            writeln!(out, "%define USE_{name} 1").unwrap();
        }
    }
    out.push_str("\nsection .data\n");
    let mut tables = BTreeMap::new();
    for slot in patches.iter().flat_map(|p| &p.project_slots) {
        if let Some(table) = &slot.table {
            tables.entry(slot.offset).or_insert(table);
        }
    }
    for (offset, table) in tables {
        writeln!(out, "project_u16_{offset}:").unwrap();
        emit(&mut out, 2, table);
    }
    out.push_str("sections:\n");
    for (i, &((patch, _), dest)) in sections.iter().enumerate() {
        if i < tracks.len() {
            writeln!(out, "    ; track {}", tracks[i] + 1).unwrap();
        } else if i >= tracks.len() + lanes.len() {
            out.push_str("    ; pre_sample\n");
        } else {
            writeln!(
                out,
                "    ; FX {} (project lane {})",
                i - tracks.len(),
                order[i - tracks.len()]
            )
            .unwrap();
        }
        let offset = match prefix[patch] {
            0 => String::new(),
            len => format!(" + {len}"),
        };
        writeln!(
            out,
            "    {} patch_{patch} - patches_data{offset}",
            directive(cw)
        )
        .unwrap();
        if mono.is_none() {
            writeln!(out, "    {} {dest}", directive(lw)).unwrap();
        }
    }
    if !feedback.is_empty() {
        out.push_str("delayed_lanes:\n");
        emit(&mut out, lw, &feedback);
    }
    out.push_str("sequences:\n");
    for seq in &blocks.sequences {
        emit(&mut out, sw, seq);
    }
    for (name, blocks) in [("note", &blocks.notes), ("full", &blocks.full)] {
        if !blocks.is_empty() {
            writeln!(out, "{name}_pattern_pool:").unwrap();
            for block in blocks {
                emit(&mut out, 1, block);
            }
        }
    }
    if mono.is_none() {
        out.push_str("voice_bases:\n");
        emit(&mut out, bw, &bases);
    }
    if voices > 1 {
        out.push_str("voice_strides:\n");
        emit(&mut out, stride_width, &strides);
    }
    if stepped || array_offsets.len() > 1 {
        out.push_str("array_bases:\n");
        emit(&mut out, aw, &array_bases);
    }
    if !descriptors.is_empty() {
        out.push_str("%define HAS_ARRAYS 1\narray_layout:\n");
        for (start, len, int) in descriptors {
            writeln!(out, "    dd {start}, {len}\n    db {}", u8::from(int)).unwrap();
        }
    }
    drop(out);
    if wire.is_some() {
        // Select all legal COFF cuts before sealing the player. Keep relative
        // patch offsets and both command streams in the same section.
        let mut tables = AsmBlock::new(Policy::Frozen);
        for node in front.nodes() {
            if let AsmNode::Label(label) = node
                && let Some(id) = [
                    "sequences",
                    "note_pattern_pool",
                    "voice_bases",
                    "array_bases",
                ]
                .iter()
                .position(|name| label == name)
            {
                tables.push(AsmNode::DataBoundary(id as u8));
            }
            tables.push(node.clone());
        }
        tables.push(AsmNode::DataBoundary(5));
        header.push(tables);
    } else {
        header.push(front);
    }
    if let Some(wire) = wire {
        header.push(wire.data.clone());
        if init.joined() {
            let vm = streams.countdown.as_ref().ok_or("Missing literal pool")?;
            header.push(startup::adjacent_literals(vm).ok_or("Noncontiguous literal pool")?);
        }
    } else {
        let mut data = AsmBlock::new(Policy::SizeOnly);
        data.label("patches_data");
        for (id, code) in streams.lines.iter().enumerate() {
            data.push(AsmNode::Comment(format!(
                "stack links: {}",
                streams.links[id]
            )));
            data.label(format!("patch_{id}"));
            data.push(AsmNode::Template(code.clone()));
        }
        data.label("patches_end");
        header.push(data);
    }
    let mut runtime = AsmBlock::new(Policy::Frozen);
    let mut out = Builder::new(&mut runtime);
    out.push_str("\nsection .bss\nnormalized:\n%ifdef USE_NORMALIZED\n");
    if decoder.is_some() {
        // Decoded bytes follow syn_bss_end. NASM needs the size now.
        writeln!(out, "    resd {code_len}").unwrap();
    } else {
        out.push_str("    resd patches_end - patches_data\n");
    }
    out.push_str("%elifdef USE_NTABLE\n    resd 256\n%endif\n");
    let (preamble, rest) = include_str!("player.asm")
        .split_once("; FRAME_BEGIN")
        .unwrap();
    let (frame, rest) = rest.split_once("; FRAME_END").unwrap();
    if let Some(count) = mirror {
        for id in 0..count {
            writeln!(out, "literal_{id}: resd 1").unwrap();
        }
        out.push_str("vm_tmp: resq 1\n%ifdef USE_RANDOM\n    resq 1\n%endif\n");
        out.push_str(frame);
    }
    if p.fx_inputs().is_empty() {
        out.push_str("lane_inputs: resd NUM_LANES * 2\n");
    } else {
        writeln!(
            out,
            "%define FX_WORDS {input_words}\nlane_inputs: resd FX_WORDS"
        )
        .unwrap();
    }
    // Every project declaration uses the same offset across all sections.
    // The startup clear covers this table, including arrays and holes.
    let mut project_words = 0;
    let mut accum_words = 0;
    let mut project_fills = BTreeMap::new();
    for slot in patches.iter().flat_map(|p| &p.project_slots) {
        if slot.table.is_some() {
            continue;
        }
        project_words = project_words.max(
            slot.offset
                .checked_add(slot.len)
                .ok_or("Project memory overflow")?,
        );
        if slot.accum {
            accum_words = accum_words.max(slot.offset + 1);
        } else if slot.bits != 0 {
            project_fills.insert(slot.offset, slot.bits);
        }
    }
    if bss.saturating_add(project_words) > u32::MAX as usize / 4 {
        return Err("Song exceeds Win32 limits".into());
    }
    // Accumulators form the prefix of project_data, adjacent to lane_inputs.
    // Clear all accumulators and lane inputs before pre_sample.
    if accum_words != 0 {
        if patches
            .iter()
            .flat_map(|p| &p.project_slots)
            .any(|s| !s.accum && s.offset < accum_words)
        {
            return Err("Persistent project slot overlaps accumulator bank".into());
        }
        writeln!(out, "%define ACCUM_WORDS {accum_words}").unwrap();
    }
    if project_words > 0 {
        writeln!(out, "project_data: resd {project_words}").unwrap();
    }
    if !feedback.is_empty() {
        out.push_str("feedback_data: resd NUM_FEEDBACK * 2\n");
    }
    if loops.near && mirror.is_some() {
        out.push_str(mono::SLOTS);
    }
    out.push_str("voice_data: resd VOICE_WORDS\n");
    let (startup, player) = rest.split_once("; INITIAL_VALUES").unwrap();
    out.push_str(preamble);
    if mirror.is_none() {
        out.push_str(frame);
        if loops.near {
            out.push_str(mono::SLOTS);
        }
    }

    if init.custom_mirror() {
        let (entry, after_cld) = startup.split_once("    cld").unwrap();
        let (_, rng) = after_cld.split_once("%ifdef USE_RANDOM").unwrap();
        out.push_str(entry);
        out.push_str("    cld\n");
        drop(out);
        init.emit(&mut runtime, mirror.unwrap_or(0));
        out = Builder::new(&mut runtime);
        out.push_str("%ifdef USE_RANDOM");
        out.push_str(rng);
    } else if let Some(decoder) = decoder {
        let (clear, normalize) = startup.split_once("%ifdef USE_NORMALIZED").unwrap();
        out.push_str(clear);
        drop(out);
        runtime.extend(decoder.nodes().iter().cloned());
        out = Builder::new(&mut runtime);
        out.push_str("%ifdef USE_NORMALIZED");
        out.push_str(normalize);
    } else {
        out.push_str(startup);
    }
    if !init.copies_literals()
        && let Some(count @ 1..) = mirror
    {
        writeln!(out,"    mov esi, vm_literal_source\n    mov edi, literal_0\n    push byte {count}\n    pop ecx\n    rep movsd").unwrap();
    }
    if init.fills != startup::InitialValues::Standard {
        if voices != 1 {
            return Err("Compact initial values require single voice".into());
        }
        let slots = sections
            .iter()
            .enumerate()
            .map(|(i, ((_, id), _))| (bases[i], &layouts[*id]))
            .collect::<Vec<_>>();
        drop(out);
        startup::fills::emit(
            &mut runtime,
            &project_fills,
            project_words,
            &slots,
            words,
            init.fills == startup::InitialValues::Table,
        )
        .ok_or("Unsupported initial values")?;
        out = Builder::new(&mut runtime);
    } else {
        for (offset, bits) in project_fills {
            writeln!(
                out,
                "    mov dword [project_data + {}], 0x{bits:08x}",
                offset * 4
            )
            .unwrap();
        }
        for (i, &((_, id), _)) in sections.iter().enumerate() {
            let layout = &layouts[id];
            if layout.fills.is_empty() {
                continue;
            }
            let repeat = polyphonic(i) && voices > 1 && layout.fills[0].0 < layout.stride;
            writeln!(out, "    mov ebx, voice_data + {}*4", bases[i]).unwrap();
            let last = strides[i] * (voices - 1);
            // Write the shared tail once, outside the per-voice fill loop.
            let fill = |out: &mut Builder<'_>, start: usize, len: usize, bits: u32| {
                if len == 1 {
                    writeln!(out, "    mov dword [ebx + {start}*4], 0x{bits:08x}").unwrap();
                } else {
                    writeln!(out, "    lea edi, [ebx + {start}*4]\n    mov ecx, {len}\n    mov eax, 0x{bits:08x}\n    rep stosd").unwrap();
                }
            };
            let split = layout
                .fills
                .partition_point(|entry| entry.0 < layout.stride);
            let (local, shared) = layout.fills.split_at(split);
            for &(start, len, bits) in shared {
                fill(&mut out, start + last, len, bits);
            }
            if repeat {
                writeln!(out, "    mov edx, MAX_VOICES\n.fill_{i}:").unwrap();
            }
            for &(start, len, bits) in local {
                fill(&mut out, start, len, bits);
            }
            if repeat {
                writeln!(
                    out,
                    "    add ebx, {}\n    dec edx\n    jnz .fill_{i}",
                    layout.stride * 4
                )
                .unwrap();
            }
        }
    }
    let parts = loops.player(player);
    for line in parts.into_iter().flat_map(str::lines) {
        if let Some(offset) = init.scale
            && line == "syn_scale: dd 0.0078125"
        {
            writeln!(out, "syn_scale equ vm_literal_source+{offset}").unwrap();
            continue;
        }
        if stepped && line == "%ifdef HAS_ARRAYS" {
            out.push_str("    syn_read ebp, array_bases + eax*ARRAY_BYTES, ARRAY_BYTES\n");
            if streams.array_pointer {
                out.push_str("    lea ebp, [edi+ebp*4]\n");
            }
        }
        if let Some(wire) = wire
            && line == "    call vm_run"
        {
            drop(out);
            wire.call(&mut runtime);
            out = Builder::new(&mut runtime);
        } else {
            writeln!(out, "{line}").unwrap();
        }
    }
    // Global slots never overlap local state. Run the prefix against
    // the last voice even when inactive, then fan out only crossing outputs.
    // FX lanes have a single instance and need no copy.
    if prefix.iter().any(|&len| len != 0) {
        out.push_str("%define HAS_GLOBALS 1\nrender_globals:\n");
        for (i, &((patch, id), _)) in sections.iter().enumerate() {
            let (len, slots) = &streams.globals[id];
            if *len == 0 {
                continue;
            }
            let last = bases[i] + strides[i] * (voices - 1);
            writeln!(out, "    cmp eax, {i}\n    jne .skip_{i}\n    pushad\n    mov esi, patch_{patch}\n    mov edi, voice_data + {last}*4").unwrap();
            if !layouts[id].arrays.is_empty() {
                writeln!(out, "    mov ebp, array_layout + {}", array_bases[i]).unwrap();
            }
            if let Some(wire) = wire {
                drop(out);
                wire.call(&mut runtime);
                out = Builder::new(&mut runtime);
            } else {
                out.push_str("    call vm_run\n");
            }
            if polyphonic(i) && voices > 1 && !slots.is_empty() {
                writeln!(
                    out,
                    "    mov esi, edi\n    mov ecx, MAX_VOICES - 1\n.copy_{i}:\n    sub esi, {}",
                    strides[i] * 4
                )
                .unwrap();
                for slot in slots {
                    writeln!(
                        out,
                        "    mov edx, [edi + {slot}*4]\n    mov [esi + {slot}*4], edx"
                    )
                    .unwrap();
                }
                writeln!(out, "    dec ecx\n    jnz .copy_{i}").unwrap();
            }
            writeln!(out, "    popad\n    ret\n.skip_{i}:").unwrap();
        }
        out.push_str("    ret\n");
    }
    out.push_str("\n");
    for line in include_str!("interpreter.asm").split_inclusive('\n') {
        match line.trim() {
            "; ROUND_RESULT" if precision == Precision::Float32 => {
                out.push_str("    fstp dword [ebx]\n    fld dword [ebx]\n");
            }
            "; ROUND_RESULT" => {}
            "jmp vm_round" if precision == Precision::Extended => out.push_str("    ret\n"),
            _ => out.push_str(line),
        }
    }
    out.push_str("\n\n");
    drop(out);
    header.push(runtime);
    let mut tail = AsmBlock::new(Policy::Frozen);
    tail.push(AsmNode::Blank);
    tail.push(AsmNode::Blank);
    // The portless hook needs no frame inputs, history or routing. It
    // shares the same project memory and random stream as every section.
    let mut pre = String::new();
    if pool.contains_key(&PRE_SAMPLE) {
        let section = tracks.len() + lanes.len();
        writeln!(
            pre,
            "    xor ebx, ebx\n    mov eax, {section}\n    call render_section\n    xor eax, eax"
        )
        .unwrap();
    }
    let clock = transport::Clock::new(
        p,
        patches.iter().fold(0, |mask, p| mask | p.transport_mask()),
    );
    if mono.is_some() {
        if !loops.near {
            templates::emit(&mut tail, mono::SLOTS);
        }
        templates::emit(&mut tail, include_str!("mono.asm"));
    } else {
        history.sequencer_structured(&mut tail, lw, &pre, precision, &clock);
    }
    tail.push(AsmNode::Blank);
    specialize::metadata(
        &mut Builder::new(&mut tail),
        &sections,
        tracks.len(),
        &patches,
        blocks,
    );
    tail.push(AsmNode::Section(".bss".into()));
    tail.label("syn_bss_end");
    // The clear leaves EDI here. Rebuild every byte before any mirror reads.
    if let Some(w) = wire.filter(|_| decoder.is_some()) {
        tail.label("patches_data");
        for (i, &(size, _)) in w.sizes.iter().enumerate() {
            tail.label(format!("patch_{i}"));
            tail.push(AsmNode::Data {
                directive: "resb".into(),
                values: vec![asm::Operand::Immediate(size as i64)],
            });
        }
        tail.label("patches_end");
    }
    Ok((header, tail))
}
