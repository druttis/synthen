//! Experimental pattern representations. Rebuild random-access tables once per
//! render in fresh BSS, or read the split streams directly in the sequencer.
use super::{SongAsm, directive, emit, width};
use std::{collections::HashMap, fmt::Write};

const ENTRY: &str = "    mov edi, [esp + 108 + 32 + 4]";
const READ: &str = "    movzx edx, word [full_pattern_pool + ecx*2]";
const FULL: &str = "full_pattern_pool";

struct Pool<'a> {
    name: &'static str,
    original: &'a str,
    data: Vec<u8>,
}

fn pools(s: &str) -> Option<Vec<Pool<'_>>> {
    let get = |key| -> Option<usize> {
        let prefix = format!("%define {key} ");
        s.lines()
            .find_map(|line| line.strip_prefix(&prefix)?.parse().ok())
    };
    let rows = get("BLOCK_ROWS")?;
    let stride = get("PATTERN_BYTES")?;
    let ids = get("NUM_TRACKS")?.checked_mul(get("SEQUENCE_LENGTH")?)?;
    if ids == 0 || !matches!(stride, 1 | 2 | 4) || s.matches(ENTRY).count() != 1 {
        return None;
    }
    let mut result = vec![];
    for (name, bytes, size) in [
        ("sequences", ids.checked_mul(stride)?, stride),
        (
            "note_pattern_pool",
            rows.checked_mul(get("NUM_NOTE_PATTERNS")?)?,
            1,
        ),
        (
            FULL,
            rows.checked_mul(get("NUM_FULL_PATTERNS")?)?
                .checked_mul(2)?,
            1,
        ),
    ] {
        if bytes == 0 {
            continue;
        }
        // Never invalidate a literal shared with immutable data.
        if s.lines().any(|l| l.contains(" equ ") && l.contains(name)) {
            return None;
        }
        let header = format!("{name}:\n");
        let start = &s[s.find(&format!("\n{header}"))? + 1..];
        let mut len = header.len();
        let mut data = vec![];
        let prefix = format!("    {} ", directive(size));
        for row in start[len..].split_inclusive('\n') {
            let Some(values) = row.strip_prefix(&prefix) else {
                break;
            };
            for token in values.trim_end().split(", ") {
                let v: u32 = token.parse().ok()?;
                if width(v as usize) > size {
                    return None;
                }
                data.extend_from_slice(&v.to_le_bytes()[..size]);
            }
            len += row.len();
        }
        if data.len() != bytes {
            return None;
        }
        result.push(Pool {
            name,
            original: &start[..len],
            data,
        });
    }
    (result.len() > 1).then_some(result)
}

fn db(data: &[u8]) -> String {
    let mut out = String::new();
    emit(&mut out, 1, data);
    out
}

