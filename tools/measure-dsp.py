"""SPEC.md §24.7 – Automatiskt urval och verifiering.

Measure a fresh --export-variants DIR --dsp directory on Windows.
Only use trusted, locally generated assembly. Each variant runs as native code.
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import statistics
import struct
import subprocess
import tempfile


def run(*argv):
    result = subprocess.run(argv, capture_output=True, timeout=3600)
    if result.returncode:
        raise RuntimeError(f"{argv[0]} returned {result.returncode}: "
                           f"{(result.stderr or result.stdout)[-1000:]!r}")
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("crinkler", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    reference = args.directory / "native.asm"
    players = [reference, *sorted(args.directory.glob("dsp-*.asm"))]
    kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/Lib"
    lib = max(p.parent for p in kits.glob("*/um/x86/kernel32.lib"))
    lld = Path(run("rustc", "--print", "target-libdir").decode().strip()).parent / "bin/rust-lld.exe"
    sizes, times = {}, {}
    flags = ["/COMPMODE:INSTANT", "/HASHTRIES:1", "/HASHSIZE:4"]
    print(run("nasm", "-v").decode().strip(), lib, args.crinkler, *flags)
    with tempfile.TemporaryDirectory() as work:
        obj = Path(work) / "player.obj"
        exe = Path(work) / "player.exe"
        for asm in players:
            name = asm.stem
            source = asm.read_bytes()
            frames = int(re.search(rb"(?m)^%define SONG_SAMPLES (\d+)", source)[1])
            rate = int(re.search(rb"(?m)^%define SAMPLE_RATE (\d+)", source)[1])
            if asm == reference:
                expected = frames, rate
            if (frames, rate) != expected:
                raise ValueError(f"{name}: song length or rate changed")
            nasm = ["nasm", "-Werror", "-f", "win32", "-p", asm]
            run(*nasm, root / "tools/play.asm", "-o", obj)
            log = run(args.crinkler, "/SUBSYSTEM:WINDOWS", "/ENTRY:play_start", *flags,
                      f"/OUT:{exe}", obj, lib/"kernel32.lib", lib/"winmm.lib", lib/"user32.lib")
            raw = [int(re.search(rb"Uncompressed size of " + k + rb":\s*(\d+)", log)[1])
                   for k in (b"Code", b"Data", b"Uninitialized")]
            sizes[name] = exe.stat().st_size
            times[name] = []
            print("BUILD", name, frames, rate, *raw, sizes[name], sizes[name]-sizes["native"],
                  hashlib.sha256(source).hexdigest(), flush=True)
            for mode, defines in [("repeat", []), ("single", ["-DSINGLE_RENDER"])]:
                run(*nasm, "-DTIME_RENDER", *defines, root / "tests/support/render.asm", "-o", obj)
                target = Path(work) / f"{name}-{mode}.exe"
                run(lld, "-flavor", "link", "/machine:x86", "/subsystem:console",
                    "/entry:test_start", "/safeseh:no", f"/out:{target}", obj, lib/"kernel32.lib")

        pcm = None
        for i in range(3):
            mode = "repeat" if i == 0 else "single"
            for asm in players[::(-1 if i % 2 else 1)]:
                name = asm.stem
                print("START", i+1, name, flush=True)
                output = run(Path(work) / f"{name}-{mode}.exe")
                hz, start, end = struct.unpack_from("<3q", output)
                audio = output[24:]
                if hz <= 0 or end <= start or len(audio) != frames*8:
                    raise ValueError(f"{name}: invalid timer or PCM size")
                if pcm is None:
                    pcm = audio
                    print("PCM", hashlib.sha256(pcm).hexdigest())
                if audio != pcm:
                    raise ValueError(f"{name}: PCM mismatch")
                times[name].append((end-start)/hz)
                print("TIME", i+1, name, times[name][-1], flush=True)
        for name, samples in times.items():
            median = statistics.median(samples)
            print("RESULT", name, sizes[name], min(samples), median, max(samples),
                  median*1e9/frames, flush=True)


if __name__ == "__main__":
    main()
