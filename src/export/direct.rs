//! Optional specialization of the exporter's own closed NASM node segments.
//! Resolve every opcode, tail, state binding and operand before playback.
//! No x87 arithmetic changes in the direct pass. Stack and math trials are
//! independent, and the original dispatch player remains the PCM oracle.
use super::SongAsm;
use std::{collections::BTreeMap, fmt::Write};

const END: &str = "; The render entry point clears this state";

impl SongAsm {
    fn candidate(&self, source: String) -> Option<Self> {
        (source != self.source).then_some(Self {
            source,
            voices: self.voices,
            stolen: self.stolen,
            dsp: 0..0,
            facts: Default::default(),
        })
    }

    /// Keep a register-unoptimized version for the compression comparison.
    pub fn direct_plain(&self) -> Option<Self> {
        self.candidate(compile(&self.source, false)?)
    }

    /// Retain the voice base in EDI across adjacent nodes.
    pub fn direct(&self) -> Option<Self> {
        self.candidate(compile(&self.source, true)?)
    }

    pub fn stack(&self) -> Option<Self> {
        self.dsp_trial(false)
    }

    pub fn math(&self) -> Option<Self> {
        self.dsp_trial(true)
    }

    fn dsp_trial(&self, math: bool) -> Option<Self> {
        let start = self
            .source
            .find("\nnode_table:\n")
            .or_else(|| self.source.find("\npatch_0:\n"))?;
        let end = self.source.find(END)?;
        let body = self.source.get(start..end)?;
        let mut source = self.source.clone();
        let replacement = if math {
            double(body, &source[..start])
        } else {
            schedule(body)
        };
        if body.lines().eq(replacement.lines()) {
            return None;
        }
        source.replace_range(start..end, &replacement);
        self.candidate(source)
    }
}

// Combine an adjacent push and arithmetic pop. No instruction between them,
// no extra stack slot, no change to the original operand order or rounding.
fn schedule(body: &str) -> String {
    let mut result = String::new();
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(address) = line.strip_prefix("    fld dword ")
            && let Some(op) = lines.peek().and_then(|s| s.strip_suffix("p st1, st0"))
            && matches!(op, "    fadd" | "    fsub" | "    fmul" | "    fdiv")
        {
            writeln!(result, "{op} dword {address}").unwrap();
            lines.next();
            continue;
        }
        writeln!(result, "{line}").unwrap();
        // Keep a producer's unmodified f32 on the stack for the next node.
        // Never elide the reload after arithmetic: it can round to f32.
        if line.starts_with("    fld dword ")
            && let Some(slot) = lines
                .peek()
                .and_then(|s| s.strip_prefix("    fstp dword [edi"))
            && let Some(reload) = lines.clone().nth(1)
            && reload.strip_prefix("    fld dword [edi") == Some(slot)
        {
            writeln!(result, "    fst dword [edi{slot}").unwrap();
            lines.next();
            lines.next();
        }
    }
    result
}

fn literals(header: &str) -> BTreeMap<u32, String> {
    header
        .lines()
        .filter_map(|line| {
            let (key, hex) = line.split_once(": dd 0x")?;
            if !key.starts_with("literal_") && !key.starts_with("direct_value_") {
                return None;
            }
            Some((u32::from_str_radix(hex, 16).ok()?, key.to_owned()))
        })
        .collect()
}

fn double(body: &str, header: &str) -> String {
    let Some(name) = literals(header).remove(&2f32.to_bits()) else {
        return body.to_owned();
    };
    let value = format!("dword [ebx+{name}-vm_tmp]");
    let load = format!("    fld {value}");
    let multiply = format!("    fmul {value}");
    let mut result = String::new();
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        if line == multiply {
            result.push_str("    fadd st0, st0\n");
            continue;
        }
        if line == load {
            let mut probe = lines.clone();
            let operand = probe.next_if(|s| s.starts_with("    fld dword "));
            if probe.next() == Some("    fmulp st1, st0") {
                if let Some(op) = operand {
                    writeln!(result, "{op}").unwrap();
                }
                lines = probe;
                result.push_str("    fadd st0, st0\n");
                continue;
            }
        }
        writeln!(result, "{line}").unwrap();
    }
    result
}

