# RM API slice 5 (memory objects): progress log

Append-only log for an interruptible task. Each entry: what is done, what is in flight, exact next action.

## 2026-11-19 23:25 UTC — start
- Done: read CLAUDE.md, HANDOFF (to "Where to resume" and beyond), BRIEF, rmapi-userspace.md, rmapi-implementation-notes.md (all), memory.md, rmapi code (mod, escape, gpu, server, node).
- Findings so far: no RM_MAP_MEMORY / 0xc361 / 0x90e6 / 0xd01 body exists in the tree (the "mapping" slice of the plan was never done; slice 4 became VA spaces). No file of this slice exists yet.
- In flight: reading the oracle tools (check_rmapi_binary.py, rmapi_binary_emulator.py, check_gpu_memory_placement_binary.py) and mmu/placement.rs.
- Next action: decide where the client heap oracle lives (RM API fixture vs placement harness) after reading both tools.

## 2026-11-19 23:55 UTC — feasibility settled: RM API fixture carries the original heap and PMA
- Decision: the client oracle lives in the RM API fixture (new tool `tools/check_rmapi_memory_binary.py`, importing `check_rmapi_binary`; own record `target/rmapi/original-rmapi-memory.txt`; existing records untouched). Reason: a 0x40 request needs the resource server, client, device and the constructed MemoryManager, which only that fixture has.
- Established by execution (scratch scripts, not yet in a tool): on the constructed GPU after `sweep` + `kms-preinit`, these original bodies run to status 0 in this order: MemorySystem PreInitLocked HAL body `_nv045895rm` (NOT the wrapper `_nv003981rm`, which the slice-4 notes tried), MemoryManager PreInitLocked `_nv044123rm`, KernelBus PreInitLocked `_nv039599rm`, MemorySystem InitUnlocked `_nv045883rm`, InitLocked `_nv045882rm`, KernelMemorySystem InitLocked `_nv041688rm`, MemoryManager InitLocked `_nv044120rm` (one assertion Aa53). Needed fixtures: `nv_alloc_pages` (fills pte array, priv = backing), `nv_free_pages`, `nv_alloc_kernel_mapping` (returns priv + page*0x1000 + offset), `nv_get_device_memory_config` -> 0x56, plus STAGE_FIXTURES and os_page_size.
- Result: reserved base 0x7fffa0000 / size 0x60000, 3 regions, heap object at MM+0x468, PMA object at heap+0x128, MM+0x41c (PMA initialized) = 1.
- KEY FINDING: client 0x40 allocations do NOT go to heapAlloc; `_nv060578rm` calls `_nv051433rm` (pmaAllocatePages, public source phys_mem_allocator.c) first, then `_nv043803rm`/`_nv060574rm` with the PMA address. Placement is bottom-up first fit in the PMA region, aligned to the page size (2 MiB for sizes >= 2 MiB). With PMA scrub-on-free (pPma+0x298) left set the first request answers 0x40 (scrubber not valid: needs the CE scrubber); the fixture clears that byte. Replies then equal the capture's form (attr 0x11800000, attr2 0x100005, size rounded to 2 MiB, offsets 0, 0x400000, ...; capture starts at 0x400000 because UVM already holds PMA pages).
- 0x3e works in the fixture too (nv_alloc_pages(count, 0x1000, contiguous 0, cache 0 or 2, zeroed 1, unencrypted 0, node -1)); replies equal the capture (attr 0x2a800000/0x4a800000, attr2 9, alignment 0x1000).
- Next action: write `tools/check_rmapi_memory_binary.py` with the above as a `memory_world()` builder + cases; then Rust `rmapi/memory.rs`.

