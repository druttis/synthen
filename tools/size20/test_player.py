"""SPEC.md §20.2 – Låtspecifik spelare, §20.7 – Kortare Win32-startkod."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

if __package__:
    from . import player
else:
    import player


ROOT = Path(__file__).resolve().parents[2]
EXPORTER = Path(os.environ.get("SYNTHEN_EXPORTER", ROOT / "target/release/synthen.exe"))
WINDOWS = sys.platform == "win32" and shutil.which("nasm")


def fixture():
    # Track 0 has no notes. Its Global node ticks even after track 1's OFF.
    # Listen to the self-routed lane via Last FX, and let the master ring out.
    programs = [
        "clock+=0.000001;",
        "gtin g,t; nin n; vin v; lastfx a,b; audioout l,r; aout live; "
        "float e; if g {e=v;} else {e*=0.999;} l=e*n*0.0001; r=a; live=e>0.001;",
        "audioin a,b; audioout l,r; l=a*0.75+0.001; r=b;",
        "gtin g,t; vin v; nin n; audioin a,b; audioout l,r; float ring; "
        "ring=ring*0.99+a; l=ring+clock; r=b+g+v+t+n;",
    ]
    instruments = [
        dict(nodes=[dict(unit="Code", x=0, y=0, values=[], source=program,
                         **{"global": i == 0})], wires=[])
        for i, program in enumerate(programs)
    ]
    label = dict(name="Test", rgb=[12, 16, 20])
    blank = dict(code=0, velocity=0)
    notes = [dict(code=49, velocity=121), blank, dict(code=121, velocity=0)] + [blank]*5
    pattern = dict(label=label, columns=[[blank]*8, notes])
    project = dict(
        sample_rate=48000, bpm=120, rows=8, rows_per_beat=16,
        project_code="global float clock;",
        patches=[dict(name=f"P{i}") for i in range(len(programs))],
        tracks=[dict(label=label, patch=i, destination=0) for i in range(2)],
        lanes=[dict(patch=3, destination=None), dict(patch=2, destination=1)],
        track_returns=[None, 1], patterns=[pattern], sequence=[0],
    )
    return dict(version=2, instruments=instruments, project=project)


class PlayerTests(unittest.TestCase):
    # SPEC.md §19.2 – Tilldelning och hopptabell, §20.2 – Låtspecifik spelare
    def test_fx_reads_follow_opcode_aliases_and_silent_global_prefix(self):
        source = """%define OP_NODE_0 2
%define OP_GLOBAL OP_NODE_0
%define OP_NODE_1 0
%define OP_EFFECT OP_NODE_1
%define OP_END 1
    ; track 1
    db patch_0 - patches_data + 2
    ; FX 0 (project lane 0)
    db patch_1 - patches_data
patch_0:
    db OP_GLOBAL
    db OP_END
    db OP_END
patch_1:
    db OP_EFFECT
    db OP_END
node_table:
    dd node_7
    dd node_end
    dd node_0
node_end:
    ret
node_0:
    mov eax, [frame_trigger]
    jmp vm_next
node_7:
    fld dword [frame_velocity]
    jmp vm_next
"""
        settings = dict(NUM_TRACKS=1, NUM_LANES=1)
        self.assertEqual(player._unused_fx_inputs(source, settings), {"gate", "note"})
        unknown = source.replace("fld dword [frame_velocity]", "call custom_reader")
        self.assertFalse(player._unused_fx_inputs(unknown, settings))

    def test_only_omit_release_for_complete_pools_without_off(self):
        settings = dict(NUM_NOTE_PATTERNS=1, NUM_FULL_PATTERNS=1, BLOCK_ROWS=2)
        pools = "note_pattern_pool:\n    db 0, 49\nfull_pattern_pool:\n    db 49, 121, 0, 0\n"
        self.assertTrue(player._no_off(pools, settings))
        for case in ("121, 0", "121", "0, 0, 0"):
            self.assertFalse(player._no_off(pools.replace("0, 0", case), settings))
        self.assertFalse(player._no_off(pools.replace("0, 49", "0, 121"), settings))

    # SPEC.md §20.11 – Jämförelse, verifiering och urval
    @unittest.skipUnless(WINDOWS and EXPORTER.is_file(), "Requires a Win32 exporter and NASM")
    def test_silent_global_feedback_and_release_tail(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            song = path / "test.json"
            song.write_text(json.dumps(fixture()), encoding="utf8")
            original = path / "original.asm"
            subprocess.run([EXPORTER, "--export-asm", song, original], check=True)
            source = original.read_text(encoding="utf8")
            self.assertIn("%define NUM_TRACKS 2\n", source)
            self.assertIn("%define NUM_FEEDBACK 1\n", source)
            candidate = path / "candidate.asm"
            candidate.write_text(player.variants(source)["player"], encoding="utf8")
            for asm in (original, candidate):
                subprocess.run(["powershell", "-NoProfile", "-File", ROOT / "tools/render-pcm.ps1",
                                asm, asm.with_suffix(".pcm")], check=True)
            pcm = original.with_suffix(".pcm").read_bytes()
            self.assertTrue(any(pcm[-8:]))
            self.assertEqual(pcm, candidate.with_suffix(".pcm").read_bytes())

    # SPEC.md §7 – Fristående song.exe, §20.7 – Kortare Win32-startkod
    @unittest.skipUnless(WINDOWS and os.environ.get("SYNTHEN_PLAY_TEST") == "1",
                         "Requires an audio device and SYNTHEN_PLAY_TEST=1")
    def test_winmm_completion_and_open_error(self):
        tools = subprocess.check_output(["rustc", "--print", "target-libdir"], text=True).strip()
        linker = Path(tools).parent / "bin/rust-lld.exe"
        kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/Lib"
        libs = sorted(kits.glob("*/um/x86/kernel32.lib"))[-1].parent
        # 600 ms, peak 2^-13. Invalid format must return a nonzero exit code.
        fixture_asm = """bits 32
%define SAMPLE_RATE 48000
%define SONG_SAMPLES 28800
section .text
global _synthen_render
_synthen_render:
    push edi
    mov edi,[esp+8]
    mov ecx,SONG_SAMPLES
    mov eax,0x39000000
.loop:
    stosd
    stosd
    test ecx,63
    jnz .continue
    xor eax,0x80000000
.continue:
    loop .loop
    pop edi
    ret
"""
        host = Path(__file__).with_name("play-small.asm").read_text(encoding="utf8")
        with tempfile.TemporaryDirectory() as directory:
            for valid in (True, False):
                asm = Path(directory) / "host.asm"
                obj = asm.with_suffix(".obj")
                exe = asm.with_suffix(".exe")
                text = host if valid else host.replace("dw 3, 2", "dw 3, 0")
                asm.write_text(fixture_asm + text, encoding="utf8")
                subprocess.run(["nasm", "-f", "win32", "-Werror", asm, "-o", obj], check=True)
                subprocess.run([linker, "-flavor", "link", "/machine:x86", "/subsystem:windows",
                                "/entry:play_start", "/safeseh:no", f"/out:{exe}", obj,
                                libs / "kernel32.lib", libs / "winmm.lib"], check=True)
                start = time.monotonic()
                result = subprocess.run([exe], timeout=10)
                self.assertEqual(result.returncode == 0, valid)
                if valid:
                    self.assertGreaterEqual(time.monotonic() - start, 0.5)


if __name__ == "__main__":
    unittest.main()
