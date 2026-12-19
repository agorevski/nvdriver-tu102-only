#!/usr/bin/env python3
"""Keep one GPU's fan a fixed number of points above the fastest of the other GPUs' fans.

target = min(max, max(other GPUs' fan %) + OFFSET), raised further by a temperature floor
(never lowered by it). NVML is opened and closed every cycle so /dev/nvidia* is held only
briefly. On SIGTERM/SIGINT the controlled GPU is returned to its VBIOS fan curve.

  tools/gpu_fan_offset.py [--bdf 0000:68:00.0] [--offset 10] [--interval 2] [--once] [--reset]
"""
import argparse
import ctypes
import signal
import subprocess
import sys
import time

NVML_SUCCESS = 0
NVML_TEMPERATURE_GPU = 0


class Nvml:
    def __init__(self):
        self.lib = ctypes.CDLL("libnvidia-ml.so.1")

    def _ok(self, rc, what):
        if rc != NVML_SUCCESS:
            self.lib.nvmlErrorString.restype = ctypes.c_char_p
            raise RuntimeError(f"{what}: {self.lib.nvmlErrorString(rc).decode()} ({rc})")

    def __enter__(self):
        self._ok(self.lib.nvmlInit_v2(), "nvmlInit_v2")
        return self

    def __exit__(self, *exc):
        self.lib.nvmlShutdown()

    def handles(self):
        n = ctypes.c_uint()
        self._ok(self.lib.nvmlDeviceGetCount_v2(ctypes.byref(n)), "GetCount")
        out = {}
        for i in range(n.value):
            h = ctypes.c_void_p()
            self._ok(self.lib.nvmlDeviceGetHandleByIndex_v2(i, ctypes.byref(h)), "GetHandle")
            bdf = ctypes.create_string_buffer(64)
            self._ok(self._bus_id(h, bdf), "GetPciInfo")
            out[bdf.value.decode().lower()[-12:]] = h
        return out

    def _bus_id(self, h, buf):
        # nvmlPciInfo_t: busIdLegacy[16], domain, bus, device, pciDeviceId, pciSubSystemId, busId[32]
        class PciInfo(ctypes.Structure):
            _fields_ = [("busIdLegacy", ctypes.c_char * 16), ("domain", ctypes.c_uint),
                        ("bus", ctypes.c_uint), ("device", ctypes.c_uint),
                        ("pciDeviceId", ctypes.c_uint), ("pciSubSystemId", ctypes.c_uint),
                        ("busId", ctypes.c_char * 32)]
        info = PciInfo()
        rc = self.lib.nvmlDeviceGetPciInfo_v3(h, ctypes.byref(info))
        buf.value = info.busId
        return rc

    def num_fans(self, h):
        n = ctypes.c_uint()
        self._ok(self.lib.nvmlDeviceGetNumFans(h, ctypes.byref(n)), "GetNumFans")
        return n.value

    def fan_speed(self, h, fan):
        v = ctypes.c_uint()
        self._ok(self.lib.nvmlDeviceGetFanSpeed_v2(h, fan, ctypes.byref(v)), "GetFanSpeed_v2")
        return v.value

    def minmax(self, h):
        lo, hi = ctypes.c_uint(), ctypes.c_uint()
        self._ok(self.lib.nvmlDeviceGetMinMaxFanSpeed(h, ctypes.byref(lo), ctypes.byref(hi)), "GetMinMax")
        return lo.value, hi.value

    def temp(self, h):
        v = ctypes.c_uint()
        self._ok(self.lib.nvmlDeviceGetTemperature(h, NVML_TEMPERATURE_GPU, ctypes.byref(v)), "GetTemperature")
        return v.value

    def set_fan(self, h, fan, pct):
        self._ok(self.lib.nvmlDeviceSetFanSpeed_v2(h, fan, pct), "SetFanSpeed_v2")

    def reset_fan(self, h, fan):
        self._ok(self.lib.nvmlDeviceSetDefaultFanSpeed_v2(h, fan), "SetDefaultFanSpeed_v2")


def host_healthy():
    """AGENTS.md section 2: no oops taint and no D-state nvidia/nv_open_q thread."""
    try:
        if int(open("/proc/sys/kernel/tainted").read()) & 128:
            return "oops taint bit set"
        ps = subprocess.run(["ps", "-eLo", "stat,comm"], capture_output=True, text=True, timeout=10).stdout
    except Exception as e:  # noqa: BLE001
        return f"health check failed: {e}"
    for line in ps.splitlines():
        stat, _, comm = line.strip().partition(" ")
        if stat.startswith("D") and ("nvidia" in comm or "nv_open_q" in comm):
            return f"D-state thread {comm.strip()}"
    return None


def temp_floor(t):
    # Only ever raises the fan: 0 below 75 C, linear to 100% at 87 C (the observed slowdown band).
    if t < 75:
        return 0
    return min(100, 60 + (t - 75) * 40 // 12)


def cycle(nv, bdf, offset, last):
    hs = nv.handles()
    if bdf not in hs:
        raise RuntimeError(f"{bdf} not visible to NVML (have {sorted(hs)})")
    me = hs[bdf]
    others = [nv.fan_speed(h, f) for b, h in hs.items() if b != bdf for f in range(nv.num_fans(h))]
    if not others:
        raise RuntimeError("no other GPU fans to follow")
    lo, hi = nv.minmax(me)
    t = nv.temp(me)
    target = max(lo, min(hi, max(max(others) + offset, temp_floor(t))))
    if target != last:
        for f in range(nv.num_fans(me)):
            nv.set_fan(me, f, target)
    return target, max(others), t


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bdf", default="0000:68:00.0")
    ap.add_argument("--offset", type=int, default=10)
    ap.add_argument("--interval", type=float, default=2.0)
    ap.add_argument("--once", action="store_true")
    ap.add_argument("--reset", action="store_true", help="return the GPU to its VBIOS fan curve and exit")
    a = ap.parse_args()
    bdf = a.bdf.lower()[-12:]

    def reset():
        try:
            with Nvml() as nv:
                me = nv.handles()[bdf]
                for f in range(nv.num_fans(me)):
                    nv.reset_fan(me, f)
            print(f"{bdf}: fan returned to VBIOS curve", flush=True)
        except Exception as e:  # noqa: BLE001
            print(f"{bdf}: reset failed: {e}", flush=True)

    if a.reset:
        reset()
        return 0

    stop = []
    signal.signal(signal.SIGTERM, lambda *_: stop.append(1))
    signal.signal(signal.SIGINT, lambda *_: stop.append(1))
    last, controlling = None, False
    while not stop:
        bad = host_healthy()
        if bad:
            # Stop touching the GPUs entirely; firmware thermal protection still applies.
            print(f"stopping: {bad}", flush=True)
            return 1
        try:
            with Nvml() as nv:
                target, ref, t = cycle(nv, bdf, a.offset, last)
                controlling = True
            if target != last:
                print(f"{bdf}: fan {target}% (others max {ref}%, offset {a.offset}, temp {t} C)", flush=True)
            last = target
        except Exception as e:  # noqa: BLE001
            print(f"cycle failed: {e}", flush=True)
            last = None
        if a.once:
            break
        time.sleep(a.interval)
    if controlling and not a.once:
        reset()
    return 0


if __name__ == "__main__":
    sys.exit(main())
