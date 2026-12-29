"""SPEC.md §23.1 – Import som nodgraf. Run with python -m unittest tools.test_import_4klang."""

import re
import unittest
from collections import defaultdict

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


def shared_routines():
    """Two instruments and FX using different modes of the same operations."""
    header = SOURCE.split("GO4K_BEGIN_PARAMDEF")[0].replace(
        "MAX_INSTRUMENTS 1", "MAX_INSTRUMENTS 2")
    return header + """Instrument1List db 1, 0, 1
GO4K_BEGIN_PARAMDEF(Instrument0)
    GO4K_ENV ATTAC(0),DECAY(48),SUSTAIN(64),RELEASE(64),GAIN(128)
    GO4K_FST AMOUNT(32),DEST(0*MAX_UNIT_SLOTS+2+FST_SET)
    GO4K_FST AMOUNT(32),DEST(3*MAX_UNIT_SLOTS+1+FST_SET)
    GO4K_VCO TRANSPOSE(64),DETUNE(64),PHASE(0),GATES(0),COLOR(70),SHAPE(64),GAIN(90),FLAGS(SINE)
    GO4K_FOP OP(FOP_MULP)
    GO4K_ENV ATTAC(0),DECAY(48),SUSTAIN(64),RELEASE(103),GAIN(128)
    GO4K_FST AMOUNT(32),DEST(3*MAX_UNIT_SLOTS+5+FST_SET+FST_POP)
    GO4K_VCO TRANSPOSE(64),DETUNE(64),PHASE(0),GATES(0),COLOR(70),SHAPE(64),GAIN(90),FLAGS(NOISE)
    GO4K_FOP OP(FOP_ADDP)
    GO4K_FLD VALUE(12)
    GO4K_FOP OP(FOP_ADDP)
    GO4K_FOP OP(FOP_LOADNOTE)
    GO4K_FOP OP(FOP_ADDP)
    GO4K_VCF FREQUENCY(77),RESONANCE(39),VCFTYPE(LOWPASS)
    GO4K_DLL PREGAIN(12),DRY(48),FEEDBACK(27),DAMP(80),FREQUENCY(0),DEPTH(0),DELAY(10),COUNT(1)
    GO4K_PAN PANNING(16)
    GO4K_FOP OP(FOP_XCH)
    GO4K_OUT GAIN(64),AUXSEND(0)
GO4K_END_PARAMDEF
GO4K_BEGIN_PARAMDEF(Instrument1)
    GO4K_ENV ATTAC(0),DECAY(48),SUSTAIN(64),RELEASE(64),GAIN(128)
    GO4K_FSTG AMOUNT(75),DEST((0*go4k_instrument.size*MAX_VOICES/4)+(0*MAX_UNIT_SLOTS+4)+(go4k_instrument.workspace/4)+FST_SET)
    GO4K_VCO TRANSPOSE(64),DETUNE(64),PHASE(0),GATES(0),COLOR(70),SHAPE(64),GAIN(90),FLAGS(PULSE)
    GO4K_FOP OP(FOP_MULP)
    GO4K_VCO TRANSPOSE(64),DETUNE(64),PHASE(0),GATES(0),COLOR(70),SHAPE(64),GAIN(90),FLAGS(TRISAW)
    GO4K_FOP OP(FOP_ADDP)
    GO4K_VCF FREQUENCY(77),RESONANCE(39),VCFTYPE(PEAK)
    GO4K_DLL PREGAIN(12),DRY(48),FEEDBACK(27),DAMP(80),FREQUENCY(0),DEPTH(0),DELAY(1),COUNT(8)
    GO4K_PAN PANNING(120)
    GO4K_OUT GAIN(64),AUXSEND(0)
GO4K_END_PARAMDEF
GO4K_BEGIN_PARAMDEF(Global)
    GO4K_ACC ACCTYPE(AUX)
    GO4K_VCF FREQUENCY(77),RESONANCE(39),VCFTYPE(HIGHPASS)
    GO4K_DLL PREGAIN(12),DRY(48),FEEDBACK(27),DAMP(80),FREQUENCY(0),DEPTH(0),DELAY(2),COUNT(8)
    GO4K_FOP OP(FOP_XCH)
    GO4K_VCF FREQUENCY(77),RESONANCE(39),VCFTYPE(BANDPASS)
    GO4K_ACC ACCTYPE(OUTPUT)
    GO4K_FOP OP(FOP_ADDP2)
    GO4K_OUT GAIN(64),AUXSEND(0)
GO4K_END_PARAMDEF
_go4k_delay_times
""" + "".join(f"    dw {n}\n" for n in [0, *range(401, 410), 50001])


def fx_oscillator():
    # Replace the stereo AUX source with two mono sources. FLD has only one output.
    return shared_routines().replace("GO4K_ACC ACCTYPE(AUX)", """GO4K_FLD VALUE(64)
    GO4K_VCO TRANSPOSE(64),DETUNE(64),PHASE(0),GATES(0),COLOR(70),SHAPE(64),GAIN(90),FLAGS(SINE)""")


