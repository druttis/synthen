//! Split a sequence of already assigned one-byte instructions. No addresses
//! or slot IDs change in the stream restored by the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    Rows,
    Fields,
    Typed,
}

pub(super) struct Encoded {
    pub codes: Vec<u8>,
    pub widths: Vec<u8>,
    pub operands: Vec<u8>,
    pub alias: Option<(u8, u8)>,
}

impl Encoded {
    pub(super) fn new(records: &[(u8, &[u8])], layout: Layout) -> Option<Self> {
        let mut used = [false; 256];
        used[0] = true; // END is reserved, even in a prefix.
        let mut total = u32::try_from(records.len()).ok()?;
        for &(code, args) in records {
            let width = u8::try_from(args.len()).ok()?;
            if code == 0 && width != 0 {
                return None;
            }
            total = total.checked_add(u32::from(width))?;
            used[code as usize] = true;
            for &byte in args {
                used[byte as usize] = true;
            }
        }

        // One spare symbol permits two record sizes for a single opcode.
        // The inverse substitution must never match an operand byte.
        let mut widths = [None; 256];
        let mut codes = Vec::new();
        codes.try_reserve_exact(records.len()).ok()?;
        let mut alias = None;
        for &(code, args) in records {
            let width = args.len() as u8;
            let stored = if *widths[code as usize].get_or_insert(width) == width {
                code
            } else {
                if alias.is_none() {
                    alias = Some((used.iter().position(|&b| !b)? as u8, code));
                }
                let (spare, original) = alias?;
                if original != code || *widths[spare as usize].get_or_insert(width) != width {
                    return None;
                }
                spare
            };
            codes.push(stored);
        }
        let max = *codes.iter().max()? as usize;
        let widths = widths[..=max].iter().map(|w| w.unwrap_or(0)).collect();
        total.checked_add((max + 1) as u32)?; // Include the decoder's width table.
        let mut operands = Vec::new();
        operands
            .try_reserve_exact(total as usize - records.len())
            .ok()?;
        if layout == Layout::Rows {
            for &(_, args) in records {
                operands.extend_from_slice(args);
            }
        } else {
            let mut groups = vec![Vec::new(); if layout == Layout::Typed { max + 1 } else { 1 }];
            for (&code, &(_, args)) in codes.iter().zip(records) {
                if !args.is_empty() {
                    let group = if layout == Layout::Typed {
                        code as usize
                    } else {
                        0
                    };
                    groups[group].push(args);
                }
            }
            // Peel one column at a time, dropping exhausted rows immediately.
            // Each remaining visit emits one byte, even with ragged widths.
            for mut group in groups {
                while !group.is_empty() {
                    group.retain_mut(|args| {
                        operands.push(args[0]);
                        *args = &args[1..];
                        !args.is_empty()
                    });
                }
            }
        }
        let result = Self {
            codes,
            widths,
            operands,
            alias,
        };
        result.matches(records, layout).then_some(result)
    }

    // Independent inverse: count column lengths from stored codes alone,
    // then consume each column in the original instruction order.
    fn matches(&self, records: &[(u8, &[u8])], layout: Layout) -> bool {
        let mut base = [0; 256];
        let mut columns = 0;
        for (code, &width) in self.widths.iter().enumerate() {
            base[code] = columns;
            columns += width as usize;
        }
        let column = |code: u8, field: usize| match layout {
            Layout::Rows => 0,
            Layout::Fields => field,
            Layout::Typed => base[code as usize] + field,
        };
        let mut cursors = vec![0; columns];
        for &code in &self.codes {
            for field in 0..self.widths[code as usize] as usize {
                cursors[column(code, field)] += 1;
            }
        }
        let mut total = 0;
        for count in &mut cursors {
            let length = *count;
            *count = total;
            total += length;
        }
        if total != self.operands.len() || records.len() != self.codes.len() {
            return false;
        }
        for (&code, &(expected, args)) in self.codes.iter().zip(records) {
            let original = match self.alias {
                Some((alias, original)) if code == alias => original,
                _ => code,
            };
            if expected != original || args.len() != self.widths[code as usize] as usize {
                return false;
            }
            for (field, &arg) in args.iter().enumerate() {
                let cursor = &mut cursors[column(code, field)];
                if self.operands[*cursor] != arg {
                    return false;
                }
                *cursor += 1;
            }
        }
        true
    }
}

