"""SPEC.md §123 – Instruktionsanalys av Crinklers storleksrapport."""
from pathlib import Path
import tempfile
import unittest

from tools.crinkler_report import Instruction, Span, read_report


def symbol(level, label, offset, length, packed):
    fields = (f"-{0x401000 + offset:08X}", label, length or "&nbsp;", packed or "&nbsp;", "")
    cells = "".join(f"<th nowrap class='c{i}'>{v}</th>" for i, v in enumerate(fields, 1))
    return f"<tr class='{level}_symbol_row'>{cells}</tr>"


def cell(offset, value):
    return f"<td class='sc1' name='byte' byte='{offset}'>{value}</td>"


def instruction(offset, values, text):
    dump = "".join(cell(offset + i, value) for i, value in enumerate(values))
    return (f"<tr name='byte' byte='{offset};{len(values)}'>"
            f"<td nowrap class='address'>&nbsp;{0x401000 + offset:08X}&nbsp;</td>"
            f"<td><table><tr>{dump}<td nowrap class='sc1'>{text}</td></tr></table></td></tr>")


def fixture():
    # Each instruction costs 12/128 byte. The rounded total is 0.19
    # even though the two individual labels are displayed as 0.09.
    parts = """<html><script>const BIT_PRECISION = 16;
    const sizefill = [8,17,20,32,96];</script>
    <b>Options: /COMPMODE:FAST</b><b>Output file size: 12</b><table>"""
    parts += symbol("part", "Code sections", 0, 3, "0.19")
    parts += symbol("section", ".text", 0, 3, "0.19")
    parts += symbol("public", "fn", 0, 3, "0.19")
    parts += symbol("private", "fn", 0, 2, "0.09")
    parts += instruction(0, ["EB", "00"], "JMP&nbsp;&nbsp;<a href='#i'>fn.exit</a>")
    parts += symbol("private", "alias", 2, 0, "")
    parts += symbol("private", "fn.exit", 2, 1, "0.09")
    parts += instruction(2, ["C3"], "RET")
    parts += symbol("part", "Data sections", 3, 1, "0.50")
    parts += symbol("section", ".data", 3, 1, "0.50")
    parts += symbol("public", "data", 3, 1, "0.50")
    parts += symbol("private", "table", 3, 2, "0.50")
    parts += "<tr>" + cell(3, "FE") + cell(4, "00") + "</tr>"
    parts += symbol("part", "Uninitialized sections", 4, 104, "")
    parts += symbol("section", ".bss", 8, 100, "")
    return parts + "</table></html>"


class ReportTest(unittest.TestCase):
    def parse(self, source):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "report.html"
            path.write_text(source, encoding="latin1")
            exe = Path(root) / "player.exe"
            exe.write_bytes(bytes(12))
            return read_report(path, exe)

    def test_exact_costs_and_nested_disassembly(self):
        report = self.parse(fixture())
        self.assertEqual(report.options, "/COMPMODE:FAST")
        self.assertEqual((report.base, report.precision, report.size), (0x401000, 16, 12))
        self.assertEqual(report.instructions, [Instruction(0, 2, "JMP fn.exit"), Instruction(2, 1, "RET")])
        self.assertEqual(report.private[1], Span(2, 0, "alias"))
        self.assertEqual(report.public[0], Span(0, 3, "fn"))
        self.assertEqual(report.units(0, 3), 24)
        self.assertEqual([report.units(i.start, i.start + i.size) for i in report.instructions], [12, 12])

    def test_only_initialized_bytes_are_costed(self):
        report = self.parse(fixture())
        self.assertEqual((report.code_size, report.data_size, report.bss_size), (3, 1, 104))
        self.assertEqual(report.raw, bytes.fromhex("EB 00 C3 FE"))
        self.assertEqual(report.units(3, 4), 64)
        for start, end in [(-1, 1), (3, 1), (4, 5)]:
            with self.assertRaises(ValueError):
                report.units(start, end)

    def test_reject_incomplete_or_inconsistent_reports(self):
        for before, after in [
            ("</html>", ""),
            ("size: 12", "size: 13"),
            ("PRECISION = 16", "PRECISION = 0"),
            ("20,32", "20,19"),
            ("32,96", "32"),
            ("32,96", "32,96,97"),
            ("32,96", "32,96+0"),
            ("0.19", "0.18"),
            ("byte='2;1'", "byte='1;1'"),
            ("byte='0;2'", "byte='0;1'"),
            ("&nbsp;00401002", "&nbsp;00401001"),
            ("RET", ""),
            (symbol("private", "fn.exit", 2, 1, "0.09"), ""),
            (symbol("section", ".data", 3, 1, "0.50"), ""),
            (symbol("section", ".bss", 8, 100, ""), ""),
            (cell(3, "FE"), ""),
            (cell(3, "FE"), cell(2, "FE")),
            (cell(4, "00"), cell(4, "01")),
        ]:
            with self.subTest(before=before, after=after):
                self.assertIn(before, fixture())
                with self.assertRaises(ValueError):
                    self.parse(fixture().replace(before, after, 1))
