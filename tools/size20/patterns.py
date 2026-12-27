"""Lossless pattern candidates for raw Synthen Win32 NASM exports.

Keep random access in the existing sequencer. Compressed streams expand once
per render into separate BSS, so a second render sees the same source bytes.
"""

from itertools import groupby
import re


_SEQUENCE = "sequences"
_NOTES = "note_pattern_pool"
_FULL = "full_pattern_pool"
_ENTRY = "    mov edi, [esp + 108 + 32 + 4]"
_WORD = "    movzx edx, word [full_pattern_pool + ecx*2]"


def _db(data):
    return "".join(
        "    db " + ", ".join(map(str, data[i:i+16])) + "\n"
        for i in range(0, len(data), 16)
    )


def _read_pools(text):
    """Only accept known numeric pool declarations and their exact lengths."""
    defines = {k: int(v) for k, v in re.findall(r"^%define (\w+) (\d+)$", text, re.M)}
    block = defines.get("BLOCK_ROWS", 0)
    width = defines.get("PATTERN_BYTES", 0)
    lengths = {
        _SEQUENCE: width * defines.get("NUM_TRACKS", 0) * defines.get("SEQUENCE_LENGTH", 0),
        _NOTES: block * defines.get("NUM_NOTE_PATTERNS", 0),
        _FULL: block * defines.get("NUM_FULL_PATTERNS", 0) * 2,
    }
    if not lengths[_SEQUENCE] or not (lengths[_NOTES] or lengths[_FULL]):
        return {}
    pools = {}
    for name in filter(lengths.get, lengths):
        pattern = rf"^{name}:\n((?: +d[bwd] [\d, ]+\n)+)"
        match = re.search(pattern, text, re.M)
        if not match:
            return {}
        size = width if name == _SEQUENCE else 1
        data = bytearray()
        for row in match[1].splitlines():
            directive, values = row.split(maxsplit=1)
            if {"db": 1, "dw": 2, "dd": 4}[directive] != size:
                return {}
            for value in map(int, values.split(",")):
                if not 0 <= value < 1 << (size * 8):
                    return {}
                data.extend(value.to_bytes(size, "little"))
        if len(data) != lengths[name]:
            return {}
        pools[name] = (match[0], bytes(data))
    return pools


def _rle(data):
    """PackBits-style signed lengths. Negative = repeat, positive = verbatim."""
    encoded = bytearray()
    literals = bytearray()

    def flush():
        for i in range(0, len(literals), 127):
            part = literals[i:i+127]
            encoded.append(len(part))
            encoded.extend(part)
        literals.clear()

    for value, items in groupby(data):
        count = sum(1 for _ in items)
        if count >= 3:
            flush()
            while count >= 3:
                size = min(count, 128)
                encoded.extend((-size & 255, value))
                count -= size
        literals.extend([value] * count)
    flush()
    return bytes(encoded)


def _dictionary(data):
    """Share fixed-length subsequences across the sequence and both pools."""
    best = None
    for size in (2, 4, 8, 16, 32, 64):
        if size > len(data):
            break
        ids = {}
        padded = data + bytes(-len(data) % size)
        sequence = []
        for i in range(0, len(padded), size):
            part = padded[i:i+size]
            sequence.append(ids.setdefault(part, len(ids)))
        if len(ids) == len(sequence):
            continue
        width = 1 if len(ids) <= 256 else 2 if len(ids) <= 65536 else 4
        indices = b"".join(i.to_bytes(width, "little") for i in sequence)
        dictionary = b"".join(ids)
        cost = len(indices) + len(dictionary)
        if best is None or cost < best[0]:
            best = cost, width, size, indices, dictionary
    return best


def _predict(data, stride, interval):
    # Work modulo 256 on the stored values (including blank cells and OFF).
    # In interval mode a repeated step in pitch costs a zero residual.
    encoded = bytearray(data)
    last = delta = 0
    for i in range(0 if interval else 1, len(data), stride):
        step = data[i] - last
        encoded[i] = (step - delta) & 255
        last = data[i]
        if interval:
            delta = step
    return bytes(encoded)


