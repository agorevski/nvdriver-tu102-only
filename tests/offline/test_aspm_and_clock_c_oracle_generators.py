import importlib.util
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

SCRIPTS = [
    "tools/gpu_generate_clock_cache_oracle.py",
    "tools/gpu_generate_clock_factory_oracle.py",
    "tools/gpu_generate_clock_inputs_oracle.py",
    "tools/gpu_generate_clock_objects_oracle.py",
    "tools/gpu_generate_clock_owned_oracle.py",
    "tools/gpu_generate_clock_pool_oracle.py",
]


def _load_module(relpath: str, name: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / relpath)
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)
    return mod


class TestAspmAndClockCOracleGenerators(unittest.TestCase):
    def test_modules_import_cleanly_without_side_effects(self):
        for i, rel in enumerate(SCRIPTS):
            mod = _load_module(rel, f"oracle_gen_{i}")
            self.assertTrue(callable(mod.main), f"{rel} missing main()")

    def test_all_six_generators_pass_check_under_python_O(self):
        for rel in SCRIPTS:
            proc = subprocess.run(
                [sys.executable, "-O", str(ROOT / rel), "--check"],
                capture_output=True,
                text=True,
            )
            self.assertEqual(
                proc.returncode,
                0,
                f"{rel} --check failed:\nstdout={proc.stdout}\nstderr={proc.stderr}",
            )


if __name__ == "__main__":
    unittest.main()
