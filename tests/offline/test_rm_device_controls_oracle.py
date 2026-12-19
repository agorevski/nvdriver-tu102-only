"""Offline regression tests for the shared tools/_gr_rm_oracle_elf.py helpers."""

from __future__ import annotations

import ast
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def _load(name: str, rel: str):
    path = ROOT / rel
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class TestRmDeviceControlsOracle(unittest.TestCase):

    def test_check_helpers_preserve_json_types_handle_int_keys_and_never_overwrite_under_O(self):
        helper = _load("_gr_rm_helper_test", "tools/_gr_rm_oracle_elf.py")
        with tempfile.TemporaryDirectory() as td:
            jp = Path(td) / "report.json"
            jp.write_text('{"events": {"2": "b", "10": "c"}, "ok": false}\n')
            helper.write_or_check_json(
                jp, {"ok": False, "events": {10: "c", 2: "b"}}, True, "report"
            )
            with self.assertRaises(SystemExit):
                helper.write_or_check_json(
                    jp, {"ok": 0, "events": {10: "c", 2: "b"}}, True, "report"
                )
            self.assertEqual(jp.read_text(), '{"events": {"2": "b", "10": "c"}, "ok": false}\n')

            tp = Path(td) / "vectors.rs"
            tp.write_text("const A: u32 = 1;\n")
            with self.assertRaises(SystemExit):
                helper.write_or_check_text(tp, "const A: u32 = 2;\n", True, "vectors")
            self.assertEqual(tp.read_text(), "const A: u32 = 1;\n")

    def test_live_stdlib_elf_against_580_rm_object(self):
        helper = _load("_gr_rm_helper_live", "tools/_gr_rm_oracle_elf.py")
        rm_obj = helper.discover_rm_object()
        if not rm_obj.is_file():
            self.skipTest("nv-kernel.o_binary not installed")

        parsed = helper.parse_elf64_rm_object(rm_obj)
        self.assertEqual(parsed["digest"], helper.DIGEST)
        for sym in (
            "_nv031747rm",
            "_nv055403rm",
            "_nv033685rm",
            "_nv033664rm",
            "_nv032983rm",
            "_nv022229rm",
            "_nv013913rm",
            "_nv039407rm",
            "_nv022202rm",
            "_nv030463rm",
            "_nv046884rm",
        ):
            self.assertIn(sym, parsed["defined"], f"Missing required symbol {sym}")



if __name__ == "__main__":
    unittest.main()
