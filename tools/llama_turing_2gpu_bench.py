#!/usr/bin/env python3
"""Two-GPU (physical 2,3) llama.cpp long-context benchmark orchestrator for Quadro RTX 8000 (TU102).

Single entry point for the llama_turing_2gpu suite: environment discovery, GPU identity validation,
model and prompt checks, preflight per split mode, a round-robin clean measurement matrix with
nvidia-smi telemetry, an optional profiling pass, the CUDA peer bench, aggregation and the report.
See docs/LLAMA_TURING_2GPU_BENCH.md for methodology, formulas and the artifact layout.

Physical GPUs 0 and 1 are never used: every CUDA process runs with CUDA_DEVICE_ORDER=PCI_BUS_ID
and CUDA_VISIBLE_DEVICES=<physical gpus>, under `timeout`, behind a driver health gate and an
exclusive flock so that no two GPU processes overlap.
"""
from __future__ import annotations

import argparse
import contextlib
import datetime as dt
import fcntl
import hashlib
import importlib.util
import json
import logging
import math
import os
import platform
import re
import shlex
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path
from types import ModuleType
from typing import Any, Callable, Iterable, Iterator, Sequence

ROOT = Path(__file__).resolve().parents[1]
HELPERS = ROOT / "tools" / "llama_turing_2gpu"
DOC = "docs/LLAMA_TURING_2GPU_BENCH.md"
# Local models selectable by name with --model (a path still works). The tool never downloads them.
MODEL_PRESETS = {
    "qwen4-35b-a3b": Path("/home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf"),
    "muse-glimmer-1.5-30b": Path("/home/algore/models/muse-glimmer-1.5-30b-gguf/Muse-Glimmer-1.5-30B-INT4-Q4_K.gguf"),
}
DEFAULT_MODEL = MODEL_PRESETS["qwen4-35b-a3b"]
DEFAULT_HARNESS = ROOT / "target" / "llama_turing_2gpu" / "bin" / "llama_kv_harness"
DEFAULT_PEER_BENCH = ROOT / "target" / "llama_turing_2gpu" / "bin" / "peer_bench"
DEFAULT_OUTPUT = ROOT / "artifacts" / "llama_turing_2gpu"
DEFAULT_LOCK = Path("/tmp/llama_turing_2gpu.gpu.lock")
FORBIDDEN_GPUS = frozenset({0, 1})
SPLIT_MODES = ("none", "layer", "row", "tensor")
WORKLOADS = ("prefill", "decode", "e2e")
TAINT_OOPS = 128
LOW_N = 20
PREFLIGHT_PROMPT = 512
PREFLIGHT_GEN = 8
TELEMETRY_FIELDS = (
    "timestamp", "index", "pci.bus_id", "utilization.gpu", "utilization.memory", "memory.used",
    "memory.total", "clocks.sm", "clocks.mem", "power.draw", "temperature.gpu",
    "clocks_event_reasons.active", "pcie.link.gen.current", "pcie.link.width.current", "pstate",
)
GPU_QUERY_FIELDS = (
    "index", "name", "pci.bus_id", "uuid", "memory.total", "memory.used", "memory.free",
    "clocks.sm", "clocks.mem", "clocks.max.sm", "clocks.max.memory", "power.limit", "power.draw",
    "temperature.gpu", "pcie.link.gen.current", "pcie.link.gen.max", "pcie.link.width.current",
    "pcie.link.width.max", "persistence_mode", "clocks_event_reasons.active", "vbios_version",
    "pstate", "compute_cap", "driver_version",
)
# Per-device buffers other than CUDA<n> model weights (those use llama_cpp_load.CUDA_WEIGHTS).
OTHER_BUFFERS = re.compile(
    r"(?<![\w(])(CUDA\d+|CUDA_Split|CUDA_Host|CPU(?:_Mapped|_REPACK)?|Meta\(\))\s+(model|KV|compute|RS|output)"
    r"\s+buffer size\s*=\s*([0-9.]+)\s*MiB")
OFFLOADED = re.compile(r"offloaded\s+(\d+)\s*/\s*(\d+)\s+layers to GPU")
QUANT = re.compile(r"((?:UD-)?(?:IQ\d\w*?|Q\d(?:_[A-Z0-9]+)*|BF16|F16|F32))(?:-\d{5}-of-\d{5})?$", re.IGNORECASE)
ROW_SPLIT_REMOVAL = "74976e1ae"
# (pattern in the process output, classification); a known cause is never attributed to nvidia_rs.
KNOWN_FAILURES = (
    (re.compile(r"does not support split buffers"),
     f"unsupported by llama.cpp build: CUDA row split removed upstream ({ROW_SPLIT_REMOVAL})"),
)
FTRACE_SYMBOLS = (
    "nv_rs_rmapi_ioctl", "nv_rs_unlocked_ioctl", "nv_rs_uvm_ioctl", "nv_rs_uvm_fault_work_fn", "nv_rs_rmapi_fault",
    "nv_rs_rmapi_userd_fault", "nv_rs_dyn_bar1_fault", "nv_rs_rmapi_mmap", "nv_rs_uvm_mmap", "nv_rs_rmapi_dma_map_alloc",
    "nv_rs_rmapi_dma_map_whole", "nv_rs_rmapi_dma_map_unmap_hw", "nv_rs_dma_sync_range", "nv_rs_dma_sync_range_dev",
    "nv_rs_dma_sync_range_cpu", "nv_rs_uvm_cpu_to_dma",
    "nv_rs_gsp_sessions_lock", "nv_rs_gsp_sessions_unlock", "nv_rs_rmapi_node_lock", "nv_rs_rmapi_node_trylock",
    "nv_rs_rmapi_node_unlock", "nv_rs_rmapi_lock_is_contended", "nv_rs_fast_semsurf_lock_acquire",
    "nv_rs_fast_semsurf_lock_release",
)
# Report categories for driver functions, matched by name prefix in order.
FTRACE_CATEGORIES = (
    ("UVM faults", ("nv_rs_uvm_fault", "nv_rs_rmapi_fault", "nv_rs_rmapi_userd_fault", "nv_rs_dyn_bar1_fault")),
    ("DMA mapping/sync", ("nv_rs_rmapi_dma_", "nv_rs_dma_sync", "nv_rs_uvm_cpu_to_dma")),
    ("lock contention", ("nv_rs_rmapi_node_", "nv_rs_rmapi_lock", "nv_rs_fast_semsurf_lock", "nv_rs_gsp_sessions_")),
    ("GSP RPC queue", ("nv_rs_gsp_",)),
    ("RMAPI ioctl latency", ("nv_rs_rmapi_ioctl", "nv_rs_unlocked_ioctl", "nv_rs_uvm_ioctl", "nv_rs_rmapi_mmap",
                             "nv_rs_uvm_mmap")),
)
LOG = logging.getLogger("llama_turing_2gpu")


def load_module(name: str, path: Path) -> ModuleType | None:
    """Import a sibling tool by path (tools/ is not a package)."""
    if not path.is_file():
        return None
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        return None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


_LOADER = load_module("llama_cpp_load", ROOT / "tools" / "llama_cpp_load.py")
if _LOADER is None:  # pragma: no cover - repository layout invariant
    raise SystemExit("tools/llama_cpp_load.py is required")
LOADER: ModuleType = _LOADER


def profiling_module() -> ModuleType | None:
    try:
        return load_module("llama_turing_2gpu_profiling", HELPERS / "profiling.py")
    except Exception as error:  # noqa: BLE001 - the helper is optional and owned by another tool
        LOG.warning("profiling.py failed to import: %s", error)
        return None


class BenchError(RuntimeError):
    """A configuration or validation error that stops the run before or during GPU work."""


class AbortRun(BenchError):
    """Stop the whole run; partial results are still written."""


# --------------------------------------------------------------------------- pure helpers


def utc_now() -> float:
    return time.time()


def normalize_bus_id(value: str) -> str:
    """Normalize a PCI bus id: nvidia-smi `00000000:67:00.0` and ggml `0000:67:00.0` -> `0000:67:00.0`."""
    text = value.strip().lower()
    match = re.fullmatch(r"(?:([0-9a-f]{1,8}):)?([0-9a-f]{1,2}):([0-9a-f]{1,2})\.([0-7])", text)
    if not match:
        raise ValueError(f"not a PCI bus id: {value!r}")
    domain, bus, device, function = match.groups()
    return f"{int(domain or '0', 16):04x}:{int(bus, 16):02x}:{int(device, 16):02x}.{function}"


def parse_physical_gpus(text: str | Sequence[int]) -> list[int]:
    items = [int(part) for part in text.split(",") if part.strip()] if isinstance(text, str) else [int(x) for x in text]
    if len(items) != 2 or len(set(items)) != 2:
        raise BenchError(f"--physical-gpus must name exactly two distinct GPUs, got {items}")
    if any(index < 0 for index in items):
        raise BenchError("--physical-gpus indices must be non-negative")
    forbidden = sorted(FORBIDDEN_GPUS.intersection(items))
    if forbidden:
        raise BenchError(f"refusing physical GPU(s) {forbidden}: GPUs 0 and 1 must never be used by this benchmark")
    return items


def gpu_mapping(physical: Sequence[int], bus_ids: Sequence[str]) -> dict[str, Any]:
    return {
        "physical_gpu_indices": list(physical),
        "cuda_visible_devices": list(range(len(physical))),
        "cuda_visible_devices_env": ",".join(str(index) for index in physical),
        "cuda_device_order": "PCI_BUS_ID",
        "pci_bus_ids": list(bus_ids),
    }


def validate_device_identity(devices: Sequence[dict[str, Any]], expected_bus: Sequence[str]) -> list[str]:
    """Check that the harness saw exactly the expected devices, in CUDA order, by PCI bus id."""
    errors: list[str] = []
    if len(devices) != len(expected_bus):
        errors.append(f"harness saw {len(devices)} CUDA device(s), expected exactly {len(expected_bus)}")
    expected = [normalize_bus_id(bus) for bus in expected_bus]
    for position, device in enumerate(devices):
        raw = device.get("pci_bus_id")
        try:
            seen = normalize_bus_id(str(raw))
        except ValueError:
            errors.append(f"CUDA device {position} has an unparseable pci_bus_id {raw!r}")
            continue
        if device.get("index", position) != position:
            errors.append(f"CUDA device at position {position} reports index {device.get('index')}")
        if position >= len(expected):
            errors.append(f"unexpected extra CUDA device {position} at {seen}")
        elif seen != expected[position]:
            where = f" (expected bus is at CUDA position {expected.index(seen)})" if seen in expected else ""
            errors.append(f"CUDA device {position} is {seen}, expected {expected[position]}{where}")
    return errors


def parse_jsonl(text: str) -> tuple[list[dict[str, Any]], list[str]]:
    """Split harness stdout into JSON event objects and garbage lines (kept for the record)."""
    events: list[dict[str, Any]] = []
    garbage: list[str] = []
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        try:
            value = json.loads(stripped)
        except json.JSONDecodeError:
            garbage.append(line[:500])
            continue
        if isinstance(value, dict) and isinstance(value.get("event"), str):
            events.append(value)
        else:
            garbage.append(line[:500])
    return events, garbage


def _positive(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value) and value > 0


def validate_prompt_event(event: dict[str, Any] | None, prompt_tokens: int) -> list[str]:
    if event is None:
        return ["no prompt event"]
    reasons = []
    if event.get("prompt_tokens") != prompt_tokens:
        reasons.append(f"prompt_tokens {event.get('prompt_tokens')} != requested {prompt_tokens}")
    if event.get("requested_tokens") not in (None, prompt_tokens):
        reasons.append(f"requested_tokens {event.get('requested_tokens')} != {prompt_tokens}")
    if not isinstance(event.get("token_sha256"), str) or not event.get("token_sha256"):
        reasons.append("prompt event has no token_sha256")
    return reasons


def validate_run_event(event: dict[str, Any], workload: str, prompt_tokens: int, gen_tokens: int) -> list[str]:
    """Contract checks for one `run` event; an empty list means valid."""
    reasons: list[str] = []
    if event.get("mode") != workload:
        reasons.append(f"mode {event.get('mode')!r} != {workload!r}")
    if event.get("prefill_tokens") != prompt_tokens:
        reasons.append(f"prefill_tokens {event.get('prefill_tokens')} != {prompt_tokens}")
    if not _positive(event.get("prefill_elapsed_s")):
        reasons.append("prefill_elapsed_s missing or not positive")
    if not _positive(event.get("total_elapsed_s")):
        reasons.append("total_elapsed_s missing or not positive")
    if workload == "prefill":
        if event.get("kv_tokens_after") not in (None, prompt_tokens):
            reasons.append(f"kv_tokens_after {event.get('kv_tokens_after')} != {prompt_tokens}")
        return reasons
    if event.get("decode_output_tokens") != gen_tokens:
        reasons.append(f"decode_output_tokens {event.get('decode_output_tokens')} != {gen_tokens}")
    if event.get("decode_forward_passes") not in (None, gen_tokens):
        reasons.append(f"decode_forward_passes {event.get('decode_forward_passes')} != {gen_tokens}")
    if event.get("decode_context_tokens") not in (None, prompt_tokens):
        reasons.append(f"decode_context_tokens {event.get('decode_context_tokens')} != {prompt_tokens}")
    if event.get("kv_tokens_after") != prompt_tokens + gen_tokens:
        reasons.append(f"kv_tokens_after {event.get('kv_tokens_after')} != {prompt_tokens + gen_tokens}")
    ids = event.get("output_token_ids")
    if not isinstance(ids, list) or len(ids) != gen_tokens:
        reasons.append(f"len(output_token_ids) {len(ids) if isinstance(ids, list) else None} != {gen_tokens}")
    if not _positive(event.get("decode_elapsed_s")):
        reasons.append("decode_elapsed_s missing or not positive")
    return reasons


def throughput(event: dict[str, Any]) -> dict[str, float | None]:
    """Contract formulas: prefill = P/prefill_s, decode = G/decode_s, e2e = (P+G)/total_s, generation = G/total_s."""
    prompt = event.get("prefill_tokens")
    gen = event.get("decode_output_tokens") or 0
    prefill_s, decode_s, total_s = (event.get(key) if _positive(event.get(key)) else None
                                    for key in ("prefill_elapsed_s", "decode_elapsed_s", "total_elapsed_s"))
    result: dict[str, float | None] = dict.fromkeys(
        ("prefill_tokens_per_second", "decode_tokens_per_second", "e2e_tokens_per_second", "generation_tokens_per_second"))
    if isinstance(prompt, int) and prefill_s is not None:
        result["prefill_tokens_per_second"] = prompt / prefill_s
    if gen and decode_s is not None:
        result["decode_tokens_per_second"] = gen / decode_s
    if gen and isinstance(prompt, int) and total_s is not None:
        result["e2e_tokens_per_second"] = (prompt + gen) / total_s
        result["generation_tokens_per_second"] = gen / total_s
    return result


def nearest_rank(sorted_values: Sequence[float], quantile: float) -> float:
    rank = max(1, math.ceil(quantile * len(sorted_values)))
    return sorted_values[rank - 1]


def describe(values: Iterable[float | None]) -> dict[str, Any]:
    """median/mean/stdev(sample)/min/max/p95 (nearest rank) with a low-n flag; None values are skipped."""
    data = sorted(float(v) for v in values if v is not None and math.isfinite(v))
    n = len(data)
    if not n:
        return {"n": 0, "median": None, "mean": None, "stdev": None, "min": None, "max": None,
                "p95": None, "p95_low_n": True, "cv": None}
    mean = sum(data) / n
    middle = n // 2
    median = data[middle] if n % 2 else (data[middle - 1] + data[middle]) / 2
    stdev = math.sqrt(sum((x - mean) ** 2 for x in data) / (n - 1)) if n > 1 else None
    return {"n": n, "median": median, "mean": mean, "stdev": stdev, "min": data[0], "max": data[-1],
            "p95": nearest_rank(data, 0.95), "p95_low_n": n < LOW_N,
            "cv": stdev / mean if stdev is not None and mean else None}


def round_robin_order(configs: Sequence[str], reps: int) -> list[tuple[int, list[str]]]:
    """Rounds 1..reps; odd rounds run configs forward (ABC), even rounds reversed (CBA)."""
    return [(r, list(configs) if r % 2 else list(reversed(configs))) for r in range(1, reps + 1)]


def quant_from_filename(name: str) -> str | None:
    stem = name[:-5] if name.endswith(".gguf") else name
    match = QUANT.search(stem)
    return match.group(1) if match else None


def parse_llama_log(text: str) -> dict[str, Any]:
    """Per-device buffer sizes (MiB) and offloaded layers from a llama.cpp log."""
    buffers: dict[str, dict[str, float]] = {}
    for device, mib in LOADER.CUDA_WEIGHTS.findall(text):
        buffers.setdefault(device, {})["model"] = buffers.get(device, {}).get("model", 0.0) + float(mib)
    for device, kind, mib in OTHER_BUFFERS.findall(text):
        if kind == "model" and re.fullmatch(r"CUDA\d+", device):
            continue  # already counted through CUDA_WEIGHTS
        slot = buffers.setdefault(device, {})
        slot[kind] = slot.get(kind, 0.0) + float(mib)
    offloaded = OFFLOADED.search(text)
    return {
        "buffers_mib": buffers,
        "offloaded_layers": int(offloaded.group(1)) if offloaded else None,
        "total_layers": int(offloaded.group(2)) if offloaded else None,
    }