struct Compiler<'a> {
    defs: BTreeMap<&'a str, &'a str>,
    table: Vec<&'a str>,
    routines: BTreeMap<&'a str, Vec<&'a str>>,
    constants: BTreeMap<u32, String>,
    bss_scratch: bool,
    extra_count: usize,
    extra: String,
    serial: usize,
    emitted: std::collections::BTreeSet<usize>,
    code: String,
}

impl<'a> Compiler<'a> {
    fn new(header: &'a str, player: &str, nodes: &'a str) -> Option<Self> {
        let defs = header
            .lines()
            .filter_map(|s| s.strip_prefix("%define ")?.split_once(' '))
            .collect();
        let (dispatch, bodies) = nodes.split_once("node_end:\n")?;
        let table = dispatch
            .lines()
            .map(|line| line.strip_prefix("    dd "))
            .collect::<Option<_>>()?;
        let mut routines = BTreeMap::<_, Vec<_>>::new();
        let mut current = None;
        for line in bodies.lines().filter(|s| !s.is_empty()) {
            if let Some(label) = line.strip_suffix(':').filter(|s| !s.starts_with('.')) {
                current = Some(label);
            } else if let Some(label) = current {
                routines.entry(label).or_default().push(line.trim());
            }
        }
        Some(Self {
            defs,
            table,
            routines,
            constants: literals(player),
            bss_scratch: player.contains("vm_tmp: resq"),
            extra_count: 0,
            extra: String::new(),
            serial: 0,
            emitted: Default::default(),
            code: String::new(),
        })
    }

    fn literal(&mut self, bits: u32) -> String {
        let label = self.constants.entry(bits).or_insert_with(|| {
            let name = format!("direct_value_{}", self.extra_count);
            self.extra_count += 1;
            writeln!(self.extra, "{name}: dd 0x{bits:08x}").unwrap();
            name
        });
        // NASM cannot subtract labels belonging to different sections.
        if self.bss_scratch {
            format!("[{label}]")
        } else {
            format!("[ebx+{label}-vm_tmp]")
        }
    }

    fn emit(&mut self, op: &str, args: &[u8]) -> Option<()> {
        let key = *self.defs.get(op)?;
        let id = self
            .defs
            .get(key)
            .copied()
            .unwrap_or(key)
            .parse::<usize>()
            .ok()?;
        match *self.table.get(id)? {
            "node_end" if args.is_empty() => self.code.push_str("    ret\n"),
            "node_active" if args.len() == usize::from(*args.first()?) + 2 => {
                writeln!(self.code, "    mov edx, [edi+{}]", usize::from(args[1]) * 4).unwrap();
                for &slot in &args[2..] {
                    writeln!(self.code, "    or edx, [edi+{}]", usize::from(slot) * 4).unwrap();
                }
                self.code.push_str("    add edx, edx\n    setnz cl\n    movzx ecx, cl\n    mov [frame_active], ecx\n");
            }
            key => {
                // Inlining repeated calls would recreate a specialized copy
                // of a definition at every call site. Keep dispatch instead.
                if !self.emitted.insert(id) {
                    return None;
                }
                let mut rest = args;
                self.segment(key, &mut rest, 0)?;
                if !rest.is_empty() {
                    return None;
                }
            }
        }
        Some(())
    }

