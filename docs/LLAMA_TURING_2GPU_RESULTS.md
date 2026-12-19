# llama.cpp two-GPU benchmark results (Quadro RTX 8000, Qwen4-35B-A3B)

Recorded runs of `tools/llama_turing_2gpu_bench.py` (method and metrics: [LLAMA_TURING_2GPU_BENCH.md](LLAMA_TURING_2GPU_BENCH.md))
on host `algore-8000`, physical GPUs 2 and 3 (`0000:67:00.0`, `0000:68:00.0`), both driven by `nvidia_rs`.
Each run's generated `report.md`, `summary.json`, `configuration.json` and utilization charts are copied
unchanged into [`llama_turing_2gpu_runs/<run-id>/`](llama_turing_2gpu_runs/).

All values are [Measured] on the replacement driver; there is no stock-driver baseline in these runs.

## Runs

| run | nvidia_rs build | srcversion | interconnect | rounds |
|---|---|---|---|---|
| [`20261219T003638Z-ae74738d`](llama_turing_2gpu_runs/20261219T003638Z-ae74738d/report.md) | before TU102 NVLink bring-up | `B725C87DC161C3432906719` | PCIe (no peer access, 7.5 GB/s) | 5 |
| [`20261219T161026Z-750b78e4`](llama_turing_2gpu_runs/20261219T161026Z-750b78e4/report.md) | TU102 NVLink (`tu102_nvlink=1`), before rebase | `8836252EDA3DA9E06D6A82C` | NVLink, 2 links/GPU, 47.1 GB/s peer | 5 |
| [`20261219T174547Z-afc9712f`](llama_turing_2gpu_runs/20261219T174547Z-afc9712f/report.md) | same, rebased onto upstream `master` (105 commits) | `E8B1FC0CF479D0508285756` | NVLink, 2 links/GPU, 47.1 GB/s peer | 1 |
| [`20261219T183318Z-1a7cac59`](llama_turing_2gpu_runs/20261219T183318Z-1a7cac59/report.md) | TU102-only tree (`nvdriver-tu102-only`, NVLink port) | `773C76E0951C0D2EF53B187` | NVLink, 2 links/GPU, 47.1 GB/s peer | 1 |
| [`20261219T192652Z-ab2396e6`](llama_turing_2gpu_runs/20261219T192652Z-ab2396e6/report.md) | TU102-only tree after the upstream port (through `16895dc2`) | `7E299C5CA41D93B2899A814` | NVLink, 2 links/GPU, 47.1 GB/s peer | 1 |

Common setup: Qwen4-35B-A3B UD-Q4_K_M (2 shards, 32.77 GiB, MoE 8/256 experts), llama.cpp
`b13487-9-ge922afc6e`, 32,768 prompt tokens + 512 generated, ctx 33,280, batch 4096 / ubatch 2048,
flash-attn on, seed 42, one warmup per process, driver version string 580.196.07, kernel
6.8.0-155-generic. `row` split is absent from every run because llama.cpp removed CUDA row split
upstream (`74976e1ae`).

## Results (median tok/s)

| config | metric | ae74738d (PCIe) | 750b78e4 (NVLink) | afc9712f (rebased) | afc9712f vs 750b78e4 | afc9712f vs ae74738d | 1a7cac59 (TU102-only) | 1a7cac59 vs afc9712f |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| layer | prefill | 3848.45 | 3914.11 | 4089.86 | +4.5% | +6.3% | 3965.70 | -3.0% |
| layer | decode | 79.59 | 80.01 | 80.82 | +1.0% | +1.5% | 80.71 | -0.1% |
| layer | e2e | 2226.64 | 2243.85 | 2258.43 | +0.6% | +1.4% | 2240.69 | -0.8% |
| layer | generation | 34.26 | 34.52 | 34.75 | +0.7% | +1.4% | 34.47 | -0.8% |
| tensor | prefill | 2602.07 | 3186.78 | 3282.52 | +3.0% | +26.2% | 3236.68 | -1.4% |
| tensor | decode | 73.36 | 79.47 | 79.89 | +0.5% | +8.9% | 79.70 | -0.2% |
| tensor | e2e | 1701.76 | 2001.78 | 2015.11 | +0.7% | +18.4% | 1998.68 | -0.8% |
| tensor | generation | 26.18 | 30.80 | 31.00 | +0.6% | +18.4% | 30.75 | -0.8% |

Decode step latency, median / p95 ms: layer 12.49 / 12.80, 12.42 / 12.65, 12.34 / 12.45; tensor
13.27 / 13.59, 12.26 / 12.50, 12.24 / 12.42 (same run order). All measured runs were valid and
deterministic.

## Reading

- **Upstream port (1a7cac59 -> ab2396e6):** layer 3891.29 / 80.48 / 2273.05 / 34.97 and tensor
  3253.38 / 80.28 / 1981.85 / 30.49 tok/s (prefill / decode / e2e / generation); every metric is
  within 2% of 1a7cac59, inside single-round noise. All runs valid and deterministic.

- **TU102-only port (afc9712f -> 1a7cac59):** the same NVLink code ported onto the TU102-only tree.
  Decode, e2e and generation are within 1% of afc9712f; tensor prefill is -1.4% and layer prefill
  -3.0%, between the 750b78e4 and afc9712f values, inside the prefill spread the single-round runs
  already show. Both runs are one round, so no difference is established. Tensor split stays +24%
  prefill and +17% e2e over the PCIe run, so the pair uses NVLink. All runs valid and deterministic.

- **NVLink (ae74738d -> 750b78e4):** tensor split, which exchanges activations between the GPUs every
  layer, gained +22% prefill and +18% end to end once the pair used NVLink peer copies (47 GB/s
  instead of 7.5 GB/s over PCIe). Layer split, which only hands one activation across per token,
  changed by about 1%.
- **Rebase (750b78e4 -> afc9712f):** no regression. Decode, e2e and generation are within ~1%, which
  is inside run-to-run noise (decode CV 0.5-0.7% in the five-round runs). The prefill gains (+4.5%
  layer, +3.0% tensor) are not established: afc9712f is a single round, and its prompt differs
  (the tool builds the prompt from the repository's docs, which the rebase changed; token count is
  identical, token sha256 `421efdaa…` vs `6fb439d8…`). A five-round rerun is needed to confirm them.