def parse_float(value: str) -> float | None:
    try:
        number = float(value.strip().split()[0])
    except (ValueError, IndexError):
        return None
    return number if math.isfinite(number) else None


def parse_telemetry_csv(path: Path) -> list[dict[str, Any]]:
    """Read gpu_telemetry.csv (header: unix_time,physical_index,<nvidia-smi fields>)."""
    if not path.is_file():
        return []
    lines = path.read_text(errors="replace").splitlines()
    if not lines:
        return []
    header = [h.strip() for h in lines[0].split(",")]
    rows = []
    for line in lines[1:]:
        cells = [c.strip() for c in line.split(",")]
        if len(cells) != len(header):
            continue
        row: dict[str, Any] = dict(zip(header, cells))
        try:
            row["unix_time"] = float(row["unix_time"])
            row["physical_index"] = int(row["physical_index"])
        except (KeyError, ValueError):
            continue
        for key in ("utilization.gpu", "utilization.memory", "memory.used", "memory.total", "clocks.sm",
                    "clocks.mem", "power.draw", "temperature.gpu"):
            if key in row:
                row[key] = parse_float(row[key])
        rows.append(row)
    return rows


def build_prompt_text(docs: Sequence[Path], min_bytes: int) -> str:
    """Deterministic prompt: sorted docs, each with a header, until min_bytes is reached (all if short)."""
    parts: list[str] = []
    size = 0
    for path in sorted(docs, key=lambda p: p.name):
        chunk = f"=== {path.name} ===\n{path.read_text(encoding='utf-8', errors='replace')}\n"
        parts.append(chunk)
        size += len(chunk.encode())
        if size >= min_bytes:
            break
    return "".join(parts)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def parse_nvlink_status(text: str) -> dict[str, Any]:
    """`nvidia-smi nvlink -s`: active links report a rate in GB/s, inactive ones `<inactive>`."""
    active = re.findall(r"Link\s+(\d+):\s*([0-9.]+)\s*GB/s", text)
    inactive = re.findall(r"Link\s+(\d+):\s*<inactive>", text)
    return {"active_links": len(active), "inactive_links": len(inactive),
            "active_gbps": [float(rate) for _, rate in active]}


def parse_topo_pair(text: str, first: int, second: int) -> str | None:
    """Return the `topo -m` connection type between GPU<first> and GPU<second> (e.g. PIX, NV2)."""
    text = re.sub(r"\x1b\[[0-9;]*m", "", text)
    lines = [line for line in text.splitlines() if line.strip()]
    if not lines:
        return None
    header = re.split(r"\s+", lines[0].strip())
    columns = [h for h in header if h.startswith("GPU")]
    target = f"GPU{second}"
    if target not in columns:
        return None
    column = columns.index(target)
    for line in lines[1:]:
        cells = re.split(r"\s+", line.strip())
        if cells and cells[0] == f"GPU{first}" and len(cells) > column + 1:
            return cells[column + 1]
    return None


# --------------------------------------------------------------------------- health, lock, processes

TAINTED_PATH = Path("/proc/sys/kernel/tainted")
DSTATE_COMM = re.compile(r"nv_open_q|nvidia")
DSTATE_SAMPLES = 6
DSTATE_INTERVAL_S = 0.5
RECORDED_ENV = ("PATH", "LD_LIBRARY_PATH", "CUDA_DEVICE_ORDER", "CUDA_VISIBLE_DEVICES", "LANG", "LC_ALL")


def read_tainted() -> int:
    return int(TAINTED_PATH.read_text().strip())


def dstate_driver_threads() -> list[dict[str, Any]]:
    """Threads in uninterruptible sleep whose name matches nvidia/nv_open_q, with pid/tid/wchan."""
    out = subprocess.run(["ps", "-eLo", "pid=,tid=,stat=,wchan:32=,comm="], capture_output=True, text=True,
                         timeout=20, check=False).stdout
    threads = []
    for line in out.splitlines():
        parts = line.split(None, 4)
        if len(parts) == 5 and parts[2].startswith("D") and DSTATE_COMM.search(parts[4]):
            threads.append({"pid": int(parts[0]), "tid": int(parts[1]), "stat": parts[2], "wchan": parts[3],
                            "comm": parts[4].strip()})
    return threads


def persistent_dstate(first: list[dict[str, Any]], samples: int = DSTATE_SAMPLES, interval_s: float = DSTATE_INTERVAL_S
                      ) -> tuple[list[dict[str, Any]], list[dict[str, Any]], list[list[dict[str, Any]]]]:
    """Re-sample D-state threads by tid. A thread is a hang only if the same tid is in D in every sample;
    a driver ioctl (e.g. our own nvidia-smi sampler) can be in D for a moment without anything being wrong."""
    history = [first]
    stuck = {t["tid"] for t in first}
    for _ in range(samples):
        if not stuck:
            break
        time.sleep(interval_s)
        current = dstate_driver_threads()
        history.append(current)
        stuck &= {t["tid"] for t in current}
    persistent = [t for t in first if t["tid"] in stuck]
    transient = [t for t in first if t["tid"] not in stuck]
    return persistent, transient, history


def health_check(baseline: int) -> dict[str, Any]:
    """AGENTS.md section 2 gate: no oops taint (bit 128, checked immediately) and no nvidia/nv_open_q thread that
    stays in D state across ~3 s of re-sampling by tid."""
    tainted = read_tainted()
    oops = bool(tainted & TAINT_OOPS)
    first = [] if oops else dstate_driver_threads()
    persistent, transient, history = persistent_dstate(first) if first else ([], [], [first])
    for thread in transient:
        LOG.warning("transient D state (cleared on re-sample, not a hang): tid %s comm %s wchan %s",
                    thread["tid"], thread["comm"], thread["wchan"])
    return {"ok": not oops and not persistent, "tainted": tainted, "baseline_tainted": baseline,
            "new_taint_bits": tainted & ~baseline, "oops_bit_set": oops,
            "oops_bit_new": oops and not baseline & TAINT_OOPS, "dstate_threads": persistent,
            "dstate_transient": transient, "dstate_samples": len(history), "checked_unix": utc_now()}


@contextlib.contextmanager
def gpu_lock(path: Path, timeout_s: float) -> Iterator[float]:
    """Exclusive flock shared by every tool of the suite; yields the wait time in seconds."""
    fd = os.open(path, os.O_CREAT | os.O_RDWR | os.O_CLOEXEC, 0o666)
    start = time.monotonic()
    try:
        while True:
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except BlockingIOError:
                if time.monotonic() - start > timeout_s:
                    raise AbortRun(f"GPU lock {path} still held by another process after {timeout_s:.0f}s") from None
                time.sleep(1.0)
        yield time.monotonic() - start
    finally:
        with contextlib.suppress(OSError):
            fcntl.flock(fd, fcntl.LOCK_UN)
        os.close(fd)


def descendants(pid: int) -> set[int]:
    """pid and all of its descendants, from /proc/<pid>/task/*/children."""
    seen = {pid}
    stack = [pid]
    while stack:
        current = stack.pop()
        try:
            tasks = list(Path(f"/proc/{current}/task").iterdir())
        except OSError:
            continue
        for task in tasks:
            try:
                children = (task / "children").read_text().split()
            except OSError:
                continue
            for child in map(int, children):
                if child not in seen:
                    seen.add(child)
                    stack.append(child)
    return seen


def wait_for_child(pid: int, wait_s: float = 5.0) -> int:
    """The first descendant of a `timeout` wrapper (the real workload), or pid itself."""
    deadline = time.monotonic() + wait_s
    while time.monotonic() < deadline:
        children = descendants(pid) - {pid}
        if children:
            return min(children)
        time.sleep(0.05)
    return pid


def kill_group(proc: subprocess.Popen[Any], wait_s: float = 30.0) -> None:
    """SIGKILL a child started with start_new_session=True (its pid is its process group) and reap it."""
    with contextlib.suppress(ProcessLookupError, PermissionError):
        os.killpg(proc.pid, signal.SIGKILL)
    with contextlib.suppress(subprocess.TimeoutExpired):
        proc.wait(timeout=wait_s)


class _Signalled(AbortRun):
    """Raised from a SIGTERM/SIGHUP handler so that every finally block (ftrace restore, samplers) runs."""


def install_signal_handlers() -> None:
    def handler(signum: int, _frame: Any) -> None:
        # Later signals are ignored so the cleanup triggered by the first one can finish.
        for sig in (signal.SIGTERM, signal.SIGHUP):
            signal.signal(sig, signal.SIG_IGN)
        raise _Signalled(f"received {signal.Signals(signum).name}; stopping the run")

    for sig in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, handler)


def tail(text: str, lines: int = 40) -> str:
    return "\n".join(text.splitlines()[-lines:])


class LineSampler:
    """Run a long-lived sampling command and stream its stdout lines, timestamped, into a file."""

    def __init__(self, argv: list[str], out_path: Path, header: str | None,
                 formatter: Callable[[float, str], str | None]) -> None:
        self.argv = argv
        self.out_path = out_path
        self.header = header
        self.formatter = formatter
        self.proc: subprocess.Popen[str] | None = None
        self.thread: threading.Thread | None = None
        self.lines = 0
        self.stderr = ""

    def start(self) -> None:
        self.out_path.parent.mkdir(parents=True, exist_ok=True)
        self.handle = self.out_path.open("a" if self.out_path.exists() else "w", encoding="utf-8")
        if self.header and self.out_path.stat().st_size == 0:
            self.handle.write(self.header + "\n")
        self.proc = subprocess.Popen(self.argv, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                     start_new_session=True)
        self.thread = threading.Thread(target=self._pump, daemon=True)
        self.thread.start()

    def _pump(self) -> None:
        assert self.proc is not None and self.proc.stdout is not None
        try:
            for line in self.proc.stdout:
                formatted = self.formatter(utc_now(), line.rstrip("\n"))
                if formatted is not None:
                    self.handle.write(formatted + "\n")
                    self.handle.flush()
                    self.lines += 1
        except (ValueError, OSError):
            pass  # stream closed during stop(); nothing left to record

    def stop(self) -> dict[str, Any]:
        if self.proc is None:
            return {"lines": 0}
        exited_early = self.proc.poll() is not None
        if not exited_early:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(self.proc.pid, signal.SIGTERM)
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(self.proc.pid, signal.SIGKILL)
            self.proc.wait(timeout=10)
        # Only the pump thread reads stdout: let it drain to EOF before the output file is closed.
        if self.thread:
            self.thread.join(timeout=10)
        err = ""
        if self.proc.stderr is not None:
            with contextlib.suppress(ValueError, OSError):
                err = self.proc.stderr.read()
            self.proc.stderr.close()
        if self.proc.stdout is not None and not (self.thread and self.thread.is_alive()):
            self.proc.stdout.close()
        self.handle.close()
        self.stderr = err or ""
        return {"lines": self.lines, "exited_early": exited_early, "exit_code": self.proc.returncode,
                "stderr_tail": tail(self.stderr, 10), "path": str(self.out_path)}


def telemetry_formatter(fields: Sequence[str]) -> Callable[[float, str], str | None]:
    index_column = list(fields).index("index") if "index" in fields else None

    def fmt(now: float, line: str) -> str | None:
        cells = [cell.strip() for cell in line.split(",")]
        if len(cells) != len(fields):
            return None
        physical = cells[index_column] if index_column is not None else ""
        return ",".join([f"{now:.3f}", physical, *(cell.replace(",", ";") for cell in cells)])

    return fmt


class Context:
    """Run-wide state: arguments, paths, the GPU identity, and the subprocess journal."""

    def __init__(self, args: argparse.Namespace, run_dir: Path) -> None:
        self.args = args
        self.run_dir = run_dir
        self.logs = run_dir / "logs"
        self.physical: list[int] = parse_physical_gpus(args.physical_gpus)
        self.bus_ids: list[str] = []
        self.forbidden_bus: set[str] = set()
        self.commands: list[dict[str, Any]] = []
        self.baseline_tainted = read_tainted()
        self.health_log: list[dict[str, Any]] = []
        self.nvsmi = args.nvidia_smi

    def write_json(self, name: str, value: Any) -> None:
        path = self.run_dir / name
        temp = path.with_suffix(path.suffix + ".partial")
        temp.write_text(json.dumps(value, indent=2, sort_keys=False, default=str) + "\n")
        temp.replace(path)

    def flush_commands(self) -> None:
        self.write_json("commands.json", self.commands)

    def cuda_env(self) -> tuple[dict[str, str], dict[str, str]]:
        overrides = {"CUDA_DEVICE_ORDER": "PCI_BUS_ID",
                     "CUDA_VISIBLE_DEVICES": ",".join(str(i) for i in self.physical)}
        env = dict(os.environ)
        env.update(overrides)
        return env, overrides

    def record(self, label: str, argv: Sequence[str], overrides: dict[str, str], **extra: Any) -> dict[str, Any]:
        env = dict(os.environ)
        env.update(overrides)
        entry = {"label": label, "argv": list(argv), "shell": shlex.join(argv), "env_overrides": overrides,
                 "env_recorded": {key: env[key] for key in RECORDED_ENV if key in env},
                 "env_note": "other variables are inherited from the orchestrator and not recorded", **extra}
        self.commands.append(entry)
        return entry

    def gate(self, label: str) -> dict[str, Any]:
        state = health_check(self.baseline_tainted)
        state["before"] = label
        self.health_log.append(state)
        if not state["ok"]:
            raise AbortRun(f"driver health gate failed before {label}: tainted={state['tainted']} "
                           f"dstate={state['dstate_threads']}; stop all GPU work (AGENTS.md section 2)")
        return state

    def run(self, label: str, argv: Sequence[str], *, gpu: bool, timeout: float,
            on_start: Callable[[int], None] | None = None, watch: bool = False,
            stdin_text: str | None = None) -> dict[str, Any]:
        """Run one subprocess; GPU processes get the health gate, lock, CUDA env and a `timeout` wrapper."""
        self.logs.mkdir(parents=True, exist_ok=True)
        if gpu:
            env, overrides = self.cuda_env()
            full = ["timeout", "--kill-after=15", str(max(1, int(timeout))), *argv]
        else:
            env, overrides = dict(os.environ), {}
            full = list(argv)
        entry = self.record(label, full, overrides, gpu=gpu, timeout_s=timeout)
        with contextlib.ExitStack() as stack:
            if gpu:
                # Lock first, then the health gate, so the check and the process that relies on it are atomic.
                entry["lock_wait_s"] = stack.enter_context(gpu_lock(Path(self.args.lock_file), self.args.lock_timeout))
                entry["health"] = self.gate(label)
            entry["started_unix"] = utc_now()
            started = time.monotonic()
            proc = subprocess.Popen(full, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                    stdin=subprocess.PIPE if stdin_text is not None else subprocess.DEVNULL,
                                    text=True, env=env, cwd=ROOT, start_new_session=True)
            entry["pid"] = proc.pid
            watcher = GpuWatch(self, proc.pid) if watch else None
            timed_out = False
            try:
                if watcher:
                    watcher.start()
                if on_start:
                    on_start(proc.pid)
                try:
                    out, err = proc.communicate(stdin_text, timeout=timeout + 30)
                except subprocess.TimeoutExpired:
                    timed_out = True
                    with contextlib.suppress(ProcessLookupError):
                        os.killpg(proc.pid, signal.SIGKILL)
                    try:
                        out, err = proc.communicate(timeout=30)
                    except subprocess.TimeoutExpired:
                        out, err = "", "process did not exit after SIGKILL (possible D state)"
            except BaseException:
                # Signal or error while the child runs: kill its whole group and reap it while the lock is still held.
                kill_group(proc)
                entry.update(ended_unix=utc_now(), exit_code=proc.returncode, aborted=True)
                if watcher:
                    watcher.stop()
                self.flush_commands()
                raise
            entry["watch"] = watcher.stop() if watcher else None
        entry.update(ended_unix=utc_now(), duration_s=time.monotonic() - started, exit_code=proc.returncode,
                     timed_out=timed_out or (gpu and proc.returncode in (124, 137)))
        if gpu:
            (self.logs / f"{label}.stderr").write_text(err or "")
        self.flush_commands()
        return {"label": label, "argv": full, "exit_code": proc.returncode, "timed_out": entry["timed_out"],
                "stdout": out or "", "stderr": err or "", "duration_s": entry["duration_s"],
                "started_unix": entry["started_unix"], "ended_unix": entry["ended_unix"], "watch": entry["watch"],
                "pid": proc.pid}

    @contextlib.contextmanager
    def gpu_section(self, label: str, argv: Sequence[str]) -> Iterator[dict[str, Any]]:
        """Gate + lock + journal for a GPU command launched by a helper (strace/nsys wrappers)."""
        _, overrides = self.cuda_env()
        entry = self.record(label, argv, overrides, gpu=True, launched_by="profiling helper")
        with gpu_lock(Path(self.args.lock_file), self.args.lock_timeout) as waited:
            entry["lock_wait_s"] = waited
            entry["health"] = self.gate(label)
            entry["started_unix"] = utc_now()
            try:
                yield entry
            finally:
                entry["ended_unix"] = utc_now()
                self.flush_commands()

    def nvidia_smi(self, label: str, *args: str, timeout: float = 30) -> dict[str, Any]:
        return self.run(label, [self.nvsmi, *args], gpu=False, timeout=timeout)

    def harness_argv(self, mode: str, config: str, *, prompt_tokens: int, gen_tokens: int, ctx_size: int,
                     warmup: int, reps: int, llama_log: Path, tokens_out: Path | None = None) -> list[str]:
        a = self.args
        argv = [str(a.harness), "--model", str(a.model), "--mode", mode, "--prompt-file", str(self.run_dir / "prompt.txt"),
                "--prompt-tokens", str(prompt_tokens), "--gen-tokens", str(gen_tokens), "--ctx-size", str(ctx_size),
                "--batch-size", str(a.batch_size), "--ubatch-size", str(a.ubatch_size), "--split-mode", config,
                "--main-gpu", "0", "--n-gpu-layers", str(a.n_gpu_layers), "--flash-attn", a.flash_attn,
                "--seed", str(a.seed), "--warmup", str(warmup), "--reps", str(reps),
                "--expect-devices", str(len(self.physical)), "--llama-log", str(llama_log)]
        if config != "none" and a.tensor_split_resolved:
            argv += ["--tensor-split", a.tensor_split_resolved]
        if a.threads:
            argv += ["--threads", str(a.threads)]
        if tokens_out is not None:
            argv += ["--tokens-out", str(tokens_out)]
        return argv


