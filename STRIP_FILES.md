# Stripping the repo to Quadro RTX 8000 (TU102) only

Analysis of what could be removed if this driver only ever ran on a Quadro RTX 8000
(TU102, Turing, PCI `10de:1e30`) booting GSP-RM 580 through `kernel/ga10x_gsp.rs`
(`driver_version=580.196.07 gsp_abi=580`, `ga10x_gsp=1`), as in
[docs/FIELD_REPORT-rtx-8000-tu102-vfio.md](docs/FIELD_REPORT-rtx-8000-tu102-vfio.md).
Analysis of commit `7add90bd` (2026-12-18). Nothing has been removed.

## Summary

Cutting the repo to TU102 only would remove roughly 30% of the driver's code, about
250k lines of Rust in total, and most of the 412 MiB evidence archive.

| | All chips (current build) | TU102-only build |
|---|---:|---:|
| Kernel object code (`.text`) | 5.86 MB | 4.08 MB (−30%) |
| Rust source lines that produce code | 51,987 | 32,408 (−38%) |

## Method

1. Built the Rust kernel object (`nv-rust.o_binary`, fat LTO and `ld -r --gc-sections`,
   as `src/nvidia/Makefile` does) with line-table debug info, unchanged.
2. Rebuilt it in a throwaway worktree with chip detection hard-wired to TU102.
   - Chip identity, family, firmware family, MMU format and GSP ABI were all pinned.
   - The GSP options were fixed to `ga10x_gsp=1`, `ga10x_events=1`, `gsp_abi=580`,
     `runtime_engines=1`.
   - The Tegra `nv_rs_gv11b_*` exports were dropped from the link roots.
   - Checks a real TU102 can hit (empty slot, card off the bus) were left alone.
3. Compared which source lines still produced code in each build. A file with code
   today and none in the TU102 build is dead for this card.

Five read-only file audits covered the parts the build can't measure: tools, tests,
docs, evidence and the C side.

Classification follows what the code actually calls, not file names. These stay:

- the `ga10x_*` files, the shared Turing-and-later GSP path TU102 boots through;
- `gv100_ce_scrub.rs`, called by TU102's memory-scrub code (`kernel/ga10x_scrub.rs`);
- `gsp_route.rs` and `rmapi_engine.rs`;
- the UVM v2 page-table code; Turing uses MMU format v2.

## What can be removed

### 1. Code TU102 never runs

98 Rust files (80,033 lines), plus 48 companion test/vector files (25,582 lines).
Full list in Appendix A.

- **Volta/Pascal/Maxwell power management (PMU):** `kernel/pmu_bringup.rs` (7.3k lines),
  `gv100_pmu_tables.rs` and the `pmu_*` files (volt, power, queues, unload, IRQ).
- **Native secure boot (GSP-RM does this on Turing):** `acr_*`, `lsf_*`,
  `falcon_ls_start`, `wpr_blob`, `firmware_unpack`/`pack`/`signature`, `nvdec_hs_*`.
- **Native graphics bring-up:** `kernel/gr_bringup.rs`, `gr_init`/`load`/`fecs`/`zbc`/`golden`,
  `memsys_zbc`.
- **Native FIFO, MMU and BAR bring-up:** `kernel/fifo_bringup.rs`, `fifo/{load,init,context}`,
  `kernel/bar1_bringup.rs`, `mmu/{placement,engine_discovery,engine_cache,pramin,bar2}`.
- **Unused GSP transport and newer-driver profile code:** `gsp_msgq`, `gsp_transport`,
  `gsp_hs_falcon`, `nvkv`, `kernel/gsp_bringup/ce_scrub.rs`.
- **VBIOS init and ROM parsing:** `vbios_devinit`, `kernel/devinit_bringup.rs`, `rom_bit`,
  `rom_dcb`, `rom_descriptors`, `rom_validate`, InfoROM.
- **Tegra GV11B:** `gv11b_*` and `kernel/gv11b_platform.rs` in Rust, plus the whole of
  `kernel-open/nvidia/platform_driver.c` in C.
