# llama.cpp two-GPU (physical 2,3) benchmark — run 20261219T161026Z-750b78e4

## Executive summary

- Best configuration: **layer** (highest median decode_tokens_per_second among configs with >=1 valid measured run) [Measured]
- prefill_tokens_per_second: **3914.11** (CV 0.025) [Measured, median]
- decode_tokens_per_second: **80.01** (CV 0.007) [Measured, median]
- e2e_tokens_per_second: **2243.85** (CV 0.008) [Measured, median]
- generation_tokens_per_second: **34.52** (CV 0.008) [Measured, median]
- Main bottleneck: Under layer split the two GPUs run one after the other for each token, so their decode utilizations add: GPU2 46% + GPU3 51% = 97% [Measured utilization; additive reading is a Hypothesis from how layer split schedules work]. The pair is busy almost all of each token's time; host, synchronization and GPU-to-GPU hand-off gaps are small, so decode is limited by the GPUs executing each layer in turn [Hypothesis]. Memory-controller utilization during decode: GPU2 25%, GPU3 31% at 80.01 tok/s [Measured]. An effective-bandwidth figure is not given: the bytes read per token of this MoE (active experts only) were not measured.

## Hardware and software

- GPU mapping: physical [2, 3] -> CUDA [0, 1] (CUDA_DEVICE_ORDER=PCI_BUS_ID, CUDA_VISIBLE_DEVICES=2,3), bus ids ['0000:67:00.0', '0000:68:00.0']
- Driver: NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  580.196.07  Release Build  (nvdriver clean-room Rust)
- nvidia_rs srcversion: 8836252EDA3DA9E06D6A82C
- CUDA driver 13.0, toolkit 13.4
- llama.cpp: b13487-9-ge922afc6e (e922afc6eaafefa3aafe1ef5a806643171b46841)
- Kernel 6.8.0-155-generic; CPU Intel(R) Xeon(R) W-2295 CPU @ 3.00GHz, governor ['powersave']; repo 750b78e4e5b408a0005df8dd1354ab7d2d9c45cf
- Model: /home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf (2 shard(s), 32.77 GiB, arch qwen4exp, quant UD-Q4_K_M, experts 8/256); sha256 e726deb276e49404…, 419b93856e79a6f2…
- GPU 2 Quadro RTX 8000 00000000:67:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01
- GPU 3 Quadro RTX 8000 00000000:68:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01

Workload: 32768 prompt tokens + 512 generated (ctx 33280, batch 4096/2048, flash-attn on, seed 42, warmup 1 per process, 5 round-robin rounds). Prompt token sha256 `6fb439d87ccd6866d41aa9219991fbcd34dccf1bf2dd888bb5bdd89f8d28e7f8`.

## Results

| config | preflight | valid/measured | prefill tok/s | decode tok/s | e2e tok/s | generation tok/s | decode CV | deterministic |
|---|---|---|---|---|---|---|---|---|
| layer | ok | 15/15 | 3914.11 | 80.01 | 2243.85 | 34.52 | 0.007 | True |
| row | unsupported (llama.cpp) | 0/0 | n/a | n/a | n/a | n/a | n/a | None |
| tensor | ok | 15/15 | 3186.78 | 79.47 | 2001.78 | 30.80 | 0.006 | True |

Medians of valid measured runs; p95 uses nearest rank and is flagged low-n below 20 runs.

