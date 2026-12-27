"""Specialize the Synthen x87 node stream at export time.

Only accept the encoder's closed node, tail and continuation forms. The
ordinary dispatch player is still the reference for the full PCM comparison.
"""
import re
import struct

END = "; The render entry point clears this state"


class Unsupported(ValueError):
    """The source cannot be specialized by this pass."""


def _check(condition):
    if not condition:
        raise Unsupported("unexpected Synthen assembly layout")


def _records(text):
    """Yield named opcodes and raw operand bytes. Never scan operands for END."""
    text = re.sub(r"^    db 255\n    dd (OP_\w+)$", r"    db \1", text, flags=re.M)
    name = None
    data = bytearray()
    for line in text.splitlines():
        line = line.partition(";")[0].strip()
        if not line:
            continue
        _check(line.startswith("db "))
        if line.startswith("db OP_"):
            if name:
                yield name, bytes(data)
            name, data = line[3:], bytearray()
        else:
            _check(name is not None)
            data.extend(map(int, line[3:].split(",")))
    _check(name == "OP_END" and not data)
    yield name, b""


def _active(args):
    _check(args and args[0] + 2 == len(args))
    code = [f"    mov edx, [edi+{args[1]*4}]"]
    code.extend(f"    or edx, [edi+{i*4}]" for i in args[2:])
    # Both signs of zero mean inactive. MOVZX preserves the flags from ADD.
    code.extend(["    add edx, edx", "    setnz cl", "    movzx ecx, cl",
                 "    mov [frame_active], ecx"])
    return "\n".join(code)


class Compiler:
    def __init__(self, source):
        self.ops = dict(re.findall(r"^%define (OP_\w+) (\w+)$", source, re.M))
        labels = source.split("node_table:\n")[1].split("node_end:\n")[0]
        self.table = re.findall(r"^    dd (node_\w+)$", labels, re.M)
        self.pool = {int(word, 16): name for name, word in
                     re.findall(r"^(literal_\d+): dd (0x\w+)$", source, re.M)}
        self.extra = []
        self.serial = 0
        self.routines = {}
        # Separate local scopes, including both sides of a resume call.
        parts = re.split(r"^((?:node|tail|exit|common|resume)_\d+):\n",
                         source.split(END)[0], flags=re.M)
        for label, body in zip(parts[1::2], parts[2::2]):
            self.routines[label] = body.strip("\n").splitlines()

    def literal(self, value):
        if value not in self.pool:
            label = f"direct_value_{len(self.extra)}"
            self.pool[value] = label
            self.extra.append(f"{label}: dd 0x{value:08x}\n")
        return f"[ebx+{self.pool[value]}-vm_tmp]"

    def resolve(self, name):
        key = self.ops[name]
        return self.table[int(self.ops.get(key, key))]

    def node(self, label, args):
        # The source player advances ESI by a fixed byte count at the end
        # of each segment. Resolve these advances once per instantiation.
        cursor = 0
        lines = []

        def read(index, width, signed=False):
            start = cursor + index
            _check(start + width <= len(args))
            return int.from_bytes(args[start:start+width], "little", signed=signed)

        def emit(key, depth=0):
            nonlocal cursor
            _check(depth <= 4)
            self.serial += 1
            scope = f".d{self.serial}_"
            body = self.routines[key]
            for i, line in enumerate(body):
                op = line.strip()
                if op in ("ret", "jmp vm_next"):
                    _check(i == len(body)-1)
                    return
                if op in ("lodsb", "lodsd"):
                    width = 1 if op == "lodsb" else 4
                    which = read(0, width)
                    cursor += width
                    choices = ["tail_" + key.split("_")[1]]
                    for n in range(i+1, len(body), 2):
                        _check(body[n].strip() == f"cmp {'al' if width == 1 else 'eax'}, {len(choices)}")
                        _check(body[n+1].startswith("    je tail_"))
                        choices.append(body[n+1].split()[1])
                    emit(choices[which], depth+1)
                    return
                if op.startswith("call common_"):
                    emit(op[5:], depth+1)
                    continue
                if op.startswith("call resume_"):
                    _check(i == len(body)-1)
                    emit(op[5:], depth+1)
                    emit("exit_" + key.split("_")[1], depth+1)
                    return
                if op.startswith("add esi, "):
                    cursor += int(op[9:])
                    continue
                if op.startswith("syn_normalized "):
                    byte = read(int(op.split()[1]), 1)
                    signed = byte - 256 if byte >= 128 else byte
                    bits, = struct.unpack("<I", struct.pack("<f", signed / 128))
                    line = f"    fld dword {self.literal(bits)}"
                elif hit := re.fullmatch(r"mov([zs])x (e[acd]x), (byte|word) \[esi(?:\+(\d+))?\]", op):
                    value = read(int(hit[4] or 0), 1 if hit[3] == "byte" else 2, hit[1] == "s")
                    line = f"    mov {hit[2]}, {value}"
                elif hit := re.search(r"dword (\[esi(?:\+(\d+))?\])", op):
                    line = line.replace(hit[1], self.literal(read(int(hit[2] or 0), 4)))
                _check("esi" not in line and "lods" not in line)
                lines.append(re.sub(r"(?<!\w)\.(?=[a-zA-Z])", scope, line))
            raise Unsupported("unterminated node")

        emit(label)
        _check(cursor == len(args))
        return "\n".join(lines)

    def patches(self, source):
        code = []
        patches = re.split(r"^(patch_\d+):\n", source, flags=re.M)
        for name, body in zip(patches[1::2], patches[2::2]):
            records = list(_records(body))
            for i, (op, args) in enumerate(records):
                if i == 0 or records[i-1][0] == "OP_END":
                    code.append(f"{name}{'_voice' if i else ''}:")
                label = self.resolve(op)
                if label == "node_end":
                    _check(not args)
                    code.append("    ret")
                elif label == "node_active":
                    code.append(_active(args))
                else:
                    code.append(self.node(label, args))
        return "\n".join(code) + "\n\n"


