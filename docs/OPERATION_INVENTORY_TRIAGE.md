# Open PR Triage Against the 580.178.04 Operation Inventory (#381 Phase 3)

This report maps the open pull requests in `nvdriver/nvdriver` that are not specific to a
non-TU102 GPU against the closed-world operation inventory in [`reports/parity_ledger_580.json`](../reports/parity_ledger_580.json)
and [`docs/PARITY_LEDGER.md`](PARITY_LEDGER.md).

## Summary

- **Total open PRs triaged:** 48 (39 rows for other chips removed)
- **Missing / Partial Operation:** 0
- **Correction to Ported Operation:** 31
- **Out of Scope (tooling, VM harness, docs, packaging, post-580 vGPU/SR-IOV):** 17

## Open PR Mapping Table

| PR | Author | Title | Triage Category | Inventory Domain / Row(s) | Notes |
|---:|---|---|---|---|---|
| #682 | `@MadeITG` | rmapi/mmu: add opt-in GTT system-memory spillover and LRU VRAM eviction (#618) | Correction to Ported Operation | uvm_ioctls / uvm_ioctls_620 / subsystem_operations | UVM / MMU / page-table behavior refinement |
| #679 | `@MadeITG` | rmapi: validate capDescriptor for SMC config and monitor sessions | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #673 | `@Lolzen` | vm: initramfs mirrors host library-directory links, prefers busybox.static, powers off through sysrq | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #672 | `@phamid` | feat(tools): reference-text gate mode in hbm_gate (fixed-seed whole-text compare, #1) | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #671 | `@brauliobo` | tools/vm: add disposable QEMU/KVM SR-IOV/vGPU Vulkan/OpenGL test harness | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #669 | `@brauliobo` | vgpu: add pure-Rust VgpuMediator core and unit tests | Out of Scope | vgpu / sriov (post-580 extension) | SR-IOV / vGPU mediator extension beyond base 580.178.04 inventory |
| #668 | `@brauliobo` | rmapi/memory: add Turing+ compression/ZBC PTE attrs, noncontig fast-path, and registry helpers | Correction to Ported Operation | uvm_ioctls / uvm_ioctls_620 / subsystem_operations | UVM / MMU / page-table behavior refinement |
| #667 | `@brauliobo` | kernel: add GSP Radix3/queue DMA adapter, fast BAR0/BAR1 MMIO helpers, and KernelVec helpers | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #665 | `@brauliobo` | mmu/v2_map: add Turing+ 5-level MMU v2 page-table mapper with rollback journal | Correction to Ported Operation | uvm_ioctls / uvm_ioctls_620 / subsystem_operations | UVM / MMU / page-table behavior refinement |
| #662 | `@brauliobo` | tools: add offline MIT GSP boot-firmware extractor and unit tests | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #658 | `@packysauce` | feat(display): emulated NVC67D engine model (display series 1/3) | Correction to Ported Operation | nvkms_ioctls / drm_ioctls / subsystem_operations | Display / modeset / DRM path refinement |
| #656 | `@GrowDev1` | rmapi: print paramsSize in the rt RM_CONTROL dmesg line | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #652 | `@phamid` | diagnostics: debugfs runtime-park injection and state nodes | Correction to Ported Operation | rm_control_table_580 / subsystem_operations | Driver core / kernel adapter refinement |
| #648 | `@gdevenyi` | fermi: add opt-in GF106 (0x0dc4) bring-up, per-FBPA VRAM sizing, and thermal telemetry | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #644 | `@GrowDev1` | perf(uvm/rmapi): batch host DMA lookups and index the allocation and DMA-map registries | Correction to Ported Operation | uvm_ioctls / uvm_ioctls_620 / subsystem_operations | UVM / MMU / page-table behavior refinement |
| #642 | `@Lolzen` | kernel: remove dead code; the PMU readiness wrappers build only for the codegen audit | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #641 | `@almharba` | bringup: add opt-in first-open/remove path tracing | Correction to Ported Operation | rm_control_table_580 / subsystem_operations | Driver core / kernel adapter refinement |
| #640 | `@almharba` | docs: clarify per-arch bring-up stages and Stage 3b handover | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #632 | `@LIghtJUNction` | fix(gsp): constrain automatic R580 firmware fallback to missing files | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #625 | `@GrowDev1` | rmapi: allow admin callers to allocate SMC config and monitor sessions | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #612 | `@randomchaos7800-hub` | fix(gpu-nice): stop the 250 ms worker spinning on nv_rs_rmapi_lock | Correction to Ported Operation | rm_control_table_580 / subsystem_operations | Driver core / kernel adapter refinement |
| #600 | `@PiercingXX` | uvm_bridge: apply the RM dup share policy to user handles | Correction to Ported Operation | rm_control_table_580 / subsystem_operations | Driver core / kernel adapter refinement |
| #568 | `@randomchaos7800-hub` | uvm: honor GPU_CACHEABLE system memory and evict L2 on unmap/free (pre-GSP launch stall) | Correction to Ported Operation | uvm_ioctls / uvm_ioctls_620 / subsystem_operations | UVM / MMU / page-table behavior refinement |
| #566 | `@teskalabs-bot` | rmapi: charge a shared file host pin once, not once per process (fixes vLLM Host KV, fixes #523) | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #556 | `@Lightningbulb2` | GSP-RM: map all video memory through a short BAR1 (desktop without Resizable BAR) | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #529 | `@jimdawdy-hub` | rmapi/uvm: honor PCIe peer disable and DMA-map BAR1 for the requesting GPU | Correction to Ported Operation | uvm_ioctls / uvm_ioctls_620 / subsystem_operations | UVM / MMU / page-table behavior refinement |
| #525 | `@bromt9` | pwr: validate InfoROM PWR bounds and locate the VBIOS power table | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #497 | `@woodsonl` | uninstall.sh: unbind the GPU before rmmod nvidia_rs | Out of Scope | tooling / docs / misc | Repository infrastructure / packaging / docs |
| #496 | `@LIghtJUNction` | R580: validation reports and evidence | Out of Scope | tooling / docs / misc | Repository infrastructure / packaging / docs |
| #495 | `@LIghtJUNction` | R580: Arch CUDA milestone and driver documentation | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #494 | `@LIghtJUNction` | R580: CUDA replay and development validation tools | Correction to Ported Operation | rm_control_table_580 / subsystem_operations | Driver core / kernel adapter refinement |
| #482 | `@ThingsCouldGetDicey` | fix(bench): reject silent CUDA copy corruption before reporting bandwidth | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #465 | `@s-b-repo` | Harden kernel slab growth and run the production audit gate | Correction to Ported Operation | rm_control_table_580 / subsystem_operations | Driver core / kernel adapter refinement |
| #463 | `@s-b-repo` | Add GGUF model and CUDA training diagnostics | Out of Scope | tooling / docs / misc | Repository infrastructure / packaging / docs |
| #461 | `@s-b-repo` | Harden ioctl capture, replay, and VFIO guest results | Out of Scope | vgpu / sriov (post-580 extension) | SR-IOV / vGPU mediator extension beyond base 580.178.04 inventory |
| #459 | `@s-b-repo` | Add standalone production bad-pattern and reachability audits | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #445 | `@ThingsCouldGetDicey` | RFC: cross-distribution rebootless graphics upgrade transaction and recovery gates | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #442 | `@Fardid021` | GSP-RM: many CUDA processes at once (short BAR1, object tables) | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #433 | `@randomchaos7800-hub` | gp10x: run the NVDEC VPR scrubber when the VBIOS leaves VPR locked | Correction to Ported Operation | gsp_rm_rpcs / firmware_commands | Firmware / GSP-RM / pre-GSP bring-up & RPC refinement |
| #418 | `@ThingsCouldGetDicey` | perf(rmapi): avoid redundant allocation token scans before wraparound | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #408 | `@ThingsCouldGetDicey` | feat(tools): read-only installation preflight for build and GPU ownership diagnostics | Out of Scope | tooling / docs / tests / vm | Non-driver tooling, VM harness, tests, or documentation |
| #407 | `@ThingsCouldGetDicey` | fix(install): preserve stock NVIDIA services and device aliases during coexistence | Out of Scope | tooling / docs / misc | Repository infrastructure / packaging / docs |
| #403 | `@ThingsCouldGetDicey` | perf(rmapi): compile-time index for global fallback control lookup | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #400 | `@ThingsCouldGetDicey` | perf(rmapi): eliminate redundant control-cache lookup with reproducible paired benchmark | Correction to Ported Operation | rm_control_table_580 / rmapi_escapes / rm_classes / subsystem_operations | RM control / chip-arch / kernel lifecycle refinement |
| #394 | `@ChrisMythos` | rmapi_node: pin OS descriptors in one pin_user_pages call and walk the fd table only for device allocations | Correction to Ported Operation | rm_control_table_580 / subsystem_operations | Driver core / kernel adapter refinement |
| #390 | `@ChrisMythos` | uvm: split a valid 2 MiB PTE before a 4 KiB write inside its window | Correction to Ported Operation | uvm_ioctls / uvm_ioctls_620 / subsystem_operations | UVM / MMU / page-table behavior refinement |
| #143 | `@s-b-repo` | audit: add production gate and harden capture, VFIO, and AI diagnostics | Out of Scope | vgpu / sriov (post-580 extension) | SR-IOV / vGPU mediator extension beyond base 580.178.04 inventory |
| #113 | `@nouritsu` | nix: flake that swaps nvdriver in under NixOS's hardware.nvidia | Out of Scope | tooling / docs / misc | Repository infrastructure / packaging / docs |
