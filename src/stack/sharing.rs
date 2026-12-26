//! Outline whole nodes only. Relative branches stay inside their original body;
//! slot operands change value but never width. Rust playback uses the inline code.
use super::{
    export::{LOAD_INT, Native},
    op,
};
use std::collections::BTreeMap;

pub(crate) const CALL: u8 = 43;
pub(crate) const RETURN: u8 = 44;

// Conservative allowance for two dispatch entries, handlers and remapped
// operands in LOAD, STORE, NEXT and the two array instructions.
const HANDLER_COST: usize = 160;

struct Site {
    patch: usize,
    start: usize,
    slots: Vec<u8>,
}

fn normalize(bytes: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut code = bytes.to_vec();
    let mut slots = Vec::new();
    let mut ids = BTreeMap::new();
    let mut pc = 0;
    while pc < code.len() {
        let opcode = code[pc];
        let operands = if opcode == LOAD_INT {
            1
        } else {
            op::describe(opcode).1
        };
        let array = matches!(opcode, op::INDEX | op::SET_INDEX);
        if array || matches!(opcode, op::LOAD | LOAD_INT | op::STORE | op::NEXT) {
            let slot = &mut code[pc + 1];
            let local = *ids.entry((array, *slot)).or_insert_with(|| {
                slots.push(*slot);
                slots.len() - 1
            });
            *slot = u8::try_from(local).ok()?;
        }
        pc += operands + 1;
    }
    // A one-byte count minus one allows all 256 slots.
    if slots.is_empty() {
        slots.push(0);
    }
    Some((code, slots))
}

pub(crate) struct Streams {
    pub patches: Vec<Vec<u8>>,
    pub routines: Vec<Vec<u8>>,
}

pub(crate) fn outline(patches: &[Native]) -> Result<Streams, String> {
    let mut groups = BTreeMap::<Vec<u8>, Vec<Site>>::new();
    for (patch, p) in patches.iter().enumerate() {
        for range in &p.bodies {
            if range.len() > 7
                && let Some((code, slots)) = normalize(&p.code[range.clone()])
            {
                groups.entry(code).or_default().push(Site {
                    patch,
                    start: range.start,
                    slots,
                });
            }
        }
    }
    let mut savings = 0;
    groups.retain(|code, sites| {
        let inline = code.len() * sites.len();
        let shared = code.len() + 1 + (6 + sites[0].slots.len()) * sites.len();
        savings += inline.saturating_sub(shared);
        inline > shared
    });
    let mut streams = Streams {
        patches: patches.iter().map(|p| p.code.clone()).collect(),
        routines: Vec::new(),
    };
    if savings <= HANDLER_COST {
        return Ok(streams);
    }

    let total = patches.iter().map(|p| p.code.len()).sum::<usize>() - savings;
    let mut offset = u32::try_from(total).map_err(|_| "Code too large")?;
    let mut calls = vec![Vec::new(); patches.len()];
    // Place routines after all patch streams. Work backwards from the end
    // so the offsets are known before replacing any call site.
    for (mut body, sites) in groups {
        let len = body.len();
        body.push(RETURN);
        offset -= body.len() as u32;
        streams.routines.push(body);
        for site in sites {
            calls[site.patch].push((site.start, len, offset, site.slots));
        }
    }
    streams.routines.reverse();
    for (code, mut replacements) in streams.patches.iter_mut().zip(calls) {
        if replacements.is_empty() {
            continue;
        }
        replacements.sort_unstable_by_key(|r| r.0);
        let original = std::mem::take(code);
        let mut cursor = 0;
        for (start, len, address, slots) in replacements {
            code.extend(&original[cursor..start]);
            code.push(CALL);
            code.extend(address.to_le_bytes());
            code.push((slots.len() - 1) as u8);
            code.extend(slots);
            cursor = start + len;
        }
        code.extend(&original[cursor..]);
    }
    Ok(streams)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §7 – Återanvändning av DSP-kod
    #[test]
    fn short_repeated_nodes_stay_inline() {
        let node = "float x; audioout l,r; x=x*0.75+random(); l=x; r=x;";
        let patch = crate::stack::Patch::compile(&[node, node], 48000).unwrap();
        let streams = outline(&[patch.native(&mut BTreeMap::new())]).unwrap();
        assert!(streams.routines.is_empty());
        assert_eq!(streams.patches[0], patch.bytes());
    }
}
