"""Offline tests for tools/llama_turing_2gpu_bench.py (no GPU, no real nvidia-smi, no model)."""
from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
(ROOT / "target").mkdir(exist_ok=True)  # scratch directories live under the gitignored target/


def load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


bench = load("llama_turing_2gpu_bench", ROOT / "tools/llama_turing_2gpu_bench.py")
write_gguf = load("test_llama_cpp_load_fixture", ROOT / "tests/test_llama_cpp_load.py").write_gguf

P, G = 32768, 512
BUS2, BUS3 = "0000:67:00.0", "0000:68:00.0"


def run_event(mode="e2e", *, rep=0, warmup=False, prompt=P, gen=G, prefill_s=10.0, decode_s=20.0, total_s=30.0, ids=None):
    decode = mode != "prefill"
    return {"event": "run", "mode": mode, "rep": rep, "warmup": warmup, "prefill_tokens": prompt,
            "prefill_elapsed_s": prefill_s, "decode_context_tokens": prompt if decode else 0,
            "decode_output_tokens": gen if decode else 0, "decode_forward_passes": gen if decode else 0,
            "decode_elapsed_s": decode_s if decode else None, "total_elapsed_s": total_s if decode else prefill_s,
            "kv_tokens_after": prompt + gen if decode else prompt,
            "output_token_ids": (ids if ids is not None else list(range(gen))) if decode else [],
            "output_token_sha256": "out" if decode else None, "decode_step_s": [decode_s / gen] * gen if decode else [],
            "t_start_unix": 100.0, "prefill_start_unix": 100.0, "prefill_end_unix": 100.0 + prefill_s,
            "decode_start_unix": 100.0 + prefill_s if decode else None,
            "decode_end_unix": 100.0 + prefill_s + decode_s if decode else None, "t_end_unix": 100.0 + total_s}


def record(config, workload, rnd, runs, *, exit_code=0, sha="aa", prompt=P):
    events = [{"event": "devices", "devices": [{"index": 0, "pci_bus_id": BUS2}, {"index": 1, "pci_bus_id": BUS3}]},
              {"event": "prompt", "prompt_tokens": prompt, "requested_tokens": prompt, "token_sha256": sha}, *runs]
    return {"label": f"matrix-r{rnd:02d}-{config}-{workload}", "phase": "matrix", "config": config, "workload": workload,
            "round": rnd, "reps": 1, "exit_code": exit_code, "timed_out": False, "events": events, "tensor_split": "1,1",
            "gpu_mapping": bench.gpu_mapping([2, 3], [BUS2, BUS3]), "watch": {"violations": []}}


