# BAR1 level: progress log (agent task of 2026-11-20)

Task: the original's BAR1 setup on GV100 as a core module with oracles and a bring-up level
(`bringup_bar1`), see the task brief in the main session. Entries are appended after each sub-step.

## 2026-11-20 (start)
- done: read CLAUDE.md, HANDOFF (top to "Where to resume" + approved steps), BRIEF.md, memory.md,
  rmapi-implementation-notes 10.7, rmapi-memory-mapping-notes 5, mmu/bar2_setup.rs, placement.rs (later
  requests), tools/check_gpu_bar2_setup_binary.py, tools/check_gpu_falcon_vaspace_binary.py (the model for
  the BAR1 harness: it already runs `_nv060601rm`, `_nv040832rm`, `_nv026096rm` on the BAR2 fixture),
  `bar2_bringup`/`upper_levels`/`direct_bringup` in kernel/adapter_start.rs.
- nothing edited in src/, tools/ or kernel-open/ yet.
- next: REA assembly reading of `_nv039597rm`, `_nv039462rm`, `_nv039293rm`, `_nv039290rm`, the map/unmap
  entry points, USERD preallocation `_nv040366rm`/`_nv040417rm`, and the unload bodies; then the transcript
  attribution of lines 165442-165465 and the b3-bar12-rle window.

## 2026-11-20 01:45 UTC — REA reading done (nothing edited in src/ yet)
Assembly-level [A] (REA `procedure_assembly` for `_nv039597rm`, `_nv039462rm`; relocation-aware objdump for the rest):
- KernelBus PostLoad `_nv039597rm`: skips BAR1 when GPU+69e4 == 4 or KernelBus+acf5 != 0; else KernelBus+470
  `_nv039462rm(gpu, kbus, gfid 0)`; then P2P (skipped for one GPU), KernelBus+4f8 only if +ad04, `_nv039639rm`.
- `_nv039462rm`: return 0 if bar1.pVAS (+5e0) set; length = KernelBus+5d0 (set by `_nv039375rm` from the PCI BAR1
  size KernelBus+558, shrunk only by registry RMBar1ApertureSizeMB; BAR sizes: `_nv039440rm` reads +550+8n, count
  +50c); `_nv060601rm(vmm, 0x90f1, 0, 1<<GPU+c9c, 0, length-1, 0,0,0, flags 0x04080081, &pVAS)`; reuse database
  `_nv054078rm(kbus+600, .., map cb _nv013915rm, unmap cb _nv013916rm)`, two maps (+658 size 0x38, +678 size 8);
  heap range [0, length-0x1001] (pVAS vtable +90 -> heap +48); +5d8 = length-0x1001; assert length <= PCI size;
  console only if +acba; mailbox KernelBus+1f0 `_nv039280rm` unless KernelBif+350 == 1 or both +331/+332 set
  (GV100 properties: both 0) : vaspace alloc 0x80000 bytes align 0x10000 limit min(length-0x1001, 0x3ffffffff);
  +2c0/+2c8 static BAR1 stubs (0x56); KernelBus+498 `_nv039293rm`; +198; GPU+e28 = 0.
- `_nv039293rm`: `_nv040832rm(kgmmu, bar1 instblk desc, pVAS, 0xffffffff, zeroed params)`; KernelBus+4a8(gpu,kbus,1);
  `_nv039553rm`; KernelBus+4e8 `_nv039290rm`.
- `_nv039290rm`: aperture `_nv040817rm` 1 -> 0, 3 -> 0x30000000, 4 -> 0x20000000, else 0x40;
  W 0x1704 = (instBlockBase >> 12 & 0x0fffffff) | target | 0x80000000; `_nv049631rm`; return 0 without polling if
  GPU+917 / word +918 / +926; else timeout start, loop { R 0x1710; done when & 3 == 0; if last check was 0x65
  return 0x65; check (line 0x1b8a); spin }.
