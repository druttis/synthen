"""SPEC.md §23.1 – Import som nodgraf. Run with python -m unittest tools.test_import_4klang."""

import unittest

from tools.import_4klang import convert


# Synthetic macro data. A note continues into another pattern before release.
SOURCE = """%define SAMPLE_RATE 44100
%define MAX_INSTRUMENTS 1
%define MAX_VOICES 1
%define BPM 120
%define MAX_PATTERNS 3
%define PATTERN_SIZE_SHIFT 2
go4k_patterns
    db 0, 0, 0, 45
    db HLD, 0, 0, 0
go4k_patterns_end
Instrument0List db 0, 1, 1
GO4K_BEGIN_PARAMDEF(Instrument0)
    GO4K_ENV ATTAC(0),DECAY(48),SUSTAIN(64),RELEASE(64),GAIN(128)
    GO4K_FST AMOUNT(32),DEST(0*MAX_UNIT_SLOTS+2+FST_SET)
    GO4K_FLD VALUE(64)
    GO4K_FLD VALUE(12)
    GO4K_FOP OP(FOP_ADDP)
    GO4K_FOP OP(FOP_MULP)
    GO4K_PAN PANNING(96)
    GO4K_FOP OP(FOP_XCH)
    GO4K_OUT GAIN(64),AUXSEND(0)
GO4K_END_PARAMDEF
GO4K_BEGIN_PARAMDEF(Global)
    GO4K_ACC ACCTYPE(OUTPUT)
    GO4K_OUT GAIN(64),AUXSEND(0)
GO4K_END_PARAMDEF
"""


class ImportTest(unittest.TestCase):
    def test_hold_state_crosses_pattern_boundary_and_fx_is_routed(self):
        song = convert(SOURCE)
        project = song["project"]
        self.assertEqual(project["tracks"][0]["destination"], 0)
        self.assertEqual(project["lanes"], [{"patch": 1, "destination": None}])
        patterns = project["patterns"]
        rows = [patterns[i]["columns"][0] for i in project["sequence"]]
        self.assertEqual([cell["code"] for row in rows for cell in row],
                         [0, 0, 0, 45, 0, 121, 0, 0, 0, 0, 0, 0])

    def test_shared_types_and_feedback_with_swapped_stereo(self):
        patch = convert(SOURCE)["instruments"][0]
        nodes = patch["nodes"]
        self.assertEqual(nodes[2]["source"], nodes[3]["source"])
        self.assertEqual(nodes[2]["type_name"], nodes[3]["type_name"])
        self.assertNotEqual(nodes[2]["values"], nodes[3]["values"])
        wires = {(w["from"], w["output"], w["to"], w["input"]) for w in patch["wires"]}
        self.assertIn((0, 0, 1, 0), wires)
        self.assertIn((1, 0, 0, 0), wires)
        # PAN emits R,L. XCH makes OUT consume R first.
        self.assertIn((6, 0, 7, 0), wires)
        self.assertIn((6, 1, 7, 1), wires)
        self.assertEqual(len(nodes), 8)

    def test_invalid_operation_or_stack_is_not_silently_discarded(self):
        for bad in ("OP(FOP_UNKNOWN)", "OP(FOP_ADDP2)", "OP(FOP_XCH)"):
            with self.subTest(operation=bad), self.assertRaises(ValueError):
                convert(SOURCE.replace("OP(FOP_ADDP)", bad))

    def test_unbound_modulation_is_rejected(self):
        with self.assertRaises(ValueError):
            convert(SOURCE.replace("0*MAX_UNIT_SLOTS+2", "0*MAX_UNIT_SLOTS+9"))

    def test_pattern_expressions_and_unknown_indices_are_rejected(self):
        for invalid in ("0, 1, 2", "0, -1, 1", "0, 1+0, 1"):
            with self.subTest(order=invalid), self.assertRaises(ValueError):
                convert(SOURCE.replace("Instrument0List db 0, 1, 1",
                                       f"Instrument0List db {invalid}"))
