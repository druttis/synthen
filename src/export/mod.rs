//! Song data for a 32-bit NASM player. All addresses are section-relative.
mod capacity;
mod patterns;
use crate::{project::Project, routing::lane_order, stack::Patch};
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
fn emit<T: std::fmt::Display>(out: &mut String, size: usize, data: &[T]) {
    for line in data.chunks(16) {
        write!(out, "    {} ", directive(size)).unwrap();
        for (i, x) in line.iter().enumerate() {
            if i != 0 {
                out.push_str(", ");
            }
            write!(out, "{x}").unwrap();
        }
        out.push('\n');
    }
}

pub struct SongAsm {
    pub source: String,
    pub voices: usize,
    pub stolen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    Specialized,
    Shared,
    Hybrid,
}

struct Analysis {
    rows: usize,
    samples: u64,
    order: Vec<usize>,
    delayed: Vec<bool>,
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
    let analysis = analyze(p, build, None)?;
    Ok([
        generate(p, &analysis, Strategy::Specialized)?,
        generate(p, &analysis, Strategy::Shared)?,
        generate(p, &analysis, Strategy::Hybrid)?,
    ])
}

fn through(rate: u32) -> Result<Patch, String> {
    Patch::compile(&["audioin a,b; audioout l,r; l=a; r=b;"], rate)
}

pub fn compile(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
) -> Result<SongAsm, String> {
    compile_with_reference(p, build, None)
}

/// Optionally render the exact chosen layout in Rust for comparison with
/// the generated native player. Normal export never buffers a stereo song.
pub fn compile_with_reference(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    reference: Option<&mut dyn FnMut([f32; 2])>,
) -> Result<SongAsm, String> {
    generate(p, &analyze(p, build, reference)?, Strategy::Specialized)
}

fn analyze(
    p: &Project,
    build: impl Fn(usize, bool) -> Result<Patch, String>,
    reference: Option<&mut dyn FnMut([f32; 2])>,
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
    let (order, delayed) = lane_order(p);
    let used: BTreeSet<_> = p
        .tracks()
        .iter()
        .map(|t| Some(t.patch.index()))
        .chain(p.lanes().iter().map(|l| l.patch.map(|x| x.index())))
        .collect();
    let compile_all = |preserve| {
        used.iter()
            .map(|&id| {
                let patch = match id {
                    Some(i) => build(i, preserve).map_err(|e| format!("Patch {}: {e}", i + 1))?,
                    None => through(p.sample_rate())?,
                };
                Ok((id, patch))
            })
            .collect::<Result<BTreeMap<_, _>, String>>()
    };
    let mut pool = compile_all(false)?;
    if pool.values().any(|patch| patch.random_streams() != 0) {
        pool = compile_all(true)?;
    }
    let tracks: Vec<_> = p
        .tracks()
        .iter()
        .map(|t| &pool[&Some(t.patch.index())])
        .collect();
    let lanes: Vec<_> = p
        .lanes()
        .iter()
        .map(|l| &pool[&l.patch.map(|x| x.index())])
        .collect();
    let velocity = tracks
        .iter()
        .any(|patch| patch.opcodes().iter().any(|&(_, name)| name == "VELOCITY"));
    let blocks = patterns::pack(p, velocity)?;
    let (voices, stolen) = capacity::analyze(p, &tracks, &lanes, &order, &delayed)?;
    if reference.is_some() {
        capacity::simulate(p, &tracks, &lanes, &order, &delayed, voices, reference)?;
    }
    Ok(Analysis {
        rows,
        samples,
        order,
        delayed,
        pool,
        blocks,
        voices,
        stolen,
    })
}

