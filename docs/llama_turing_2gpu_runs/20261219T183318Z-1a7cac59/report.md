# llama.cpp two-GPU (physical 2,3) benchmark — run 20261219T183318Z-1a7cac59

## Executive summary

- Best configuration: **layer** (highest median decode_tokens_per_second among configs with >=1 valid measured run) [Measured]
- prefill_tokens_per_second: **3965.70** [Measured, median]
- decode_tokens_per_second: **80.71** [Measured, median]
- e2e_tokens_per_second: **2240.69** [Measured, median]
- generation_tokens_per_second: **34.47** [Measured, median]
- Main bottleneck: Under layer split the two GPUs run one after the other for each token, so their decode utilizations add: GPU2 47% + GPU3 48% = 96% [Measured utilization; additive reading is a Hypothesis from how layer split schedules work]. The pair is busy almost all of each token's time; host, synchronization and GPU-to-GPU hand-off gaps are small, so decode is limited by the GPUs executing each layer in turn [Hypothesis]. Memory-controller utilization during decode: GPU2 26%, GPU3 30% at 80.71 tok/s [Measured]. An effective-bandwidth figure is not given: the bytes read per token of this MoE (active experts only) were not measured.

## Hardware and software

- GPU mapping: physical [2, 3] -> CUDA [0, 1] (CUDA_DEVICE_ORDER=PCI_BUS_ID, CUDA_VISIBLE_DEVICES=2,3), bus ids ['0000:67:00.0', '0000:68:00.0']
- Driver: NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  580.196.07  Release Build  (nvdriver clean-room Rust)
- nvidia_rs srcversion: 773C76E0951C0D2EF53B187
- CUDA driver 13.0, toolkit 13.4
- llama.cpp: b13487-9-ge922afc6e (e922afc6eaafefa3aafe1ef5a806643171b46841)
- Kernel 6.8.0-155-generic; CPU Intel(R) Xeon(R) W-2295 CPU @ 3.00GHz, governor ['powersave']; repo 1a7cac59765b9091ca4d5731612910db9322b012
- Model: /home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf (2 shard(s), 32.77 GiB, arch qwen4exp, quant UD-Q4_K_M, experts 8/256); sha256 e726deb276e49404…, 419b93856e79a6f2…
- GPU 2 Quadro RTX 8000 00000000:67:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01
- GPU 3 Quadro RTX 8000 00000000:68:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01

Workload: 32768 prompt tokens + 512 generated (ctx 33280, batch 4096/2048, flash-attn on, seed 42, warmup 1 per process, 1 round-robin rounds). Prompt token sha256 `9828fe2951754384a24e736bbe777ee213d156ac41dd0e6b3f0f6137bb92d879`.

## Results

| config | preflight | valid/measured | prefill tok/s | decode tok/s | e2e tok/s | generation tok/s | decode CV | deterministic |
|---|---|---|---|---|---|---|---|---|
| layer | ok | 3/3 | 3965.70 | 80.71 | 2240.69 | 34.47 | n/a | True |
| tensor | ok | 3/3 | 3236.68 | 79.70 | 1998.68 | 30.75 | n/a | True |

Medians of valid measured runs; p95 uses nearest rank and is flagged low-n below 20 runs.

### layer individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 3965.70 |
| prefill | stats | prefill_tokens_per_second | median 3965.70, mean 3965.70, stdev n/a, min 3965.70, max 3965.70, p95 3965.70 (low-n) |
| decode | 1 | decode_tokens_per_second | 80.71 |
| decode | stats | decode_tokens_per_second | median 80.71, mean 80.71, stdev n/a, min 80.71, max 80.71, p95 80.71 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 2240.69 |
| e2e | stats | e2e_tokens_per_second | median 2240.69, mean 2240.69, stdev n/a, min 2240.69, max 2240.69, p95 2240.69 (low-n) |

Per-device buffers (MiB, from the llama.cpp log): CUDA0: model 11157, KV 406, RS 36, compute 746; CUDA1: model 10500, KV 406, RS 27, compute 2473; CPU_Mapped: model 11320; CUDA_Host: output 1, compute 326

### tensor individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 3236.68 |
| prefill | stats | prefill_tokens_per_second | median 3236.68, mean 3236.68, stdev n/a, min 3236.68, max 3236.68, p95 3236.68 (low-n) |
| decode | 1 | decode_tokens_per_second | 79.70 |
| decode | stats | decode_tokens_per_second | median 79.70, mean 79.70, stdev n/a, min 79.70, max 79.70, p95 79.70 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 1998.68 |
| e2e | stats | e2e_tokens_per_second | median 1998.68, mean 1998.68, stdev n/a, min 1998.68, max 1998.68, p95 1998.68 (low-n) |

`Meta()` is llama.cpp's tensor-split meta buffer spanning both GPUs; the log gives no per-GPU split.

Per-device buffers (MiB, from the llama.cpp log): CPU_Mapped: model 11320; Meta(): model 16045, KV 650, RS 34, compute 2084; CUDA_Host: output 1, compute 129

## Per-GPU utilization and VRAM

![physical GPU 2](gpu2_utilization_vram.png)
![physical GPU 3](gpu3_utilization_vram.png)

