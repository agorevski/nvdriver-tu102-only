# Rust NVIDIA driver reconstruction: handoff

This is the running engineering log for the Quadro RTX 8000 (TU102, PCI `10de:1e30`) driver: latest status first. Update it before every hardware run. Earlier history covered other GPUs that this repository no longer supports and was removed.

## Current status (2026-12-18 UTC)

- **Scope:** the repository was cut down to the Quadro RTX 8000 only. The card boots NVIDIA GSP-RM 580 through `src/nvidia/kernel/ga10x_gsp.rs` with `runtime_engines=1 pci_target=* driver_version=580.196.07` (`ga10x_gsp=1`, `ga10x_events=1`). Setup: `docs/INSTALL_UBUNTU_RTX8000.md`.
- **On silicon** (replacement hardware execution in one VFIO guest with two cards; stock reference marked [T] in the report): native `sm_75` CUDA, byte-checked transfers and llama.cpp inference passed with the dynamic BAR1 mapping; 64 generated token IDs matched stock 580.196.07 on one prompt. That was binary `ea91b9d7…`, not a retest of later builds. Details: `docs/FIELD_REPORT-rtx-8000-tu102-vfio.md`.
- **Not tested on silicon:** display, graphics, peer access/NVLink, four-way CUDA.
- **Hardware work** runs only in disposable VFIO guests (`tools/vm/run_vfio_guest.py`), under the safety rules in `AGENTS.md` §2.

## Inference perf sweep, Qwen4-35B-A3B on TU102 (2026-12-19 UTC)

- **Where the driver sits:** steady-state llama.cpp makes almost no ioctls (a whole profiled run: ~1.5k ioctls, mostly setup; libcuda spin-waits with `sched_yield`); launches go through the usermode pushbuffer and doorbell. Driver-side levers are clocks/P-state, GPU page tables, CPU mapping types and the NVLink peer path.
- **Host baseline `[hardware]`** (GPUs 2/3, `tools/llama_turing_2gpu_bench.py`, 3 rounds, 32k prompt, srcversion `7E299C5C…`): layer prefill 3873.83 / decode 79.50 tok/s; tensor 3220.96 / 79.15. Under load: P2, memory 6500 MHz, 84–87 °C with SW thermal slowdown (0x20); GPU2 fan reads 120% (NVML intended speed, may exceed 100%), GPU3 ~69%.
- **VFIO guest A/B `[hardware]`** (pair 19/1a, `llama-bench -ngl 99 -fa 1 -b 4096 -ub 2048 -p 8192 -n 256 -r 3`, `tu102_nvlink=1`), tok/s pp / tg:
  - main: 2959 ±101 / 87.68 ±0.24 (P2, 6500 MHz).
  - main + `disable_cuda_p2=1`: 2892 ±33 / **90.23 ±0.52** (P0, 7000 MHz): decode +2.9%, prefill within noise.
  - `perf/gmmu-pagesize` (64 KiB PTE parity) + `disable_cuda_p2=1`: 2905 / 90.41, neutral.
  - `perf/nvlink-peer` (peer PTE kind/cache parity) layer 2849 / 90.38, tensor 2608 / 89.92 vs main 2847 / 90.96, 2601 / 89.93: neutral, no peer faults.
  - `unlock_tensor_fp32_acc=1`: PLM-locked (status 3) on both cards, no change. `gpc_clk_offset_mhz=150`: 2811 / 90.49, no gain (power-capped). Single GPU (`-sm none`): 2765 / 84.16, slower than layer split.
- Offline-only audits with no change needed: CPU cache types for pushbuffer/USERD/doorbell/pinned memory match stock; fan/thermal policy is GSP-RM's own (`perf/thermal-fan` only stops reporting GV100 thermal limits when GSP refuses a query).
- **Host reload blocked:** after unbinding all four GPUs, `rmmod nvidia_rs_drm` failed with refcnt 1 (card3 crtc kthreads alive, no DRM clients, no dma-bufs, fbcon not bound): a module self-reference in `nvidia_rs_drm` (fence/export `try_module_get` paths) leaked. GPUs were rebound to the loaded module; a different host build needs a reboot. Not root-caused.
- Host state at end: all four GPUs on the loaded `7E299C5C…` stack, both pairs NV2, taint 12288, no D-state threads.

