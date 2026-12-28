//! Array descriptors keep their ordinary offsets and widths when used by
//! the renderer. Only the data shipped in the executable is compacted.
use std::fmt::Write;

struct Layout {
    data: String,
    count: u32,
    kind: u8,
}

fn encode(rows: &str) -> Option<Layout> {
    let mut lines = rows.lines();
    let mut data = String::new();
    let mut count = 0u32;
    let mut kind = None;
    let mut next = 0;
    while let Some(row) = lines.next() {
        let (start, len) = row.trim().strip_prefix("dd ")?.split_once(", ")?;
        let start = start.parse::<u32>().ok()?;
        let len = len.parse::<u16>().ok()?;
        let tag = lines
            .next()?
            .trim()
            .strip_prefix("db ")?
            .parse::<u8>()
            .ok()?;
        if len == 0 || tag > 1 || *kind.get_or_insert(tag) != tag {
            return None;
        }
        if start != next {
            // Zero is reserved for a new base in words. The next length
            // follows immediately, even when the new base is itself zero.
            let base = u8::try_from(start).ok()?;
            writeln!(data, "    dw 0\n    db {base}").unwrap();
        }
        writeln!(data, "    dw {len}").unwrap();
        next = start.checked_add(u32::from(len))?;
        count = count.checked_add(1)?;
    }
    Some(Layout {
        data,
        count,
        kind: kind?,
    })
}

pub(super) fn arrays(source: &str) -> Option<String> {
    const CLEAR: &str = "    rep stosb";
    let (header, rest) = source.split_once("\narray_layout:\n")?;
    let (rows, rest) = rest.split_once("\npatches_data:\n")?;
    let (player, rest) = rest.split_once(CLEAR)?;
    let tail = rest.strip_suffix("section .bss\nsyn_bss_end:\n")?;
    let Layout { data, count, kind } = encode(rows)?;
    let bytes = count.checked_mul(9)?;
    // At entry DF is clear, and EAX is zero from clearing the BSS. Each
    // iteration leaves a zero high word in EAX, including after XCHG.
    // EDX retains the full 32-bit next offset even across 64K boundaries.
    Some(format!(
        "{header}
array_sizes:
{data}patches_data:
{player}{CLEAR}
    mov esi, array_sizes
    mov edi, array_layout
    mov ecx, {count}
    xor edx, edx
.next_array:
    lodsw
    test ax, ax
    jnz .array_length
    lodsb
    mov edx, eax
    lodsw
.array_length:
    xchg eax, edx
    stosd
    add eax, edx
    xchg eax, edx
    stosd
    mov al, {kind}
    stosb
    loop .next_array{tail}section .bss
array_layout: resb {bytes}
syn_bss_end:
"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §41.1 – Implicita arrayadresser
    #[test]
    fn discontinuities_reset_only_the_next_base() {
        for tag in [0, 1] {
            let rows = [(0, 65535), (65535, 2), (65537, 1), (255, 1), (0, 17)]
                .map(|(start, len)| format!("    dd {start}, {len}\n    db {tag}\n"))
                .concat();
            let layout = encode(&rows).unwrap();
            assert_eq!(layout.count, 5);
            assert_eq!(layout.kind, tag);
            assert_eq!(
                layout.data,
                "    dw 65535\n    dw 2\n    dw 1\n    dw 0\n    db 255\n    dw 1\n    dw 0\n    db 0\n    dw 17\n"
            );
        }
    }

    // SPEC.md §41.1 – Implicita arrayadresser
    #[test]
    fn unsupported_descriptors_do_not_create_trials() {
        for rows in [
            "",
            "dd 0, 0\ndb 0",
            "dd 0, 65536\ndb 1",
            "dd 256, 1\ndb 0",
            "dd 0, 1",
            "dd 0, 1\ndb 2",
            "dd 0, 1\ndb 0\ndd 1, 2\ndb 1",
        ] {
            assert!(encode(rows).is_none(), "{rows}");
        }
    }

    // SPEC.md §41.1 – Implicita arrayadresser, §41.3 – Kombination och verifiering
    #[cfg(windows)]
    #[test]
    #[ignore = "requires NASM, rust-lld and Windows SDK x86 libraries"]
    fn shared_arrays_restart_and_keep_typed_bounds() {
        use crate::{
            cell::Cell,
            export::{self, Precision, win32::render},
            project::{MASTER, Project, Track},
            stack::Patch,
            vm::Graph,
        };
        let mut p = Project::new(96, 60, 1, 16).unwrap();
        let voice = p.add_patch("Array bank");
        let effect = p.add_patch("Feedback");
        let lane = p.add_lane();
        p.configure_lane(lane, Some(effect), Some(MASTER)).unwrap();
        p.set_lane_return(lane.index(), Some(lane.index())).unwrap();
        for _ in 0..2 {
            p.add_track(Track {
                label: Default::default(),
                patch: voice,
                destination: lane,
            })
            .unwrap();
        }
        let pattern = p.add_pattern(Default::default());
        p.append(pattern).unwrap();
        for (row, track, note) in [(0, 0, 49), (1, 1, 51), (2, 0, 50)] {
            *p.cell_mut(pattern, track, row).unwrap() = Cell::note(note, 128).unwrap();
        }
        for (ty, read, write) in [("float", "b[i]", "x"), ("int", "float(b[i])", "int(x)")] {
            let build = |id, keep| {
                let mut graph = Graph::default();
                for len in if id == 0 { [3, 65535, 7] } else { [4, 6, 8] } {
                    let input = if id == 0 {
                        "nin n; x=n;"
                    } else {
                        "audioin a,c; lastfx u,v; x=a+u*0.125;"
                    };
                    graph.add(&format!(
                        "{ty} b[{len}]=1; float x; int i; audioout l,r;
                        {} l={read}; b[i]={write}; r=x; i+=1; if i==10 {{ i=-1; }}",
                        input
                    ))?;
                }
                Patch::compile_song_graph(graph, p.sample_rate(), &[], keep)
            };
            for precision in [Precision::Float32, Precision::Extended] {
                let song = export::compile_with_precision(&p, build, precision).unwrap();
                let expected = render(&song.source);
                assert!(expected.iter().any(|pair| pair[0] != pair[1]));
                let trials = song.dsp_variants(false, &false.into()).unwrap();
                assert!(trials.iter().any(|(name, _)| name == "dsp-arrays-native"));
                for (name, asm) in trials
                    .iter()
                    .filter(|(name, _)| name.starts_with("dsp-arrays-"))
                {
                    let actual = render(asm);
                    assert_eq!(actual.len(), expected.len());
                    for (i, (a, b)) in actual.iter().zip(&expected).enumerate() {
                        assert_eq!(
                            a.map(f32::to_bits),
                            b.map(f32::to_bits),
                            "{name} sample {i}"
                        );
                    }
                }
            }
        }
    }
}