class GpuWatch:
    """Poll `nvidia-smi --query-compute-apps` while a GPU process runs; kill it if it lands on a forbidden GPU."""

    def __init__(self, ctx: Context, root_pid: int) -> None:
        self.ctx = ctx
        self.root_pid = root_pid
        self.stop_event = threading.Event()
        self.samples = 0
        self.ours_seen: list[dict[str, Any]] = []
        self.violations: list[dict[str, Any]] = []
        self.errors: list[str] = []
        self.thread = threading.Thread(target=self._loop, daemon=True)

    def start(self) -> None:
        self.thread.start()

    def _loop(self) -> None:
        argv = [self.ctx.nvsmi, "--query-compute-apps=pid,gpu_bus_id,used_memory", "--format=csv,noheader,nounits"]
        while not self.stop_event.wait(self.ctx.args.compute_apps_interval):
            try:
                out = subprocess.run(argv, capture_output=True, text=True, timeout=20, check=False)
            except (OSError, subprocess.TimeoutExpired) as error:
                self.errors.append(str(error))
                continue
            self.samples += 1
            ours = descendants(self.root_pid)
            for row in parse_compute_apps(out.stdout):
                if row["pid"] in ours:
                    self.ours_seen.append(row)
                    if row["bus"] in self.ctx.forbidden_bus or (self.ctx.bus_ids and row["bus"] not in self.ctx.bus_ids):
                        self.violations.append(row)
                        with contextlib.suppress(ProcessLookupError):
                            os.killpg(self.root_pid, signal.SIGKILL)

    def stop(self) -> dict[str, Any]:
        self.stop_event.set()
        self.thread.join(timeout=30)
        buses = sorted({row["bus"] for row in self.ours_seen})
        return {"samples": self.samples, "compute_apps_reporting": "supported" if self.ours_seen else
                "process never listed by nvidia-smi --query-compute-apps (unsupported by driver or too short)",
                "buses_seen": buses, "violations": self.violations, "errors": self.errors[:5]}


def parse_compute_apps(text: str) -> list[dict[str, Any]]:
    rows = []
    for line in text.splitlines():
        cells = [cell.strip() for cell in line.split(",")]
        if len(cells) < 2 or not cells[0].isdigit():
            continue
        try:
            bus = normalize_bus_id(cells[1])
        except ValueError:
            continue
        rows.append({"pid": int(cells[0]), "bus": bus, "used_memory_mib": parse_float(cells[2]) if len(cells) > 2 else None})
    return rows


# --------------------------------------------------------------------------- phase 1: environment


def read_text(path: Path | str) -> str | None:
    try:
        return Path(path).read_text(errors="replace").strip()
    except OSError as error:
        return None if isinstance(error, FileNotFoundError) else f"<unreadable: {error.strerror}>"


def sha256_file(path: Path, chunk: int = 8 * 1024 * 1024) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while block := stream.read(chunk):
            digest.update(block)
    return digest.hexdigest()


def quick(argv: Sequence[str], cwd: Path | None = None, timeout: float = 30) -> str | None:
    """Run a read-only, non-GPU command and return stripped stdout, or None when it fails."""
    try:
        out = subprocess.run(list(argv), capture_output=True, text=True, timeout=timeout, cwd=cwd, check=False)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return out.stdout.strip() if out.returncode == 0 else None


def query_fields(ctx: Context, label: str, ids: Sequence[str] | None, fields: Sequence[str]) -> tuple[list[dict[str, str]], list[str]]:
    """`nvidia-smi --query-gpu`, dropping fields this nvidia-smi rejects; returns (rows, rejected fields)."""
    target = ["--id=" + ",".join(ids)] if ids else []

    def attempt(selected: Sequence[str]) -> dict[str, Any]:
        return ctx.nvidia_smi(label, *target, "--query-gpu=" + ",".join(selected), "--format=csv,noheader,nounits")

    result = attempt(fields)
    rejected: list[str] = []
    accepted = list(fields)
    if result["exit_code"] != 0:
        accepted = [f for f in fields if quick([ctx.nvsmi, *target, "--query-gpu=" + f, "--format=csv,noheader"]) is not None]
        rejected = [f for f in fields if f not in accepted]
        result = attempt(accepted) if accepted else result
    rows = []
    for line in result["stdout"].splitlines():
        cells = [c.strip() for c in line.split(", ")]
        if len(cells) == len(accepted):
            rows.append(dict(zip(accepted, cells)))
    return rows, rejected


def gpu_bus_map(ctx: Context) -> dict[int, dict[str, str]]:
    rows, _ = query_fields(ctx, "nvidia-smi-gpu-map", None, ("index", "pci.bus_id", "uuid", "name"))
    mapping = {}
    for row in rows:
        with contextlib.suppress(KeyError, ValueError):
            mapping[int(row["index"])] = {"bus": normalize_bus_id(row["pci.bus_id"]), "uuid": row["uuid"], "name": row["name"]}
    return mapping


def row_split_removed(directory: Path) -> dict[str, Any]:
    """Is upstream commit 74976e1ae ("CUDA: remove -sm row", #24216) an ancestor of the llama.cpp checkout?"""
    argv = ["git", "-C", str(directory), "merge-base", "--is-ancestor", ROW_SPLIT_REMOVAL, "HEAD"]
    try:
        rc = subprocess.run(argv, capture_output=True, timeout=30, check=False).returncode
    except (OSError, subprocess.TimeoutExpired):
        rc = None
    return {"commit": ROW_SPLIT_REMOVAL, "command": shlex.join(argv),
            "is_ancestor": True if rc == 0 else False if rc == 1 else None,
            "note": None if rc in (0, 1) else "git could not decide (commit unknown or not a repository)"}


def llama_cpp_info(directory: Path) -> dict[str, Any]:
    info: dict[str, Any] = {"dir": str(directory), "exists": directory.is_dir()}
    if not directory.is_dir():
        return info
    info["commit"] = quick(["git", "rev-parse", "HEAD"], cwd=directory)
    info["describe"] = quick(["git", "describe", "--tags", "--always", "--dirty"], cwd=directory)
    info["commit_date"] = quick(["git", "log", "-1", "--format=%cI"], cwd=directory)
    build = {}
    for candidate in sorted(directory.glob("build*/CMakeCache.txt")):
        keys = {}
        for line in candidate.read_text(errors="replace").splitlines():
            match = re.match(r"(CMAKE_BUILD_TYPE|CMAKE_CUDA_ARCHITECTURES|GGML_CUDA[A-Z_]*|GGML_NCCL|BUILD_SHARED_LIBS|"
                             r"CMAKE_CUDA_COMPILER_VERSION|LLAMA_[A-Z_]*BUILD[A-Z_]*):[A-Z]+=(.*)", line)
            if match:
                keys[match.group(1)] = match.group(2)
        bench = candidate.parent / "bin" / "llama-bench"
        build[candidate.parent.name] = {"cmake_cache": keys, "llama_bench": str(bench), "llama_bench_exists": bench.is_file()}
    info["builds"] = build
    info["cuda_row_split_removed"] = row_split_removed(directory)
    return info


def module_info() -> dict[str, Any]:
    base = Path("/sys/module/nvidia_rs")
    info: dict[str, Any] = {"loaded": base.is_dir(), "srcversion": read_text(base / "srcversion"),
                            "version": read_text(base / "version")}
    note = base / "notes" / ".note.gnu.build-id"
    try:
        info["build_id_note_sha256"] = sha256_bytes(note.read_bytes())
    except OSError as error:
        info["build_id_note_sha256"] = None
        info["build_id_note_reason"] = f"{note}: {error.strerror}"
    filename = quick(["modinfo", "-n", "nvidia_rs"])
    info["modinfo_filename"] = filename
    if filename and Path(filename).is_file():
        info["module_file_sha256"] = sha256_file(Path(filename))
    return info


def cpu_info() -> dict[str, Any]:
    model = None
    for line in (read_text("/proc/cpuinfo") or "").splitlines():
        if line.startswith("model name"):
            model = line.split(":", 1)[1].strip()
            break
    governors = sorted({read_text(p) or "" for p in Path("/sys/devices/system/cpu").glob("cpu[0-9]*/cpufreq/scaling_governor")})
    mem_total = None
    for line in (read_text("/proc/meminfo") or "").splitlines():
        if line.startswith("MemTotal:"):
            mem_total = int(line.split()[1]) * 1024
    return {"model": model, "logical_cpus": os.cpu_count(), "physical_cores": _physical_cores(),
            "scaling_governors": governors, "ram_bytes": mem_total, "governor_note": "read only; not changed"}


def _physical_cores() -> int | None:
    pairs = set()
    physical = core = None
    for line in (read_text("/proc/cpuinfo") or "").splitlines():
        if line.startswith("physical id"):
            physical = line.split(":")[1].strip()
        elif line.startswith("core id"):
            core = line.split(":")[1].strip()
            pairs.add((physical, core))
    return len(pairs) or None


def discover_environment(ctx: Context) -> dict[str, Any]:
    a = ctx.args
    env: dict[str, Any] = {"collected_unix": utc_now(), "hostname": platform.node()}
    env["repo"] = {"commit": quick(["git", "rev-parse", "HEAD"], cwd=ROOT),
                   "status_porcelain": quick(["git", "status", "--porcelain"], cwd=ROOT)}
    env["kernel"] = {"release": platform.release(), "uname": " ".join(platform.uname())}
    version = read_text("/proc/driver/nvidia/version") or ""
    match = re.search(r"Kernel Module\s+for\s+\S+\s+([0-9.]+)", version) or re.search(r"\b(\d{3}\.\d+\.\d+)\b", version)
    env["driver"] = {"proc_version": version, "version": match.group(1) if match else None,
                     "clean_room_rust": "nvdriver clean-room Rust" in version, "nvidia_rs_module": module_info()}
    nvcc = quick(["nvcc", "--version"])
    env["cuda_toolkit"] = {"nvcc_version": nvcc, "release": (re.search(r"release ([0-9.]+)", nvcc or "") or [None, None])[1]}
    header = ctx.nvidia_smi("nvidia-smi-header")["stdout"]
    cuda_driver = re.search(r"CUDA Version:\s*([0-9.]+)", header)
    env["cuda_driver_version"] = cuda_driver.group(1) if cuda_driver else None
    env["llama_cpp"] = llama_cpp_info(Path(a.llama_cpp_dir).expanduser())
    env["nvidia_smi_L"] = ctx.nvidia_smi("nvidia-smi-L", "-L")["stdout"]
    env["topology"] = ctx.nvidia_smi("nvidia-smi-topo", "topo", "-m")["stdout"]
    env["nvlink"] = {}
    for physical, bus in zip(ctx.physical, ctx.bus_ids):
        text = ctx.nvidia_smi(f"nvidia-smi-nvlink-{physical}", "nvlink", "-s", "-i", bus)["stdout"]
        env["nvlink"][str(physical)] = {"raw": text, **parse_nvlink_status(text)}
    rows, rejected = query_fields(ctx, "nvidia-smi-gpu-query", ctx.bus_ids, GPU_QUERY_FIELDS)
    env["gpus"] = rows
    env["gpu_query_rejected_fields"] = rejected
    env["cpu"] = cpu_info()
    env["python"] = sys.version
    profiling = profiling_module()
    env["tools"] = profiling.available_tools() if profiling and hasattr(profiling, "available_tools") else {
        "note": "tools/llama_turing_2gpu/profiling.py not importable"}
    env["harness"] = {"path": str(a.harness), "exists": Path(a.harness).is_file(),
                      "sha256": sha256_file(Path(a.harness)) if Path(a.harness).is_file() else None}
    env["peer_bench"] = {"path": str(a.peer_bench), "exists": Path(a.peer_bench).is_file()}
    return env


# --------------------------------------------------------------------------- phase 2: GPU identity


def resolve_gpus(ctx: Context) -> dict[int, dict[str, str]]:
    mapping = gpu_bus_map(ctx)
    missing = [index for index in ctx.physical if index not in mapping]
    if missing:
        raise BenchError(f"nvidia-smi does not list physical GPU(s) {missing}")
    ctx.bus_ids = [mapping[index]["bus"] for index in ctx.physical]
    ctx.forbidden_bus = {mapping[index]["bus"] for index in FORBIDDEN_GPUS if index in mapping}
    if set(ctx.bus_ids) & ctx.forbidden_bus:
        raise BenchError("selected GPUs share a bus id with GPU 0/1")
    return mapping


def validate_gpus(ctx: Context) -> dict[str, Any]:
    """Run `harness --mode list-devices` with the CUDA env and require the exact bus ids, in order."""
    a = ctx.args
    argv = [str(a.harness), "--mode", "list-devices", "--expect-devices", str(len(ctx.physical))]
    result = ctx.run("list-devices", argv, gpu=True, timeout=min(a.timeout_per_process, 300))
    events, garbage = parse_jsonl(result["stdout"])
    devices_event = next((e for e in events if e["event"] == "devices"), None)
    errors = [f"harness error: {e.get('stage')}: {e.get('message')}" for e in events if e["event"] == "error"]
    if result["timed_out"]:
        errors.append("list-devices timed out")
    if devices_event is None:
        errors.append(f"no devices event (exit {result['exit_code']}): {tail(result['stderr'], 5)}")
    else:
        errors += validate_device_identity(devices_event.get("devices", []), ctx.bus_ids)
    record = {"devices": devices_event, "errors": errors, "garbage_lines": garbage, "exit_code": result["exit_code"],
              "gpu_mapping": gpu_mapping(ctx.physical, ctx.bus_ids)}
    if errors:
        raise BenchError("GPU identity validation failed: " + "; ".join(errors))
    return record


def competing_processes(ctx: Context) -> dict[str, Any]:
    result = ctx.nvidia_smi("compute-apps", "--query-compute-apps=pid,gpu_bus_id,used_memory", "--format=csv,noheader,nounits")
    rows = parse_compute_apps(result["stdout"])
    return {"exit_code": result["exit_code"], "raw": result["stdout"],
            "on_selected": [r for r in rows if r["bus"] in ctx.bus_ids],
            "on_other": [r for r in rows if r["bus"] not in ctx.bus_ids]}


def auto_tensor_split(ctx: Context) -> tuple[str, dict[str, Any]]:
    rows, _ = query_fields(ctx, "nvidia-smi-free-memory", ctx.bus_ids, ("pci.bus_id", "memory.free"))
    free = {normalize_bus_id(r["pci.bus_id"]): parse_float(r["memory.free"]) for r in rows}
    values = [free.get(bus) for bus in ctx.bus_ids]
    if any(v is None or v <= 0 for v in values):
        raise BenchError(f"cannot derive --tensor-split auto from free memory {free}")
    split = ",".join(f"{int(v)}" for v in values if v is not None)
    return split, {"source": "nvidia-smi memory.free (MiB) of the physical GPUs, in CUDA order", "free_mib": values}


# --------------------------------------------------------------------------- phases 3-4: model and prompt