// Signed lengths: negative repeats one byte, positive copies a literal span.
fn runs(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let mut literal = 0;
    let mut i = 0;
    while i < raw.len() {
        let n = raw[i..]
            .iter()
            .take(128)
            .take_while(|&&v| v == raw[i])
            .count();
        if n >= 3 {
            out.extend([0u8.wrapping_sub(n as u8), raw[i]]);
            literal = 0;
            i += n;
        } else {
            if literal == 0 || out[literal - 1] == 127 {
                out.push(0);
                literal = out.len();
            }
            out[literal - 1] += 1;
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

struct Dictionary {
    size: usize,
    stride: usize,
    ids: Vec<u8>,
    data: Vec<u8>,
}

fn dictionary(raw: &[u8], size: usize) -> Option<Dictionary> {
    let mut map = HashMap::new();
    let mut data = vec![];
    let mut ids = vec![];
    let mut padded = raw.to_vec();
    padded.resize(raw.len().next_multiple_of(size), 0);
    for chunk in padded.chunks_exact(size) {
        ids.push(*map.entry(chunk).or_insert_with(|| {
            let id = data.len() / size;
            data.extend_from_slice(chunk);
            id
        }));
    }
    if map.len() == ids.len() {
        return None;
    }
    let stride = width(map.len() - 1);
    let mut packed = vec![];
    for id in ids {
        packed.extend_from_slice(&id.to_le_bytes()[..stride]);
    }
    Some(Dictionary {
        size,
        stride,
        ids: packed,
        data,
    })
}

fn predict(s: &str, pools: &[Pool<'_>], interval: bool) -> String {
    let mut source = s.to_owned();
    let mut code = String::new();
    for pool in &pools[1..] {
        let name = pool.name;
        if !interval && name != FULL {
            continue;
        }
        let (stride, unit) = if name == FULL { (2, "w") } else { (1, "b") };
        let mut encoded = pool.data.clone();
        let (mut last, mut delta) = (0, 0);
        // Modulo arithmetic includes empty cells and OFF. Repeated note
        // intervals have residual zero even when crossing block boundaries.
        for value in encoded
            .iter_mut()
            .skip(usize::from(!interval))
            .step_by(stride)
        {
            let step = value.wrapping_sub(last);
            last = *value;
            *value = step.wrapping_sub(delta);
            if interval {
                delta = step;
            }
        }
        let len = encoded.len();
        let data = db(&encoded);
        source = source.replace(
            pool.original,
            &format!("encoded_{name}:\n{data}section .bss\n{name}: resb {len}\nsection .data\n"),
        );
        let op = if interval {
            "    add bh, al\n    add bl, bh\n    mov al, bl"
        } else {
            "    add bl, ah\n    mov ah, bl"
        };
        writeln!(
            code,
            "    mov esi, encoded_{name}
    mov edi, {name}
    mov ecx, {}
    xor ebx, ebx
.decode_{name}:
    lods{unit}
{op}
    stos{unit}
    loop .decode_{name}",
            len / stride
        )
        .unwrap();
    }
    source.replace(ENTRY, &(code + ENTRY))
}

impl SongAsm {
    pub fn pattern_trials(&self) -> Vec<(&'static str, Self)> {
        let s = &self.source;
        let Some(pools) = pools(s) else { return vec![] };
        let mut variants = vec![];
        let mut add = |name, source| {
            variants.push((
                name,
                Self {
                    source,
                    voices: self.voices,
                    stolen: self.stolen,
                    dsp: 0..0,
                    facts: Default::default(),
                },
            ))
        };
        add("interval", predict(s, &pools, true));
        if let Some(full) = pools.iter().find(|p| p.name == FULL) {
            add("velocity", predict(s, &pools, false));
            if s.matches(READ).count() == 1 {
                let (notes, levels): (Vec<_>, Vec<_>) = full
                    .data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&[n, v]| (n, v))
                    .unzip();
                let split = format!(
                    "{FULL}:\n{}pattern_velocities:\n{}",
                    db(&notes),
                    db(&levels)
                );
                let read = "    movzx edx, byte [full_pattern_pool + ecx]
    mov dh, byte [pattern_velocities + ecx]";
                add(
                    "split",
                    s.replace(full.original, &split).replace(READ, read),
                );
            }
        }
        let mut raw = vec![];
        let mut reserve = String::from("section .bss\n");
        let mut stripped = s.clone();
        for pool in &pools {
            raw.extend_from_slice(&pool.data);
            writeln!(reserve, "{}: resb {}", pool.name, pool.data.len()).unwrap();
            if pool.name != "sequences" {
                stripped = stripped.replace(pool.original, "");
            }
        }
        let decode = |payload: String, code: &str, pad: usize| {
            let mut section = reserve.clone();
            if pad != 0 {
                writeln!(section, "    resb {pad}").unwrap();
            }
            section.push_str("section .data\n");
            section.push_str(&payload);
            stripped
                .replace(pools[0].original, &section)
                .replace(ENTRY, &format!("{code}\n{ENTRY}"))
        };
        add(
            "rle",
            decode(
                format!("packed_events:\n{}packed_end:\n", db(&runs(&raw))),
                "    mov esi, packed_events
    mov edi, sequences
.unpack:
    lodsb
    movzx ecx, al
    test al, al
    jns .verbatim
    neg cl
    lodsb
    rep stosb
    jmp .advance
.verbatim:
    rep movsb
.advance:
    cmp esi, packed_end
    jb .unpack",
                0,
            ),
        );
        if let Some(Dictionary {
            size,
            stride,
            ids,
            data,
        }) = [2, 4, 8, 16, 32, 64]
            .into_iter()
            .filter_map(|size| dictionary(&raw, size))
            .min_by_key(|d| d.ids.len() + d.data.len())
        {
            let read = match stride {
                1 => "movzx eax, byte",
                2 => "movzx eax, word",
                _ => "mov eax, dword",
            };
            add(
                "subsequence",
                decode(
                    format!("phrase_ids:\n{}phrase_data:\n{}", db(&ids), db(&data)),
                    &format!(
                        "    mov edx, phrase_ids
    mov edi, sequences
.phrase:
    {read} [edx]
    add edx, {stride}
    imul eax, eax, {size}
    lea esi, [phrase_data + eax]
    mov ecx, {size}
    rep movsb
    cmp edx, phrase_data
    jb .phrase"
                    ),
                    raw.len().next_multiple_of(size) - raw.len(),
                ),
            );
        }
        variants
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §20.4 – Pattern- och sekvensdata
    #[test]
    fn runs_roundtrip_long_literals_and_repeats() {
        let raw: Vec<u8> = (0..=255).chain([121; 258]).chain([0; 128]).collect();
        let data = runs(&raw);
        let mut bytes = data.iter().copied();
        let mut decoded = vec![];
        while let Some(tag) = bytes.next() {
            if tag < 128 {
                decoded.extend(bytes.by_ref().take(tag as usize));
            } else {
                decoded.extend(std::iter::repeat_n(
                    bytes.next().unwrap(),
                    256 - tag as usize,
                ));
            }
        }
        assert_eq!(decoded, raw);
    }

    // SPEC.md §20.4 – Pattern- och sekvensdata
    // SPEC.md §20.11 – Jämförelse, verifiering och urval
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn preserve_sequence_order_velocity_off_and_repeated_notes() {
        use crate::{
            cell::Cell,
            export,
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(1, 60, 1, 16).unwrap();
        let patch = p.add_patch("Signal");
        p.add_track(Track {
            label: Default::default(),
            patch,
            destination: MASTER,
        })
        .unwrap();
        let a = p.add_pattern(Default::default());
        let b = p.add_pattern(Default::default());
        for id in [b, a, b, a, b] {
            p.append(id).unwrap();
        }
        for (row, key, level) in [
            (0, 1, 1),
            (1, 1, 128),
            (2, 120, 1),
            (5, 30, 72),
            (6, 32, 70),
            (7, 34, 68),
        ] {
            *p.cell_mut(a, 0, row).unwrap() = Cell::note(key, level).unwrap();
        }
        *p.cell_mut(a, 0, 8).unwrap() = Cell::OFF;
        *p.cell_mut(b, 0, 15).unwrap() = Cell::note(49, 128).unwrap();
        let reference=export::compile(&p,|_,keep|{
            let mut g=Graph::default();
            g.add("nin n; vin v; gtin gate,t; audioout l,r; aout active; l=n*gate; r=v+t; active=gate;")?;
            Patch::compile_song_graph(g,1,&[],keep)
        }).unwrap();
        let bits = |s: &str| {
            crate::export::win32::render(s)
                .into_iter()
                .map(|f| f.map(f32::to_bits))
                .collect::<Vec<_>>()
        };
        let expected = bits(&reference.source);
        let alternatives = reference.pattern_trials();
        assert_eq!(alternatives.len(), 5);
        for (name, variant) in alternatives {
            assert_eq!(bits(&variant.source), expected, "{name}");
        }
    }
}
