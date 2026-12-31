//! Preserve the logical commands and their entry points until the code and
//! operand layouts have both been selected. No physical opcode lives here.
use super::{builtin::Builtin, streams::Instructions};
use crate::export::{
    asm::{AsmBlock, Policy},
    templates::emit,
};

pub(crate) struct Countdown {
    pub rows: Vec<Instructions>,
    pub names: Vec<String>,
    pub handlers: Vec<Handler>,
    pub fixed: usize,
    pub flags: AsmBlock,
    pub constants: AsmBlock,
    pub saved: usize,
    pub mirror: Option<usize>,
}

pub(crate) struct Handler {
    pub id: usize,
    pub shared: bool,
    pub block: AsmBlock,
}

impl Countdown {
    pub(super) fn new(
        rows: Vec<Instructions>,
        aliases: Vec<String>,
        bodies: Vec<AsmBlock>,
        fixed: &[Builtin],
        active: bool,
        flags: AsmBlock,
        constants: AsmBlock,
        precision: crate::export::Precision,
        mirror: Option<usize>,
    ) -> Self {
        let names: Vec<_> = aliases
            .into_iter()
            .enumerate()
            .map(|(i, alias)| {
                let prefix = if (1..=bodies.len()).contains(&i) {
                    "CODE_"
                } else {
                    "VMOP_"
                };
                format!("{prefix}{}", &alias[3..])
            })
            .collect();
        let mut handlers = Vec::new();
        if active {
            let id = names.len() - 1;
            let mut block = AsmBlock::new(Policy::Frozen);
            block.label(format!("{}_node", names[id]));
            emit(&mut block, ACTIVE);
            handlers.push(Handler {
                id,
                shared: false,
                block,
            });
        }
        let base = bodies.len() + 1;
        for (i, body) in bodies.into_iter().enumerate() {
            let id = i + 1;
            let mut block = AsmBlock::new(Policy::Full);
            block.label(format!("{}_node", names[id]));
            block.extend(body.nodes().iter().cloned());
            handlers.push(Handler {
                id,
                shared: false,
                block,
            });
        }
        for (i, &op) in fixed.iter().enumerate() {
            if fixed.iter().any(|store| store.pair() == Some(op)) {
                continue;
            }
            let id = base + i;
            let mut block = AsmBlock::new(Policy::Frozen);
            block.label(format!("{}_node", names[id]));
            let pair = op
                .pair()
                .and_then(|add| fixed.iter().position(|&o| o == add));
            op.structured(
                &mut block,
                pair.map(|offset| format!("{}_node", names[base + offset])),
                precision,
            );
            handlers.push(Handler {
                id,
                shared: pair.is_some(),
                block,
            });
        }
        Self {
            rows,
            names,
            handlers,
            fixed: fixed.len(),
            flags,
            constants,
            saved: 0,
            mirror,
        }
    }
}

const ACTIVE: &str = "    movzx ecx, byte [esi]
    inc esi
    inc ecx
    xor edx, edx
.collect:
    movzx eax, byte [esi]
    inc esi
    or edx, [edi + eax*4]
    loop .collect
    add edx, edx
    setnz cl
    mov [frame_active], ecx
";