class PureHelperTests(unittest.TestCase):
    def test_bus_id_normalization(self):
        self.assertEqual(bench.normalize_bus_id("00000000:67:00.0"), BUS2)
        self.assertEqual(bench.normalize_bus_id("0000:67:00.0"), BUS2)
        self.assertEqual(bench.normalize_bus_id("00000000:1A:00.0"), "0000:1a:00.0")
        self.assertEqual(bench.normalize_bus_id("68:00.0"), BUS3)
        with self.assertRaises(ValueError):
            bench.normalize_bus_id("GPU-1234")

    def test_physical_gpu_selection(self):
        self.assertEqual(bench.parse_physical_gpus("2,3"), [2, 3])
        for bad in ("0,3", "2,1", "2", "2,2", "2,3,4"):
            with self.assertRaises(bench.BenchError, msg=bad):
                bench.parse_physical_gpus(bad)

    def test_device_identity(self):
        good = [{"index": 0, "pci_bus_id": "0000:67:00.0"}, {"index": 1, "pci_bus_id": "0000:68:00.0"}]
        self.assertEqual(bench.validate_device_identity(good, ["00000000:67:00.0", "00000000:68:00.0"]), [])
        swapped = [{"index": 0, "pci_bus_id": BUS3}, {"index": 1, "pci_bus_id": BUS2}]
        errors = bench.validate_device_identity(swapped, [BUS2, BUS3])
        self.assertTrue(errors and "expected 0000:67:00.0" in errors[0])
        forbidden = [{"index": 0, "pci_bus_id": "0000:19:00.0"}, {"index": 1, "pci_bus_id": BUS3}]
        self.assertTrue(bench.validate_device_identity(forbidden, [BUS2, BUS3]))
        self.assertTrue(any("2 CUDA" not in e and "1 CUDA device" in e
                            for e in bench.validate_device_identity(good[:1], [BUS2, BUS3])))
        four = good + [{"index": 2, "pci_bus_id": "0000:19:00.0"}, {"index": 3, "pci_bus_id": "0000:1a:00.0"}]
        self.assertTrue(any("4 CUDA" in e for e in bench.validate_device_identity(four, [BUS2, BUS3])))

    def test_jsonl_parsing(self):
        text = "\n".join(['{"event":"devices","devices":[]}', "ggml_cuda_init: found 2 CUDA devices", "",
                          '{"no_event": 1}', '[1,2]', '{"event":"error","stage":"load","message":"oom"}', '{"event":'])
        events, garbage = bench.parse_jsonl(text)
        self.assertEqual([e["event"] for e in events], ["devices", "error"])
        self.assertEqual(len(garbage), 4)

    def test_token_count_validation(self):
        self.assertEqual(bench.validate_prompt_event({"prompt_tokens": P, "requested_tokens": P, "token_sha256": "x"}, P), [])
        self.assertTrue(bench.validate_prompt_event({"prompt_tokens": P - 1, "token_sha256": "x"}, P))
        self.assertTrue(bench.validate_prompt_event(None, P))
        self.assertTrue(bench.validate_prompt_event({"prompt_tokens": P}, P))

    def test_run_validation(self):
        self.assertEqual(bench.validate_run_event(run_event(), "e2e", P, G), [])
        self.assertEqual(bench.validate_run_event(run_event("prefill"), "prefill", P, G), [])
        short = run_event(gen=G - 3)
        reasons = bench.validate_run_event(short, "e2e", P, G)
        self.assertTrue(any("decode_output_tokens" in r for r in reasons))
        self.assertTrue(any("kv_tokens_after" in r for r in reasons))
        self.assertTrue(bench.validate_run_event(run_event(ids=[1, 2]), "decode", P, G))
        self.assertTrue(bench.validate_run_event(run_event(prompt=P - 1), "e2e", P, G))
        self.assertTrue(bench.validate_run_event(run_event(decode_s=0.0), "e2e", P, G))
        self.assertTrue(bench.validate_run_event(run_event("decode"), "e2e", P, G))

    def test_stats(self):
        d = bench.describe([3.0, 1.0, 2.0, 4.0, None])
        self.assertEqual((d["n"], d["median"], d["mean"], d["min"], d["max"]), (4, 2.5, 2.5, 1.0, 4.0))
        self.assertAlmostEqual(d["stdev"], math.sqrt(5 / 3))
        self.assertEqual(d["p95"], 4.0)
        self.assertTrue(d["p95_low_n"])
        values = list(range(1, 21))
        d20 = bench.describe(values)
        self.assertEqual(d20["p95"], 19)  # ceil(0.95*20)=19th value
        self.assertFalse(d20["p95_low_n"])
        one = bench.describe([7.0])
        self.assertEqual((one["median"], one["p95"], one["stdev"], one["cv"]), (7.0, 7.0, None, None))
        self.assertEqual(bench.describe([])["n"], 0)

    def test_throughput_formulas(self):
        t = bench.throughput(run_event(prefill_s=8.0, decode_s=16.0, total_s=32.0))
        self.assertEqual(t["prefill_tokens_per_second"], P / 8.0)
        self.assertEqual(t["decode_tokens_per_second"], G / 16.0)
        self.assertEqual(t["e2e_tokens_per_second"], (32768 + 512) / 32.0)
        self.assertEqual(t["generation_tokens_per_second"], 512 / 32.0)
        prefill = bench.throughput(run_event("prefill", prefill_s=4.0))
        self.assertEqual(prefill["prefill_tokens_per_second"], P / 4.0)
        self.assertIsNone(prefill["e2e_tokens_per_second"])

    def test_round_robin(self):
        self.assertEqual(bench.round_robin_order(["A", "B", "C"], 4),
                         [(1, ["A", "B", "C"]), (2, ["C", "B", "A"]), (3, ["A", "B", "C"]), (4, ["C", "B", "A"])])

    def test_telemetry_csv(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as work:
            path = Path(work) / "t.csv"
            fields = ["timestamp", "index", "pci.bus_id", "utilization.gpu", "memory.used"]
            fmt = bench.telemetry_formatter(fields)
            lines = ["unix_time,physical_index," + ",".join(fields),
                     fmt(10.5, "2026/12/18 15:06:40.230, 2, 00000000:67:00.0, 87, 1024"),
                     fmt(11.5, "2026/12/18 15:06:41.230, 3, 00000000:68:00.0, [N/A], 2048")]
            self.assertIsNone(fmt(1.0, "bad line"))
            path.write_text("\n".join(lines) + "\nshort,row\n")
            rows = bench.parse_telemetry_csv(path)
        self.assertEqual([r["physical_index"] for r in rows], [2, 3])
        self.assertEqual(rows[0]["utilization.gpu"], 87.0)
        self.assertIsNone(rows[1]["utilization.gpu"])
        self.assertEqual(rows[1]["memory.used"], 2048.0)

    def test_llama_log_and_quant(self):
        log = ("load_tensors: offloaded 41/41 layers to GPU\nload_tensors:        CUDA0 model buffer size = 10000.50 MiB\n"
               "load_tensors:        CUDA1 model buffer size =  9000.00 MiB\nllama_kv_cache:      CUDA0 KV buffer size =   320.00 MiB\n"
               "sched_reserve:      CUDA1 compute buffer size =   500.00 MiB\nload_tensors:   CPU_Mapped model buffer size =   400.00 MiB\n")
        parsed = bench.parse_llama_log(log)
        self.assertEqual(parsed["buffers_mib"]["CUDA0"], {"model": 10000.5, "KV": 320.0})
        self.assertEqual(parsed["buffers_mib"]["CUDA1"], {"model": 9000.0, "compute": 500.0})
        self.assertEqual(parsed["buffers_mib"]["CPU_Mapped"], {"model": 400.0})
        self.assertEqual((parsed["offloaded_layers"], parsed["total_layers"]), (41, 41))
        self.assertEqual(bench.quant_from_filename("Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf"), "UD-Q4_K_M")
        self.assertEqual(bench.quant_from_filename("smollm2-135m-instruct-q4_k_m.gguf"), "q4_k_m")

    def test_topology_and_nvlink(self):
        topo = ("\tGPU0\tGPU1\tGPU2\tGPU3\tCPU Affinity\nGPU0\t X \tPIX\tNODE\tNODE\t0-35\n"
                "GPU1\tPIX\t X \tNODE\tNODE\t0-35\nGPU2\tNODE\tNODE\t X \tPIX\t0-35\nGPU3\tNODE\tNODE\tPIX\t X \t0-35\n")
        self.assertEqual(bench.parse_topo_pair(topo, 2, 3), "PIX")
        status = bench.parse_nvlink_status("GPU 2: Quadro\n\t Link 0: <inactive>\n\t Link 1: <inactive>\n")
        self.assertEqual((status["active_links"], status["inactive_links"]), (0, 2))
        conclusion = bench.peer_conclusion({"can_access_peer": {"0->1": False}}, {"topology": topo, "nvlink": {"2": status, "3": status}}, [2, 3])
        self.assertEqual(conclusion["transport"], "PCIe")


class InterfaceTests(unittest.TestCase):
    def test_peer_without_p2p(self):
        peer = {"devices": [{"cuda_index": 0, "pci_bus_id": BUS2}, {"cuda_index": 1, "pci_bus_id": BUS3}],
                "can_access_peer": {"0->1": False, "1->0": False},
                "results": [{"direction": "0->1", "mode": "peer_disabled", "bytes": 1 << 26, "gbps": 6.1},
                            {"direction": "0->1", "mode": "staged_host", "bytes": 1 << 26, "gbps": 9.5},
                            {"direction": "bidir", "mode": "peer_disabled_async", "bytes": 1 << 26, "gbps": 30.0}]}
        self.assertEqual(bench.validate_device_identity(peer["devices"], [BUS2, BUS3]), [])
        conclusion = bench.peer_conclusion(peer, {"nvlink": {"2": {"active_links": 0}, "3": {"active_links": 0}}}, [2, 3])
        self.assertEqual((conclusion["transport"], conclusion["label"]), ("PCIe", "Measured"))
        self.assertIn("staged_host 9.50 GB/s", " ".join(conclusion["evidence"]))
        recs = bench.recommendations({"configs": {}}, peer, {}, None, [2, 3])
        self.assertTrue(any("P2P" in r["item"] for r in recs))

    def test_strace_summary_layout(self):
        strace = {"syscalls": {"ioctl": {"calls": 900, "errors": 0, "seconds": 2.5, "usecs_per_call": 3, "pct": 80.0},
                               "futex": {"calls": 10, "errors": 1, "seconds": 0.5, "usecs_per_call": 50, "pct": 20.0}}}
        self.assertEqual(bench.strace_top(strace, 1), ["ioctl: 2.500 s, 900 calls"])


class FindingTests(unittest.TestCase):
    def test_row_split_failure_is_attributed_to_llama_cpp(self):
        record = {"stderr_tail": "", "events": [{"event": "error", "message": "llama_model_load_from_file failed"}],
                  "llama_log_tail": "llama_model_load: error loading model: device CUDA0 does not support split buffers"}
        failure = bench.classify_failure(record)
        self.assertEqual(failure["attributed_to"], "llama.cpp build")
        self.assertIn("74976e1ae", failure["reason"])
        unknown = bench.classify_failure({"stderr_tail": "segfault", "events": []})
        self.assertEqual((unknown["reason"], unknown["attributed_to"]), ("undetermined", None))
        recs = bench.recommendations({"configs": {"row": {"preflight_ok": False, "failure_class": failure}}}, None, {}, None, [2, 3])
        self.assertFalse(any("row" in r["item"] for r in recs))

    def test_tensor_split_meta_buffers(self):
        log = ("load_tensors:       Meta() model buffer size = 16045.33 MiB\nllama_kv_cache:     Meta() KV buffer size =   487.50 MiB\n"
               "llama_kv_cache:     Meta() KV buffer size =   162.50 MiB\n"
               "~llama_context:     Meta() compute buffer size is 521.0000 MiB, matches expectation of 521.0000 MiB\n")
        self.assertEqual(bench.parse_llama_log(log)["buffers_mib"], {"Meta()": {"model": 16045.33, "KV": 650.0}})

    def test_step_latency(self):
        steps = [0.05] + [0.01] * 98 + [0.03]
        lat = bench.step_latency([{"workload": "e2e", "round": 1, "_steps": steps}])
        self.assertEqual((lat["median_s"], lat["max_s"], lat["first_step_median_s"]), (0.01, 0.05, 0.05))
        self.assertEqual((lat["p99_s"], lat["steps_over_2x_median"]), (0.03, 2))
        self.assertEqual(bench.step_latency([])["n_runs"], 0)

    def test_bottleneck_by_split_mode(self):
        tele = {"gpu2/layer/decode": {"mean_utilization.gpu": 45.0, "mean_utilization.memory": 25.0},
                "gpu3/layer/decode": {"mean_utilization.gpu": 51.0, "mean_utilization.memory": 27.0},
                "gpu2/tensor/decode": {"mean_utilization.gpu": 45.0}, "gpu3/tensor/decode": {"mean_utilization.gpu": 51.0}}
        layer = bench.decode_bottleneck({"best_config": "layer", "decode_tokens_per_second": 79.4}, tele, [2, 3])
        self.assertIn("= 96%", layer)
        self.assertIn("busy almost all", layer)
        tensor = bench.decode_bottleneck({"best_config": "tensor"}, tele, [2, 3])
        self.assertIn("compared with 100%", tensor)
        self.assertIn("idle", tensor)
        self.assertIn("of this MoE", bench.decode_bottleneck(
            {"best_config": "layer", "model": {"expert_count": 256}}, tele, [2, 3]))
        self.assertNotIn("MoE", bench.decode_bottleneck(
            {"best_config": "layer", "model": {"expert_count": None}}, tele, [2, 3]))

    def test_model_preset_names(self):
        with tempfile.TemporaryDirectory() as td:
            self.assertEqual(bench.parse_args(["--model", "muse-glimmer-1.5-30b"]).model,
                             bench.MODEL_PRESETS["muse-glimmer-1.5-30b"])
            self.assertEqual(bench.parse_args([]).model, bench.MODEL_PRESETS["qwen4-35b-a3b"])
            config = Path(td) / "c.json"
            config.write_text(json.dumps({"model": "muse-glimmer-1.5-30b"}))
            self.assertEqual(bench.parse_args(["--config", str(config)]).model,
                             bench.MODEL_PRESETS["muse-glimmer-1.5-30b"])
            path = Path(td) / "other.gguf"
            self.assertEqual(bench.parse_args(["--model", str(path)]).model, path)

    def test_nsys_failure_and_ftrace_categories(self):
        profiling = bench.profiling_module()
        if profiling is None:
            self.skipTest("profiling.py not present")
        log = ("FATAL ERROR: /dvs/.../TimeConversion.cpp(570): Throw in function ...\n"
               "[QuadDCommon::tag_message*] = Time conversion from GPU UUID 853c is not supported from CTA\n")
        self.assertEqual(profiling.nsys_failure(log), "Time conversion from GPU UUID 853c is not supported from CTA")
        self.assertIsNone(profiling.nsys_failure("Generating report\n"))
        self.assertEqual(bench.nsys_status({"nsys": {"status": "failed", "reason": "x"}})["status"], "failed")
        ftrace = {"selected": ["nv_rs_rmapi_ioctl", "nv_rs_uvm_fault_work_fn", "nv_rs_gsp_sessions_lock"],
                  "functions": {"nv_rs_rmapi_ioctl": {"hit": 10, "time_us": 1600.0, "avg_us": 160.0}}}
        cats = dict(bench.ftrace_categories(ftrace))
        self.assertIn("hits=10", cats["RMAPI ioctl latency"])
        self.assertIn("measured 0 hits on nv_rs_uvm_fault_work_fn", cats["UVM faults"])
        self.assertIn("nv_rs_gsp_sessions_lock", cats["lock contention"])
        self.assertIn("not traced", cats["GSP RPC queue"])

    def test_peer_table(self):
        peer = {"results": [{"direction": "0->1", "mode": "staged_host", "bytes": 1 << 30, "gbps": 4.04},
                            {"direction": "0->1", "mode": "staged_host", "bytes": 4 << 20, "gbps": 3.9}],
                "latency": [{"direction": "0->1", "mode": "staged_host", "bytes": 4, "median_us": 17.15}]}
        table = bench.peer_table(peer)
        self.assertEqual(table[0], "| size | staged_host 0->1 |")
        self.assertIn("| 4 B latency (median) | 17.15 us |", table)
        self.assertIn("| 1 GiB | 4.04 GB/s |", table)
        self.assertFalse(any("4 MiB" in row for row in table))

    def test_sampler_stop_while_streaming(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as work:
            out = Path(work) / "s.csv"
            sampler = bench.LineSampler([sys.executable, "-c", "import sys\nwhile True: sys.stdout.write('x\\n')"], out, "h",
                                        lambda now, line: line)
            sampler.start()
            import time
            time.sleep(0.3)
            result = sampler.stop()
            self.assertGreater(result["lines"], 0)
            self.assertFalse(sampler.thread.is_alive())


SLEEPER = textwrap.dedent(r'''
    #!/usr/bin/env python3
    import os, subprocess, sys, time
    child = subprocess.Popen(["sleep", "600"])
    with open(sys.argv[1], "w") as f:
        f.write(f"{os.getpid()} {child.pid}")
    time.sleep(600)
''').lstrip()


def alive(pid: int) -> bool:
    try:
        state = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0]
    except (OSError, IndexError):
        return False
    return state != "Z"


class HealthGateTests(unittest.TestCase):
    SMI = {"pid": 10, "tid": 10, "stat": "Dsl", "wchan": "nv_rs_rmapi_ioctl", "comm": "nvidia-smi"}
    OPENQ = {"pid": 2, "tid": 77, "stat": "D", "wchan": "mutex_lock", "comm": "nv_open_q"}

    def check(self, samples, tainted=12288):
        with mock.patch.object(bench, "read_tainted", return_value=tainted), \
                mock.patch.object(bench, "dstate_driver_threads", side_effect=samples) as sampler, \
                mock.patch.object(bench.time, "sleep"), \
                self.assertLogs(bench.LOG, "WARNING") if samples[0] and not tainted & 128 else contextlib.nullcontext():
            state = bench.health_check(12288)
        return state, sampler.call_count

    def test_transient_dstate_passes(self):
        state, calls = self.check([[self.SMI], [], [], [], [], [], []])
        self.assertTrue(state["ok"])
        self.assertEqual(state["dstate_transient"], [self.SMI])
        self.assertEqual(calls, 2)  # stops re-sampling once nothing can still be persistent

    def test_dstate_must_persist_by_tid(self):
        other = {**self.SMI, "tid": 11}
        state, _ = self.check([[self.SMI], [self.SMI], [other], [self.SMI], [self.SMI], [self.SMI], [self.SMI]])
        self.assertTrue(state["ok"])

    def test_persistent_dstate_fails(self):
        state, calls = self.check([[self.SMI, self.OPENQ]] + [[self.OPENQ]] * 6)
        self.assertFalse(state["ok"])
        self.assertEqual(state["dstate_threads"], [self.OPENQ])
        self.assertEqual(state["dstate_transient"], [self.SMI])
        self.assertEqual((calls, state["dstate_samples"]), (7, 7))

    def test_oops_fails_immediately(self):
        state, calls = self.check([[self.OPENQ]], tainted=12288 | 128)
        self.assertFalse(state["ok"])
        self.assertEqual(calls, 0)

    def test_ps_parsing(self):
        out = ("    1     1 Ss   ep_poll   systemd\n  500   501 Dsl  -         nvidia-smi\n"
               "  600   600 D    mutex_lock nv_open_q\n  700   700 D    io_schedule kworker/u8:1\n")
        with mock.patch.object(bench.subprocess, "run", return_value=subprocess.CompletedProcess([], 0, out, "")):
            threads = bench.dstate_driver_threads()
        self.assertEqual([(t["tid"], t["comm"], t["wchan"]) for t in threads],
                         [(501, "nvidia-smi", "-"), (600, "nv_open_q", "mutex_lock")])


class SafetyTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory(dir=ROOT / "target")
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.lock = self.root / "gpu.lock"
        patches = [mock.patch.object(bench, "read_tainted", return_value=12288),
                   mock.patch.object(bench, "dstate_driver_threads", return_value=[])]
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)
        args = bench.parse_args(["--lock-file", str(self.lock), "--lock-timeout", "5"])
        self.ctx = bench.Context(args, self.root)

    def lock_held_elsewhere(self) -> bool:
        import fcntl
        fd = os.open(self.lock, os.O_RDWR)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return True
        finally:
            os.close(fd)
        return False

    def test_gate_runs_under_the_lock(self):
        seen = []
        real_gate = self.ctx.gate

        def gate(label):
            seen.append(self.lock.exists() and self.lock_held_elsewhere())
            return real_gate(label)

        with mock.patch.object(self.ctx, "gate", side_effect=gate):
            self.ctx.run("ordering", ["true"], gpu=True, timeout=10)
            with self.ctx.gpu_section("ordering-helper", ["true"]):
                pass
        self.assertEqual(seen, [True, True])
        self.assertFalse(self.lock_held_elsewhere())

    def test_failed_gate_aborts_without_starting_the_process(self):
        marker = self.root / "started"
        with mock.patch.object(bench, "read_tainted", return_value=12288 | 128), self.assertRaises(bench.AbortRun):
            self.ctx.run("gate", ["touch", str(marker)], gpu=True, timeout=10)
        self.assertFalse(marker.exists())
        self.assertFalse(self.lock_held_elsewhere())

    def run_with_signal(self, call):
        import signal
        import threading
        import time
        script = self.root / "sleeper"
        script.write_text(SLEEPER)
        script.chmod(0o755)
        pids_file = self.root / "pids"
        saved = {sig: signal.getsignal(sig) for sig in (signal.SIGTERM, signal.SIGHUP)}
        self.addCleanup(lambda: [signal.signal(sig, h) for sig, h in saved.items()])
        bench.install_signal_handlers()

        def fire():
            deadline = time.monotonic() + 20
            while not pids_file.exists() or len(pids_file.read_text().split()) < 2:
                if time.monotonic() > deadline:
                    return
                time.sleep(0.05)
            os.kill(os.getpid(), signal.SIGTERM)

        threading.Thread(target=fire, daemon=True).start()
        with self.assertRaises(bench.AbortRun):
            call([str(script), str(pids_file)])
        pids = [int(x) for x in pids_file.read_text().split()]
        self.assertTrue(pids)
        self.assertFalse(any(alive(pid) for pid in pids), pids)
        self.assertFalse(self.lock_held_elsewhere())

    def test_signal_kills_harness_process_group(self):
        self.run_with_signal(lambda argv: self.ctx.run("sleeper", argv, gpu=True, timeout=120))

    def test_signal_kills_profiling_helper_group(self):
        profiling = bench.profiling_module()
        if profiling is None:
            self.skipTest("profiling.py not present")

        def call(argv):
            with self.ctx.gpu_section("helper", argv):
                profiling._run_bounded(argv, None, 120, subprocess.DEVNULL, subprocess.DEVNULL)

        self.run_with_signal(call)


