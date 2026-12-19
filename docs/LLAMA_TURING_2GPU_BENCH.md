# llama.cpp two-GPU long-context benchmark (Quadro RTX 8000, physical GPUs 2 and 3)

`tools/llama_turing_2gpu_bench.py` measures how fast the latest llama.cpp runs a large GGUF
(default: the Qwen4-35B-A3B UD-Q4_K_M MoE) split across two Turing GPUs driven by `nvidia_rs`, with a
32,768-token prompt and 512 generated tokens. It compares llama.cpp split modes (`layer`, `row`,
`tensor`), records the environment, validates every run against exact token counts, profiles the
best configuration, measures GPU-to-GPU bandwidth and writes a report.
Recorded results and a PCIe-vs-NVLink comparison: [LLAMA_TURING_2GPU_RESULTS.md](LLAMA_TURING_2GPU_RESULTS.md).

It is one orchestrator over three helpers in `tools/llama_turing_2gpu/`:

| file | role |
|---|---|
| `kv_harness.cpp` | libllama harness: exact-length prompt, timed prefill/decode, JSON-lines events |
| `peer_bench.cu` | CUDA peer access, peer vs staged copy bandwidth, latency; with peer access, SM-driven peer loads/stores (`peer_kernel`: pointer-chase ns/load, SM read/write GB/s, flag ping-pong round trip, cross-device event wait) |
| `profiling.py` | CPU sampler (pidstat/mpstat/perf stat), strace, nsys, opt-in driver ftrace, driver counters |

## Prerequisites

- The machine's four Quadro RTX 8000s, with `nvidia_rs` loaded. The tool never loads, unloads or
  rebinds a driver, never resets GPUs and never changes clocks, power limits, persistence mode or
  sysctls.
- A llama.cpp checkout with a CUDA sm_75 build: `~/GIT/llama.cpp-latest/build-sm75` by default.
- CUDA toolkit (`nvcc`). Optional: `nsys`, `strace`, `pidstat`/`mpstat` (sysstat), `perf`,
  `matplotlib` (charts).
- The model on local disk. **The tool never downloads anything.**

## Building

```sh
tools/llama_turing_2gpu/build.sh   # -> target/llama_turing_2gpu/bin/{llama_kv_harness,peer_bench}
```

Environment overrides (`LLAMA_CPP_DIR`, `LLAMA_BUILD_DIR`, `CUDA_HOME`, ...) are documented at the
top of `build.sh`.

## Supplying the model

Pass the **first** shard with `--model PATH`, or one of these preset names (`MODEL_PRESETS` in the tool):

| `--model` | file |
|---|---|
| `qwen4-35b-a3b` (default) | `/home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf` |
| `muse-glimmer-1.5-30b` | `/home/algore/models/muse-glimmer-1.5-30b-gguf/Muse-Glimmer-1.5-30B-INT4-Q4_K.gguf` (dense, single file; from `meta-models/Muse-Glimmer-1.5-30B-GGUF`) |

A preset name is used only when no file of that name exists in the working directory.
All `-NNNNN-of-NNNNN` shards are found from that name and checked with `tools/llama_cpp_load.py`
(GGUF v3 header, split metadata, architecture, tensor count). The quantization is read from the
file name. SHA-256 of every shard is cached in `artifacts/llama_turing_2gpu/.model_hash_cache.json`,
keyed by file identity (device, inode, size, mtime, ctime), so it is only computed once;
`--no-model-hash` skips it.

## Usage

```sh
# environment discovery, GPU identity check, model/prompt, short preflight per split mode
python3 tools/llama_turing_2gpu_bench.py --preflight-only

# full run (defaults: layer,row,tensor; 5 round-robin rounds; profiling; peer bench)
python3 tools/llama_turing_2gpu_bench.py

# regenerate summary.json and report.md from a saved run
python3 tools/llama_turing_2gpu_bench.py --report-only artifacts/llama_turing_2gpu/<run-id>
```

`--config file.json` takes an object whose keys are the long option names (`"prompt_tokens"` or
`"prompt-tokens"`); command-line options win. `--help` lists every option and its default.

## GPU mapping

| physical (nvidia-smi) | PCI bus | CUDA index inside every benchmark process |
|---|---|---|
| 2 | `0000:67:00.0` | 0 |
| 3 | `0000:68:00.0` | 1 |