- **Other-chip clocks and memory:** `gm107_clock`, `maxwell_clock`, `gddr5x_timings`,
  `gp100_inforom`, `clock_gating*`, `fan_cooler`, `fsp.rs` (Hopper-and-later).
- **C side:** 71 C functions lose their only caller.

### 2. Files that are mostly dead

36 more files keep under half their code; inside them, the dead parts can be cut by
function. Full list in Appendix B. The biggest:

- `kernel/gsp_bringup.rs` (1,038 → 37 code lines) and `kernel/gsp_bringup/ga102_boot.rs`
  (864 → 17). This is the alternate GSP boot path (`ga10x_gsp=0`). Without that option it
  shrinks to the stub that hands TU102 to the ga10x path.
- `kernel/adapter_start.rs` (791 → 59) and `mmu/bar1_setup.rs` (567 → 5).
- `gsp_gmc.rs` (437 → 1), `hbm_clock.rs`, `gr_golden.rs`, `nvlink_gv100.rs`,
  `gv100_p0_boost.rs`, `rmapi/nvml_ctrl.rs`, `legacy_hal.rs`.

### 3. Code not in the kernel module even today

303 files, 143,632 lines; by directory in Appendix C. These are the most likely to be dead
weight, but they include constant and type tables that live code may still use. The largest
pieces:

- the newer-driver profile folders `profile/v615_*`, `v620_*`, `v621_*` (TU102 runs 580);
- the UVM r620 files and `uvm/mmu_v3.rs` (Hopper-and-later page tables);
- the GP106 MMU files (`mmu/gp106*.rs`) and `compute/gv100.rs`;
- most rows of the `hardware/generated.rs` product tables.

### 4. Tools, tests and docs

- **Tools and tests:**
  - the GV100 Unicorn oracles (`tools/mock_gv100_diff.py`, `tools/*gv100*`), `tools/gp106/`,
    and the GM200 and Tegra oracles;
  - the V100/NVLink bring-up and parity scripts and their tests;
  - the GV100, GM200, GP106 and GSP 620-header steps in `tools/validate_all.sh`.
  - Keep the GA10x/GSP firmware tests: `validate_all.sh` steps on lines 97–100 exercise
    TU102's path.
- **Docs:** the V100, Ada, Ampere, Blackwell, Rubin and Tegra docs, and the other Turing
  cards' field reports (TU104, TU106, TU117).
- **Evidence:**
  - About 640 reports named for GV100, GV11B or Ada (≈9 MiB).
  - Most of the 412 MiB in `reports/` is V100-era investigation output, such as the 56 MB
    `reports/original-live-init-pt-3/runtime-code/kcore`.
  - Some evidence is read by tests or tools (`captures/golden/`, `analysis/gr-580`,
    `reports/parity_ledger_580.json`), so either those readers go too or the files stay.
- **Repo rules:** the V100/geodd03 parts of `HANDOFF.md`, `AGENTS.md` and `CLAUDE.md`, and
  the README chip table.

### 5. Whole features (not chip-specific)

These aren't tied to another chip; they're features you could drop separately:

- display (`nvidia-modeset`, `nvidia-drm`, NVKMS);
- `nvidia-peermem`;
- the UVM and modeset bridges for stock modules;
- arm64 build support (`ARCH=arm64`);
- the alternate `gsp_bringup` boot path (`ga10x_gsp=0`).

## Before cutting anything

1. **Repo rules forbid parts of this.**
   - `AGENTS.md` makes GV100 parity the core mandate, and its validation gate runs GV100
     oracles.
   - Its do-not-touch list (`install.sh`, `packaging/`, `.github/`, and hand edits under
     `reports/` and `analysis/`) needs explicit approval to change.
2. **Dead code can still supply data.** A dead file may still hold constants, types or
   tables that live code uses; for example, `ga10x_events.rs` uses constants from
   `kernel/irq.rs`. Each removal step needs `make modules` plus `cargo test`.
3. **The result assumes one setup:** x86_64, only TU102 cards in the machine, and the
   current module options. More may be dead than reported, because the compiler only
   removes what it can prove unused.