## TU102 NVLink: CE PCE→LCE remap after UPDATE_CURRENT_CONFIG (2026-12-19 UTC, offline only)

- REA `[A]`/`[E]` on stock 580.178.04 `nv-kernel.o_binary` (objdump with relocations, Unicorn of the KernelCE HAL binder `_nv005904rm`, chip `0x25`, GSP client):
  - `knvlinkUpdateCurrentConfig` (`_nv042101rm`): after `0x20800a78` succeeds it runs `_nv039840rm` for each shim-head KernelCE (`+0x24c`; one on TU102, shimInstance 0). A failed `0x20800a78` skips it. Callers `_nv042078rm` (peer setup) and `_nv042082rm` (KN StateLoad) ignore the status.
  - `_nv039840rm`: `0x20802a06` CE_UPDATE_CLASS_DB (4 B, slot `+0x130` = `_nv039841rm`; failure → return) → auto-config (`+0x178` = `_nv039740rm`, on by default, regkey `RmCeEnableAutoConfig`) → drop CPU cache of `0x20802a02` (`_nv054207rm`) → `0x20802a0d` (0x9c B: pceLceMap[32], grceConfig[4] `+0x80`, expose `+0x90`, bUpdate `+0x94` = 1, shim `+0x98`; failure → return) → `0x20802a06` again.
  - `_nv039740rm`: topology = popcount of each attached GPU's `peerLinkMasks`, TU102 has 4 PCEs and 2 GRCEs; matched by `_nv039709rm` in the 3-entry table at `.data+0x11cc0`; GRCE = `0x40000000|lce`, or 0 for 0xf. 2 links → PCE 3,4,4,2, GRCE `0x40000003`,`0x40000002`, expose `0x1f`.
- Code: `nvlink_gsp.rs` `update_ce_mappings` / `encode_pce_lce_mappings` / `TU102_CE_AUTO_CONFIG`, called from `update_current_config` (topology pass and peer setup); `setup_peer` now ignores the current-config status, as stock does. Tests: 3 fake-GSP tests in `nvlink_gsp_tests.rs`.
- Not modelled: the GPU-manager cached topology (only matters when no table entry matches) and the stubbed-mask class-DB update on the CPU side. Kernel wiring needed: drop cached `0x20802a02` (stock) and the cached CE caps replies when `0x20802a0d` is issued; not run on hardware.

## Upstream nvdriver/nvdriver port through 16895dc2 (2026-12-19 UTC)