fn generate(p: &Project, analysis: &Analysis, strategy: Strategy) -> Result<SongAsm, String> {
    let Analysis {
        rows,
        samples,
        ref order,
        ref delayed,
        ref pool,
        ref blocks,
        voices,
        stolen,
    } = *analysis;
    let tracks = p.tracks();
    let lanes = p.lanes();
    // Code and initial state have independent section references.
    let streams = crate::stack::nodes::build(&pool.values().collect::<Vec<_>>(), strategy);
    let layouts = &streams.layouts;
    let mut ids = BTreeMap::new();
    let mut ops = BTreeMap::new();
    for ((&id, patch), &code) in pool.iter().zip(&streams.ids) {
        ops.extend(patch.opcodes());
        ids.insert(id, (code, ids.len()));
    }
    let mut max_code = 0;
    let mut code_len = 0usize;
    for body in &streams.patches {
        max_code = code_len;
        code_len = code_len.checked_add(body.len()).ok_or("Code too large")?;
    }

    let mut lane_id = vec![0; lanes.len()];
    for (i, &lane) in order.iter().enumerate() {
        lane_id[lane] = i;
    }
    let sections: Vec<_> = p
        .tracks()
        .iter()
        .map(|t| (ids[&Some(t.patch.index())], lane_id[t.destination.index()]))
        .chain(order.iter().map(|&i| {
            let lane = &p.lanes()[i];
            (
                ids[&lane.patch.map(|x| x.index())],
                lane.destination.map_or(0, |d| lane_id[d.index()]),
            )
        }))
        .collect();
    let feedback: Vec<_> = order
        .iter()
        .enumerate()
        .filter_map(|(i, &lane)| delayed[lane].then_some(i))
        .collect();

    let cw = width(max_code);
    let lw = width(lanes.len() - 1);
    let sw = width(blocks.notes.len() + blocks.full.len() - 1);
    let mut words = 0usize;
    let mut bases = Vec::new();
    let mut largest = (0, 0);
    let mut strides = Vec::new();
    let mut array_bases = Vec::new();
    let mut descriptors = Vec::new();
    let mut array_offsets = BTreeMap::new();
    for (i, &((_, id), _)) in sections.iter().enumerate() {
        let layout = &layouts[id];
        bases.push(words);
        strides.push(if i < tracks.len() { layout.words } else { 0 });
        array_bases.push(if layout.arrays.is_empty() {
            0
        } else {
            *array_offsets.entry(&layout.arrays).or_insert_with(|| {
                let offset = descriptors.len() * 9;
                descriptors.extend_from_slice(&layout.arrays);
                offset
            })
        });
        let count = if i < tracks.len() { voices } else { 1 };
        let size = layout.words.saturating_mul(count);
        if size > largest.1 {
            largest = (i, size);
        }
        words = words.saturating_add(size);
    }
    // A long delay can force every base to 32 bits. Put its storage last
    // when that narrows the table, preserving execution and routing order.
    let (index, size) = largest;
    if width(words - size) < width(*bases.last().unwrap()) {
        for base in &mut bases[index + 1..] {
            *base -= size;
        }
        bases[index] = words - size;
    }
    let bw = width(*bases.iter().max().unwrap());
    let stride_width = width(*strides.iter().max().unwrap());
    let aw = width(*array_bases.iter().max().unwrap());
    // Upper bound in dwords, including player, VM and sequencer scratch space.
    let slot_words = if blocks.full.is_empty() { 1 } else { 2 };
    let bss = words
        .saturating_add(11 + 5 + 6)
        .saturating_add(tracks.len().saturating_mul(2 + voices * slot_words))
        .saturating_add(code_len)
        .saturating_add(2 * lanes.len())
        .saturating_add(2 * feedback.len());
    if bss > u32::MAX as usize / 4 || descriptors.len() > u32::MAX as usize / 9 {
        return Err("Song exceeds Win32 limits".into());
    }
    let mut out = String::from(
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
        ("ARRAY_BYTES", if array_offsets.len() > 1 { aw } else { 0 }),
        ("NUM_NOTE_PATTERNS", blocks.notes.len()),
        ("NUM_FULL_PATTERNS", blocks.full.len()),
        ("BLOCK_ROWS", blocks.rows),
        ("SEQUENCE_LENGTH", blocks.sequences[0].len()),
        ("NUM_PATCHES", streams.patches.len()),
        ("NUM_LANES", lanes.len()),
        ("NUM_FEEDBACK", feedback.len()),
        ("PATTERN_BYTES", sw),
        ("PATCH_BYTES", cw),
        ("LANE_BYTES", lw),
        ("RANDOM_SEED", 1),
    ] {
        writeln!(out, "%define {name} {n}").unwrap();
    }
    if stolen {
        out.push_str("; WARNING: active voice replaced at 16 voices\n");
    }
    out.push_str(&streams.defines);
    for name in ops.values() {
        if matches!(
            *name,
            "SIN" | "EXP2" | "TO_INT" | "FLOOR" | "FRACT" | "AFRACT" | "RANDOM" | "VELOCITY"
        ) {
            writeln!(out, "%define USE_{name} 1").unwrap();
        }
    }
    out.push_str("\nsection .data\nsections:\n");
    for (i, &((patch, _), dest)) in sections.iter().enumerate() {
        if i < tracks.len() {
            writeln!(out, "    ; track {}", i + 1).unwrap();
        } else {
            writeln!(
                out,
                "    ; FX {} (project lane {})",
                i - tracks.len(),
                order[i - tracks.len()]
            )
            .unwrap();
        }
        writeln!(
            out,
            "    {} patch_{patch} - patches_data\n    {} {dest}",
            directive(cw),
            directive(lw)
        )
        .unwrap();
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
    out.push_str("voice_bases:\n");
    emit(&mut out, bw, &bases);
    if voices > 1 {
        out.push_str("voice_strides:\n");
        emit(&mut out, stride_width, &strides);
    }
    if array_offsets.len() > 1 {
        out.push_str("array_bases:\n");
        emit(&mut out, aw, &array_bases);
    }
    if !descriptors.is_empty() {
        out.push_str("%define HAS_ARRAYS 1\narray_layout:\n");
        for (start, len, int) in descriptors {
            writeln!(out, "    dd {start}, {len}\n    db {}", u8::from(int)).unwrap();
        }
    }
    out.push_str("patches_data:\n");
    for (id, code) in streams.lines.iter().enumerate() {
        writeln!(out, "; stack links: {}\npatch_{id}:", streams.links[id]).unwrap();
        out.push_str(code);
    }
    out.push_str("patches_end:\n\nsection .bss\nnormalized:\n%ifdef USE_NORMALIZED\n    resd patches_end - patches_data\n%endif\nlane_inputs: resd NUM_LANES * 2\n");
    if !feedback.is_empty() {
        out.push_str("feedback_data: resd NUM_FEEDBACK * 2\n");
    }
    out.push_str("voice_data: resd VOICE_WORDS\n");
    let (startup, player) = include_str!("player.asm")
        .split_once("; INITIAL_VALUES")
        .unwrap();
    out.push_str(startup);
    for (i, &((_, id), _)) in sections.iter().enumerate() {
        let layout = &layouts[id];
        if layout.fills.is_empty() {
            continue;
        }
        let repeat = i < tracks.len() && voices > 1;
        writeln!(out, "    mov ebx, voice_data + {}*4", bases[i]).unwrap();
        if repeat {
            writeln!(out, "    mov edx, MAX_VOICES\n.fill_{i}:").unwrap();
        }
        for &(start, len, bits) in &layout.fills {
            if len == 1 {
                writeln!(out, "    mov dword [ebx + {start}*4], 0x{bits:08x}").unwrap();
            } else {
                writeln!(out, "    lea edi, [ebx + {start}*4]\n    mov ecx, {len}\n    mov eax, 0x{bits:08x}\n    rep stosd").unwrap();
            }
        }
        if repeat {
            writeln!(
                out,
                "    add ebx, {}\n    dec edx\n    jnz .fill_{i}",
                layout.words * 4
            )
            .unwrap();
        }
    }
    out.push_str(player);
    for part in [
        include_str!("interpreter.asm"),
        &streams.asm,
        include_str!("sequencer.asm"),
    ] {
        out.push('\n');
        out.push_str(part);
        out.push('\n');
    }
    out.push_str("section .bss\nsyn_bss_end:\n");
    Ok(SongAsm {
        source: out,
        voices,
        stolen,
    })
}
