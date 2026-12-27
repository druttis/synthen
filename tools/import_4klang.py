"""Convert the supported monophonic subset of a 4klang .inc to a Synthen graph.

Supports a 44.1 kHz single-voice-per-track export, integer BPM, four rows
per beat, ENV-first instruments with OUT, and a final Global FX patch.
FST_SET, one global first-envelope decay modulation, mono VCO/VCF,
one- and eight-tap delays, stereo pan, send and ACC are supported.
Reads data declarations only. Does not assemble or execute the input.
The goal is the previous Synthen import's sound, including its envelope,
pitch, send and timing conventions, not a bit-exact 4klang emulator.
"""

import argparse
import json
import re
import struct
from pathlib import Path


def decimal(x):
    # The earlier import rounded generated coefficients to 12 decimal places.
    return format(x, ".12f").rstrip("0").rstrip(".") or "0"


def changed(x):
    return struct.pack("f", x) != struct.pack("f", float(decimal(x)))


def label(name, i):
    return dict(name=name, rgb=[100 + i * 43 % 150, 125 + i * 75 % 115, 200 - i * 37 % 100])


def operation_rows(block):
    """Match literal macro arguments, not expressions in assembly source."""
    fields = {
        "ENV": "ATTAC DECAY SUSTAIN RELEASE GAIN",
        "VCO": "TRANSPOSE DETUNE PHASE GATES COLOR SHAPE GAIN FLAGS",
        "FST": "AMOUNT DEST",
        "FSTG": "AMOUNT DEST",
        "FOP": "OP",
        "FLD": "VALUE",
        "PAN": "PANNING",
        "VCF": "FREQUENCY RESONANCE VCFTYPE",
        "DLL": "PREGAIN DRY FEEDBACK DAMP FREQUENCY DEPTH DELAY COUNT",
        "ACC": "ACCTYPE",
        "OUT": "GAIN AUXSEND",
    }
    allowed = {
        "VCFTYPE": r"LOWPASS|HIGHPASS|BANDPASS|PEAK",
        "FLAGS": r"SINE|TRISAW|PULSE|NOISE",
        "OP": r"FOP_(?:XCH|ADDP|ADDP2|MULP|LOADNOTE)",
        "ACCTYPE": r"AUX|OUTPUT",
        "GATES": r"0",
        "DEST": r"\d+\*MAX_UNIT_SLOTS\+\d+\+FST_SET(?:\+FST_POP)?",
    }
    for line in block.strip().splitlines():
        if not line.strip():
            continue
        match = re.fullmatch(r"GO4K_(\w+)\s+(.+)", line.strip())
        if not match or match[1] not in fields:
            raise ValueError(f"Unknown operation: {line}")
        op = match[1]
        args = [x.strip() for x in match[2].split(",")]
        keys = fields[op].split()
        if len(args) != len(keys):
            raise ValueError(f"Unexpected arguments for {op}")
        for key, arg in zip(keys, args):
            if key == "DEST" and op == "FSTG":
                if not re.fullmatch(REMOTE, arg):
                    raise ValueError("Expected remote first-envelope decay modulation")
                continue
            value = allowed.get(key, r"\d+")
            if not re.fullmatch(rf"{key}\((?:{value})\)", arg):
                raise ValueError(f"Unsupported {op} argument {arg}")
            if key not in allowed and numbers(arg)[0] > 128:
                raise ValueError(f"Invalid control value {arg}")
        yield op, ",".join(args)


REMOTE = (
    r"DEST\(\((\d+)\*go4k_instrument\.size\*MAX_VOICES/4\)"
    r"\+\(0\*MAX_UNIT_SLOTS\+4\)\+\(go4k_instrument\.workspace/4\)\+FST_SET\)"
)


def numbers(row):
    return [int(value) for value in re.findall(r"\d+", row)]


def byte_list(row, hold=False):
    items = [item.strip() for item in row.strip().removesuffix(",").split(",")]
    if hold:
        items = ["1" if item == "HLD" else item for item in items]
    if not all(item.isdecimal() for item in items):
        raise ValueError(f"Expected a list of literal bytes: {row}")
    return [int(item) for item in items]


