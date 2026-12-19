# llama.cpp two-GPU (physical 2,3) benchmark — run 20261219T003638Z-ae74738d

## Executive summary

- Best configuration: **layer** (highest median decode_tokens_per_second among configs with >=1 valid measured run) [Measured]
- prefill_tokens_per_second: **3848.45** (CV 0.035) [Measured, median]
- decode_tokens_per_second: **79.59** (CV 0.005) [Measured, median]
- e2e_tokens_per_second: **2226.64** (CV 0.010) [Measured, median]
- generation_tokens_per_second: **34.26** (CV 0.010) [Measured, median]
- Main bottleneck: Under layer split the two GPUs run one after the other for each token, so their decode utilizations add: GPU2 43% + GPU3 52% = 95% [Measured utilization; additive reading is a Hypothesis from how layer split schedules work]. The pair is busy almost all of each token's time; host, synchronization and GPU-to-GPU hand-off gaps are small, so decode is limited by the GPUs executing each layer in turn [Hypothesis]. Memory-controller utilization during decode: GPU2 24%, GPU3 31% at 79.59 tok/s [Measured]. An effective-bandwidth figure is not given: the bytes read per token of this MoE (active experts only) were not measured.

## Hardware and software

- GPU mapping: physical [2, 3] -> CUDA [0, 1] (CUDA_DEVICE_ORDER=PCI_BUS_ID, CUDA_VISIBLE_DEVICES=2,3), bus ids ['0000:67:00.0', '0000:68:00.0']
- Driver: NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  580.196.07  Release Build  (nvdriver clean-room Rust)
- nvidia_rs srcversion: B725C87DC161C3432906719
- CUDA driver 13.0, toolkit 13.4
- llama.cpp: b13487-9-ge922afc6e (e922afc6eaafefa3aafe1ef5a806643171b46841)
- Kernel 6.8.0-155-generic; CPU Intel(R) Xeon(R) W-2295 CPU @ 3.00GHz, governor ['powersave']; repo ae74738d0ce26e97f09a1689f59c9d053fa20e43
- Model: /home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf (2 shard(s), 32.77 GiB, arch qwen4exp, quant UD-Q4_K_M, experts 8/256); sha256 e726deb276e49404…, 419b93856e79a6f2…
- GPU 2 Quadro RTX 8000 00000000:67:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01
- GPU 3 Quadro RTX 8000 00000000:68:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01

Workload: 32768 prompt tokens + 512 generated (ctx 33280, batch 4096/2048, flash-attn on, seed 42, warmup 1 per process, 5 round-robin rounds). Prompt token sha256 `6fb439d87ccd6866d41aa9219991fbcd34dccf1bf2dd888bb5bdd89f8d28e7f8`.

## Results

| config | preflight | valid/measured | prefill tok/s | decode tok/s | e2e tok/s | generation tok/s | decode CV | deterministic |
|---|---|---|---|---|---|---|---|---|
| layer | ok | 15/15 | 3848.45 | 79.59 | 2226.64 | 34.26 | 0.005 | True |
| row | unsupported (llama.cpp) | 0/0 | n/a | n/a | n/a | n/a | n/a | None |
| tensor | ok | 15/15 | 2602.07 | 73.36 | 1701.76 | 26.18 | 0.006 | True |

Medians of valid measured runs; p95 uses nearest rank and is flagged low-n below 20 runs.