- Teardown: KernelBus PreUnload `_nv039601rm`: when flags bit 0 clear and GPU+69e4 != 1: `_nv039357rm(gpu,kbus,0)`
  (free mailbox VA through pVAS vtable +40, console unmap, `_nv060602rm` destroy, reuse db and maps) then
  KernelBus+478 `_nv039617rm`: R 0x1704, W 0x1704 = value & 0x4fffffff (no poll).
- USERD: KernelFifo PostLoad `_nv040427rm`: `_nv040366rm` (descriptor channels << 9 bytes, align 0x200, tag 0x72,
  page size 4 KiB through MemoryManager+358, `_nv039501rm` map with flags 0x24|0x480 = 0x4a4) then
  KernelFifo+208 `_nv040417rm(gpu,kfifo,1,offset)`: W 0x2254 = enable ? (offset>>12 & 0x0fffffff)|0x10000000 : 0.
  PreUnload `_nv040428rm`: +208(gpu,kfifo,0,0) -> 0x2254 = 0. The 0x10000000 at line 140934 is the same setter
  called with offset 0 by the FIFO-lite bring-up `_nv028064rm` during the ACR bootstrap (before BAR1 exists);
  141004 clears it; 167137 is the PostLoad value. 0x2254 has exactly these three writes in the transcript.
- Map entry points: KernelBus+480 `_nv039502rm` (kbusMapFbAperture: flags bit 9 -> direct `_nv013917rm` ->
  `_nv026096rm`; else reuse database `_nv054079rm`), single-range wrapper `_nv039501rm`; unmap KernelBus+488
  `_nv039630rm`, wrapper `_nv039629rm`.
Transcript [T]: BAR1 instance block zero fill is `Z 2 0 4096` at 217483.852656 (KernelBus InitLocked,
`_nv044030rm`), i.e. the block is mapped at BAR2 offset 0 from then on; BAR1 levels are mapped at BAR2 0x250000,
0x251000, 0x252000 (entries at 0xfaf280/288/290), PD1 gets 512 bytes (64 sparse entries), then lines 165457-165465.
0x7fdf77000: CE-lite channel instance block (140982), then SEC2 HS space root (141xxx), then free again; at
PostLoad the PMU holds 0x7fdf7e000 (instance) and 0x7fdf7d000..78000 (six levels), so 77/76/75 are the next
three 4 KiB requests = BAR1 PD3/PD2/PD1.
- next: write tools/check_gpu_bar1_setup_binary.py (base: exec pieces of check_gpu_bar2_setup_binary.py and the
  fixture replacements of check_gpu_falcon_vaspace_binary.py), entry `_nv039462rm`, then maps through
  `_nv039502rm`, unmaps `_nv039630rm`, destroy `_nv039357rm` + `_nv039617rm`.

## 2026-11-20 03:00 UTC — harness runs the original; walker rules derived (src/ still untouched)
- done: NEW tools/check_gpu_bar1_setup_binary.py (not yet in Makefile/validate list; has `--script "<steps>"` probe
  mode, see the docstring of `script`). It executes `_nv044030rm` (instance block zero fill), `_nv039375rm`,
  `_nv039462rm` (whole kbusInitBar1 incl. vmmCreateVaspace, sparsify, mailbox, `_nv039293rm`, bind), maps through
  `_nv039501rm`/`_nv039502rm`, unmaps `_nv039629rm`/`_nv039630rm`, `_nv040417rm`, PreUnload `_nv039601rm`
  (destroy + unbind). All return 0 on the traced inputs and the event order equals the transcript windows
  (BAR0 165442-165465, 167098-167137; BAR2 extents at 217520.5437-.6442 and 217521.3469-.4318), checked by eye;
  the automatic comparison is still to be written into the harness.