def delay(values, times, controls):
    rate, depth, start, count = values[4:]
    taps = times[start:start + count]
    if len(taps) != count or count not in (1, 8) or min(taps) < 1 or max(taps) > 65535:
        raise ValueError("Invalid delay tap range")
    declarations = [
        "state float y; state float lfo; state float dc; state float prev;",
        "state int offset; state float step;",
    ]
    controls.update(rate=rate, depth=depth)
    lines = [
        "y = x * dry;",
        "step = ((rate * rate) * (rate * rate)) / 1024;",
    ]
    # The earlier import rounded very small increments before f32 conversion.
    for i in range(1, 129):
        step = (i / 128)**4 / 1024
        if changed(step):
            lines.append(f"if p_rate == {i} {{ step = {decimal(step)}; }}")
    lines += ["lfo = fract(lfo + step);",
              "offset = int(0.5 + (1 + sin(TAU * lfo)) * ((depth * depth) * (depth * depth) * 1024));"]
    for k, size in enumerate(taps):
        # Give all single delays the same DSP type. Set the actual wrap
        # point with a per-node sample count, independent of buffer capacity.
        capacity = 65535 if len(taps) == 1 else size
        if len(taps) == 1:
            controls["length"] = size
            size = "length"
        declarations.extend([
            f"state float buf{k}[{capacity}];",
            f"state float tap{k}; state float damped{k};",
            f"state int i{k}; state int r{k};",
        ])
        # Preserve the old fixed-size array's one-wrap-then-zero semantics
        # even after shortening a line with samples still in its old tail.
        read = f"tap{k} = buf{k}[r{k}];"
        if count == 1:
            read = f"if r{k} >= length {{ tap{k} = 0; }} else {{ {read} }}"
        lines.append(f"""if i{k} >= {size} {{ i{k} = 0; }}
r{k} = i{k} + offset;
if r{k} >= {size} {{ r{k} = r{k} - {size}; }}
{read}
y = y + tap{k};
damped{k} = tap{k} * (1 - damp) + damped{k} * damp;
buf{k}[i{k}] = x * (pre * pre) + damped{k} * feedback;
i{k} = i{k} + 1;""")
    lines.extend(["dc = y - prev + 0.99609375 * dc;", "prev = y;", "value = dc;"])
    return "\n".join(declarations + lines)


def oscillator(wave, pitch_modulated):
    if wave == "NOISE":
        body = "if sounding { wave = random(); } else { wave = 0; }"
    else:
        high, low = {
            "SINE": ("sin(TAU * pos / color)", "0"),
            "TRISAW": ("2 * pos / color - 1", "2 * (1 - pos) / (1 - color) - 1"),
            "PULSE": ("1", "-1"),
        }[wave]
        step = (
            "step = 0.000092696138 * exp2((note + "
            "(128 * transpose - 64 + 2 * detune - 1) + 128 * pitchMod) / 12);"
        )
        if not pitch_modulated:
            step = "if t && g { " + step + " }"
        body = f"""nin note;
gtin g, t;
state float ph; state float pos; state float color; state float step;
if t && g {{ ph = 0; }}
{step}
ph = fract(ph + step);
pos = fract(ph + phaseOffset);
color = baseColor + colorMod;
if pos <= color {{ wave = {high}; }} else {{ wave = {low}; }}"""
    return f"""state float wave; state float shape;
{body}
shape = min(0.99999, max(0.00001, baseShape + shapeMod));
value = wave * shape / (1 - shape + (2 * shape - 1) * abs(wave)) * (gain + gainMod);"""


def envelope(main, remote, release, controls):
    loss = 2 ** (-24 * release / 128)
    if changed(loss):
        decrement = decimal(loss)
    else:
        controls["release"] = release
        decrement = "exp2(-24 * release)"
    declarations = ""
    if main:
        declarations = """out sounding;
out tail;
aout live;
state float running;
"""
    if remote:
        declarations += "if t && g { remoteDecay = 0; }\n"
    body = f"""gtin g, t;
state float e; state float stage;
{declarations}if t && g {{ e = 0; stage = 0; }}
if g {{
    if stage == 0 {{
        e = min(1, e + exp2(-24 * (attack + attackMod)));
        if e >= 1 {{ stage = 1; }}
    }} else {{
        e = max(sustain, e - exp2(-24 * (decay + {'remoteDecay' if remote else 'decayMod'})));
    }}
}} else {{ e = max(0, e - {decrement}); }}
value = e * (gain + gainMod);"""
    if main:
        body += """
live = 1;
if t && g { running = 1; }
sounding = running;
if g == 0 && e <= 0 { running = 0; }
tail = running;"""
    return body


