#!/usr/bin/env python3
"""Offline tests for portable toolchain discovery."""
from __future__ import annotations

import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]


def load_module(name: str, rel_path: str):
    path = ROOT / rel_path
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class TestPortableToolchainTools(unittest.TestCase):
    def test_timer_state_load_script_syntax_and_executable(self) -> None:
        script = ROOT / "tools/timer-state-load-test.sh"
        self.assertTrue(os.access(script, os.X_OK))
        res = subprocess.run(["sh", "-n", str(script)], capture_output=True, text=True)
        self.assertEqual(res.returncode, 0, res.stderr)

    def test_timer_state_load_resolves_actual_rustc_toolchain_for_clippy(self) -> None:
        script_text = (ROOT / "tools/timer-state-load-test.sh").read_text()
        self.assertIn('RUSTC_SYSROOT=$("$RUSTC" --print sysroot 2>/dev/null || true)', script_text)
        self.assertIn('RUSTC_REAL=$(readlink -f -- "$RUSTC_PATH" 2>/dev/null || printf \'%s\' "$RUSTC_PATH")', script_text)
        self.assertIn('if [ -n "$RUSTC_SYSROOT" ] && [ -x "$RUSTC_SYSROOT/bin/clippy-driver" ]; then', script_text)


if __name__ == "__main__":
    unittest.main()
