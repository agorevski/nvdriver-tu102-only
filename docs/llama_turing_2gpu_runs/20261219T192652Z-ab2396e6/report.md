# llama.cpp two-GPU (physical 2,3) benchmark — run 20261219T192652Z-ab2396e6

## Executive summary

- Best configuration: **layer** (highest median decode_tokens_per_second among configs with >=1 valid measured run) [Measured]
- prefill_tokens_per_second: **3891.29** [Measured, median]
- decode_tokens_per_second: **80.48** [Measured, median]
- e2e_tokens_per_second: **2273.05** [Measured, median]
- generation_tokens_per_second: **34.97** [Measured, median]
- Main bottleneck: Under layer split the two GPUs run one after the other for each token, so their decode utilizations add: GPU2 47% + GPU3 48% = 96% [Measured utilization; additive reading is a Hypothesis from how layer split schedules work]. The pair is busy almost all of each token's time; host, synchronization and GPU-to-GPU hand-off gaps are small, so decode is limited by the GPUs executing each layer in turn [Hypothesis]. Memory-controller utilization during decode: GPU2 26%, GPU3 30% at 80.48 tok/s [Measured]. An effective-bandwidth figure is not given: the bytes read per token of this MoE (active experts only) were not measured.

## Hardware and software

- GPU mapping: physical [2, 3] -> CUDA [0, 1] (CUDA_DEVICE_ORDER=PCI_BUS_ID, CUDA_VISIBLE_DEVICES=2,3), bus ids ['0000:67:00.0', '0000:68:00.0']
- Driver: NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  580.196.07  Release Build  (nvdriver clean-room Rust)
- nvidia_rs srcversion: 7E299C5CA41D93B2899A814
- CUDA driver 13.0, toolkit 13.4
- llama.cpp: b13487-9-ge922afc6e (e922afc6eaafefa3aafe1ef5a806643171b46841)
- Kernel 6.8.0-155-generic; CPU Intel(R) Xeon(R) W-2295 CPU @ 3.00GHz, governor ['powersave']; repo ab2396e690762dac7ab3e003940f925637f6470a
- Model: /home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf (2 shard(s), 32.77 GiB, arch qwen4exp, quant UD-Q4_K_M, experts 8/256); sha256 e726deb276e49404…, 419b93856e79a6f2…
- GPU 2 Quadro RTX 8000 00000000:67:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01
- GPU 3 Quadro RTX 8000 00000000:68:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01

Workload: 32768 prompt tokens + 512 generated (ctx 33280, batch 4096/2048, flash-attn on, seed 42, warmup 1 per process, 1 round-robin rounds). Prompt token sha256 `9828fe2951754384a24e736bbe777ee213d156ac41dd0e6b3f0f6137bb92d879`.

## Results

| config | preflight | valid/measured | prefill tok/s | decode tok/s | e2e tok/s | generation tok/s | decode CV | deterministic |
|---|---|---|---|---|---|---|---|---|
| layer | ok | 3/3 | 3891.29 | 80.48 | 2273.05 | 34.97 | n/a | True |
| tensor | ok | 3/3 | 3253.38 | 80.28 | 1981.85 | 30.49 | n/a | True |

Medians of valid measured runs; p95 uses nearest rank and is flagged low-n below 20 runs.

### layer individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 3891.29 |
| prefill | stats | prefill_tokens_per_second | median 3891.29, mean 3891.29, stdev n/a, min 3891.29, max 3891.29, p95 3891.29 (low-n) |
| decode | 1 | decode_tokens_per_second | 80.48 |
| decode | stats | decode_tokens_per_second | median 80.48, mean 80.48, stdev n/a, min 80.48, max 80.48, p95 80.48 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 2273.05 |
| e2e | stats | e2e_tokens_per_second | median 2273.05, mean 2273.05, stdev n/a, min 2273.05, max 2273.05, p95 2273.05 (low-n) |

Per-device buffers (MiB, from the llama.cpp log): CUDA0: model 11157, KV 406, RS 36, compute 746; CUDA1: model 10500, KV 406, RS 27, compute 2473; CPU_Mapped: model 11320; CUDA_Host: output 1, compute 326

### tensor individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 3253.38 |
| prefill | stats | prefill_tokens_per_second | median 3253.38, mean 3253.38, stdev n/a, min 3253.38, max 3253.38, p95 3253.38 (low-n) |
| decode | 1 | decode_tokens_per_second | 80.28 |
| decode | stats | decode_tokens_per_second | median 80.28, mean 80.28, stdev n/a, min 80.28, max 80.28, p95 80.28 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 1981.85 |
| e2e | stats | e2e_tokens_per_second | median 1981.85, mean 1981.85, stdev n/a, min 1981.85, max 1981.85, p95 1981.85 (low-n) |

