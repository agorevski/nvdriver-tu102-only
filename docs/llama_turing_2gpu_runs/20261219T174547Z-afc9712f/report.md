# llama.cpp two-GPU (physical 2,3) benchmark — run 20261219T174547Z-afc9712f

## Executive summary

- Best configuration: **layer** (highest median decode_tokens_per_second among configs with >=1 valid measured run) [Measured]
- prefill_tokens_per_second: **4089.86** [Measured, median]
- decode_tokens_per_second: **80.82** [Measured, median]
- e2e_tokens_per_second: **2258.43** [Measured, median]
- generation_tokens_per_second: **34.75** [Measured, median]
- Main bottleneck: Under layer split the two GPUs run one after the other for each token, so their decode utilizations add: GPU2 48% + GPU3 48% = 96% [Measured utilization; additive reading is a Hypothesis from how layer split schedules work]. The pair is busy almost all of each token's time; host, synchronization and GPU-to-GPU hand-off gaps are small, so decode is limited by the GPUs executing each layer in turn [Hypothesis]. Memory-controller utilization during decode: GPU2 26%, GPU3 30% at 80.82 tok/s [Measured]. An effective-bandwidth figure is not given: the bytes read per token of this MoE (active experts only) were not measured.

## Hardware and software

- GPU mapping: physical [2, 3] -> CUDA [0, 1] (CUDA_DEVICE_ORDER=PCI_BUS_ID, CUDA_VISIBLE_DEVICES=2,3), bus ids ['0000:67:00.0', '0000:68:00.0']
- Driver: NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  580.196.07  Release Build  (nvdriver clean-room Rust)
- nvidia_rs srcversion: E8B1FC0CF479D0508285756
- CUDA driver 13.0, toolkit 13.4
- llama.cpp: b13487-9-ge922afc6e (e922afc6eaafefa3aafe1ef5a806643171b46841)
- Kernel 6.8.0-155-generic; CPU Intel(R) Xeon(R) W-2295 CPU @ 3.00GHz, governor ['powersave']; repo afc9712f439435aa12d1bd5228f1e72f6821ee6b
- Model: /home/algore/models/qwen4-35b-a3b-gguf/UD-Q4_K_M/Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf (2 shard(s), 32.77 GiB, arch qwen4exp, quant UD-Q4_K_M, experts 8/256); sha256 e726deb276e49404…, 419b93856e79a6f2…
- GPU 2 Quadro RTX 8000 00000000:67:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01
- GPU 3 Quadro RTX 8000 00000000:68:00.0: 49152 MiB, PCIe gen 1/3 x16/16, power limit 260.00 W, vbios 90.02.4A.00.01

Workload: 32768 prompt tokens + 512 generated (ctx 33280, batch 4096/2048, flash-attn on, seed 42, warmup 1 per process, 1 round-robin rounds). Prompt token sha256 `421efdaaa0e5bac13374fa71e6c2901fa87aed4eeb32a0864c7732a6a7fc6867`.

## Results

| config | preflight | valid/measured | prefill tok/s | decode tok/s | e2e tok/s | generation tok/s | decode CV | deterministic |
|---|---|---|---|---|---|---|---|---|
| layer | ok | 3/3 | 4089.86 | 80.82 | 2258.43 | 34.75 | n/a | True |
| row | unsupported (llama.cpp) | 0/0 | n/a | n/a | n/a | n/a | n/a | None |
| tensor | ok | 3/3 | 3282.52 | 79.89 | 2015.11 | 31.00 | n/a | True |

Medians of valid measured runs; p95 uses nearest rank and is flagged low-n below 20 runs.

### layer individual runs

| workload | round | metric | value |
|---|---|---|---|
| prefill | 1 | prefill_tokens_per_second | 4089.86 |
| prefill | stats | prefill_tokens_per_second | median 4089.86, mean 4089.86, stdev n/a, min 4089.86, max 4089.86, p95 4089.86 (low-n) |
| decode | 1 | decode_tokens_per_second | 80.82 |
| decode | stats | decode_tokens_per_second | median 80.82, mean 80.82, stdev n/a, min 80.82, max 80.82, p95 80.82 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 2258.43 |
| e2e | stats | e2e_tokens_per_second | median 2258.43, mean 2258.43, stdev n/a, min 2258.43, max 2258.43, p95 2258.43 (low-n) |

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
| prefill | 1 | prefill_tokens_per_second | 3282.52 |
| prefill | stats | prefill_tokens_per_second | median 3282.52, mean 3282.52, stdev n/a, min 3282.52, max 3282.52, p95 3282.52 (low-n) |
| decode | 1 | decode_tokens_per_second | 79.89 |
| decode | stats | decode_tokens_per_second | median 79.89, mean 79.89, stdev n/a, min 79.89, max 79.89, p95 79.89 (low-n) |
| e2e | 1 | e2e_tokens_per_second | 2015.11 |
| e2e | stats | e2e_tokens_per_second | median 2015.11, mean 2015.11, stdev n/a, min 2015.11, max 2015.11, p95 2015.11 (low-n) |

