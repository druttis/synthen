//! Share logical patch streams before assigning their wire opcodes.
use super::{BTreeMap, OpcodeOrder, Write, opcode, record};

pub(super) type Instructions = Vec<(usize, Vec<u8>)>;

#[derive(Default)]
pub(super) struct Streams(BTreeMap<Instructions, usize>);

impl Streams {
    pub fn intern(&mut self, stream: Instructions) -> usize {
        let next = self.0.len();
        *self.0.entry(stream).or_insert(next)
    }

    pub fn ordered(self) -> Vec<Instructions> {
        let mut streams = vec![vec![]; self.0.len()];
        for (stream, id) in self.0 {
            streams[id] = stream;
        }
        streams
    }

    pub fn mapping(&self, count: usize, order: OpcodeOrder) -> Mapping {
        let mut frequencies = vec![0usize; count];
        for stream in self.0.keys() {
            for &(id, _) in stream {
                frequencies[id] += 1;
            }
        }
        let mut logical: Vec<_> = (0..count).collect();
        // Stable ties retain the original opcode order in both directions.
        match order {
            OpcodeOrder::Original => {}
            OpcodeOrder::Descending => {
                logical.sort_by_key(|&id| std::cmp::Reverse(frequencies[id]))
            }
            OpcodeOrder::Ascending => logical.sort_by_key(|&id| frequencies[id]),
        }
        let mut ids = vec![0; count];
        for (encoded, &original) in logical.iter().enumerate() {
            ids[original] = encoded;
        }
        Mapping {
            logical,
            ids,
            frequencies,
        }
    }
}

pub(super) struct Mapping {
    // logical[wire opcode] selects the routine; ids[logical opcode] encodes it.
    logical: Vec<usize>,
    pub ids: Vec<usize>,
    frequencies: Vec<usize>,
}

impl Mapping {
    // Pin END before assigning escape widths, including the Global prefix.
    pub fn countdown(&mut self) {
        self.logical[1..].sort_by_key(|&id| std::cmp::Reverse(self.frequencies[id]));
        for (encoded, &original) in self.logical.iter().enumerate() {
            self.ids[original] = encoded;
        }
    }

    pub fn table(&self, entries: &[usize]) -> String {
        let mut asm = String::from("\nsection .text\nnode_table:\n");
        for &id in &self.logical {
            if id == 0 {
                asm.push_str("    dd node_end\n");
            } else if id > entries.len() {
                asm.push_str("    dd node_active\n");
            } else {
                writeln!(asm, "    dd node_{}", entries[id - 1]).unwrap();
            }
        }
        asm
    }

    pub fn encode(
        &self,
        instructions: &Instructions,
        aliases: &[String],
        render: bool,
    ) -> (Vec<u8>, String, usize) {
        let mut data = vec![];
        let mut lines = String::new();
        let mut prefix = 0;
        for (pos, (id, args)) in instructions.iter().enumerate() {
            let encoded = self.ids[*id];
            if render {
                record(&mut lines, &aliases[*id], encoded, args);
            }
            opcode(&mut data, encoded);
            data.extend(args);
            // Only a non-final END terminates a Global prefix.
            if *id == 0 && pos + 1 < instructions.len() {
                prefix = data.len();
            }
        }
        (data, lines, prefix)
    }