4. **Coupling:**
   - Removing a Rust module means editing its `mod` line (`src/nvidia/src/gpu.rs`,
     `src/nvidia/kernel/lib.rs`, `mmu.rs`, `uvm/mod.rs`), the `ArchFamily` match arms in
     `gpu/chip_arch.rs`, and any `-u nv_rs_*` entries in `src/nvidia/Makefile`.
   - Several fixtures include kernel source files directly through `#[path]`
     (`tests/vm/rust_backing.rs`, `tests/dma-mock/ffi.rs`, `tests/rom-fw-mock/fixture.rs`
     and others).
5. **Suggested order:** small PRs, each built and tested.
   1. Tegra GV11B.
   2. Pre-GSP PMU, secure boot and graphics bring-up.
   3. Native FIFO, MMU and BAR bring-up.
   4. The alternate GSP boot path.
   5. Newer-driver profiles and r620.
   6. Tools and tests.
   7. Docs and evidence.

## Appendix A: dead files (no code in a TU102-only build)

| File | Lines | Code lines (today) | Verdict |
|---|---:|---:|---:|
| `src/nvidia/kernel/acr_bringup.rs` | 2147 | 353 | DEAD |
| `src/nvidia/kernel/bar1_bringup.rs` | 1753 | 289 | DEAD |
| `src/nvidia/kernel/devinit_bringup.rs` | 919 | 189 | DEAD |
| `src/nvidia/kernel/fifo_bringup.rs` | 874 | 120 | DEAD |
| `src/nvidia/kernel/gr_bringup.rs` | 1439 | 246 | DEAD |
| `src/nvidia/kernel/gsp_bringup/ce_scrub.rs` | 2723 | 314 | DEAD |
| `src/nvidia/kernel/gv11b_platform.rs` | 1912 | 124 | DEAD |
| `src/nvidia/kernel/irq.rs` | 365 | 25 | DEAD |
| `src/nvidia/kernel/pmu_bringup.rs` | 7322 | 1703 | DEAD |
| `src/nvidia/kernel/scheduling.rs` | 95 | 2 | DEAD |
| `src/nvidia/src/fifo/context.rs` | 207 | 6 | DEAD |
| `src/nvidia/src/fifo/init.rs` | 344 | 20 | DEAD |
| `src/nvidia/src/fifo/load.rs` | 763 | 101 | DEAD |
| `src/nvidia/src/gpu/acr_inputs.rs` | 562 | 27 | DEAD |
| `src/nvidia/src/gpu/acr_load.rs` | 1524 | 272 | DEAD |
| `src/nvidia/src/gpu/acr_load_bar2.rs` | 723 | 140 | DEAD |
| `src/nvidia/src/gpu/acr_unload.rs` | 885 | 168 | DEAD |
| `src/nvidia/src/gpu/acr_wpr_region.rs` | 250 | 14 | DEAD |
| `src/nvidia/src/gpu/bus_stage.rs` | 885 | 27 | DEAD |
| `src/nvidia/src/gpu/clock_gating.rs` | 744 | 44 | DEAD |
| `src/nvidia/src/gpu/clock_gating_providers.rs` | 1344 | 37 | DEAD |
| `src/nvidia/src/gpu/falcon_imem.rs` | 101 | 12 | DEAD |
| `src/nvidia/src/gpu/falcon_ls_start.rs` | 844 | 108 | DEAD |
| `src/nvidia/src/gpu/fan_cooler.rs` | 243 | 3 | DEAD |
| `src/nvidia/src/gpu/fecs_mailbox.rs` | 202 | 19 | DEAD |
| `src/nvidia/src/gpu/firmware_pack.rs` | 326 | 39 | DEAD |
| `src/nvidia/src/gpu/firmware_signature.rs` | 92 | 16 | DEAD |
| `src/nvidia/src/gpu/firmware_unpack.rs` | 442 | 91 | DEAD |
| `src/nvidia/src/gpu/fsp.rs` | 794 | 66 | DEAD |
| `src/nvidia/src/gpu/gddr5x_timings.rs` | 989 | 79 | DEAD |
| `src/nvidia/src/gpu/gm107_clock.rs` | 566 | 20 | DEAD |
| `src/nvidia/src/gpu/gmmu_fault_buffer_size.rs` | 180 | 1 | DEAD |
| `src/nvidia/src/gpu/gp100_inforom.rs` | 855 | 100 | DEAD |
| `src/nvidia/src/gpu/gpu_arch.rs` | 180 | 11 | DEAD |
| `src/nvidia/src/gpu/gr_fecs_start.rs` | 685 | 105 | DEAD |
| `src/nvidia/src/gpu/gr_images.rs` | 91 | 6 | DEAD |
| `src/nvidia/src/gpu/gr_init.rs` | 749 | 151 | DEAD |
| `src/nvidia/src/gpu/gr_level.rs` | 364 | 43 | DEAD |
| `src/nvidia/src/gpu/gr_load.rs` | 139 | 4 | DEAD |
| `src/nvidia/src/gpu/gr_load_sequence.rs` | 947 | 169 | DEAD |
| `src/nvidia/src/gpu/gr_netlist.rs` | 80 | 15 | DEAD |
| `src/nvidia/src/gpu/gr_unload.rs` | 183 | 24 | DEAD |
| `src/nvidia/src/gpu/gr_zbc.rs` | 259 | 55 | DEAD |
| `src/nvidia/src/gpu/gsp_hs_falcon.rs` | 3653 | 429 | DEAD |
| `src/nvidia/src/gpu/gsp_msgq.rs` | 4674 | 379 | DEAD |
| `src/nvidia/src/gpu/gsp_transport.rs` | 2424 | 160 | DEAD |
| `src/nvidia/src/gpu/gv100_access.rs` | 77 | 1 | DEAD |
| `src/nvidia/src/gpu/gv100_pmu_tables.rs` | 1467 | 554 | DEAD |
| `src/nvidia/src/gpu/gv100_stall.rs` | 413 | 5 | DEAD |
| `src/nvidia/src/gpu/gv11b_acr.rs` | 1051 | 145 | DEAD |
| `src/nvidia/src/gpu/gv11b_fb.rs` | 740 | 19 | DEAD |
| `src/nvidia/src/gpu/gv11b_fw.rs` | 754 | 14 | DEAD |
| `src/nvidia/src/gpu/gv11b_gr.rs` | 640 | 26 | DEAD |
| `src/nvidia/src/gpu/inforom_spi.rs` | 716 | 72 | DEAD |
| `src/nvidia/src/gpu/level_guard.rs` | 209 | 7 | DEAD |
| `src/nvidia/src/gpu/lsf_entry.rs` | 507 | 44 | DEAD |
| `src/nvidia/src/gpu/lsf_image.rs` | 190 | 33 | DEAD |
| `src/nvidia/src/gpu/lsfm_mask.rs` | 704 | 97 | DEAD |
| `src/nvidia/src/gpu/maxwell_clock.rs` | 426 | 42 | DEAD |
| `src/nvidia/src/gpu/mc_load.rs` | 285 | 8 | DEAD |
| `src/nvidia/src/gpu/mc_reset.rs` | 732 | 38 | DEAD |
| `src/nvidia/src/gpu/memsys_zbc.rs` | 644 | 156 | DEAD |
| `src/nvidia/src/gpu/msgq_gmc.rs` | 712 | 87 | DEAD |
| `src/nvidia/src/gpu/msix.rs` | 320 | 30 | DEAD |
| `src/nvidia/src/gpu/nafll_clock.rs` | 112 | 6 | DEAD |
| `src/nvidia/src/gpu/nvdec_hs_inputs.rs` | 325 | 4 | DEAD |
| `src/nvidia/src/gpu/nvdec_hs_run.rs` | 1107 | 214 | DEAD |
| `src/nvidia/src/gpu/nvkv.rs` | 1904 | 298 | DEAD |
| `src/nvidia/src/gpu/pmgr_i2c.rs` | 995 | 45 | DEAD |
| `src/nvidia/src/gpu/pmu_bar2.rs` | 789 | 152 | DEAD |
| `src/nvidia/src/gpu/pmu_command_memory.rs` | 144 | 27 | DEAD |
| `src/nvidia/src/gpu/pmu_events.rs` | 152 | 9 | DEAD |
| `src/nvidia/src/gpu/pmu_fbq.rs` | 936 | 139 | DEAD |
| `src/nvidia/src/gpu/pmu_irq_service.rs` | 167 | 32 | DEAD |
| `src/nvidia/src/gpu/pmu_level.rs` | 596 | 28 | DEAD |
| `src/nvidia/src/gpu/pmu_ls_start.rs` | 603 | 118 | DEAD |
| `src/nvidia/src/gpu/pmu_pmgr.rs` | 1040 | 57 | DEAD |
| `src/nvidia/src/gpu/pmu_reply.rs` | 155 | 4 | DEAD |
| `src/nvidia/src/gpu/pmu_unload.rs` | 169 | 20 | DEAD |
| `src/nvidia/src/gpu/pmu_volt.rs` | 1160 | 73 | DEAD |
| `src/nvidia/src/gpu/rc_recovery.rs` | 1292 | 1 | DEAD-TIER2 |
| `src/nvidia/src/gpu/register_aperture.rs` | 116 | 4 | DEAD |
| `src/nvidia/src/gpu/rom.rs` | 340 | 18 | DEAD |
| `src/nvidia/src/gpu/rom_bit.rs` | 1594 | 8 | DEAD |
| `src/nvidia/src/gpu/rom_dcb.rs` | 734 | 19 | DEAD |
| `src/nvidia/src/gpu/rom_descriptors.rs` | 408 | 42 | DEAD |
| `src/nvidia/src/gpu/rom_validate.rs` | 330 | 14 | DEAD |
| `src/nvidia/src/gpu/stage.rs` | 195 | 9 | DEAD |
| `src/nvidia/src/gpu/timer/delay.rs` | 174 | 4 | DEAD |
| `src/nvidia/src/gpu/timer/init.rs` | 137 | 11 | DEAD |
| `src/nvidia/src/gpu/vbios_devinit.rs` | 1691 | 175 | DEAD |
| `src/nvidia/src/gpu/video_falcon.rs` | 378 | 19 | DEAD |
| `src/nvidia/src/gpu/wpr_blob.rs` | 1013 | 154 | DEAD |
| `src/nvidia/src/mmu/bar2.rs` | 341 | 1 | DEAD |
| `src/nvidia/src/mmu/engine_cache.rs` | 560 | 33 | DEAD |
| `src/nvidia/src/mmu/engine_discovery.rs` | 986 | 84 | DEAD |
| `src/nvidia/src/mmu/placement.rs` | 1608 | 202 | DEAD |
| `src/nvidia/src/mmu/pramin.rs` | 320 | 19 | DEAD |
| `src/nvidia/src/profile/gmc_keys.rs` | 325 | 10 | DEAD |

