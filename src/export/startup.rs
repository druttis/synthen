//! Choose a startup layout before emitting any frozen player blocks.
pub(super) mod fills;
use super::{
    asm::{AsmBlock, AsmNode, Operand, Policy},
    countdown::Wire,
    templates::emit,
};
use crate::stack::nodes::Countdown;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mirror {
    #[default]
    Original,
    Reverse,
    Forward,
    Joined,
    JoinedWide,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum InitialValues {
    #[default]
    Standard,
    Direct,
    Table,
}
use InitialValues::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Plan {
    mode: Mirror,
    pub fills: InitialValues,
    pub scale: Option<usize>,
}

// Only the unpadded data emitted for the mirrored literal pool can be
// appended to patches_end. No other data, expressions or BSS declarations.
fn pool(vm: &Countdown) -> Option<&[AsmNode]> {
    let count = vm.mirror?;
    let [AsmNode::Section(name), AsmNode::Label(label), values @ ..] = vm.constants.nodes() else {
        return None;
    };
    if name != ".data"
        || label != "vm_literal_source"
        || !(1..=32).contains(&count)
        || values.len() != count
        || !values.iter().all(|n| bits(n).is_some())
    {
        return None;
    }
    Some(values)
}

fn bits(n: &AsmNode) -> Option<u32> {
    let AsmNode::Data { directive, values } = n else {
        return None;
    };
    let [Operand::Expression(hex)] = values.as_slice() else {
        return None;
    };
    (directive == "dd").then_some(())?;
    u32::from_str_radix(hex.strip_prefix("0x")?, 16).ok()
}

pub(super) fn adjacent_literals(vm: &Countdown) -> Option<AsmBlock> {
    let mut block = AsmBlock::new(Policy::Frozen);
    block.label("vm_literal_source");
    block.extend(pool(vm)?.iter().cloned());
    Some(block)
}

impl Plan {
    fn new(
        vm: &Countdown,
        wire: &Wire,
        mode: Mirror,
        fills: InitialValues,
        shared_scale: bool,
    ) -> Option<Self> {
        // Only ordinary, contiguous one-stream layouts. Variable x87
        // spill areas need separate size accounting and retain normal startup.
        if wire.decoder.is_some()
            || wire.width != 0
            || vm.flags.nodes().iter().any(|n| {
                matches!(n,AsmNode::Directive(d)
                if d.starts_with("%define EXPR_SPILLS ") || d.starts_with("%define USE_NTABLE "))
            })
        {
            return None;
        }
        if mode != Mirror::Original || shared_scale {
            let bytes = wire
                .sizes
                .iter()
                .try_fold(0usize, |sum, &(n, _)| sum.checked_add(n))?;
            if bytes == 0
                || bytes > u32::MAX as usize / 4
                || bytes != wire.stored_bytes
                || bytes != super::asm::data_size(&wire.data).ok()?
                || !matches!(wire.data.nodes(), [AsmNode::Label(start), .., AsmNode::Label(end)]
                    if start == "patches_data" && end == "patches_end")
                || !vm
                    .flags
                    .nodes()
                    .iter()
                    .any(|n| matches!(n,AsmNode::Directive(d) if d=="%define USE_NORMALIZED 1"))
            {
                return None;
            }
        }
        if matches!(mode, Mirror::Joined | Mirror::JoinedWide | Mirror::Forward) {
            pool(vm)?;
        }
        let scale = if shared_scale {
            Some(
                4 * pool(vm)?
                    .iter()
                    .position(|v| bits(v) == Some((1.0f32 / 128.).to_bits()))?,
            )
        } else {
            None
        };
        Some(Self { mode, fills, scale })
    }

    pub(super) fn packed(vm: &Countdown, wire: &Wire) -> Option<Self> {
        // The dword load compresses better than the shorter CBW sequence.
        for shared in [true, false] {
            if let Some(plan) = Self::new(vm, wire, Mirror::JoinedWide, Direct, shared) {
                return Some(plan);
            }
        }
        Self::new(vm, wire, Mirror::Original, Direct, false)
    }

    pub(super) fn joined(self) -> bool {
        matches!(self.mode, Mirror::Joined | Mirror::JoinedWide)
    }

    pub(super) fn custom_mirror(self) -> bool {
        self.mode != Mirror::Original
    }

    pub(super) fn copies_literals(self) -> bool {
        self.joined() || self.mode == Mirror::Forward
    }

    pub(super) fn emit(self, b: &mut AsmBlock, count: usize) {
        if self.mode == Mirror::Reverse {
            emit(
                b,
                "    xor eax, eax\n    mov edi, normalized\n    mov ecx, syn_bss_end - normalized\n    rep stosb\n    mov ecx, patches_end - patches_data\n.normalize:\n    movsx eax, byte [patches_data+ecx-1]\n    push eax\n    fild dword [esp]\n    pop eax\n    fmul dword [syn_scale]\n    fstp dword [normalized+ecx*4-4]\n    loop .normalize\n",
            );
            return;
        }
        // DF is clear. Both paths sign extend the source byte. SCASD
        // advances past the dword just written. LOOP ignores the flags.
        emit(
            b,
            "    mov edi, normalized\n    mov esi, patches_data\n    mov ecx, patches_end - patches_data\n.normalize:\n",
        );
        if self.mode == Mirror::JoinedWide {
            emit(
                b,
                "    movsx eax, byte [esi]\n    inc esi\n    push eax\n    fild dword [esp]\n",
            );
        } else {
            emit(b, "    lodsb\n    cbw\n    push eax\n    fild word [esp]\n");
        }
        emit(
            b,
            "    pop eax\n    fmul dword [syn_scale]\n    fstp dword [edi]\n    scasd\n    loop .normalize\n",
        );
        if !self.joined() {
            b.inst("mov", ["esi".into(), "vm_literal_source".into()]);
        }
        // EDI = literal_0, ECX = 0. Copy the entire pool and leave EDI
        // at vm_tmp. Clear the rest before resetting RNG and user state.
        b.inst("mov", ["cl".into(), Operand::Immediate(count as i64)]);
        emit(
            b,
            "    rep movsd\n    xor eax, eax\n    mov ecx, syn_bss_end - vm_tmp\n    rep stosb\n",
        );
    }
}

pub(super) fn trials(base: &Wire, vm: &Countdown) -> Vec<(&'static str, Wire)> {
    use Mirror::*;
    let mut trials = vec![("mixed", base.clone())];
    for (name, mode, fills, scale) in [
        ("direct", Original, Direct, false),
        ("table", Original, Table, false),
        ("reverse", Reverse, Standard, false),
        ("forward", Forward, Standard, false),
        ("joined", Joined, Standard, false),
        ("scale", Original, Standard, true),
        ("direct-scale", Original, Direct, true),
        ("reverse-direct", Reverse, Direct, false),
        ("reverse-scale", Reverse, Direct, true),
        ("forward-direct", Forward, Direct, false),
        ("forward-scale", Forward, Direct, true),
        ("joined-direct", Joined, Direct, false),
        ("joined-scale", Joined, Direct, true),
        ("joined-table", Joined, Table, false),
        ("wide", JoinedWide, Direct, true),
        ("wide-alone", JoinedWide, Direct, false),
    ] {
        if let Some(plan) = Plan::new(vm, base, mode, fills, scale) {
            let mut wire = base.clone();
            wire.startup = plan;
            trials.push((name, wire));
        }
    }
    trials
}

#[cfg(test)]
mod tests;
