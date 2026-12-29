"""Convert the supported monophonic subset of a 4klang .inc to a Synthen graph.

Supports a 44.1 kHz single-voice-per-track export, integer BPM, four rows
per beat, ENV-first instruments with OUT, and a final Global FX patch.
FST_SET, one global first-envelope decay modulation, mono VCO/VCF,
one- and eight-tap delays, stereo pan, send and ACC are supported.
Reads data declarations only. Does not assemble or execute the input.
Targets the routines and active flags of the Fluxerator export.
Synthen retains its own tracker timing and floating-point precision.
"""

import argparse
import json
import re
from pathlib import Path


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
            if key not in allowed and numbers(arg)[0] > (255 if key == "DELAY" else 128):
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


def delay_times(src):
    table = re.split(r"^_go4k_delay_times:?[ \t]*(?:;[^\n]*)?\r?$", src, flags=re.M)
    if len(table) == 1:
        return []
    if len(table) != 2:
        raise ValueError("Duplicate delay table")
    times = []
    for row in table[1].splitlines():
        row = row.partition(";")[0].strip()
        if not row:
            continue
        if row == "%endif":
            break
        if not re.fullmatch(r"dw\s+\d+(?:\s*,\s*\d+)*", row):
            raise ValueError("Expected literal delay words")
        times.extend(int(item) for item in row[2:].split(","))
    if not 1 <= len(times) <= 1024 or max(times) > 65535:
        raise ValueError("Invalid delay table")
    return times


def tap_lengths(values, times):
    start, count = values[6:]
    taps = times[start:start + count]
    if count not in (1, 8) or len(taps) != count or min(taps) < 1 or max(taps) > 65535:
        raise ValueError("Invalid delay tap range")
    return taps