| GPU / config / phase | samples | mean util % | mean mem util % | max VRAM MiB | mean power W | mean SM MHz |
|---|---|---|---|---|---|---|
| gpu2/layer/decode | 12 | 47.4 | 26.2 | 12621 | 185.6 | 1811 |
| gpu2/layer/prefill | 25 | 78.9 | 37.4 | 12621 | 210.9 | 1617 |
| gpu2/load/warmup/other | 125 | 65.3 | 28.4 | 19383 | 185.6 | 1720 |
| gpu2/tensor/decode | 13 | 91.7 | 39.2 | 19385 | 206.8 | 1769 |
| gpu2/tensor/prefill | 30 | 95.8 | 48.7 | 19385 | 228.5 | 1552 |
| gpu3/layer/decode | 12 | 48.5 | 30.4 | 13655 | 175.1 | 1770 |
| gpu3/layer/prefill | 25 | 51.4 | 26.1 | 13655 | 217.2 | 1637 |
| gpu3/load/warmup/other | 125 | 61.7 | 24.9 | 13655 | 165.6 | 1686 |
| gpu3/tensor/decode | 13 | 91.3 | 30.0 | 9245 | 168.5 | 1705 |
| gpu3/tensor/prefill | 30 | 95.9 | 36.4 | 9245 | 195.1 | 1538 |

## Decode step latency (host side, from the harness decode_step_s)

| config | runs | median ms | p95 ms | p99 ms | max ms | first step ms (median) | steps > 2x median |
|---|---|---|---|---|---|---|---|
| layer | 2 | 12.344 | 12.530 | 12.875 | 17.832 | 17.660 | 0 of 1024 |
| tensor | 2 | 12.247 | 12.484 | 13.447 | 58.839 | 46.679 | 10 of 1024 |

Pooled over valid measured decode and e2e runs; each step is one llama_decode + llama_synchronize of a single token plus sampling, timed on the host [Measured].

## Cross-check with llama-bench

| config | harness prefill tok/s (median) | llama-bench pp avg ± sd | harness decode tok/s (median) | llama-bench tg@depth avg ± sd |
|---|---|---|---|---|
| layer | 3965.70 | 3713.71 ± 0.00 | 80.71 | 82.30 ± 0.00 |
| tensor | 3236.68 | 3172.48 ± 0.00 | 79.70 | 81.77 ± 0.00 |

llama-bench uses random tokens, not the tokenized prompt; its tg test decodes at depth 32768 after an untimed prefill [Measured]. Raw JSON in llama_bench/.

## Profiling findings

Profiling pass not run: disabled or run aborted

## Interconnect (peer bench)

- Conclusion: **NVLink** [Measured]
  - nvidia-smi topo -m GPU2<->GPU3: NV2
  - nvidia-smi nvlink -s active links per GPU: [2, 2]
  - cudaDeviceCanAccessPeer: {'0->1': True, '1->0': True}
  - max measured peer copy: 47.13 GB/s
  - max non-peer copy per mode: peer_disabled 7.52 GB/s, staged_host 4.09 GB/s

| size | peer 0->1 | peer 1->0 | peer bidir | peer_disabled 0->1 | peer_disabled 1->0 | staged_host 0->1 | staged_host 1->0 |
|---|---|---|---|---|---|---|---|
| 4 B latency (median) | 2.88 us | 2.82 us |  |  |  | 9.92 us |  |
| 64 KiB | 16 GB/s | 16.38 GB/s | 9.26 GB/s | 1.43 GB/s | 1.50 GB/s | 1.87 GB/s | 1.91 GB/s |
| 1 MiB | 42.09 GB/s | 42.28 GB/s | 60.16 GB/s | 3.66 GB/s | 3.71 GB/s | 3.84 GB/s | 3.82 GB/s |
| 16 MiB | 46.77 GB/s | 46.77 GB/s | 90.89 GB/s | 7.00 GB/s | 7.02 GB/s | 4.07 GB/s | 4.05 GB/s |
| 256 MiB | 47.11 GB/s | 47.11 GB/s | 94.00 GB/s | 7.41 GB/s | 7.46 GB/s | 4.06 GB/s | 4.06 GB/s |
| 1 GiB | 47.13 GB/s | 47.13 GB/s | 94.21 GB/s | 7.50 GB/s | 7.52 GB/s | 4.05 GB/s | 4.05 GB/s |

Full results in peer_bandwidth.json.

## Recommendations (ranked)

| # | recommendation | decode impact | prefill impact | evidence | complexity | correctness risk | label |
|---|---|---|---|---|---|---|---|
| 1 | Keep -ub 2048; larger micro-batches did not raise prefill in the documented sweep | none expected | none (4096/8192 measured equal or lower) | this run used ubatch 2048, batch 4096; sweep results in docs/LLAMA_TURING_2GPU_BENCH.md | low | low | Measured (sweep, other run) |
| 2 | Compare against the stock 580 driver on the same GPUs | n/a | n/a | not performed: nvidia_rs drives all GPUs (see Limitations) | high (driver swap) | high | Hypothesis |

## Limitations

- No stock-driver comparison: the active kernel driver is nvidia_rs for all GPUs; switching would require unloading it, which this tool never attempts.
- Only physical GPUs 2,3 are used; GPUs 0 and 1 are never touched.
- 1 rounds per config: p95 values are low-n estimates.
- Telemetry comes from nvidia-smi sampling (1 s clean, 100 ms profiling); short gaps are invisible to it.
- nvidia-smi utilization/memory fields are reported by nvidia_rs and are not independently verified against stock.
- Profiling runs (strace/nsys/ftrace) perturb timing and are never used for the headline numbers.
