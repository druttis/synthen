"""Read a Crinkler 3.0b report as data. All offsets are relative to the code base."""
from dataclasses import dataclass
from html import unescape
from pathlib import Path
import re


@dataclass(frozen=True)
class Span:
    start: int
    size: int
    name: str


@dataclass(frozen=True)
class Instruction:
    start: int
    size: int
    text: str


@dataclass
class Report:
    size: int
    base: int
    precision: int
    fill: list[int]
    code_size: int
    data_size: int
    bss_size: int
    sections: list[Span]
    public: list[Span]
    private: list[Span]
    instructions: list[Instruction]
    raw: bytes
    options: str

    def units(self, start: int, end: int) -> int:
        """Return the integer cost of [start, end) in 1/precision bits."""
        if not 0 <= start <= end < len(self.fill):
            raise ValueError(f"Outside initialized bytes: {start}..{end}")
        return self.fill[end] - self.fill[start]


def _one(pattern, source):
    matches = re.findall(pattern, source)
    if len(matches) != 1:
        raise ValueError(f"Expected exactly one {pattern}")
    return matches[0]


def _text(cell):
    return " ".join(unescape(re.sub(r"<[^>]*>", "", cell)).split())


def _spans(source, level, base, fill, precision):
    """Each level partitions the same bytes. Validate levels independently."""
    rows = re.findall(r"<tr class='" + level + r"_symbol_row[^>]*>(.*?)</tr>", source, re.S)
    cursor = 0
    spans = []
    for row in rows:
        address, label, length, packed, _ = map(_text, re.findall(r"<th [^>]+>(.*?)</th>", row, re.S))
        absolute = int(address.lstrip("+-"), 16)
        if base is None:
            base = absolute
        start = absolute - base
        size = int(length or 0)  # aliases, including local labels, have empty cells
        # BSS may contain unlabelled alignment padding after the last
        # initialized byte. There is no bit cost to attribute there.
        if start < cursor or (start > cursor and cursor < len(fill) - 1) or size < 0:
            raise ValueError(f"Invalid {level} coverage at {label} ({absolute:08X})")
        cursor = start + size
        if size and start < len(fill) - 1:
            if not re.fullmatch(r"\d+\.\d\d", packed):
                raise ValueError(f"Invalid initialized span at {label}")
            # Private data labels can retain their original length when
            # Crinkler moves trailing zeros into the uninitialized tail.
            end = min(cursor, len(fill) - 1) if level == "private" else cursor
            if end >= len(fill):
                raise ValueError(f"Span crosses initialized boundary at {label}")
            # The report displays hundredths of a byte. Use these only for
            # validation, accepting either rounding direction at a tie.
            diff = (fill[end] - fill[start]) * 100 - int(packed.replace(".", "")) * precision * 8
            if abs(diff) > precision * 4:
                raise ValueError(f"Inconsistent bit cost at {label}")
        spans.append(Span(start, size, label))
    if not spans or cursor < len(fill) - 1:
        raise ValueError(f"Incomplete {level} coverage")
    return base, spans


_BYTE = re.compile(r"<td [^>]*name='byte' byte='(\d+)'>([a-fA-F0-9]{2})</td>")


def _raw_bytes(source, initialized, total):
    raw = bytearray()
    for offset, value in _BYTE.findall(source):
        if int(offset) != len(raw):
            raise ValueError(f"Hex dump out of sequence at {offset}")
        raw.append(int(value, 16))
    # A final private data symbol can show trailing zeros moved into BSS.
    if not initialized <= len(raw) <= total or any(raw[initialized:]):
        raise ValueError("Invalid hex dump coverage or nonzero BSS")
    return bytes(raw[:initialized])


def _instructions(source, base, code_size):
    # Each outer byte row contains a nested table. Its first inner row
    # ends with the disassembly, after individual hex cells for the bytes.
    cursor = 0
    rows = re.findall(r"<tr name='byte' byte='(\d+);(\d+)'>(.*?)</tr>", source, re.S)
    for offset, length, row in rows:
        start, size = int(offset), int(length)
        address = _text(_one(r"<td nowrap class='address'>(.*?)</td>", row))
        text = _text(_one(r"<td nowrap class='sc\d+'>(.*?)</td>", row))
        indices = [int(i) for i, _ in _BYTE.findall(row)]
        if (start != cursor or not 1 <= size <= 15 or int(address, 16) != base + start
                or not text or indices != list(range(start, start + size))):
            raise ValueError(f"Invalid instruction at {address}")
        yield Instruction(start, size, text)
        cursor += size
    if cursor != code_size:
        raise ValueError(f"Disassembly covers {cursor} bytes, expected {code_size}")


def read_report(path: Path, exe: Path) -> Report:
    source = path.read_text(encoding="latin1")
    if not source.rstrip().endswith("</html>"):
        raise ValueError("Incomplete Crinkler HTML")
    size = exe.stat().st_size
    if int(_one(r"Output file size: (\d+)</b>", source)) != size:
        raise ValueError("EXE size does not match report")
    precision = int(_one(r"const BIT_PRECISION = (\d+);", source))
    fill = list(map(int, _one(r"const sizefill = \[([\d, ]+)\];", source).split(",")))
    if (not precision or any(b < a for a, b in zip(fill, fill[1:]))
            or fill[-1] - fill[0] > size * 8 * precision):
        raise ValueError("Invalid cumulative bit costs")
    base, parts = _spans(source, "part", None, fill, precision)
    if [p.name for p in parts] != ["Code sections", "Data sections", "Uninitialized sections"]:
        raise ValueError("Expected Crinkler code, data and uninitialized parts")
    code, data, bss = parts
    if bss.start != len(fill) - 1:
        raise ValueError("Bit costs must cover exactly the initialized bytes")
    levels = []
    for level in ("section", "public", "private"):
        _, spans = _spans(source, level, base, fill, precision)
        # Some BSS entries have no private labels.
        if level == "section" and spans[-1].start + spans[-1].size != bss.start + bss.size:
            raise ValueError("Sections disagree with total memory size")
        if any(s.start + s.size > bss.start + bss.size
               or s.start < data.start < s.start + s.size for s in spans):
            raise ValueError(f"Invalid {level} boundaries")
        levels.append(spans)
    return Report(size, base, precision, fill, code.size, data.size, bss.size,
                  *levels, list(_instructions(source, base, code.size)),
                  _raw_bytes(source, bss.start, bss.start + bss.size),
                  _one(r"<b>Options: ([^<]+)</b>", source))
