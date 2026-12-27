"""Small, composable mutations of Synthen's raw NASM output."""
from collections import Counter
import re
import struct

LITERAL = re.compile(r'^literal_(\d+): dd (0x[0-9a-fA-F]{8})$', re.M)
NODES = re.compile(r'^node_\d+:', re.M)
END = '; The render entry point clears this state'


def permute(text, matches, key):
    # Keep every gap (including vm_tmp and RNG state) in the same slot.
    order = iter(sorted(matches, key=key))
    chunks, last = [], 0
    for m in matches:
        chunks.extend((text[last:m.start()], next(order).group()))
        last = m.end()
    return ''.join(chunks) + text[last:]


def variants(source):
    result = {}
    literals = list(LITERAL.finditer(source))
    if len(literals) > 1:
        counts = Counter(re.findall(r'\bliteral_(\d+)\b', source))
        result['literal-value'] = permute(source, literals, lambda m: int(m[2], 16))
        result['literal-use'] = permute(source, literals, lambda m: -counts[m[1]])
    # These are independent tables. Keep patch offsets, label pairs and
    # contiguous sequences intact.
    tables = list(re.finditer(
        r'^(?:sequences|note_pattern_pool|full_pattern_pool|voice_bases|voice_strides):\n'
        r'(?:    d[bwd] [\d, ]+\n)+', source, re.M))
    if len(tables) > 1:
        result['tables'] = permute(source, tables, lambda m: -m.start())
    # No fall-through allowed at the boundaries of moved routines.
    nodes = list(NODES.finditer(source))
    end = source.find(END)
    if len(nodes) > 1 and end > nodes[-1].start():
        start = nodes[0].start()
        cuts = [m.start() for m in nodes] + [end]
        bodies = [source[a:b] for a,b in zip(cuts,cuts[1:])]
        if all(re.search(r'\n    (?:jmp \w+|ret)\s*$', t) for t in bodies):
            for name, order in [('nodes', reversed(bodies)), ('node-length', sorted(bodies, key=len))]:
                result[name] = source[:start]+''.join(order)+source[end:]
    helper = re.search(r'^vm_round:\n.*?^    ret\n', source, re.M | re.S)
    # Move the closed helper within the same .text section, outside macros.
    if helper and helper[0].count('%if') == helper[0].count('%endif') and 'node_table:\n' in source:
        result['helper'] = (source[:helper.start()] + source[helper.end():]).replace(
            'node_table:\n', helper[0]+'node_table:\n', 1)
    result['dispatch'] = source.replace(
        'vm_next:\n    movzx eax, byte [esi]\n    inc esi\n',
        'vm_next:\n    xor eax, eax\n    lodsb\n')
    # Both registers are scratch here, until node_active writes CL.
    active = re.search(r'^node_active:\n.*?^    jmp vm_next\n', source, re.M | re.S)
    if active:
        swapped = re.sub(r'\b(eax|edx)\b', lambda m: 'edx' if m[1]=='eax' else 'eax', active[0])
        result['active-reg'] = source[:active.start()]+swapped+source[active.end():]
    return {k:v for k,v in result.items() if v != source}


def pools(source):
    """Only share complete words in immutable, contiguous, numeric records."""
    defs = dict(re.findall(r'^%define (OP_\w+) (\w+)$', source, re.M))
    for label in ('sequences', 'full_pattern_pool', 'note_pattern_pool', 'patches_data'):
        start = source.find('\n'+label+':\n')
        if start < 0 or source.rfind('section ',0,start) != source.rfind('section .data',0,start):
            continue
        data = bytearray()
        for line in source[start+len(label)+3:].splitlines():
            text = line.partition(';')[0].strip()
            if not text or (label == 'patches_data' and re.fullmatch('patch_[0-9]+:',text)):
                continue
            row = re.fullmatch(r'd([bwd]) (.+)', text)
            if not row:
                break
            width = {'b':1,'w':2,'d':4}[row[1]]
            for token in row[2].split(','):
                token = token.strip()
                for _ in range(2):
                    token = defs.get(token, token)
                if not token.isdecimal():
                    break
                data.extend(int(token).to_bytes(width,'little'))
            else:
                continue
            break
        if data:
            yield label, data


def share(source):
    blobs = list(pools(source))
    result = source
    for literal in LITERAL.finditer(source):
        value = struct.pack('<I',int(literal[2],16))
        for label, blob in blobs:
            offset = blob.find(value)
            if offset >= 0:
                result = result.replace(literal[0], f'literal_{literal[1]} equ {label} + {offset}')
                break
    return result