## 2026-11-20 (entry time was not read from the clock) — oracle tool exists; workload case agrees with the capture
- Done: `tools/extract_rmapi_memory_workload.py` + `tools/rmapi_memory_workload.json` (243 requests of the capture's last device: 58 alloc, 5 osdesc, 39 map, 39 unmap, 1 update, 42 control, 59 free); `tools/check_rmapi_memory_binary.py` (MemorySequence world = GPU with the original's heap and PMA; OS fixtures recorded as `os` lines; case `mem-workload`). Record `target/rmapi/original-rmapi-memory.txt`.
- Result: executed original vs captured original: all 58 allocations byte-identical (PMA offsets included, with 4 MiB pre-held as in the capture), 42 controls, 59 frees, 5 osdesc, 38 system-memory maps and unmaps equal. Only difference: the one BAR1 mapping of video memory (0x51 here: no BAR1 address space in the fixture) and its update and unmap.
- Findings: `os_page_mask`/`os_page_shift` must be set in the fixture; a device file must REGISTER_FD the control file before 0x27 (else 0x23); freeing GPU-cacheable system memory (attr2 bit 2) writes 0x70000, 0x70010, 0x70004 = 1 and polls each (hardware touch on free); video memory frees touch nothing; `nv_register_user_pages` gets the lock's page array through *priv_data.
- Three study subagents wrote: `rmapi-memory-mapping-notes.md` (done), `rmapi-channel-slice-requirements.md` (done), `rmapi-memory-constructor-spec.md` (running or done: check the file).
- Next action: add variation cases to the oracle tool (vidmem matrix, PMA random alloc/free, sysmem, 0x50a0 VA heap, map/unmap rules, osdesc), then write `src/nvidia/src/rmapi/memory.rs` and the replay test `memory_tests.rs`.

## 2026-11-20 (entry time was not read from the clock) — oracle record complete (7 cases)
- Done: `tools/check_rmapi_memory_binary.py` cases mem-workload, mem-video-rules, mem-video-placement, mem-system-rules, mem-virtual-rules, mem-mapping-rules, mem-descriptor-rules: 1,136 allocations, 807 frees, 68 controls, 130 maps, 102 unmaps, 7 updates, 73 osdesc, 1,099 recorded OS calls. Record SHA-256 64b7321a...690f9a (may still change if cases are edited). Runs in about 3 minutes. Existing records `original-rmapi.txt` / `original-rmapi-gpu.txt` unchanged (hashes of the slice 4 report).
- Spec from the subagent: `analysis/closed-driver-580/rmapi-memory-constructor-spec.md` (public-source decision spec; [S]).
- In flight: nothing half-edited in the Rust tree (no Rust file touched yet).
- Next action: write `src/nvidia/src/rmapi/memory.rs` (params, validation, page size/alignment, PMA extent model, VA heap, OS provider trait), then hook classes 0x40/0x3e/0x50a0 into `gpu.rs` `Bound::construct`, escapes 0x27/0x4e/0x4f/0x5e and 0xd01 into `node.rs`, and `memory_tests.rs` replaying the record with no mask.

## 2026-11-20 (entry time was not read from the clock) — core module written
- Done: `src/nvidia/src/rmapi/memory.rs` (complete, compiles, 4 unit tests pass; `pub mod memory;` added to `rmapi/mod.rs`); five status constants appended to `rmapi/status.rs`. Tree compiles (`cargo check --workspace --all-targets` clean).
- Known flaw in the oracle case `mapping_rules`: the NV_ESC_RM_UPDATE_DEVICE_MAPPING_INFO requests run after their mapping was already unmapped (all 0x57); reorder (updates before the unmaps of `third`) and regenerate.
- In flight: wiring into `gpu.rs` (Kind::Memory, GpuFacts.video, GpuClasses.memory, Bound.os, construct/destruct/dependant/controls), `server.rs` (client_owner, client_control hook), `node.rs` (execute_with, escapes 0x27/0x4e/0x4f/0x5e, 0xd01). Not yet started when this entry was written: if `cargo check` fails after a reboot, the half-done file is one of those three.
- Next action: finish the wiring, then `src/nvidia/src/rmapi/memory_tests.rs` (record replay, OS events compared line by line).

