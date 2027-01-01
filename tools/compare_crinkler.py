"""Attribute the two §123 layouts. Read data only, never run a player or HTML."""
import argparse
import csv
from collections import defaultdict
from dataclasses import dataclass
from fractions import Fraction
from pathlib import Path
import re

if __package__:
    from .crinkler_report import read_report
else:
    from crinkler_report import read_report


@dataclass(frozen=True)
class Row:
    part: str
    group: str
    detail: str
    address: int
    size: int
    cost: Fraction
    text: str = ""


def group_code(public, private, instruction, synthen):
    """Use public extents in the original, private roots inside Synthen render."""
    if public in ("_Import", "ContinuationJump0") or re.fullmatch(
            r"_(?:waveOut\w+|CreateEventA|WaitForSingleObject|ExitProcess|CloseHandle)@\d+", public):
        return "Imports"
    if public == "_play_start":
        return "Host"
    if synthen and public == "_synthen_render":
        root = private.split(".")[0]
        if root in ("syn_scale", "vm_down", "vm_nearest"):
            return "Embedded"
        node = re.fullmatch(r"CODE_4K_(\w+)_node", root)
        if node:
            return "DSP " + node[1]
        if root.endswith("_skip") or root in ("vm_run", "vm_next", "vm_dispatch"):
            return "Dispatch"
        if root.startswith("VMOP_"):
            return "VMOP"
        return {"_synthen_render": "Startup", "render_section": "Sequencer",
                "seq_render": "Sequencer", "vm_round": "Math"}[root]
    if not synthen:
        node = re.fullmatch(r"_go4k(\w+)_func@0", public)
        if node:
            if instruction.startswith("DB "):
                if node[1] != "DLL" or instruction != "DB 0x0":
                    raise ValueError(f"Unknown embedded byte in {public}")
                return "Padding"
            return "DSP " + node[1]
        if public.startswith("go4kVCO_") or public in ("go4kWaveshaper", "_FloatRandomNumber@0"):
            return "DSP VCO"
        return {"_synthen_render": "Adapter", "__4klang_render@4": "Sequencer",
                "go4kUpdateInstrument": "Sequencer", "go4kRenderVoices": "Sequencer",
                "go4kTransformValues": "Dispatch", "go4k_VM_process": "Dispatch",
                "go4kENVMap": "DSP ENV", "_Power@0": "Math"}[public]
    raise ValueError(f"Unknown code symbol {public} / {private}")


def data_group(public, private):
    if public == "project_u16_4":
        return {"project_u16_4": "Delay table", "sections": "Routing",
                "vm_literal_source": "Constants", "play_format": "Host",
                "play_header": "Host", "play_flags": "Host"}[private]
    return {
        "array_bases": "Routing", "_DLLNames": "Imports",
        "note_pattern_pool": "Patterns", "go4k_patterns": "Patterns",
        "sequences": "Sequence", "go4k_pattern_lists": "Sequence",
        "go4k_synth_parameter_values": "Operands", "go4k_synth_instructions": "Opcodes",
        ".g4kdat1": "Dispatch", "_go4k_delay_times": "Delay table",
        "c_i128": "Constants", "_RandSeed": "Constants", "_LFO_NORMALIZE": "Constants",
        "play_format": "Host",
    }[public]


def patch_fields(asm):
    """Only the single-byte opcode layout. Validate bytes before attribution."""
    codes = {name: int(n) for name, n in re.findall(
        r"^%define ((?:VMOP|CODE)_\w+) (\d+)$", asm, re.M)}
    _, suffix = asm.split("patches_data:")
    stream, _ = suffix.split("patches_end:")
    owner = patch = None
    for line in stream.splitlines():
        line = line.partition(";")[0].strip()
        if not line:
            continue
        if re.fullmatch(r"patch_\d+:", line):
            if patch is not None:
                raise ValueError(f"Unterminated {patch}")
            patch, owner = line[:-1], None
            continue
        if patch is None:
            raise ValueError("Expected patch label")
        op = re.fullmatch(r"db ((?:VMOP|CODE)_\w+)(?:\+(\d+))?", line)
        if op:
            owner = op[1]
            if owner not in codes or (op[2] and owner != "VMOP_FSTO"):
                raise ValueError(f"Invalid opcode {line}")
            yield patch, "Opcodes", owner, bytes([codes[owner] + int(op[2] or 0)])
            if owner == "VMOP_END":
                patch = None
        elif owner and re.fullmatch(r"db \d+(?:, *\d+)*", line):
            yield patch, "Operands", owner, bytes(map(int, line[3:].split(",")))
        else:
            raise ValueError(f"Unexpected patch directive {line!r}")
    if patch is not None:
        raise ValueError(f"Unterminated {patch}")


def owners(spans, length):
    result = []
    for span in spans:
        if span.start >= length:
            break
        if span.start != len(result):
            raise ValueError("Symbol gap or overlap")
        result.extend([span.name] * min(span.size, length - span.start))
    if len(result) != length:
        raise ValueError("Incomplete symbol coverage")
    return result