def model_info(model: Path, cache_path: Path, hash_model: bool) -> dict[str, Any]:
    if not model.is_file():
        raise BenchError(f"model not found: {model}. Supply it with --model (the tool never downloads); see {DOC}")
    try:
        inspected = LOADER.inspect_model(model)
    except ValueError as error:
        raise BenchError(f"model validation failed: {error}") from error
    shards = LOADER.model_shards(model)
    info: dict[str, Any] = {**inspected, "shard_paths": [str(s) for s in shards],
                            "shard_bytes": [s.stat().st_size for s in shards],
                            "quant_from_filename": quant_from_filename(shards[0].name),
                            "gguf_file_type": None,
                            "gguf_file_type_reason": "llama_cpp_load.read_header does not keep general.file_type"}
    if not hash_model:
        info["sha256"] = None
        info["sha256_reason"] = "--no-model-hash"
        return info
    cache: dict[str, Any] = {}
    with contextlib.suppress(OSError, ValueError):
        cache = json.loads(cache_path.read_text())
    digests = []
    for shard in shards:
        identity = LOADER.file_identity(shard.stat())
        hit = cache.get(str(shard))
        if hit and hit.get("identity") == identity:
            digests.append({"path": str(shard), "sha256": hit["sha256"], "cached": True})
            continue
        LOG.info("hashing %s (%.1f GiB)", shard.name, shard.stat().st_size / 2**30)
        digest = sha256_file(shard)
        cache[str(shard)] = {"identity": identity, "sha256": digest}
        digests.append({"path": str(shard), "sha256": digest, "cached": False})
    cache_path.parent.mkdir(parents=True, exist_ok=True)
    temp = cache_path.with_suffix(".json.partial")
    temp.write_text(json.dumps(cache, indent=2) + "\n")
    temp.replace(cache_path)
    info["sha256"] = digests
    return info


def write_prompt(run_dir: Path, prompt_tokens: int) -> dict[str, Any]:
    docs = sorted((ROOT / "docs").glob("*.md"))
    text = build_prompt_text(docs, min_bytes=prompt_tokens * 6)
    data = text.encode()
    (run_dir / "prompt.txt").write_bytes(data)
    return {"path": str(run_dir / "prompt.txt"), "bytes": len(data), "sha256": sha256_bytes(data),
            "source": "sorted docs/*.md of the repository, each prefixed by '=== <name> ===', until "
                      f">= {prompt_tokens * 6} bytes; the harness extends cyclically if it tokenizes short"}


# --------------------------------------------------------------------------- phases 5-8: GPU work


def run_harness(ctx: Context, *, phase: str, config: str, workload: str, round_index: int | None,
                prompt_tokens: int, gen_tokens: int, ctx_size: int, warmup: int, reps: int,
                label: str | None = None, tokens_out: Path | None = None,
                on_start: Callable[[int], None] | None = None, watch: bool = True) -> dict[str, Any]:
    """One harness process -> one raw record (events, process status, llama log parse, GPU mapping)."""
    label = label or f"{phase}-r{round_index or 0:02d}-{config}-{workload}"
    llama_log = ctx.logs / f"{label}.llama.log"
    argv = ctx.harness_argv(workload, config, prompt_tokens=prompt_tokens, gen_tokens=gen_tokens, ctx_size=ctx_size,
                            warmup=warmup, reps=reps, llama_log=llama_log, tokens_out=tokens_out)
    LOG.info("%s: starting", label)
    result = ctx.run(label, argv, gpu=True, timeout=ctx.args.timeout_per_process, on_start=on_start, watch=watch)
    events, garbage = parse_jsonl(result["stdout"])
    log_text = read_text(llama_log) or ""
    record = {
        "label": label, "phase": phase, "config": config, "split_mode": config, "workload": workload,
        "round": round_index, "prompt_tokens": prompt_tokens, "gen_tokens": gen_tokens, "ctx_size": ctx_size,
        "warmup": warmup, "reps": reps, "tensor_split": ctx.args.tensor_split_resolved if config != "none" else None,
        "argv": result["argv"], "exit_code": result["exit_code"], "timed_out": result["timed_out"],
        "started_unix": result["started_unix"], "ended_unix": result["ended_unix"], "duration_s": result["duration_s"],
        "events": events, "garbage_lines": garbage, "stderr_tail": tail(result["stderr"]),
        "llama_log": str(llama_log), "llama_log_tail": tail(log_text, 15), "llama_log_parse": parse_llama_log(log_text),
        "watch": result["watch"], "gpu_mapping": gpu_mapping(ctx.physical, ctx.bus_ids),
    }
    runs = [e for e in events if e["event"] == "run"]
    status = "timeout" if result["timed_out"] else f"exit {result['exit_code']}"
    LOG.info("%s: %s, %d run event(s)%s", label, status, len(runs),
             "".join(f", {e['event']}: {e.get('message')}" for e in events if e["event"] == "error"))
    return record


def check_abort(record: dict[str, Any]) -> None:
    if record["timed_out"]:
        raise AbortRun(f"{record['label']} timed out after {record['duration_s']:.0f}s; stopping the run (no retry)")
    violations = (record.get("watch") or {}).get("violations")
    if violations:
        raise AbortRun(f"{record['label']} appeared on a non-selected GPU: {violations}")


def run_preflight(ctx: Context, raw: dict[str, Any]) -> list[str]:
    usable = []
    for config in ctx.args.configs:
        record = run_harness(ctx, phase="preflight", config=config, workload="e2e", round_index=None,
                             prompt_tokens=PREFLIGHT_PROMPT, gen_tokens=PREFLIGHT_GEN,
                             ctx_size=PREFLIGHT_PROMPT + PREFLIGHT_GEN, warmup=0, reps=1, label=f"preflight-{config}")
        reasons = record_problems(record, PREFLIGHT_PROMPT, PREFLIGHT_GEN, 1, None)
        record["preflight_ok"] = not reasons
        record["preflight_reasons"] = reasons
        raw["preflight"].append(record)
        save_raw(ctx, raw)
        check_abort(record)
        if reasons:
            LOG.warning("preflight %s failed: %s", config, "; ".join(reasons))
        else:
            usable.append(config)
    return usable


def save_raw(ctx: Context, raw: dict[str, Any]) -> None:
    raw["saved_unix"] = utc_now()
    ctx.write_json("raw_results.json", raw)


def start_telemetry(ctx: Context, path: Path, interval_ms: int) -> tuple[LineSampler, LineSampler | None]:
    fields = ctx.args.telemetry_fields
    argv = [ctx.nvsmi, "--id=" + ",".join(ctx.bus_ids), "--query-gpu=" + ",".join(fields),
            "--format=csv,noheader,nounits", f"-lms={interval_ms}"]
    ctx.record(f"telemetry:{path.name}", argv, {}, gpu=False, long_running=True)
    sampler = LineSampler(argv, path, "unix_time,physical_index," + ",".join(fields), telemetry_formatter(fields))
    sampler.start()
    dmon = None
    if ctx.args.dmon:
        dmon_argv = [ctx.nvsmi, "dmon", "-i", ",".join(ctx.bus_ids), "-s", "t", "-d", "1"]
        ctx.record(f"dmon:{path.name}", dmon_argv, {}, gpu=False, long_running=True)
        dmon = LineSampler(dmon_argv, path.with_name(path.stem + "_pcie_dmon.txt"), None,
                           lambda now, line: f"{now:.3f} {line}")
        dmon.start()
    return sampler, dmon


def stop_telemetry(samplers: tuple[LineSampler, LineSampler | None]) -> dict[str, Any]:
    sampler, dmon = samplers
    return {"telemetry": sampler.stop(), "dmon": dmon.stop() if dmon else {"skipped": "--no-dmon"}}


def run_matrix(ctx: Context, raw: dict[str, Any], configs: Sequence[str]) -> None:
    a = ctx.args
    raw["matrix_order"] = [{"round": r, "order": order} for r, order in round_robin_order(configs, a.reps)]
    for round_index, order in round_robin_order(configs, a.reps):
        for config in order:
            for workload in a.workloads:
                record = run_harness(ctx, phase="matrix", config=config, workload=workload, round_index=round_index,
                                     prompt_tokens=a.prompt_tokens, gen_tokens=a.gen_tokens, ctx_size=a.ctx_size,
                                     warmup=a.warmup, reps=1)
                raw["matrix"].append(record)
                save_raw(ctx, raw)
                check_abort(record)


LLAMA_BENCH_FIELDS = ("n_prompt", "n_gen", "n_depth", "n_batch", "n_ubatch", "split_mode", "tensor_split", "flash_attn",
                      "avg_ns", "stddev_ns", "avg_ts", "stddev_ts", "samples_ts", "build_commit", "build_number")


def llama_bench_tests(args: argparse.Namespace) -> list[tuple[str, list[str]]]:
    return [(f"pp{args.prompt_tokens}", ["-p", str(args.prompt_tokens), "-n", "0"]),
            (f"tg{args.gen_tokens}@d{args.prompt_tokens}", ["-p", "0", "-n", str(args.gen_tokens), "-d", str(args.prompt_tokens)])]


def parse_llama_bench(text: str) -> list[dict[str, Any]]:
    """llama-bench `-o json`: a JSON array of test objects; keep the identifying and timing fields."""
    try:
        data = json.loads(text)
    except json.JSONDecodeError:
        return []
    return [{k: item.get(k) for k in LLAMA_BENCH_FIELDS if k in item} for item in data if isinstance(item, dict)] \
        if isinstance(data, list) else []


def run_llama_bench(ctx: Context, raw: dict[str, Any], configs: Sequence[str]) -> None:
    """Independent cross-check with upstream llama-bench (random tokens, not the tokenized prompt)."""
    a = ctx.args
    binary = Path(a.llama_bench_bin) if a.llama_bench_bin else Path(a.llama_cpp_dir) / "build-sm75" / "bin" / "llama-bench"
    out_dir = ctx.run_dir / "llama_bench"
    if not binary.is_file():
        raw["llama_bench"] = {"skipped": f"llama-bench not found at {binary}"}
        return
    out_dir.mkdir(exist_ok=True)
    results: list[dict[str, Any]] = []
    raw["llama_bench"] = {"binary": str(binary), "results": results,
                          "note": "llama-bench uses random tokens, not the tokenized prompt.txt"}
    for config in configs:
        for test, extra in llama_bench_tests(a):
            label = f"llama-bench-{config}-{test.replace('@', '-')}"
            argv = [str(binary), "-m", str(a.model), "-ngl", str(a.n_gpu_layers), "-sm", config, "-fa", a.flash_attn,
                    "-ub", str(a.ubatch_size), "-b", str(a.batch_size), *extra, "-r", str(a.reps), "-o", "json"]
            if config != "none" and a.tensor_split_resolved:
                argv[argv.index("-fa"):argv.index("-fa")] = ["-ts", a.tensor_split_resolved.replace(",", "/")]
            LOG.info("%s: starting", label)
            result = ctx.run(label, argv, gpu=True, timeout=a.timeout_per_process, watch=True)
            (out_dir / f"{label}.json").write_text(result["stdout"])
            (out_dir / f"{label}.stderr").write_text(result["stderr"])
            parsed = parse_llama_bench(result["stdout"])
            entry = {"config": config, "test": test, "label": label, "exit_code": result["exit_code"],
                     "timed_out": result["timed_out"], "results": parsed, "watch": result["watch"],
                     "error": None if result["exit_code"] == 0 and parsed else tail(result["stderr"], 8) or "no JSON output"}
            results.append(entry)
            save_raw(ctx, raw)
            LOG.info("%s: exit %s, %s", label, result["exit_code"],
                     ", ".join(f"{r.get('avg_ts', 0):.2f} t/s" for r in parsed) or entry["error"])
            check_abort({"label": label, "timed_out": result["timed_out"], "duration_s": result["duration_s"],
                         "watch": result["watch"]})


def _call(errors: list[str], name: str, fn: Callable[[], Any]) -> Any:
    try:
        return fn()
    except AbortRun:
        raise
    except Exception as error:  # noqa: BLE001 - profiling helpers are optional; record and continue
        errors.append(f"{name}: {type(error).__name__}: {error}")
        LOG.warning("profiling %s failed: %s", name, error)
        return None


def run_profiling(ctx: Context, raw: dict[str, Any], configs: Sequence[str]) -> dict[str, Any]:
    a = ctx.args
    prof = profiling_module()
    if prof is None:
        return {"skipped": "tools/llama_turing_2gpu/profiling.py not importable"}
    tools = _call([], "available_tools", prof.available_tools) or {}
    summary: dict[str, Any] = {"tools": tools, "configs": {}}
    for config in configs:
        pdir = ctx.run_dir / "profile" / config
        pdir.mkdir(parents=True, exist_ok=True)
        errors: list[str] = []
        entry: dict[str, Any] = {"errors": errors}
        common = dict(phase="profile", config=config, workload="e2e", round_index=None, prompt_tokens=a.prompt_tokens,
                      gen_tokens=a.gen_tokens, ctx_size=a.ctx_size, warmup=a.profile_warmup, reps=1)
        # driver_counters briefly takes the RM API lock: only outside timed runs, only for our GPUs.
        entry["driver_counters_before"] = _call(errors, "driver_counters", lambda: prof.driver_counters(gpu_bdfs=ctx.bus_ids))
        sampler = _call(errors, "CpuSampler", lambda: prof.CpuSampler(pdir / "cpu", interval_s=1.0))
        telemetry = start_telemetry(ctx, pdir / "gpu_telemetry_profile.csv", a.profile_telemetry_interval_ms)

        def on_start(pid: int) -> None:
            if sampler is not None:
                target = wait_for_child(pid)
                entry["cpu_sampler_pid"] = target
                _call(errors, "CpuSampler.start", lambda: sampler.start(target))

        try:
            record = run_harness(ctx, label=f"profile-{config}-cpu", on_start=on_start, **common)
        finally:
            entry["cpu"] = _call(errors, "CpuSampler.stop", sampler.stop) if sampler is not None else None
            entry["telemetry"] = stop_telemetry(telemetry)
        raw["profile"].append(record)
        save_raw(ctx, raw)
        check_abort(record)
        entry["driver_counters_after"] = _call(errors, "driver_counters", lambda: prof.driver_counters(gpu_bdfs=ctx.bus_ids))
        env, _ = ctx.cuda_env()
        timeout = float(a.timeout_per_process)

        def wrapped(label: str) -> list[str]:
            argv = ctx.harness_argv("e2e", config, prompt_tokens=a.prompt_tokens, gen_tokens=a.gen_tokens,
                                    ctx_size=a.ctx_size, warmup=a.profile_warmup, reps=1,
                                    llama_log=ctx.logs / f"{label}.llama.log")
            return ["timeout", "--kill-after=15", str(int(timeout)), *argv]

        if tools.get("strace"):
            argv = wrapped(f"profile-{config}-strace")
            with ctx.gpu_section(f"profile-{config}-strace", argv):
                entry["strace"] = _call(errors, "run_strace_syscalls",
                                        lambda: prof.run_strace_syscalls(argv, env, pdir / "strace", timeout + 60))
        else:
            entry["strace"] = {"skipped": "strace not available"}
        if a.nsys and tools.get("nsys"):
            argv = wrapped(f"profile-{config}-nsys")
            with ctx.gpu_section(f"profile-{config}-nsys", argv):
                device_map = dict(enumerate(ctx.physical))  # CUDA index -> physical GPU
                entry["nsys"] = _call(errors, "run_nsys", lambda: prof.run_nsys(argv, env, pdir / "nsys", timeout + 300,
                                                                                device_map=device_map))
        else:
            entry["nsys"] = {"skipped": "--no-nsys" if not a.nsys else "nsys not available"}
        if a.driver_ftrace:
            symbols = a.driver_ftrace_symbols or list(dict.fromkeys(
                [*FTRACE_SYMBOLS, *(_call(errors, "default_driver_symbols", prof.default_driver_symbols) or [])]))
            entry["ftrace_conditions"] = ("whole-run counts (the function profiler has no phases); no nvidia-smi telemetry "
                                          "or compute-apps polling during the run; untraceable symbols are skipped")
            tracer = _call(errors, "DriverFtrace", lambda: prof.DriverFtrace(symbols, pdir / "ftrace"))
            before = len(errors)
            if tracer is not None:
                _call(errors, "DriverFtrace.start", tracer.start)
            if tracer is not None and len(errors) == before:
                try:
                    # The function profiler is system-wide: no nvidia-smi telemetry or compute-apps polling
                    # (both issue RMAPI ioctls) may run while it counts.
                    ftrace_record = run_harness(ctx, label=f"profile-{config}-ftrace", watch=False, **common)
                finally:
                    entry["ftrace"] = _call(errors, "DriverFtrace.stop", tracer.stop)
                raw["profile"].append(ftrace_record)
                save_raw(ctx, raw)
                check_abort(ftrace_record)
            else:
                entry["ftrace"] = {"skipped": "DriverFtrace unavailable or failed to start (see errors)"}
        else:
            entry["ftrace"] = {"skipped": "opt-in (--driver-ftrace)"}
        summary["configs"][config] = entry
        ctx.write_json("profile/profile_summary.json", summary)
    write_profile_texts(ctx.run_dir, summary, prof)
    return summary