    // Generated routines have closed local control flow. They consume a
    // fixed operand count before their tail selector, continuation or exit.
    fn segment(&mut self, key: &str, args: &mut &[u8], depth: u8) -> Option<()> {
        if depth > 4 {
            return None;
        }
        self.serial += 1;
        let scope = format!(".d{}_", self.serial);
        let lines = self.routines.get(key)?.clone();
        let mut iter = lines.into_iter().peekable();
        while let Some(line) = iter.next() {
            if matches!(line, "ret" | "jmp vm_next") {
                return iter.next().is_none().then_some(());
            }
            if matches!(line, "lodsb" | "lodsd") {
                let (reg, n) = if line == "lodsb" {
                    ("al", 1)
                } else {
                    ("eax", 4)
                };
                let choice = read(args, n, false)? as usize;
                *args = args.get(n..)?;
                let mut tails = vec![format!("tail_{}", key.strip_prefix("node_")?)];
                while let Some(test) = iter.next() {
                    if test != format!("cmp {reg}, {}", tails.len()) {
                        return None;
                    }
                    tails.push(iter.next()?.strip_prefix("je ")?.to_owned());
                }
                return self.segment(tails.get(choice)?, args, depth + 1);
            }
            if let Some(callee) = line.strip_prefix("call ") {
                if callee.starts_with("common_") {
                    self.segment(callee, args, depth + 1)?;
                    continue;
                }
                if callee.starts_with("resume_") {
                    if iter.next().is_some() {
                        return None;
                    }
                    self.segment(callee, args, depth + 1)?;
                    let exit = format!("exit_{}", key.split_once('_')?.1);
                    return self.segment(&exit, args, depth + 1);
                }
            }
            if let Some(n) = line.strip_prefix("add esi, ") {
                *args = args.get(n.parse::<usize>().ok()?..)?;
                continue;
            }
            if let Some(index) = line.strip_prefix("syn_normalized ") {
                let value = *args.get(index.parse::<usize>().ok()?)? as i8 as f32 / 128.;
                let address = self.literal(value.to_bits());
                writeln!(self.code, "    fld dword {address}").unwrap();
            } else if let Some((op, rest)) = line.split_once("[esi") {
                let index = rest.strip_suffix(']')?;
                let start = if index.is_empty() {
                    0
                } else {
                    index.strip_prefix('+')?.parse().ok()?
                };
                let bytes = args.get(start..)?;
                if let Some((load, kind)) = op.trim_end().split_once(", ")
                    && let Some((ext, reg)) = load.split_once(' ')
                    && matches!(ext, "movzx" | "movsx")
                    && matches!(kind, "byte" | "word")
                {
                    let value = read(bytes, if kind == "byte" { 1 } else { 2 }, ext == "movsx")?;
                    writeln!(self.code, "    mov {reg}, {value}").unwrap();
                } else if op.ends_with("dword ") {
                    let address = self.literal(read(bytes, 4, false)? as u32);
                    writeln!(self.code, "    {op}{address}").unwrap();
                } else {
                    return None;
                }
            } else {
                if line.contains("esi") || line.contains("lods") {
                    return None;
                }
                if !line.ends_with(':') {
                    self.code.push_str("    ");
                }
                writeln!(self.code, "{}", line.replace('.', &scope)).unwrap();
            }
        }
        None
    }

    fn patches(&mut self, records: &str) -> Option<()> {
        let mut lines = records
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with(';'))
            .peekable();
        while let Some(label) = lines.next() {
            let patch = label.strip_suffix(':')?;
            patch.strip_prefix("patch_")?.parse::<usize>().ok()?;
            writeln!(self.code, "{patch}:").unwrap();
            loop {
                // Both compact and escaped opcodes retain their symbolic name.
                let first = lines.next()?;
                let op = if first == "db 255" {
                    lines.next()?.strip_prefix("dd ")?
                } else {
                    first.strip_prefix("db ")?
                };
                let mut args = Vec::new();
                while let Some(row) = lines.peek().and_then(|s| s.strip_prefix("db ")) {
                    if row.starts_with("OP_")
                        || (row == "255"
                            && lines
                                .clone()
                                .nth(1)
                                .is_some_and(|s| s.starts_with("dd OP_")))
                    {
                        break;
                    }
                    args.extend(
                        row.split(", ")
                            .map(str::parse::<u8>)
                            .collect::<Result<Vec<_>, _>>()
                            .ok()?,
                    );
                    lines.next();
                }
                self.emit(op, &args)?;
                if op == "OP_END" {
                    if lines.peek().is_none_or(|s| s.starts_with("patch_")) {
                        break;
                    }
                    writeln!(self.code, "{patch}_voice:").unwrap();
                }
            }
        }
        Some(())
    }
}

