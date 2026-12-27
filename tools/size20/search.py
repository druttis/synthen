"""Offline search for smaller players. Only run with trusted Synthen exports."""
import argparse
import hashlib
import json
import platform
from pathlib import Path
import random
import shutil
import subprocess as sp

if __package__:
    from . import layout, patterns, player, direct
    from .measure import Bench, FAST, ROOT, samples, sha
else:
    import layout, patterns, player, direct
    from measure import Bench, FAST, ROOT, samples, sha


def candidates(source, host):
    """Single mutations. Apply exactly one decoder before looking for reusable words."""
    for module in (layout, player, patterns):
        for name, text in module.variants(source).items():
            if text != source:
                yield name, text, False
    shared = layout.share(source)
    if shared != source:
        yield 'share', shared, False
    if host:
        yield 'host', source, True
    for name, text in direct.variants(source).items():
        if text != source:
            yield name, text, False


def evolve(parent, rng, host):
    # Never re-encode a decoder or move data out from under an existing alias.
    name, source, short = parent
    if host and not short:
        yield name+'+host', source, True
    if 'player' not in name:
        for key,text in player.variants(source).items():
            yield name+'+'+key, text, short
    children = list(layout.variants(source).items())
    rng.shuffle(children)
    for key,text in children:
        yield name+'+'+key, text, short


def run_search(args):
    source = args.asm.read_text(encoding='utf8')
    args.out.mkdir(parents=True, exist_ok=False)
    bench = Bench(args.crinkler, args.out, samples(source), args.runs)
    rng = random.Random(args.seed)
    results, population, seen = [], [], set()
    meta = dict(input_sha256=sha(args.asm), crinkler_sha256=sha(bench.cr),
                nasm=sp.check_output(['nasm','-v'],text=True).strip(), flags=FAST,
                python=platform.python_version(), sdk=bench.lib.parents[1].name,
                linker_sha256=sha(bench.lld),
                hosts={p.name: sha(p) for p in (ROOT/'tools/play.asm',ROOT/'tools/size20/play-small.asm')},
                runs=args.runs, budget=args.budget, seed=args.seed, host=args.host,
                results=results)
    if args.incumbent:
        meta['incumbent'] = dict(bytes=args.incumbent.stat().st_size, sha256=sha(args.incumbent))
        if not meta['incumbent']['bytes']:
            raise ValueError('Empty incumbent')
    def test(name, text, short):
        key = hashlib.sha256(text.encode()).hexdigest(), short
        if key in seen:
            return False
        seen.add(key)
        first = not results
        row = dict(name=name, source_sha256=key[0], host='small' if short else 'original')
        try:
            row.update(bench.evaluate(text, short, first))
        except (RuntimeError, ValueError, sp.TimeoutExpired) as error:
            if first:
                raise
            row.update(error=str(error))
        else:
            if first:
                bench.save('baseline')
                meta['pcm_sha256'] = sha(bench.pcm)
            row['delta'] = row['packed'] - (results[0]['packed'] if results else row['packed'])
            if args.incumbent:
                row['incumbent_delta'] = row['packed'] - meta['incumbent']['bytes']
            # Strict improvements only, including against a previously packed AGM winner.
            if row['packed'] < meta.get('best',meta.get('incumbent',{}).get('bytes',float('inf'))):
                bench.save('winner')
                meta.update(best=row['packed'], winner=name)
            population.append((row['packed'],name,text,short))
        results.append(row)
        print(name, row.get('packed',row.get('error')), flush=True)
        (args.out/'report.json').write_text(json.dumps(meta,indent=2),encoding='utf8')
        return True

    test('original',source,False)
    for candidate in candidates(source,args.host):
        test(*candidate)
    # Each generation crosses the four best surviving programs with layout
    # changes. Round-robin evaluation prevents one parent consuming the budget.
    remaining = args.budget
    while remaining:
        parents = sorted(population,key=lambda p:p[0])[:4]
        children = [evolve(p[1:],rng,args.host) for p in parents]
        before = remaining
        for _ in range(3):
            for family in children:
                if not remaining:
                    break
                for candidate in family:
                    if test(*candidate):
                        remaining -= 1
                        break
        if remaining == before:
            break
    if 'winner' not in meta:
        folder = args.out/'winner'
        folder.mkdir()
        shutil.copyfile(args.incumbent, folder/'song.exe')
        shutil.copyfile(args.asm, folder/'song.asm')
        shutil.copyfile(args.out/'baseline/host.asm',folder/'host.asm')
        meta.update(best=meta['incumbent']['bytes'],winner='incumbent')
    meta['winner_sha256'] = sha(args.out/'winner/song.exe')
    (args.out/'report.json').write_text(json.dumps(meta,indent=2),encoding='utf8')
    print('Selected',meta['winner'],meta['best'],'bytes')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('asm', type=Path)
    parser.add_argument('out', type=Path, help='New results directory')
    parser.add_argument('--crinkler', type=Path, required=True)
    parser.add_argument('--incumbent', type=Path, help='Previously verified EXE paired with this ASM and tools/play.asm')
    parser.add_argument('--runs', type=int, default=3)
    parser.add_argument('--budget', type=int, default=24, help='Additional combinations after all single trials')
    parser.add_argument('--seed', type=int, default=20)
    parser.add_argument('--host', action='store_true',help='Include alternative WinMM host')
    args = parser.parse_args()
    if args.budget < 0 or args.runs < 1:
        parser.error('Require budget >= 0 and runs >= 1')
    run_search(args)
