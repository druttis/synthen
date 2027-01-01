"""Specialize the raw Synthen sequencer, retaining its render ABI."""

import re


def _no_off(source, settings):
    """Only trust plain, complete note pools. Velocity 121 is not OFF."""
    for kind, width in (("note", 1), ("full", 2)):
        count = settings[f"NUM_{kind.upper()}_PATTERNS"]
        if not count:
            continue
        pool = re.search(rf"^{kind}_pattern_pool:\n((?: +db [0-9, ]+\n)+)", source, re.M)
        if not pool:
            return False
        data = list(map(int, re.findall(r"\d+", pool[1])))
        if len(data) != count * settings["BLOCK_ROWS"] * width or any(note > 120 for note in data[::width]):
            return False
    return True


def _events(source, settings):
    # One physical slot: note-on always replaces the previous gate. The
    # single-voice template already checks the held gate on explicit OFF.
    if settings["MAX_VOICES"] == 1 and "%define SINGLE_VOICE " not in source:
        source = source.replace("%assign SEQ_DEN ", "%define SINGLE_VOICE 1\n%assign SEQ_DEN ")
    if _no_off(source, settings):
        source = re.sub(
            r"    cmp dl, 255\n    jne \.note_on\n[^:]*?\n\.note_on:\n", "", source
        )
        source = re.sub(r"    cmp dl, 255\n    je \.next_track[^\n]*\n", "", source)
    if settings["MAX_VOICES"] > 1 and settings["MAX_VOICES"].bit_count() == 1:
        source = source.replace(
            "    cmp ecx, MAX_VOICES\n    jb .allocated\n    xor ecx, ecx\n.allocated:",
            "    and ecx, MAX_VOICES - 1",
        )
    return source


def _unused_fx_inputs(source, settings):
    """Drop stores only for fields absent from all FX and Global readers."""
    # Global prefixes may read the previous frame before any track runs.
    refs = re.findall(
        r"^    ; (track|FX|Global) [^\n]+\n    d[bwd] (patch_\d+) - patches_data( \+ \d+)?$",
        source, re.M,
    )
    if len(refs) != len(re.findall(r"patch_\d+ - patches_data", source)) or len(refs) < (
        settings["NUM_TRACKS"] + settings["NUM_LANES"]
    ):
        return ()
    table = re.search(r"^node_table:\n((?: +dd node_\w+\n)+)node_end:", source, re.M)
    if not table:
        return ()
    labels = re.findall(r"dd (node_\w+)", table[1])
    definitions = dict(re.findall(r"^%define (OP_\w+) (\w+)$", source, re.M))
    roots = set()
    for role, name, prefix in refs:
        if role == "track" and not prefix:
            continue
        patch = re.search(rf"^{name}:\n((?: +d[bd] [^\n]*\n)+)", source, re.M)
        if not patch or "OP_END" not in patch[1]:
            return ()
        for op in re.findall(r" +d[bd] (OP_\w+)", patch[1]):
            if role == "track" and op == "OP_END":
                break
            value = definitions.get(op, "")
            if not value.isdecimal():
                value = definitions.get(value, "")
            if not value.isdecimal() or int(value) >= len(labels):
                return ()
            roots.add(labels[int(value)])
    # Include every locally shared tail and resume routine, even when only
    # one tail is used. Keep all stores on an unfamiliar call or layout.
    fields = {"gate", "note", "trigger", "velocity"}
    for label in roots - {"node_end", "node_active"}:
        match = re.search(rf"^{label}:\n(.*?)(?=^node_\d+:|^; The render entry|\Z)", source, re.M | re.S)
        if not match or not match[1].rstrip().endswith(("jmp vm_next", "    ret")):
            return ()
        body = match[1]
        for target in re.findall(r"^ +(?:call|j\w+|loop) +(\S+)", body, re.M):
            if not target.startswith(".") and f"\n{target}:" not in body and target not in (
                "vm_next", "random_float", "vm_round", "vm_exp2", "vm_floor",
                "vm_fract", "vm_afract", "vm_sin", "vm_to_int",
            ):
                return ()
        fields.difference_update(re.findall(r"frame_(\w+)", body))
    return fields


def _lanes(source, settings):
    before, marker, after = source.partition("; Add the previous sample's delayed sends")
    if not marker:
        return source
    for field in _unused_fx_inputs(source, settings):
        after = re.sub(rf"^    mov (?:dword )?\[frame_{field}\], [^\n]+\n", "", after, flags=re.M)
    # After the track and delayed-send loops ESI no longer holds a live slot.
    # Copy two consecutive floats without changing their bit patterns.
    after = after.replace(
        "    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8]\n"
        "    mov [frame_input], ecx\n"
        "    mov ecx, [lane_inputs + eax*8 - NUM_TRACKS*8 + 4]\n"
        "    mov [frame_input + 4], ecx",
        "    push edi\n    mov edi, frame_input\n"
        "    lea esi, [lane_inputs + eax*8 - NUM_TRACKS*8]\n"
        "    movsd\n    movsd\n    pop edi",
    )
    return before + marker + after


def variants(source: str) -> dict[str, str]:
    """One combined candidate. Skip unfamiliar/preprocessed ASM."""
    asm = source.replace("\r\n", "\n")
    settings = {k: int(v) for k, v in re.findall(r"^%define (\w+) (\d+)$", asm, re.M)}
    if not {"NUM_TRACKS", "NUM_LANES", "MAX_VOICES", "BLOCK_ROWS",
            "NUM_NOTE_PATTERNS", "NUM_FULL_PATTERNS"} <= settings.keys():
        return {}
    if "seq_render:\n" not in asm or "%assign SEQ_DEN " not in asm:
        return {}
    candidate = _lanes(asm, settings)
    if settings["NUM_TRACKS"]:
        candidate = _events(candidate, settings)
    return {"player": candidate} if candidate != asm else {}