def direct(source):
    """Replace each section's stream offset by one patch entry pointer."""
    source = source.replace("\r\n", "\n")
    _check("literal_bytes:" not in source and "vm_tmp: dq" in source)
    _check("outline_" not in source and " equ patches_data" not in source)
    before, body = source.split("\npatches_data:\n")
    records, player = body.split("patches_end:\n")
    player, nodes = player.split("\nnode_table:\n")
    _, sequencer = nodes.split(END)
    compiler = Compiler(source)
    code = compiler.patches(records)

    def entry(match):
        name = match[1] + ("_voice" if match[2] else "")
        _check(name + ":" in code)
        return "    dd " + name

    before = re.sub(r"^    d[bwd] (patch_\d+) - patches_data( \+ \d+)?$",
                    entry, before, flags=re.M)
    before = re.sub(r"^%define PATCH_BYTES \d+$", "%define PATCH_BYTES 4", before, flags=re.M)
    before = re.sub(r"^(?:%define (?:OP_\w+|USE_SCALE|USE_NORMALIZED) |; (?:opcode-histogram|patch-bytes): ).*\n",
                    "", before, flags=re.M)
    player = re.sub(r"%ifdef USE_NORMALIZED\n.*?%endif\n", "", player, flags=re.S)
    player = re.sub(r"%ifdef USE_SCALE\n.*?%endmacro\n%endif\n", "", player, flags=re.S)
    player = player.replace("    add esi, patches_data\n", "")
    player = player.replace("    call vm_run\n", "    mov ebx, vm_tmp\n    call esi\n")
    _check("patches_data" not in before+player)
    head, tail = player.rsplit("section .text", 1)
    _check(not tail.strip())
    return before + "\n" + head + "".join(compiler.extra) + "\nsection .text\n" + code + END + sequencer


