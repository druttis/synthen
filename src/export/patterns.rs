use crate::project::Project;
use std::collections::HashMap;

pub(super) struct Patterns {
    pub(super) rows: usize,
    pub(super) sequences: Vec<Vec<usize>>,
    pub(super) notes: Vec<Vec<u8>>,
    pub(super) full: Vec<Vec<u8>>,
}

pub(super) fn pack(p: &Project, velocity: bool, tracks: &[usize]) -> Result<Patterns, String> {
    if p.sequence().is_empty() || p.tracks().is_empty() {
        return Err("Missing tracks or sequence".into());
    }
    let mut best = None;
    let mut best_bytes = u128::MAX;
    // Project rows are a power of two. Visit the longest candidate first
    // so equal sizes prefer fewer block boundaries.
    let mut rows = p.rows();
    while rows != 0 {
        let length = p
            .sequence()
            .len()
            .checked_mul(p.rows() / rows)
            .ok_or("Sequence too large")?;
        let refs = length
            .checked_mul(tracks.len())
            .ok_or("Too many references")?;
        if refs as u128 >= best_bytes {
            break; // Even one byte per reference already loses.
        }
        let patterns = candidate(p, velocity, rows, length, tracks)?;
        let count = patterns.notes.len() + patterns.full.len();
        let bytes = refs as u128 * super::width(count.saturating_sub(1)) as u128
            + rows as u128 * (count + patterns.full.len()) as u128;
        if bytes < best_bytes {
            best_bytes = bytes;
            best = Some(patterns);
        }
        rows /= 2;
    }
    best.ok_or_else(|| "No valid pattern length".into())
}