// SPEC.md §125 – Separata opkoder och operandkolumner
#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Layout; 3] = [Layout::Rows, Layout::Fields, Layout::Typed];

    #[test]
    fn ragged_rows_keep_marker_order_and_embedded_slot_ids() {
        let rows: &[(u8, &[u8])] = &[
            (3, &[11, 12]),
            (241, &[]),
            (1, &[21]),
            (0, &[]),
            (3, &[31, 32]),
            (2, &[41, 42, 43]),
            (0, &[]),
            (0, &[]),
        ];
        for (layout, expected) in [
            (Layout::Rows, [11, 12, 21, 31, 32, 41, 42, 43]),
            (Layout::Fields, [11, 21, 31, 41, 12, 32, 42, 43]),
            (Layout::Typed, [21, 41, 42, 43, 11, 31, 12, 32]),
        ] {
            let e = Encoded::new(rows, layout).unwrap();
            assert_eq!(e.codes, [3, 241, 1, 0, 3, 2, 0, 0]);
            assert_eq!(&e.widths[..4], &[0, 1, 3, 2]);
            assert_eq!(e.widths.len(), 242);
            assert!(e.widths[4..].iter().all(|&n| n == 0));
            assert_eq!(e.operands, expected);
            assert_eq!(e.alias, None);
        }
    }

    #[test]
    fn alias_avoids_even_later_operands_and_orders_by_stored_code() {
        let rows: &[(u8, &[u8])] = &[
            (4, &[1, 2]),
            (0, &[]),
            (4, &[3]),
            (2, &[4]),
            (0, &[]),
            (4, &[5, 6]),
            (4, &[8]),
            (255, &[]),
        ];
        for (layout, expected) in [
            (Layout::Rows, [1, 2, 3, 4, 5, 6, 8]),
            (Layout::Fields, [1, 3, 4, 5, 8, 2, 6]),
            (Layout::Typed, [4, 1, 5, 2, 6, 3, 8]),
        ] {
            let mut e = Encoded::new(rows, layout).unwrap();
            assert_eq!(e.alias, Some((7, 4)));
            assert_eq!(e.codes, [4, 0, 7, 2, 0, 4, 7, 255]);
            assert_eq!(e.widths.len(), 256);
            assert_eq!((e.widths[4], e.widths[7]), (2, 1));
            assert_eq!(e.operands, expected);
            e.operands.swap(0, 1);
            assert!(!e.matches(rows, layout));
            e.operands.swap(0, 1);
            e.alias = None;
            assert!(!e.matches(rows, layout));
        }
    }

    #[test]
    fn supports_empty_operands_and_the_full_byte_range() {
        let all: Vec<_> = (0..=u8::MAX).map(|id| (id, &[][..])).collect();
        let bytes: Vec<_> = (1..=u8::MAX).collect();
        for layout in ALL {
            let empty = Encoded::new(&all, layout).unwrap();
            assert_eq!(empty.widths, [0; 256]);
            assert!(empty.operands.is_empty());
            let wide = Encoded::new(&[(255, &bytes), (0, &[])], layout).unwrap();
            assert_eq!(wide.widths[255], 255);
            assert_eq!(wide.operands, bytes);
            let alternate = Encoded::new(&[(1, &[]), (1, &[2]), (0, &[])], layout).unwrap();
            assert_eq!(alternate.widths, [0, 0, 0, 1]);
            assert_eq!(alternate.alias, Some((3, 1)));
        }
    }

    #[test]
    fn invalid_or_ambiguous_streams_have_no_candidate() {
        let occupied: Vec<_> = (1..=u8::MAX).collect();
        for layout in ALL {
            assert!(Encoded::new(&[], layout).is_none());
            assert!(Encoded::new(&[(0, &[1])], layout).is_none());
            assert!(Encoded::new(&[(1, &[0; 256])], layout).is_none());
            assert!(Encoded::new(&[(1, &[]), (1, &[2]), (1, &[3, 4])], layout).is_none());
            assert!(Encoded::new(&[(1, &[]), (2, &[]), (1, &[3]), (2, &[4])], layout).is_none());
            assert!(Encoded::new(&[(1, &[]), (1, &occupied), (0, &[])], layout).is_none());
        }
    }
}
