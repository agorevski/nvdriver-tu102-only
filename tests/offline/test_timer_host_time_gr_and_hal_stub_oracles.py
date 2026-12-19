import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = [
    ("timer_state_load_oracle", "tools/timer-state-load-oracle.py"),
    ("gpu_hal_stub_bodies", "tools/gpu_hal_stub_bodies.py"),
]


def _load(name: str, rel: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / rel)
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)
    return mod


class TestTimerHostTimeGrAndHalStubOracles(unittest.TestCase):
    def test_all_import_cleanly_and_have_no_asserts(self):
        for name, rel in SCRIPTS:
            mod = _load(name, rel)
            self.assertTrue(callable(mod.main), f"{rel} missing main()")
            src = (ROOT / rel).read_text()
            for line in src.splitlines():
                self.assertFalse(
                    line.lstrip().startswith("assert "),
                    f"{rel} still contains -O-elidable assert: {line}",
                )

    def test_missing_rm_object_fails_cleanly_with_system_exit(self):
        with tempfile.TemporaryDirectory() as td:
            missing = str(Path(td) / "missing.o_binary")
            for name, rel in SCRIPTS:
                mod = _load(name + "_miss", rel)
                with self.assertRaises(SystemExit) as cm:
                    mod.main(["--rm-object", missing, "--check"])
                self.assertIn("Missing 580.178.04 nv-kernel.o_binary", str(cm.exception))

    def test_help_flag_works_without_unicorn_or_pyelftools(self):
        for _name, rel in SCRIPTS:
            proc = subprocess.run(
                [sys.executable, "-O", str(ROOT / rel), "--help"],
                capture_output=True,
                text=True,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("--rm-object", proc.stdout)
            self.assertIn("--check", proc.stdout)

if __name__ == "__main__":
    unittest.main()
