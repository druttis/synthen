"""Inspect a Win32 NASM COFF object, its listing and Crinkler HTML report."""
import argparse
from collections import Counter
import html
from pathlib import Path
import re
import struct


def coff(data):
    machine, count, _, symbols, n, opt = struct.unpack_from('<HHIIIH', data)
    if machine != 0x14c or opt:
        raise ValueError('Expected i386 COFF from NASM')
    sections = {}
    names = {}
    for i in range(count):
        name, size, pos = struct.unpack_from('<8s8xII', data, 20 + i*40)
        name = name.rstrip(b'\0').decode()
        names[i+1] = name
        sections[name] = (size, data[pos:pos+size] if pos else b'', {})
    strings = symbols + 18*n
    i = 0
    while i < n:
        name, offset, section, aux = struct.unpack_from('<8sIh3xB', data, symbols + 18*i)
        i += aux+1
        if section not in names:
            continue
        if name[:4] == bytes(4):
            start = strings + int.from_bytes(name[4:], 'little')
            name = data[start:data.index(b'\0', start)]
        label = name.rstrip(b'\0').decode(errors='replace')
        if not label.startswith('.'):
            sections[names[section]][2][label] = offset
    return sections


def crinkler_sections(path):
    report = path.read_text(encoding='latin1')
    for row in re.findall(r"<tr class=['\"]section_symbol_row.*?</tr>", report, re.S):
        cells = [html.unescape(re.sub('<.*?>', '', c)).strip()
                 for c in re.findall(r'<th [^>]+>(.*?)</th>', row, re.S)]
        if len(cells) >= 4:
            yield cells[1:4]


def breakdown(path):
    import capstone as cs
    md = cs.Cs(cs.CS_ARCH_X86, cs.CS_MODE_32)
    md.detail = True
    stats = {}
    sections = coff(path.read_bytes())
    # Classify only the baseline layout. Refuse to guess about other layouts.
    for sec, groups in {
        '.data': [('sections','routing'), ('sequences','pattern'),
                  ('voice_bases','routing'), ('patches_data','patch'),
                  ('literal_0','constants'), ('vm_tmp','scratch'),
                  ('play_format','host data')],
        '.text': [('_synthen_render','render'), ('random_float','math'),
                  ('node_table','dispatch table'), ('node_end','dispatch'),
                  ('node_0','DSP'), ('seq_send','sequencer'), ('seq_render','sequencer'),
                  ('_play_start','WinMM')]
    }.items():
        size, data, labels = sections[sec]
        required = ('sections','sequences','voice_bases','patches_data','literal_0',
                    'vm_tmp','play_format','play_header') if sec == '.data' else (
                    '_synthen_render','render_section','node_table','node_end',
                    'node_0','seq_render','_play_start')
        positions = [labels.get(name, -1) for name in required]
        if -1 in positions or positions != sorted(positions):
            raise ValueError('Expected the original dispatch player and tools/play.asm')
        cuts = {labels[name]: kind for name, kind in groups if name in labels}
        if sec == '.data':
            for name, pos in labels.items():
                if name.startswith('literal_'):
                    cuts[pos] = 'constants'
        else:
            for name in ('syn_scale','vm_nearest','vm_down','vm_trunc','vm_phase_scale','vm_one'):
                if name in labels:
                    at = labels[name]
                    end = at + (2 if name in ('vm_nearest','vm_down','vm_trunc') else 4)
                    cuts[at] = 'math constants'
                    cuts.setdefault(end, 'render' if name == 'syn_scale' else 'math')
        if 0 not in cuts:
            raise ValueError('Unsupported layout')
        starts = sorted(cuts) + [size]
        for a,b in zip(starts, starts[1:]):
            kind = cuts[a]
            row = stats.setdefault(kind, Counter())
            row['stored'] += b-a
            if sec != '.text' or kind in ('dispatch table','math constants'):
                continue
            consumed = 0
            for ins in md.disasm(data[a:b], a):
                consumed += ins.size
                # Classify explicit address fields only, never add them to stored.
                mem = next((o.mem for o in ins.operands if o.type == cs.x86.X86_OP_MEM), None)
                if mem is not None and not re.fullmatch(r'(?:rep\w* )?(?:stos|lods|movs|cmps|scas)[bwdq]', ins.mnemonic):
                    if mem.base or mem.index:
                        row['register_refs'] += 1
                        row['offset_bytes'] += ins.disp_size
                    else:
                        row['absolute_bytes'] += ins.disp_size
            if consumed != b-a:
                raise ValueError(f'Undecoded bytes in {kind} at {a+consumed:x}')
    total = sum(v['stored'] for v in stats.values())
    assert total == sum(s[0] for s in sections.values() if s[1])
    return stats, sections['.bss'][0]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('object', type=Path)
    obj = parser.parse_args().object
    rows, bss = breakdown(obj)
    print('category,stored,register_refs,offset_bytes,absolute_bytes')
    for kind, counts in rows.items():
        print(kind, *(counts[k] for k in ('stored','register_refs','offset_bytes','absolute_bytes')), sep=',')
    print('BSS', bss, 'EXE', obj.with_suffix('.exe').stat().st_size)
    pe = obj.with_suffix('.exe').read_bytes()
    start, = struct.unpack_from('<I', pe, 60)
    if pe[start:start+4] != b'PE\0\0':
        raise ValueError('Missing PE signature')
    print('PE signature offset', start, 'SizeOfHeaders', struct.unpack_from('<I',pe,start+84)[0])
    print('Crinkler section,bytes,estimated compressed bytes')
    for section in crinkler_sections(obj.with_suffix('.html')):
        print(*section, sep=',')
    listing = obj.with_suffix('.lst').read_text()
    print('NASM EBX literal references', len(re.findall(r'\[ebx\+literal_\d+-vm_tmp\]', listing)))
