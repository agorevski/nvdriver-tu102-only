"""Exercise installer configuration and TU102 GSP firmware staging against fake sysfs."""
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
STOCK_FIRMWARE = Path("nvidia-580.196.07/firmware")
HOOKS = r"""
make() { printf '%s\n' "$*" >>make.log; }
lsmod() { :; }
mokutil() { return 1; }
mountpoint() { return 1; }
systemctl() { printf '%s\n' "$*" >>systemctl.log; return 1; }
modinfo() { echo fixture; }
sudo() {
    printf '%s\n' "$*" >>sudo.log
    local dest=${@: -1}
    dest=${dest#"$FIXTURE_ROOT"}
    case "$1:$dest" in
        install:/lib/firmware/*)
            [[ "${@: -1}" == "$FIXTURE_ROOT/"* ]] || return 98
            "$@" ;;
        modprobe:*)
            if [ "$2" = nvidia_rs ]; then
                shift 2
                printf '%s\n' "$@" > modprobe-args
            fi ;;
        tee:/etc/modprobe.d/nvdriver.conf)
            mkdir -p etc/modprobe.d
            printf '%s\n' "write-modprobe" >>order.log
            tee modprobe.conf "$2" >/dev/null ;;
        tee:/etc/modules-load.d/nvdriver.conf)
            mkdir -p etc/modules-load.d
            printf '%s\n' "write-autoload" >>order.log
            tee modules-load.conf "$2" >/dev/null ;;
        tee:/etc/systemd/system/nvdriver-devnodes.service) mkdir -p etc/systemd/system && cat > "$2" ;;
        tee:/etc/default/nvdriver-tune) mkdir -p etc/default && cat > "$2" ;;
        mkdir:*|rm:*)
            [[ "${@: -1}" == "$FIXTURE_ROOT/"* ]] || return 98
            printf '%s\n' "$1 $dest" >>order.log
            "$@" ;;
        systemctl:*)
            printf '%s\n' "$*" >>systemctl.log
            [[ "$2" != enable || "${FAIL_ENABLE:-0}" == 0 ]] ;;
        install:*|depmod:*|bash:--bind) return 0 ;;
        *) echo "unexpected sudo command: $*" >&2; return 98 ;;
    esac
}
"""