`Meta()` is llama.cpp's tensor-split meta buffer spanning both GPUs; the log gives no per-GPU split.

Per-device buffers (MiB, from the llama.cpp log): CPU_Mapped: model 11320; Meta(): model 16045, KV 650, RS 34, compute 2084; CUDA_Host: output 1, compute 129

## Per-GPU utilization and VRAM

![physical GPU 2](gpu2_utilization_vram.png)
![physical GPU 3](gpu3_utilization_vram.png)

| GPU / config / phase | samples | mean util % | mean mem util % | max VRAM MiB | mean power W | mean SM MHz |
|---|---|---|---|---|---|---|
| gpu2/layer/decode | 12 | 47.4 | 26.2 | 12621 | 181.9 | 1804 |
| gpu2/layer/prefill | 24 | 93.6 | 44.9 | 12621 | 192.7 | 1681 |
| gpu2/load/warmup/other | 127 | 65.7 | 28.8 | 19385 | 187.6 | 1719 |
| gpu2/tensor/decode | 13 | 92.3 | 39.9 | 19385 | 202.1 | 1762 |
| gpu2/tensor/prefill | 30 | 94.5 | 46.4 | 19385 | 222.2 | 1566 |
| gpu3/layer/decode | 12 | 48.4 | 30.4 | 13655 | 176.7 | 1768 |
| gpu3/layer/prefill | 24 | 39.8 | 19.7 | 13655 | 173.4 | 1661 |
| gpu3/load/warmup/other | 127 | 62.5 | 25.9 | 13655 | 158.0 | 1702 |
| gpu3/tensor/decode | 13 | 91.3 | 29.9 | 9245 | 175.3 | 1743 |
| gpu3/tensor/prefill | 30 | 95.2 | 35.2 | 9245 | 188.9 | 1566 |

## Decode step latency (host side, from the harness decode_step_s)

| config | runs | median ms | p95 ms | p99 ms | max ms | first step ms (median) | steps > 2x median |
|---|---|---|---|---|---|---|---|
| layer | 2 | 12.361 | 12.767 | 13.504 | 17.654 | 17.548 | 0 of 1024 |
| tensor | 2 | 12.173 | 12.408 | 13.580 | 54.785 | 46.820 | 9 of 1024 |

Pooled over valid measured decode and e2e runs; each step is one llama_decode + llama_synchronize of a single token plus sampling, timed on the host [Measured].

## Cross-check with llama-bench

| config | harness prefill tok/s (median) | llama-bench pp avg ± sd | harness decode tok/s (median) | llama-bench tg@depth avg ± sd |
|---|---|---|---|---|
| layer | 3891.29 | 3688.60 ± 0.00 | 80.48 | 82.36 ± 0.00 |
| tensor | 3253.38 | 3104.84 ± 0.00 | 80.28 | 81.80 ± 0.00 |

llama-bench uses random tokens, not the tokenized prompt; its tg test decodes at depth 32768 after an untimed prefill [Measured]. Raw JSON in llama_bench/.

## Profiling findings

Profiling pass not run: disabled or run aborted

## Interconnect (peer bench)

- Conclusion: **NVLink** [Measured]
  - nvidia-smi topo -m GPU2<->GPU3: NV2
  - nvidia-smi nvlink -s active links per GPU: [2, 2]
  - cudaDeviceCanAccessPeer: {'0->1': True, '1->0': True}
  - max measured peer copy: 47.13 GB/s
  - max non-peer copy per mode: peer_disabled 7.53 GB/s, staged_host 4.09 GB/s

| size | peer 0->1 | peer 1->0 | peer bidir | peer_disabled 0->1 | peer_disabled 1->0 | staged_host 0->1 | staged_host 1->0 |
|---|---|---|---|---|---|---|---|
| 4 B latency (median) | 2.85 us | 2.88 us |  |  |  | 9.31 us |  |
| 64 KiB | 16.13 GB/s | 16.38 GB/s | 9.33 GB/s | 1.43 GB/s | 1.50 GB/s | 1.89 GB/s | 1.92 GB/s |
| 1 MiB | 42.12 GB/s | 42.34 GB/s | 60.08 GB/s | 3.67 GB/s | 3.72 GB/s | 3.82 GB/s | 3.83 GB/s |
| 16 MiB | 46.77 GB/s | 46.77 GB/s | 90.88 GB/s | 6.95 GB/s | 7.03 GB/s | 4.08 GB/s | 4.04 GB/s |
| 256 MiB | 47.11 GB/s | 47.11 GB/s | 94.01 GB/s | 7.40 GB/s | 7.47 GB/s | 4.06 GB/s | 4.06 GB/s |
| 1 GiB | 47.13 GB/s | 47.13 GB/s | 94.21 GB/s | 7.49 GB/s | 7.53 GB/s | 4.06 GB/s | 4.06 GB/s |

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
