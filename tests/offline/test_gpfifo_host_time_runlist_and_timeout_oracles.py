import importlib.util
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]

SCRIPTS = [
    "tools/generate_timeout_oracle.py",
    "tools/generate_thread_timeout_oracle.py",
]


def _load_module(relpath: str, name: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / relpath)
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)
    return mod


class TestGpfifoHostTimeRunlistAndTimeoutOracles(unittest.TestCase):
    def test_modules_import_cleanly(self):
        for i, rel in enumerate(SCRIPTS):
            mod = _load_module(rel, f"oracle_mod_{i}")
            self.assertTrue(callable(mod.main), f"{rel} missing main()")

    def test_timeout_oracle_discovery_and_missing_source_exit(self):
        t_mod = _load_module("tools/generate_timeout_oracle.py", "timeout_gen")
        th_mod = _load_module("tools/generate_thread_timeout_oracle.py", "thread_timeout_gen")
        with tempfile.TemporaryDirectory() as td:
            root = Path(td)
            t_file = root / "src/nvidia/src/kernel/gpu/gpu_timeout.c"
            th_file = root / "src/nvidia/src/kernel/core/thread_state.c"
            t_file.parent.mkdir(parents=True)
            th_file.parent.mkdir(parents=True)
            t_file.write_text("// stub\n")
            th_file.write_text("// stub\n")
            with mock.patch.dict(os.environ, {"NV_RS_OPEN_GPU_SRC": str(root)}, clear=True):
                self.assertEqual(t_mod._discover_timeout_source(), t_file.resolve())
                self.assertEqual(th_mod._discover_thread_state_source(), th_file.resolve())

            missing = root / "does-not-exist"
            with self.assertRaises(SystemExit) as cm1:
                t_mod.main(["--source", str(missing), "--check"])
            self.assertIn("Missing open-gpu-kernel-modules source file", str(cm1.exception))
            with self.assertRaises(SystemExit) as cm2:
                th_mod.main(["--source", str(missing), "--check"])
            self.assertIn("Missing open-gpu-kernel-modules source file", str(cm2.exception))


if __name__ == "__main__":
    unittest.main()
