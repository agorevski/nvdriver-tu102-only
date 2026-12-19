"""Offline regression tests for the shared tools/_fifo_oracle_elf.py helpers."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def _load(name: str, rel: str):
    path = ROOT / rel
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class TestFifoOracleElfHelper(unittest.TestCase):
    def test_check_helpers_preserve_json_types_and_never_overwrite_under_O(self):
        helper = _load("_fifo_helper_test", "tools/_fifo_oracle_elf.py")
        with tempfile.TemporaryDirectory() as td:
            jp = Path(td) / "report.json"
            jp.write_text('{"ok": false, "cases": [1, 2]}\n')
            helper.write_or_check_json(jp, {"cases": [1, 2], "ok": False}, True, "report")
            with self.assertRaises(SystemExit):
                helper.write_or_check_json(jp, {"cases": [1, 2], "ok": 0}, True, "report")
            self.assertEqual(jp.read_text(), '{"ok": false, "cases": [1, 2]}\n')

            tp = Path(td) / "vectors.rs"
            tp.write_text("const N: u32 = 1;\n")
            with self.assertRaises(SystemExit):
                helper.write_or_check_text(tp, "const N: u32 = 2;\n", True, "vectors")
            self.assertEqual(tp.read_text(), "const N: u32 = 1;\n")

if __name__ == "__main__":
    unittest.main()