## Appendix B: files that mostly go dead (under half their code survives)

| File | Lines | Code lines today | Code lines TU102-only |
|---|---:|---:|---:|
| `src/nvidia/kernel/gsp_bringup.rs` | 6272 | 1038 | 37 |
| `src/nvidia/kernel/gsp_bringup/ga102_boot.rs` | 4075 | 864 | 17 |
| `src/nvidia/kernel/adapter_start.rs` | 3545 | 791 | 59 |
| `src/nvidia/src/mmu/bar1_setup.rs` | 2377 | 567 | 5 |
| `src/nvidia/src/rmapi/nvml_ctrl.rs` | 6028 | 837 | 304 |
| `src/nvidia/src/gpu/gsp_gmc.rs` | 2440 | 437 | 1 |
| `src/nvidia/src/gpu/hbm_clock.rs` | 4923 | 386 | 25 |
| `src/nvidia/kernel/nvdec_bringup.rs` | 1249 | 204 | 1 |
| `src/nvidia/src/gpu/gsp_boot.rs` | 2614 | 211 | 39 |
| `src/nvidia/src/mmu/bar2_setup.rs` | 975 | 195 | 23 |
| `src/nvidia/src/gpu/gsp_rpc.rs` | 2130 | 176 | 10 |
| `src/nvidia/src/gpu/gr_golden.rs` | 2698 | 168 | 7 |
| `src/nvidia/src/gpu/nvlink_gv100.rs` | 2050 | 174 | 22 |
| `src/nvidia/src/gpu/gv100_p0_boost.rs` | 3333 | 193 | 70 |
| `src/nvidia/src/gpu/gv100_ce_scrub.rs` | 2011 | 216 | 107 |
| `src/nvidia/kernel/device_software.rs` | 509 | 117 | 37 |
| `src/nvidia/src/gpu/legacy_hal.rs` | 3226 | 122 | 52 |
| `src/nvidia/src/mmu/vram.rs` | 1744 | 73 | 6 |
| `src/nvidia/kernel/pf_software.rs` | 620 | 100 | 45 |
| `src/nvidia/src/gpu/chip_arch.rs` | 1876 | 103 | 50 |
| `src/nvidia/src/gpu/display.rs` | 1085 | 84 | 40 |
| `src/nvidia/src/rmapi/providers/kernel_ce.rs` | 557 | 65 | 28 |
| `src/nvidia/src/gpu/pf_construct.rs` | 360 | 36 | 1 |
| `src/nvidia/src/gpu/gsp_sequencer.rs` | 403 | 33 | 7 |
| `src/nvidia/src/rmapi/abi.rs` | 302 | 27 | 3 |
| `src/nvidia/kernel/registry.rs` | 394 | 35 | 12 |
| `src/nvidia/kernel/bar2_io.rs` | 72 | 25 | 3 |
| `src/nvidia/src/gpu/gsp_ucode.rs` | 337 | 14 | 1 |
| `src/nvidia/src/uvm/interface_abi.rs` | 564 | 13 | 1 |
| `src/nvidia/src/profile.rs` | 402 | 11 | 3 |
| `src/nvidia/kernel/register_aperture.rs` | 66 | 10 | 4 |
| `src/nvidia/kernel/system_platform.rs` | 199 | 7 | 2 |
| `src/nvidia/kernel/clock.rs` | 24 | 5 | 1 |
| `src/nvidia/kernel/runtime_threads.rs` | 95 | 6 | 2 |
| `src/nvidia/src/gpu/bar0_poll.rs` | 249 | 5 | 1 |
| `src/nvidia/src/gpu/gsp_resource_profile.rs` | 237 | 7 | 3 |

