"""SPEC.md §123 – Instruktionsanalys av Crinklers storleksrapport."""
import unittest
from pathlib import Path
from unittest.mock import patch
from dataclasses import replace
from fractions import Fraction

from tools.compare_crinkler import attribute, compare, family, group_code, totals
from tools.crinkler_report import Instruction, Report, Span


ASM = """%define CODE_4K_DLL 1
%define VMOP_FSTO 2
%define VMOP_END 0
patches_data:
patch_0:
    db CODE_4K_DLL
    db 6, 8
    db VMOP_FSTO+3
    db VMOP_END
patches_end:
"""


def fixture():
    # Uniform half-byte costs with a nonzero initial offset.
    raw = bytes.fromhex("90 C3 48 00 00 01 06 08 05 00 00")
    return Report(
        size=12, base=0x420000, precision=2, fill=[3 + 8*i for i in range(len(raw)+1)],
        code_size=5, data_size=6, bss_size=8, sections=[],
        public=[Span(0, 5, "_synthen_render"), Span(5, 6, "patches_data")],
        private=[Span(0, 1, "CODE_4K_DLL_node"), Span(1, 1, "CODE_4K_DLL_node.at2"),
                 Span(2, 1, "CODE_4K_DLL_skip"), Span(3, 2, "vm_down"),
                 Span(5, 0, "patches_data"), Span(5, 5, "patch_0"), Span(10, 1, "patches_end")],
        instructions=[Instruction(0, 1, "NOP"), Instruction(1, 1, "RET"),
                      Instruction(2, 1, "DEC EAX"), Instruction(3, 2, "ADD [EAX], AL")],
        raw=raw, options='/COMPMODE:FAST',
    )


class AttributionTest(unittest.TestCase):
    def test_different_link_settings_fail_before_output(self):
        with patch("tools.compare_crinkler.read_report",
                   side_effect=[fixture(), replace(fixture(), options="/COMPMODE:SLOW")]):
            with self.assertRaisesRegex(ValueError, "options differ"):
                compare(Path("."))

    def test_disjoint_code_data_and_operand_fields(self):
        rows = attribute(fixture(), ASM)
        groups = {g: (raw, cost) for g, _, raw, cost in totals(rows, lambda r: r.group)}
        self.assertEqual(groups, {
            "DSP DLL": (2, 1), "Dispatch": (1, Fraction(1, 2)), "Embedded": (2, 1),
            "Opcodes": (3, Fraction(3, 2)), "Operands": (2, 1), "Padding": (1, Fraction(1, 2)),
        })
        self.assertEqual([r.address - 0x420000 for r in rows], [0, 1, 2, 3, 5, 6, 8, 9, 10])
        self.assertEqual(rows[6].detail, "VMOP_FSTO")
        self.assertEqual(rows[5].detail, "CODE_4K_DLL")

    def test_mismatched_patch_or_instruction_is_rejected(self):
        for before, after in [
            ("6, 8", "6, 9"), ("db VMOP_END", "db 0, 0"),
            ("patch_0:", "patch_1:"), ("db 6, 8", "dw 2054"),
            ("VMOP_FSTO+3", "VMOP_FSTO+4"), ("patches_end:", ""),
        ]:
            with self.subTest(after=after), self.assertRaises(ValueError):
                attribute(fixture(), ASM.replace(before, after))
        report = fixture()
        with self.assertRaises(ValueError):
            attribute(replace(report, instructions=[Instruction(0, 5, "JMP foo")]), ASM)
        with self.assertRaises(ValueError):
            attribute(replace(report, instructions=report.instructions[1:]), ASM)

    def test_helpers_imports_and_padding_are_separate(self):
        for public, text, expected in [
            ("_go4kDLL_func@0", "RET", "DSP DLL"),
            ("_go4kDLL_func@0", "DB 0x0", "Padding"),
            ("_waveOutReset@4", "JMP [stub]", "Imports"),
            ("go4kVCO_pulse", "RET", "DSP VCO"),
            ("go4kWaveshaper", "RET", "DSP VCO"),
            ("_FloatRandomNumber@0", "RET", "DSP VCO"),
            ("go4kENVMap", "FCHS", "DSP ENV"),
            ("_Power@0", "FLD1", "Math"),
        ]:
            self.assertEqual(group_code(public, "local", text, False), expected)
        self.assertEqual(family("LEA EDX, [EDI+EDX*4]"), "Address calculation")
        self.assertEqual(family("FSTP [EDX]"), "x87 memory")
        self.assertEqual(family("FSTP ST1"), "x87 registers")