def _predicted(text, pools, interval):
    code = ""
    for name, stride in [(_NOTES, 1), (_FULL, 2)]:
        if name not in pools or (not interval and stride == 1):
            continue
        original, data = pools[name]
        encoded = _predict(data, stride, interval)
        label = f"encoded_{name}"
        text = text.replace(original, f"{label}:\n" + _db(encoded) +
                            f"section .bss\n{name}: resb {len(data)}\nsection .data\n")
        unit = "b" if stride == 1 else "w"
        operation = ("    add bh, al\n    add bl, bh\n    mov al, bl" if interval
                     else "    add bl, ah\n    mov ah, bl")
        code += f"""    mov esi, {label}
    mov edi, {name}
    mov ecx, {len(data) // stride}
    xor ebx, ebx
.decode_{name}:
    lods{unit}
{operation}
    stos{unit}
    loop .decode_{name}
"""
    return text.replace(_ENTRY, code + _ENTRY)


def variants(source: str) -> dict[str, str]:
    text = source.replace("\r\n", "\n")
    # Skip already transformed/aliased data. A literal must never be redirected
    # to compressed bytes or to a different position in the deinterleaved pool.
    if text.count(_ENTRY) != 1 or re.search(
        r"^.*\bequ\b.*\b(?:sequences|(?:note|full)_pattern_pool)\b", text, re.M
    ):
        return {}
    pools = _read_pools(text)
    if not pools:
        return {}

    results = {"interval": _predicted(text, pools, True)}
    if _FULL in pools:
        results["velocity"] = _predicted(text, pools, False)
        if text.count(_WORD) == 1:
            original, data = pools[_FULL]
            split = f"{_FULL}:\n" + _db(data[::2]) + "pattern_velocities:\n" + _db(data[1::2])
            results["split"] = text.replace(original, split).replace(
                _WORD, "    movzx edx, byte [full_pattern_pool + ecx]\n"
                       "    mov dh, byte [pattern_velocities + ecx]"
            )

    raw = b"".join(data for _, data in pools.values())
    bss = "section .bss\n" + "".join(
        f"{name}: resb {len(data)}\n" for name, (_, data) in pools.items()
    )
    stripped = text
    for name, (original, _) in pools.items():
        if name != _SEQUENCE:
            stripped = stripped.replace(original, "")

    def decode(payload, code, padding=0):
        reserve = bss + (f"    resb {padding}\n" if padding else "")
        asm = stripped.replace(pools[_SEQUENCE][0], reserve + "section .data\n" + payload)
        return asm.replace(_ENTRY, code + _ENTRY)

    results["rle"] = decode(
        "packed_events:\n" + _db(_rle(raw)) + "packed_end:\n",
        """    mov esi, packed_events
    mov edi, sequences
.unpack:
    lodsb
    movzx ecx, al
    test al, al
    jns .verbatim
    neg cl
    lodsb
    rep stosb
    jmp .advance
.verbatim:
    rep movsb
.advance:
    cmp esi, packed_end
    jb .unpack
"""
    )
    best = _dictionary(raw)
    if best:
        _, width, size, indices, dictionary = best
        read = {1: "movzx eax, byte", 2: "movzx eax, word", 4: "mov eax, dword"}[width]
        results["subsequence"] = decode(
            "phrase_ids:\n" + _db(indices) + "phrase_data:\n" + _db(dictionary),
            f"""    mov edx, phrase_ids
    mov edi, sequences
.phrase:
    {read} [edx]
    add edx, {width}
    imul eax, eax, {size}
    lea esi, [phrase_data + eax]
    mov ecx, {size}
    rep movsb
    cmp edx, phrase_data
    jb .phrase
""", -len(raw) % size,
        )
    return results