def write_profile_texts(run_dir: Path, summary: dict[str, Any], prof: ModuleType | None) -> None:
    cpu_parts: list[str] = []
    driver_parts: list[str] = []
    for config, entry in summary.get("configs", {}).items():
        cpu_data = entry.get("cpu") or {}
        ftrace = entry.get("ftrace") if isinstance(entry.get("ftrace"), dict) and "functions" in entry["ftrace"] else None
        driver_data = {"ftrace": ftrace, "counters": entry.get("driver_counters_after")}
        for parts, name, data in ((cpu_parts, "format_cpu_profile", cpu_data), (driver_parts, "format_driver_profile", driver_data)):
            text = None
            if prof is not None and hasattr(prof, name) and data:
                with contextlib.suppress(Exception):
                    text = getattr(prof, name)(data)
            parts.append(f"===== config {config} =====\n" + (text or json.dumps(data, indent=2, default=str)[:20000]))
        top = strace_top(entry.get("strace"), 15)
        cpu_parts.append("strace -f -c -w (top syscalls by time):\n" + ("\n".join("  " + t for t in top) or "  not collected"))
        nsys = entry.get("nsys") or {}
        overall = (nsys.get("analysis") or {}).get("overall") if isinstance(nsys, dict) else None
        cpu_parts.append("nsys overall: " + (json.dumps(overall, indent=2, default=str)[:20000] if overall
                                             else str(nsys.get("skipped") or nsys.get("error") or "not collected")))
        driver_parts.append("driver_counters before the CPU-profile run:\n"
                            + json.dumps(entry.get("driver_counters_before"), indent=2, default=str)[:20000])
        if entry.get("errors"):
            driver_parts.append("profiling errors:\n" + "\n".join(entry["errors"]))
    (run_dir / "cpu_profile.txt").write_text("\n\n".join(cpu_parts) + "\n")
    (run_dir / "driver_profile.txt").write_text("\n\n".join(driver_parts) + "\n")


def peer_conclusion(peer: dict[str, Any], env: dict[str, Any], physical: Sequence[int]) -> dict[str, Any]:
    links = [v.get("active_links", 0) for v in (env.get("nvlink") or {}).values()]
    topo = parse_topo_pair(env.get("topology") or "", physical[0], physical[1]) if len(physical) == 2 else None
    nvlink_active = bool(links) and all(links) or bool(topo and topo.startswith("NV"))
    results = peer.get("results") or []
    rates: dict[str, float] = {}
    for r in results:
        if isinstance(r.get("gbps"), (int, float)) and r.get("direction") != "bidir":
            rates[str(r.get("mode"))] = max(rates.get(str(r.get("mode")), 0.0), float(r["gbps"]))
    peer_rates = [v for k, v in rates.items() if k == "peer"]
    staged = [v for k, v in rates.items() if k != "peer"]
    evidence = [f"nvidia-smi topo -m GPU{physical[0]}<->GPU{physical[1]}: {topo or 'unknown'}",
                f"nvidia-smi nvlink -s active links per GPU: {links or 'unknown'}",
                f"cudaDeviceCanAccessPeer: {peer.get('can_access_peer', 'not measured')}",
                f"max measured peer copy: {max(peer_rates):.2f} GB/s" if peer_rates else "no peer-mode copy result",
                ("max non-peer copy per mode: " + ", ".join(f"{k} {v:.2f} GB/s" for k, v in rates.items() if k != "peer"))
                if staged else "no non-peer copy result"]
    return {"transport": "NVLink" if nvlink_active else "PCIe", "topology_pair": topo, "nvlink_active": nvlink_active,
            "evidence": evidence, "label": "Measured" if results else "Hypothesis (from topology only)"}


def run_peer(ctx: Context, env: dict[str, Any]) -> dict[str, Any]:
    a = ctx.args
    if a.skip_peer:
        peer: dict[str, Any] = {"skipped": "--skip-peer"}
    elif not Path(a.peer_bench).is_file():
        peer = {"skipped": f"peer bench not built: {a.peer_bench} (run tools/llama_turing_2gpu/build.sh)"}
    else:
        result = ctx.run("peer-bench", [str(a.peer_bench)], gpu=True, timeout=min(a.timeout_per_process, 1800), watch=True)
        peer = {"exit_code": result["exit_code"], "timed_out": result["timed_out"], "stderr_tail": tail(result["stderr"])}
        parsed = None
        with contextlib.suppress(json.JSONDecodeError):
            parsed = json.loads(result["stdout"])
        if parsed is None:
            _, garbage = parse_jsonl(result["stdout"])
            candidates = [json.loads(line) for line in result["stdout"].splitlines() if line.strip().startswith("{")
                          and _is_json(line)]
            parsed = candidates[-1] if candidates else None
            peer["garbage_lines"] = garbage
        if isinstance(parsed, dict):
            peer.update(parsed)
            devices = parsed.get("devices") or []
            peer["identity_errors"] = validate_device_identity(devices, ctx.bus_ids) if devices else ["no devices listed"]
        else:
            peer["error"] = "peer bench produced no JSON object"
        if result["timed_out"]:
            raise AbortRun("peer bench timed out")
    peer["topology"] = env.get("topology")
    peer["nvlink"] = env.get("nvlink")
    peer["pcie_link"] = [{k: g.get(k) for k in ("index", "pci.bus_id", "pcie.link.gen.current", "pcie.link.gen.max",
                                               "pcie.link.width.current", "pcie.link.width.max")} for g in env.get("gpus", [])]
    peer["conclusion"] = peer_conclusion(peer, env, ctx.physical)
    peer["gpu_mapping"] = gpu_mapping(ctx.physical, ctx.bus_ids)
    ctx.write_json("peer_bandwidth.json", peer)
    return peer


def _is_json(line: str) -> bool:
    try:
        json.loads(line)
    except json.JSONDecodeError:
        return False
    return True


# --------------------------------------------------------------------------- phase 9: validation and aggregation

WORKLOAD_METRICS = {
    "prefill": ("prefill_tokens_per_second", "prefill_elapsed_s"),
    "decode": ("decode_tokens_per_second", "decode_elapsed_s", "decode_step_median_s", "decode_step_p95_s",
               "prefill_tokens_per_second"),
    "e2e": ("e2e_tokens_per_second", "generation_tokens_per_second", "total_elapsed_s",
            "prefill_tokens_per_second", "decode_tokens_per_second"),
}
HEADLINE = (("prefill_tokens_per_second", "prefill"), ("decode_tokens_per_second", "decode"),
            ("e2e_tokens_per_second", "e2e"), ("generation_tokens_per_second", "e2e"))


def record_problems(record: dict[str, Any], prompt_tokens: int, gen_tokens: int, measured: int,
                    prompt_sha: str | None) -> list[str]:
    """Process-level validity of one harness record (applies to every run event it produced)."""
    reasons: list[str] = []
    if record.get("timed_out"):
        reasons.append("process timed out")
    elif record.get("exit_code") != 0:
        reasons.append(f"exit code {record.get('exit_code')}")
    events = record.get("events") or []
    reasons += [f"error event at {e.get('stage')}: {e.get('message')}" for e in events if e.get("event") == "error"]
    if (record.get("watch") or {}).get("violations"):
        reasons.append("process listed on a non-selected GPU")
    devices = next((e for e in events if e.get("event") == "devices"), None)
    if devices is not None:
        reasons += validate_device_identity(devices.get("devices", []), record["gpu_mapping"]["pci_bus_ids"])
    prompt = next((e for e in events if e.get("event") == "prompt"), None)
    reasons += validate_prompt_event(prompt, prompt_tokens)
    if prompt_sha and prompt and prompt.get("token_sha256") != prompt_sha:
        reasons.append("prompt token_sha256 differs from the other processes")
    runs = [e for e in events if e.get("event") == "run"]
    if sum(1 for e in runs if not e.get("warmup")) != measured:
        reasons.append(f"{sum(1 for e in runs if not e.get('warmup'))} measured run event(s), expected {measured}")
    for event in runs:
        own = validate_run_event(event, event_workload(record, event), prompt_tokens, gen_tokens)
        reasons += [f"{'warmup' if event.get('warmup') else 'rep'} {event.get('rep')}: {r}" for r in own]
    return reasons


def event_workload(record: dict[str, Any], event: dict[str, Any]) -> str:
    """Warmup runs are always full e2e runs, whatever the process mode (harness contract)."""
    return "e2e" if event.get("warmup") else record["workload"]


def reference_prompt_sha(records: Sequence[dict[str, Any]]) -> tuple[str | None, list[str]]:
    shas: dict[str, int] = {}
    for record in records:
        for event in record.get("events") or []:
            if event.get("event") == "prompt" and isinstance(event.get("token_sha256"), str):
                shas[event["token_sha256"]] = shas.get(event["token_sha256"], 0) + 1
    if not shas:
        return None, []
    reference = max(shas, key=lambda key: (shas[key], key))
    warnings = [] if len(shas) == 1 else [f"prompt token_sha256 differs across processes: {shas}; minority processes marked invalid"]
    return reference, warnings


def step_stats(event: dict[str, Any]) -> tuple[float | None, float | None]:
    steps = [s for s in event.get("decode_step_s") or [] if isinstance(s, (int, float))]
    if not steps:
        return None, None
    d = describe(steps)
    return d["median"], d["p95"]


def run_rows(records: Sequence[dict[str, Any]], prompt_tokens: int, gen_tokens: int, prompt_sha: str | None) -> list[dict[str, Any]]:
    """One row per run event (warmups included, flagged); a crashed process yields one invalid placeholder row."""
    rows = []
    for record in records:
        problems = record_problems(record, prompt_tokens, gen_tokens, record.get("reps", 1), prompt_sha)
        base = {k: record.get(k) for k in ("label", "phase", "config", "workload", "round", "gpu_mapping", "tensor_split")}
        runs = [e for e in record.get("events") or [] if e.get("event") == "run"]
        for event in runs:
            own = validate_run_event(event, event_workload(record, event), prompt_tokens, gen_tokens)
            shared = [p for p in problems if not p.startswith(("rep ", "warmup "))]
            reasons = own + shared
            step_median, step_p95 = step_stats(event)
            rows.append({**base, "rep": event.get("rep"), "warmup": bool(event.get("warmup")), "valid": not reasons,
                         "invalid_reasons": reasons, **throughput(event),
                         **{k: event.get(k) for k in ("prefill_elapsed_s", "decode_elapsed_s", "total_elapsed_s",
                                                     "t_start_unix", "prefill_start_unix", "prefill_end_unix",
                                                     "decode_start_unix", "decode_end_unix", "t_end_unix",
                                                     "output_token_sha256", "prefill_tokens", "decode_output_tokens",
                                                     "kv_tokens_after")},
                         "decode_step_median_s": step_median, "decode_step_p95_s": step_p95,
                         "_steps": [x for x in event.get("decode_step_s") or [] if isinstance(x, (int, float))]})
        if not any(not e.get("warmup") for e in runs):
            rows.append({**base, "rep": None, "warmup": False, "valid": False,
                         "invalid_reasons": problems or ["no measured run event"],
                         **throughput({}), "stderr_tail": record.get("stderr_tail")})
    return rows


def classify_failure(record: dict[str, Any]) -> dict[str, Any]:
    """Attribute a failed process to a known cause from its output; unknown causes stay undetermined."""
    texts = [record.get("stderr_tail") or "", record.get("llama_log_tail") or ""]
    texts += [str(e.get("message")) for e in record.get("events") or [] if e.get("event") == "error"]
    for pattern, reason in KNOWN_FAILURES:
        for text in texts:
            line = next((ln for ln in text.splitlines() if pattern.search(ln)), None)
            if line:
                return {"reason": reason, "evidence": line.strip(), "attributed_to": "llama.cpp build", "label": "Measured"}
    return {"reason": "undetermined", "evidence": tail(texts[1] or texts[0], 3), "attributed_to": None,
            "label": "Hypothesis"}


def step_latency(rows: Sequence[dict[str, Any]]) -> dict[str, Any]:
    """Host-side per-token decode latency from the harness decode_step_s arrays (pooled and per run)."""
    runs = [r for r in rows if r.get("_steps")]
    pooled = sorted(x for r in runs for x in r["_steps"])
    if not pooled:
        return {"n_runs": 0, "null_reason": "no decode_step_s data"}
    median = describe(pooled)["median"]
    per_run = []
    for r in runs:
        steps = r["_steps"]
        ordered = sorted(steps)
        per_run.append({"workload": r["workload"], "round": r["round"], "first_step_s": steps[0],
                        "median_s": describe(steps)["median"], "p95_s": nearest_rank(ordered, 0.95),
                        "p99_s": nearest_rank(ordered, 0.99), "max_s": ordered[-1],
                        "steps_over_2x_median": sum(1 for x in steps if x > 2 * median)})
    return {"n_runs": len(runs), "n_steps": len(pooled), "median_s": median, "p95_s": nearest_rank(pooled, 0.95),
            "p99_s": nearest_rank(pooled, 0.99), "max_s": pooled[-1],
            "first_step_median_s": describe(r["first_step_s"] for r in per_run)["median"],
            "steps_over_2x_median": sum(1 for x in pooled if x > 2 * median), "per_run": per_run,
            "note": "host wall time per llama_decode+llama_synchronize of one token (includes the sampling of the next token)"}


def summarize_llama_bench(data: Any) -> dict[str, Any] | None:
    if not isinstance(data, dict):
        return None
    if data.get("skipped"):
        return {"skipped": data["skipped"]}
    out: dict[str, Any] = {"note": data.get("note"), "configs": {}}
    for entry in data.get("results") or []:
        result = (entry.get("results") or [{}])[0]
        out["configs"].setdefault(entry["config"], {})[entry["test"]] = {
            "avg_ts": result.get("avg_ts"), "stddev_ts": result.get("stddev_ts"), "samples_ts": result.get("samples_ts"),
            "exit_code": entry.get("exit_code"), "error": entry.get("error")}
    return out


def aggregate(raw: dict[str, Any], configuration: dict[str, Any]) -> dict[str, Any]:
    prompt_tokens = configuration["prompt_tokens"]
    gen_tokens = configuration["gen_tokens"]
    warnings: list[str] = []
    matrix = raw.get("matrix") or []
    prompt_sha, sha_warnings = reference_prompt_sha(matrix)
    warnings += sha_warnings
    rows = run_rows(matrix, prompt_tokens, gen_tokens, prompt_sha)
    configs: dict[str, Any] = {}
    names = list(dict.fromkeys([*(configuration.get("configs") or []), *(r["config"] for r in rows)]))
    preflight = {r["config"]: r for r in raw.get("preflight") or []}
    for name in names:
        mine = [r for r in rows if r["config"] == name]
        measured = [r for r in mine if not r["warmup"]]
        valid = [r for r in measured if r["valid"]]
        workloads: dict[str, dict[str, Any]] = {}
        for workload, metrics in WORKLOAD_METRICS.items():
            chosen = [r for r in valid if r["workload"] == workload]
            workloads[workload] = {"n_valid": len(chosen), **{m: describe(r.get(m) for r in chosen) for m in metrics},
                                   "runs": [{k: r.get(k) for k in ("round", "rep", *metrics)} for r in chosen]}
        headline = {}
        for metric, workload in HEADLINE:
            stats = workloads[workload][metric]
            source = workload
            if not stats["n"] and workload != "e2e" and workloads["e2e"][metric]["n"]:
                stats, source = workloads["e2e"][metric], "e2e (derived; dedicated workload not measured)"
            headline[metric] = {"median": stats["median"], "cv": stats["cv"], "n": stats["n"], "source": source,
                                "null_reason": None if stats["n"] else "no valid measured run"}
        digests = sorted({r["output_token_sha256"] for r in valid if r["workload"] in ("decode", "e2e") and r.get("output_token_sha256")})
        if len(digests) > 1:
            warnings.append(f"{name}: output_token_sha256 differs across reps ({len(digests)} distinct) - greedy decode not deterministic")
        pre = preflight.get(name)
        failure = classify_failure(pre) if pre and pre.get("preflight_ok") is False else None
        configs[name] = {
            "split_mode": name, "tensor_split": next((r["tensor_split"] for r in mine if r.get("tensor_split")), None),
            "preflight_ok": pre.get("preflight_ok") if pre else None,
            "preflight_reasons": pre.get("preflight_reasons") if pre else None,
            "preflight_stderr_excerpt": "\n".join(x for x in (pre.get("stderr_tail"), pre.get("llama_log_tail")) if x)
            if pre and not pre.get("preflight_ok") else None,
            "measured_runs": len(measured), "valid_runs": len(valid), "invalid_runs": len(measured) - len(valid),
            "output_token_sha256": digests, "deterministic": len(digests) <= 1 if digests else None,
            "failure_class": failure,
            "decode_step_latency": step_latency([r for r in valid if r["workload"] in ("decode", "e2e")]),
            "headline": headline, "workloads": workloads,
            "buffers": next((rec.get("llama_log_parse") for rec in matrix if rec["config"] == name
                             and (rec.get("llama_log_parse") or {}).get("buffers_mib")), None),
        }
    ranked = [(c["headline"]["decode_tokens_per_second"]["median"], n) for n, c in configs.items()
              if c["headline"]["decode_tokens_per_second"]["median"] is not None]
    best = max(ranked)[1] if ranked else None
    summary: dict[str, Any] = {
        "run_id": raw.get("run_id"), "best_config": best,
        "best_config_rule": "highest median decode_tokens_per_second among configs with >=1 valid measured run",
        "gpu_mapping": raw.get("gpu_mapping"),
        "workload": {"prompt_tokens": prompt_tokens, "gen_tokens": gen_tokens, "ctx_size": configuration.get("ctx_size"),
                     "batch_size": configuration.get("batch_size"), "ubatch_size": configuration.get("ubatch_size"),
                     "flash_attn": configuration.get("flash_attn"), "seed": configuration.get("seed"),
                     "warmup": configuration.get("warmup"), "reps": configuration.get("reps"),
                     "prompt_token_sha256": prompt_sha},
        "formulas": {"prefill_tokens_per_second": "prefill_tokens / prefill_elapsed_s",
                     "decode_tokens_per_second": "decode_output_tokens / decode_elapsed_s",
                     "e2e_tokens_per_second": f"({prompt_tokens} + {gen_tokens}) / total_elapsed_s",
                     "generation_tokens_per_second": f"{gen_tokens} / total_elapsed_s"},
    }
    for metric, _ in HEADLINE:
        head = configs[best]["headline"][metric] if best else None
        summary[metric] = head["median"] if head else None
        if head is None or head["median"] is None:
            reason = head["null_reason"] if head else "no valid measured run in any config"
            summary.setdefault("null_reasons", {})[metric] = reason
    summary["cv"] = {m: configs[best]["headline"][m]["cv"] for m, _ in HEADLINE} if best else None
    summary["configs"] = configs
    summary["invalid_runs"] = [{k: r.get(k) for k in ("label", "config", "workload", "round", "rep", "warmup", "invalid_reasons")}
                               for r in rows if not r["valid"] and not r["warmup"]]
    summary["warnings"] = warnings
    summary["llama_bench"] = summarize_llama_bench(raw.get("llama_bench"))
    summary["model"] = raw.get("model")
    summary["prompt"] = raw.get("prompt")
    summary["aborted"] = raw.get("aborted")
    summary["preflight_only"] = configuration.get("preflight_only")
    summary["_rows"] = rows
    return summary