## 2026-11-20 (entry time was not read from the clock) — wiring done; replay passes for workload, video and system cases
- Done: `gpu.rs` (Kind::Memory, GpuFacts.video, GpuClasses.memory, Bound.os, constructors for 0x40/0x3e/0x50a0/0x71, destruct, dependant, 0xd01, 0x503c0104/5), `server.rs` (Caller.pinned, client_owner, client_control), `node.rs` (execute_with/close_with/gpu_release_with/detach_with, escapes 0x27, 0x4e, 0x4f, 0x5e), `escape.rs` constants, `memory_tests.rs` (record replay; reports all mismatches). Tree compiles.
- Replay state: cases mem-workload, mem-video-rules, mem-video-placement, mem-system-rules pass with no mask; mem-virtual-rules in progress; mapping and descriptor cases not yet looked at.
- Helper scripts (scratchpad, lost on reboot, trivial to rewrite): decode of A lines per field; run of the replay test with `NV_RS_RMAPI_MEMORY_ORACLE=$PWD/target/rmapi/original-rmapi-memory.txt cargo test -p nv-rs-core --lib rmapi::memory_tests -- --include-ignored`.
- Next action: finish virtual rules, mapping rules, descriptor rules; reorder the update requests in the oracle's mapping case and regenerate; then capture replay, Makefile/validate hooks, kernel side, notes, report.

## 2026-11-20 (entry time was not read from the clock) — the whole memory record is reproduced with no mask
- Done: oracle regenerated (virtual sweeps on lazy requests, mapping updates before unmaps): 1,168 allocations, 895 frees, 68 controls, 130 maps, 102 unmaps, 11 updates, 73 osdesc, 1,099 OS calls. `rmapi::memory_tests::original_memory_record` passes: every reply byte, destruction order and OS call.
- Rules found on the way (all in the code comments): PMA alignment must be a power of two; FORCE_REVERSE_ALLOC allocates top-down; PROTECTED video memory is NO_MEMORY; sysmem PROTECTED is classified as framebuffer for attributes; COMPR aligns to 64 KiB, REQUIRED is 0x56 for sysmem; depth type 0x1f; a non-lazy virtual reservation whose page-table reservation fails LEAKS its VA range (original bug, reproduced); USE_BEGIN_END range smaller than the size makes a range-less object (swallowed failure); dependants on the same pending-free list are freed for good, others invalidated (server.rs changed); update-mapping refuses the client as device handle (0x33).
- Next action: run the full rmapi test set for regressions (gpu_tests with the server change), capture replay extension, Makefile + validate_all hook, kernel side (provider over C adapters) + guest test, notes section 10, report JSON.

## 2026-11-20 (entry time was not read from the clock) — capture replay extended and passing
- Done: `replay_tests.rs` replays the capture's memory requests: 1,395 requests compared (903 before): 76 x 0x3e, 32 x 0x40 (offsets exact, with 4 MiB seeded as held by UVM), 16 x 0x50a0, 10 x 0x71 through the device node, 78 maps, 78 unmaps, 2 updates, 78 x 0xd01, 2+2 P2P vidmem controls, 118 frees. Mask unchanged (216 IN_USE bits). Inputs taken from the capture: mapping addresses (host physical / BAR1), the 4 MiB pre-held range, the allocator region (from the oracle world).
- All rmapi tests pass: oracle_tests, gpu_tests (439/260/307 unchanged), memory_tests, replay_tests.
- Next action: Makefile target lines for the memory oracle and test (after the existing rmapi lines ~158-164) and `tools/extract_rmapi_memory_workload.py --check`; kernel provider (OsMemory over C adapters) + guest test (delegated to a subagent: check `git status`/progress before redoing); notes section 10 in rmapi-implementation-notes.md; reports/rmapi-slice5-validation.json; tools/validate_all.sh.