## Appendix C: files with no code in the kernel module today, by directory

These hold constants, types and tables, or are unreachable from the module's exports. Some data here is still used by live code, so each removal needs a build check.

| Directory | Files | Lines |
|---|---:|---:|
| `src/nvidia/src/gpu/` | 145 | 68666 |
| `src/nvidia/src/uvm/` | 20 | 16205 |
| `src/nvidia/kernel/` | 38 | 13413 |
| `src/nvidia/src/` | 12 | 8547 |
| `src/nvidia/src/mmu/` | 24 | 8314 |
| `src/nvidia/src/hardware/` | 2 | 6720 |
| `src/nvidia/src/profile/v620_85_02/` | 3 | 2310 |
| `src/nvidia/src/profile/v621_73_03/` | 3 | 2310 |
| `src/nvidia/src/rmapi/` | 2 | 2310 |
| `src/nvidia/src/profile/v615_71_09/` | 3 | 2285 |
| `src/nvidia/src/gpu/timeout/config/registry/` | 2 | 1806 |
| `src/nvidia/src/profile/v620_85_02/vectors/` | 7 | 1778 |
| `src/nvidia/src/profile/v621_73_03/vectors/` | 7 | 1778 |
| `src/nvidia/src/profile/v615_71_09/vectors/` | 7 | 1696 |
| `src/nvidia/src/fifo/` | 8 | 1518 |
| `src/nvidia/src/gpu/timeout/config/` | 3 | 895 |
| `src/nvidia/src/gpu/timer/` | 5 | 759 |
| `src/nvidia/src/profile/` | 3 | 507 |
| `src/nvidia/src/gpu/vbios_devinit/` | 1 | 438 |
| `src/nvidia/src/gpu/fake_gsp/` | 1 | 408 |
| `src/nvidia/src/fifo/lpwr/` | 2 | 355 |
| `src/nvidia/src/rmapi/providers/` | 3 | 274 |
| `src/nvidia/src/controls/` | 1 | 184 |
| `src/nvidia/src/compute/` | 1 | 156 |
