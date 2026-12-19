#!/usr/bin/env python3
"""Offline tests for check_system_memory_abi,
check_ramin_oracle, check_root_migration_oracle, and generate_abi.
"""
import importlib.util
import os
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]


def _load(name: str, rel: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / rel)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot load module spec for {rel}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class NativeShaderAndAbiToolsTest(unittest.TestCase):
    def test_system_memory_abi_portable_discovery(self):
        mod = _load("check_system_memory_abi", "tools/check_system_memory_abi.py")
        with tempfile.TemporaryDirectory() as tmp:
            sdk_inc = Path(tmp) / "src/common/sdk/nvidia/inc"
            sdk_inc.mkdir(parents=True)
            (sdk_inc / "nvos.h").write_text("/* stub */\n", encoding="utf-8")
            # Unversioned or 620.70.06 checkout must be rejected.
            with mock.patch.dict(os.environ, {"OPEN_GPU_ROOT": tmp, "NV_RS_ANALYSIS_ROOT": str(Path(tmp) / "none")}, clear=True):
                with self.assertRaisesRegex(SystemExit, "nvos.h"):
                    mod.find_sdk_include_dir()
            (Path(tmp) / "version.mk").write_text("NVIDIA_VERSION = 620.70.06\n", encoding="utf-8")
            with mock.patch.dict(os.environ, {"OPEN_GPU_ROOT": tmp, "NV_RS_ANALYSIS_ROOT": str(Path(tmp) / "none")}, clear=True):
                with self.assertRaisesRegex(SystemExit, "nvos.h"):
                    mod.find_sdk_include_dir()
            # Matching 580.178.04 checkout is accepted.
            (Path(tmp) / "version.mk").write_text("NVIDIA_VERSION = 580.178.04\n", encoding="utf-8")
            with mock.patch.dict(os.environ, {"NV_RS_OPEN_GPU_SRC": tmp}, clear=True):
                self.assertEqual(mod.find_sdk_include_dir(), sdk_inc.resolve())

    def test_ramin_and_root_migration_portable_discovery(self):
        ramin = _load("check_ramin_oracle", "tools/check_ramin_oracle.py")
        root_mig = _load("check_root_migration_oracle", "tools/check_root_migration_oracle.py")
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "src"
            for rel in list(ramin.REQUIRED_REL) + [root_mig.VASPACE_REL]:
                p = src / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("", encoding="utf-8")
            # Wrong release (620.70.06) must be rejected by both helpers.
            (Path(tmp) / "version.mk").write_text("NVIDIA_VERSION = 620.70.06\n", encoding="utf-8")
            with mock.patch.dict(os.environ, {"OPEN_GPU_ROOT": tmp, "NV_RS_ANALYSIS_ROOT": str(Path(tmp) / "none")}, clear=True):
                with self.assertRaisesRegex(SystemExit, "RAMIN sources"):
                    ramin.find_open_gpu_src()
                with self.assertRaisesRegex(SystemExit, "gpu_vaspace.c"):
                    root_mig.find_gpu_vaspace_source()
            # Matching 580.178.04 release is accepted.
            (Path(tmp) / "version.mk").write_text("NVIDIA_VERSION = 580.178.04\n", encoding="utf-8")
            with mock.patch.dict(os.environ, {"NV_RS_OPEN_GPU_SRC": tmp}, clear=True):
                self.assertEqual(ramin.find_open_gpu_src(), src.resolve())
                self.assertEqual(root_mig.find_gpu_vaspace_source(), (src / root_mig.VASPACE_REL).resolve())

    def test_generate_abi_portable_rustfmt_resolution(self):
        mod = _load("generate_abi", "tools/generate_abi.py")
        with mock.patch.dict(os.environ, {"RUSTFMT": "/custom/rustfmt"}, clear=True):
            self.assertEqual(mod.find_rustfmt(), "/custom/rustfmt")
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "bin/rustfmt"
            fake.parent.mkdir(parents=True)
            fake.write_text("", encoding="utf-8")
            with (
                mock.patch.dict(os.environ, {"CARGO_HOME": tmp}, clear=True),
                mock.patch.object(shutil, "which", return_value=None),
            ):
                self.assertEqual(mod.find_rustfmt(), str(fake))


if __name__ == "__main__":
    unittest.main()