def phase_intervals(rows: Sequence[dict[str, Any]]) -> list[tuple[float, float, str, str, bool]]:
    spans = []
    for r in rows:
        for phase, start, end in (("prefill", "prefill_start_unix", "prefill_end_unix"), ("decode", "decode_start_unix", "decode_end_unix")):
            if isinstance(r.get(start), (int, float)) and isinstance(r.get(end), (int, float)) and r[end] > r[start]:
                spans.append((float(r[start]), float(r[end]), phase, r["config"], bool(r["warmup"])))
    return sorted(spans)


def telemetry_summary(samples: Sequence[dict[str, Any]], spans: Sequence[tuple[float, float, str, str, bool]]) -> dict[str, Any]:
    """Mean utilization/power/clock and max VRAM per physical GPU, per (config, phase) of measured runs."""
    groups: dict[str, dict[str, list[float]]] = {}
    for sample in samples:
        t = sample["unix_time"]
        span = next((s for s in spans if s[0] <= t <= s[1] and not s[4]), None)
        key = f"gpu{sample['physical_index']}/{span[3]}/{span[2]}" if span else f"gpu{sample['physical_index']}/load/warmup/other"
        slot = groups.setdefault(key, {})
        for field in ("utilization.gpu", "utilization.memory", "memory.used", "power.draw", "clocks.sm", "clocks.mem"):
            if isinstance(sample.get(field), float):
                slot.setdefault(field, []).append(sample[field])
        slot.setdefault("_n", []).append(1.0)
    out = {}
    for key, slot in sorted(groups.items()):
        out[key] = {"samples": len(slot.pop("_n")),
                    **{f"mean_{f}": sum(v) / len(v) for f, v in slot.items() if f != "memory.used"},
                    "max_memory.used": max(slot["memory.used"]) if slot.get("memory.used") else None}
    return out


def make_charts(run_dir: Path, samples: Sequence[dict[str, Any]], spans: Sequence[tuple[float, float, str, str, bool]],
                physical: Sequence[int]) -> dict[str, Any]:
    try:
        import matplotlib
        matplotlib.use("Agg")
        import matplotlib.pyplot as plt
    except ImportError:
        return {"skipped": "matplotlib not installed"}
    if not samples:
        return {"skipped": "no telemetry samples"}
    origin = min(s["unix_time"] for s in samples)
    charts = {}
    for index in physical:
        mine = [s for s in samples if s["physical_index"] == index]
        if not mine:
            continue
        fig, (util, mem) = plt.subplots(2, 1, figsize=(12, 6), sharex=True)
        t = [(s["unix_time"] - origin) / 60 for s in mine]
        util.plot(t, [s.get("utilization.gpu") for s in mine], lw=0.8, label="utilization.gpu %")
        util.plot(t, [s.get("utilization.memory") for s in mine], lw=0.8, label="utilization.memory %")
        mem.plot(t, [(s.get("memory.used") or 0) / 1024 for s in mine], lw=0.8, color="tab:green", label="memory.used GiB")
        for start, end, phase, _, warm in spans:
            for axis in (util, mem):
                axis.axvspan((start - origin) / 60, (end - origin) / 60, alpha=0.08 if warm else 0.18,
                             color="tab:blue" if phase == "prefill" else "tab:orange", lw=0)
        util.set_ylabel("%")
        util.set_ylim(0, 105)
        mem.set_ylabel("GiB")
        mem.set_xlabel("minutes since first sample (blue = prefill, orange = decode, faint = warmup)")
        util.legend(loc="upper right", fontsize=8)
        mem.legend(loc="upper right", fontsize=8)
        util.set_title(f"Physical GPU {index}")
        fig.tight_layout()
        name = f"gpu{index}_utilization_vram.png"
        fig.savefig(run_dir / name, dpi=110)
        plt.close(fig)
        charts[str(index)] = name
    return charts


# --------------------------------------------------------------------------- phase 10: report


def fmt(value: Any, digits: int = 2) -> str:
    if value is None:
        return "n/a"
    if isinstance(value, float):
        return f"{value:.{digits}f}"
    return str(value)


def load_json(path: Path) -> Any:
    try:
        return json.loads(path.read_text())
    except (OSError, json.JSONDecodeError):
        return None


def _rows_of(value: Any) -> list[dict[str, Any]]:
    if isinstance(value, list):
        return [v for v in value if isinstance(v, dict)]
    if isinstance(value, dict) and value and all(isinstance(v, dict) and "calls" in v for v in value.values()):
        return [{"syscall": name, **row} for name, row in value.items()]  # profiling.parse_strace_summary layout
    if isinstance(value, dict):
        for key in ("syscalls", "table", "rows", "top"):
            if isinstance(value.get(key), (list, dict)):
                return _rows_of(value[key])
    return []


def strace_top(strace: Any, limit: int = 8) -> list[str]:
    rows = _rows_of(strace)

    def seconds(row: dict[str, Any]) -> float:
        for key in ("seconds", "total_s", "time_s", "usecs"):
            if isinstance(row.get(key), (int, float)):
                return float(row[key]) / (1e6 if key == "usecs" else 1)
        return 0.0

    rows.sort(key=seconds, reverse=True)
    return [f"{row.get('syscall') or row.get('name')}: {seconds(row):.3f} s, {row.get('calls')} calls" for row in rows[:limit]]


def strace_counts(strace: Any) -> dict[str, dict[str, Any]]:
    return {str(r.get("syscall") or r.get("name")): r for r in _rows_of(strace)}


def main_thread(cpu: Any) -> dict[str, Any] | None:
    threads = ((cpu or {}).get("pidstat") or {}).get("threads") or []
    return max(threads, key=lambda t: t.get("cpu") or 0) if threads else None


def strace_findings(entry: dict[str, Any]) -> list[str]:
    counts = strace_counts(entry.get("strace"))
    if not counts:
        return ["strace: not collected"]
    out = ["strace -f -c -w ran in its own profiling run; it slows every syscall, so its timings are not the clean numbers [Measured]."]
    blocked = [f"{name} {counts[name]['seconds']:.1f} s" for name in ("futex", "poll", "rt_sigsuspend") if name in counts]
    if blocked:
        out.append(f"Blocked time: {', '.join(blocked)}. These are wall-clock waits summed across all threads (idle "
                   "worker/event threads), not CPU cost [Measured; interpretation from strace -w semantics].")
    thread = main_thread(entry.get("cpu"))
    cpu_text = (f"; busiest thread (main) {thread.get('usr', 0):.0f}% usr + {thread.get('system', 0):.0f}% sys = "
                f"{thread.get('cpu', 0):.0f}% of a core (pidstat) [Measured]") if thread else ""
    if "sched_yield" in counts:
        out.append(f"sched_yield: {counts['sched_yield']['calls']:,} calls ({counts['sched_yield']['seconds']:.1f} s){cpu_text}. "
                   "This is the CUDA runtime spin-waiting in synchronize between yields, which keeps the main thread at "
                   "~one full core with a large sys share [Hypothesis].")
    elif thread:
        out.append(cpu_text.lstrip("; "))
    if "madvise" in counts:
        out.append(f"madvise: {counts['madvise']['calls']:,} calls ({counts['madvise']['seconds']:.1f} s) - allocator churn "
                   "in the host process (freeing/re-reserving pages per step) [Hypothesis; worth investigating].")
    if "ioctl" in counts:
        io = counts["ioctl"]
        out.append(f"ioctl: {io['calls']:,} calls, {io['seconds']:.3f} s total, {io.get('usecs_per_call')} us/call "
                   "(all driver entries: RMAPI + UVM) [Measured].")
    total = (entry.get("strace") or {}).get("total") if isinstance(entry.get("strace"), dict) else None
    if isinstance(total, dict):
        out.append(f"All syscalls: {total.get('calls'):,} calls, {total.get('errors')} errors [Measured].")
    return out


def nsys_status(entry: dict[str, Any]) -> dict[str, Any]:
    nsys = entry.get("nsys") or {}
    if not isinstance(nsys, dict) or nsys.get("skipped") or nsys.get("error"):
        return {"status": "not run", "reason": (nsys or {}).get("skipped") or (nsys or {}).get("error")}
    if nsys.get("status"):
        return {"status": nsys["status"], "reason": nsys.get("reason")}
    prof = profiling_module()  # older runs: classify the saved nsys log after the fact
    log = Path(nsys["log"]) if nsys.get("log") else None
    reason = prof.nsys_failure(log.read_text(errors="replace")) if prof and hasattr(prof, "nsys_failure") and log \
        and log.is_file() else None
    if reason or not nsys.get("report"):
        return {"status": "failed", "reason": reason or "nsys produced no report"}
    return {"status": "ok", "reason": None}


def ftrace_category(name: str) -> str | None:
    return next((category for category, prefixes in FTRACE_CATEGORIES if name.startswith(prefixes)), None)


def ftrace_categories(ftrace: Any) -> list[tuple[str, str]]:
    if not isinstance(ftrace, dict) or "functions" not in ftrace:
        return []
    functions = ftrace.get("functions") or {}
    traced = set(ftrace.get("selected") or functions)
    rows = []
    for category, _ in FTRACE_CATEGORIES:
        hot = sorted(((n, f) for n, f in functions.items() if ftrace_category(n) == category and f.get("hit")),
                     key=lambda nf: nf[1].get("time_us") or 0, reverse=True)
        names = sorted(n for n in traced if ftrace_category(n) == category)
        if hot:
            text = "; ".join(f"{n} hits={f['hit']:,} avg={fmt(f.get('avg_us'))} us total={fmt((f.get('time_us') or 0) / 1e3)} ms"
                             for n, f in hot)
        elif names:
            text = f"not on the hot path in this run (measured 0 hits on {', '.join(names)})"
        else:
            text = "not traced (no traceable symbol in this category)"
        rows.append((category, text))
    return rows


def split_delta(summary: dict[str, Any], metric: str, slower: str, faster: str) -> float | None:
    configs = summary.get("configs") or {}
    try:
        a = configs[slower]["headline"][metric]["median"]
        b = configs[faster]["headline"][metric]["median"]
    except KeyError:
        return None
    return 1 - a / b if a and b else None


def decode_bottleneck(summary: dict[str, Any], tele: dict[str, Any], physical: Sequence[int]) -> str:
    best = summary.get("best_config")
    if not best:
        return "not determined (no valid measured run)"
    util = [tele.get(f"gpu{i}/{best}/decode", {}).get("mean_utilization.gpu") for i in physical]
    memu = [tele.get(f"gpu{i}/{best}/decode", {}).get("mean_utilization.memory") for i in physical]
    if any(u is None for u in util):
        return "not determined (no telemetry samples inside decode phases)"
    per_gpu = " + ".join(f"GPU{i} {u:.0f}%" for i, u in zip(physical, util, strict=True))
    mem = ", ".join(f"GPU{i} {m:.0f}%" if m is not None else f"GPU{i} n/a" for i, m in zip(physical, memu, strict=True))
    if best == "layer":
        total = sum(u for u in util if u is not None)
        text = (f"Under layer split the two GPUs run one after the other for each token, so their decode utilizations add: "
                f"{per_gpu} = {total:.0f}% [Measured utilization; additive reading is a Hypothesis from how layer split "
                "schedules work]. ")
        if total >= 85:
            text += ("The pair is busy almost all of each token's time; host, synchronization and GPU-to-GPU hand-off gaps "
                     "are small, so decode is limited by the GPUs executing each layer in turn [Hypothesis].")
        else:
            text += (f"About {100 - total:.0f}% of each token's time neither GPU is busy: host work, synchronization or the "
                     "GPU-to-GPU hand-off [Hypothesis].")
    else:
        text = (f"Under {best} split both GPUs work concurrently, so each is compared with 100%: {per_gpu.replace(' + ', ', ')} "
                "[Measured]. ")
        text += ("Both GPUs idle for a large share of decode: synchronization/communication gaps [Hypothesis]."
                 if max(u for u in util if u is not None) < 70 else "At least one GPU is busy most of decode [Hypothesis].")
    rate = summary.get("decode_tokens_per_second")
    weights = ("of this MoE (active experts only)" if ((summary.get("model") or {}).get("expert_count") or 0) > 0
               else "(weights, KV cache and activations)")
    text += (f" Memory-controller utilization during decode: {mem} at {fmt(rate)} tok/s [Measured]. An effective-bandwidth "
             f"figure is not given: the bytes read per token {weights} were not measured.")
    return text


def recommendations(summary: dict[str, Any], peer: dict[str, Any] | None, tele: dict[str, Any],
                    profile: dict[str, Any] | None, physical: Sequence[int]) -> list[dict[str, str]]:
    recs: list[dict[str, str]] = []
    entries = list(((profile or {}).get("configs") or {}).values())
    pre_d = split_delta(summary, "prefill_tokens_per_second", "tensor", "layer")
    dec_d = split_delta(summary, "decode_tokens_per_second", "tensor", "layer")
    if peer and isinstance(peer.get("can_access_peer"), dict) and not all(peer["can_access_peer"].values()):
        gap = (f"; tensor vs layer: prefill {-pre_d * 100:+.0f}%, decode {-dec_d * 100:+.0f}% (Measured)"
               if pre_d is not None and dec_d is not None else "")
        recs.append({"item": "Enable CUDA peer-to-peer (P2P) in nvidia_rs for GPUs on the same PCIe switch",
                     "decode": "low-medium (tensor split only)", "prefill": "medium (tensor split only)",
                     "evidence": f"cudaDeviceCanAccessPeer {peer['can_access_peer']} (Measured){gap}; P2P closing part of "
                                 "the gap is a Hypothesis", "complexity": "high", "risk": "high (peer MMU/BAR1 mappings)",
                     "label": "Measured (P2P off, split gap) / Hypothesis (gain)"})
    failed = [nsys_status(e) for e in entries]
    failed = [f for f in failed if f["status"] == "failed"]
    if failed:
        recs.append({"item": "Support nsys/CUPTI GPU time correlation in nvidia_rs", "decode": "indirect (enables gap analysis)",
                     "prefill": "indirect", "evidence": f"nsys: {failed[0]['reason']} (Measured); a time-correlation control "
                     "exists in src/nvidia/kernel/gsp_route.rs:2797, root cause undetermined (Hypothesis)",
                     "complexity": "medium", "risk": "low-medium", "label": "Measured (failure) / Hypothesis (cause)"})
    counts = strace_counts(entries[0].get("strace")) if entries else {}
    if "sched_yield" in counts:
        thread = main_thread(entries[0].get("cpu"))
        recs.append({"item": "Reduce host spin/sys time: try cudaDeviceScheduleBlockingSync (or yield policy) in the harness",
                     "decode": "low (may be negative: added wake-up latency)", "prefill": "none expected",
                     "evidence": f"{counts['sched_yield']['calls']:,} sched_yield calls"
                                 + (f"; main thread {thread.get('usr', 0):.0f}% usr / {thread.get('system', 0):.0f}% sys"
                                    if thread else ""), "complexity": "low", "risk": "low", "label": "Hypothesis"})
    if "madvise" in counts:
        recs.append({"item": "Investigate madvise churn in the host process (allocator returning/reserving pages)",
                     "decode": "unknown (likely low)", "prefill": "unknown", "evidence":
                     f"{counts['madvise']['calls']:,} madvise calls in one e2e run (Measured)", "complexity": "low",
                     "risk": "low", "label": "Hypothesis"})
    workload = summary.get("workload") or {}
    ubatch = workload.get("ubatch_size")
    if isinstance(ubatch, int) and ubatch < 2048:
        recs.append({"item": "Raise the prefill micro-batch to -ub 2048 -b 4096 (the tool default)",
                     "decode": "none expected", "prefill": "high (+~22% in the documented llama-bench sweep)",
                     "evidence": f"this run used ubatch {ubatch}, batch {workload.get('batch_size')}; sweep results in "
                                 "docs/LLAMA_TURING_2GPU_BENCH.md", "complexity": "low", "risk": "low",
                     "label": "Measured (sweep, other run)"})
    else:
        recs.append({"item": "Keep -ub 2048; larger micro-batches did not raise prefill in the documented sweep",
                     "decode": "none expected", "prefill": "none (4096/8192 measured equal or lower)",
                     "evidence": f"this run used ubatch {ubatch}, batch {workload.get('batch_size')}; sweep results in "
                                 "docs/LLAMA_TURING_2GPU_BENCH.md", "complexity": "low", "risk": "low",
                     "label": "Measured (sweep, other run)"})
    recs.append({"item": "Compare against the stock 580 driver on the same GPUs", "decode": "n/a", "prefill": "n/a",
                 "evidence": "not performed: nvidia_rs drives all GPUs (see Limitations)", "complexity": "high (driver swap)",
                 "risk": "high", "label": "Hypothesis"})
    return recs