### layer individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 4133.33 |
| prefill | 2 | prefill_tokens_per_second | 3795.84 |
| prefill | 3 | prefill_tokens_per_second | 3848.45 |
| prefill | 4 | prefill_tokens_per_second | 3887.33 |
| prefill | 5 | prefill_tokens_per_second | 3824.51 |
| prefill | stats | prefill_tokens_per_second | median 3848.45, mean 3897.89, stdev 135.82, min 3795.84, max 4133.33, p95 4133.33 (low-n) |
| decode | 1 | decode_tokens_per_second | 80.36 |
| decode | 2 | decode_tokens_per_second | 79.25 |
| decode | 3 | decode_tokens_per_second | 79.53 |
| decode | 4 | decode_tokens_per_second | 79.72 |
| decode | 5 | decode_tokens_per_second | 79.59 |
| decode | stats | decode_tokens_per_second | median 79.59, mean 79.69, stdev 0.41, min 79.25, max 80.36, p95 80.36 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 2276.67 |
| e2e | 2 | e2e_tokens_per_second | 2228.82 |
| e2e | 3 | e2e_tokens_per_second | 2226.64 |
| e2e | 4 | e2e_tokens_per_second | 2225.10 |
| e2e | 5 | e2e_tokens_per_second | 2223.49 |
| e2e | stats | e2e_tokens_per_second | median 2226.64, mean 2236.15, stdev 22.74, min 2223.49, max 2276.67, p95 2276.67 (low-n) |

Per-device buffers (MiB, from the llama.cpp log): CUDA0: model 10645, KV 406, RS 34, compute 746; CUDA1: model 11013, KV 406, RS 29, compute 2473; CPU_Mapped: model 11320; CUDA_Host: output 1, compute 326

### row: preflight failed

Classification: **unsupported by llama.cpp build: CUDA row split removed upstream (74976e1ae)** [Measured]; evidence: `llama_model_load: error loading model: device CUDA0 does not support split buffers`
`git -C /home/algore/GIT/llama.cpp-latest merge-base --is-ancestor 74976e1ae HEAD` -> is_ancestor = True

```
exit code 1
error event at model_load: llama_model_load_from_file failed: /home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf
no prompt event
0 measured run event(s), expected 1
print_info: FIM PRE token         = 248060 '<|fim_prefix|>'
print_info: FIM SUF token         = 248062 '<|fim_suffix|>'
print_info: FIM MID token         = 248061 '<|fim_middle|>'
print_info: FIM PAD token         = 248063 '<|fim_pad|>'
print_info: FIM REP token         = 248064 '<|repo_name|>'
print_info: FIM SEP token         = 248065 '<|file_sep|>'
print_info: EOG token             = 248044 '<|endoftext|>'
print_info: EOG token             = 248046 '<|im_end|>'
print_info: EOG token             = 248063 '<|fim_pad|>'
print_info: EOG token             = 248064 '<|repo_name|>'
print_info: EOG token             = 248065 '<|file_sep|>'
print_info: max token length      = 256
load_tensors: loading model tensors, this can take a while... (load_mode = mmap)
llama_model_load: error loading model: device CUDA0 does not support split buffers
llama_model_load_from_file_impl: failed to load model
```

### tensor individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 2659.49 |
| prefill | 2 | prefill_tokens_per_second | 2619.72 |
| prefill | 3 | prefill_tokens_per_second | 2597.43 |
| prefill | 4 | prefill_tokens_per_second | 2602.07 |
| prefill | 5 | prefill_tokens_per_second | 2600.99 |
| prefill | stats | prefill_tokens_per_second | median 2602.07, mean 2615.94, stdev 25.84, min 2597.43, max 2659.49, p95 2659.49 (low-n) |
| decode | 1 | decode_tokens_per_second | 74.40 |
| decode | 2 | decode_tokens_per_second | 73.29 |
| decode | 3 | decode_tokens_per_second | 73.36 |
| decode | 4 | decode_tokens_per_second | 73.48 |
| decode | 5 | decode_tokens_per_second | 73.35 |
| decode | stats | decode_tokens_per_second | median 73.36, mean 73.58, stdev 0.47, min 73.29, max 74.40, p95 74.40 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 1719.64 |
| e2e | 2 | e2e_tokens_per_second | 1706.44 |
| e2e | 3 | e2e_tokens_per_second | 1700.64 |
| e2e | 4 | e2e_tokens_per_second | 1701.76 |
| e2e | 5 | e2e_tokens_per_second | 1697.92 |
| e2e | stats | e2e_tokens_per_second | median 1701.76, mean 1705.28, stdev 8.60, min 1697.92, max 1719.64, p95 1719.64 (low-n) |

