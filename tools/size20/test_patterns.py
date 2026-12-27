"""SPEC.md §20.4 – Pattern- och sekvensdata."""
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

if __package__:
    from . import patterns
else:
    import patterns


# Return every event as a stereo pair of raw 32-bit numbers. This lets the
# Win32 harness check even events that have no audible effect in a real patch.
FIXTURE = """bits 32
%define NUM_TRACKS 1
%define PATTERN_BYTES 2
%define SEQUENCE_LENGTH 4
%define BLOCK_ROWS 4
%define NUM_NOTE_PATTERNS 1
%define NUM_FULL_PATTERNS 2
%define SONG_SAMPLES 16
section .data
sequences:
    dw 2, 0, 1, 2
note_pattern_pool:
    db 0, 121, 0, 0
full_pattern_pool:
    db 1, 1, 1, 128, 120, 70, 0, 0
    db 61, 110, 63, 105, 65, 99, 121, 0
section .text
global _synthen_render
_synthen_render:
    pushad
    sub esp, 108
    cld
    mov edi, [esp + 108 + 32 + 4]
    xor ebx, ebx
.row:
    mov eax, ebx
    shr eax, 2
    movzx ecx, word [sequences + eax*2]
    mov eax, ebx
    and eax, 3
    dec ecx
    js .note
    lea ecx, [eax + ecx*4]
    movzx edx, word [full_pattern_pool + ecx*2]
    jmp .store
.note:
    movzx edx, byte [note_pattern_pool + eax]
.store:
    movzx eax, dl
    stosd
    movzx eax, dh
    stosd
    inc ebx
    cmp ebx, SONG_SAMPLES
    jb .row
    add esp, 108
    popad
    ret
"""


class PatternTests(unittest.TestCase):
    def test_runs_and_literals_cross_length_boundaries(self):
        for length in (1, 2, 3, 127, 128, 129, 255, 256, 257):
            raw = bytes(i % 256 for i in range(length)) + bytes([121]) * length + bytes(3)
            stream = iter(patterns._rle(raw))
            result = bytearray()
            for tag in stream:
                self.assertNotEqual(tag, 0)
                if tag < 128:
                    result.extend(next(stream) for _ in range(tag))
                else:
                    result.extend([next(stream)] * (256 - tag))
            self.assertEqual(raw, result)

    def test_shared_subsequences_reconstruct_tail_and_wide_ids(self):
        part = b"".join(struct.pack("<H", i) for i in range(10000))
        raw = part * 2 + b"\x79"
        _, width, size, sequence, dictionary = patterns._dictionary(raw)
        self.assertGreater(width, 1)
        result = bytearray()
        for i in range(0, len(sequence), width):
            offset = int.from_bytes(sequence[i:i+width], "little") * size
            result.extend(dictionary[offset:offset+size])
        self.assertEqual(result[:len(raw)], raw)
        self.assertLess(len(result) - len(raw), size)

    def test_predictors_cover_repeats_and_wraparound(self):
        raw = bytes([61, 110, 63, 105, 65, 99, 121, 0, 0, 0, 1, 128, 1, 1])
        steps = patterns._predict(raw, 2, True)
        velocity = patterns._predict(raw, 2, False)
        self.assertEqual(steps[4], 0)  # 61, 63, 65 repeats the +2 interval.
        self.assertEqual(steps[1::2], raw[1::2])
        self.assertEqual(velocity[::2], raw[::2])
        pitch = delta = level = 0
        decoded = bytearray()
        for residual, change in zip(steps[::2], velocity[1::2]):
            delta = (delta + residual) % 256
            pitch = (pitch + delta) % 256
            level = (level + change) % 256
            decoded.extend((pitch, level))
        self.assertEqual(decoded, raw)

    def test_reject_incomplete_or_aliased_pool(self):
        self.assertFalse(patterns.variants(FIXTURE.replace("1, 128,", "")))
        self.assertFalse(patterns.variants(FIXTURE + "literal_0 equ sequences + 2\n"))

    # SPEC.md §20.11 – Jämförelse, verifiering och urval
    @unittest.skipUnless(sys.platform == "win32" and shutil.which("nasm"),
                         "Requires Windows, NASM, rust-lld and the Windows SDK")
    def test_decoded_notes_and_velocity_at_every_row(self):
        script = Path(__file__).resolve().parents[1] / "render-pcm.ps1"
        variants = patterns.variants(FIXTURE)
        self.assertEqual(set(variants), {"velocity", "interval", "rle", "subsequence", "split"})
        phrase = [(61, 110), (63, 105), (65, 99), (121, 0)]
        blank = [(0, 0), (121, 0), (0, 0), (0, 0)]
        repeated = [(1, 1), (1, 128), (120, 70), (0, 0)]
        expected = phrase + blank + repeated + phrase
        with tempfile.TemporaryDirectory() as directory:
            for name, source in variants.items():
                with self.subTest(codec=name):
                    asm = Path(directory) / (name + ".asm")
                    pcm = asm.with_suffix(".pcm")
                    asm.write_text(source, encoding="ascii")
                    subprocess.run(["powershell", "-NoProfile", "-File", script, asm, pcm],
                                   check=True)
                    self.assertEqual(list(struct.iter_unpack("<II", pcm.read_bytes())), expected)


if __name__ == "__main__":
    unittest.main()