def peer_table(peer: dict[str, Any]) -> list[str]:
    sizes = ((65536, "64 KiB"), (1 << 20, "1 MiB"), (16 << 20, "16 MiB"), (256 << 20, "256 MiB"), (1 << 30, "1 GiB"))
    results = [r for r in peer.get("results") or [] if isinstance(r, dict)]
    latency = [r for r in peer.get("latency") or [] if isinstance(r, dict) and r.get("bytes") == 4]
    modes = sorted({str(r.get("mode")) for r in results + latency})
    columns = [(m, d) for m in modes for d in ("0->1", "1->0", "bidir")
               if any(r.get("mode") == m and r.get("direction") == d for r in results + latency)]
    if not columns:
        return []
    out = ["| size | " + " | ".join(f"{m} {d}" for m, d in columns) + " |", "|---" * (len(columns) + 1) + "|"]
    cells = [next((f"{fmt(r.get('median_us'))} us" for r in latency if r.get("mode") == m and r.get("direction") == d), "")
             for m, d in columns]
    out.append("| 4 B latency (median) | " + " | ".join(cells) + " |")
    for size, name in sizes:
        cells = [next((f"{fmt(r.get('gbps'))} GB/s" for r in results if r.get("bytes") == size and r.get("mode") == m
                       and r.get("direction") == d), "") for m, d in columns]
        if any(cells):
            out.append(f"| {name} | " + " | ".join(cells) + " |")
    return out


def render_report(summary: dict[str, Any], env: dict[str, Any] | None, configuration: dict[str, Any],
                  peer: dict[str, Any] | None, profile: dict[str, Any] | None, tele: dict[str, Any],
                  charts: dict[str, Any], run_dir: Path) -> str:
    env = env or {}
    physical = configuration.get("physical_gpus") or []
    best = summary.get("best_config")
    out = [f"# llama.cpp two-GPU (physical {','.join(map(str, physical))}) benchmark — run {summary.get('run_id')}", ""]
    if summary.get("aborted"):
        out += [f"> **Run aborted:** {summary['aborted']}. Results below are partial.", ""]
    if summary.get("preflight_only"):
        out += ["> Preflight-only run: no clean measurement matrix was executed.", ""]
    out += ["## Executive summary", ""]
    cv = summary.get("cv") or {}
    out += [f"- Best configuration: **{best or 'none'}** ({summary.get('best_config_rule')}) [Measured]"]
    for metric, _ in HEADLINE:
        reason = (summary.get("null_reasons") or {}).get(metric)
        out.append(f"- {metric}: **{fmt(summary.get(metric))}**" + (f" (CV {fmt(cv.get(metric), 3)})" if cv.get(metric) is not None else "")
                   + (f" — null: {reason}" if reason else " [Measured, median]"))
    out += [f"- Main bottleneck: {decode_bottleneck(summary, tele, physical)}", ""]
    w = summary.get("workload") or {}
    gm = summary.get("gpu_mapping") or {}
    out += ["## Hardware and software", "",
            f"- GPU mapping: physical {gm.get('physical_gpu_indices')} -> CUDA {gm.get('cuda_visible_devices')} "
            f"(CUDA_DEVICE_ORDER=PCI_BUS_ID, CUDA_VISIBLE_DEVICES={gm.get('cuda_visible_devices_env')}), bus ids {gm.get('pci_bus_ids')}",
            f"- Driver: {(env.get('driver') or {}).get('proc_version', 'n/a').splitlines()[0] if (env.get('driver') or {}).get('proc_version') else 'n/a'}",
            f"- nvidia_rs srcversion: {((env.get('driver') or {}).get('nvidia_rs_module') or {}).get('srcversion')}",
            f"- CUDA driver {env.get('cuda_driver_version')}, toolkit {(env.get('cuda_toolkit') or {}).get('release')}",
            f"- llama.cpp: {(env.get('llama_cpp') or {}).get('describe')} ({(env.get('llama_cpp') or {}).get('commit')})",
            f"- Kernel {(env.get('kernel') or {}).get('release')}; CPU {(env.get('cpu') or {}).get('model')}, "
            f"governor {(env.get('cpu') or {}).get('scaling_governors')}; repo {(env.get('repo') or {}).get('commit')}"]
    model = summary.get("model") or {}
    if model:
        digests = model.get("sha256")
        out.append(f"- Model: {model.get('model')} ({model.get('shards')} shard(s), {fmt((model.get('model_bytes') or 0) / 2**30)} GiB, "
                   f"arch {model.get('architecture')}, quant {model.get('quant_from_filename')}, "
                   + (f"experts {model.get('active_experts')}/{model.get('expert_count')}" if (model.get("expert_count") or 0) > 0
                      else "dense") + "); sha256 "
                   + (", ".join(d["sha256"][:16] + "…" for d in digests) if isinstance(digests, list) else f"not computed ({model.get('sha256_reason')})"))
    for gpu in env.get("gpus") or []:
        out.append(f"- GPU {gpu.get('index')} {gpu.get('name')} {gpu.get('pci.bus_id')}: {gpu.get('memory.total')} MiB, "
                   f"PCIe gen {gpu.get('pcie.link.gen.current')}/{gpu.get('pcie.link.gen.max')} x{gpu.get('pcie.link.width.current')}"
                   f"/{gpu.get('pcie.link.width.max')}, power limit {gpu.get('power.limit')} W, vbios {gpu.get('vbios_version')}")
    out += ["", f"Workload: {w.get('prompt_tokens')} prompt tokens + {w.get('gen_tokens')} generated (ctx {w.get('ctx_size')}, "
            f"batch {w.get('batch_size')}/{w.get('ubatch_size')}, flash-attn {w.get('flash_attn')}, seed {w.get('seed')}, "
            f"warmup {w.get('warmup')} per process, {w.get('reps')} round-robin rounds). Prompt token sha256 `{w.get('prompt_token_sha256')}`.", ""]
    out += ["## Results", "",
            "| config | preflight | valid/measured | prefill tok/s | decode tok/s | e2e tok/s | generation tok/s | decode CV | deterministic |",
            "|---|---|---|---|---|---|---|---|---|"]
    for name, c in (summary.get("configs") or {}).items():
        h = c["headline"]
        failure = c.get("failure_class") or {}
        state = ("unsupported (llama.cpp)" if failure.get("attributed_to") == "llama.cpp build" else "FAILED") \
            if c.get("preflight_ok") is False else "ok" if c.get("preflight_ok") else "n/a"
        out.append(f"| {name} | {state} | "
                   f"{c['valid_runs']}/{c['measured_runs']} | {fmt(h['prefill_tokens_per_second']['median'])} | "
                   f"{fmt(h['decode_tokens_per_second']['median'])} | {fmt(h['e2e_tokens_per_second']['median'])} | "
                   f"{fmt(h['generation_tokens_per_second']['median'])} | {fmt(h['decode_tokens_per_second']['cv'], 3)} | {c.get('deterministic')} |")
    out += ["", "Medians of valid measured runs; p95 uses nearest rank and is flagged low-n below 20 runs.", ""]
    for name, c in (summary.get("configs") or {}).items():
        if c.get("preflight_ok") is False:
            failure = c.get("failure_class") or {}
            upstream = (((env.get("llama_cpp") or {}).get("cuda_row_split_removed")) or {}) if name == "row" else {}
            out += [f"### {name}: preflight failed", "",
                    f"Classification: **{failure.get('reason', 'undetermined')}** [{failure.get('label', 'Hypothesis')}]"
                    + (f"; evidence: `{failure.get('evidence')}`" if failure.get("attributed_to") else ""),
                    *([f"`{upstream.get('command')}` -> is_ancestor = {upstream.get('is_ancestor')}"
                       + (f" ({upstream['source']})" if upstream.get("source") else "")] if upstream else []),
                    "", "```", "\n".join(c.get("preflight_reasons") or []),
                    (c.get("preflight_stderr_excerpt") or "")[-1500:], "```", ""]
            continue
        out += [f"### {name} individual runs", "", "| workload | round | metric | value |", "|---|---|---|---|"]
        for workload, data in c["workloads"].items():
            primary = WORKLOAD_METRICS[workload][0]
            for run in data["runs"]:
                out.append(f"| {workload} | {run.get('round')} | {primary} | {fmt(run.get(primary))} |")
            s = data[primary]
            if s["n"]:
                out.append(f"| {workload} | stats | {primary} | median {fmt(s['median'])}, mean {fmt(s['mean'])}, stdev "
                           f"{fmt(s['stdev'])}, min {fmt(s['min'])}, max {fmt(s['max'])}, p95 {fmt(s['p95'])}"
                           f"{' (low-n)' if s['p95_low_n'] else ''} |")
        buffers = (c.get("buffers") or {}).get("buffers_mib")
        if buffers:
            if "Meta()" in buffers:
                out += ["", "`Meta()` is llama.cpp's tensor-split meta buffer spanning both GPUs; the log gives no per-GPU split."]
            out += ["", "Per-device buffers (MiB, from the llama.cpp log): " +
                    "; ".join(f"{dev}: " + ", ".join(f"{k} {v:.0f}" for k, v in kinds.items()) for dev, kinds in buffers.items())]
        out.append("")
    if summary.get("invalid_runs"):
        out += ["### Invalid runs (kept, excluded from statistics)", ""]
        out += [f"- {r['label']} rep {r.get('rep')}: {'; '.join(r['invalid_reasons'])}" for r in summary["invalid_runs"]]
        out.append("")
    if summary.get("warnings"):
        out += ["### Warnings", ""] + [f"- {w_}" for w_ in summary["warnings"]] + [""]
    out += ["## Per-GPU utilization and VRAM", ""]
    if isinstance(charts, dict) and "skipped" not in charts:
        out += [f"![physical GPU {i}]({name})" for i, name in charts.items()] + [""]
    else:
        out += [f"Charts not produced: {charts.get('skipped') if isinstance(charts, dict) else charts}", ""]
    if tele:
        out += ["| GPU / config / phase | samples | mean util % | mean mem util % | max VRAM MiB | mean power W | mean SM MHz |",
                "|---|---|---|---|---|---|---|"]
        for key, t in tele.items():
            out.append(f"| {key} | {t['samples']} | {fmt(t.get('mean_utilization.gpu'), 1)} | {fmt(t.get('mean_utilization.memory'), 1)} | "
                       f"{fmt(t.get('max_memory.used'), 0)} | {fmt(t.get('mean_power.draw'), 1)} | {fmt(t.get('mean_clocks.sm'), 0)} |")
        out.append("")
    out += ["## Decode step latency (host side, from the harness decode_step_s)", "",
            "| config | runs | median ms | p95 ms | p99 ms | max ms | first step ms (median) | steps > 2x median |",
            "|---|---|---|---|---|---|---|---|"]
    for name, c in (summary.get("configs") or {}).items():
        lat = c.get("decode_step_latency") or {}
        if lat.get("n_runs"):
            ms = {k: lat[k] * 1e3 if lat.get(k) is not None else None
                  for k in ("median_s", "p95_s", "p99_s", "max_s", "first_step_median_s")}
            out.append(f"| {name} | {lat['n_runs']} | {fmt(ms['median_s'], 3)} | {fmt(ms['p95_s'], 3)} | {fmt(ms['p99_s'], 3)} | "
                       f"{fmt(ms['max_s'], 3)} | {fmt(ms['first_step_median_s'], 3)} | {lat['steps_over_2x_median']} of {lat['n_steps']} |")
    out += ["", "Pooled over valid measured decode and e2e runs; each step is one llama_decode + llama_synchronize of a "
            "single token plus sampling, timed on the host [Measured].", ""]
    bench = summary.get("llama_bench") or {}
    out += ["## Cross-check with llama-bench", ""]
    if bench.get("configs"):
        out += ["| config | harness prefill tok/s (median) | llama-bench pp avg ± sd | harness decode tok/s (median) | "
                "llama-bench tg@depth avg ± sd |", "|---|---|---|---|---|"]
        for name, tests in bench["configs"].items():
            h = ((summary.get("configs") or {}).get(name) or {}).get("headline") or {}
            pp: dict[str, Any] = next((v for k, v in tests.items() if k.startswith("pp")), {})
            tg: dict[str, Any] = next((v for k, v in tests.items() if k.startswith("tg")), {})
            out.append(f"| {name} | {fmt((h.get('prefill_tokens_per_second') or {}).get('median'))} | "
                       f"{fmt(pp.get('avg_ts'))} ± {fmt(pp.get('stddev_ts'))} | "
                       f"{fmt((h.get('decode_tokens_per_second') or {}).get('median'))} | "
                       f"{fmt(tg.get('avg_ts'))} ± {fmt(tg.get('stddev_ts'))} |")
        out += ["", f"llama-bench uses random tokens, not the tokenized prompt; its tg test decodes at depth "
                f"{w.get('prompt_tokens')} after an untimed prefill [Measured]. Raw JSON in llama_bench/.", ""]
    else:
        out += [f"Not run: {bench.get('skipped', 'no data')}", ""]
    out += ["## Profiling findings", ""]
    if not profile or profile.get("skipped"):
        out += [f"Profiling pass not run: {(profile or {}).get('skipped', 'disabled or run aborted')}", ""]
    else:
        for config, entry in (profile.get("configs") or {}).items():
            out += [f"### {config}", "", "**CPU and syscalls**", ""]
            out += [f"- {line}" for line in strace_findings(entry)]
            ns = nsys_status(entry)
            out += ["", "**GPU timeline (nsys)**", ""]
            if ns["status"] == "failed":
                out += [f"- nsys GPU activity tracing is unusable under nvidia_rs: `{ns['reason']}` (nsys exits 0 and writes "
                        "no report; this happens for any CUDA program) [Measured]. A time-correlation control exists in "
                        "src/nvidia/kernel/gsp_route.rs:2797, so the root cause is undetermined [Hypothesis]. Idle-gap "
                        "analysis therefore uses the host-side decode step latency above instead."]
            else:
                out.append(f"- nsys: {ns['status']}" + (f" ({ns['reason']})" if ns.get("reason") else ""))
            out += ["", "**Driver (ftrace function profiler)**", ""]
            ftrace = entry.get("ftrace") or {}
            if isinstance(ftrace, dict) and "functions" in ftrace:
                out.append(f"- {entry.get('ftrace_conditions') or 'whole-run counts; function profiler has no phases'}; "
                           f"duration {fmt(ftrace.get('duration_s'))} s; skipped (not traceable): {ftrace.get('skipped') or []}. "
                           "Time is inclusive wall time (includes sleeps) [Measured].")
                out += ["", "| category | functions (hits, avg inclusive time) |", "|---|---|"]
                out += [f"| {cat} | {text} |" for cat, text in ftrace_categories(ftrace)]
            else:
                out.append(f"- not collected: {ftrace.get('skipped') if isinstance(ftrace, dict) else ftrace}")
            out += ["", "**Memory bandwidth, PCIe, UVM, DMA**", "",
                    f"- Memory-controller utilization per phase: table above and profile/{config}/gpu_telemetry_profile.csv "
                    "(100 ms) [Measured].",
                    "- UVM fault / DMA counters: driver_profile.txt lists what nvidia_rs exposes [Measured]."]
            if entry.get("errors"):
                out.append(f"- Profiling helper errors: {'; '.join(entry['errors'])}")
            out.append("")
    out += ["## Interconnect (peer bench)", ""]
    if peer:
        conclusion = peer.get("conclusion") or {}
        out += [f"- Conclusion: **{conclusion.get('transport')}** [{conclusion.get('label')}]"]
        out += [f"  - {e}" for e in conclusion.get("evidence") or []]
        if peer.get("skipped"):
            out.append(f"- Peer bench skipped: {peer['skipped']}")
        table = peer_table(peer)
        if table:
            out += ["", *table, "", "Full results in peer_bandwidth.json."]
    else:
        out.append("Peer bench not run.")
    out += ["", "## Recommendations (ranked)", "",
            "| # | recommendation | decode impact | prefill impact | evidence | complexity | correctness risk | label |",
            "|---|---|---|---|---|---|---|---|"]
    for i, r in enumerate(recommendations(summary, peer, tele, profile, physical), 1):
        out.append(f"| {i} | {r['item']} | {r['decode']} | {r['prefill']} | {r['evidence']} | {r['complexity']} | {r['risk']} | {r['label']} |")
    out += ["", "## Limitations", "",
            "- No stock-driver comparison: the active kernel driver is nvidia_rs for all GPUs; switching would require "
            "unloading it, which this tool never attempts.",
            "- Only physical GPUs " + ",".join(map(str, physical)) + " are used; GPUs 0 and 1 are never touched.",
            f"- {w.get('reps')} rounds per config: p95 values are low-n estimates.",
            "- Telemetry comes from nvidia-smi sampling (1 s clean, 100 ms profiling); short gaps are invisible to it.",
            "- nvidia-smi utilization/memory fields are reported by nvidia_rs and are not independently verified against stock.",
            "- Profiling runs (strace/nsys/ftrace) perturb timing and are never used for the headline numbers.", ""]
    return "\n".join(out)


