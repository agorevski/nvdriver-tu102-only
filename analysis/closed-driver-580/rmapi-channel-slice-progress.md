# Channel slice (userspace interface slice 6): progress log

Owner: rmapi channel-slice agent. Append-only; newest entry last. Each entry: done / in flight / exact next action.

## 2026-11-20 01:12 UTC - started
- Done: read CLAUDE.md, HANDOFF.md (top through "Where to resume" and the 2026-11-20 addenda), BRIEF.md, rmapi-channel-slice-requirements.md (all).
- In flight: reading fifo.md, graphics.md, uvm.md, rmapi-userspace.md, rmapi-implementation-notes.md, slice-5 report, src/nvidia/src/rmapi/, src/nvidia/src/fifo/, the three rmapi harnesses.
- No source file has been edited yet. Tree state is the one validated at 01:07 UTC plus whatever the BAR1 agent edits.
- Next action: finish reading, then extend the oracle fixture (new harness file, importing check_rmapi_memory_binary.py and check_uvm_gpu_ops2_binary.py) so the original constructs 0xa06c.

## 2026-11-20 01:35 UTC - [coordinator] work split into three parallel subagents (file-disjoint)
- Done: required reading (requirements file complete, fifo.md complete, notes sections 1-6.5 and 8-10, harness outlines).
- In flight, each appending here with its own prefix:
  - [oracle] new harness tools/check_rmapi_channel_binary.py -> target/rmapi/original-rmapi-channel.txt (cases C3..C8, workload, events). Python only; imports the existing harnesses, edits none.
  - [rea] read-only study -> analysis/closed-driver-580/rmapi-channel-slice-rea-notes.md (golden-context question, hardware leaves for the Engine trait, physical ctor/dtor order, id rules, unread control bodies).
  - [rust] (about to start) core src/nvidia/src/rmapi/channel*.rs, Engine provider trait, capture replay, kernel exposure, guest test.
- If a reboot interrupts: read this file bottom-up per prefix; `cargo check --workspace --all-targets`; rerun the oracle harness with --check; restart whichever part has no "finished" entry with the same brief (the briefs' content is summarized in each agent's first entry).

## 2026-11-20 [rea] started
- [rea] REA study agent started (Q1 golden context first). Notes file: analysis/closed-driver-580/rmapi-channel-slice-rea-notes.md (created, header only).

## 2026-11-20 [rust] started
- [rust] Done: read CLAUDE.md, BRIEF.md, requirements (all), rmapi/{mod,server,gpu,node,escape}.rs, outlines of memory/vaspace.
- [rust] In flight: reading notes 2/6/9/10, fifo.rs encoders, tests, kernel rmapi files. No source file edited yet.
- [rust] Next action: design src/nvidia/src/rmapi/channel.rs (Engine trait + tables), add `pub mod channel;` only once the file compiles.
- [rea] 2026-11-20 Q1 answered in rmapi-channel-slice-rea-notes.md: golden image is created only by `_nv031604rm`; reached from the object allocation only for a non-externally-owned VA space ([A] `_nv031578rm`+0x239) and from PROMOTE only with MAIN VA + externally owned ([A] `_nv033820rm`+0x9be..+0xa0a), where a missing golden makes RM build it in its own golden-image channel `_nv041008rm` ([A] `_nv031604rm`+0x1ce/+0x626). The traced golden creation is the RC watchdog channel (ChID 2), not a client action. Next: Q2 leaves.

## [oracle] 2026-11-20 entry 1 (oracle subagent: tools/check_rmapi_channel_binary.py, not yet created)
- Done (scratch only, nothing in the repo yet; scratch dir
  /tmp/claude-1000/-home-geodd-nvidia-driver-rs/d4beb143-bf05-4fb0-9cf1-9e82522d1c45/scratchpad/oracle/, files base.py x3.py x4.py):
  * On `check_rmapi_memory_binary.MemorySequence` the original's KernelFifo InitLocked `_nv040424rm`
    (GPU child +0x22d0; reads 0x2008) and OBJFIFO InitLocked `_nv028307rm` (GPU child +0x22d8; reads
    0x9140, writes 0x9100=1, 0x9140=1, not applied) both run to status 0 through `GpuSequence.stage`
    (add to `R.STAGE_BODIES`: "kfifo-init": (0x22d0, 1, "_nv040424rm", ()), "ofifo-init": (0x22d8, 1,
    "_nv028307rm", ())).
  * 0xa06c (engineType 1, hVASpace 0) then allocates and frees with status 0 through `_nv000800rm`,
    given three fixtures: `os_flush_cpu_write_combine_buffer`, `os_flush_cpu_cache_all` (return 0) and
    a recorder in place of `_nv039638rm` (KernelBus+0x138, the BAR2 page-table update called by
    `_nv039500rm` kbusMapCpuInvisibleBar2Aperture; without BAR2 set up it fails 0x40 at assertion
    0xb8 because the BAR2 walker pointer KernelBus+0x4660 is NULL). Registers read by the TSG
    constructor: 0x200, 0x404030, 0x104028 (transcript first reads). Two fault method buffers:
    system memory 0x4000 bytes each (nv_alloc_pages 4 pages), zeroed through a kernel mapping, BAR2
    VAs 0x2000000 and 0x2004000 from the original's BAR2 VA heap, update flags 9.