fn candidate(
    p: &Project,
    velocity: bool,
    rows: usize,
    length: usize,
    tracks: &[usize],
) -> Result<Patterns, String> {
    let mut sequences = Vec::with_capacity(tracks.len());
    let mut ids = HashMap::new();
    let mut bytes = Vec::with_capacity(rows * 2);
    for &track in tracks {
        let mut sequence = Vec::with_capacity(length);
        for &id in p.sequence() {
            let column = p
                .pattern(id)
                .and_then(|pat| pat.column(track))
                .ok_or("Invalid pattern column")?;
            for block in column.chunks_exact(rows) {
                bytes.clear();
                let full = velocity && block.iter().any(|cell| cell.velocity() != 0);
                for cell in block {
                    bytes.push(cell.code());
                    if full {
                        bytes.push(cell.velocity());
                    }
                }
                // Byte length distinguishes the two formats at a fixed row count.
                let index = if let Some(&known) = ids.get(&bytes) {
                    known
                } else {
                    let index = ids.len();
                    ids.insert(bytes.clone(), index);
                    index
                };
                sequence.push(index);
            }
        }
        sequences.push(sequence);
    }

    // Pool numbering follows first use in track order, independent of hash order.
    let mut blocks = vec![Vec::new(); ids.len()];
    for (bytes, index) in ids {
        blocks[index] = bytes;
    }
    let mut notes = Vec::new();
    let mut full = Vec::new();
    let mut remap = Vec::with_capacity(blocks.len());
    let full_base = blocks.iter().filter(|b| b.len() == rows).count();
    for block in blocks {
        if block.len() == rows {
            remap.push(notes.len());
            notes.push(block);
        } else {
            remap.push(full_base + full.len());
            full.push(block);
        }
    }
    for id in sequences.iter_mut().flatten() {
        *id = remap[*id];
    }
    Ok(Patterns {
        rows,
        sequences,
        notes,
        full,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cell::Cell,
        project::{MASTER, Track},
    };

    fn pack(p: &Project, velocity: bool) -> Result<Patterns, String> {
        super::pack(p, velocity, &(0..p.tracks().len()).collect::<Vec<_>>())
    }

    fn project(rows: usize, tracks: usize) -> Project {
        let mut p = Project::new(48000, 125, 4, rows).unwrap();
        let patch = p.add_patch("test");
        for _ in 0..tracks {
            p.add_track(Track {
                label: Default::default(),
                patch,
                destination: MASTER,
            })
            .unwrap();
        }
        p
    }

    // SPEC.md §2 – Två patternpooler vid export
    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn shared_blocks_and_velocity_remapping_preserve_track_order() {
        let mut p = project(1, 2);
        let a = p.add_pattern(Default::default());
        let b = p.add_pattern(Default::default());
        let unused = p.add_pattern(Default::default());
        *p.cell_mut(a, 0, 0).unwrap() = Cell::note(49, 64).unwrap();
        *p.cell_mut(a, 1, 0).unwrap() = Cell::OFF;
        *p.cell_mut(b, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
        *p.cell_mut(b, 1, 0).unwrap() = Cell::note(49, 64).unwrap();
        *p.cell_mut(unused, 0, 0).unwrap() = Cell::note(120, 1).unwrap();
        for id in [a, b, a] {
            p.append(id).unwrap();
        }
        let packed = pack(&p, true).unwrap();
        assert_eq!(packed.notes, [vec![49], vec![121]]);
        assert_eq!(packed.full, [vec![49, 64]]);
        assert_eq!(packed.sequences, [vec![2, 0, 2], vec![1, 2, 1]]);
        let stripped = pack(&p, false).unwrap();
        assert_eq!(stripped.notes, [vec![49], vec![121]]);
        assert!(stripped.full.is_empty());
        assert_eq!(stripped.sequences, [vec![0, 0, 0], vec![1, 0, 1]]);
        assert_eq!(p.pattern(a).unwrap().column(0).unwrap()[0].velocity(), 64);
    }

    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn sequence_cost_and_longest_tie_break_decide_block_size() {
        let mut p = project(8, 1);
        let a = p.add_pattern(Default::default());
        for row in [0, 2, 4, 6] {
            *p.cell_mut(a, 0, row).unwrap() = Cell::note(60, 0).unwrap();
        }
        p.append(a).unwrap();
        // 8 rows cost 9 bytes, 4 and 2 both cost 6, 1 costs 10.
        let packed = pack(&p, true).unwrap();
        assert_eq!(packed.rows, 4);
        assert_eq!(packed.notes, [vec![60, 0, 60, 0]]);
        assert_eq!(packed.sequences, [vec![0, 0]]);
    }

    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn reference_width_changes_the_optimal_block_length() {
        let mut p = project(2, 1);
        for i in 0..=256 {
            let a = p.add_pattern(Default::default());
            *p.cell_mut(a, 0, 0).unwrap() = Cell::note(1 + (i / 16) as u8, 0).unwrap();
            *p.cell_mut(a, 0, 1).unwrap() = Cell::note(1 + (i % 16) as u8, 0).unwrap();
            p.append(a).unwrap();
            p.append(a).unwrap();
            if i == 255 {
                let packed = pack(&p, true).unwrap();
                assert_eq!(packed.rows, 2);
                assert_eq!(packed.notes.len(), 256);
            }
        }
        // Adding a 257th pair forces word references only for the two-row option.
        let packed = pack(&p, true).unwrap();
        assert_eq!(packed.rows, 1);
        assert_eq!(packed.notes.len(), 17);
    }

    // SPEC.md §2 – Två patternpooler vid export
    // SPEC.md §7 – NASM-data för en låt
    #[test]
    fn velocity_only_song_keeps_full_strength_and_empty_rows_in_pairs() {
        let mut p = project(4, 1);
        let a = p.add_pattern(Default::default());
        *p.cell_mut(a, 0, 0).unwrap() = Cell::note(60, 127).unwrap();
        *p.cell_mut(a, 0, 1).unwrap() = Cell::note(61, 128).unwrap();
        *p.cell_mut(a, 0, 3).unwrap() = Cell::OFF;
        for _ in 0..4 {
            p.append(a).unwrap();
        }
        let packed = pack(&p, true).unwrap();
        assert_eq!(packed.full, [vec![60, 127, 61, 0, 0, 0, 121, 0]]);
        assert!(packed.notes.is_empty());
        assert_eq!(packed.sequences, [vec![0, 0, 0, 0]]);
    }
}