def finalize(run_dir: Path) -> dict[str, Any]:
    """(Re)compute summary.json, charts and report.md from the raw files in run_dir."""
    raw = load_json(run_dir / "raw_results.json") or {}
    configuration = load_json(run_dir / "configuration.json") or {}
    if not configuration:
        raise BenchError(f"{run_dir}: configuration.json missing")
    env = load_json(run_dir / "environment.json")
    llama = (env or {}).get("llama_cpp") or {}
    if llama.get("exists") and "cuda_row_split_removed" not in llama and llama.get("dir"):
        llama["cuda_row_split_removed"] = {**row_split_removed(Path(llama["dir"])),
                                           "source": "computed at report time, not at run time"}
    peer = load_json(run_dir / "peer_bandwidth.json")
    profile = load_json(run_dir / "profile" / "profile_summary.json")
    summary = aggregate(raw, configuration)
    rows = summary.pop("_rows")
    spans = phase_intervals(rows)
    samples = parse_telemetry_csv(run_dir / "gpu_telemetry.csv")
    tele = telemetry_summary(samples, spans)
    physical = configuration.get("physical_gpus") or []
    charts = make_charts(run_dir, samples, spans, physical)
    summary["telemetry"] = tele
    summary["charts"] = charts
    summary["peer"] = (peer or {}).get("conclusion")
    summary["per_run"] = [{k: r.get(k) for k in ("label", "config", "workload", "round", "rep", "warmup", "valid",
                                                 "prefill_tokens_per_second", "decode_tokens_per_second",
                                                 "e2e_tokens_per_second", "generation_tokens_per_second",
                                                 "decode_step_median_s", "decode_step_p95_s", "output_token_sha256",
                                                 "gpu_mapping")} for r in rows]
    (run_dir / "summary.json").write_text(json.dumps(summary, indent=2, default=str) + "\n")
    (run_dir / "report.md").write_text(render_report(summary, env, configuration, peer, profile, tele, charts, run_dir))
    return summary


# --------------------------------------------------------------------------- CLI


def csv_list(choices: Sequence[str]) -> Callable[[str], list[str]]:
    def parse(text: str | Sequence[str]) -> list[str]:
        items = [p.strip() for p in text.split(",") if p.strip()] if isinstance(text, str) else list(text)
        bad = [i for i in items if i not in choices]
        if bad or not items or len(set(items)) != len(items):
            raise argparse.ArgumentTypeError(f"expected a comma list of distinct {'/'.join(choices)}, got {text!r}")
        return items
    return parse


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0], formatter_class=argparse.ArgumentDefaultsHelpFormatter,
                                epilog=f"See {DOC}.")
    p.add_argument("--config", type=Path, help="JSON file whose keys mirror the long option names (CLI wins)")
    p.add_argument("--model", type=Path, default=DEFAULT_MODEL,
                   help=f"first GGUF shard, or a preset name: {', '.join(MODEL_PRESETS)} (never downloaded)")
    p.add_argument("--harness", type=Path, default=DEFAULT_HARNESS)
    p.add_argument("--peer-bench", type=Path, default=DEFAULT_PEER_BENCH)
    p.add_argument("--llama-cpp-dir", type=Path, default=Path("~/GIT/llama.cpp-latest"))
    p.add_argument("--physical-gpus", default="2,3", help="exactly two physical indices; 0 and 1 are refused")
    p.add_argument("--configs", type=csv_list(SPLIT_MODES), default="layer,row,tensor", help="split modes to compare")
    p.add_argument("--workloads", type=csv_list(WORKLOADS), default="prefill,decode,e2e",
                   help="harness modes per (round, config); each is its own process")
    p.add_argument("--tensor-split", default="auto", help="'auto' = ratio of free VRAM of the two GPUs, or a,b")
    p.add_argument("--prompt-tokens", type=int, default=32768)
    p.add_argument("--gen-tokens", type=int, default=512)
    p.add_argument("--ctx-size", type=int, help="default prompt+gen; smaller values are refused")
    # Defaults from the measured prefill sweep in docs/LLAMA_TURING_2GPU_BENCH.md (layer split, this model).
    p.add_argument("--batch-size", type=int, default=4096)
    p.add_argument("--ubatch-size", type=int, default=2048)
    p.add_argument("--n-gpu-layers", type=int, default=999)
    p.add_argument("--flash-attn", choices=("on", "off", "auto"), default="on")
    p.add_argument("--threads", type=int)
    p.add_argument("--seed", type=int, default=42)
    p.add_argument("--warmup", type=int, default=1, help="warmup e2e runs inside every measured process")
    p.add_argument("--reps", type=int, default=5, help="round-robin rounds")
    p.add_argument("--output-dir", type=Path, default=DEFAULT_OUTPUT)
    p.add_argument("--run-id", help="default <UTC timestamp>-<git short sha>; an existing run dir is refused")
    p.add_argument("--profile", action=argparse.BooleanOptionalAction, default=True, help="profiling pass after the matrix")
    p.add_argument("--profile-all", action="store_true", help="profile every valid config, not only the best")
    p.add_argument("--profile-warmup", type=int, default=1)
    p.add_argument("--driver-ftrace", action="store_true", help="opt-in ftrace function profile of nvidia_rs (sudo -n)")
    p.add_argument("--driver-ftrace-symbols", type=lambda s: [x for x in s.split(",") if x],
                   help="comma list; default: profiling.default_driver_symbols() (probe plan, traceable only)")
    p.add_argument("--nsys", action=argparse.BooleanOptionalAction, default=True)
    p.add_argument("--dmon", action=argparse.BooleanOptionalAction, default=True, help="nvidia-smi dmon -s t PCIe rx/tx")
    p.add_argument("--skip-peer", action="store_true")
    p.add_argument("--llama-bench", action=argparse.BooleanOptionalAction, default=True,
                   help="independent llama-bench cross-check per valid config after the matrix")
    p.add_argument("--llama-bench-bin", type=Path, help="default <llama-cpp-dir>/build-sm75/bin/llama-bench")
    p.add_argument("--telemetry-interval-ms", type=int, default=1000)
    p.add_argument("--profile-telemetry-interval-ms", type=int, default=100)
    p.add_argument("--compute-apps-interval", type=float, default=2.0, help=argparse.SUPPRESS)
    p.add_argument("--preflight-only", action="store_true", help="discovery, GPU validation, model/prompt and preflight only")
    p.add_argument("--timeout-per-process", type=float, default=1800)
    p.add_argument("--allow-competing", action="store_true", help="continue when other processes use the selected GPUs")
    p.add_argument("--no-model-hash", dest="model_hash", action="store_false")
    p.add_argument("--report-only", type=Path, metavar="RUN_DIR", help="regenerate summary.json/report.md from saved raw files")
    p.add_argument("--lock-file", type=Path, default=DEFAULT_LOCK)
    p.add_argument("--lock-timeout", type=float, default=3600)
    p.add_argument("--nvidia-smi", default="nvidia-smi", help=argparse.SUPPRESS)
    return p


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = build_parser()
    pre, _ = parser.parse_known_args(argv)
    if pre.config:
        try:
            values = json.loads(pre.config.read_text())
        except (OSError, json.JSONDecodeError) as error:
            parser.error(f"--config {pre.config}: {error}")
        if not isinstance(values, dict):
            parser.error("--config must hold a JSON object")
        known = {a.dest for a in parser._actions}
        normalized = {k.lstrip("-").replace("-", "_"): v for k, v in values.items()}
        unknown = sorted(set(normalized) - known)
        if unknown:
            parser.error(f"--config has unknown keys {unknown}")
        for key in ("configs", "workloads"):
            if isinstance(normalized.get(key), list):
                normalized[key] = ",".join(normalized[key])
        if isinstance(normalized.get("physical_gpus"), list):
            normalized["physical_gpus"] = ",".join(map(str, normalized["physical_gpus"]))
        parser.set_defaults(**normalized)
    args = parser.parse_args(argv)
    for key, kind in (("configs", SPLIT_MODES), ("workloads", WORKLOADS)):
        if isinstance(getattr(args, key), str):
            try:
                setattr(args, key, csv_list(kind)(getattr(args, key)))
            except argparse.ArgumentTypeError as error:
                parser.error(str(error))
    preset = MODEL_PRESETS.get(str(args.model))
    if preset is not None and not Path(str(args.model)).exists():
        args.model = preset
    for key in ("model", "harness", "peer_bench", "llama_cpp_dir", "output_dir", "lock_file", "llama_bench_bin"):
        if getattr(args, key) is not None:
            setattr(args, key, Path(getattr(args, key)).expanduser())
    if args.report_only:
        return args
    try:
        args.physical_gpus = parse_physical_gpus(args.physical_gpus)
    except BenchError as error:
        parser.error(str(error))
    for key in ("prompt_tokens", "gen_tokens", "batch_size", "ubatch_size", "reps", "telemetry_interval_ms",
                "profile_telemetry_interval_ms"):
        if getattr(args, key) <= 0:
            parser.error(f"--{key.replace('_', '-')} must be positive")
    if args.warmup < 0 or args.profile_warmup < 0 or args.timeout_per_process <= 0:
        parser.error("--warmup/--profile-warmup must be >= 0 and --timeout-per-process > 0")
    needed = args.prompt_tokens + args.gen_tokens
    if args.ctx_size is None:
        args.ctx_size = needed
    elif args.ctx_size < needed:
        parser.error(f"--ctx-size {args.ctx_size} is smaller than prompt+gen = {needed}")
    if args.tensor_split != "auto":
        parts = args.tensor_split.split(",")
        try:
            ok = len(parts) == 2 and all(float(x) >= 0 for x in parts) and sum(map(float, parts)) > 0
        except ValueError:
            ok = False
        if not ok:
            parser.error("--tensor-split must be 'auto' or two non-negative numbers a,b")
    args.telemetry_fields = list(TELEMETRY_FIELDS)
    args.tensor_split_resolved = None if args.tensor_split == "auto" else args.tensor_split
    return args


def default_run_id() -> str:
    sha = quick(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT) or "nogit"
    return dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ") + "-" + sha


def setup_logging(run_dir: Path) -> None:
    LOG.setLevel(logging.INFO)
    LOG.handlers.clear()
    formatter = logging.Formatter("%(asctime)s %(levelname)s %(message)s")
    for handler in (logging.FileHandler(run_dir / "benchmark.log"), logging.StreamHandler(sys.stderr)):
        handler.setFormatter(formatter)
        LOG.addHandler(handler)


def configuration_json(args: argparse.Namespace, extra: dict[str, Any]) -> dict[str, Any]:
    out = {k: (str(v) if isinstance(v, Path) else v) for k, v in vars(args).items()}
    out.update(extra)
    return out


def run_measurements(ctx: Context, raw: dict[str, Any], usable: list[str], args: argparse.Namespace,
                     extra: dict[str, Any], env: dict[str, Any]) -> None:
    """Clean matrix (with telemetry), profiling pass, peer bench."""
    telemetry = start_telemetry(ctx, ctx.run_dir / "gpu_telemetry.csv", args.telemetry_interval_ms)
    try:
        run_matrix(ctx, raw, usable)
    finally:
        raw["telemetry"] = stop_telemetry(telemetry)
        save_raw(ctx, raw)
    interim = aggregate(raw, configuration_json(args, extra))
    valid = [n for n, c in interim["configs"].items() if c["valid_runs"]]
    if args.llama_bench:
        run_llama_bench(ctx, raw, valid)
    else:
        raw["llama_bench"] = {"skipped": "--no-llama-bench"}
    if args.profile:
        targets = valid if args.profile_all else [interim["best_config"]] if interim["best_config"] else []
        raw["profile_summary"] = run_profiling(ctx, raw, targets) if targets else {"skipped": "no valid config"}
    run_peer(ctx, env)


def execute(args: argparse.Namespace, run_dir: Path) -> int:
    ctx = Context(args, run_dir)
    raw: dict[str, Any] = {"run_id": run_dir.name, "started_unix": utc_now(), "list_devices": None, "preflight": [],
                           "matrix": [], "profile": [], "aborted": None}
    extra: dict[str, Any] = {"physical_gpus": ctx.physical, "run_dir": str(run_dir)}
    ctx.write_json("configuration.json", configuration_json(args, extra))
    status = 0
    env: dict[str, Any] = {}
    try:
        ctx.gate("start")
        resolve_gpus(ctx)
        raw["gpu_mapping"] = gpu_mapping(ctx.physical, ctx.bus_ids)
        LOG.info("physical GPUs %s -> bus %s", ctx.physical, ctx.bus_ids)
        env = discover_environment(ctx)
        ctx.write_json("environment.json", env)
        raw["model"] = model_info(args.model, args.output_dir / ".model_hash_cache.json", args.model_hash)
        raw["prompt"] = write_prompt(run_dir, args.prompt_tokens)
        competing = competing_processes(ctx)
        raw["competing_processes"] = competing
        if competing["on_selected"] and not args.allow_competing:
            raise BenchError(f"other compute processes use the selected GPUs: {competing['on_selected']} (--allow-competing)")
        if args.tensor_split == "auto":
            args.tensor_split_resolved, extra["tensor_split_auto"] = auto_tensor_split(ctx)
        extra["tensor_split_resolved"] = args.tensor_split_resolved
        extra["gpu_mapping"] = raw["gpu_mapping"]
        ctx.write_json("configuration.json", configuration_json(args, extra))
        raw["list_devices"] = validate_gpus(ctx)
        save_raw(ctx, raw)
        usable = run_preflight(ctx, raw)
        raw["usable_configs"] = usable
        if not usable:
            raise BenchError("every configuration failed preflight")
        if args.preflight_only:
            LOG.info("preflight-only: usable configs %s", usable)
        else:
            run_measurements(ctx, raw, usable, args, extra, env)
    except AbortRun as error:
        raw["aborted"] = str(error)
        LOG.error("ABORT: %s", error)
        status = 3
    except BenchError as error:
        raw["aborted"] = str(error)
        LOG.error("%s", error)
        status = 2
    finally:
        raw["health_checks"] = ctx.health_log
        raw["ended_unix"] = utc_now()
        save_raw(ctx, raw)
        ctx.flush_commands()
        extra["preflight_only"] = args.preflight_only
        ctx.write_json("configuration.json", configuration_json(args, extra))
        if not (run_dir / "environment.json").exists():
            ctx.write_json("environment.json", env or {"error": raw.get("aborted")})
        if args.profile and not args.preflight_only and not (run_dir / "cpu_profile.txt").exists():
            note = f"profiling pass not run: {raw.get('aborted') or 'skipped'}\n"
            (run_dir / "cpu_profile.txt").write_text(note)
            (run_dir / "driver_profile.txt").write_text(note)
        try:
            finalize(run_dir)
            LOG.info("report: %s", run_dir / "report.md")
        except Exception as error:  # noqa: BLE001 - the raw files are already on disk
            LOG.exception("report generation failed: %s", error)
            status = status or 4
    return status


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    if args.report_only:
        logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
        try:
            summary = finalize(args.report_only)
        except BenchError as error:
            print(f"error: {error}", file=sys.stderr)
            return 2
        print(json.dumps({k: summary.get(k) for k in ("run_id", "best_config", *(m for m, _ in HEADLINE))}, indent=2))
        return 0
    if not args.model.is_file():
        print(f"error: model not found: {args.model}\nSupply the first GGUF shard with --model PATH; this tool never "
              f"downloads models. See {DOC}.", file=sys.stderr)
        return 2
    if not args.harness.is_file():
        print(f"error: harness not built: {args.harness}\nBuild it with tools/llama_turing_2gpu/build.sh (see {DOC}).",
              file=sys.stderr)
        return 2
    run_dir = args.output_dir / (args.run_id or default_run_id())
    if run_dir.exists():
        print(f"error: run directory {run_dir} already exists; choose another --run-id", file=sys.stderr)
        return 2
    run_dir.mkdir(parents=True)
    setup_logging(run_dir)
    install_signal_handlers()
    LOG.info("run dir %s", run_dir)
    return execute(args, run_dir)


if __name__ == "__main__":
    sys.exit(main())
