"""SPEC.md §23.1 – Import som nodgraf. Run with python -m unittest tools.test_import_4klang."""

import json
import os
import re
import struct
import subprocess
import tempfile
from pathlib import Path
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


def stereo_noise():
    """Two draws per sample, right then left. Release finishes in one sample."""
    noise = ("    GO4K_VCO TRANSPOSE(64),DETUNE(64),PHASE(0),GATES(0),"
             "COLOR(64),SHAPE(64),GAIN(128),FLAGS(NOISE)\n")
    header = SOURCE.split("GO4K_BEGIN_PARAMDEF")[0].replace("0, 0, 0, 45", "45, 0, 0, 0")
    return header + """GO4K_BEGIN_PARAMDEF(Instrument0)
    GO4K_ENV ATTAC(0),DECAY(0),SUSTAIN(128),RELEASE(0),GAIN(128)
    GO4K_FST AMOUNT(64),DEST(0*MAX_UNIT_SLOTS+2+FST_SET+FST_POP)
""" + noise * 2 + """    GO4K_OUT GAIN(128),AUXSEND(0)
GO4K_END_PARAMDEF
GO4K_BEGIN_PARAMDEF(Global)
    GO4K_ACC ACCTYPE(OUTPUT)
    GO4K_OUT GAIN(128),AUXSEND(0)
GO4K_END_PARAMDEF
"""


