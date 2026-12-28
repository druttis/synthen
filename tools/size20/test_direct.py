"""SPEC.md §20.5, §20.6, §20.8, §20.10, §20.11 – Win32-exporten."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

if __package__:
    from . import direct
else:
    import direct


# SPEC.md §20.10 – Direktkompilerade patchar utan dispatch
# The voice starts four bytes into a patch with a preceding Global node.
# One entry has two tails, one uses an extra shared continuation.
FIXTURE = """%define OP_END 1
%define OP_NODE_0 0
%define OP_A OP_NODE_0
%define PATCH_BYTES 1
section .data
sections:
    db patch_0 - patches_data + 4
    db 0
patches_data:
patch_0:
    db OP_A
    db 0, 7
    db OP_END
    db OP_A
    db 1, 255
    db OP_END
patches_end:
section .text
    add esi, patches_data
    call vm_run
    mov esi, patch_0
    call vm_run
section .data
vm_tmp: dq 0
section .text
node_table:
    dd node_0
    dd node_end
node_end:
    ret
node_0:
    lodsb
    cmp al, 1
    je tail_1
tail_0:
    movzx ecx, byte [esi]
    add esi, 1
    jmp vm_next
tail_1:
    call resume_0
exit_1:
    jmp vm_next
resume_0:
    syn_normalized 0
    add esi, 1
    ret
; The render entry point clears this state
"""


class DirectTests(unittest.TestCase):
    def test_patch_entry_uses_actual_table_and_tail(self):
        result = direct.variants(FIXTURE)["direct"]
        self.assertIn("dd patch_0_voice", result)
        self.assertIn("mov esi, patch_0\n    mov ebx, vm_tmp\n    call esi", result)
        self.assertIn("patch_0:\n    mov ecx, 7\n    ret", result)
        self.assertIn("patch_0_voice:\n    fld dword", result)
        self.assertIn("dd 0xbc000000", result)  # signed -1/128
        for label in ("vm_next", "node_table", "patches_data", "OP_A", "lodsb"):
            self.assertNotIn(label, result)

    def test_invalid_operands_or_unrecognized_pointer_use_skip_direct(self):
        for edit in ["    db 2, 255", "    db 1", "    db 1, 0, 0"]:
            self.assertNotIn("direct", direct.variants(FIXTURE.replace("    db 1, 255", edit)))
        mutated = FIXTURE.replace("    syn_normalized 0", "    pop esi")
        self.assertNotIn("direct", direct.variants(mutated))

    def test_signed_parameters_survive_specialization(self):
        for byte, expected in [(0, 0), (127, 127), (128, -128), (255, -1)]:
            source = FIXTURE.replace("syn_normalized 0", "movsx eax, byte [esi+0]")
            source = source.replace("db 1, 255", f"db 1, {byte}")
            self.assertIn(f"mov eax, {expected}\n", direct.direct(source))

    # SPEC.md §20.5 – Planering av x87-stacken över nodgränser
    def test_stack_preserves_rounding_and_control_boundaries(self):
        rounded = "    faddp st1, st0\n    fstp dword [edi+8]\n    fld dword [edi+8]\n"
        self.assertEqual(direct._stack(rounded), rounded)
        self.assertIn("    fst dword [edi+8]", direct._stack(
            rounded.replace("faddp st1, st0", "fld dword [edi+4]")))
        for barrier in ["    call vm_exp2\n", "    jmp .new\n.new:\n", ".entry:\n"]:
            original = "    fld dword [edi+0]\n" + barrier + "    fmulp st1, st0\n"
            self.assertEqual(direct._stack(original), original)

    # SPEC.md §20.6 – Register mellan DSP-noder
    def test_voice_base_reuse_stops_before_clobbers_or_joins(self):
        body = "    lea edx, [edi+8]\n    fld dword [edx+4]\n"
        self.assertEqual(direct._registers(body+"    ret\n"), "    fld dword [edi+12]\n    ret\n")
        for barrier in ["    call random_float\n", "    mov edx, eax\n", ".other:\n"]:
            source = body + barrier + "    ret\n"
            self.assertEqual(direct._registers(source), source)

    # SPEC.md §20.8 – Ekvivalenta DSP-uttryck
    def test_only_exact_two_allows_doubling(self):
        expression = "    fmul dword [ebx+literal_1-vm_tmp]\n"
        self.assertEqual(direct._math(expression, "literal_1: dd 0x40000000"), "    fadd st0, st0\n")
        for bits in ["0x40000001", "0xc0000000", "0x80000000"]:
            self.assertEqual(direct._math(expression, "literal_1: dd " + bits), expression)

    # SPEC.md §20.11 – Jämförelse, verifiering och urval
    @unittest.skipUnless(sys.platform == "win32" and shutil.which("nasm"),
                         "Requires Windows, NASM, rust-lld and the Windows SDK")
    def test_native_variants_match_reference_bytes(self):
        root = Path(__file__).resolve().parents[2]
        exe = Path(os.environ.get("SYNTHEN_EXPORTER", root / "target/release/synthen.exe"))
        if not exe.is_file():
            self.skipTest("Build the release exporter or set SYNTHEN_EXPORTER")
        if not os.environ.get("SYNTHEN_DEMO_DIR"):
            self.skipTest("Set SYNTHEN_DEMO_DIR to the archived demo directory")
        song = Path(os.environ["SYNTHEN_DEMO_DIR"]) / "songs/song.json"
        renderer = root / "tools/render-pcm.ps1"
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            asm = folder / "reference.asm"
            subprocess.run([exe, "--export-asm", song, asm], check=True)
            source = asm.read_text(encoding="utf-8")
            candidates = direct.variants(source)
            self.assertIn("direct", candidates)
            for name, program in {"reference": source, **candidates}.items():
                with self.subTest(candidate=name):
                    path = folder / f"{name}.asm"
                    pcm = path.with_suffix(".pcm")
                    path.write_text(program, encoding="utf-8")
                    subprocess.run(["powershell", "-NoProfile", "-File", renderer, path, pcm],
                                   check=True)
                    if name != "reference":
                        self.assertTrue(pcm.read_bytes() == (folder / "reference.pcm").read_bytes())


if __name__ == "__main__":
    unittest.main()