### layer individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 4123.59 |
| prefill | 2 | prefill_tokens_per_second | 3948.96 |
| prefill | 3 | prefill_tokens_per_second | 3914.11 |
| prefill | 4 | prefill_tokens_per_second | 3883.97 |
| prefill | 5 | prefill_tokens_per_second | 3886.45 |
| prefill | stats | prefill_tokens_per_second | median 3914.11, mean 3951.41, stdev 99.76, min 3883.97, max 4123.59, p95 4123.59 (low-n) |
| decode | 1 | decode_tokens_per_second | 81.17 |
| decode | 2 | decode_tokens_per_second | 80.04 |
| decode | 3 | decode_tokens_per_second | 80.01 |
| decode | 4 | decode_tokens_per_second | 79.90 |
| decode | 5 | decode_tokens_per_second | 79.99 |
| decode | stats | decode_tokens_per_second | median 80.01, mean 80.22, stdev 0.53, min 79.90, max 81.17, p95 81.17 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 2278.53 |
| e2e | 2 | e2e_tokens_per_second | 2260.37 |
| e2e | 3 | e2e_tokens_per_second | 2240.62 |
| e2e | 4 | e2e_tokens_per_second | 2243.85 |
| e2e | 5 | e2e_tokens_per_second | 2232.79 |
| e2e | stats | e2e_tokens_per_second | median 2243.85, mean 2251.23, stdev 18.28, min 2232.79, max 2278.53, p95 2278.53 (low-n) |

Per-device buffers (MiB, from the llama.cpp log): CUDA0: model 11157, KV 406, RS 36, compute 746; CUDA1: model 10500, KV 406, RS 27, compute 2473; CPU_Mapped: model 11320; CUDA_Host: output 1, compute 326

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
| prefill | 1 | prefill_tokens_per_second | 3320.86 |
| prefill | 2 | prefill_tokens_per_second | 3256.81 |
| prefill | 3 | prefill_tokens_per_second | 3183.13 |
| prefill | 4 | prefill_tokens_per_second | 3183.59 |
| prefill | 5 | prefill_tokens_per_second | 3186.78 |
| prefill | stats | prefill_tokens_per_second | median 3186.78, mean 3226.24, stdev 61.49, min 3183.13, max 3320.86, p95 3320.86 (low-n) |
| decode | 1 | decode_tokens_per_second | 80.27 |
| decode | 2 | decode_tokens_per_second | 79.93 |
| decode | 3 | decode_tokens_per_second | 79.44 |
| decode | 4 | decode_tokens_per_second | 79.01 |
| decode | 5 | decode_tokens_per_second | 79.47 |
| decode | stats | decode_tokens_per_second | median 79.47, mean 79.62, stdev 0.49, min 79.01, max 80.27, p95 80.27 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 2024.78 |
| e2e | 2 | e2e_tokens_per_second | 2019.44 |
| e2e | 3 | e2e_tokens_per_second | 2001.78 |
| e2e | 4 | e2e_tokens_per_second | 1996.50 |
| e2e | 5 | e2e_tokens_per_second | 1980.46 |
| e2e | stats | e2e_tokens_per_second | median 2001.78, mean 2004.59, stdev 17.91, min 1980.46, max 2024.78, p95 2024.78 (low-n) |

`Meta()` is llama.cpp's tensor-split meta buffer spanning both GPUs; the log gives no per-GPU split.

Per-device buffers (MiB, from the llama.cpp log): CPU_Mapped: model 11320; Meta(): model 16045, KV 650, RS 34, compute 2084; CUDA_Host: output 1, compute 129

## Per-GPU utilization and VRAM

![physical GPU 2](gpu2_utilization_vram.png)
![physical GPU 3](gpu3_utilization_vram.png)

| GPU / config / phase | samples | mean util % | mean mem util % | max VRAM MiB | mean power W | mean SM MHz |
|---|---|---|---|---|---|---|
| gpu2/layer/decode | 64 | 45.8 | 25.1 | 12621 | 179.0 | 1801 |
| gpu2/layer/prefill | 123 | 79.4 | 38.5 | 12621 | 227.4 | 1606 |
| gpu2/load/warmup/other | 626 | 65.0 | 28.6 | 19385 | 186.2 | 1712 |
| gpu2/tensor/decode | 65 | 91.7 | 39.6 | 19385 | 205.6 | 1757 |
| gpu2/tensor/prefill | 147 | 96.1 | 48.0 | 19385 | 226.4 | 1554 |
| gpu3/layer/decode | 64 | 50.8 | 31.1 | 13655 | 172.3 | 1732 |
| gpu3/layer/prefill | 123 | 69.5 | 33.7 | 13655 | 196.3 | 1607 |
| gpu3/load/warmup/other | 626 | 60.2 | 23.9 | 13655 | 163.1 | 1658 |
| gpu3/tensor/decode | 65 | 92.8 | 30.4 | 9245 | 169.9 | 1699 |
| gpu3/tensor/prefill | 147 | 96.1 | 36.2 | 9245 | 187.6 | 1556 |

