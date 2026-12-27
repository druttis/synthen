"""SPEC.md §20.9 – Delning av konstantdata, §20.11 – Jämförelse, verifiering och urval."""
from pathlib import Path
import tempfile
import unittest

if __package__:
    from .layout import share
    from .measure import identical
else:
    from layout import share
    from measure import identical


class SearchTests(unittest.TestCase):
    def test_numeric_prefix_only(self):
        src = '\nsection .data\nsequences:\n db 0,1,2,3,4\n align 4\n db 5\n'
        src += 'literal_0: dd 0x04030201\nliteral_1: dd 0x05040302\n'
        self.assertIn('literal_0 equ sequences + 1', share(src))
        self.assertIn('literal_1: dd 0x05040302', share(src))
        self.assertNotIn(' equ ', share(src.replace('.data', '.text')))

    def test_reused_pcm_path(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = Path(d)/'a', Path(d)/'b'
            a.write_bytes(bytes(1048577))
            b.write_bytes(a.read_bytes())
            self.assertTrue(identical(a, b))
            b.write_bytes(bytes(1048576)+b'x')
            self.assertFalse(identical(a, b))
            b.write_bytes(bytes(1048578))
            self.assertFalse(identical(a, b))
            self.assertFalse(identical(b, a))