class ImportTest(unittest.TestCase):
    # SPEC.md §48.1 – Delade definitioner
    # SPEC.md §29 – Delade noddefinitioner och Make Unique
    def test_one_definition_per_routine_across_instruments_and_fx(self):
        source = shared_routines()
        patches = convert(source)["instruments"]
        routines = defaultdict(list)
        blocks = source.split("GO4K_BEGIN_PARAMDEF")[1:]
        for patch, block in zip(patches, blocks, strict=True):
            ops = re.findall(r"^\s+GO4K_(\w+) ", block.replace("GO4K_FOP OP(FOP_XCH)", ""), re.M)
            for op, node in zip(ops, patch["nodes"], strict=True):
                routines[op].append(node)
        self.assertEqual(len(routines), 11)
        self.assertEqual(len({nodes[0]["type_name"] for nodes in routines.values()}), 11)
        for op, nodes in routines.items():
            with self.subTest(op=op):
                self.assertEqual(len({(n.get("type_id"), n["type_name"], n["source"])
                                      for n in nodes}), 1)
                self.assertEqual(len({len(n["values"]) for n in nodes}), 1)
                self.assertEqual(len({id(n["values"]) for n in nodes}), len(nodes))
        # Identical knob settings must not erase the mode or modulation timing.
        for op, modes in {"VCO": 4, "VCF": 4, "FOP": 4, "FST": 3,
                          "ENV": 3, "OUT": 2, "ACC": 2}.items():
            with self.subTest(op=op):
                self.assertEqual(len({tuple(n["values"]) for n in routines[op]}), modes)

    # SPEC.md §48.2 – Delay och ljud
    def test_dll_uses_count_and_exact_sample_lengths_from_each_start_index(self):
        patches = convert(shared_routines())["instruments"]
        nodes = [n for p in patches for n in p["nodes"] if n["type_name"] == "4K DLL"]
        self.assertEqual(len(nodes), 3)
        self.assertRegex(nodes[0]["source"], r"\bfor\s+")
        for node, taps in zip(nodes, [[50001], range(401, 409), range(402, 410)], strict=True):
            self.assertIn(len(taps), node["values"])
            self.assertEqual([v for v in node["values"] if v > 128], list(taps))

    # SPEC.md §48.1 – Delade definitioner
    def test_fx_vco_without_envelope_never_reads_an_invalid_output(self):
        voice, _, fx = convert(fx_oscillator())["instruments"]
        oscillator = next(n for n in voice["nodes"] if n["type_name"] == "4K VCO")
        self.assertEqual(fx["nodes"][1]["source"], oscillator["source"])
        self.assertFalse(any(w["to"] == 1 for w in fx["wires"]))
        self.assertTrue(any(w["from"] == 1 for w in fx["wires"]))

    # SPEC.md §48.2 – Delay och ljud
    # SPEC.md §7 – Normaliserade parametrar
    def test_uneven_delay_lengths_fit_unsigned_word_controls(self):
        for long_tap in (10000, 65535):
            with self.subTest(samples=long_tap):
                source = shared_routines().replace("dw 405", f"dw {long_tap}")
                patches = convert(source)["instruments"]
                dlls = [n for p in patches for n in p["nodes"] if n["type_name"] == "4K DLL"]
                self.assertEqual(len({n["source"] for n in dlls}), 1)
                for node, start in zip(dlls[1:], (401, 402), strict=True):
                    lengths = [long_tap if n == 405 else n for n in range(start, start + 8)]
                    self.assertEqual([v for v in node["values"] if v > 128], lengths)
                    bounds = re.findall(r'param \w+ "[^"]+" \[\d+,\s*(\d+)\]', node["source"])
                    self.assertLessEqual(max(map(int, bounds)), 65535)

    # SPEC.md §48.2 – Delay och ljud
    def test_invalid_taps_are_rejected_before_publication(self):
        for invalid in ("DELAY(0),COUNT(8)", "DELAY(4),COUNT(8)", "DELAY(1),COUNT(3)"):
            with self.subTest(delay=invalid), self.assertRaises(ValueError):
                convert(shared_routines().replace("DELAY(1),COUNT(8)", invalid))
        with self.assertRaises(ValueError):
            convert(shared_routines().replace("dw 50001", "dw 65536"))

    # SPEC.md §48.2 – Delay och ljud
    def test_unknown_modes_do_not_become_default_settings(self):
        for field in ("FLAGS(SINE)", "VCFTYPE(PEAK)", "ACCTYPE(AUX)"):
            unknown = field.split("(")[0] + "(UNKNOWN)"
            with self.subTest(field=field), self.assertRaises(ValueError):
                convert(shared_routines().replace(field, unknown))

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