def graph(ops, times, fx, remote):
    # Stack entries point at an operation and one of its visible outputs.
    # XCH changes just the routing, so resolve operation indices after wiring.
    stack, nodes, wires, ids = [], [], [], {}
    mods = {}
    for j, (op, row) in enumerate(ops):
        if op == "FST":
            _, dest, slot = numbers(row)
            if (dest, slot) in mods or "FST_SET" not in row:
                raise ValueError("Only single-writer FST_SET is supported")
            mods[dest, slot] = (j, 0)
    if not ops or ops[-1][0] != "OUT" or any(op == "OUT" for op, _ in ops[:-1]):
        raise ValueError("Expected one final OUT")
    if not fx and ops[0][0] != "ENV":
        raise ValueError("A voice must start with ENV")
    used = set()
    for j, (op, row) in enumerate(ops):
        a = numbers(row)
        name = "4K " + op
        inputs, controls = {}, {}
        outputs = ["value"]

        def mod(key, slot):
            ref = mods.get((j, slot))
            inputs[key] = ref
            if ref:
                used.add((j, slot))

        if op == "ENV":
            mod("gainMod", 2)
            mod("attackMod", 3)
            external = remote and j == 0
            if not external:
                mod("decayMod", 4)
            controls.update(attack=a[0], decay=a[1], sustain=a[2], gain=a[4])
            name += (" Main" if j == 0 else "") + (" Remote" if external else "")
            body = envelope(j == 0, external, a[3], controls)
            if "release" not in controls:
                name += f" R{a[3]}"
        elif op == "FST":
            inputs["x"] = stack[-1]
            controls["amount"] = a[0]
            if "FST_POP" in row:
                stack.pop()
            outputs = ["modulation"]
            raw = "x * (2 * amount - 1)"
            if a[1] > j:
                body = f"modulation = {raw};"
            elif inputs["x"][0] == a[1]:
                # In a direct feedback loop graph traversal already reads
                # the previous sample. Reset just like a fresh modulation slot.
                name += " Feedback"
                body = f"gtin g, t;\nif t && g {{ modulation = 0; }} else {{ modulation = {raw}; }}"
            else:
                name += " Delayed"
                body = f"""gtin g, t;
state float last;
if t && g {{ modulation = 0; }} else {{ modulation = last; }}
last = {raw};"""
        elif op == "FSTG":
            inputs.update(x=stack[-1], sounding=(0, 1))
            controls["amount"] = a[0]
            outputs = []
            body = "if sounding { remoteDecay = x * (2 * amount - 1); }"
        elif op == "FLD":
            controls["amount"] = a[0]
            mod("levelMod", 0)
            body = "value = (2 * amount - 1) + levelMod;"
        elif op == "VCO":
            wave = re.search(r"FLAGS\((\w+)\)", row)[1]
            name += " " + wave
            if wave == "NOISE":
                inputs["sounding"] = (0, 1)
            else:
                mod("pitchMod", 1)
                mod("colorMod", 5)
                controls.update(transpose=a[0], detune=a[1], phaseOffset=a[2], baseColor=a[4])
            mod("shapeMod", 6)
            mod("gainMod", 7)
            controls.update(baseShape=a[5], gain=a[6])
            if inputs.get("pitchMod"):
                name += " FM"
            body = oscillator(wave, bool(inputs.get("pitchMod")))
        elif op == "FOP":
            kind = re.fullmatch(r"OP\(FOP_(\w+)\)", row)[1]
            name += " " + kind
            if kind == "XCH":
                stack[-1], stack[-2] = stack[-2], stack[-1]
                continue
            if kind == "LOADNOTE":
                # When this signal feeds the first ENV, DFS evaluates it
                # before ENV. Read the previous end-of-sample liveness then.
                previous = any(dest == 0 and k > j for (dest, _), (k, _) in mods.items())
                inputs["active"] = (0, 2 if previous else 1)
                body = "nin note;\ngtin g, t;\nvalue = note * 0.0078125 * (g || active);"
            elif kind == "ADDP2":
                inputs.update(l2=stack.pop(), r2=stack.pop(), l1=stack.pop(), r1=stack.pop())
                outputs = ["r", "l"]
                body = "r = r1 + r2;\nl = l1 + l2;"
            else:
                inputs.update(x=stack.pop(), y=stack.pop())
                sign = {"MULP": "*", "ADDP": "+"}[kind]
                body = f"value = x {sign} y;"
        elif op == "VCF":
            mode = re.search(r"VCFTYPE\((\w+)\)", row)[1]
            name += " " + mode
            inputs["x"] = stack.pop()
            mod("cutoffMod", 4)
            controls.update(cutoff=a[0], resonance=a[1])
            selected = {"LOWPASS": "lo", "HIGHPASS": "hi", "BANDPASS": "band", "PEAK": "lo - hi"}[mode]
            reset = "" if fx else "gtin g, t;\nif t && g { lo = 0; band = 0; }\n"
            if fx:
                name += " FX"
            body = f"""state float lo; state float band; state float hi; state float q;
{reset}q = cutoff + cutoffMod;
q = q * q;
lo = lo + q * band;
hi = x - lo - resonance * band;
band = band + q * hi;
value = {selected};"""
        elif op == "PAN":
            inputs["x"] = stack.pop()
            controls["pan"] = a[0]
            outputs = ["r", "l"]
            body = "r = x * pan;\nl = x * (1 - pan);"
        elif op == "ACC":
            outputs = ["r", "l"]
            if row == "ACCTYPE(AUX)":
                name += " AUX"
                body = "r = sendR;\nl = sendL;"
            elif row == "ACCTYPE(OUTPUT)":
                name += " OUTPUT"
                body = "audioin dryL, dryR;\nr = dryR;\nl = dryL;"
            else:
                raise ValueError("Unsupported ACC")
        elif op == "DLL":
            inputs["x"] = stack.pop()
            controls.update(pre=a[0], dry=a[1], feedback=a[2], damp=a[3])
            name += f" {a[6]}x{a[7]}" if a[7] != 1 else ""
            body = delay(a, times, controls)
        elif op == "OUT":
            inputs.update(l=stack.pop(), r=stack.pop())
            outputs = []
            controls.update(gain=a[0], level=20 if fx else 64)
            if fx:
                name += " FX"
                send = "sendL = 0;\nsendR = 0;"
            else:
                controls["aux"] = a[1]
                send = """if aux {
    sendL = sendL + l * (2 * aux) * level;
    sendR = sendR + r * (2 * aux) * level;
}"""
            body = f"""audioout left, right;
{send}
left = l * (2 * gain) * level;
right = r * (2 * gain) * level;"""
        else:
            raise ValueError(f"Unknown operation {op}")

        ids[j] = len(nodes)
        declarations = [f'label "{name}";']
        for port, (key, ref) in enumerate(inputs.items()):
            declarations.append(f"in {key};")
            if ref is not None:
                wires.append({"from": ref[0], "output": ref[1], "to": j, "input": port})
        for key in controls:
            if key == "length":
                declarations.append('param length "Samples" [1, 65535] = 1000;')
                continue
            declarations.append(f'param p_{key} "{key}" [0, 128] = 64;')
            body = re.sub(rf"\b{key}\b", f"(float(p_{key}) * 0.0078125)", body)
        declarations.extend(f"out {key};" for key in outputs)
        if op != "FST":
            stack.extend((j, port) for port in range(len(outputs)))
        nodes.append(dict(
            type_name=name, mode="Compact", unit="Code",
            x=48 + 212 * (len(nodes) % 5), y=64 + 220 * (len(nodes) // 5),
            values=[0] * len(inputs) + list(controls.values()),
            source="\n".join(declarations + [body]),
        ))
    if stack or used != mods.keys():
        raise ValueError("Unbalanced stack or unsupported modulation destination")
    for wire in wires:
        for key in ("from", "to"):
            wire[key] = ids[wire[key]]
    return dict(nodes=nodes, wires=wires)


def convert(src):
    src = re.sub(r";[^\n]*", "", src)
    def define(name):
        match = re.search(r"^%define\s+" + name + r"\s+([0-9.]+)\s*$", src, re.M)
        if not match:
            raise ValueError(f"Missing numeric define {name}")
        return match[1]

    if int(define("MAX_VOICES")) != 1 or int(define("SAMPLE_RATE")) != 44100:
        raise ValueError("Requires monophonic voices and 44.1 kHz")
    count = int(define("MAX_INSTRUMENTS"))
    shift = int(define("PATTERN_SIZE_SHIFT"))
    bpm = float(define("BPM"))
    if not bpm.is_integer() or not 30 <= bpm <= 300 or not 0 <= shift <= 8:
        raise ValueError("Unsupported tempo or pattern size")
    rows = 1 << shift
    patterns = re.search(r"^go4k_patterns\s+(.*?)^go4k_patterns_end", src, re.S | re.M)
    if not patterns:
        raise ValueError("Missing pattern pool")
    pool = []
    for line in patterns[1].strip().splitlines():
        if line.strip():
            args = line.split(maxsplit=1)
            if len(args) != 2 or args[0] != "db":
                raise ValueError("Expected a db pattern row")
            pool.append(byte_list(args[1], hold=True))
    lists = re.findall(r"^(Instrument\d+)List\s+db(.*)", src, re.M)
    orders = [byte_list(s) for _, s in lists]
    times = [int(x) for x in re.findall(r"^\s*dw\s+(\d+)", src.split("_go4k_delay_times")[-1], re.M)]
    blocks = re.findall(r"^GO4K_BEGIN_PARAMDEF\((\w+)\)(.*?)GO4K_END_PARAMDEF", src, re.S | re.M)
    num_patterns = int(define("MAX_PATTERNS"))
    if (count < 1 or len(orders) != count or len(blocks) != count + 1 or blocks[-1][0] != "Global"
            or num_patterns < 1 or any(len(o) != num_patterns for o in orders)
            or any(len(p) != rows or max(p) > 120 for p in pool)
            or any(p >= len(pool) for order in orders for p in order)
            or [n for n, _ in lists] != [n for n, _ in blocks[:-1]]):
        raise ValueError("Inconsistent pattern or instrument counts")
    remote = re.findall(REMOTE, src)
    if len(remote) > 1:
        raise ValueError("Only one remote decay modulation is supported")
    remote = f"Instrument{remote[0]}" if remote else None
    if remote and remote not in dict(lists):
        raise ValueError("Missing remote modulation target")
    instruments = []
    for name, block in blocks:
        ops = list(operation_rows(block))
        try:
            instruments.append(graph(ops, times, name == "Global", name == remote))
        except IndexError as error:
            raise ValueError(f"Stack underflow in {name}") from error

    project = dict(
        sample_rate=44100, bpm=int(bpm), voice_management=False,
        rows_per_beat=4, rows=rows,
        patches=[dict(name="4K " + name) for name, _ in blocks],
        tracks=[dict(label=label(name, i), patch=i, destination=0)
                for i, (name, _) in enumerate(blocks[:-1])],
        lanes=[dict(patch=count, destination=None)], sections=[], patterns=[], sequence=[],
        project_code="global float sendL;\nglobal float sendR;\nglobal float remoteDecay;",
    )
    held = [False] * count
    seen = {}
    for pos, ids in enumerate(zip(*orders)):
        columns = []
        for i, p in enumerate(ids):
            col = []
            for n in pool[p]:
                code = n if n > 1 else 121 if n == 0 and held[i] else 0
                if n != 1:
                    held[i] = n > 1
                col.append(dict(code=code, velocity=0))
            columns.append(col)
        key = tuple(tuple(cell["code"] for cell in col) for col in columns)
        if key not in seen:
            seen[key] = len(seen)
            project["patterns"].append(dict(label=label(f"Pattern {pos+1:02}", pos), columns=columns))
        project["sequence"].append(seen[key])
    return dict(version=2, project=project, instruments=instruments)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--labels-from", type=Path,
                        help="Reuse names and colors from a previous import")
    args = parser.parse_args()
    try:
        data = convert(args.source.read_text(encoding="utf-8-sig"))
        if args.labels_from:
            labels = json.loads(args.labels_from.read_text(encoding="utf-8-sig"))["project"]
            for key, field in (("tracks", "label"), ("patches", "name"), ("patterns", "label")):
                for new, old in zip(data["project"][key], labels[key], strict=True):
                    new[field] = old[field]
        with args.output.open("x", encoding="utf-8") as file:
            json.dump(data, file, indent=2)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