`Meta()` is llama.cpp's tensor-split meta buffer spanning both GPUs; the log gives no per-GPU split.

Per-device buffers (MiB, from the llama.cpp log): CPU_Mapped: model 11320; Meta(): model 16045, KV 650, RS 34, compute 2084; CUDA_Host: output 1, compute 129

## Per-GPU utilization and VRAM

![physical GPU 2](gpu2_utilization_vram.png)
![physical GPU 3](gpu3_utilization_vram.png)

| GPU / config / phase | samples | mean util % | mean mem util % | max VRAM MiB | mean power W | mean SM MHz |
|---|---|---|---|---|---|---|
| gpu2/layer/decode | 67 | 43.3 | 23.7 | 12104 | 164.6 | 1784 |
| gpu2/layer/prefill | 119 | 74.2 | 35.4 | 12104 | 210.7 | 1528 |
| gpu2/load/warmup/other | 696 | 62.5 | 22.0 | 12104 | 163.8 | 1684 |
| gpu2/tensor/decode | 68 | 93.2 | 27.8 | 9184 | 168.3 | 1731 |
| gpu2/tensor/prefill | 183 | 97.3 | 28.9 | 9184 | 178.7 | 1626 |
| gpu3/layer/decode | 65 | 51.6 | 31.5 | 14168 | 162.8 | 1697 |
| gpu3/layer/prefill | 120 | 76.1 | 36.6 | 14168 | 210.1 | 1550 |
| gpu3/load/warmup/other | 697 | 65.4 | 26.9 | 19324 | 160.2 | 1648 |
| gpu3/tensor/decode | 69 | 91.7 | 36.2 | 19324 | 166.5 | 1626 |
| gpu3/tensor/prefill | 182 | 97.4 | 39.2 | 19324 | 182.3 | 1453 |

## Decode step latency (host side, from the harness decode_step_s)

| config | runs | median ms | p95 ms | p99 ms | max ms | first step ms (median) | steps > 2x median |
|---|---|---|---|---|---|---|---|
| layer | 10 | 12.494 | 12.801 | 13.604 | 25.864 | 17.696 | 1 of 5120 |
| tensor | 10 | 13.266 | 13.590 | 14.315 | 80.972 | 47.986 | 40 of 5120 |

Pooled over valid measured decode and e2e runs; each step is one llama_decode + llama_synchronize of a single token plus sampling, timed on the host [Measured].

## Cross-check with llama-bench

| config | harness prefill tok/s (median) | llama-bench pp avg ± sd | harness decode tok/s (median) | llama-bench tg@depth avg ± sd |
|---|---|---|---|---|
| layer | 3848.45 | 3784.63 ± 44.22 | 79.59 | 81.73 ± 0.13 |
| tensor | 2602.07 | 2575.30 ± 6.37 | 73.36 | 75.72 ± 0.13 |

llama-bench uses random tokens, not the tokenized prompt; its tg test decodes at depth 32768 after an untimed prefill [Measured]. Raw JSON in llama_bench/.

## Profiling findings

### layer

**CPU and syscalls**

- strace -f -c -w ran in its own profiling run; it slows every syscall, so its timings are not the clean numbers [Measured].
- Blocked time: futex 186.1 s, poll 91.7 s, rt_sigsuspend 46.3 s. These are wall-clock waits summed across all threads (idle worker/event threads), not CPU cost [Measured; interpretation from strace -w semantics].
- sched_yield: 970,907 calls (6.1 s); busiest thread (main) 69% usr + 30% sys = 99% of a core (pidstat) [Measured]. This is the CUDA runtime spin-waiting in synchronize between yields, which keeps the main thread at ~one full core with a large sys share [Hypothesis].
- madvise: 777,259 calls (5.0 s) - allocator churn in the host process (freeing/re-reserving pages per step) [Hypothesis; worth investigating].
- ioctl: 1,485 calls, 1.197 s total, 806 us/call (all driver entries: RMAPI + UVM) [Measured].
- All syscalls: 1,761,718 calls, 403 errors [Measured].