- facts from the emulation [E]: level request = tag 0xb0, 0x1000 bytes, align 0x1000, 4 KiB pages
  (`placement::PAGE_LEVEL_REQUEST`); 64 KiB page tables are 0x100-byte pieces of a 4 KiB page the walker callback
  `_nv013506rm` splits into 16 (taken from offset 0xf00 downward; each request first allocates a fresh page and
  releases it again when a piece is free); every BAR1 mapping covers whole 64 KiB groups (a 4 KiB object gets 16
  PTEs); map = [sparsify the VA range: rewrite existing table entries] + invalidate 0x80000005 + [levels, entries]
  + invalidate 0x800000c5 + two bus flushes; unmap writes sparse entries (8) and frees an emptied 4 KiB table;
  PD0 pages and 64 KiB tables stay until destroy; destroy zeroes level by level; unbind = R 0x1704, W & 0x4fffffff.
- next: (1) finish the harness: case list (init variations, polls, failures, map/unmap scripts incl. seeded random
  ones), transcript comparison, oracle target/gpu-stage/original-bar1-setup.txt + reports/gpu-bar1-setup-original.json;
  (2) NEW src/nvidia/src/mmu/bar1_setup.rs + bar1_setup_tests.rs (model below pmu_bar2.rs style), then `pub mod`
  line in mmu.rs; (3) placement: new fn for the three directories; (4) kernel level `bringup_bar1`.

## 2026-11-20 01:37 UTC — oracle harness complete (earlier entry times were estimates; this one is the clock)
- done: tools/check_gpu_bar1_setup_binary.py writes target/gpu-stage/original-bar1-setup.txt (220 rows: v100 1,
  init 34, second 1, poll 55, fail 9, map 16, random 96, unload 3, unbind 5; SHA-256 218273ba...0ae07c, 61 s) and
  reports/gpu-bar1-setup-original.json. Built-in transcript comparison passes: zero fill 5 BAR0 (138651-138655) +
  4 BAR2 extents; bring-up 24 BAR0 (165442-165465) + 27 BAR2; USERD 40 BAR0 (167098-167137) + 46 BAR2.
  Row format: `kind;script;statuses;events`; the script language is documented in `script()`.
- not covered (written in the harness): allocation failure before reuse of a free 0x100 piece (emulation reads
  unmapped memory), more than 16 page-table pieces, console, VF, SLI.
- nothing in src/ or kernel-open/ edited yet. Tree state: only tools/check_gpu_bar1_setup_binary.py,
  reports/gpu-bar1-setup-original.json and this file are new.
- next: NEW src/nvidia/src/mmu/bar1_setup.rs + bar1_setup_tests.rs (replay of every row), `pub mod bar1_setup;`
  in src/nvidia/src/mmu.rs only when the file compiles; placement function for the three directories.

## 2026-11-20 07:50 UTC — resumed after usage limit and clean reboot
- state found: src/nvidia/src/mmu/bar1_setup.rs exists (written 01:42, never compiled, NOT registered in mmu.rs; its
  `mod tests` line names bar1_setup_tests.rs which does not exist yet). Harness, oracle and original report intact.
  Levels 8 and 9 passed on hardware meanwhile (module cde5dc27...); hardware facts: PMU root page 0x7fdf7d, SEC2
  instance 0x7fdf78, HS image 0x7fdf79.
- decisions taken: (a) 0x7fdf77000 is used three times in sequence in the original's first open: CE-lite channel
  instance block (line 140982, released), SEC2 HS space root (released after the HS run), then BAR1 root at PostLoad
  (PMU then holds 7e and 7d..78, so 77/76/75 are the highest free pages). (b) kernel option `bringup_bar1=1`,
  needs bringup >= 4; the step runs while BAR2 is bound, after the upper levels returned, before the BAR2 teardown.
- next: write src/nvidia/src/mmu/bar1_setup_tests.rs (row replay; script language of the harness), add
  `pub mod bar1_setup;` to mmu.rs, compile, iterate until all 220 rows replay.