## Decode step latency (host side, from the harness decode_step_s)

| config | runs | median ms | p95 ms | p99 ms | max ms | first step ms (median) | steps > 2x median |
|---|---|---|---|---|---|---|---|
| layer | 10 | 12.415 | 12.645 | 13.250 | 17.946 | 17.350 | 0 of 5120 |
| tensor | 10 | 12.258 | 12.495 | 13.487 | 55.168 | 45.477 | 40 of 5120 |

Pooled over valid measured decode and e2e runs; each step is one llama_decode + llama_synchronize of a single token plus sampling, timed on the host [Measured].

## Cross-check with llama-bench

Not run: --no-llama-bench

## Profiling findings

Profiling pass not run: disabled or run aborted

## Interconnect (peer bench)

- Conclusion: **NVLink** [Measured]
  - nvidia-smi topo -m GPU2<->GPU3: NV2
  - nvidia-smi nvlink -s active links per GPU: [2, 2]
  - cudaDeviceCanAccessPeer: {'0->1': True, '1->0': True}
  - max measured peer copy: 47.13 GB/s
  - max non-peer copy per mode: peer_disabled 7.52 GB/s, staged_host 4.14 GB/s

| size | peer 0->1 | peer 1->0 | peer bidir | peer_disabled 0->1 | peer_disabled 1->0 | staged_host 0->1 | staged_host 1->0 |
|---|---|---|---|---|---|---|---|
| 4 B latency (median) | 2.85 us | 2.85 us |  |  |  | 17.20 us |  |
| 64 KiB | 16.25 GB/s | 15.94 GB/s | 9.36 GB/s | 1.42 GB/s | 1.52 GB/s | 1.89 GB/s | 1.91 GB/s |
| 1 MiB | 42.17 GB/s | 42.31 GB/s | 60.27 GB/s | 3.67 GB/s | 3.67 GB/s | 3.82 GB/s | 3.82 GB/s |
| 16 MiB | 46.78 GB/s | 46.77 GB/s | 90.85 GB/s | 6.97 GB/s | 7.03 GB/s | 4.14 GB/s | 4.08 GB/s |
| 256 MiB | 47.11 GB/s | 47.11 GB/s | 94.01 GB/s | 7.40 GB/s | 7.45 GB/s | 4.08 GB/s | 4.06 GB/s |
| 1 GiB | 47.13 GB/s | 47.13 GB/s | 94.22 GB/s | 7.50 GB/s | 7.52 GB/s | 4.07 GB/s | 4.06 GB/s |

Full results in peer_bandwidth.json.

## Recommendations (ranked)

| # | recommendation | decode impact | prefill impact | evidence | complexity | correctness risk | label |
|---|---|---|---|---|---|---|---|
| 1 | Keep -ub 2048; larger micro-batches did not raise prefill in the documented sweep | none expected | none (4096/8192 measured equal or lower) | this run used ubatch 2048, batch 4096; sweep results in docs/LLAMA_TURING_2GPU_BENCH.md | low | low | Measured (sweep, other run) |
| 2 | Compare against the stock 580 driver on the same GPUs | n/a | n/a | not performed: nvidia_rs drives all GPUs (see Limitations) | high (driver swap) | high | Hypothesis |

## Limitations

- No stock-driver comparison: the active kernel driver is nvidia_rs for all GPUs; switching would require unloading it, which this tool never attempts.
- Only physical GPUs 2,3 are used; GPUs 0 and 1 are never touched.
- 5 rounds per config: p95 values are low-n estimates.
- Telemetry comes from nvidia-smi sampling (1 s clean, 100 ms profiling); short gaps are invisible to it.
- nvidia-smi utilization/memory fields are reported by nvidia_rs and are not independently verified against stock.
- Profiling runs (strace/nsys/ftrace) perturb timing and are never used for the headline numbers.