**GPU timeline (nsys)**

- nsys GPU activity tracing is unusable under nvidia_rs: `Time conversion from GPU UUID 853c4056-7a77-1117-4072-bc8d839ac066 is not supported from CTA` (nsys exits 0 and writes no report; this happens for any CUDA program) [Measured]. A time-correlation control exists in src/nvidia/kernel/gsp_route.rs:2797, so the root cause is undetermined [Hypothesis]. Idle-gap analysis therefore uses the host-side decode step latency above instead.

**Driver (ftrace function profiler)**

- whole-run counts (the function profiler has no phases); no nvidia-smi telemetry or compute-apps polling during the run; untraceable symbols are skipped; duration 35.30 s; skipped (not traceable): []. Time is inclusive wall time (includes sleeps) [Measured].

| category | functions (hits, avg inclusive time) |
|---|---|
| UVM faults | nv_rs_dyn_bar1_fault hits=91 avg=1.73 us total=0.16 ms |
| DMA mapping/sync | nv_rs_rmapi_dma_map_whole hits=36 avg=397.08 us total=14.29 ms; nv_rs_uvm_cpu_to_dma hits=2,048 avg=1.89 us total=3.88 ms; nv_rs_rmapi_dma_map_alloc hits=76 avg=2.95 us total=0.22 ms; nv_rs_rmapi_dma_map_unmap_hw hits=76 avg=1.48 us total=0.11 ms; nv_rs_dma_sync_range_cpu hits=80 avg=0.61 us total=0.05 ms; nv_rs_dma_sync_range hits=160 avg=0.27 us total=0.04 ms; nv_rs_dma_sync_range_dev hits=80 avg=0.51 us total=0.04 ms |
| lock contention | nv_rs_rmapi_lock_is_contended hits=72,825 avg=0.08 us total=5.56 ms; nv_rs_rmapi_node_lock hits=325 avg=0.17 us total=0.06 ms; nv_rs_rmapi_node_unlock hits=325 avg=0.13 us total=0.04 ms; nv_rs_fast_semsurf_lock_acquir hits=52 avg=0.18 us total=0.01 ms; nv_rs_fast_semsurf_lock_releas hits=52 avg=0.11 us total=0.01 ms |
| GSP RPC queue | not on the hot path in this run (measured 0 hits on nv_rs_gsp_queue_sync_read, nv_rs_gsp_queue_sync_write) |
| RMAPI ioctl latency | nv_rs_rmapi_ioctl hits=1,143 avg=301.61 us total=344.74 ms; nv_rs_uvm_ioctl hits=320 avg=145.93 us total=46.70 ms; nv_rs_rmapi_mmap hits=62 avg=76.83 us total=4.76 ms; nv_rs_uvm_mmap hits=2 avg=127.37 us total=0.25 ms |

**Memory bandwidth, PCIe, UVM, DMA**

- Memory-controller utilization per phase: table above and profile/layer/gpu_telemetry_profile.csv (100 ms) [Measured].
- UVM fault / DMA counters: driver_profile.txt lists what nvidia_rs exposes [Measured].

## Interconnect (peer bench)

- Conclusion: **PCIe** [Measured]
  - nvidia-smi topo -m GPU2<->GPU3: PIX
  - nvidia-smi nvlink -s active links per GPU: [0, 0]
  - cudaDeviceCanAccessPeer: {'0->1': False, '1->0': False}
  - no peer-mode copy result
  - max non-peer copy per mode: peer_disabled 7.53 GB/s, staged_host 4.06 GB/s, peer_disabled_async 7.51 GB/s