def delay_layout(programs, times):
    """Share one layout across all instances, including the global FX."""
    single = 8
    widths = [1] * 8
    copies = 0
    for _, ops in programs:
        copies = max(copies, sum(op == "DLL" for op, _ in ops))
        for op, row in ops:
            if op != "DLL":
                continue
            taps = tap_lengths(numbers(row), times)
            if len(taps) == 1:
                single = max(single, taps[0])
            else:
                widths = list(map(max, widths, taps))
    # Prefer a simple stride when the longest single line already covers it.
    # Otherwise reserve only the longest required length at each tap index.
    if max(widths) * 8 <= single:
        widths = [single // 8] * 8
    capacity = max(single, sum(widths))
    # The editor validates each patch at sixteen voices. Reject layouts
    # where even the arrays alone would exhaust the shared voice budget.
    if 16 * copies * (capacity + 16) >= 4_194_304:
        raise ValueError("Delay buffers exceed the patch voice budget")
    return capacity, widths


def delay(layout):
    capacity, widths = layout
    # One tap can use the whole buffer. Reject oversized selections after
    # parameter or table edits before indexing any neighbouring tap.
    setup = [f"limit = {widths[0]};"]
    if len(set(widths)) == 1:
        setup.append(f"base = k * {widths[0]};")
    else:
        setup.append("base = 0;")
        setup.extend(f"if k == {i} {{ limit = {widths[i]}; base = {sum(widths[:i])}; }}"
                     for i in range(1, 8))
    setup.append(f"if count == 1 {{ limit = {capacity}; }}")
    select = "\n        ".join(setup)
    return f"""float buf[{capacity}]; float damped[8]; int idx[8];
float shift; float y; float lfo; float dc; float prev; float step; float tap;
int offset; int length; int limit; int base; int read; int pos;
y = x * dry;
step = ((rate * rate) * (rate * rate)) / 1024;
lfo = fract(lfo + step);
shift = (1 + sin(TAU * lfo)) * ((depth * depth) * (depth * depth) * 1024);
offset = int(shift);
if shift - offset > 0.5 || (shift - offset == 0.5 && offset / 2 * 2 != offset) {{ offset += 1; }}
for k in 0..8 {{
    if k < count {{
        length = delayTimes[delay + k];
        {select}
        if length > 0 && length <= limit {{
            pos = idx[k];
            if pos >= length {{ pos = 0; }}
            read = pos + offset;
            if read >= length {{ read = read - length; }}
            if read >= length {{ tap = 0; }} else {{ tap = buf[base + read]; }}
            y = y + tap;
            damped[k] = tap * (1 - damp) + damped[k] * damp;
            buf[base + pos] = x * (pre * pre) + damped[k] * feedback;
            idx[k] = pos + 1;
        }}
    }}
}}
dc = y + (0.99609375 * dc - prev);
prev = y;
value = dc;"""


OSCILLATOR = """nin note;
gtin g, t;
float ph; float pos; float color; float step; float wave; float shape;
if sounding == 0 {
    wave = 0;
} else {
    if waveform == 3 {
        noiseSeed = noiseSeed * 16007;
        wave = float(noiseSeed) / -2147483648.0;
    } else {
        if t && g { ph = 0; }
        if fm || (t && g) {
            step = 0.000092696138 * exp2((((transpose - 0.5 + pitchMod) * 128 + (detune - 0.5) * 2) + note) * 0.0833333283662796);
        }
        ph = fract(ph + step);
        pos = fract(ph + phaseOffset);
        color = baseColor + colorMod;
        if waveform == 0 {
            if pos <= color { wave = sin(TAU * (pos / color)); } else { wave = 0; }
        } else {
            if waveform == 1 {
                if pos <= color { wave = 2 * pos / color - 1; } else { wave = 2 * (1 - pos) / (1 - color) - 1; }
            } else {
                if pos <= color { wave = 1; } else { wave = -1; }
            }
        }
    }
}
wave = max(-1, min(1, wave));
shape = min(0.99999, max(0.00001, baseShape + shapeMod));
value = wave * shape / (1 - shape + (2 * shape - 1) * abs(wave)) * (gain + gainMod);"""


ENVELOPE = """gtin g, t;
out sounding;
out tail;
aout live;
float running; float e; int stage; float modDecay;
if t && g {
    running = 1;
    e = 0;
    stage = 0;
    if remote { remoteDecay = 0; }
}
sounding = running;
if primary == 0 { sounding = mainActive; }
if sounding {
    if g == 0 {
        e = max(0, e - exp2(-24 * release));
        if e <= 0 { running = 0; }
    } else {
        if stage == 0 {
            e = min(1, e + exp2(-24 * (attack + attackMod)));
            if e >= 1 { stage = 1; }
        } else {
            if stage == 1 {
                if remote { modDecay = remoteDecay; } else { modDecay = decayMod; }
                e = max(sustain, e - exp2(-24 * (decay + modDecay)));
                if e <= sustain { stage = 2; }
            }
        }
    }
    value = e * (gain + gainMod);
} else { value = 0; }
live = primary;
tail = running;"""


FILTER = """gtin g, t;
float lo; float band; float hi; float q;
if sounding {
    if t && g { lo = 0; band = 0; }
    q = cutoff + cutoffMod;
    q = q * q;
    lo = lo + q * band;
    hi = x - lo - resonance * band;
    band = band + q * hi;
    if filterMode == 0 { value = lo; } else {
        if filterMode == 1 { value = hi; } else {
            if filterMode == 2 { value = band; } else { value = lo - hi; }
        }
    }
} else { value = x; }"""


STORE = """gtin g, t;
float last;
if timing == 0 { modulation = x * (2 * amount - 1); } else {
    if t && g { modulation = 0; } else {
        if timing == 1 { modulation = x * (2 * amount - 1); } else { modulation = last; }
    }
    if timing == 2 { last = x * (2 * amount - 1); }
}"""


STACK_OP = """nin note;
gtin g, t;
second = 0;
if operation == 0 { value = x + y; } else {
    if operation == 1 { value = x * y; } else {
        if operation == 2 { value = w + y; second = z + x; } else {
            value = note * 0.0078125 * (g || active);
        }
    }
}"""


OUTPUT = """audioout left, right;
if master {
    sendL = 0;
    sendR = 0;
    left = min(1, max(-1, l * gain));
    right = min(1, max(-1, r * gain));
} else {
    sendL = sendL + l * aux;
    sendR = sendR + r * aux;
    left = l * gain;
    right = r * gain;
}"""


CHOICES = {
    "waveform": ("SINE", "TRISAW", "PULSE", "NOISE"),
    "filterMode": ("LOWPASS", "HIGHPASS", "BANDPASS", "PEAK"),
    "operation": ("ADDP", "MULP", "ADDP2", "LOADNOTE"),
    "timing": ("Direct", "Feedback", "Delayed"),
    "bus": ("OUTPUT", "AUX"),
    "primary": ("Secondary", "Main"),
    "remote": ("Local", "Remote"),
    "master": ("Instrument", "FX"),
    "fm": ("Note", "Modulated"),
}


def graph(ops, times, fx, remote, layout):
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
            if external:
                inputs["decayMod"] = None
            else:
                mod("decayMod", 4)
            controls.update(attack=a[0], decay=a[1], sustain=a[2], release=a[3], gain=a[4],
                            primary=int(j == 0), remote=int(external))
            inputs["mainActive"] = None if j == 0 else (0, 1)
            body = ENVELOPE
        elif op == "FST":
            inputs["x"] = stack[-1]
            # Direct feedback already reads the previous sample through the
            # graph edge. Other backwards stores need their own delay.
            timing = 0 if a[1] > j else 1 if inputs["x"][0] == a[1] else 2
            controls.update(amount=a[0], timing=timing)
            if "FST_POP" in row:
                stack.pop()
            outputs = ["modulation"]
            body = STORE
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
            mod("pitchMod", 1)
            mod("colorMod", 5)
            mod("shapeMod", 6)
            mod("gainMod", 7)
            inputs["sounding"] = None if fx else (0, 1)
            controls.update(waveform=CHOICES["waveform"].index(wave), fm=int(bool(inputs["pitchMod"])),
                            transpose=a[0], detune=a[1], phaseOffset=a[2], baseColor=a[4],
                            baseShape=a[5], gain=a[6])
            body = OSCILLATOR
        elif op == "FOP":
            kind = re.fullmatch(r"OP\(FOP_(\w+)\)", row)[1]
            if kind == "XCH":
                stack[-1], stack[-2] = stack[-2], stack[-1]
                continue
            inputs.update(x=None, y=None, z=None, w=None, active=None)
            controls["operation"] = CHOICES["operation"].index(kind)
            if kind == "LOADNOTE":
                previous = any(dest == 0 and k > j for (dest, _), (k, _) in mods.items())
                inputs["active"] = (0, 2 if previous else 1)
            else:
                inputs.update(x=stack.pop(), y=stack.pop())
                if kind == "ADDP2":
                    inputs.update(z=stack.pop(), w=stack.pop())
            outputs = ["value", "second"]
            body = STACK_OP
        elif op == "VCF":
            mode = re.search(r"VCFTYPE\((\w+)\)", row)[1]
            inputs["x"] = stack.pop()
            mod("cutoffMod", 4)
            inputs["sounding"] = None if fx else (0, 1)
            controls.update(filterMode=CHOICES["filterMode"].index(mode), cutoff=a[0], resonance=a[1])
            body = FILTER
        elif op == "PAN":
            inputs["x"] = stack.pop()
            controls["pan"] = a[0]
            outputs = ["r", "l"]
            body = "r = x * pan;\nl = x * (1 - pan);"
        elif op == "ACC":
            outputs = ["r", "l"]
            controls["bus"] = CHOICES["bus"].index(re.fullmatch(r"ACCTYPE\((\w+)\)", row)[1])
            body = """audioin dryL, dryR;
if bus { r = sendR; l = sendL; } else { r = dryR; l = dryL; }"""
        elif op == "DLL":
            inputs["x"] = stack.pop()
            controls.update(pre=a[0], dry=a[1], feedback=a[2], damp=a[3], rate=a[4], depth=a[5],
                            delay=a[6], count=a[7])
            body = delay(layout)
        elif op == "OUT":
            inputs.update(l=stack.pop(), r=stack.pop())
            outputs = []
            controls.update(gain=a[0], aux=a[1], master=int(fx))
            body = OUTPUT
        else:
            raise ValueError(f"Unknown operation {op}")

        ids[j] = len(nodes)
        declarations = [f'label "{name}";']
        for port, (key, ref) in enumerate(inputs.items()):
            default = " = 1" if key == "sounding" else ""
            declarations.append(f"in {key}{default};")
            if ref is not None:
                wires.append({"from": ref[0], "output": ref[1], "to": j, "input": port})
        for key in controls:
            if key in CHOICES:
                choices = ", ".join(json.dumps(item) for item in CHOICES[key])
                declarations.append(f'param {key} "{key}" [{choices}];')
            elif key == "count":
                declarations.append('param count "Taps" [1, 8] = 1;')
            elif key == "delay":
                declarations.append(f'param delay "Delay" [0, {max(1, min(255, len(times) - 1))}] = 0;')
            else:
                declarations.append(f'param p_{key} "{key}" [0, 128] = 64;')
                body = re.sub(rf"\b{key}\b", f"(float(p_{key}) * 0.0078125)", body)
        declarations.extend(f"out {key};" for key in outputs)
        if op != "FST":
            pushed = 1 if op == "FOP" and kind != "ADDP2" else len(outputs)
            stack.extend((j, port) for port in range(pushed))
        nodes.append(dict(
            type_name=name, type_id="4klang:" + op, mode="Compact", unit="Code",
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
    times = delay_times(src)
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
    programs = [(name, list(operation_rows(block))) for name, block in blocks]
    layout = delay_layout(programs, times)
    for name, ops in programs:
        try:
            instruments.append(graph(ops, times, name == "Global", name == remote, layout))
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
    # 4klang uses a signed dword divisor (0x80000000) and one seed per song.
    if any(op == "VCO" for _, ops in programs for op, _ in ops):
        project["project_code"] += "\nglobal int noiseSeed = 1;"
    if times:
        project["project_code"] += "\nconst uint16 delayTimes[] = {" + ", ".join(map(str, times)) + "};"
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
    return dict(version=3, project=project, instruments=instruments)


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
