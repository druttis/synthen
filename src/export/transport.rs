//! Song coordinates are independent of the exporter's pattern block size.
use super::Project;
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Clock {
    pub storage: String,
    pub entry: String,
    pub advance: String,
}

impl Clock {
    pub fn new(p: &Project, mask: u16) -> Self {
        let mut clock = Self::default();
        if mask == 0 {
            return clock;
        }
        let used = |i: u32| mask & (1u16 << i) != 0;
        let phase = used(11) || used(12);
        let sample = used(5) || used(10) || used(13);
        let position = used(6) || used(7) || used(8);
        let data = &mut clock.storage;
        data.push_str("\nsection .data\n");
        for (i, n) in [
            "ROWS_PER_BEAT".to_string(),
            p.sequence().len().to_string(),
            p.rows().to_string(),
            "SONG_ROWS".into(),
            "SONG_SAMPLES".into(),
        ]
        .iter()
        .enumerate()
        {
            if used(i as u32) || (i == 0 && used(12)) || (i == 2 && position) {
                writeln!(data, "transport_{i}: dd {n}").unwrap();
            }
        }
        if used(10) {
            data.push_str("clock_rate: dd SAMPLE_RATE\n");
        }
        if used(13) {
            data.push_str("clock_last: dd (SONG_SAMPLES-1) | (SONG_SAMPLES=1)\n");
        }
        if used(7) {
            data.push_str("clock_patterns:\n");
            let ids = p.sequence().iter().map(|id| id.index()).collect::<Vec<_>>();
            super::emit(data, 4, &ids);
        }
        data.push_str("section .bss\n");
        if used(9) {
            data.push_str("transport_9 equ seq_row\n");
        }
        for i in 5..14 {
            if i != 9 && (used(i) || i == 5 && sample) {
                writeln!(data, "transport_{i}: resd 1").unwrap();
            }
        }
        if phase {
            data.push_str("clock_length: resd 1\nclock_offset: resd 1\n");
        }
        if !sample && !phase && !position {
            return clock;
        }
        let entry = &mut clock.entry;
        entry.push_str(".transport_row:\n");
        if position {
            entry.push_str(
                "    mov eax, [seq_row]\n    xor edx, edx\n    div dword [transport_2]\n",
            );
            if used(6) {
                entry.push_str("    mov [transport_6], eax\n");
            }
            if used(8) {
                entry.push_str("    mov [transport_8], edx\n");
            }
            if used(7) {
                entry.push_str("    mov eax, [clock_patterns+eax*4]\n    mov [transport_7], eax\n");
            }
        }
        if phase {
            entry.push_str("    mov eax, SEQ_LEFT\n    mov [clock_length], eax\n    xor eax, eax\n    mov [clock_offset], eax\n");
        }
        entry.push_str(".sample:\n");
        if phase {
            entry.push_str("    fild dword [clock_offset]\n    fidiv dword [clock_length]\n    inc dword [clock_offset]\n");
            if used(12) {
                if used(11) {
                    entry.push_str("    fst dword [transport_11]\n");
                }
                entry.push_str("    fiadd dword [seq_row]\n    fidiv dword [transport_0]\n    fstp dword [transport_12]\n");
            } else {
                entry.push_str("    fstp dword [transport_11]\n");
            }
        }
        if used(11) && p.sample_at_row(1).unwrap_or_default() >= (1 << 24) {
            entry.push_str("    cmp dword [transport_11], 0x3f800000\n    jb .phase_ok\n    dec dword [transport_11]\n.phase_ok:\n");
        }
        for (i, denominator) in [(10, "clock_rate"), (13, "clock_last")] {
            if used(i) {
                writeln!(entry,"    fild dword [transport_5]\n    fidiv dword [{denominator}]\n    fstp dword [transport_{i}]").unwrap();
            }
        }
        if sample {
            clock.advance = "    inc dword [transport_5]\n    dec SEQ_LEFT\n".into();
        }
        clock
    }
}