| size | peer_disabled 0->1 | peer_disabled 1->0 | peer_disabled_async 0->1 | peer_disabled_async 1->0 | peer_disabled_async bidir | staged_host 0->1 | staged_host 1->0 |
|---|---|---|---|---|---|---|---|
| 4 B latency (median) |  |  | 9.60 us | 17.25 us |  | 17.18 us |  |
| 64 KiB | 1.39 GB/s | 1.50 GB/s | 1.87 GB/s | 1.84 GB/s | 2.43 GB/s | 1.89 GB/s | 1.87 GB/s |
| 1 MiB | 3.70 GB/s | 3.71 GB/s | 3.81 GB/s | 3.84 GB/s | 4.70 GB/s | 3.81 GB/s | 3.86 GB/s |
| 16 MiB | 6.98 GB/s | 7.01 GB/s | 7.05 GB/s | 7.04 GB/s | 8.70 GB/s | 4.05 GB/s | 4.05 GB/s |
| 256 MiB | 7.41 GB/s | 7.46 GB/s | 7.44 GB/s | 7.41 GB/s | 9.32 GB/s | 4.06 GB/s | 4.06 GB/s |
| 1 GiB | 7.50 GB/s | 7.53 GB/s | 7.51 GB/s | 7.51 GB/s | 8.37 GB/s | 4.06 GB/s | 4.06 GB/s |

Full results in peer_bandwidth.json.

## Recommendations (ranked)

| # | recommendation | decode impact | prefill impact | evidence | complexity | correctness risk | label |
|---|---|---|---|---|---|---|---|
| 1 | Enable CUDA peer-to-peer (P2P) in nvidia_rs for GPUs on the same PCIe switch | low-medium (tensor split only) | medium (tensor split only) | cudaDeviceCanAccessPeer {'0->1': False, '1->0': False} (Measured); tensor vs layer: prefill -32%, decode -8% (Measured); P2P closing part of the gap is a Hypothesis | high | high (peer MMU/BAR1 mappings) | Measured (P2P off, split gap) / Hypothesis (gain) |
| 2 | Support nsys/CUPTI GPU time correlation in nvidia_rs | indirect (enables gap analysis) | indirect | nsys: Time conversion from GPU UUID 853c4056-7a77-1117-4072-bc8d839ac066 is not supported from CTA (Measured); a time-correlation control exists in src/nvidia/kernel/gsp_route.rs:2797, root cause undetermined (Hypothesis) | medium | low-medium | Measured (failure) / Hypothesis (cause) |
| 3 | Reduce host spin/sys time: try cudaDeviceScheduleBlockingSync (or yield policy) in the harness | low (may be negative: added wake-up latency) | none expected | 970,907 sched_yield calls; main thread 69% usr / 30% sys | low | low | Hypothesis |
| 4 | Investigate madvise churn in the host process (allocator returning/reserving pages) | unknown (likely low) | unknown | 777,259 madvise calls in one e2e run (Measured) | low | low | Hypothesis |
| 5 | Keep -ub 2048; larger micro-batches did not raise prefill in the documented sweep | none expected | none (4096/8192 measured equal or lower) | this run used ubatch 2048, batch 4096; sweep results in docs/LLAMA_TURING_2GPU_BENCH.md | low | low | Measured (sweep, other run) |
| 6 | Compare against the stock 580 driver on the same GPUs | n/a | n/a | not performed: nvidia_rs drives all GPUs (see Limitations) | high (driver swap) | high | Hypothesis |

## Limitations

- No stock-driver comparison: the active kernel driver is nvidia_rs for all GPUs; switching would require unloading it, which this tool never attempts.
- Only physical GPUs 2,3 are used; GPUs 0 and 1 are never touched.
- 5 rounds per config: p95 values are low-n estimates.
- Telemetry comes from nvidia-smi sampling (1 s clean, 100 ms profiling); short gaps are invisible to it.
- nvidia-smi utilization/memory fields are reported by nvidia_rs and are not independently verified against stock.
- Profiling runs (strace/nsys/ftrace) perturb timing and are never used for the headline numbers.