def attribute(report, asm=None):
    length = report.code_size + report.data_size
    public = owners(report.public, length)
    private = owners(report.private, length)
    rows = []

    def add(part, group, detail, start, end, text=""):
        cost = Fraction(report.units(start, end), 8 * report.precision)
        rows.append(Row(part, group, detail, report.base + start, end - start, cost, text))

    for ins in report.instructions:
        i, end = ins.start, ins.start + ins.size
        group = group_code(public[i], private[i], ins.text, asm is not None)
        if any(group_code(public[j], private[j], ins.text, asm is not None) != group
               for j in range(i + 1, end)):
            raise ValueError(f"Instruction crosses group boundary at {i}")
        add("Code", group, private[i], i, end, ins.text)

    i = report.code_size
    saw_patch = False
    while i < length:
        name = public[i]
        if name == "patches_data":
            if saw_patch or asm is None:
                raise ValueError("Unexpected patch stream")
            saw_patch = True
            for patch, group, owner, values in patch_fields(asm):
                end = i + len(values)
                if (report.raw[i:end] != values or public[i:end] != [name] * len(values)
                        or private[i:end] != [patch] * len(values)):
                    raise ValueError(f"Patch bytes do not match at {i}")
                add("Data", group, owner, i, end)
                i = end
            if i == length or public[i] != name:
                continue
            if private[i] != "patches_end":
                raise ValueError("Incomplete patch stream")
        end = i + 1
        while end < length and private[end] == private[i] and public[end] == name:
            end += 1
        group = "Padding" if name == "patches_data" else data_group(name, private[i])
        add("Data", group, private[i], i, end)
        i = end
    if (asm is not None) != saw_patch:
        raise ValueError("Missing patch stream")
    total = sum(r.cost for r in rows)
    if sum(r.size for r in rows) != length or total != Fraction(report.units(0, length), 8 * report.precision):
        raise ValueError("Attribution does not reconcile")
    return rows


def family(text):
    op = text.split()[0]
    if op.startswith("J") or op in ("CALL", "RET", "LOOP"):
        return "Control"
    if op == "LEA":
        return "Address calculation"
    if op.startswith("F"):
        return "x87 memory" if "[" in text else "x87 registers"
    return "Integer memory" if "[" in text else "Other integer"


def totals(rows, key):
    groups = defaultdict(list)
    for row in rows:
        groups[key(row)].append(row)
    for group, items in sorted(groups.items()):
        yield group, len(items), sum(i.size for i in items), sum(i.cost for i in items)


def compare(folder):
    reports = [read_report(folder / (name + ".html"), folder / (name + ".exe"))
               for name in ("synthen", "original")]
    if reports[0].options != reports[1].options:
        raise ValueError("Crinkler options differ between players")
    asm = (folder / "synthen.asm").read_text(encoding="utf-8-sig")
    synthen = attribute(reports[0], asm)
    original = attribute(reports[1])
    print(reports[0].options)
    analyze(folder, "synthen", reports[0], synthen)
    analyze(folder, "original", reports[1], original)


def analyze(folder, name, report, rows):
    with (folder / (name + ".csv")).open("w", encoding="utf-8", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["part", "group", "symbol", "address", "bytes", "estimated_bytes", "instruction"])
        for r in rows:
            writer.writerow([r.part, r.group, r.detail, f"{r.address:08X}", r.size, float(r.cost), r.text])
    print(f"\n{name}  EXE {report.size}  BSS {report.bss_size}  "
          f"residual {float(report.size - sum(r.cost for r in rows)):.3f}")
    for key in (lambda r: r.part, lambda r: r.part + " " + r.group):
        for label, _, raw, cost in totals(rows, key):
            print(f"{label:24} {raw:5d} {float(cost):9.3f}")
    dsp = [r for r in rows if r.group.startswith("DSP ")]
    print("DSP families                count   raw estimated")
    for group, n, raw, cost in totals(dsp, lambda r: family(r.text)):
        print(f"{group:27} {n:4} {raw:5} {float(cost):9.3f}")
    memory = [r for r in dsp if family(r.text).endswith("memory")]
    transfers = [r for r in memory if r.text.startswith(("FLD ", "FSTP "))]
    for title, items in (("DSP", dsp), ("DSP memory", memory), ("FLD/FSTP memory", transfers)):
        for group, n, raw, cost in totals(items, lambda r: title):
            print(f"{group:27} {n:4} {raw:5} {float(cost):9.3f}")
    pairs = sum(a.group == b.group and a.address + a.size == b.address
                and a.text.startswith("FSTP ") and b.text == "FLD " + a.text[5:]
                for a, b in zip(transfers, transfers[1:]))
    print(f"Adjacent FSTP/FLD to the same address: {pairs}")
    print("Explicit memory by routine")
    for group, n, raw, cost in totals(memory, lambda r: r.group):
        print(f"{group:27} {n:4} {raw:5} {float(cost):9.3f}")
    patch = [r for r in rows if r.group in ("Opcodes", "Operands")]
    print("Patch                       rows   raw estimated")
    for group, n, raw, cost in totals(patch, lambda r: r.group + " " + r.detail):
        print(f"{group:27} {n:4} {raw:5} {float(cost):9.3f}")
    code = [r for r in rows if r.part == "Code" and r.group not in ("Embedded", "Padding")]
    for caption, subset in (("All instructions", code), ("DSP", dsp)):
        print(f"{caption} ({len(subset)})")
        for r in sorted(subset, key=lambda x: -x.cost)[:8]:
            print(f"{r.address:08X} {r.group:10} {r.size:2} {float(r.cost):6.3f} {r.text}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="output directory of report-pair.ps1")
    args = parser.parse_args()
    compare(args.folder)