`Meta()` is llama.cpp's tensor-split meta buffer spanning both GPUs; the log gives no per-GPU split.

Per-device buffers (MiB, from the llama.cpp log): CPU_Mapped: model 11320; Meta(): model 16045, KV 650, RS 34, compute 2084; CUDA_Host: output 1, compute 129

## Per-GPU utilization and VRAM

![physical GPU 2](gpu2_utilization_vram.png)
![physical GPU 3](gpu3_utilization_vram.png)

| GPU / config / phase | samples | mean util % | mean mem util % | max VRAM MiB | mean power W | mean SM MHz |
|---|---|---|---|---|---|---|
| gpu2/layer/decode | 12 | 47.8 | 26.4 | 12621 | 184.4 | 1802 |
| gpu2/layer/prefill | 24 | 88.1 | 42.9 | 12621 | 223.5 | 1574 |
| gpu2/load/warmup/other | 126 | 66.3 | 28.7 | 19383 | 185.3 | 1725 |
| gpu2/tensor/decode | 14 | 92.2 | 40.2 | 19385 | 206.3 | 1755 |
| gpu2/tensor/prefill | 28 | 97.7 | 49.8 | 19385 | 226.9 | 1555 |
| gpu3/layer/decode | 12 | 48.3 | 30.4 | 13655 | 177.2 | 1781 |
| gpu3/layer/prefill | 24 | 55.7 | 28.8 | 13655 | 165.4 | 1744 |
| gpu3/load/warmup/other | 126 | 62.1 | 24.7 | 13655 | 167.6 | 1695 |
| gpu3/tensor/decode | 14 | 91.2 | 29.9 | 9245 | 170.0 | 1716 |
| gpu3/tensor/prefill | 28 | 96.8 | 37.0 | 9245 | 192.1 | 1563 |

## Decode step latency (host side, from the harness decode_step_s)

| config | runs | median ms | p95 ms | p99 ms | max ms | first step ms (median) | steps > 2x median |
|---|---|---|---|---|---|---|---|
| layer | 2 | 12.341 | 12.449 | 12.882 | 17.860 | 17.629 | 0 of 1024 |
| tensor | 2 | 12.238 | 12.416 | 12.621 | 55.040 | 46.048 | 9 of 1024 |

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
  - max non-peer copy per mode: peer_disabled 7.53 GB/s, staged_host 4.09 GB/s

| size | peer 0->1 | peer 1->0 | peer bidir | peer_disabled 0->1 | peer_disabled 1->0 | staged_host 0->1 | staged_host 1->0 |
|---|---|---|---|---|---|---|---|
| 4 B latency (median) | 2.88 us | 2.85 us |  |  |  | 17.17 us |  |
| 64 KiB | 16 GB/s | 16.52 GB/s | 9.38 GB/s | 1.40 GB/s | 1.45 GB/s | 1.87 GB/s | 1.92 GB/s |
| 1 MiB | 42.12 GB/s | 42.34 GB/s | 60.14 GB/s | 3.68 GB/s | 3.70 GB/s | 3.83 GB/s | 3.84 GB/s |
| 16 MiB | 46.77 GB/s | 46.78 GB/s | 90.91 GB/s | 6.98 GB/s | 7.03 GB/s | 4.08 GB/s | 4.04 GB/s |
| 256 MiB | 47.11 GB/s | 47.11 GB/s | 94.01 GB/s | 7.41 GB/s | 7.46 GB/s | 4.06 GB/s | 4.06 GB/s |
| 1 GiB | 47.13 GB/s | 47.13 GB/s | 94.21 GB/s | 7.51 GB/s | 7.53 GB/s | 4.06 GB/s | 4.06 GB/s |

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