fn read(bytes: &[u8], width: usize, signed: bool) -> Option<i32> {
    Some(match (width, signed) {
        (1, true) => *bytes.first()? as i8 as i32,
        (1, false) => *bytes.first()? as i32,
        (2, true) => i16::from_le_bytes(bytes.get(..2)?.try_into().ok()?) as i32,
        (2, false) => u16::from_le_bytes(bytes.get(..2)?.try_into().ok()?) as i32,
        (4, false) => i32::from_le_bytes(bytes.get(..4)?.try_into().ok()?),
        _ => return None,
    })
}

fn compile(source: &str, optimize: bool) -> Option<String> {
    let source = source.replace("\r\n", "\n");
    if source.contains("literal_bytes:")
        || source.contains("outline_")
        || source.contains(" equ patches_data")
        || !(source.contains("vm_tmp: dq") || source.contains("vm_tmp: resq"))
    {
        return None;
    }
    let (header, rest) = source.split_once("\npatches_data:\n")?;
    let (records, rest) = rest.split_once("patches_end:\n")?;
    let (player, rest) = rest.split_once("\nnode_table:\n")?;
    let (nodes, sequence) = rest.split_once(END)?;
    let mut compiler = Compiler::new(header, player, nodes)?;
    compiler.patches(records)?;
    let mut out = String::new();
    for line in header.lines() {
        if line.starts_with("%define OP_")
            || matches!(line, "%define USE_SCALE 1" | "%define USE_NORMALIZED 1")
        {
            continue;
        }
        if line.starts_with("; opcode-histogram:") {
            out.push_str("; opcode-histogram: direct\n");
        } else if line.starts_with("; patch-bytes:") {
            out.push_str("; patch-bytes: 0\n");
        } else if line.starts_with("%define PATCH_BYTES ") {
            out.push_str("%define PATCH_BYTES 4\n");
        } else if let Some((head, offset)) = line.split_once(" - patches_data") {
            let name = head.split_whitespace().nth(1)?;
            let suffix = if offset.is_empty() { "" } else { "_voice" };
            if !compiler.code.contains(&format!("{name}{suffix}:\n")) {
                return None;
            }
            writeln!(out, "    dd {name}{suffix}").unwrap();
        } else {
            writeln!(out, "{line}").unwrap();
        }
    }
    // Global calls already select the prefix via mov esi, patch_N. Track
    // and FX callers load the voice entry directly from the section record.
    let mut skipping = None;
    for line in player.lines() {
        if let Some(stop) = skipping {
            if line == stop {
                skipping = (stop == "%endmacro").then_some("%endif");
            }
            continue;
        }
        match line {
            "%ifdef USE_NORMALIZED" => skipping = Some("%endif"),
            "%ifdef USE_SCALE" => skipping = Some("%endmacro"),
            "    add esi, patches_data" => {}
            "    call vm_run" => out.push_str("    mov ebx, vm_tmp\n    call esi\n"),
            _ => writeln!(out, "{line}").unwrap(),
        }
    }
    if out.contains("patches_data") || skipping.is_some() {
        return None;
    }
    let mut out = out.strip_suffix("section .text\n")?.to_owned();
    out.push_str(&compiler.extra);
    out.push_str("\nsection .text\n");
    if optimize {
        out.push_str(&registers(&compiler.code));
    } else {
        out.push_str(&compiler.code);
    }
    out.push('\n');
    out.push_str(END);
    out.push_str(sequence);
    Some(out)
}

// Generated jumps target instruction boundaries, where ECX is always scratch.
// Guard against a second use inside a single expanded load/store as well.
fn index_dead<'a>(lines: impl Iterator<Item = &'a str>) -> bool {
    for line in lines {
        if line == "    ret" || line == "    setnz cl" {
            return true;
        }
        if let Some(rhs) = line
            .strip_prefix("    mov ecx, ")
            .or_else(|| line.strip_prefix("    lea ecx, "))
        {
            return !rhs.contains("ecx");
        }
        if line.contains("ecx") || line.contains(" ch") || line.contains(" cl") {
            return false;
        }
    }
    true
}