Every CUDA process runs with `CUDA_DEVICE_ORDER=PCI_BUS_ID CUDA_VISIBLE_DEVICES=2,3` under
`timeout`. `--physical-gpus` refuses any set containing 0 or 1. Before the first measurement the
harness is run with `--mode list-devices`; it must see exactly two devices whose PCI bus ids equal
those of physical GPUs 2 and 3, in that order (`00000000:67:00.0` from nvidia-smi and
`0000:67:00.0` from ggml are normalized before comparing). Otherwise the run stops.
While a GPU process runs, `nvidia-smi --query-compute-apps` is polled; if the process (or a child)
ever appears on another bus it is killed and the run stops. If the driver does not list compute
processes at all, that is recorded per process (`watch.compute_apps_reporting`).
Every result record carries:

```json
{"physical_gpu_indices": [2, 3], "cuda_visible_devices": [0, 1], "cuda_visible_devices_env": "2,3",
 "cuda_device_order": "PCI_BUS_ID", "pci_bus_ids": ["0000:67:00.0", "0000:68:00.0"]}
```

## Safety

- Before every GPU process: `/proc/sys/kernel/tainted` must not have the oops bit (128) and
  `ps -eLo stat,comm` must show no `D`-state `nvidia`/`nv_open_q` thread (AGENTS.md section 2).
  A failure stops all GPU work. The oops bit is checked once and fails at once. A D-state hit is
  re-sampled by thread id (`ps -eLo pid,tid,stat,wchan,comm`, 6 more samples 0.5 s apart). The check
  fails only if the same tid is in D in every sample (a real hang). A thread that leaves D state was
  only briefly inside a driver call (for example the nvidia-smi telemetry sampler mid-ioctl); it is
  logged as a warning with tid, comm and wchan in `benchmark.log` and in
  `raw_results.json` (`health_checks[].dstate_transient`).
- An exclusive `flock` on `/tmp/llama_turing_2gpu.gpu.lock` (`--lock-file`) keeps GPU processes of
  this suite from overlapping; the orchestrator never runs two at once. The health gate runs after
  the lock is taken, immediately before the process starts.
- SIGTERM and SIGHUP stop the run cleanly: the handler raises, every cleanup path runs (ftrace
  restore, samplers stopped, partial results and report written), and the running GPU process
  group is SIGKILLed and reaped before the lock is released.
- A process that times out (`--timeout-per-process`) stops the whole run without a retry; partial
  results are still written. If competing compute processes use GPUs 2/3 the run stops unless
  `--allow-competing`.

## Workloads and metrics

The prompt is `prompt.txt` in the run directory: the sorted `docs/*.md` of this repository, each
prefixed with `=== <name> ===`, until at least 6 bytes per requested token. The harness tokenizes it
(special tokens per model), cyclically extends the body and truncates to **exactly** `--prompt-tokens`
(default 32,768), and reports the token SHA-256. The orchestrator requires the same token SHA-256
for every process of a run.

| workload (`--mode`) | what is timed |
|---|---|
| `prefill` | prompt in `n_batch` chunks, logits only for the last token, then `llama_synchronize` |
| `decode` | the same prefill (untimed for this metric) then 512 single-token greedy forward passes |
| `e2e` | prefill followed by decode, timed as one total |

Decode: `g1` is the argmax of the prefill logits with end-of-generation tokens masked; pass `i`
decodes `g_i` at position `32768+i-1` and synchronizes. So there are 512 generated tokens, 512
forward passes, and the KV cache holds exactly 33,280 tokens at the end. The KV cache is cleared
before every run. Formulas (P = 32,768, G = 512):

- `prefill_tokens_per_second = P / prefill_elapsed_s`
- `decode_tokens_per_second = G / decode_elapsed_s` (from prefill end to the end of the last pass)
- `e2e_tokens_per_second = (P + G) / total_elapsed_s`
- `generation_tokens_per_second = G / total_elapsed_s`

A run is **invalid** (kept, flagged, excluded from statistics, never dropped) unless the process
exited 0 without an `error` event, `prefill_tokens == P`, and for decode/e2e
`decode_output_tokens == G`, `len(output_token_ids) == G`, `kv_tokens_after == P + G`, with positive
timings. A differing `output_token_sha256` across runs of the same config is reported as a
determinism warning.

## Methodology

