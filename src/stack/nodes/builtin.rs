use crate::{export::Precision, stack::math::round_f32};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Builtin {
    Mulp,
    Addp,
    Subp,
    Dup,
    Pop,
    Swap,
    Zero,
    One,
    Fld,
    Fsto,
    Fadd,
    Msto,
    Madd,
}

const SLOT: &str = "    movzx eax, byte [esi]\n    inc esi\n";
const FACTOR: &str = "    movzx ecx, byte [esi]\n    inc esi\n    fmul dword [edi+ecx*4]\n";
const ADD: &str = "    fadd dword [edi+eax*4]\n";
const STORE: &str = "    fstp dword [edi+eax*4]\n";

impl Builtin {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Mulp => "MULP",
            Self::Addp => "ADDP",
            Self::Subp => "SUBP",
            Self::Dup => "DUP",
            Self::Pop => "POP",
            Self::Swap => "SWAP",
            Self::Zero => "ZERO",
            Self::One => "ONE",
            Self::Fld => "FLD",
            Self::Fsto => "FSTO",
            Self::Fadd => "FADD",
            Self::Msto => "MSTO",
            Self::Madd => "MADD",
        }
    }

    pub(super) fn pair(self) -> Option<Self> {
        match self {
            Self::Fsto => Some(Self::Fadd),
            Self::Msto => Some(Self::Madd),
            _ => None,
        }
    }

    /// Both entries stay in one frozen block. The VM's rounding contract
    /// stays strict even in candidates with extended script arithmetic.
    pub(super) fn structured(self, block: &mut crate::export::asm::AsmBlock, add: Option<String>) {
        use crate::export::templates::Builder;
        if let Some(label) = add {
            block.inst("clc", []);
            block.db(0xb0);
            block.label(label);
            block.inst("stc", []);
            self.pair_tail(&mut Builder::new(block), Precision::Float32);
        } else {
            self.emit(&mut Builder::new(block), Precision::Float32);
        }
    }

    /// The STORE entry consumes STC as MOV AL's immediate. MOVZX replaces
    /// EAX, and INC preserves CF through both address reads.
    pub(super) fn emit_pair(
        self,
        out: &mut impl crate::export::templates::Sink,
        add_label: &str,
        precision: Precision,
    ) {
        debug_assert!(self.pair().is_some());
        writeln!(out, "    clc\n    db 0xb0\n{add_label}:\n    stc").unwrap();
        self.pair_tail(out, precision);
    }

    fn pair_tail(self, out: &mut impl crate::export::templates::Sink, precision: Precision) {
        out.push_str(SLOT);
        if self == Self::Msto {
            out.push_str(FACTOR);
        }
        out.push_str("    jnc .save\n");
        if self == Self::Msto {
            round_f32(out, precision);
        }
        out.push_str(ADD);
        out.push_str(".save:\n");
        out.push_str(STORE);
    }

    pub(super) fn emit(self, out: &mut impl crate::export::templates::Sink, precision: Precision) {
        use Builtin::*;
        match self {
            Mulp | Addp | Subp => {
                out.push_str(match self {
                    Mulp => "    fmulp st1, st0\n",
                    Addp => "    faddp st1, st0\n",
                    _ => "    fsubp st1, st0\n",
                });
                round_f32(out, precision);
            }
            Dup => out.push_str("    fld st0\n"),
            Pop => out.push_str("    fstp st0\n"),
            Swap => out.push_str("    fxch st1\n"),
            Zero => out.push_str("    fldz\n"),
            One => out.push_str("    fld1\n"),
            Fld => {
                out.push_str(SLOT);
                out.push_str("    fld dword [edi+eax*4]\n");
            }
            Fsto | Fadd | Msto | Madd => {
                // Destination first. The final store rounds the last operation.
                out.push_str(SLOT);
                if matches!(self, Msto | Madd) {
                    out.push_str(FACTOR);
                    if self == Madd {
                        round_f32(out, precision);
                    }
                }
                if matches!(self, Fadd | Madd) {
                    out.push_str(ADD);
                }
                out.push_str(STORE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Builtin::*, *};
    use Precision::{Extended, Float32};

    fn body(op: Builtin, precision: Precision) -> String {
        let mut text = String::new();
        op.emit(&mut text, precision);
        text
    }

    // SPEC.md §81.2 – Stack och minne, §35.2 – Stackkontrakt
    #[test]
    fn stack_order_and_float32_rounding() {
        for (op, ins) in [(Mulp, "fmulp"), (Addp, "faddp"), (Subp, "fsubp")] {
            let arithmetic = format!("    {ins} st1, st0\n");
            assert_eq!(body(op, Extended), arithmetic);
            assert_eq!(
                body(op, Float32),
                format!("{arithmetic}    fstp dword [ebx]\n    fld dword [ebx]\n")
            );
        }
        for (op, ins) in [
            (Dup, "fld st0"),
            (Pop, "fstp st0"),
            (Swap, "fxch st1"),
            (Zero, "fldz"),
            (One, "fld1"),
        ] {
            for precision in [Extended, Float32] {
                assert_eq!(body(op, precision).trim(), ins);
            }
        }
    }

    // SPEC.md §81.2 – Stack och minne, §81.3 – Verifiering
    #[test]
    fn destination_precedes_factor_and_only_intermediate_product_needs_rounding() {
        for precision in [Extended, Float32] {
            for op in [Fld, Fsto, Fadd, Msto, Madd] {
                let asm = body(op, precision);
                let multiply = matches!(op, Msto | Madd);
                assert!(asm.starts_with("    movzx eax, byte [esi]\n    inc esi\n"));
                assert_eq!(asm.matches("inc esi").count(), 1 + usize::from(multiply));
                if op == Fld {
                    assert!(asm.ends_with("    fld dword [edi+eax*4]\n"));
                    continue;
                }
                if multiply {
                    assert!(asm.contains("inc esi\n    movzx ecx, byte [esi]\n    inc esi\n    fmul dword [edi+ecx*4]\n"));
                }
                assert_eq!(
                    asm.contains("fstp dword [ebx]\n    fld dword [ebx]"),
                    op == Madd && precision == Float32
                );
                assert_eq!(
                    asm.contains("fadd dword [edi+eax*4]"),
                    matches!(op, Fadd | Madd)
                );
                assert!(asm.ends_with("    fstp dword [edi+eax*4]\n"));
            }
        }
    }

    // SPEC.md §81.3 – Verifiering
    #[test]
    #[ignore = "requires NASM"]
    fn compare_carry_entries_with_separate_store_and_add() {
        let dir = tempfile::tempdir().unwrap();
        let assemble = |asm: &str| {
            let source = dir.path().join("pair.asm");
            let bin = dir.path().join("pair.bin");
            std::fs::write(&source, format!("bits 32\n{asm}")).unwrap();
            assert!(
                std::process::Command::new("nasm")
                    .args(["-f", "bin", "-o"])
                    .arg(&bin)
                    .arg(source)
                    .status()
                    .unwrap()
                    .success()
            );
            std::fs::read(bin).unwrap()
        };
        for (store, add) in [(Fsto, Fadd), (Msto, Madd)] {
            for precision in [Float32, Extended] {
                let plain = body(store, precision);
                let sum = body(add, precision);
                let separate = assemble(&format!("{plain}ret\n{sum}ret\n"));
                // STORE consumes STC as the immediate of MOV AL,imm8. ADD
                // enters at STC. MOVZX replaces EAX and INC preserves CF.
                // Keep Float32's product round on the addition path only.
                let prefix = plain.strip_suffix(STORE).unwrap();
                let extra = sum
                    .strip_prefix(prefix)
                    .unwrap()
                    .strip_suffix(STORE)
                    .unwrap();
                let mut pair = String::new();
                store.emit_pair(&mut pair, "add_entry", precision);
                let shared = assemble(&format!("{pair}ret\n"));
                assert_eq!(&shared[..3], &[0xf8, 0xb0, 0xf9]);
                let start = 3 + assemble(prefix).len();
                assert_eq!(shared[start], 0x73); // JNC rel8
                let target = start + 2 + shared[start + 1] as usize;
                assert_eq!(shared[target..], assemble(&format!("{STORE}ret\n")));
                assert_eq!(
                    shared[start + 2..],
                    assemble(&format!("{extra}{STORE}ret\n"))
                );
                eprintln!(
                    "{} / {} {precision:?}: {} vs {} bytes",
                    store.name(),
                    add.name(),
                    separate.len(),
                    shared.len()
                );
            }
        }
    }
}