def _stack(body):
    """Fold adjacent loads into a consumer, never crossing a branch or rounding store."""
    body = re.sub(r"^    fld dword (\[[^\]\n]+\])\n    f(add|sub|mul|div)p st1, st0$",
                  r"    f\2 dword \1", body, flags=re.M)
    # FSTP here writes an unmodified value just loaded from f32. Preserve the
    # state write but keep its exact value on the stack for the next node.
    return re.sub(r"^(    fld dword \[[^\]\n]+\]\n)    fstp dword (\[edi[+-]\d+\])\n    fld dword \2$",
                  r"\1    fst dword \2", body, flags=re.M)


def _math(body, source):
    """x*2 and x+x round identically for finite inputs, including signed zeros."""
    for name in re.findall(r"^((?:literal|direct_value)_\d+): dd 0x40000000$", source, re.M):
        factor = f"dword [ebx+{name}-vm_tmp]"
        body = body.replace(f"    fmul {factor}\n", "    fadd st0, st0\n")
        body = re.sub(r"^    fld " + re.escape(factor) +
                      r"\n(    fld dword \[[^\]\n]+\]\n)?    fmulp st1, st0$",
                      r"\1    fadd st0, st0", body, flags=re.M)
    return body


def _registers(body):
    """EDI remains the voice base across every node. ECX/EDX are scratch."""
    def store(hit):
        slot = int(hit[1])
        return "" if slot >= 256 else f"    fstp dword [edi+{4*slot}]\n"

    # A generated pass-through flag is the high byte of a stack-link index.
    body = re.sub(r"^    mov ecx, (\d+)\n    test ch, ch\n    jnz (\.\w+)\n"
                  r"    fstp dword \[edi\+ecx\*4\]\n\2:\n", store, body, flags=re.M)
    body = re.sub(r"^    mov ecx, (\d+)\n    ((?:f(?:ld|stp) dword |mov ))\[edi\+ecx\*4\]",
                  lambda m: f"    {m[2]}[edi+{int(m[1])*4}]", body, flags=re.M)
    # Specialize the voice-relative base and reuse EDI when the generated
    # address fits in a short displacement. A branch, call or clobber cuts
    # the live range. Drop the LEA only if all paths reach a new definition.
    body = re.sub(r"^    mov edx, (\d+)\n    lea edx, \[edi\+edx\*4\]$",
                  lambda m: f"    lea edx, [edi+{int(m[1])*4}]", body, flags=re.M)
    lines = body.splitlines(keepends=True)
    for i, line in enumerate(lines):
        match = re.fullmatch(r"    lea edx, \[edi\+(\d+)\]\n", line)
        if not match:
            continue
        base = int(match[1])
        replacements = []
        for j in range(i+1, len(lines)):
            line = lines[j]
            if line.startswith(("    ret", "    lea edx, [edi+", "    mov edx, [edi+")):
                lines[i] = ""
                for pos, replacement in replacements:
                    lines[pos] = replacement
                break
            if not line.startswith("    f"):
                break
            ref = re.search(r"\[edx([+-]\d+)\]", line)
            if ref:
                offset = base + int(ref[1])
                if not -128 <= offset <= 127:
                    break
                replacements.append((j, line.replace(ref[0], f"[edi{offset:+d}]")))
            elif "edx" in line:
                break
    return "".join(lines)


def variants(source: str) -> dict[str, str]:
    source = source.replace("\r\n", "\n")
    result = {}
    if END not in source or "\nnode_table:\n" not in source:
        return result

    def add(name, text, label, *passes):
        start = text.index(label)
        stop = text.index(END)
        body = text[start:stop]
        for transform in passes:
            body = _math(body, text) if transform is _math else transform(body)
        if body != text[start:stop]:
            result[name] = text[:start] + body + text[stop:]

    add("stack", source, "\nnode_table:\n", _stack)
    add("math", source, "\nnode_table:\n", _math)
    try:
        compiled = direct(source)
    except (ValueError, KeyError, IndexError):
        return result
    result["direct"] = compiled
    add("direct-stack", compiled, "\npatch_0:\n", _stack)
    add("direct-registers", compiled, "\npatch_0:\n", _registers)
    add("direct-all", compiled, "\npatch_0:\n", _registers, _stack, _math)
    return result