- Base of this tree: upstream `09d1606a` (#1874). Reviewed the 105 upstream commits after it; provenance and the ported / skipped lists are in README "Provenance".
- Ported (one commit per series): `880a52be`; `cf32ce4b` NVreg_DeviceFile*; `d63f4999` #1912 eager sysmem PTEs (no fault servicing on TU102 here, so the predicate is constant false); NVreg_RegistryDwords forwarding (580 SET_REGISTRY only, local `PciAddress`); PCIe Relaxed Ordering (no GMCAPI); hwmon hotspot/VRAM; live clock offsets / `gpc_clk_max_mhz` / per-BDF maps (one net diff; signed parser in `bdf_override`; `nv_rs_gpu_module_init_commit` restored); 0.4.0 release bump (`dkms.conf`).
- Gates: `validate_all.sh --offline` 58 PASS, 0 FAIL after `cargo fmt`; largest stack 952.
- **Host `[hardware]`** (all four GPUs on srcversion `7E299C5CA41D93B2899A814`, `tu102_nvlink=1`): both pairs NV2; `peer_bench` 47.05 / 93.4 GB/s; one user DWORD forwarded to GSP-RM per card; `temp2` hotspot ~15 °C above edge, `temp3` ENODATA; `gpc_clk_max_mhz=1200` held 1200 MHz under load, cleared back to ~1750 MHz, idle 300 MHz P8; llama one-round run `20261219T192652Z-ab2396e6` within 2% of the previous run.
- **#1912 `[hardware]`:** a managed-memory probe (GPU write, prefetch to CPU, later GPU kernel) fails on the pre-series module `773C76E0…` with Xid 31 / illegal address (`cudaDeviceSynchronize` 700) and passes on this tree.
- **Open:** in one probe sequence (CPU writes managed `out`; kernel; prefetch another range to CPU; CPU reads it; kernel atomics into `out`), the CPU read of `out` afterwards segfaults (page not present). The installed upstream build `E8B1FC0C…` does the same, so it predates this port; not root-caused.
- Host state at end: this tree's stack loaded on all four GPUs; `/lib/modules` still has the installed `E8B1FC0C…` build, which a reboot restores. Taint 12288, no D-state threads.

## NVLink port from agorevski/nvdriver, verified on this tree (2026-12-19 UTC)

- Ported the fork's commits ahead of nvdriver/nvdriver: cec13b1a (NVLink bring-up, BAR1 above-heap fix), 2b06aff8 (PCE-LCE mapping, 0x12b layout), 7f21d8cb (install `TU102_NVLINK`), afc9712f (bench presets), f92349ca (results). 605b6267, 67f264bf and 431d0ea1 were already in the initial check-in.
- TU102-only adaptation: P2P queries are GSP-only (`p2p_peer_ids`, `nvlink_link_count` read the published facts; no `LIVE_ENGINES`/mailbox). The UVM peer paths the strip had made PCIe-only (peer VRAM PTEs, P2P object create, P2P caps, integrated UVM peer mapping) are restored for a trained pair.
- Gates: `cargo test -p nv-rs-core` pass; `make modules` gate pass; `validate_all.sh --offline` 59 PASS, 0 FAIL (live step skipped: a module was loaded).
- **VFIO guest `[hardware]`** (pair 67/68, `tu102_nvlink=1 driver_version=580.196.07`, srcversion `773C76E0951C0D2EF53B187`): pair pass status 0, NV2, `peer_bench --quick` 47.05 / 93.4 GB/s, clean unload, host taint unchanged.
- **Host `[hardware]`**: replaced the installed `nvidia_rs` (`E8B1FC0C…`) by `insmod` of this tree's modules (all four GPUs, `/lib/modules` untouched, so a reboot restores the installed build). Both pairs (19/1a and 67/68) trained NV2. `/dev/nvidia-uvm` was a stale bind mount after the reload (CUDA `cudaErrorUnknown`); `systemctl restart nvdriver-devnodes.service` fixed it. `peer_bench` 47.05 / 93.4 GB/s; llama Qwen4 one-round bench (`docs/llama_turing_2gpu_runs/20261219T183318Z-1a7cac59`) within 1% of afc9712f for decode/e2e, all runs valid and deterministic.
- **Host state at end:** this tree's module stack loaded on all four GPUs (`tu102_nvlink=1`), taint 12288, no D-state threads.

## TU102 NVLink on hardware, pair 0000:67:00.0 + 0000:68:00.0 (2026-12-19 UTC): trained, stock-speed P2P

- Pre-flight (AGENTS.md §2): taint 12288 unchanged, no D-state nvidia threads, no process holding `/dev/nvidia*`.
- User approved the run for pair B with the reboot risk stated (2026-12-18 19:25 PST).
- Host tooling added: `qemu-system-x86` (apt). Guest test binaries built for sm_75 (`native_hello.sm75.cubin`, `cuda-p2p-cyclic-read-stress`); nvcc 13 has no sm_70.
- Runs: baseline `tu102_nvlink=0`, then `tu102_nvlink=1`, each in a disposable VFIO VM via `tools/vm/run_vfio_guest.py`.
- Results (all runs on pair B, `--with-companions --rombar-off`, `driver_version=580.196.07 gsp_abi=580`):
  - Module loads and binds both guest cards; `clean_unload: true`; no host oops, taint unchanged at 12288.
  - `native-hello` needs a third argument (`SEED_U32`); first attempt without it failed in the guest on argument count.
  - `cuInit` returns CUDA status 100 (no device), with `RM_CONTROL` status `0x1f`, for `tu102_nvlink=0` **and** `tu102_nvlink=1`.
  - Master (`ae74738d`/`874ee0c3`, built from a clean worktree) fails identically with `tu102_nvlink` unset. So the `cuInit` failure predates this branch and is not a regression from it.
  - The `tu102_nvlink=1` run logged no TU102 pass lines, so the NVLink sequencer was not shown to run on hardware.
- Host state: pair B was rebound to host `nvidia_rs` by hand (unbind `vfio-pci`, clear `driver_override`, bind `nvidia_rs`; the repo's `gpu_binding.py` restores to stock `nvidia` and was not used). Companions were returned to `snd_hda_intel`, `xhci_hcd` and `nvidia-gpu`. Taint unchanged at 12288, no D-state threads.
- Host packages: `qemu-system-x86` installed via apt for the guest runs.
- Not done: no NVLink training or P2P evidence was produced. The `cuInit` failure on Turing in the VM still needs root-causing (the field report's passing setup used a 256 MiB BAR1 and other parameters I could not reproduce from the report).

### Follow-up, same day: cuInit root cause and first NVLink hardware attempts

- **cuInit root cause [hardware, guest log].** Master's hybrid dynamic BAR1 (#1913) refused a layout whose whole client heap starts above BAR1 (`plan_gsp_dynamic_bar1` -> `None` when `client_base >= bar1_usable`; RTX 8000: heap base `0x11fa0000`, 256 MiB BAR1). The static fallback then had no probe page: `bar1_check` -> `EINVAL`, GSP-RM unloaded, CUDA status 100. The installed host module that worked is built from nvdriver/nvdriver#1858 (`fix/tu102-dynamic-bar1`, strings `BAR1 window: dynamic (bytes...`), which is not on master; the NVLink branch was cut from master, so it lost that fix. Not caused by the NVLink code.
- **Fix:** the planner now returns a dynamic plan with `static_probe = false` for that layout; the boot check runs only through the dynamic window (`bar1_dyn_check` on a client-heap page), and a failed activation rolls the BAR1 root back. Verified in the pair-B VM: `BAR1 dynamic check ... 6a102b1a 51de0ba1 11fa0000 200000` on both cards and `native-hello` passed (`verified_words 64`).
- **NVLink pass never ran [hardware]:** it ran from `ga10x::open` before the device-node open attached the GPU, so the GPU had no RM instance (`SKIP_NO_STATE`). It also called GSP-RM without the RM API node lock, which serializes RPCs. Moved to `nv_rs_rmapi_gpu_attached`, called from both C open paths after attach with `nv_rs_rmapi_lock` held.
- **Then the pass stalled the open for the VM's whole timeout [hardware]:** no hung-task or soft-lockup report, no RPC transport failure, so the poll loops were spinning on answered RPCs. Added a 30 s per-attempt budget, sticky transport failure, and progress/first-refused-control notes. The cross-family review's stock-order findings (topology order, sublink preset 7, `safe_timeout` gating, lockstep HS, master by instance) are being fixed before the next run.

### Result (same day): NVLink trains and P2P runs at stock bandwidth

- **Stock reference `[O]`** (580.196.07 DKMS module in the same guest): `topo -m` NV2, links 0/1 25.781 GB/s, `cuda-p2p-cyclic-read-stress` passes, `peer_bench --quick` 64 MiB 47.0 / 93.5 GB/s (uni/bidir).
- **Fixes after the stall** (all confirmed by the next guest run):
  1. OFF->SAFE ran per GPU, so GPU a's `GET_RX_SUBLINK_DETECT` (callback type 8) preceded GPU b's INIT_TERM and GSP-RM answered `0x57`; each phase now covers both GPUs' links (`_nv047761rm` takes the whole core-library link list). Plus the review's stock-order fixes (0x20800a82 before 0x20800a83 with the rxdet mask, bridge-mask resync before 0x20800a78, sublink preset 7, fresh DL reads, lockstep SAFE->HS).
  2. Trained links reached CUDA/UVM: peer IDs, NVLink transport and caps/status read `GpuFacts` for GSP-RM GPUs (they only read `LIVE_ENGINES`, the GV100 path).
  3. `peer_bench` segfaulted in libcuda on peer enable: `CE_GET_ALL_CAPS` had no NVLINK_P2P CE. Stock's CPU side adds SYSMEM_READ (LCE2), SYSMEM_WRITE (LCE3) and NVLINK_P2P (CE4+) when a KernelNvlink exists (`_nv039699rm` -> `_nv039741rm`); `filter_ce_caps(kernel_nvlink)` now does, for a trained pair.
- **Replacement hardware** (`tu102_nvlink=1 driver_version=580.196.07 gsp_abi=580`): pair pass status 0, NV2, P2P stress digests equal to stock, `peer_bench` 48.4 / 96.2 GB/s, ioctl capture 981 records as stock, clean unload, host taint unchanged (12288) for every run.
- **Open:** SHARED on CE2/CE3 needs the TU102 PCE->LCE mapping update `0x20802a0d` (2-link entry of `.data+0x11cc0`, `_nv039740rm`); `0x12b` peer table index `a*32+b` vs stock `i*gpuCount+j` (changes GV100 too, left alone); not tested on bare metal or on pair 19/1a.
- Tools used: `tools/ioctl_capture/nv_ioctl_capture.c` (LD_PRELOAD, userspace only) and `tools/llama_turing_2gpu/peer_bench.cu`, built for sm_75 into `target/hardware-hello/`.
- **Final review fixes (re-verified on pair B):** the static BAR1 window is published as a verified extent only when it was probed (`verified_static`, 0 for the heap-above-BAR1 layout); PD0/PD1 leak rather than free when dynamic tables could not be restored; CE caps shaping reads `Ga10xGpu::nvlink_trained` instead of the RM node (no aliasing `&mut Node`); `EnginePool::p2p_mailbox_setup` returns before the RM-node fallback for GPUs it does not own; `delay_us` stops sleeping once the issuer is dead or over budget; failed pairs are remembered per pair (`Slot::tried`), so on the four-card host a GPU that first meets a GPU of the other pair can still pair with its partner; a lost or ended GPU clears its peers' links and CE caps (`mark_suspend_teardown_skipped` included). Final runs: `tu102_nvlink=1` NV2, stress digests as stock, `peer_bench` 48.4 / 96.2 GB/s; `tu102_nvlink=0` CUDA works, `PIX`, no PCIe P2P inside the guest (VM limitation).
- **Gates on the final tree:** `cargo test -p nv-rs-core` 3381 passed; clippy clean; `make modules` gate passed (largest stack 1016); `validate_all --offline` 71 PASS, only `test_kernel_unit` fails on the pre-existing `rmapi_engine::tests::deactivate_rejects_failed_preempt_write_pri_error_readbacks_and_failed_gr_read` (fails on master too).
- **Host state at end:** pair B rebound to host `nvidia_rs` by hand (companions to `snd_hda_intel`, `xhci_hcd`, `nvidia-gpu`); all four GPUs on `nvidia_rs`; taint 12288; no D-state threads. The host still runs the installed #1858-based module, not this branch.

### Follow-up (2026-12-19): the three open items

- **CE SHARED:** `0x20802a0d` PCE->LCE mapping update after every `UPDATE_CURRENT_CONFIG` (`nvlink_gsp.rs`); CE replies (`0x20802a02/09/0a`) dropped after every pair attempt. Hardware: `CE_GET_ALL_CAPS` = stock `e3 e3 e6 ea f0`; `peer_bench` 47.05 / 93.4 GB/s = stock.
- **0x12b:** GV100 native layout `i*gpuCount+j` (`_nv000117rm`). Turing: stock forwards `0x12b` to GSP-RM (GPU+0x543e clear for TU/GA chips, RPC 104), so the GSP-RM branch reproduces the recorded stock TU102 reply `[O]` (pair B, 6 calls, both id orders); `SystemView::is_gsp_rm`.
- **Untested configs:** pair A (19/1a) trains and matches pair B. Guest suspend/resume: driver suspend/resume and GSP-RM re-boot complete, the pair retrains at the next open; post-resume CUDA blocked by the VFIO guest's virtio-9p (`p9_client_rpc` in `stat()`, sysrq-t), not by the driver. Bare metal: not run (user declined replacing the host driver).
- Host restored: all four GPUs and companions back on host drivers, taint 12288.

## TU102 NVLink 2.2 bring-up: offline codecs and sequencer (2026-12-18 UTC)

- Wire version: stock 580 `_nv047202rm` writes NVLink 2.2 as **4** (`0x04040404`), not 3. `NvlinkVersion::wire_version()` returns 4 for V2_2 (only Turing reaches it). Turing caps are `0x151f`, or `0x15df` for a bridged pair.
- New `src/nvidia/src/gpu/nvlink_gsp.rs` (+ `nvlink_gsp_tests.rs`, 12 fake-GSP tests): internal `0x20800aXX` codecs, OFF→SAFE, token discovery, SAFE→HS (legacy path), post-topology, peer ID = lowest connecting link, P2P caps `0x1b`.
- Kernel pass (2026-12-18, session 2): opt-in module parameter `tu102_nvlink` (0444, default 0; C accessor `nv_rs_tu102_nvlink_enabled`, next to `nvlink`). Off: the code path is the same as before. On: `kernel/tu102_nvlink.rs` runs from `ga10x::open` for a Turing GSP-RM GPU, pairs it with a booted Turing peer through `nvlink_gsp` over `ga10x::internal_control_status`, runs `p2p_map_pair`, and publishes the trained links into `GpuFacts` (`nvlink_links`, `active_nvlink_mask`). NVLink caps (0x20803001) for Turing use the trained mask. P2P caps and P2P transport already read facts. `forget_gpu_locked` runs from `ga10x::end` and clears the links. Any error keeps the PCIe path.
- Construct, load and token (2026-12-18, session 3): `nvlink_gsp::construct_and_load` runs before OFF→SAFE. It issues PreInit/IsPresent (`0x20800a87` twice, `0x20800a8e` per ioctrl bit), then Load (`0x20803039` three times, `0x20800ac7`/`ac8`, `0x2080303b`, `0x20800a8f`, `0x2080303a`, `0x20800a90` with bActiveOnly=0, `0x20800aae` only when every enabled link is active, `0x20800a64`). Layouts are from the 580.95.05 headers and the stock disassembly (`tu102-construct-load.md`). Replies are checked: zero, short, wrong DL ipver, or no usable link falls back to PCIe. Init- and VBIOS-disabled links are excluded and get no further control. Blocks over a stack frame (`0x420` device info, `0xb0` sync masks) go through `GspNvlinkIssuer::issue_block`; the kernel backs it with the GSP scratch window (`rm_control_in_scratch`), so the module stays under the 1,024-byte gate. Discovery tokens come from `DiscoveryTokens` (unique, nonzero, drawn once per claimed GPU slot). SID is 0. A failed token write is ignored (stock ignores it); a failed read never matches. Not issued at load: `0x20800a97` (sysmem links only) and `0x20800a78` (gate unverified; still sent in topology as before). Unverified: GSP's replies on TU102, the `_nv031411rm` input to `0x2080303b` (sent as zero), stock PreInit vs GSP boot ordering, training timing, and `ipVerDlPl = 4`.
- Still not done: UVM `get_nvlink_info` still reports `nvlink_mask 0`. The GPU instance comes from the attach table, not checked against stock. The 0x20803001 Turing answer assumes the CPU rmapi handler serves it, not the GSP. Nothing was run on hardware.
- Gates (2026-12-18): `make check` 0, `make test` 0 (3355 core tests), `make modules` 0 with the module gate passing (largest_stack 1016, pre-existing). `tools/validate_all.sh --offline` (live skipped): 67 PASS, 5 FAIL, 7 SKIP. The fails: `test_kernel_unit` (`rmapi_engine::tests::deactivate_rejects_failed_preempt_write_pri_error_readbacks_and_failed_gr_read`, fails identically on the base commit); `guest` and `guest_iommu` (no `qemu-system-x86_64` on this host); `result_gate` and `run_guest_report` (read `reports/vm-adapter-*.json`, which the failed guest step had overwritten; restored from HEAD, now pass). Nothing ran on hardware.

- Gates (session 3, 2026-12-18): `make check` 0; `make test` 0 (3461 passing, 0 failed); `make modules` 0 with the module gate passing (largest_stack 1016, pre-existing; `no_Rust_object_calls_to_memcpy_memset_memmove` true after moving the 0xb0 and 0x420 blocks to the scratch window). `ibt_gate_enforced` is false on this host, as before. The live step was not run; nothing ran on hardware.
- Open: V4_0/V5_0 caps base bytes disagree with the binary's switch arms (wire 7 → `0x03`, wire 8 → `0x07`). Left as they were.

