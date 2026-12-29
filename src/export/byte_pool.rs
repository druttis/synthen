//! Final packing pass on the emitted NASM, including any outlined LEAs.
use super::SongAsm;
use std::{collections::BTreeSet, fmt::Write};

impl SongAsm {
    /// Move exact signed n/128 words into the existing patch-byte mirror.
    /// Apply after outlining, since the address form changes here.
    pub fn byte_pool(&self) -> Option<Self> {
        self.pack_literals(false)
    }

    /// Keep EBX close to the scaled words instead of the remaining literals.
    pub fn byte_pool_bss(&self) -> Option<Self> {
        self.pack_literals(true)
    }

    fn pack_literals(&self, bss: bool) -> Option<Self> {
        // Indexed streams require all literals and vm_tmp in the same section.
        if self.source.contains("-vm_tmp+128)/4") {
            return None;
        }
        let mut bytes = Vec::new();
        let mut slots = BTreeSet::new();
        let mut labels = String::new();
        for line in self.source.lines() {
            if let Some((label, hex)) = line.split_once(": dd 0x")
                && label.starts_with("literal_")
                && let Some(byte) = crate::stack::normalized(u32::from_str_radix(hex, 16).ok()?)
            {
                slots.insert(label);
                writeln!(labels, "{label}: resd 1").unwrap();
                bytes.push(byte);
            }
        }
        if bytes.is_empty() {
            return None;
        }

        let mut source = String::new();
        let random = self.source.contains("%define USE_RANDOM 1\n");
        if bss && random {
            source.push_str("%define RNG_BSS 1\n");
        }
        for flag in ["USE_SCALE", "USE_NORMALIZED"] {
            let define = format!("%define {flag} 1\n");
            if !self.source.contains(&define) {
                source.push_str(&define);
            }
        }
        for line in self.source.lines() {
            if bss
                && matches!(
                    line,
                    "vm_tmp: dq 0" | "    dd 0, 0x38000000 ; RNG state and scale"
                )
            {
                continue;
            }
            if line == "    resd patches_end - patches_data" {
                // Emit BSS labels for the relocated table.
                source.push_str("    resd literal_bytes - patches_data\n");
                source.push_str(&labels);
                if bss {
                    writeln!(source, "vm_tmp: resq {}", if random { 2 } else { 1 }).unwrap();
                }
                continue;
            }
            if line == "patches_end:" {
                source.push_str("literal_bytes:\n");
                super::emit(&mut source, 1, &bytes);
            }
            if let Some((label, _)) = line.split_once(": dd 0x")
                && slots.contains(label)
            {
                continue;
            }
            // NASM can only resolve a short EBX displacement within one section.
            if let Some((prefix, rest)) = line.split_once("[ebx+")
                && let Some((label, suffix)) = rest.split_once("-vm_tmp]")
                && label.starts_with("literal_")
                && slots.contains(label) != bss
            {
                writeln!(source, "{prefix}[{label}]{suffix}").unwrap();
                continue;
            }
            writeln!(source, "{line}").unwrap();
        }
        Some(Self {
            source,
            voices: self.voices,
            stolen: self.stolen,
            dsp: 0..0,
            facts: Default::default(),
        })
    }
}

// SPEC.md §15 – Normaliserade konstanter vid packning
#[test]
fn byte_pool_is_bit_exact_and_preserves_other_words() {
    let mut song = SongAsm {
        source: "patches_data:\npatches_end:\nliteral_0: dd 0x80000000\nliteral_1: dd 0x3f800000\nliteral_2: dd 0x3eaaaaab\n".into(),
        voices: 1, stolen: false, dsp: 0..0,
        facts: Default::default(),
    };
    assert!(song.byte_pool().is_none());
    song.source.push_str("literal_3: dd 0xbf800000\nliteral_4: dd 0x3f7e0000\nliteral_5: dd 0x00000000\n    lea eax, [ebx+literal_3-vm_tmp]\n    fild dword [ebx+literal_5-vm_tmp]\n");
    let packed = song.byte_pool().unwrap();
    assert!(packed.source.contains("db 128, 127, 0\npatches_end:"));
    assert!(packed.source.contains("lea eax, [literal_3]"));
    assert!(packed.source.contains("fild dword [literal_5]"));
    assert!(packed.byte_pool().is_none());
}