    pub fn report(&self, out: &mut String, bytes: usize) {
        out.push_str("; opcode-histogram:");
        for (id, frequency) in self.frequencies.iter().enumerate() {
            write!(out, " {id}={frequency}").unwrap();
        }
        writeln!(out, "\n; patch-bytes: {bytes}").unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §19.1 – Frekvensunderlag
    // SPEC.md §19.2 – Tilldelning och hopptabell
    #[test]
    fn count_only_unique_stored_instructions_and_break_ties_by_original_id() {
        let mut streams = Streams::default();
        let prefix = vec![
            (1, vec![0, 255]),
            (0, vec![]),
            (1, vec![255, 0]),
            (1, vec![0, 0]),
            (2, vec![]),
            (1, vec![255, 255]),
            (3, vec![0, 255]),
            (0, vec![]),
        ];
        assert_eq!(streams.intern(prefix.clone()), 0);
        assert_eq!(streams.intern(vec![(0, vec![])]), 1);
        assert_eq!(streams.intern(prefix), 0);
        let desc = streams.mapping(4, OpcodeOrder::Descending);
        assert_eq!(desc.frequencies, [3, 4, 1, 1]);
        assert_eq!(desc.ids, [1, 0, 2, 3]);
        assert_eq!(
            desc.table(&[4, 10]),
            "\nsection .text\nnode_table:\n    dd node_4\n    dd node_end\n    dd node_10\n    dd node_active\n"
        );
        let asc = streams.mapping(4, OpcodeOrder::Ascending);
        assert_eq!(asc.ids, [2, 3, 0, 1]);
        assert_eq!(
            asc.logical,
            streams.mapping(4, OpcodeOrder::Ascending).logical
        );
        assert_eq!(streams.mapping(4, OpcodeOrder::Original).ids, [0, 1, 2, 3]);
        assert_eq!(streams.ordered()[1], [(0, vec![])]);
    }

    // SPEC.md §19.3 – Verifiering
    #[test]
    fn extended_ids_round_trip_when_end_moves_across_the_escape_boundary() {
        for active in [false, true] {
            let count = 257 + usize::from(active);
            let mut code = vec![];
            for id in 1..=256 {
                for _ in 0..3 {
                    code.push((id, vec![255, 0]));
                }
                if id == 256 {
                    code.push((0, vec![]));
                }
            }
            // Move one instruction into Voice so that both stages have work.
            code.swap(767, 768);
            if active {
                code.push((257, vec![0, 255]));
            }
            code.push((0, vec![]));
            let mut streams = Streams::default();
            streams.intern(code.clone());
            let labels: Vec<_> = (0..count).map(|id| format!("OP_{id}")).collect();
            for order in [
                OpcodeOrder::Original,
                OpcodeOrder::Descending,
                OpcodeOrder::Ascending,
            ] {
                let map = streams.mapping(count, order);
                let (data, asm, prefix) = map.encode(&code, &labels, true);
                if matches!(order, OpcodeOrder::Descending) {
                    assert_eq!(map.ids[0], 256);
                    assert_eq!(map.ids[255], 254);
                    assert_eq!(map.ids[256], 255);
                    assert!(asm.contains("    db OP_255\n"));
                    assert!(asm.contains("    db 255\n    dd OP_256\n"));
                    assert!(asm.ends_with("    db 255\n    dd OP_0\n"));
                    assert_eq!(prefix, 767 * 3 + 2 * 4 + 5);
                }
                let mut pc = 0;
                for (id, args) in &code {
                    let mut op = usize::from(data[pc]);
                    pc += 1;
                    if op == 255 {
                        op = u32::from_le_bytes(data[pc..pc + 4].try_into().unwrap()) as usize;
                        assert!(op >= 255);
                        pc += 4;
                    }
                    assert_eq!(map.logical[op], *id);
                    assert_eq!(&data[pc..pc + args.len()], args);
                    pc += args.len();
                    if *id == 0 && pc < data.len() {
                        assert_eq!(pc, prefix);
                    }
                }
                assert_eq!(pc, data.len());
            }
        }
    }

    // SPEC.md §82.1 – Namn och ordning, §82.3 – Verifiering
    #[test]
    fn countdown_pins_end_before_sizing_global_and_voice_records() {
        let mut streams = Streams::default();
        let mut code = vec![(256, vec![255]), (254, vec![]), (0, vec![])];
        code.extend((1..=256).map(|id| (id, vec![])));
        code.extend([(256, vec![]), (0, vec![])]);
        streams.intern(code.clone());
        let mut map = streams.mapping(257, OpcodeOrder::Original);
        map.countdown();
        assert_eq!(map.ids[0], 0);
        assert_eq!(map.ids[256], 1);
        assert_eq!(map.ids[254], 2);
        assert_eq!(map.ids[255], 256);
        let names = (0..257).map(|id| format!("OP_{id}")).collect::<Vec<_>>();
        let (data, _, prefix) = map.encode(&code, &names, true);
        assert_eq!(&data[..prefix], &[1, 255, 2, 0]);
        assert!(data.ends_with(&[255, 0, 1, 0, 0, 1, 1, 0]));
    }
}
