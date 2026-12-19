#!/usr/bin/env python3
"""Offline tests for oracle_{enterprise_subsystems,live_runtime_wiring}.py."""
from __future__ import annotations

import json
import pathlib
import subprocess
import sys
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]


def _run_without_unicorn(rel: str, argv: list[str]) -> subprocess.CompletedProcess[str]:
    script_path = str(ROOT / rel)
    launcher = """
import runpy, sys

BLOCKED = ("unicorn", "elftools", "rmapi_binary_emulator")

class _BlockDeps:
    def find_spec(self, fullname, path=None, target=None):
        top = fullname.split(".", 1)[0]
        if top in BLOCKED:
            raise ModuleNotFoundError(f"blocked optional dependency: {fullname}")
        return None

sys.meta_path.insert(0, _BlockDeps())
script = sys.argv[1]
sys.argv = [script, *sys.argv[2:]]
runpy.run_path(script, run_name="__main__")
"""
    return subprocess.run(
        [sys.executable, "-O", "-c", launcher, script_path, *argv],
        capture_output=True,
        text=True,
    )


class StandaloneOraclesOfflineTests(unittest.TestCase):
    def test_help_works_without_unicorn(self) -> None:
        for rel in (
            "tools/oracle_enterprise_subsystems.py",
            "tools/oracle_live_runtime_wiring.py",
        ):
            proc = _run_without_unicorn(rel, ["--help"])
            self.assertEqual(proc.returncode, 0, f"{rel} --help failed: {proc.stderr}")

    def test_live_runtime_wiring_offline_e2e_checks(self) -> None:
        proc = _run_without_unicorn("tools/oracle_live_runtime_wiring.py", ["--check-offline", "--json"])
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        payload = json.loads(proc.stdout)
        self.assertTrue(payload["passed"], payload)
        self.assertEqual(payload["passed_count"], 10)
        self.assertEqual(payload["total"], 10)

    def test_enterprise_subsystems_aes256_gcm_offline(self) -> None:
        proc = _run_without_unicorn("tools/oracle_enterprise_subsystems.py", ["--check-offline"])
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        payload = json.loads(proc.stdout)
        self.assertTrue(payload["passed"], payload)
        self.assertEqual(payload["passed_count"], 1)


if __name__ == "__main__":
    unittest.main()