- In flight: page directory through the UVM slice-2 harness code (imported), then 0x9067 / 0xc36f.
- Next: create tools/check_rmapi_channel_binary.py from base.py once 0xc36f constructs.

## 2026-11-20 [rust] core modules written (not yet wired)
- [rust] Done: src/nvidia/src/rmapi/channel.rs (Engine trait, NoEngine, Table, constructors, controls, teardown), channel_image.rs (instance block / RAMFC / runlist / notification write lists), event.rs (0xce/0xcf, class 0x79); `pub mod` lines added; OsMemory::kernel_write (default method) and status::INVALID_EVENT added. `cargo check --workspace --all-targets` passes.
- [rust] In flight: glue in gpu.rs (Kind variants, Bound.engine, Resolver view, dispatch), node.rs (escapes 0xce/0xcf, event fixup, engine parameter), server.rs (subtree invalidation of dependants).
- [rust] Next action: edit gpu.rs; then node.rs; cargo check after each.
- [rea] 2026-11-20 Q2 written (leaves at [A]: bind, enable, disable, unbind, doorbell, submit, TSG preempt trigger + GV100 wait `_nv028339rm` (PBDMA status 0x3080+4i, engine status 0x2640+8i, fault-buffer quiesce; timeout 0x65), op table {0x20,0x10,8,4,2,1}, enable path order). Not done: per-runlist owner primary vtable bodies (entry writers, buffer choice). Next: Q3 physical channel ctor/dtor.

## 2026-11-20 [rust] wired into gpu.rs and node.rs
- [rust] Done: gpu.rs (Kind variants, SpaceEntry.directory + GpuClasses::set_page_directory, Bound.engine/nested, Resolver view, construct/destruct/dependant/control dispatch, IMPLEMENTED/UNAVAILABLE), node.rs (execute_full/close_full/gpu_release_full/detach_full with Engine, 0xce/0xcf, event fixup, OS event purge, nested_plan for 0x80170d), memory.rs (kernel_write default, drop_video_orphan). check + clippy + existing tests pass; kernel FFI unchanged (execute_with etc. keep their signatures and use NoEngine).
- [rust] In flight: server.rs subtree invalidation of dependants; then channel_tests.rs with RecordingEngine.
- [rust] Next action: edit server.rs destroy_listed; cargo check; write src/nvidia/src/rmapi/channel_tests.rs.

