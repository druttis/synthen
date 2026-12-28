"""SPEC.md §45.4 – Verifiera och välj representation.

Run on Windows with trusted Synthen assembly only. The render harness executes
each variant as native code. Run without other builds or render jobs.
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
FLAGS = ("/COMPMODE:INSTANT", "/HASHTRIES:1", "/HASHSIZE:4")


def run(*argv):
    result = subprocess.run(argv, cwd=ROOT, capture_output=True, timeout=3600)
    if result.returncode:
        raise RuntimeError(f"{argv[0]} exited {result.returncode}: "
                           f"{(result.stderr or result.stdout)[-1500:]!r}")
    return result.stdout


def song(asm):
    source = asm.read_text(encoding="utf-8-sig")

    def number(key):
        values = re.findall(rf"^%define[ \t]+{key}[ \t]+([0-9]+)[ \t]*$", source, re.M)
        if len(values) != 1 or not int(values[0]):
            raise ValueError(f"{asm}: expected one positive {key}")
        return int(values[0])

    small = "; synthen-host: small" in source.splitlines()
    host = ROOT / ("tools/size20/play-small.asm" if small else "tools/play.asm")
    return number("SONG_SAMPLES"), number("SAMPLE_RATE"), host


def build(asm, host, crinkler, lib, lld, work):
    nasm = ("nasm", "-Werror", "-f", "win32", "-p", asm)
    obj = work / "player.obj"
    exe = asm.with_suffix(".exe")
    run(*nasm, host, "-o", obj)
    log = run(crinkler, "/SUBSYSTEM:WINDOWS", "/ENTRY:play_start", *FLAGS,
              f"/OUT:{exe}", f"/REPORT:{asm.with_suffix('.html')}", obj,
              lib / "kernel32.lib", lib / "winmm.lib", lib / "user32.lib")
    asm.with_suffix(".log").write_bytes(log)
    size = exe.stat().st_size
    if not size:
        raise ValueError(f"{exe}: empty player")
    raw = []
    for kind in (b"Code", b"Data", b"Uninitialized"):
        match = re.search(rb"Uncompressed size of " + kind + rb":\s*(\d+)", log)
        if not match:
            raise ValueError(f"{asm}: missing Crinkler size for {kind!r}")
        raw.append(int(match[1]))
    print("BUILD", asm.stem, *raw, size, flush=True)

    # Keep the timed host separate from the Crinkler player being ranked.
    target = work / f"{asm.stem}.exe"
    run(*nasm, "-DTIME_RENDER", "-DSINGLE_RENDER", ROOT / "tests/support/render.asm",
        "-o", obj)
    run(lld, "-flavor", "link", "/machine:x86", "/subsystem:console",
        "/entry:test_start", "/safeseh:no", f"/out:{target}", obj, lib / "kernel32.lib")
    return size, target


def render(target, frames):
    data = run(target)
    if len(data) != 24 + 8 * frames:
        raise ValueError(f"{target}: missing timer or incorrect stereo PCM length")
    hz, start, end = struct.unpack_from("<3Q", data)
    if not hz or end <= start:
        raise ValueError(f"{target}: invalid QPC time")
    return (end - start) / hz, data[24:]


def compare(players, frames):
    reference = None
    best = "base"
    for name, (size, target) in players.items():
        valid = True
        for attempt in (1, 2):
            elapsed, pcm = render(target, frames)
            if reference is None:
                reference = pcm
                print("PCM SHA256", hashlib.sha256(reference).hexdigest())
            same = pcm == reference
            valid &= same
            print("RENDER", name, attempt, f"{elapsed:.7f} s", f"PCM={same}", flush=True)
        if name == "base" and not valid:
            raise ValueError("Reference did not render repeatably")
        if valid and size < players[best][0]:
            best = name
    print("SELECTED", best, players[best][0], "B")
    return best


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("asm", type=Path)
    parser.add_argument("directory", type=Path, help="new experiment directory")
    parser.add_argument("crinkler", type=Path)
    args = parser.parse_args()
    source = args.asm.resolve(strict=True)
    directory = args.directory.resolve()
    crinkler = args.crinkler.resolve(strict=True)
    if directory.exists():
        parser.error("output directory must be new")
    frames, rate, host = song(source)
    kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/Lib"
    lib = max(p.parent for p in kits.glob("*/um/x86/kernel32.lib")
              if all((p.parent / f).is_file() for f in ("winmm.lib", "user32.lib")))
    libdir = run("rustc", "--print", "target-libdir").decode().strip()
    lld = Path(libdir).parent / "bin/rust-lld.exe"
    print(run("nasm", "-v").decode().strip(), lib, crinkler, *FLAGS)
    print("SONG", frames, rate, host)
    subprocess.run(["cargo", "run", "--release", "--example", "dsp45", "--",
                    source, directory], cwd=ROOT, check=True)
    base = directory / "base.asm"
    if base.read_text(encoding="utf-8-sig") != source.read_text(encoding="utf-8-sig"):
        raise ValueError("Generated base changed the reference assembly")
    variants = [base, *sorted(p for p in directory.glob("*.asm") if p != base)]
    with tempfile.TemporaryDirectory(dir=directory) as work:
        players = {}
        print("BUILD name code data uninitialized exe (bytes)")
        for asm in variants:
            if song(asm) != (frames, rate, host):
                raise ValueError(f"{asm}: song length, sample rate or host changed")
            players[asm.stem] = build(asm, host, crinkler, lib, lld, Path(work))
        compare(players, frames)


if __name__ == "__main__":
    main()
