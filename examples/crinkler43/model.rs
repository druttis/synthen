//! Estimate a standalone section's ideal bit cost under Crinkler INSTANT.
//! Based on InstantModels4k, GetMaskList and ComputeHashBits in
//! runestubbe/Crinkler f74d964b, with /HASHSIZE:4 and no /SATURATE.

// Sorted stably by exponent. Mask bit 7 selects the most recent byte.
const MODELS: [(u8, u32); 11] = [
    (0x00, 0),
    (0x20, 0),
    (0x40, 1),
    (0x80, 2),
    (0xa0, 2),
    (0x60, 2),
    (0x90, 2),
    (0x51, 2),
    (0xc0, 3),
    (0xb0, 3),
    (0xff, 7),
];
const SLOTS: u32 = 2_097_143; // largest prime below 4 MiB / 2

// Each model consumes one zero and each weight increment one one.
// The remaining high bits of the padded stream seed each context hash.
const SEEDS: [u32; MODELS.len()] = {
    let mut stream = u32::MAX;
    let mut seeds = [0; MODELS.len()];
    let mut i = MODELS.len();
    while i > 0 {
        i -= 1;
        let (mask, weight) = MODELS[i];
        let position = i + weight as usize;
        stream &= !(1 << (31 - position));
        seeds[i] = ((stream << (position + 1)) & !255) | mask as u32;
    }
    seeds
};

const CRC32C: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut v = i as u32;
        let mut j = 0;
        while j < 8 {
            v = (v >> 1) ^ if v & 1 == 1 { 0x82f6_3b78 } else { 0 };
            j += 1;
        }
        table[i] = v;
        i += 1;
    }
    table
};

fn crc(state: u32, byte: u8) -> u32 {
    (state >> 8) ^ CRC32C[(state as u8 ^ byte) as usize]
}

/// Cold counters and zero history per call. Excludes the stream start bit,
/// integer coder rounding, termination and all EXE/linker overhead.
pub fn bits(bytes: &[u8]) -> f64 {
    let mut counters = vec![[0u8; 2]; SLOTS as usize];
    let mut history = [0u8; 8];
    let mut cost = 0.0;
    for &byte in bytes {
        // A leading one distinguishes prefixes with different bit lengths.
        let mut prefix = 1u8;
        for shift in (0..8).rev() {
            let bit = ((byte >> shift) & 1) as usize;
            let mut probs = [10u32; 2];
            let mut slots = [0; MODELS.len()];
            for (i, &(mut mask, weight)) in MODELS.iter().enumerate() {
                let mut hash = crc(SEEDS[i], prefix);
                while mask != 0 {
                    let index = mask.leading_zeros();
                    hash = crc(hash, history[index as usize]);
                    mask ^= 0x80 >> index;
                }
                let slot = (hash % SLOTS) as usize;
                slots[i] = slot;
                let [a, b] = counters[slot];
                let power = weight + if a == 0 || b == 0 { 2 } else { 0 };
                probs[0] += u32::from(a) << power;
                probs[1] += u32::from(b) << power;
            }
            cost += (f64::from(probs[0] + probs[1]) / f64::from(probs[bit])).log2();
            // Read every prediction before updating any shared collision slot.
            for slot in slots {
                let pair = &mut counters[slot];
                pair[bit] = pair[bit].wrapping_add(1);
                if pair[1 - bit] > 1 {
                    pair[1 - bit] >>= 1;
                }
            }
            prefix = (prefix << 1) | bit as u8;
        }
        history.rotate_right(1);
        history[0] = byte;
    }
    cost
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §43.3 – Kostnadsmodell
    #[test]
    fn second_zero_reuses_all_eleven_contexts() {
        // Every prefix is new on the first byte. On the second byte the
        // eleven one-sided predictors contribute 4 * (1+1+2+5*4+2*8+128).
        let expected = 8.0 + 8.0 * (692.0_f64 / 682.0).log2();
        assert_eq!(bits(&[0]), 8.0);
        assert!((bits(&[0, 0]) - expected).abs() < 1e-12);
    }

    // SPEC.md §43.3 – Kostnadsmodell
    #[test]
    fn estimates_are_independent_and_reward_repeatable_contexts() {
        let repeated = [0x55; 512];
        let varied: Vec<_> = (0..=255).cycle().take(512).collect();
        let first = bits(&repeated);
        assert_eq!(bits(&[]), 0.0);
        assert!(first > 0.0 && first < bits(&varied));
        assert_eq!(first, bits(&repeated));
    }
}