# SPEC.md §49.4 – Närmare originalets rutiner
@unittest.skipUnless(os.environ.get("SYNTHEN_TEST_EXE"), "requires Win32 export tools")
class RenderTest(unittest.TestCase):
    def render(self, source):
        harness = Path(__file__).with_name("render-pcm.ps1").resolve()
        with tempfile.TemporaryDirectory() as work:
            song, asm, raw = (Path(work) / ("test." + ext) for ext in ("json", "asm", "pcm"))
            song.write_text(json.dumps(convert(source)), encoding="utf-8")
            subprocess.run([os.environ["SYNTHEN_TEST_EXE"], "--export-asm", song, asm], check=True)
            subprocess.run(["powershell.exe", "-NoProfile", "-File", harness, asm, raw], check=True)
            return raw.read_bytes()

    def test_shared_noise_seed_stereo_order_and_last_release_sample(self):
        raw = self.render(stereo_noise())
        seed = 1

        def draw():
            nonlocal seed
            seed = (seed * 16007) & 0xffffffff
            return (seed if seed < 2**31 else seed - 2**32) / -2147483648

        # 44100 / 8 frames in a row, then a one-sample release.
        for i in range(5513):
            right, left = draw(), draw()
            self.assertEqual(raw[i*8:i*8+8], struct.pack("<ff", left, right), i)
        self.assertFalse(any(raw[5513*8:]))

    def test_loadnote_and_filter_bypass_follow_main_envelope(self):
        src = re.sub(r"(    GO4K_VCO [^\n]+\n){2}", """    GO4K_FLD VALUE(96)
    GO4K_VCF FREQUENCY(0),RESONANCE(0),VCFTYPE(LOWPASS)
    GO4K_FOP OP(FOP_LOADNOTE)
""", stereo_noise())
        raw = self.render(src)
        self.assertEqual(raw[:5513*8], struct.pack("<ff", 45 / 128, 0) * 5513)
        self.assertEqual(raw[5513*8:], struct.pack("<ff", 0, 0.5) * (66150 - 5513))

    # SPEC.md §49.1 – Konstantarrayer i Project DSP, §49.2 – 4K DLL
    def test_delay_impulses_use_unsigned_words_and_shared_taps(self):
        src = stereo_noise().replace("SUSTAIN(128)", "SUSTAIN(0)")
        src = src[:src.index("    GO4K_FST")] + """    GO4K_DLL PREGAIN(128),DRY(0),FEEDBACK(0),DAMP(0),FREQUENCY(0),DEPTH(0),DELAY(1),COUNT(8)
    GO4K_PAN PANNING(0)
""" + src[src.index("    GO4K_OUT"):] + "_go4k_delay_times\n    dw 0,32768,2,4,6,8,10,12,14\n"
        for count in (1, 8):
            with self.subTest(count=count):
                raw = self.render(src.replace("COUNT(8)", f"COUNT({count})"))
                self.assertEqual(struct.unpack_from("<ff", raw, 2*8), (float(count == 8), 0))
                left, right = struct.unpack_from("<ff", raw, 32768*8)
                self.assertAlmostEqual(left, 1)
                self.assertEqual(right, 0)
                self.assertAlmostEqual(struct.unpack_from("<f", raw, 32769*8)[0], -1/256)

    def test_release_interrupts_attack_or_decay(self):
        src = stereo_noise().replace("SUSTAIN(128),RELEASE(0)", "SUSTAIN(0),RELEASE(64)")
        src = src[:src.index("    GO4K_FST")] + "    GO4K_FLD VALUE(64)\n" + src[src.index("    GO4K_OUT"):]
        # 80/128 maps to 2^-15 per sample. Release at 64/128 subtracts 2^-12.
        for phase, level in (("ATTAC", 5512 / 32768), ("DECAY", 1 - 5511 / 32768)):
            with self.subTest(phase=phase):
                raw = self.render(src.replace(f"{phase}(0)", f"{phase}(80)"))
                self.assertEqual(struct.unpack_from("<ff", raw, 5511*8), (0, level))
                self.assertEqual(struct.unpack_from("<ff", raw, 5512*8), (0, level - 1/4096))
                self.assertFalse(any(raw[(5512 + 4096)*8:]))

    def test_sustain_and_master_clip(self):
        src = stereo_noise().replace("SUSTAIN(128)", "SUSTAIN(64)")
        src = src[:src.index("    GO4K_FST")] + """    GO4K_FLD VALUE(128)
    GO4K_FLD VALUE(128)
    GO4K_FOP OP(FOP_ADDP)
""" + src[src.index("    GO4K_OUT"):]
        raw = self.render(src)
        self.assertEqual(struct.unpack_from("<ff", raw), (1, 1))
        self.assertEqual(struct.unpack_from("<ff", raw, 8), (1, 0.5))
        self.assertEqual(struct.unpack_from("<ff", raw, 5511*8), (1, 0.5))
        self.assertEqual(struct.unpack_from("<ff", raw, 5512*8), (1, 0))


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

    # SPEC.md §49.2 – 4K DLL
    # SPEC.md §62.3 – Import och verifiering
    def test_dll_uses_count_and_exact_sample_lengths_from_each_start_index(self):
        song = convert(shared_routines())
        patches = song["instruments"]
        code = song["project"]["project_code"]
        self.assertEqual(code.count("delayTimes"), 1)
        self.assertIn("const uint16 delayTimes[] = {0, 401, 402, 403, 404, 405, 406, 407, 408, 409, 50001};", code)
        nodes = [n for p in patches for n in p["nodes"] if n["type_name"] == "4K DLL"]
        self.assertEqual(len(nodes), 3)
        self.assertRegex(nodes[0]["source"], r"\bfor\s+")
        for node, (start, count) in zip(nodes, [(10, 1), (1, 8), (2, 8)], strict=True):
            self.assertEqual(node["values"], [0, 12, 48, 27, 80, 0, 0, start, count])
            self.assertIn("param delay ", node["source"])
            self.assertIn("param count ", node["source"])
            self.assertIn("offset = round(shift);", node["source"])
            self.assertIn("delayTimes[delay + k]", node["source"])
            self.assertNotIn("param length", node["source"])
            self.assertIn("length > 0 && length <= limit", node["source"])
            self.assertIn("limit = 6250;", node["source"])
            self.assertIn("base = k * 6250;", node["source"])

    # SPEC.md §48.1 – Delade definitioner
    def test_fx_vco_without_envelope_never_reads_an_invalid_output(self):
        voice, _, fx = convert(fx_oscillator())["instruments"]
        oscillator = next(n for n in voice["nodes"] if n["type_name"] == "4K VCO")
        self.assertEqual(fx["nodes"][1]["source"], oscillator["source"])
        self.assertFalse(any(w["to"] == 1 for w in fx["wires"]))
        self.assertTrue(any(w["from"] == 1 for w in fx["wires"]))

    # SPEC.md §49.2 – 4K DLL
    def test_uneven_delay_lengths_have_disjoint_bounds_after_edits(self):
        for long_tap in (10000, 65535):
            with self.subTest(samples=long_tap):
                source = shared_routines().replace("dw 405", f"dw {long_tap}")
                song = convert(source)
                self.assertIn(f"404, {long_tap}, 406", song["project"]["project_code"])
                patches = song["instruments"]
                dlls = [n for p in patches for n in p["nodes"] if n["type_name"] == "4K DLL"]
                self.assertEqual(len({n["source"] for n in dlls}), 1)
                body = dlls[0]["source"]
                widths = [402, 403, 404, long_tap, long_tap, 407, 408, 409]
                self.assertIn(f"float buf[{max(50001, sum(widths))}]", body)
                for k, width in enumerate(widths[1:], 1):
                    self.assertIn(f"if k == {k} {{ limit = {width}; base = {sum(widths[:k])}; }}", body)
                self.assertIn("length > 0 && length <= limit", body)

    # SPEC.md §49.1 – Konstantarrayer i Project DSP
    # SPEC.md §49.2 – 4K DLL
    def test_delay_index_is_a_byte_and_table_contains_only_unsigned_words(self):
        source = shared_routines() + "dw " + ", ".join(["60000"] * 246) + "\n"
        song = convert(source.replace("DELAY(10)", "DELAY(255)"))
        dll = next(n for n in song["instruments"][0]["nodes"] if n["type_name"] == "4K DLL")
        self.assertEqual(dll["values"][-2:], [255, 1])
        with self.assertRaises(ValueError):
            convert(source.replace("DELAY(10)", "DELAY(256)"))
        for invalid in ("dw -1", "dw 9+1", "dw 65536", "dw 1, 0x11", "dw 1\n" * 768):
            with self.subTest(value=invalid[:12]), self.assertRaises(ValueError):
                convert(source + invalid)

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

    # SPEC.md §108 – Cellformat med OFF 255
    def test_hold_state_crosses_pattern_boundary_and_fx_is_routed(self):
        song = convert(SOURCE)
        project = song["project"]
        self.assertEqual(project["tracks"][0]["destination"], 0)
        self.assertEqual(project["lanes"], [{"patch": 1, "destination": None}])
        patterns = project["patterns"]
        rows = [patterns[i]["columns"][0] for i in project["sequence"]]
        self.assertEqual([cell["code"] for row in rows for cell in row],
                         [0, 0, 0, 45, 0, 255, 0, 0, 0, 0, 0, 0])

    # SPEC.md §108 – Cellformat med OFF 255
    def test_invalid_note_is_not_a_release(self):
        with self.assertRaises(ValueError):
            convert(SOURCE.replace("0, 0, 0, 45", "0, 0, 0, 121"))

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
