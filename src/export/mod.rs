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
    // Code and initial state have independent section references.
    use crate::stack::sharing;
    let mut unique = Vec::new();
    let mut code_ids = BTreeMap::new();
    let mut metadata = BTreeMap::new();
    let mut ids = BTreeMap::new();
    let mut sizes = Vec::new();
    let mut ops = BTreeMap::new();
    let mut max_meta = 0;
    let mut meta_len = 0usize;
    for (&id, patch) in &pool {
        let code = *code_ids.entry(patch.bytes()).or_insert_with(|| {
            ops.extend(patch.opcodes());
            unique.push(patch);
            unique.len() - 1
        });
        let meta = patch.metadata();
        let next = sizes.len();
        let len = meta.len();
        let state = *metadata.entry(meta).or_insert(next);
        if state == next {
            sizes.push(patch.array_elements() + patch.slots());
            max_meta = meta_len;
            meta_len = meta_len.checked_add(len).ok_or("Metadata too large")?;
        }
        ids.insert(id, (code, state));
    }
    let mut metadata: Vec<_> = metadata.into_iter().collect();
    metadata.sort_unstable_by_key(|(_, id)| *id);
    let streams = sharing::outline(&unique)?;
    if !streams.routines.is_empty() {
        ops.insert(sharing::CALL, "CALL");
        ops.insert(sharing::RETURN, "RETURN");
    }
    let mut max_code = 0;
    let mut code_len = 0usize;
    for body in &streams.patches {
        max_code = code_len;
        code_len = code_len.checked_add(body.len()).ok_or("Code too large")?;
    }
    for body in &streams.routines {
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
    let mw = width(max_meta);
    let lw = width(lanes.len() - 1);
    let sw = width(blocks.notes.len() + blocks.full.len() - 1);
    let mut words = 0usize;
    for (i, &((_, id), _)) in sections.iter().enumerate() {
        let count = if i < tracks.len() { voices } else { 1 };
        words = words.saturating_add(sizes[id].saturating_mul(count));
    }
    let array_count: usize = tracks.iter().chain(&lanes).map(|p| p.array_count()).sum();
    let scalar_count: usize = tracks.iter().chain(&lanes).map(|p| p.slots()).sum();
    // Upper bound in dwords, including player, VM and sequencer scratch space.
    let slot_words = if blocks.full.is_empty() { 1 } else { 2 };
    let bss = words
        .saturating_add(17 + 5 + 6)
        .saturating_add((tracks.len() + lanes.len()).saturating_mul(7))
        .saturating_add(tracks.len().saturating_mul(2 + voices * slot_words))
        .saturating_add(array_count.saturating_mul(3))
        .saturating_add(scalar_count.div_ceil(4))
        .saturating_add(code_len)
        .saturating_add(2 * lanes.len())
        .saturating_add(2 * feedback.len());
    if bss > u32::MAX as usize / 4 || meta_len > u32::MAX as usize {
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
        ("SCALAR_TYPES", scalar_count),
        ("ARRAY_DESCRIPTORS", array_count),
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
        ("META_BYTES", mw),
        ("RANDOM_SEED", 1),
    ] {
        writeln!(out, "%define {name} {n}").unwrap();
    }
    if stolen {
        out.push_str("; WARNING: active voice replaced at 16 voices\n");
    }
    for (opcode, name) in &ops {
        writeln!(out, "%define OP_{name} {opcode}").unwrap();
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
    for seq in blocks.sequences {
        emit(&mut out, sw, &seq);
    }
    for (name, blocks) in [("note", blocks.notes), ("full", blocks.full)] {
        if !blocks.is_empty() {
            writeln!(out, "{name}_pattern_pool:").unwrap();
            for block in blocks {
                emit(&mut out, 1, &block);
            }
        }
    }
    out.push_str("section_metadata:\n");
    for ((_, id), _) in &sections {
        writeln!(out, "    {} meta_{id} - patch_metadata", directive(mw)).unwrap();
    }
    out.push_str("patch_metadata:\n");
    for (meta, id) in &metadata {
        writeln!(out, "meta_{id}:").unwrap();
        emit(&mut out, 1, meta);
    }
    out.push_str("patches_data:\n");
    for (id, code) in streams.patches.iter().enumerate() {
        writeln!(out, "patch_{id}:").unwrap();
        emit(&mut out, 1, code);
    }
    for (id, code) in streams.routines.iter().enumerate() {
        writeln!(out, "routine_{id}:").unwrap();
        emit(&mut out, 1, code);
    }
    out.push_str("patches_end:\n\nsection .bss\nnormalized: resd patches_end - patches_data\nlane_inputs: resd NUM_LANES * 2\n");
    if !feedback.is_empty() {
        out.push_str("feedback_data: resd NUM_FEEDBACK * 2\n");
    }
    out.push_str("voice_data:\n");
    for (i, &((_, id), _)) in sections.iter().enumerate() {
        let count = if i < tracks.len() { "MAX_VOICES" } else { "1" };
        writeln!(out, "voice_section_{i}: resd {count} * {}", sizes[id]).unwrap();
    }
    let (header, handlers) = include_str!("interpreter.asm")
        .split_once("vm_table:")
        .unwrap();
    out.push_str(include_str!("player.asm"));
    out.push_str(header);
    out.push_str("vm_table:\n");
    for id in 0..=*ops.keys().next_back().unwrap() {
        if let Some(name) = ops.get(&id) {
            writeln!(out, "    dw vm_do_{name} - vm_run").unwrap();
        } else {
            out.push_str("    dw 0\n");
        }
    }
    for part in [handlers, include_str!("sequencer.asm")] {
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