// ECX is private to one load/store emitted by x87::emit. Only fold complete
// accesses. In particular, NEXT uses its index twice, and array descriptors
// have additional uses. Neither is one of the eligible sequences below.
fn registers(code: &str) -> String {
    let mut result = String::new();
    let mut lines = code.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(slot) = line
            .strip_prefix("    mov edx, ")
            .and_then(|n| n.parse::<u8>().ok())
            && lines.next_if_eq(&"    lea edx, [edi+edx*4]").is_some()
        {
            writeln!(result, "    lea edx, [edi+{}]", usize::from(slot) * 4).unwrap();
            continue;
        }
        if let Some(slot) = line
            .strip_prefix("    mov ecx, ")
            .and_then(|n| n.parse::<u16>().ok())
        {
            let mut probe = lines.clone();
            if let Some(first) = probe.next() {
                if first == "    test ch, ch"
                    && let Some(target) = probe.next().and_then(|s| s.strip_prefix("    jnz ."))
                    && probe.next() == Some("    fstp dword [edi+ecx*4]")
                    && probe.next().is_some_and(|s| s == format!(".{target}:"))
                    && index_dead(probe.clone())
                {
                    if slot < 256 {
                        writeln!(result, "    fstp dword [edi+{}]", 4 * slot).unwrap();
                    }
                    lines = probe;
                    continue;
                }
                if matches!(
                    first,
                    "    fstp dword [edi+ecx*4]"
                        | "    fld dword [edi+ecx*4]"
                        | "    mov [edi+ecx*4], eax"
                ) && index_dead(probe.clone())
                {
                    writeln!(
                        result,
                        "{}",
                        first.replace("ecx*4", &(4 * usize::from(slot)).to_string())
                    )
                    .unwrap();
                    lines = probe;
                    continue;
                }
            }
        }
        writeln!(result, "{line}").unwrap();
    }
    reuse_base(&result)
}

