#!/usr/bin/env python3
"""Offline tests for check_native_codegen and build_compat32_probe."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def _load(name: str, rel: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / rel)
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)
    return mod


class CodegenCompat32ToolsTest(unittest.TestCase):
    def test_tools_are_import_safe(self):
        for rel in (
            "tools/check_native_codegen.py",
            "tools/build_compat32_probe.py",
        ):
            mod = _load(Path(rel).stem, rel)
            self.assertTrue(callable(mod.main))
            self.assertNotIn("/home/geodd", (ROOT / rel).read_text(encoding="utf-8"), rel)

    def test_check_native_codegen_missing_object_fails_cleanly(self):
        mod = _load("check_native_codegen", "tools/check_native_codegen.py")
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "missing.o"
            with self.assertRaisesRegex(SystemExit, "audit object not found"):
                mod.main(["--object", str(missing)])

    def test_build_compat32_probe_rejects_invalid_node(self):
        mod = _load("build_compat32_probe", "tools/build_compat32_probe.py")
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "probe"
            with self.assertRaisesRegex(SystemExit, "Explicit original or replacement control node"):
                mod.main(["--node", "/dev/null", "--out", str(out)])


if __name__ == "__main__":
    unittest.main()