class InstallScript(unittest.TestCase):
    def exercise(self, stock_images=(), installed_images=(), unit_present=False, stale_autoload=False,
                 arguments=(), pci=(), expected_rc=0, **settings):
        with tempfile.TemporaryDirectory() as td:
            work = Path(td)
            (work / "etc").mkdir()
            if unit_present:
                # A unit left behind by an earlier AUTOLOAD=1 install.
                unit = work / "etc/systemd/system/nvdriver-devnodes.service"
                unit.parent.mkdir(parents=True)
                unit.write_text("[Unit]\nDescription=earlier run\n")
            if stale_autoload:
                # The autoload entry an earlier AUTOLOAD=1 install left behind.
                entry = work / "etc/modules-load.d/nvdriver.conf"
                entry.parent.mkdir(parents=True)
                entry.write_text("nvidia_rs\n")
            source = (ROOT / "install.sh").read_text()
            source = re.sub(r"/(?:sys|etc|usr/src|(?:usr/)?lib(?:64)?)(?=/)|/dev/nvidia",
                            lambda m: f"{work}{m[0]}", source)
            (work / "install.sh").write_text(source)
            (work / "hooks.sh").write_text(HOOKS)
            (work / "sys/module/nvidia_rs").mkdir(parents=True)
            (work / "sys/module/nvidia_rs/srcversion").write_text("fixture\n")
            for bdf, vendor, cls, owner, *device in pci:
                dev = work / "sys/bus/pci/devices" / bdf
                dev.mkdir(parents=True)
                (dev / "vendor").write_text(f"{vendor}\n")
                (dev / "class").write_text(f"{cls}\n")
                if device:
                    (dev / "device").write_text(f"{device[0]}\n")
                if owner:
                    driver = work / "sys/bus/pci/drivers" / owner
                    driver.mkdir(parents=True, exist_ok=True)
                    (dev / "driver").symlink_to(driver)
            for name in stock_images:
                image = work / "usr/src" / STOCK_FIRMWARE / name
                image.parent.mkdir(parents=True, exist_ok=True)
                image.write_bytes(b"stock " + name.encode())
            for rel in installed_images:
                image = work / rel
                image.parent.mkdir(parents=True, exist_ok=True)
                image.write_bytes(b"installed")
            env = dict(PATH="/usr/bin:/bin", BASH_ENV=str(work / "hooks.sh"), FIXTURE_ROOT=str(work),
                       BUILD_BRIDGES="0", CONFIGURE_UDEV="0", AUTO_TUNE="0",
                       NVDRIVER_POLICY_LOCK=str(work / "policy.lock"),
                       BIND_DEV_NODES="0", CONFIGURE_MODPROBE="0")
            env.update(settings)
            proc = subprocess.run(["/bin/bash", str(work / "install.sh"), *arguments],
                                  env={k: v for k, v in env.items() if v is not None},
                                  capture_output=True, text=True, timeout=15)
            self.assertEqual(proc.returncode, expected_rc, proc.stdout + proc.stderr)
            self.last_proc = proc
            log = work / "make.log"
            self.last_make = log.read_text().splitlines() if log.exists() else []
            log = work / "sudo.log"
            self.last_sudo = log.read_text().splitlines() if log.exists() else []
            log = work / "systemctl.log"
            self.last_systemctl = log.read_text().splitlines() if log.exists() else []
            self.last_policy_lock_left = (work / "policy.lock").exists()
            order = work / "order.log"
            self.last_order = order.read_text().splitlines() if order.exists() else []
            etc = work / "etc"
            self.last_etc = {str(path.relative_to(etc)): path.read_text()
                             for path in etc.rglob("*") if path.is_file()}
            firmware = work / "lib/firmware"
            installed = {str(path.relative_to(firmware)): path.read_bytes()
                         for path in firmware.rglob("*") if path.is_file()} if firmware.exists() else {}
            config = work / "modprobe.conf"
            autoload = work / "modules-load.conf"
            loaded = work / "modprobe-args"
            return (installed,
                    loaded.read_text().splitlines() if loaded.exists() else [],
                    config.read_text() if config.exists() else None,
                    autoload.read_text() if autoload.exists() else None)

    def test_copies_only_the_tu102_gsp_image_from_the_stock_package(self):
        installed, _, _, _ = self.exercise(stock_images=("gsp_tu10x.bin", "gsp_ga10x.bin"))
        self.assertEqual(installed, {"nvidia/580.196.07/gsp_tu10x.bin": b"stock gsp_tu10x.bin"})
        self.assertNotIn("gsp_tu10x.bin", self.last_proc.stderr)

    def test_keeps_an_installed_tu102_gsp_image(self):
        installed, _, _, _ = self.exercise(stock_images=("gsp_tu10x.bin",),
                                           installed_images=("lib/firmware/nvidia/580.196.07/gsp_tu10x.bin",))
        self.assertEqual(installed, {"nvidia/580.196.07/gsp_tu10x.bin": b"installed"})

    def test_warns_when_no_580_tu102_gsp_image_is_present(self):
        installed, _, _, _ = self.exercise(installed_images=("lib/firmware/nvidia/620.73.04/gsp_tu10x.bin",))
        self.assertEqual(set(installed), {"nvidia/620.73.04/gsp_tu10x.bin"})
        self.assertIn("no 580.178.04 / 580.196.07 gsp_tu10x.bin", self.last_proc.stderr)
        self.assertIn("only found", self.last_proc.stderr)
        for retained in ("usr/lib/firmware/nvdriver/580.178.04/gsp_tu10x.bin",
                         "usr/lib/firmware/nvdriver/580.196.07/gsp_tu10x.bin.zst"):
            with self.subTest(retained=retained):
                self.exercise(installed_images=(retained,))
                self.assertNotIn("gsp_tu10x.bin", self.last_proc.stderr)

    def test_uvm_sysfs_compat_install_options(self):
        cases = (
            ("standalone defaults", None, None, {}, ["uvm_sysfs_compat=1"]),
            ("side by side", "0", "0", {}, []),
            ("without node binding", "0", "1", {}, []),
            ("without modprobe configuration", "1", "0", {}, []),
            ("keep stock loaded", "1", "1", {"UNLOAD_STOCK": "0"}, []),
            ("explicit override", "1", "1", {"MODPROBE_ARGS": "runtime_engines=1 uvm_sysfs_compat=0"},
             ["uvm_sysfs_compat=1", "uvm_sysfs_compat=0"]),
        )
        for name, bind_nodes, configure_modprobe, settings, expected in cases:
            with self.subTest(name=name):
                _, loaded, config, _ = self.exercise(
                    BIND_DEV_NODES=bind_nodes, CONFIGURE_MODPROBE=configure_modprobe, **settings,
                )
                self.assertEqual([arg for arg in loaded if arg.startswith("uvm_sysfs_compat=")], expected)
                if configure_modprobe == "0":
                    self.assertIsNone(config)
                else:
                    self.assertIsNotNone(config)
                    directives = [line.split() for line in config.splitlines()]
                    saved = [words[2:] for words in directives if words[:2] == ["options", "nvidia_rs"]]
                    self.assertEqual(saved, [loaded])

    def test_tu102_nvlink_install_option(self):
        tu102 = lambda bdf: (bdf, "0x10de", "0x030000", None, "0x1e30")
        pair = (tu102("0000:67:00.0"), tu102("0000:68:00.0"))
        cases = (
            ("auto, one TU102", {}, (tu102("0000:67:00.0"),), []),
            ("auto, TU102 pair", {}, pair, ["tu102_nvlink=1"]),
            ("auto, pair of other GPUs", {}, (("0000:01:00.0", "0x10de", "0x030000", None, "0x2204"),
                                              ("0000:02:00.0", "0x10de", "0x030000", None, "0x2204")), []),
            ("forced off", {"TU102_NVLINK": "0"}, pair, []),
            ("forced on", {"TU102_NVLINK": "1"}, (), ["tu102_nvlink=1"]),
            ("explicit override", {"MODPROBE_ARGS": "pci_target=* tu102_nvlink=0"}, pair,
             ["tu102_nvlink=1", "tu102_nvlink=0"]),
        )
        for name, settings, pci, expected in cases:
            with self.subTest(name=name):
                _, loaded, _, _ = self.exercise(pci=pci, **settings)
                self.assertEqual([arg for arg in loaded if arg.startswith("tu102_nvlink=")], expected)
        self.exercise(expected_rc=2, TU102_NVLINK="yes")

    def test_standalone_autoload_and_explicit_trial(self):
        _, loaded, config, autoload = self.exercise(
            CONFIGURE_MODPROBE="1", BIND_DEV_NODES="1")
        self.assertIn("blacklist nvidia\n", config)
        self.assertIn("install nvidia /bin/false\n", config)
        self.assertIn("pci_target=*", loaded)
        self.assertIn("pci_target=*", config)
        self.assertEqual(autoload.splitlines(), ["nvidia_rs"])
        self.assertIn("enable nvdriver-devnodes.service", " ".join(self.last_systemctl))

        _, _, config, autoload = self.exercise(
            CONFIGURE_MODPROBE="1", BIND_DEV_NODES="1", AUTOLOAD="0")
        self.assertIsNotNone(config)
        self.assertNotIn("blacklist", config)
        self.assertNotIn("install nvidia", config)
        self.assertIsNone(autoload)
        # Trial mode does not autoload nvidia_rs, so the boot-time binder would wait
        # for a control node nobody creates and fail; it must stay disabled.
        self.assertIn("disable nvdriver-devnodes.service", " ".join(self.last_systemctl))
        self.assertFalse(self.last_policy_lock_left)

        # A rerun with BIND_DEV_NODES=0 installs nothing, but must still disable the unit
        # an earlier persistent install enabled: at boot it would wait 60 s for a control node
        # that nothing creates and then delay the services ordered after it.
        self.exercise(CONFIGURE_MODPROBE="1", BIND_DEV_NODES="0", unit_present=True)
        self.assertIn("disable nvdriver-devnodes.service", " ".join(self.last_systemctl))
        self.assertFalse(self.last_policy_lock_left)

        # A host that manages module loading itself (CONFIGURE_MODPROBE=0) keeps the
        # binder: nvidia_rs still loads at boot, and only the unit creates the
        # /dev/nvidia* nodes its workloads open.
        self.exercise(CONFIGURE_MODPROBE="0", BIND_DEV_NODES="1")
        self.assertIn("enable nvdriver-devnodes.service", " ".join(self.last_systemctl))
        self.assertFalse(self.last_policy_lock_left)

        # Converting a takeover to trial removes the autoload entry before it drops the
        # blacklist: an interrupted conversion then boots with stock still blocked and
        # nothing loading nvidia_rs, which keeps the console. The reverse order would
        # leave nvidia_rs_drm (fbdev=0) able to claim the display ahead of the stock
        # driver that trial mode is supposed to bring back.
        self.exercise(CONFIGURE_MODPROBE="1", BIND_DEV_NODES="0",
                      AUTOLOAD="0", stale_autoload=True)
        self.assertNotIn("modules-load.d/nvdriver.conf", self.last_etc)
        self.assertNotIn("blacklist", self.last_etc["modprobe.d/nvdriver.conf"])
        self.assertLess(self.last_order.index("rm /etc/modules-load.d/nvdriver.conf"),
                        self.last_order.index("write-modprobe"))

        # An all-off rerun writes no configuration file, but the binder reconcile still
        # touches systemd state, so it has to take the same lock an opt-in install does:
        # otherwise its disable can land right after that install enabled the unit.
        self.exercise(unit_present=True)
        self.assertIn("disable nvdriver-devnodes.service", " ".join(self.last_systemctl))
        self.assertIn("mkdir /policy.lock", self.last_order)
        self.assertFalse(self.last_policy_lock_left)

    def test_boot_only_stages_policy_without_a_live_swap(self):
        _, _, config, autoload = self.exercise(
            arguments=("--boot-only",), CONFIGURE_MODPROBE="1", BIND_DEV_NODES="1",
            pci=(("0000:01:00.0", "0x10de", "0x030000", "nvidia"),))
        self.assertIn("blacklist nvidia\n", config)
        self.assertIn("pci_target=*", config)
        self.assertEqual(autoload, "nvidia_rs\n")
        self.assertEqual(self.last_make, ["modules"])
        self.assertTrue(any("kernel-open/nvidia_rs.ko " in cmd for cmd in self.last_sudo))
        self.assertIn("systemctl enable nvdriver-devnodes.service", self.last_systemctl)
        self.assertFalse(any(cmd.startswith(("modprobe ", "rmmod ", "umount ", "udevadm ",
                                             "systemctl stop ", "systemctl start ", "bash "))
                             or cmd.endswith("/unbind") for cmd in self.last_sudo))
        self.assertNotIn("is-active --quiet nvidia-persistenced", self.last_systemctl)
        self.assertIn("running driver was not changed", self.last_proc.stdout)

    def test_boot_only_reports_boot_binder_setup_failure(self):
        self.exercise(arguments=("--boot-only",), CONFIGURE_MODPROBE="1",
                      BIND_DEV_NODES="1", FAIL_ENABLE="1", expected_rc=1)
        self.assertIn("could not enable nvdriver-devnodes.service", self.last_proc.stderr)
        self.assertNotIn("staged for kernel", self.last_proc.stdout)

    def test_boot_only_rejects_disabled_boot_configuration(self):
        for settings in (dict(CONFIGURE_MODPROBE="0"), dict(CONFIGURE_MODPROBE="1", AUTOLOAD="0")):
            with self.subTest(settings=settings):
                self.exercise(arguments=("--boot-only",), expected_rc=2, **settings)
                self.assertEqual(self.last_sudo, [])

    def test_verify_requires_each_expected_gpu_to_be_present_and_owned(self):
        owned, other, unbound, audio, missing = (f"0000:{i:02x}:00.0" for i in range(1, 6))
        pci = (
            (owned, "0x10de", "0x030000", "nvidia_rs"),
            (other, "0x10de", "0x030200", "vfio-pci"),
            (unbound, "0x10de", "0x030200", None),
            (audio, "0x10de", "0x040300", "snd_hda_intel"),
        )
        self.exercise(arguments=("--verify",), pci=pci, expected_rc=1)
        self.assertEqual(self.last_proc.stdout.splitlines(),
                         [f"{owned}: nvidia_rs", f"{other}: vfio-pci", f"{unbound}: unbound"])
        self.assertEqual(self.last_sudo, [])
        self.assertEqual(self.last_make, [])
        self.exercise(arguments=("--verify", owned), pci=pci)
        self.assertEqual(self.last_proc.stdout.strip(), f"{owned}: nvidia_rs")
        self.exercise(arguments=("--verify", owned, missing), pci=pci, expected_rc=1)
        self.assertIn(f"{missing}: NVIDIA GPU not detected", self.last_proc.stderr)


if __name__ == "__main__":
    unittest.main()