## 2026-11-20 08:25 UTC — core module complete and registered
- done: src/nvidia/src/mmu/bar1_setup.rs (+ bar1_setup_tests.rs), `pub mod bar1_setup;` in mmu.rs,
  `placement::bar1_levels` + `BAR1_LEVELS` appended to placement.rs (nothing existing changed).
  `NV_RS_BAR1_SETUP_ORACLE=$PWD/target/gpu-stage/original-bar1-setup.txt cargo test -p nv-rs-core --lib
  mmu::bar1_setup -- --include-ignored`: 4 passed; replay = 220 rows, 207,002 events equal, 5 rows followed only up
  to a failed mapping, 7 rows refused inputs (aperture not a multiple of 512 MiB: 3; GPU lost/reset bytes: 4).
  Non-ignored: `traced_setup_is_reproduced` (BAR0 165442-165465 + 167098-167137, BAR2 extents of the bring-up,
  levels 0x7fdf77000/76000/75000 from the placement chain), `bar1_levels_follow_the_pmu_levels_on_the_traced_heap`,
  `inputs_and_refusals`.
- next: clippy on nv-rs-core; kernel: `bringup_bar1` module parameter (kernel-open C: parameter + accessor +
  `nv_rs_pci_bar1_*` adapter), `src/nvidia/kernel/bar1_bringup.rs`, call from `bar2_bringup` after the upper levels;
  then tools/run_hardware_first_open.py + tools/bringup_verdict.py, Makefile check line, reports, memory.md section.

## 2026-11-20 08:55 UTC — kernel wiring written (not yet built/validated)
- done: kernel-open/nvidia/pci_adapter.c/.h (`nv_rs_pci_bar1_bytes/map/unmap/read32/write32`), gpu_owner.c (module
  parameter `bringup_bar1`, accessor `nv_rs_bringup_bar1`), gpu_bridge.h prototype; NEW src/nvidia/kernel/bar1_bringup.rs
  (notes 4231xxxx); lib.rs `mod bar1_bringup;`; src/nvidia/Makefile dependency; adapter_start.rs: `bar2_bringup` takes
  `bar1: Option<&mut Option<Result<(), i32>>>` and calls `bar1_bringup::run` after `upper_levels`, before the BAR2
  teardown; `direct_bringup` reads the parameter and adds the result last. core: DIRECTORIES 2, TABLES 8 (Space 2.5 KiB).
- next: `make modules`, `make -C src/nvidia audit-codegen`; tools/run_hardware_first_open.py + tools/bringup_verdict.py;
  Makefile `check:` lines for the harness and the ignored test; reports/gpu-bar1-setup-validation.json; memory.md
  section; tools/validate_all.sh.

## 2026-11-20 09:35 UTC — core data model rewritten for the kernel build rules
- finding: the kernel module check (tools/check_kernel_module.py, run by `make modules`) forbids GOT relocations
  (memcpy/memset calls) and stack frames over 1024 bytes. The first core model (Option arrays, 512-byte directory
  copies, 2.5 KiB Space on the stack) violated both. Rewritten: bitmaps per directory/table, no struct over 64 bytes
  copied, `Space` all integers/bools (zero pattern = `Space::new` of zeroed inputs), `Space::set_inputs`; the kernel
  keeps the Space in zeroed `Storage`. `make modules` now: no GOT relocations; my frames are small. The check still
  fails on `rmapi::channel::Table::stop_channel` (1176-byte frame): the other agent's file, mid-edit; also their
  channel_tests.rs does not compile right now, so `cargo test -p nv-rs-core --lib` cannot build. Wait and rerun.
- the oracle replay must be rerun on the rewritten module as soon as the test target builds (it passed 220 rows /
  207,002 events on the first model).
- next: tools/run_hardware_first_open.py + tools/bringup_verdict.py (+ post_reboot.sh if it filters options),
  Makefile check lines, reports/gpu-bar1-setup-validation.json, memory.md section, validate_all.

## 2026-11-24 [coordinator] checkpoint after the agent was stopped
- Host mock gained pci_iomap_range; tests/vm/rust_backing.rs declares bar1_bringup; tree validates 30/30. Nothing else of the remaining list was done: oracle replay on the rewritten module, tool decoding/verdict, Makefile lines, validation report, memory.md section, placement conflict, risk statement.