## 2026-11-20 (entry time was not read from the clock) — Makefile hooks, clippy and fmt clean; kernel side delegated
- Done: Makefile (three lines after the rmapi replay line: workload extract --check, memory oracle, memory_tests); clippy -D warnings clean; `cargo fmt --all -- --check` clean; [A] confirmations by capstone on the relocated object (call order in `_nv060578rm`: `_nv051433rm` at +0xef9 before `_nv043803rm` +0x13d5 and `_nv060574rm` +0x1405; power-of-two test in `_nv051433rm` +0x272) and REA Ghidra `procedure_assembly` of `_nv043790rm` (alignment rule; COMPR is attr bits 13:12, `test r12d, 0x3000`).
- In flight: a subagent implements the kernel OsMemory provider and the guest test (its own log: analysis/closed-driver-580/rmapi-memory-kernel-progress.md). It may have files mid-edit under src/nvidia/kernel/, kernel-open/nvidia/, tests/vm/.
- Next action (parent): write section 10 of rmapi-implementation-notes.md and reports/rmapi-slice5-validation.json; when the subagent reports, run tools/validate_all.sh and the Makefile rmapi lines; final report.

## 2026-11-20 00:45 UTC — notes written; correction of this log's timestamps
- Correction: the times of the earlier 2026-11-20 entries were estimates, not clock readings, and were wrong (the whole task so far ran from 2026-11-19 23:18 UTC to this entry); they are replaced by a marker. The order of the entries is correct.
- Done: section 10 of analysis/closed-driver-580/rmapi-implementation-notes.md (10.1-10.7, 10.9; 10.8/10.10 kernel exposure pending) and the three rows of the command table in 6.5.
- In flight: kernel-side subagent (see rmapi-memory-kernel-progress.md if it exists).
- Next action: reports/rmapi-slice5-validation.json; after the subagent: tools/validate_all.sh, the Makefile rmapi lines, 10.10, final report.

## 2026-11-20 00:52 UTC — oracles regenerated, fault injection done
- Done: all RM API oracle tools rerun: memory record regenerated identically (--check, SHA-256 66670fdd...3c11df), earlier records unchanged (354d1f92..., da1bc7fc...). Fault injection: nine single faults in memory.rs/gpu.rs/server.rs each fail the replay; sources restored byte-identically.
- Report generator drafted in the scratchpad (report.py); if lost, the content is in notes section 10 and this log.
- In flight: kernel-side subagent (guest test).
- Next action: when it reports: tools/validate_all.sh; then notes 10.10, reports/rmapi-slice5-validation.json, final report.

## 2026-11-20 00:56 UTC — kernel side merged; about to run validate_all
- Done: subagent delivered the kernel provider (src/nvidia/kernel/rmapi_memory.rs, kernel-open/nvidia/rmapi_node.c, rmapi_node.rs on the _with entry points, guest test 409 assertions, guest_results.py and test_result_gate.py counts). Parent fixed the memcpy relocations it found (gpu.rs block copies now go through copy_block with black_box); `make modules` and tools/check_kernel_module.py pass. C adapter reviewed by the parent: new code is reachable only through ioctl/mmap on the rmapi nodes; init/exit unchanged except the leak sweep (empty list on the host).
- In flight: tools/validate_all.sh (includes the host live step, which loads the module and opens no RM API node).
- Next action: record results and module hashes; notes 10.10; reports/rmapi-slice5-validation.json (generator: scratchpad report.py); final report.

## 2026-11-20 01:02 UTC — finished
- Done: tools/validate_all.sh 30/30 PASS (717 tests), module nvidia_rs.ko 1833df06...0aa8db3, guest module d2d24cbe...5132a91; all four rmapi oracle test groups pass; notes section 10 complete (10.10 kernel exposure); reports/rmapi-slice5-validation.json written. Host healthy after the run (taint unchanged, module unloaded).
- In flight: nothing. No file is half-edited.
- Next action for whoever continues: the list "not_done" in reports/rmapi-slice5-validation.json; first candidates are a producer for GpuFacts.video (region 0 from mmu/placement.rs plus the internal-heap terms) and the BAR1 level (notes 10.7).
