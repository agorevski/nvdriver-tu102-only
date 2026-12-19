# UVM slice 2: progress log

Task: the RM side both UVM options share (`rm_gpu_ops_*` for the workload's path), under
`src/nvidia/src/uvm/` and `tools/check_uvm_*`. Each entry: done / in flight / exact next action.
A reader resuming after a reboot starts from the last entry.

## 2026-11-19, entry 1
- Done: read CLAUDE.md, HANDOFF.md (to "Where to resume" and the bullets after), BRIEF.md, uvm.md,
  uvm.json (head), rmapi-implementation-notes.md sections 8-9, slice-1 code (`uvm/gpu_ops.rs`,
  `gpu_ops_tests.rs`) and `tools/check_uvm_gpu_ops_binary.py`, `tools/rmapi_binary_emulator.py`.
- In flight: reading `tools/check_rmapi_binary.py` (what constructed objects it offers) and the
  public `nv_gpu_ops.c` for the 14 entry points.
- Nothing edited yet; tree as found.
- Next: read fifo.md, graphics.md, memory.md, `uvm/va_space.rs` Backend trait; then REA on
  `_nv046795rm` (device_create) and start a new harness `tools/check_uvm_gpu_ops2_binary.py`.

## 2026-11-19, entry 2
- Done: read public `nv_gpu_ops.c` for all 14 entry points and the decompiled `_nv046795rm`
  (device_create), `_nv046796rm` (+ helpers `_nv030305rm`/`06`/`07`, `_nv046858rm`/`59`),
  `_nv046800rm` (dup_address_space). New harness file `tools/check_uvm_gpu_ops2_binary.py`
  (skeleton only, runs in 4 s): builds the original's own GPU + user client/device/subdevice
  through `check_rmapi_binary.GpuSequence`, replaces `rmapiGetInterface` by recording tables
  whose slots either answer from the case ("canned") or enter the original slot function
  ("real"). Verified: deep `create_session` gives client 0xc1d00003; deep `device_create` runs
  the original device/subdevice allocation (handles 0xcaf00000/1) and needs canned replies for
  0x274, class 0xc361 + MapToCpu (flags 2 = write-only, executed), 0x20801303.. (fixture has no
  heap). Scratch probe: scratchpad/probe1.py (not needed again).
- No Rust file touched yet. Tree compiles as found.
- Design decided: Rust adds `Interface` selection + dup/map/unmap to `RmApi` with default
  bodies, an `Objects` provider for the direct object reads (CliSetGpuContext, resource refs,
  VA space, memory, channel views), new modules `uvm/device.rs`, `uvm/address_space.rs`,
  `uvm/external_ptes.rs`, `uvm/channel.rs`; tests `uvm/gpu_ops2_tests.rs` replay
  `target/uvm/original-gpu-ops2.txt`.
- Next: finish device_create cases in the harness (canned: 0x2080012f, 0x20803001, 0x20801303,
  0x20801320, 0x20800188, 0x20801354, class list, 0x90e6, 0x90e60101, 0x7e, 0x20800301), then
  write `uvm/device.rs`.

## 2026-11-19, entry 3
- Done: `device_create` / `device_destroy`. Rust `src/nvidia/src/uvm/device.rs`,
  `uvm/objects.rs` (provider trait `Objects`), `RmApi` extended in `gpu_ops.rs` (interface
  selection, dup, map, unmap; defaults keep slice 1 unchanged), test
  `uvm/gpu_ops2_tests.rs`. Harness `tools/check_uvm_gpu_ops2_binary.py` writes
  `target/uvm/original-gpu-ops2.txt`: 105 cases / 140 operations / 1,927 RM API requests,
  Rust replay passes with no mask (`NV_RS_UVM_GPU_OPS2_ORACLE=... cargo test -p nv-rs-core
  --lib uvm::gpu_ops2_tests -- --include-ignored`). Tree compiles.
- Findings so far (to go into uvm.md): deep execution of set_page_directory on the user's
  externally owned VA space (both apertures) issues `0x801813` on interface 4 and touches no
  register; second call 0x56; unset `0x801814` no register; `_nv034568rm` stores the root
  memdesc at GVAS+0xf8 only (decompiler; assembly check pending). Usermode region MapToCpu
  flags = 2 (write-only), 64 KiB. Failed device_create destroys the usermode region twice.
  `os_page_shift`/`os_page_mask` must be set in the fixture (done in `World`).
- Not yet done: ENTRY_POINTS still lists device_create as refused (update at the end with the
  test `entry_point_table_is_sorted...`); Makefile; report; uvm.md.
- Next: address space group in the harness (`dup_address_space`, `address_space_create`,
  `set/unset_page_directory`, `address_space_destroy`) then `uvm/address_space.rs`.

## 2026-11-19, entry 4
- Done: address-space group. Rust `uvm/address_space.rs` (dup_address_space,
  address_space_create, address_space_destroy, set_page_directory, unset_page_directory),
  `Locks` trait in `uvm/objects.rs`, status codes added to `uvm/status.rs`. Harness has
  `address_space_cases` (lock set observed at `_nv014211rm`/`_nv014212rm`, failure injectable).
  Record now 173 cases / 387 operations / 3,629 requests; Rust replay passes, three seeded
  mutations in address_space.rs each failed it (file restored, hash equal).
- Evidence gathered (write into uvm.md): REA `procedure_assembly _nv034568rm`
  (gvaspaceExternalRootDirCommit): externally owned branch at 0x61b73e8..0x61b7411 only
  stores the root memdesc at GVAS+0xf8 (when +0xf6 set and `_nv031390rm`(gpu) false, else
  0x40); the only TLB invalidate (vtable +0x1d8, action 1) is at 0x61b721b on the
  shared-management path, before the root migration `0x6932540` whose FillEntries/CopyEntries
  callbacks are replaced by 0x61b2ed0/0x61b2fc0. Executed: no register access on set/unset for
  both apertures; second set 0x56 (entry point's own check); destroying the duplicate does NOT
  revoke the directory (next set 0x56); system-memory root goes through
  `nv_register_phys_pages` (1 page), address must be page aligned (0x1f), 0 gives 0x3a; video
  root accepts any address. VA space whose parent is a subdevice: original faults (null Device
  deref after assert 0xaad) -> Rust refuses. `bVidMemAperture` is tested as a byte.
  `address_space_create`: flags 0 / 4 / 0x14; ATS alloc 0x56 on this GPU; shared-management
  commit returns 0x40 in the fixture (no page-table memory) = fixture limit.
- Next: memory group: `_nv046802rm` (dup_memory), `_nv046808rm` (free_duped_handle),
  `_nv046815rm` -> `_nv046816rm` -> `_nv046777rm` (PTE builder). Need fixture Memory objects
  (hook the memory lookup) with memdescs built by the original's memdescCreate/Describe.

## 2026-11-19, entry 5
- Done: `ENTRY_POINTS` marks the seven implemented entry points (test list updated); Makefile
  `check:` has the two slice-2 lines (harness `--check`, replay test); rustfmt on uvm/*.rs;
  clippy clean for uvm (one clippy error remains in another agent's in-flight file
  `src/nvidia/src/gpu/engine_live_support.rs:90`, not touched). Oracle regenerates
  identically: SHA-256 54b8d394e35a1d5a2a67236ac8cc74409e323e5b69f74dd133864c57002fdc4b
  (173 cases, 3,629 requests).
- Read (decompiler): `_nv026760rm` (dupMemory behind `_nv046802rm`), `_nv046808rm`
  (free_duped_handle). Plan for the memory group: hook `_nv046819rm`
  (nvGpuOpsGetMemoryByHandle) to return a fixture Memory (+0x118 memdesc made by the
  original's memdescCreate `_nv043694rm` / memdescDescribe `_nv043698rm` / SetPageSize
  `_nv043765rm`; parent ref chain +0xb8 -> +0x48 -> +0x18 -> real device ref), DupObject
  canned.
- Not yet written: uvm.md slice-2 section, reports/uvm-slice2-validation.json, Backend
  extension, memory and channel groups.
- Next: locate handlers of 0x20801218/0x20801219/0x2080012b/0x2080012c for answers (c) and the
  PROMOTE_CTX description; then the PTE builder oracle.

## 2026-11-19, entry 6
- Done: memory group. Rust `uvm/external_ptes.rs` (trait `Memory` + `MemoryView` = interface
  required from the memory slice; `build_ptes`, `get_external_alloc_ptes`, `dup_memory`,
  `free_duped_handle`), `Locks` generalized to `acquire(LockSet, client)`. Harness
  `memory_cases` (fixture Memory object returned from memGetByHandle `_nv043666rm`; memdesc by
  the original's memdescCreate/Describe/SetPageSize/SetPteKind; gpuGetGidInfo `_nv030562rm`
  answered by the case). Record: 209 cases / 713 operations / 4,910 requests, SHA-256
  a3c7067c17f4ee2f59bd036239e5fed42c2b684c48d40cfa14e65fd0bbb14605; Rust replay passes with
  no mask; four seeded mutations in external_ptes.rs each failed (file restored identical).
- Findings: GV100 v2 PTE bits executed: VALID 0, APERTURE 2:1 (0 video, 2 system coherent),
  VOL 3, ENCRYPTED 4, PRIVILEGE 5, READ_ONLY 6, ATOMIC_DISABLE 7, address>>12 from bit 8,
  KIND 63:56; 2 MiB = 16-byte entry; VOL = descriptor GPU cache attribute uncached (default
  caching), forced by caching type 1, cleared by 2; mapping types 0/1 atomic, 2 atomic
  disabled, 3 read-only + atomic disabled; device-read-only descriptor refuses types 1/2 with
  0x1d. No register access on the PTE path except the L2 evict for non-volatile system
  memory: reads/writes 0x70000, 0x70010, 0x70004 (= 1 each). bNeedL2InvalidateAtUnmap 0 in
  all cases. Lock sets: PTEs (0xa, 0, session, 3 GPUs), dup_memory (0, 1, session, 3),
  free_duped_handle (2, 1, session, 0). Original crashes for mapping page size 0x8000 (null
  level format) and compression/format requests need real Memory attributes (not generated).
  Unknown PTE kind 6 becomes 0xff on GV100 (assert A1af).
- PROMOTE_CTX `_nv057863rm`, EVICT `_nv057781rm`, STOP `_nv039955rm`, 0x20801219 `_nv058161rm`,
  0x20801218 `_nv058163rm`, 0x20800a32 `_nv058191rm` -> 0x20800a33 `_nv057935rm` ->
  `_nv032909rm` (26 buffer ids) located; decompiler reading only. Context-buffer size
  decomposition of 0xea7000 NOT established (needs Graphics init state; partial values
  executed on the uninitialized Graphics object: id 16 PATCH 0x5000, id 23 FECS_EVENT 0x10000,
  id 24 PRIV_ACCESS_MAP 0x80000, alignment 0x1000 each).
- Not done yet: channel group (retain/bind/stop/release/get_channel_resource_ptes), Backend
  extension, uvm.md section, report JSON, ENTRY_POINTS for the memory group.
- Next: mark memory entry points implemented; write uvm.md section and the report; final
  validation (rustfmt, clippy, cargo test --workspace, harness --check).

## 2026-11-20, entry 7
- Done: `uvm/channel.rs` (get_channel_resource_ptes, release_channel; RetainedChannel),
  `Memory` trait gained `descriptor` / `release_descriptor`; harness `channel_cases`.
  ENTRY_POINTS: 15 implemented (test list updated). Record: 211 cases / 734 operations /
  4,989 requests, SHA-256 742bf6438583745835683d23b728e49e0a3da836bff3fa22e3fd38a4e7ad071c,
  `--check` identical. Validation at this point: rustfmt on uvm/*.rs, clippy workspace clean,
  `cargo test --workspace` 713 passed / 0 failed / 119 ignored, all 19 uvm tests pass with
  their four oracle variables set.
- NOT implemented (stay refused): retain_channel `_nv046857rm`, bind_channel_resources
  `_nv046776rm`, stop_channel `_nv046863rm` (need kernel channel objects; no fixture built).
  Backend extension (va_space::Backend over these functions) not started.
- Next: read `_nv046776rm`/`_nv046863rm`/`_nv046857rm` at decompiler level for the report,
  write uvm.md "Slice 2" section and reports/uvm-slice2-validation.json.

## 2026-11-20, entry 8 (end of this session's work)
- Done: uvm.md section "Slice 2 (2026-11-20)" appended; `reports/uvm-slice2-validation.json`
  written (hashes of the tested sources inside). Final validation: rustfmt clean, clippy
  clean, `cargo test --workspace` 713 passed / 0 failed / 119 ignored, 19 uvm tests with
  oracles, both UVM harnesses `--check` identical.
- Nothing in flight. Tree compiles.
- Left for a next slice, in order: (1) fixture kernel channel + KernelFifo HAL slots in the
  harness, then retain_channel / bind_channel_resources / stop_channel in `uvm/channel.rs`;
  (2) per-buffer context sizes: run `_nv032909rm` ids 0..25 on a Graphics object after
  InitLocked with the four FECS size answers (graphics harness state) to decompose 0xea7000;
  (3) option-B `Backend` over these functions and the capture replay; (4) read the walker's
  default UpdatePdb callback for the shared-management commit.