fn reuse_base(code: &str) -> String {
    let mut result = String::new();
    let mut lines = code.lines().peekable();
    'scan: while let Some(line) = lines.next() {
        if let Some(base) = line
            .strip_prefix("    lea edx, [edi+")
            .and_then(|s| s.strip_suffix(']'))
            .and_then(|s| s.parse::<i32>().ok())
        {
            let mut probe = lines.clone();
            let mut folded = String::new();
            while let Some(next) = probe.peek() {
                // Refuse to cross any branch, call or alternate entry.
                if *next == "    ret"
                    || next.starts_with("    lea edx, [edi+")
                    || next.starts_with("    mov edx, [edi+")
                {
                    result.push_str(&folded);
                    lines = probe;
                    continue 'scan;
                }
                if !next.starts_with("    f") {
                    break;
                }
                if let Some(offset) = next
                    .split_once("[edx")
                    .and_then(|x| x.1.strip_suffix(']'))
                    .and_then(|s| s.parse::<i32>().ok())
                {
                    if !(-128..=127).contains(&(base + offset)) {
                        break;
                    }
                    writeln!(
                        folded,
                        "{}[edi{:+}]",
                        next.split_once("[edx").unwrap().0,
                        base + offset
                    )
                    .unwrap();
                } else if next.contains("edx") {
                    break;
                } else {
                    writeln!(folded, "{next}").unwrap();
                }
                probe.next();
            }
        }
        writeln!(result, "{line}").unwrap();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cell::Cell,
        export,
        project::{MASTER, Project, Track},
        stack::Patch,
        vm::Graph,
    };

    fn clock() -> SongAsm {
        let mut p = Project::new(1, 60, 1, 8).unwrap();
        let patch = p.add_patch("Clock");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        for row in [1, 2, 6] {
            *p.cell_mut(pattern, 0, row).unwrap() = Cell::note(49, 128).unwrap();
        }
        *p.cell_mut(pattern, 0, 3).unwrap() = Cell::OFF;
        export::compile_scoped_with_reference(
            &p,
            |_, keep| {
                let mut graph = Graph::default();
                let voice = graph
                    .add("gtin gate,t; in x; audioout l,r; aout active; l=x; r=x; active=gate;")?;
                let clock = graph.add("out y; y=y+1;")?;
                graph.set_global(clock, true)?;
                graph.connect(clock, "y", voice, "x")?;
                Patch::compile_song_graph(graph, 1, &[], keep)
            },
            |_| true,
            None,
        )
        .unwrap()
    }

    // SPEC.md §20.10 – Direktkompilerade patchar utan dispatch
    #[test]
    fn distinct_global_and_voice_entries_without_dispatch() {
        let reference = clock();
        for asm in [
            reference.direct_plain().unwrap(),
            reference.direct().unwrap(),
        ] {
            assert!(asm.source.contains("mov esi, patch_1\n"));
            assert!(asm.source.contains("dd patch_1_voice\n"));
            assert_eq!(asm.source.matches("call esi\n").count(), 2);
            for name in ["patches_data", "node_table", "vm_next", "vm_run"] {
                assert!(!asm.source.contains(name), "{name}");
            }
            assert_eq!(asm.voices, reference.voices);
            assert!(asm.direct().is_none());
        }
    }

    // SPEC.md §20.11 – Jämförelse, verifiering och urval
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn native_global_and_voice_pcm_is_identical() {
        let reference = clock();
        let bits = |s: &SongAsm| {
            crate::export::win32::render(&s.source)
                .into_iter()
                .map(|x| x.map(f32::to_bits))
                .collect::<Vec<_>>()
        };
        let expected = bits(&reference);
        assert_eq!(expected.len(), 8);
        for candidate in [
            reference.direct_plain().unwrap(),
            reference.direct().unwrap(),
        ] {
            assert_eq!(bits(&candidate), expected);
        }
    }

    // SPEC.md §20.5 – Planering av x87-stacken över nodgränser
    #[test]
    fn preserve_rounding_and_jump_targets() {
        let transfer = "    fld dword [edi+0]\n    fstp dword [edi+4]\n    fld dword [edi+4]\n";
        assert_eq!(
            schedule(transfer),
            "    fld dword [edi+0]\n    fst dword [edi+4]\n"
        );
        for prefix in ["    faddp st1, st0", "    fld dword [edi+0]\n.next:"] {
            let code = format!("{prefix}\n    fstp dword [edi+4]\n    fld dword [edi+4]\n");
            assert_eq!(schedule(&code), code);
        }
    }

    // SPEC.md §20.6 – Register mellan DSP-noder
    #[test]
    fn keep_live_index_and_branch_dependent_bases() {
        for code in [
            "    mov ecx, 1\n    fld dword [edi+ecx*4]\n    fstp dword [edi+ecx*4]\n",
            "    mov ecx, 1\n    inc dword [edi+ecx*4]\n    cmp eax, [edi+ecx*4]\n",
            "    lea edx, [edi+4]\n    fld dword [edx+4]\n.next:\n    ret\n",
        ] {
            assert_eq!(registers(code), code);
        }
        assert_eq!(
            registers("    lea edx, [edi+4]\n    fld dword [edx+4]\n    ret\n"),
            "    fld dword [edi+8]\n    ret\n"
        );
        assert_eq!(read(&[255], 1, true), Some(-1));
        assert_eq!(read(&[255], 1, false), Some(255));
        assert_eq!(read(&[255], 2, false), None);
    }

    // SPEC.md §20.8 – Ekvivalenta DSP-uttryck
    #[test]
    fn double_only_exact_factor_without_crossing_calls() {
        let instr = "    fmul dword [ebx+literal_0-vm_tmp]\n";
        let two = "literal_0: dd 0x40000000";
        assert_eq!(double(instr, two), "    fadd st0, st0\n");
        assert_eq!(double(instr, "literal_0: dd 0x40000001"), instr);
        let call = "    fld dword [ebx+literal_0-vm_tmp]\n    call random\n    fmulp st1, st0\n";
        assert_eq!(double(call, two), call);
    }
}