1. **Environment** (`environment.json`): repo commit and `git status --porcelain`, kernel,
   `/proc/driver/nvidia/version`, `nvidia_rs` srcversion / build-id note / module file SHA-256,
   CUDA toolkit and driver versions, llama.cpp commit, `git describe` and CMake build options,
   `nvidia-smi -L`, `topo -m`, `nvlink -s`, a per-GPU query of GPUs 2/3 (clocks, power limit,
   PCIe generation/width current and max, persistence, throttle reasons, VBIOS), CPU model, cores,
   governor (read only), RAM, Python, profiling tool availability.
2. **GPU identity** as described above.
3. **Model** shards, size, architecture, quantization, SHA-256.
4. **Prompt** written and hashed.
5. **Preflight**: one short `e2e` process per split mode (512 prompt / 8 generated tokens). A mode
   that fails is recorded as an invalid configuration with a stderr/log excerpt, and the run
   continues with the others. Known causes are classified from the output and never attributed to
   `nvidia_rs`: `device CUDA0 does not support split buffers` means the llama.cpp build has no CUDA
   row split (removed upstream in 74976e1ae, "CUDA: remove -sm row, refactor cuBLAS (#24216)");
   `environment.json` records `git merge-base --is-ancestor 74976e1ae HEAD` for the checkout.
   Other failures stay "undetermined".
6. **Clean matrix**: rounds `1..--reps`; odd rounds run the configs in order, even rounds reversed
   (ABC, CBA, ...). For each (round, config) one process per workload runs `--warmup` full e2e
   warmup runs (default 1) and then one measured run, so every measured number comes from a
   process that has loaded the model and run once. `--tensor-split auto` uses the ratio of
   nvidia-smi free memory of the two GPUs; the value used is recorded. nvidia-smi samples GPUs 2/3
   every `--telemetry-interval-ms` (1 s) into `gpu_telemetry.csv`, plus `nvidia-smi dmon -s t`
   PCIe rx/tx (`--no-dmon` to disable). Per-device model/KV/compute buffer sizes and offloaded layer
   counts are parsed from the llama.cpp log. Under tensor split llama.cpp reports one `Meta()`
   buffer spanning both GPUs, so there is no per-GPU split for that mode.
7. **llama-bench cross-check** (`--llama-bench`, default on; `--no-llama-bench`): for each valid
   config, upstream `llama-bench` from `<llama-cpp-dir>/build-sm75/bin` (or `--llama-bench-bin`)
   runs `-p <prompt> -n 0` and `-p 0 -n <gen> -d <prompt>`, each with `-r <reps>`, the same split,
   tensor split, flash attention, batch and ubatch, CUDA environment, lock and timeout. Raw JSON
   goes to `llama_bench/`; avg/stddev/samples go to `summary.json` and a harness-vs-llama-bench
   table goes to the report. llama-bench uses random tokens, not the tokenized prompt.
8. **Profiling pass** (`--profile`, default on), after the clean matrix, for the best config
   (highest median decode tok/s) or every valid one (`--profile-all`). None of these runs
   contribute to the headline numbers.
9. **Peer bench** (`--skip-peer` to skip) -> `peer_bandwidth.json`, with topology, NVLink status and
   PCIe link state, and a NVLink-vs-PCIe conclusion listing its evidence.
10. **Aggregation**: per config and workload median, mean, sample stdev, min, max, p95 (nearest
   rank, flagged `low-n` below 20 runs) and CV. The headline numbers are the medians of the best
   config. A host-side decode step-latency analysis pools the harness `decode_step_s` arrays of
   valid decode/e2e runs: median, p95, p99 and max per-token latency, the first step, and the number
   of steps longer than twice the median, per config and per run.
11. **Report**: `report.md` with an executive summary, hardware/software, results tables,
    per-GPU utilization/VRAM charts with prefill/decode shading, profiling findings, ranked
    recommendations (each labeled Measured or Hypothesis) and limitations. Missing data is `null`
    with a reason; no number is invented. The bottleneck text reads per-GPU decode utilization by
    split mode: under layer split the GPUs run one after the other for each token, so their
    utilizations add (45% + 51% ≈ 96% means the pair is almost always busy); under tensor split they
    run concurrently and each is compared with 100%. No effective-bandwidth figure is given because
    the bytes read per token are not measured; memory-controller utilization is reported.

### Batch defaults (measured prefill sweep)

`--batch-size 4096 --ubatch-size 2048` are the defaults because of this sweep: `llama-bench -sm layer
-ts 1/1 -fa on -p 32768 -n 0 -r 2` on physical GPUs 2,3, llama.cpp e922afc6e, Qwen4-35B-A3B
UD-Q4_K_M, nvidia_rs, 2026-12-18. Values are prefill tok/s:

