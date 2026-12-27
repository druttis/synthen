"""Assemble, time and compare trusted Synthen exports. Requires Windows x86 support."""
import hashlib
import os
from pathlib import Path
import shutil
import statistics
import struct
import subprocess as sp
import time
import re

if __package__:
    from .analyze import coff
else:
    from analyze import coff

ROOT = Path(__file__).resolve().parents[2]
FAST = ['/SUBSYSTEM:WINDOWS', '/ENTRY:play_start', '/COMPMODE:FAST',
        '/ORDERTRIES:1', '/HASHTRIES:1']


def run(args, cwd, output=sp.PIPE, timeout=180):
    p = sp.run(args, cwd=cwd, stdout=output, stderr=sp.PIPE, timeout=timeout)
    if p.returncode:
        log = (p.stdout or b'') + p.stderr
        raise RuntimeError(f'{args[0]} returned {p.returncode}: {log[-900:].decode(errors="replace")}')
    return p.stdout


def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def identical(left, right):
    """Do not cache comparisons. A trial reuses the same path and PCM length."""
    with left.open('rb') as a, right.open('rb') as b:
        while chunk := a.read(1024*1024):
            if b.read(len(chunk)) != chunk:
                return False
        return not b.read(1)


class Bench:
    def __init__(self, crinkler, out, samples, runs):
        self.cr = Path(crinkler).resolve(strict=True)
        self.out, self.frames, self.runs = out.resolve(), samples, runs
        kits = Path(os.environ['ProgramFiles(x86)']) / 'Windows Kits/10/Lib'
        self.lib = sorted(kits.glob('*/um/x86/kernel32.lib'))[-1].parent
        self.lld = Path(sp.check_output(['rustc','--print','target-libdir'], text=True).strip()).parent/'bin/rust-lld.exe'
        self.work = self.out/'work'
        self.work.mkdir()
        shutil.copyfile(ROOT/'tests/support/render.asm', self.work/'render.asm')
        self.pcm = self.out/'reference.pcm'

    def render(self, first):
        wd = self.work
        run(['nasm','-Werror','-f','win32',f'-DBENCH_RUNS={self.runs}',
             '-p','song.asm','render.asm','-o','render.obj'], wd)
        run([self.lld,'-flavor','link','/machine:x86','/subsystem:console','/entry:test_start',
             '/safeseh:no','/out:render.exe','render.obj',self.lib/'kernel32.lib'], wd)
        raw = wd/'timed.bin'
        with raw.open('wb') as f:
            run([wd/'render.exe'], wd, f, timeout=600)
        header = self.runs+2
        if raw.stat().st_size != header*8 + self.frames*8:
            raise ValueError('incomplete PCM')
        pcm = wd/'audio.pcm'
        with raw.open('rb') as f, pcm.open('wb') as dst:
            hz,*ticks = struct.unpack('<'+'Q'*header, f.read(header*8))
            shutil.copyfileobj(f, dst)
        if first:
            pcm.replace(self.pcm)
        elif not identical(self.pcm, pcm):
            raise ValueError('different PCM')
        return round(statistics.median((b-a)*1000/hz for a,b in zip(ticks,ticks[1:])), 3)

    def evaluate(self, source, short_host, first=False):
        wd = self.work
        (wd/'song.asm').write_text(source, encoding='utf8')
        host = ROOT/('tools/size20/play-small.asm' if short_host else 'tools/play.asm')
        shutil.copyfile(host, wd/'host.asm')
        ms = self.render(first)
        (wd/'both.asm').write_text('%include "song.asm"\n%include "host.asm"\n')
        start = time.perf_counter()
        run(['nasm','-Werror','-f','win32','both.asm','-l','song.lst','-o','song.obj'],wd)
        obj = coff((wd/'song.obj').read_bytes())
        exe = wd/'song.exe'
        exe.unlink(missing_ok=True)
        log = run([self.cr, *FAST, '/REPORT:song.html','/OUT:song.exe','song.obj',
                   *(self.lib/(dll+'.lib') for dll in ['kernel32','winmm','user32'])], wd)
        (wd/'song.log').write_bytes(log)
        build = round(1000*(time.perf_counter()-start),1)
        if not exe.stat().st_size:
            raise ValueError('empty EXE')
        return dict(stored=sum(size for size,data,_ in obj.values() if data),
                    bss=obj['.bss'][0], packed=exe.stat().st_size, build_ms=build,
                    render_ms=ms, pcm='reference' if first else 'identical')

    def save(self, name):
        folder = self.out/name
        folder.mkdir(exist_ok=True)
        for f in ('song.asm','host.asm','song.obj','song.exe','song.lst','song.html','song.log'):
            shutil.copyfile(self.work/f, folder/f)


def samples(source):
    frames, = re.findall(r'^%define SONG_SAMPLES (\d+)$', source, re.M)
    return int(frames)