class AggregationTests(unittest.TestCase):
    def synthetic_raw(self):
        matrix = []
        for rnd, order in bench.round_robin_order(["layer", "row"], 3):
            for config in order:
                speed = 1.0 if config == "layer" else 1.5
                for workload in bench.WORKLOADS:
                    runs = [run_event("e2e", rep=0, warmup=True),
                            run_event(workload, rep=0, prefill_s=10.0 * speed, decode_s=20.0 / speed + rnd, total_s=40.0)]
                    matrix.append(record(config, workload, rnd, runs))
        matrix.append(record("row", "decode", 4, [run_event("decode", gen=G - 1)]))
        matrix.append(record("row", "e2e", 4, [], exit_code=1))
        matrix.append(record("layer", "e2e", 4, [run_event("e2e")], sha="bb"))
        return {"run_id": "synthetic", "matrix": matrix, "gpu_mapping": bench.gpu_mapping([2, 3], [BUS2, BUS3]),
                "preflight": [{"config": "tensor", "preflight_ok": False, "preflight_reasons": ["exit code 1"],
                               "stderr_tail": "split mode tensor unsupported"}]}

    def configuration(self):
        return {"prompt_tokens": P, "gen_tokens": G, "ctx_size": P + G, "configs": ["layer", "row", "tensor"],
                "physical_gpus": [2, 3], "reps": 3, "warmup": 1}

    def test_summary(self):
        summary = bench.aggregate(self.synthetic_raw(), self.configuration())
        self.assertEqual(summary["best_config"], "row")
        row = summary["configs"]["row"]
        decode = row["workloads"]["decode"]["decode_tokens_per_second"]
        self.assertEqual(decode["n"], 3)
        self.assertAlmostEqual(decode["median"], G / (20.0 / 1.5 + 2))
        self.assertEqual(summary["decode_tokens_per_second"], decode["median"])
        self.assertAlmostEqual(summary["e2e_tokens_per_second"], (P + G) / 40.0)
        self.assertAlmostEqual(summary["generation_tokens_per_second"], G / 40.0)
        self.assertAlmostEqual(summary["prefill_tokens_per_second"], P / 15.0)
        self.assertEqual(row["invalid_runs"], 2)
        self.assertEqual(summary["configs"]["layer"]["invalid_runs"], 1)
        self.assertFalse(summary["configs"]["tensor"]["preflight_ok"])
        labels = {r["label"] for r in summary["invalid_runs"]}
        self.assertIn("matrix-r04-row-e2e", labels)
        self.assertTrue(any("token_sha256" in w for w in summary["warnings"]))
        self.assertTrue(all(r["gpu_mapping"]["physical_gpu_indices"] == [2, 3] for r in summary["_rows"]))
        self.assertTrue(all(not r["valid"] for r in summary["_rows"] if r["label"] == "matrix-r04-layer-e2e"))
        self.assertTrue(all(r["valid"] for r in summary["_rows"] if r["warmup"] and r["round"] < 4))

    def test_report_from_raw(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as work:
            run_dir = Path(work)
            (run_dir / "raw_results.json").write_text(json.dumps(self.synthetic_raw()))
            (run_dir / "configuration.json").write_text(json.dumps(self.configuration()))
            rows = bench.run_rows(self.synthetic_raw()["matrix"], P, G, "aa")
            spans = bench.phase_intervals(rows)
            fields = ["index", "utilization.gpu", "utilization.memory", "memory.used"]
            lines = ["unix_time,physical_index," + ",".join(fields)]
            for t in range(100, 160, 2):
                for gpu in (2, 3):
                    lines.append(f"{t},{gpu},{gpu},50,30,{1000 + t}")
            (run_dir / "gpu_telemetry.csv").write_text("\n".join(lines) + "\n")
            self.assertTrue(spans)
            with mock.patch.object(sys, "argv", ["x"]), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(bench.main(["--report-only", str(run_dir)]), 0)
            report = (run_dir / "report.md").read_text()
            summary = json.loads((run_dir / "summary.json").read_text())
            self.assertIn("## Executive summary", report)
            self.assertIn("| row |", report)
            self.assertIn("preflight failed", report)
            self.assertIn("## Limitations", report)
            self.assertTrue(any(k.startswith("gpu2/") and k.endswith("/decode") for k in summary["telemetry"]))
            self.assertEqual(summary["best_config"], "row")


FAKE_HARNESS = textwrap.dedent(r'''
    #!/usr/bin/env python3
    import argparse, hashlib, json, os, sys, time
    p = argparse.ArgumentParser()
    for flag in ("--model", "--mode", "--prompt-file", "--split-mode", "--tensor-split", "--flash-attn", "--llama-log", "--tokens-out"):
        p.add_argument(flag)
    for flag in ("--prompt-tokens", "--gen-tokens", "--ctx-size", "--batch-size", "--ubatch-size", "--main-gpu",
                 "--n-gpu-layers", "--threads", "--seed", "--warmup", "--reps", "--expect-devices"):
        p.add_argument(flag, type=int, default=0)
    a = p.parse_args()
    out = lambda **e: print(json.dumps(e), flush=True)
    if os.environ.get("CUDA_VISIBLE_DEVICES") != "2,3" or os.environ.get("CUDA_DEVICE_ORDER") != "PCI_BUS_ID":
        out(event="error", stage="env", message="bad CUDA env"); sys.exit(3)
    out(event="devices", devices=[{"index": 0, "pci_bus_id": "0000:67:00.0"}, {"index": 1, "pci_bus_id": "0000:68:00.0"}])
    if a.mode == "list-devices":
        sys.exit(0)
    if a.split_mode == os.environ.get("FAKE_FAIL_SPLIT"):
        print("garbage line", flush=True)
        out(event="error", stage="load", message="split mode unsupported"); sys.exit(1)
    with open(a.llama_log, "w") as log:
        log.write("load_tensors: offloaded 41/41 layers to GPU\nload_tensors: CUDA0 model buffer size = 100.00 MiB\n")
    out(event="model_loaded", load_seconds=0.01)
    out(event="prompt", prompt_tokens=a.prompt_tokens, requested_tokens=a.prompt_tokens, token_sha256="ab" * 32)
    speed = {"layer": 1.0, "row": 2.0}.get(a.split_mode, 1.0)
    for i in range(a.warmup + a.reps):
        warm = i < a.warmup
        t0 = time.time(); pf = 0.01 / speed; dc = 0.02 / speed
        mode = "e2e" if warm else a.mode  # the real harness runs every warmup as a full e2e run
        gen = 0 if mode == "prefill" else a.gen_tokens
        if os.environ.get("FAKE_SHORT") == a.split_mode and mode != "prefill" and not warm and a.prompt_tokens != 512:
            gen -= 1
        ids = list(range(gen))
        out(event="run", mode=mode, rep=i - a.warmup if not warm else i, warmup=warm, t_start_unix=t0,
            prefill_start_unix=t0, prefill_end_unix=t0 + pf, decode_start_unix=None if not gen else t0 + pf,
            decode_end_unix=None if not gen else t0 + pf + dc, t_end_unix=t0 + pf + dc,
            prefill_tokens=a.prompt_tokens, prefill_elapsed_s=pf, decode_context_tokens=a.prompt_tokens if gen else 0,
            decode_output_tokens=gen, decode_forward_passes=gen, decode_elapsed_s=dc if gen else 0.0,
            decode_step_s=[dc / max(gen, 1)] * gen, total_elapsed_s=pf + (dc if gen else 0),
            kv_tokens_after=a.prompt_tokens + gen, eog_suppressed=0, output_token_ids=ids,
            output_token_sha256=hashlib.sha256(json.dumps(ids).encode()).hexdigest(), output_text_head="x")
''').lstrip()

FAKE_SMI = textwrap.dedent(r'''
    #!/usr/bin/env python3
    import sys, time
    gpus = [("0", "00000000:19:00.0"), ("1", "00000000:1A:00.0"), ("2", "00000000:67:00.0"), ("3", "00000000:68:00.0")]
    args = sys.argv[1:]
    def value(field, index, bus):
        return {"index": index, "pci.bus_id": bus, "uuid": "GPU-" + index, "name": "Quadro RTX 8000",
                "memory.free": "48000", "memory.total": "49152", "memory.used": "1000", "timestamp": "2026/12/18 15:00:00.000",
                "utilization.gpu": "50"}.get(field, "1")
    query = next((a for a in args if a.startswith("--query-gpu=")), None)
    if query:
        fields = query.split("=", 1)[1].split(",")
        ids = next((a.split("=", 1)[1].split(",") for a in args if a.startswith("--id=")), None)
        norm = lambda b: b.lower().split(":", 1)[1] if b.count(":") == 2 else b.lower()
        selected = [g for g in gpus if ids is None or norm(g[1]) in [norm(i) for i in ids]]
        loop = any(a.startswith("-lms") for a in args)
        while True:
            for index, bus in selected:
                print(", ".join(value(f, index, bus) for f in fields), flush=True)
            if not loop:
                sys.exit(0)
            time.sleep(0.05)
    if any(a.startswith("--query-compute-apps") for a in args):
        sys.exit(0)
    if args[:2] == ["topo", "-m"]:
        print("\tGPU0\tGPU1\tGPU2\tGPU3\nGPU0\t X \tPIX\tNODE\tNODE\nGPU1\tPIX\t X \tNODE\tNODE\n"
              "GPU2\tNODE\tNODE\t X \tPIX\nGPU3\tNODE\tNODE\tPIX\t X ")
    elif args[:1] == ["nvlink"]:
        print("GPU: Quadro\n\t Link 0: <inactive>")
    elif args == ["-L"]:
        print("\n".join(f"GPU {i}: Quadro RTX 8000 (UUID: GPU-{i})" for i, _ in gpus))
    else:
        print("| NVIDIA-SMI 580.196.07   Driver Version: 580.196.07   CUDA Version: 13.0 |")
''').lstrip()


FAKE_LLAMA_BENCH = textwrap.dedent(r'''
    #!/usr/bin/env python3
    import json, os, sys
    a = sys.argv[1:]
    if os.environ.get("CUDA_VISIBLE_DEVICES") != "2,3" or "-ts" not in a or "/" not in a[a.index("-ts") + 1]:
        sys.exit(5)
    val = lambda f: int(a[a.index(f) + 1]) if f in a else 0
    print(json.dumps([{"n_prompt": val("-p"), "n_gen": val("-n"), "n_depth": val("-d"), "split_mode": a[a.index("-sm") + 1],
                       "avg_ts": 100.0 if val("-p") else 10.0, "stddev_ts": 1.0, "samples_ts": [99.0, 101.0], "extra": 1}]))
''').lstrip()


class MatrixIntegrationTests(unittest.TestCase):
    def setUp(self):
        (ROOT / "target").mkdir(exist_ok=True)
        work = tempfile.TemporaryDirectory(dir=ROOT / "target")
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        for name, body in (("harness", FAKE_HARNESS), ("nvidia-smi", FAKE_SMI), ("llama-bench", FAKE_LLAMA_BENCH)):
            path = self.root / name
            path.write_text(body)
            path.chmod(0o755)
        self.model = self.root / "fake-UD-Q4_K_M-00001-of-00002.gguf"
        write_gguf(self.model, split=(0, 2))
        write_gguf(self.root / "fake-UD-Q4_K_M-00002-of-00002.gguf", split=(1, 2))

    def invoke(self, *extra, env=None):
        argv = ["--model", str(self.model), "--harness", str(self.root / "harness"), "--nvidia-smi", str(self.root / "nvidia-smi"),
                "--output-dir", str(self.root / "out"), "--run-id", "t1", "--lock-file", str(self.root / "gpu.lock"),
                "--llama-cpp-dir", str(self.root / "no-llama"), "--prompt-tokens", "64", "--gen-tokens", "8",
                "--reps", "2", "--timeout-per-process", "60", "--no-profile", "--skip-peer", "--no-dmon",
                "--telemetry-interval-ms", "50", "--compute-apps-interval", "0.2",
                "--llama-bench-bin", str(self.root / "llama-bench"), *extra]
        patches = [mock.patch.object(bench, "read_tainted", return_value=12288),
                   mock.patch.object(bench, "dstate_driver_threads", return_value=[]),
                   mock.patch.object(bench, "profiling_module", return_value=None),
                   mock.patch.dict(os.environ, env or {})]
        with contextlib.ExitStack() as stack:
            for patch in patches:
                stack.enter_context(patch)
            stack.enter_context(contextlib.redirect_stderr(io.StringIO()))
            return bench.main(argv)

    def test_matrix_loop(self):
        status = self.invoke(env={"FAKE_FAIL_SPLIT": "tensor", "FAKE_SHORT": "row"})
        run_dir = self.root / "out" / "t1"
        self.assertEqual(status, 0, (run_dir / "benchmark.log").read_text())
        for name in ("environment.json", "configuration.json", "commands.json", "raw_results.json", "summary.json",
                     "report.md", "benchmark.log", "prompt.txt", "gpu_telemetry.csv"):
            self.assertTrue((run_dir / name).is_file(), name)
        commands = json.loads((run_dir / "commands.json").read_text())
        matrix = [c["label"] for c in commands if c["label"].startswith("matrix-")]
        self.assertEqual(matrix[:6], [f"matrix-r01-layer-{w}" for w in bench.WORKLOADS] + [f"matrix-r01-row-{w}" for w in bench.WORKLOADS])
        self.assertEqual(matrix[6:9], [f"matrix-r02-row-{w}" for w in bench.WORKLOADS])
        gpu = [c for c in commands if c.get("gpu")]
        self.assertTrue(all(c["env_overrides"] == {"CUDA_DEVICE_ORDER": "PCI_BUS_ID", "CUDA_VISIBLE_DEVICES": "2,3"} for c in gpu))
        self.assertTrue(all(c["argv"][0] == "timeout" for c in gpu))
        summary = json.loads((run_dir / "summary.json").read_text())
        self.assertFalse(summary["configs"]["tensor"]["preflight_ok"])
        self.assertEqual(summary["configs"]["layer"]["valid_runs"], 6)
        self.assertEqual(summary["configs"]["row"]["invalid_runs"], 4)  # short decode/e2e in both rounds
        self.assertEqual(summary["best_config"], "layer")
        self.assertEqual(summary["gpu_mapping"]["pci_bus_ids"], [BUS2, BUS3])
        self.assertIsNotNone(json.loads((run_dir / "environment.json").read_text())["gpus"])
        self.assertTrue(bench.parse_telemetry_csv(run_dir / "gpu_telemetry.csv"))
        self.assertIn("split mode unsupported", (run_dir / "report.md").read_text())
        bench_summary = summary["llama_bench"]["configs"]
        self.assertEqual(sorted(bench_summary), ["layer", "row"])
        self.assertEqual(bench_summary["layer"]["pp64"]["avg_ts"], 100.0)
        self.assertEqual(bench_summary["row"]["tg8@d64"]["samples_ts"], [99.0, 101.0])
        self.assertTrue((run_dir / "llama_bench" / "llama-bench-layer-pp64.json").is_file())
        self.assertIn("Cross-check with llama-bench", (run_dir / "report.md").read_text())
        self.assertEqual(summary["configs"]["layer"]["decode_step_latency"]["n_runs"], 4)
        self.assertNotEqual(self.invoke(), 0)  # existing run dir refused

    def test_preflight_only_and_gpu_refusal(self):
        self.assertEqual(self.invoke("--preflight-only"), 0)
        raw = json.loads((self.root / "out" / "t1" / "raw_results.json").read_text())
        self.assertEqual(raw["matrix"], [])
        self.assertEqual(raw["usable_configs"], ["layer", "row", "tensor"])
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            bench.parse_args(["--physical-gpus", "1,2"])
        with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
            bench.parse_args(["--ctx-size", "1000"])

    def test_wrong_device_order_aborts(self):
        swapped = FAKE_HARNESS.replace('"0000:67:00.0"}, {"index": 1, "pci_bus_id": "0000:68:00.0"',
                                       '"0000:68:00.0"}, {"index": 1, "pci_bus_id": "0000:67:00.0"')
        (self.root / "harness").write_text(swapped)
        self.assertEqual(self.invoke(), 2)
        raw = json.loads((self.root / "out" / "t1" / "raw_results.json").read_text())
        self.assertIn("GPU identity validation failed", raw["aborted"])
        self.assertEqual(raw["preflight"], [])

    def test_missing_model(self):
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            self.assertEqual(bench.main(["--model", str(self.root / "absent.gguf")]), 2)
        self.assertIn(bench.DOC, stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