| batch \ ubatch | 512 | 1024 | 2048 | 4096 | 8192 |
|---|---:|---:|---:|---:|---:|
| 2048 | 3124.5 | 3453.4 | 3755.6 | | |
| 4096 | 3031.9 | 3519.1 | 3818.3 | 3702.8 | 3666.1 |
| 8192 | | | | 3729.6 | 3500.3 |

Decode does not depend on these settings, because each decode step is a single token. The full
matrix confirmed the change: layer-split prefill went from a median of 3045.7 tok/s at 2048/512 to
3848.5 tok/s at 4096/2048 (run `20261218T234324Z-ae74738d` vs `20261219T003638Z-ae74738d`).
Re-sweep for a different model or llama.cpp version.

## Profiling options and overhead

| option | what | overhead |
|---|---|---|
| CPU sampler (always in `--profile`) | pidstat per thread, mpstat, `perf stat` if allowed, 100 ms GPU telemetry (`--profile-telemetry-interval-ms`) | low (sampling processes on other cores) |
| strace (if installed) | `strace -f -c -w` syscall time and ioctl counts | high: every syscall traps; timings in this run are not representative |
| `--nsys` (default on if installed) | CUDA API/kernel timeline, per-device busy/idle, gap histogram | moderate; large report files |
| `--driver-ftrace` (opt-in, needs `sudo -n`) | ftrace function profiler on `nvidia_rs` RMAPI/UVM ioctl, fault, mmap, DMA map/sync, GSP queue and lock functions (union with the probe plan, only those in `available_filter_functions`; override with `--driver-ftrace-symbols`) | moderate; changes kernel tracing state, restored afterwards |

strace counts: `futex`/`poll` seconds are blocked wall time summed over threads, not CPU cost.
The report highlights `sched_yield` (CUDA spin-wait in synchronize), `madvise` and `ioctl` counts.

nsys currently fails under `nvidia_rs` for any CUDA program: the log shows `Time conversion from GPU
UUID ... is not supported from CTA`, nsys still exits 0 and writes no report. `profiling.run_nsys`
returns `status: "failed"` with that line, and the report records it as a measured finding (root
cause undetermined) and uses the host-side step latency instead.

The ftrace function profiler is system-wide and has no phases. During its run the orchestrator
starts no nvidia-smi telemetry and no compute-apps polling, because both issue RMAPI ioctls. The
report groups the functions into RMAPI ioctl latency, GSP RPC queue, UVM faults, DMA mapping/sync
and lock contention. A traced category with no hits is reported as "not on the hot path in this
run (measured 0 hits)".
| driver counters | read-only snapshot of `/proc/driver/nvidia`, module parameters, fault counters before and after | none |

## Artifact layout

`artifacts/llama_turing_2gpu/<run-id>/` (`<run-id>` = UTC timestamp + git short sha by default; an
existing directory is never overwritten):

| file | contents |
|---|---|
| `environment.json` | phase 1 discovery |
| `configuration.json` | resolved options, tensor split actually used, GPU mapping |
| `commands.json` | exact argv and environment overrides of every subprocess, with timing, health check and lock wait |
| `raw_results.json` | every harness record: all events (warmups included), process status, llama log parse, invalid runs |
| `summary.json` | statistics per config and workload, best config, headline medians, warnings, invalid runs |
| `report.md` | the human report |
| `gpu_telemetry.csv`, `gpu_telemetry_pcie_dmon.txt` | clean-matrix telemetry |
| `gpu<N>_utilization_vram.png` | charts per physical GPU |
| `peer_bandwidth.json` | peer bench output and interconnect conclusion (the report condenses it to a size x mode/direction table) |
| `llama_bench/` | llama-bench raw JSON and stderr per config and test |
| `cpu_profile.txt`, `driver_profile.txt`, `profile/` | profiling results and raw files |
| `prompt.txt`, `logs/`, `benchmark.log` | prompt, per-process llama.cpp logs and stderr, orchestrator log |

## Limitations

- No comparison with the stock 580 driver: `nvidia_rs` drives all four GPUs and switching would
  require unloading it, which this tool never does.
- Five rounds give low-n p95 values.
- nvidia-smi sampling cannot see sub-interval gaps; use the nsys results for those.
- nvidia-smi utilization, memory and PCIe fields are what `nvidia_rs` reports; they are not
  independently checked against the stock driver.
- Profiling runs perturb timing and are reported separately from the clean matrix.