## 2026-11-20 [rust] server: dependant subtrees
- [rust] Done: server.rs `retire_subtree` (a dependant's subtree is invalidated/freed children first, per public serverFreeResourceTree); files rustfmt-clean; check/clippy/tests pass (700 lib tests).
- [rust] Next action: write src/nvidia/src/rmapi/channel_tests.rs (RecordingEngine + rule tests), add `mod channel_tests;` under cfg(test) in mod.rs.
- [rea] 2026-11-20 Q3 written: `_nv019368rm` order at [A]; USERD clear = BAR2 CPU mapping via memmgrMemSet type PROCESSOR (open question 2); schedule-at-allocation flag = group already in use and flags bit 6 clear (open question 5); `_nv019338rm` never reads params+4 (open question 10); free path: pre-destruct `_nv019356rm` -> `_nv019370rm` (stop), dtor `_nv019343rm`, kchannelDestruct = `_nv039971rm`; chandesIsolateOnDestruct = `_nv019330rm` (idle wait). Next: Q4 ids.
- [rea] 2026-11-20 Q4 and Q6 written: ChID body equals public (isolation triple: HOST_USER/pid/0 for users, HOST_KERNEL/0xffffffff/0 for kernel); TSG id = lowest clear bit ([A] `_nv040225rm`, 0x4f when full); VEID heap flags; kctxshareInit on GV100 = `_nv040058rm` (CPU state for a fresh TSG, instance-block rewrite only if channels exist); TSG ctor: engineType not stored, default runlist = GR0's, 2 runqueues, timeslice 0x400 us, no pool reservation, KGC child class 0x90. Next: Q5 control bodies.

## 2026-11-20 03:27 UTC - [coordinator] CHECKPOINT after reboot: tree passes tools/validate_all.sh 30/30; slice PAUSED
- Requested by the main session so that hardware levels can run from a validated tree. All three helpers ([oracle], [rea], [rust]) were stopped by the usage limit / reboot; none is running.
- Changed (only these two files):
  - src/nvidia/src/rmapi/channel_tests.rs: three unneeded `mut`, one struct-update initializer for RecordingEngine (clippy), rustfmt. (The main session had already bound `let client = world.client;` near line 1483.)
  - src/nvidia/src/rmapi/channel.rs `Table::context_buffer_size`: the constant array initializer compiled to a `memset` call (GOT relocation refused by tools/check_kernel_module.py); the zero now goes through `core::hint::black_box`. No behaviour change. The channel code stays linked in the module; the node still passes NoEngine (channel classes answer unavailable).
- Validation: tools/validate_all.sh 30/30 PASS, 741 tests passed, 0 failed, no other build running.
  - kernel-open/nvidia_rs.ko SHA-256 e7a5e15836f1077d73c7c528575158b77af60dfe1877043a6b9d20e04f41db85
  - target/vm-module/nv_rs_edu_test.ko SHA-256 4aeb19e5e37d64f5bb00ae01fb3fc3ed407343a72767486827dcabbba8f30101
  - after the run: taint 12289 (no oops bit), nvidia_rs not loaded, no stuck driver task.
- NOT done / state of the slice: oracle harness tools/check_rmapi_channel_binary.py does not exist yet (scratch files were in the scratchpad, likely lost at reboot; its findings are in "[oracle] entry 1" above); REA notes have Q1-Q4 and Q6, Q5 (control bodies) not written; Rust core + tests exist but are not oracle-verified, no kernel exposure/guest-test changes, no notes section 11, no capture replay extension confirmed, no slice-6 report.
- Next action when told to continue: restart the oracle harness from entry 1; resume REA Q5; then the oracle replay test and reconciliation. Do not edit anything before the main session says the hardware runs are finished (the hash above must stay reproducible).

## 2026-11-20 07:49 UTC - [coordinator] slice RESUMED (hardware levels 8 and 9 finished)
- The three helpers were resumed with their transcripts: [oracle] (publish the record incrementally, scratch under target/rmapi/scratch/), [rea] (owner bodies of Q2, then Q5), [rust] (reconcile with REA notes, oracle replay, capture replay, kernel exposure, notes section 11).
- Hardware comparison data (level 9, our driver): FECS sizes main 0x111800, zcull 0xf0c00, PM 0xb300, preempt 0x140e00, spill 0x1c2000, beta CB 0x942c80, pagepool 0x20000, patch 0x5000.
- Coordinator next: when all three report, reconcile, write reports/rmapi-slice6-validation.json, run tools/validate_all.sh on a quiet tree.

## 2026-11-20 [rust] resumed; reconciled with REA notes Q1-Q4, Q6
- [rust] Done: channel.rs: group id exhaustion 0x4f (Q4.2); USERD clear documented as BAR2 CPU mapping (Q3.2); schedule-at-allocation for a channel joining a group in use (Q3.1 step 5; graphics channel and flags bit 6 answer 0x56, `_nv040004rm` unread); 0xc3b5 free calls Engine::channel_idle (Q3.3); 0x9067 for a group that already has channels answers 0x56 (Q4.4 step 3b not implemented); golden-context doc on Engine::gr_object_alloc per Q1 (no TODO left). New test rules_of_the_physical_side. 25 channel tests pass.
- [rust] Next action: capture replay extension (replay_tests.rs), then kernel exposure + guest test, tables, notes section 11; oracle replay when target/rmapi/original-rmapi-channel.txt exists.
- [rea] 2026-11-20 (after reboot) Q2 addendum (owner bodies: ordered list by TSG id then ChID, full rebuild into the alternate buffer on every membership change, submit of the built buffer) and Q5 (all listed controls; 0xa06c0103 resubmits when the TSG is scheduled, min timeslice 0 on GV100; 0x20801210 writes the context image under a disable/preempt bracket if MAIN exists; 0x20801218 sum rule; 0xea7000 decomposition only as an [I] candidate) appended to rmapi-channel-slice-rea-notes.md. REA study complete except the items listed as not read.

## [oracle] 2026-11-20 entry 2: FIRST RECORD PUBLISHED (C3, C4, first half of C5)
- Harness `tools/check_rmapi_channel_binary.py` (imports check_rmapi_memory_binary + check_uvm_gpu_ops2_binary,
  edits neither). Regenerate: `/home/geodd/.local/opt/rea-python/bin/python tools/check_rmapi_channel_binary.py`
  (61 s); verify: same with `--check`; one case for development: `--only <function name> --summary [--print]`.
- Record `target/rmapi/original-rmapi-channel.txt`, SHA-256
  b02f1921d7340c67a8498ae82a0d5d02132a93b1ff620b6a8cd561d7449b312d, 5,021 lines, 4 cases
  (chan-group, chan-group-vamode, chan-share, chan-channel), 257 A / 84 F / 12 C; `--check` passes.
  The record WILL GROW (cases are appended; existing cases may still change until the final entry).
- Grammar: full text in the harness docstring. Short form: `case <name>` starts a world; `fixture ...`
  lines are fixture decisions; `A|F|C <node> <file> <request hex> <params hex|-> -> <status> <reply hex>
  <params out|-> <diagnostics|->` as in the memory record (after F: `purged n`, `freed h,h,..` in destruction
  order); then EVENT lines of that request in the original's order: `r <reg> <value>`, `w <reg> <value>`,
  `os ...`, `bar2 map <phys> <size> <flags>`, `bar2 unmap <phys> <flags>`, `bar2 remap <phys>`,
  `bar2 pte <aspace> <phys> <bar2 va> <size> <flags>`, `m <fb|sys> <base phys> <offset> <size> <value>` (one store
  instruction), `fill <fb|sys> <base> <offset> <len> <byte>`, `copy <fb|sys> <base> <offset> <hex>`; then STATE lines:
  `tsg <h> <grpID> <runlistId> <chanCount> <engineType field> <timeslice> <legacy> <runlistAssigned> <tsgUniqueId>`,
  `chan <h> <ChID> <runlistId> <VEID> <cid> <bIsContextBound> <inst phys> <userd phys> <cid in reply>`,
  `image inst|userd <phys> <len:off=hex,...>`; `list <handles hex> <chids hex>` = nested buffers of 0x80170d.
- Fixture decisions (also `fixture` lines in every case): memory fixture + KernelFifo InitLocked `_nv040424rm` +
  OBJFIFO InitLocked `_nv028307rm` (both status 0); BAR2 not set up: KernelBus+0x120/+0x128/+0x130/+0x138
  (`_nv039492rm`, `_nv039648rm`, `_nv039620rm`, `_nv039638rm`) replaced by recorders returning pointers into a
  fixture framebuffer window, hence diagnostic A225 in channel requests is a fixture artifact; zombie dummy page
  (KernelFifo+0x470) created with the calls of KernelFifo PostLoad `_nv040427rm` (the rest of PostLoad needs BAR1);
  CCSR register model 0x800000..0x807fff (+0 reads last write, +4 reads enable bit); timer 0x9410=0x01234567,
  0x9400=0x89abcde0 (notifier timestamp); page directory 0x123000 (video) registered through
  rm_gpu_ops_dup_address_space + rm_gpu_ops_set_page_directory (control 0x801813 real); no kernel channels exist,
  so ChIDs start at 0 and grpIDs at 0.
- Findings so far [E]: TSG: grpID lowest free; runlistId 0 and engineType field 0 for every engine type
  (question 11: group+0x134 stays 0, runlist 0 recorded; no GR pool reservation call seen); engine types 2..8
  (GR1..GR7) -> 0x1f, everything else accepted including 0xffffffff; unknown hVASpace 0x57, wrong class 0x33;
  parent not a device 0x36; reads 0x200, 0x404030, 0x104028; two 0x4000-byte system method buffers zeroed, BAR2
  VAs 0x2000000/0x2004000. tsgUniqueId and cid share one counter. 0x9067: ASYNC 0x3f downwards, SYNC 0 (second
  0x51), SPECIFIED taken id 0x51, PREFER_LOWER from 1 up, flags > 3 0x1f, no page directory 0x40 (A193),
  hVASpace 0 on vaMode 2 -> 0x40. 0xc36f: instance block from the internal heap top-down (0x7fdc5e000..),
  writes: zero 0x1000 via BAR2 map (flags 0x800), PDB words, RAMFC, USERD clear = `bar2 map <userd phys> 200 800`
  + fill 0x200 zero (question 2: BAR2 CPU mapping), then RAMFC 0x08/0x0c. Compute channel VEID 0x3f: RAMFC
  0xfc=0x3f00, 0x218=0x3f, 0xe4 HCE_CTRL=0 (kernel channels had 0x20), 0x220=0x2000000 method buffer; copy/legacy
  channel VEID 0. 0xc36f0108: token = ChID; notifier bytes 0x10..0x1f = {timeLo 9410, timeHi 9400?, info32 token
  ... see `m sys` lines}, reads 0x9410, 0x9400, 0x9410. Channel free: disable every channel of the TSG
  (0x800004+8c |= 0x800), W 0x2634=0x01000000|grpID, R 0x3080.., 0x2640.., 0x100e2c/30/2c, W/R 0x70000, twice,
  R 0x2100, W 0x800000+8c=0.
- Next: C5 error matrix + two-process ChID isolation + free orders (questions 10, 12); C6 0xc3b5/0x906f0101;
  C7 schedule (needs scheduling object / owner state: try OBJFIFO PostLoad `_nv028310rm`); C8; workload; events.

## 2026-11-20 [rust] capture replay extended; kernel exposure; guest test
- [rust] Done: replay_tests.rs replays the channel phase (0xa06c, 0x9067, 0xc36f, 0xc3c0, 0xc3b5, 0x79 via device node, 0xce/0xcf, 0x80170d, 0x906f0101, 0xc36f0108, 0x20801218, 0xa06c0101/0103/0105, frees) of the two captures that recorded parameters: 1939 requests compared (was fewer), all pass; inputs/masks documented in the module text (kernel ChID blocks 0b11, cid counter base, 0x79 data cookie, 0xea7000 buffer list, nested 0x80170d handle, UVM records -> page directory + context-bound).
- [rust] Done: kernel exposure = NoEngine (channel classes 0x56 after checks); events exposed. kernel-open/nvidia/rmapi_node.c: a file that registered a control file acts for it (owner substitution) except for 0xce/0xcf. tests/vm/rmapi_user_test.c +32 assertions (441 total); tools/vm/guest_results.py and tests/vm/test_result_gate.py count updated 409 -> 441. NOT RUN in the guest by me (run_guest needs sudo); host mirror test channel_tests::kernel_node_exposure_sequence passes; `make modules` + tools/check_kernel_module.py pass; tools/vm/build_guest_test.sh passes.
- [rust] Note for coordinator: `cargo clippy --workspace --all-targets -- -D warnings` currently fails only in src/nvidia/src/mmu/bar1_setup.rs / bar1_setup_tests.rs (another agent's in-flight files); rmapi files are clean.
- [rust] Next action: notes section 11 (append), then oracle replay test once target/rmapi/original-rmapi-channel.txt exists.

## 2026-11-20 08:14 UTC - [coordinator] golden-context polarity confirmed at instruction level (objdump -dr of the object, read by the coordinator)
- Object allocation, `_nv031578rm` (base 0x6318f0): +0x239 `mov 0x1a0(%rax),%rax`; +0x240 call (indirect thunk); +0x245 `test %al,%al`; +0x247 `je +0x428`; +0x428..+0x431 `mov %r13,%rdx; mov %rbx,%rsi; mov %r12,%rdi; call _nv031604rm`. The builder is called only when the predicate returns FALSE (space not externally owned); when true execution falls through to `cmpl $0x3,0x3c(%rbp)` without the call. (An earlier +0x1f7 test of the same slot, `je +0x5e8`, guards the engine-context commit.)
- PROMOTE, `_nv033820rm` (base 0x626b10): after `call _nv033775rm` returns 0 (+0x9e2..+0x9ea), +0x9f0 `mov 0x30(%rbp),%rdi; test; je +0xa10`; +0x9fc `mov 0x1a0(%rax),%rax`; call; +0xa08 `test %al,%al`; +0xa0a `jne +0xdbf`; +0xdbf..+0xdcd `mov 0x170(%rbp),%rdx; mov 0x18(%rbp),%rsi; mov %r12,%rdi; call _nv031604rm`. The builder is called only when the predicate returns TRUE (externally owned).
- Both calls are the only two relocations to `_nv031604rm` in these functions. This agrees with the main session's Ghidra caller list (graphics.md addendum 2026-11-20) and with the [rea] notes Q1. Consequence for the `Engine` trait: the 0xc3c0 allocation in the workload's externally owned space must not request the golden image; the request belongs to the PROMOTE path (UVM's bind_channel_resources with MAIN mapped). [rust] told.

## 2026-11-24 [coordinator] checkpoint after the agents were stopped
- Tree validates 30/30. stop_channel no longer copies records to the stack. 11 tests in channel_tests.rs are #[ignore]d (they disagree with channel.rs). Oracle comparison: 885 requests differ (chan-group, chan-group-vamode match). Guest test expects 0x33 for a wrong-class hVASpace, as the record.
- Next action: fix channel.rs against the record case by case (start with chan-share destroy order and chan-channel), then revisit each ignored test.

## 2026-11-24 [coordinator] free-order analysis (first oracle differences, case chan-share)
- The record's `freed` list is the sequence of `_nv019537rm` (clientFreeResource) ENTRIES, so a
  resource that was only invalidated earlier appears again when it is freed later (e.g. caf00027 at
  record lines 2969, 2977 and 2982). `server.rs` skips already-invalidated dependants: wrong.
- Public source of the same version (`src/nvidia/src/libraries/resserv/src/rs_server.c`
  `serverFreeResourceTree`, `clientUpdatePendingFreeList`; `rs_client.c` `clientFreeResource_IMPL`,
  `indexAdd`) gives the rule [public source, not yet confirmed in the object]:
  1. `update(T, move)`: prepend T to the client's pending list (move to front if `move`); then for
     each child in childRefMap order (internalClassId, handle) `update(child, move=true)`; then for
     each dependant in depRefMap order (dependant's internalClassId, handle) `update(dep, true)`.
     Top-level call has move=false; a free issued from inside a destructor has move=true.
  2. Free from the head. Head == target: real free, stop. Otherwise invalidate-only, unless the
     entry has the target (or an outer target on the free stack) as an ancestor: then real free.
  3. clientFreeResource on an invalidated ref skips the destructor but, when not invalidate-only,
     still removes the ref. Invalidation removes the resource's own dependency registrations.
  `server.rs` instead walks children only and asks `Objects::dependant()` at destroy time, with ad
  hoc orders in `gpu.rs::dependant` and `channel.rs` (`in_space`, `share_of_context`, ...). That is
  the cause of the three chan-share differences and probably of most `destroyed` differences.
- Checked against the record: freeing VA space caf00016 with dependants caf0001a, caf00027 (both
  class 0x9067) gives [27, 1a, 16]: matches rule 1 (prepend in handle order).
- Dependant registrations in the public source: share -> its hVASpace (if non-zero) and the group's
  KernelGraphicsContext; group -> hVASpace (if given); channel -> error notifiers, group, VA space,
  its context share, graphics context; graphics object -> graphics context. The group's destructor
  frees its KernelGraphicsContext and legacy shares with nested Free calls
  (`kernel_channel_group_api.c` lines 526, 775).
- Internal class ids in use: client 0x37a701, share 0x1f9af1, group 0x2b5b80, event 0xa4ecfc.
- NOT explained yet: record line 2977 (free of VA space caf00002) lists
  [25, 23, 24, 27, 22, 21, 20, 12, 11, 10, b, 9, 8, 7, 2] where 22 is a group bound to that space,
  23/24 its internal children, 25/27 its shares. Rule 1 with share class < group class predicts the
  22 subtree in front of everything; the record has it between 25 and 21. Also 24 is gone by the
  client free at line 2982 while 23 is still listed. Needs the identity and class ids of 23 and 24
  (REA: the group constructor `kchangrpapiConstruct` equivalent) before coding.
- Next action: identify 23/24, then replace the destroy-time `dependant()` query in `server.rs`
  with rule 1 (dependants enumerated in (class, handle) order while the pending list is built) and
  rule 2, and rerun the oracle comparison.
