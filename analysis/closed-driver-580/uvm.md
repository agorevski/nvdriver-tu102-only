# UVM: what the first workload needs, and the RM side of the UVM interface

Target: NVIDIA 580.178.04 on a Tesla V100 (GV100). Written 2026-11-19. Rules and evidence classes as in
`BRIEF.md`; this dossier adds **[O]** (observed user/kernel traffic of the original driver, as in
`rmapi-userspace.md`). Marks used below:

- **[A]** instructions read (relocation-aware objdump or REA `procedure_assembly`), or a table derived mechanically
  from relocated instructions.
- **[D]** decompiler pseudocode only (REA Ghidra provider, or the on-disk export of the same project).
- **[E]** executed original instructions: the Unicorn oracle `tools/check_uvm_gpu_ops_binary.py`.
- **[S]** public source of the same version. For the UVM module the source is authoritative. Rows marked **[S†]**
  were read by a delegated source study (file:line citations kept) and not re-read line by line by the author of
  this dossier; rows marked plain [S] were.
- **[O]** captures; **[I]** inference.

## 1. Purpose and scope

1. Which UVM ioctls unmodified libcuda issues for `native-hello`, with layouts, values and results (section 3.1).
2. What the stock `nvidia-uvm` does for each on a V100: `nvUvmInterface*` / `rm_gpu_ops_*` calls and GPU effects,
   and what of that is unavoidable for the workload (3.2 to 3.4).
3. The two ways to provide it (section 5) and a recommendation.
4. The RM side of the interface in the closed object (section 4) and what the Rust driver reproduces (section 6).

Sources:

| Source | Use |
|---|---|
| `reports/native-hello-original-580/rea-ioctl-phases-v2.json` (Frida, one visible GPU, workload passed; SHA-256 `516dd753...453a95ce`) | order of the 171 UVM ioctls and their CUDA phase. The UVM command numbers carry no size, so this capture has **no UVM payloads** [O] |
| `analysis-580.178.04/reports/cuda-compute-exact-allocation-ioctl-payloads.jsonl` (same libcuda context creation, eight GPUs visible; SHA-256 `798d87d8...971c0442`) | 192 UVM ioctls with the parameter block before and after [O] |
| `reports/native-hello-original-580/syscalls-317735713.log` | the `mmap` calls on the UVM file [O] |
| `reference/open-gpu-kernel-modules-580.178.04/kernel-open/nvidia-uvm` and `/usr/src/nvidia-srv-580.178.04/nvidia-uvm` | UVM source [S] |
| `nv-kernel.o_binary` | RM side [A]/[D]/[E] |

**The loaded UVM module is not built from the open tree.** The proprietary package (`nvidia-srv` DKMS, `nvidia.ko`
licence "NVIDIA") ships its own copy of the UVM source. It differs from the open tree in 12 files:
`uvm_linux.h`, `uvm_gpu.h`, `uvm_pmm_gpu.[ch]`, `uvm_rm_mem.c`, `uvm_hmm.c`, `uvm_ats.h`, `uvm_ats_sva.h`,
`uvm_va_block.h`, `uvm_populate_pageable.c`, `uvm_va_range_device_p2p.c`, `uvm_channel_test.c` [S, `diff -rq`].
Relevant consequences:

| Difference | Effect |
|---|---|
| `UVM_CAN_USE_MMU_NOTIFIERS()` is 0 (open tree: 1); `UVM_IS_CONFIG_HMM()`, `UVM_HMM_RANGE_FAULT_SUPPORTED()`, `UVM_CDMM_PAGES_SUPPORTED()`, `UVM_THREAD_AFFINITY_SUPPORTED()` are 0 | a VA space has no mm association: `UVM_MM_INITIALIZE` answers `NV_WARN_NOTHING_TO_DO` and `UVM_PAGEABLE_MEM_ACCESS` answers false, as captured [S]+[O] |
| `uvm_rm_mem.c` lacks the 2 MiB / 64 KiB page-size choice for system-memory allocations | the pushbuffer allocation of option A uses the default page size [S] |
| HMM and device-private page code removed from `uvm_pmm_gpu.c`, `uvm_hmm.c` | none for this workload |

`nv_uvm_interface.c`, `nv_uvm_types.h` and the ioctl headers are identical in both trees; the ioctl layouts were
compiled from both and agree (`tools/check_uvm_ioctl_layout.py`).

## 2. Objects and state

### 2.1 UVM side (module state) [S]

| Object | Where | Fields that matter here |
|---|---|---|
| file type (`uvm_fd_type_t`) | `filp->private_data` low bits | `UNINITIALIZED`, `INITIALIZING`, `VA_SPACE`, `MM`, `TEST` (`uvm_fd_type.c`) |
| `uvm_va_space_t` | per file after `UVM_INITIALIZE` | `initialization_flags`; `va_range_tree`; `range_groups` radix tree and `range_group_id_counter` (first id 1); `registered_gpus`, `registered_gpu_va_spaces`; `gpu_va_spaces[]`; `va_space_mm` state |
| `uvm_va_range_t` | range tree node `[start, end]` | type `MANAGED` (from `mmap`), `EXTERNAL`, `CHANNEL`, `SKED_REFLECTED`, `SEMAPHORE_POOL`, `DEVICE_P2P` |
| `uvm_ext_gpu_map_t` | per GPU inside an external range | one per `UVM_MAP_EXTERNAL_ALLOCATION` entry: duplicated RM handle, page-table range vector |
| `uvm_gpu_va_space_t` | per (VA space, GPU) | `duped_gpu_va_space` (RM dup of the user's VA space), `page_tables` (UVM-owned tree and directory), registered channels, channel VA ranges |
| `uvm_user_channel_t` | per registered channel | RM retained channel, instance pointer, TSG id, resources and their VA ranges |
| `uvm_gpu_t` / `uvm_parent_gpu_t` | global, reference counted | RM device, kernel address space, PMM, channel manager (TSGs and channels on the copy engines), fault buffer mappings |

### 2.2 RM side (closed object)

| Object | Size / place | Evidence |
|---|---|---|
| `struct gpuSession` | 0x28 bytes: client handle (+0), device tree (+8), lock (+0x10), P2P tree (+0x18), lock (+0x20) | [D] `_nv046789rm` (REA), [E] |
| the session's client | allocated through the kernel RM API table (`_nv054239rm(1)`), class 0 with the handle word as parameter block; then a share policy (target 0, mask `DUP_OBJECT`, type ALL, action REVOKE) through slot +0x60 | [D] `_nv046788rm`, [E] |
| `struct gpuDevice` | 0x1a0 bytes; caches FB info, ECC, NVLink, class numbers, the usermode region mapping | [D†] |
| `struct gpuAddressSpace` | **0x90 bytes in the closed object, 0x68 in the public source** (an extra lock at +0x70 and an extra map at +0x50) | [D†] `_nv046800rm` |
| `struct gpuRetainedChannel` | 0xb8 bytes | [D†] |
| RM API table slots the paths call | Alloc +0x00, Free +0x18, Control +0x38, DupObject +0x50, Share +0x60 | [D] `_nv046788rm`, `_nv046818rm`; [E] |
| GPU object fields read by `_nv046818rm` | KernelMemorySystem +0x1ec8 (window +0x458/+0x460), MemoryManager +0x1ed0 (+0x448), KernelMIGManager +0x1fc8, KernelGraphicsManager +0x1fd0 (+0x110 GPC mask, +0x290 info pointer, +0x298 initialized), KernelGraphics[0] +0x2018 (+0x1c0 static info), KernelNvlink +0x2320 (+0x1648, +0x1650, +0x1658), properties +0x922 (ATS) and +0x92d | [D], confirmed by [E]: the Rust reads reproduce the original's output for fixture values at exactly these offsets |

## 3. Control flow

### 3.1 The ioctl sequence of the workload [O]

`native-hello`, one GPU visible, by CUDA call (sequence numbers of the Frida capture; all 171 return 0):

| Seq | CUDA call | UVM ioctls |
|---|---|---|
| 13, 14, 15 | `cuInit` | `UVM_INITIALIZE` on fd 9; `UVM_MM_INITIALIZE` on fd 10; `UVM_PAGEABLE_MEM_ACCESS` on fd 9 |
| 730, 731 | `cuInit` | `UVM_REGISTER_GPU`; `UVM_CREATE_RANGE_GROUP` |
| 741 | `cuCtxCreate_v2` | `UVM_REGISTER_GPU_VASPACE` |
| 743-782 | | 7 x (`UVM_CREATE_EXTERNAL_RANGE`, `UVM_MAP_EXTERNAL_ALLOCATION`) |
| 860-1113 | | 32 x `UVM_REGISTER_CHANNEL` (8 graphics, then 6 x 4 copy) interleaved with RM calls |
| 1121-1128 | | 2 x (create, map) |
| 1129, mmap, 1130 | | `UVM_ALLOC_SEMAPHORE_POOL`; `mmap(0x206a00000, 2 MiB, MAP_SHARED|MAP_FIXED, fd 9, offset = address)`; `UVM_VALIDATE_VA_RANGE` |
| 1131-1137 | | 7 x `UVM_CREATE_RANGE_GROUP` |
| 1141-1157 | | 6 x (create, map) |
| 1158 | | `UVM_MAP_DYNAMIC_PARALLELISM_REGION` |
| 1160-1211 | | 11 x (create, map) |
| 1219, 1220 | `cuMemAlloc_v2` | create, map |
| 1232 | `cuMemFree_v2` | `UVM_FREE` |
| 1238-1285 | `cuCtxDestroy_v2` | 12 x `UVM_FREE`; 7 x `UVM_DESTROY_RANGE_GROUP`; 2 x `UVM_FREE` |
| 1289-1459 | | 32 x `UVM_UNREGISTER_CHANNEL` |
| 1476-1506 | | 14 x `UVM_FREE` (the pool's is preceded by an anonymous `mmap` over it) |
| 1508 | | `UVM_UNREGISTER_GPU_VASPACE` |

Totals: 27 create + 27 map, 29 free (27 external, the pool, the reflected range), 32 + 32 channels, 8 + 7 range
groups. `UVM_UNREGISTER_GPU` and `UVM_DEINITIALIZE` are never issued: file close tears the rest down.

Layouts [S, compiled; `target/uvm/ioctl-layout.txt`], values of the eight-GPU payload capture [O]. The system call
returns 0 whenever the block could be copied; the result is `rmStatus`. Every reply equals the request except for
the listed outputs.

| Ioctl | No. | Size | Fields (offset) | Captured request -> reply |
|---|---|---|---|---|
| `UVM_INITIALIZE` | 0x30000001 | 16 | flags (0, u64), rmStatus (8) | flags 0 -> 0 |
| `UVM_MM_INITIALIZE` | 0x4b | 8 | uvmFd (0), rmStatus (4) | uvmFd 9 -> **0x00010006** `NV_WARN_NOTHING_TO_DO` |
| `UVM_PAGEABLE_MEM_ACCESS` | 0x27 | 8 | pageableMemAccess (0, u8), rmStatus (4) | -> false, 0 |
| `UVM_REGISTER_GPU` | 0x25 | 40 | gpu_uuid (0), numaEnabled (16, u8), numaNodeId (20, i32), rmCtrlFd (24), hClient (28), hSmcPartRef (32), rmStatus (36) | uuid, fd -1, handles 0 -> uuid unchanged, numaEnabled 0, numaNodeId -1, 0 |
| `UVM_CREATE_RANGE_GROUP` | 0x17 | 16 | rangeGroupId (0, u64), rmStatus (8) | -> 1, 2, 3, ... |
| `UVM_DESTROY_RANGE_GROUP` | 0x18 | 16 | rangeGroupId (0), rmStatus (8) | id -> 0 |
| `UVM_REGISTER_GPU_VASPACE` | 0x19 | 32 | gpuUuid (0), rmCtrlFd (16), hClient (20), hVaSpace (24), rmStatus (28) | fd 8, `0xc1d00363`, `0x5c000038` -> 0 |
| `UVM_UNREGISTER_GPU_VASPACE` | 0x1a | 20 | gpuUuid (0), rmStatus (16) | -> 0 |
| `UVM_REGISTER_CHANNEL` | 0x1b | 56 | gpuUuid (0), rmCtrlFd (16), hClient (20), hChannel (24), base (32), length (40), rmStatus (48) | graphics: base `0x205600000`, length `0xea7000`; copy: base 0, length 0 -> 0 |
| `UVM_UNREGISTER_CHANNEL` | 0x1c | 28 | gpuUuid (0), hClient (16), hChannel (20), rmStatus (24) | -> 0 |
| `UVM_CREATE_EXTERNAL_RANGE` | 0x49 | 24 | base (0), length (8), rmStatus (16) | -> 0 |
| `UVM_MAP_EXTERNAL_ALLOCATION` | 0x21 | 9264 | base (0), length (8), offset (16), perGpuAttributes (24, 256 x 36), gpuAttributesCount (9240, u64), rmCtrlFd (9248), hClient (9252), hMemory (9256), rmStatus (9260) | offset 0, one entry {uuid, mapping 1 (ReadWriteAtomic), caching 0, format 0, bits 0, compression 0} -> 0 |
| `UVM_FREE` | 0x22 | 24 | base, length, rmStatus (16) | -> 0 |
| `UVM_ALLOC_SEMAPHORE_POOL` | 0x44 | 9248 | base (0), length (8), perGpuAttributes (16), gpuAttributesCount (9232), rmStatus (9240) | `0x206a00000`, `0x200000`, one entry {mapping 1, caching 1 (ForceUncached)} -> 0 |
| `UVM_VALIDATE_VA_RANGE` | 0x48 | 24 | base, length, rmStatus (16) | the pool's range -> 0 |
| `UVM_MAP_DYNAMIC_PARALLELISM_REGION` | 0x41 | 40 | base (0), length (8), gpuUuid (16), rmStatus (32) | `0x7f8dfac00000`, `0x1000` -> 0 |

Other observations [O]:

- External mappings are 2 MiB or larger and 2 MiB aligned except one of `0x369000` bytes; they lie at
  `0x2_0000_0000`.., `0x100_0000_0000`.. and in the process's mmap area (`0x7f..`), so the GPU VA equals the CPU VA.
- The graphics window length `0xea7000` is what `NV2080_CTRL_CMD_GR_GET_CTX_BUFFER_SIZE` (`0x20801218`) returned for
  each of the eight channels just before (same capture); the window starts right after the 80 MiB mapping at
  `0x200600000`.
- The eight-GPU capture registers all eight GPUs with UVM but only one GPU VA space; `native-hello` runs with one
  visible GPU and registers one.

### 3.2 What stock UVM does per ioctl [S]

RM entry points are the `rm_gpu_ops_*` behind the named `nvUvmInterface*` wrappers (`nv_uvm_interface.c`).

| Ioctl | UVM code path | RM calls, in order | GPU effects by UVM itself |
|---|---|---|---|
| module load (not an ioctl) | `uvm_global_init` | `SessionCreate` (create_session); `RegisterUvmCallbacks` (no RM call) [S†] | none |
| `UVM_INITIALIZE` | `uvm_api_initialize` -> `uvm_va_space_create` | none | none |
| `UVM_MM_INITIALIZE` | `uvm_api_mm_initialize` | none | none |
| `UVM_PAGEABLE_MEM_ACCESS` | `uvm_api_pageable_mem_access` | none | none |
| `UVM_REGISTER_GPU` | `uvm_va_space_register_gpu` -> `uvm_gpu_retain_by_uuid` -> `add_gpu` | section 3.3 | section 3.3 |
| `UVM_CREATE_RANGE_GROUP`, `UVM_DESTROY_RANGE_GROUP` | `uvm_range_group.c` | none | none |
| `UVM_REGISTER_GPU_VASPACE` | `uvm_va_space_register_gpu_va_space` | `DupAddressSpace(device, hClient, hVaSpace)`; `SetPageDirectory(dup, PD address, numEntries 4, vidmem, pasid -1, &dma)`; `PmaAllocPages` only if no free kernel chunk [S†] | one push on a UVM channel: copy-engine memcopy of 4 zero PDEs (32 bytes) into the new directory. No lower levels, no TLB invalidate [S†] |
| `UVM_CREATE_EXTERNAL_RANGE` | `uvm_create_external_range` | none | none |
| `UVM_MAP_EXTERNAL_ALLOCATION` | `uvm_map_external_allocation` -> `uvm_map_external_allocation_on_gpu` -> `uvm_va_range_map_rm_allocation` | `DupMemory(device, hClient, hMemory)`; `GetExternalAllocPtes(dup VA space, dup handle, offset, size, info)` per 96 KiB PTE buffer; `FreeDupedHandle` on error; `PmaAllocPages` for new page-table chunks [S†] | page-table pages allocated and linked (CE memcopy/memset pushes, `tlb_invalidate_all`); PTEs copied from RM's buffer by CE memcopy, `WFI`, membar, then a targeted TLB invalidate over the mapping (HOST `MEM_OP` methods) [S†] |
| `UVM_REGISTER_CHANNEL` | `uvm_register_channel` | `RetainChannel(dup VA space, hClient, hChannel)`; per new buffer range `GetChannelResourcePtes`; `BindChannelResources(retained, {resourceId, VA})` | PTE writes for each context buffer the first time its range is created; none for copy channels (no resources) and for later channels of the same group [S] |
| `UVM_ALLOC_SEMAPHORE_POOL` | `uvm_api_alloc_semaphore_pool` | none (`PmaAllocPages` if page tables are needed) | zeroed system memory, DMA-mapped; PTEs made by UVM itself (`make_pte_volta`, system aperture) in its kernel tree and, where a GPU VA space exists, at the user address in the user tree; pushes with TLB invalidate [S†] |
| `mmap` on the pool | `uvm_mmap` -> `uvm_mem_map_cpu_user` | none | none (CPU mapping of the same pages) |
| `UVM_VALIDATE_VA_RANGE` | `uvm_api_validate_va_range` | none | none |
| `UVM_MAP_DYNAMIC_PARALLELISM_REGION` | `uvm_map_sked_reflected_range` | none | one PTE `VALID=1, KIND=0xCA` (`SMSKED_MESSAGE`) at the page, by push [S†] |
| `UVM_FREE` (external) | `uvm_free` -> `uvm_ext_gpu_map_destroy` | `FreeDupedHandle` after the lock is dropped | PTE clear (CE memset), membar, targeted TLB invalidate; emptied tables unlinked and freed [S†] |
| `UVM_FREE` (pool, reflected) | `uvm_free` | none | unmap from GPU user and kernel space; PTE clear |
| `UVM_UNREGISTER_CHANNEL` | `uvm_unregister_channel` | `StopChannel(retained, immediate)`; deferred: `ReleaseChannel` | range unmapped when its last channel leaves; **per channel a fault-buffer flush and a "replay" push** (`MEM_OP` `TLB_INVALIDATE_REPLAY = START`) with the fault interrupt masked around it [S†] |
| `UVM_UNREGISTER_GPU_VASPACE` | `uvm_va_space_unregister_gpu_va_space` | `StopChannel` for bound channels; `UnsetPageDirectory(dup)`; `AddressSpaceDestroy(dup)` | remaining mappings cleared; directory chunk freed |
| file close | `uvm_release` -> `uvm_va_space_destroy` | as above for what is left, then `uvm_gpu_release`; with the last reference the full GPU teardown of section 3.3 in reverse | |

Statuses for malformed requests are in section 6.2; they are implemented and tested in `uvm::va_space`.

### 3.3 `UVM_REGISTER_GPU` on a Volta GPU, first registration [S†]

Ordered RM calls (`uvm_gpu.c`, `uvm_pmm_gpu.c`, `uvm_channel.c`, `uvm_gpu_replayable_faults.c`):

| # | `nvUvmInterface...` | Key arguments | Notes |
|---|---|---|---|
| 1 | `RegisterGpu` | uuid | no `rm_gpu_ops`: opens the device in the open layer (adapter init), returns PCI device and DMA range |
| 2 | `GetGpuInfo` | uuid, {hClient, hSmcPartRef} | every `UVM_REGISTER_GPU`, also for an already known GPU |
| 3 | `DeviceCreate` | session, info, uuid | |
| 4 | `GetFbInfo` | | twice (parent and GPU) |
| 5 | `InitFaultInfo` | | allocates the MMU fault buffer object; UVM keeps register pointers and buffer mappings |
| 6 | `OwnPageFaultIntr` | TRUE | |
| 7 | `QueryCaps` | | |
| 8 | `AddressSpaceCreate` | base 0, size 128 TB, no ATS | UVM's kernel address space; `bigPageSize` must be 64 KiB |
| 9 | `GetEccInfo`, `GetNvlinkInfo` | | |
| 10 | `GetPmaObject`, `PmaRegisterEvictionCallbacks` | | |
| 11 | `MemoryAllocSys` + `MemoryCpuMap` | 16 MiB pushbuffer in system memory | |
| 12 | `QueryCopyEnginesCaps` | | usable = supported and not GRCE; each must report `sysmem` and `p2p` |
| 13 | per usable copy engine: `TsgAllocate`; `ChannelAllocate` x 2 | 1024 GPFIFO entries, GPFIFO and USERD in video memory | first channel also allocates the semaphore page (`MemoryAllocSys` + `MemoryCpuMap`) |
| 14 | `PmaAllocPages` | one 2 MiB root chunk, pinned | page directory of the kernel tree |
| 15 | `SetPageDirectory` | kernel address space, 4 entries, video memory | |
| 16 | with other registered GPUs: `GetP2PCaps` (one per pair), with NVLink `P2pObjectCreate` and identity mappings of the peer's memory; `DupAllocation` of semaphore pages | | the eight-GPU capture takes this; one visible GPU does not |

What UVM itself does to the GPU during registration, unconditionally:

| Step | Action | Mechanism |
|---|---|---|
| A | read fault buffer GET and PUT | MMIO through RM-provided mappings |
| B | prefetch-fault control: `PRF_FILTER = SEND_ALL` | MMIO read-modify-write through `pPrefetchCtrl` |
| C | per channel an "Init channel" push: `SET_OBJECT` of the copy class (0xc3b5) on subchannel 0 and of 0xc076 on subchannel 5, then a copy-engine semaphore release; waited for synchronously | pushbuffer, GPFIFO entry, `GP_PUT`, doorbell |
| D | kernel page-tree init: memcopy of 4 zero PDEs into the directory | one push |
| E | enable the replayable-fault interrupt | MMIO write `*pPmcIntrEnSet = replayableFaultMask` |

Not done at registration: memory tests, clears of video memory, access counters (`access_counters_supported` is
false in `uvm_volta.c`), flat mappings. Fault servicing, migration, eviction, non-replayable fault fetch are lazy and
never reached by the workload. One exception: `HasPendingNonReplayableFaults` is called from UVM's interrupt top
half for every interrupt RM forwards while the GPU is registered.

Registration fails (status passed to libcuda) when any call above fails, when `subdeviceCount != 1`, the classes or
architecture are unknown to UVM's HAL tables (`NV_ERR_INVALID_CLASS`), no copy engine is usable
(`NV_ERR_NOT_SUPPORTED`), or a channel's init push does not complete.

### 3.4 What is unavoidable

What userspace can observe from the sixteen ioctls is small: the statuses, the range group ids, the three
`UVM_REGISTER_GPU` outputs, the pageable flag, and the pool's memory through `mmap`. A table-driven implementation
reproduces all 192 captured replies with no GPU (section 6.2).

What the RM and the GPU must have seen for the later CUDA steps to work:

| Effect | Produced by | Why it is needed | Evidence |
|---|---|---|---|
| The channel VA space has a page directory | `UVM_REGISTER_GPU_VASPACE` -> `SetPageDirectory` on the duplicate of the user's VA space | the VA space is externally owned: RM builds no tables for it. RM rejects a non-externally-owned VA space in `DupAddressSpace` (`NV_ERR_INVALID_FLAGS`) and stores the root for later channel instance blocks; a context share cannot be created before the directory exists (`NV_ERR_INVALID_STATE`) | [S†] `nv_gpu_ops.c`, `gpu_vaspace.c`, `kernel_ctxshare.c`; constants of `_nv046800rm`, `_nv046861rm` [D†] |
| PTEs for the 27 external allocations at the VAs libcuda chose | `UVM_MAP_EXTERNAL_ALLOCATION` | pushbuffers, GPFIFO-visible data, heaps and user buffers are addressed by the GPU through this VA space only; no `RM_MAP_MEMORY_DMA` occurs | [O], [S] |
| Context buffers of each graphics channel mapped and their VAs told to RM | `UVM_REGISTER_CHANNEL` -> `GetChannelResourcePtes`, `BindChannelResources` (control `0x2080012b` PROMOTE_CTX; sets the channel's context-bound flag, also for copy channels) | RM does not map or promote context buffers in an externally owned VA space; a graphics channel is not schedulable until bound | [S†]; the control body is not in the public tree |
| The semaphore pool at `0x206a00000` in GPU and CPU address space | `UVM_ALLOC_SEMAPHORE_POOL`, `mmap` | shared system memory the GPU writes and libcuda reads; with no ioctl between launch and copy-back, this is the likely completion path [I] | [S], [O] |
| The reflected-message PTE at the 4 KiB page | `UVM_MAP_DYNAMIC_PARALLELISM_REGION` | the PTE kind is fixed by UVM; whether `native-hello` touches the page is not established | [S†] |
| TLB invalidation | every map and unmap | required before memory behind a removed mapping is reused; stock also invalidates after a new mapping. Whether the hardware needs it for an invalid -> valid change is not established | [S†], [I] |

What stock UVM additionally needs but the workload does not: its own kernel address space, its channels on the copy
engines, the pushbuffer, PMA with eviction callbacks, the fault buffers and their interrupt, P2P and NVLink
queries. In stock UVM these are **not** optional: on Volta every page-table write is a copy-engine method and every
TLB invalidate a HOST method on a UVM-owned channel (`uvm_mmu_use_cpu()` is false because
`ce_phys_vidmem_write_supported` is true in `uvm_volta.c`), and registration fails without them [S†].

So: the ioctls **can** be satisfied without UVM's own channels by a different implementation that writes the same
PTEs by other means; they cannot be satisfied by the stock module without them.

Page-table format UVM builds on Volta (same as RM's version-2 format) [S†]: 49-bit VA; PD3 bits 48:47 (4 entries),
PD2 46:38, PD1 37:29, dual PD0 28:21 (16-byte entries, big-page and small-page halves), PTE 64 KiB 20:16 or 4 KiB
20:12; 8-byte PTEs: VALID 0, APERTURE 2:1 (0 video, 1 peer, 2 system coherent, 3 system non-coherent), VOL 3,
ENCRYPTED 4, PRIVILEGE 5, READ_ONLY 6, ATOMIC_DISABLE 7, address >> 12 at 8 (system 53:8, video 32:8), KIND 63:56.
A 2 MiB mapping is a PTE in a PD0 slot. External and context-buffer PTEs are built by RM
(`nvGpuOpsBuildExternalAllocPtes`, `_nv046777rm`) and only copied by UVM.

## 4. Interfaces: the RM side

### 4.1 The 73 thunks [A]

Every exported `rm_gpu_ops_*` is `NV_ENTER_RM_RUNTIME; call inner; NV_EXIT_RM_RUNTIME` with no lock. The first call
target of each was read from the relocated instructions by `tools/check_uvm_gpu_ops_binary.py` (73 `thunk` lines of
the record; they equal the table `uvm::gpu_ops::ENTRY_POINTS`, compared by test). REA Ghidra cross-checks:
`rm_gpu_ops_create_session` assembly (call to `0x62224b0` = `_nv046789rm`), callees of `rm_gpu_ops_destroy_session`
(`0x6222590` = `_nv046793rm`) and of `rm_gpu_ops_get_gpu_info` (`0x6228b50` = `_nv046818rm`).
`pma_register_callbacks` and `pma_unregister_callbacks` call `_nv051475rm` / `_nv051496rm` between two runtime
helpers (`_nv059482rm`, `_nv059473rm`).

### 4.2 Which entry points the workload reaches under stock UVM [S†]

`nv_uvm_interface.c` exports 76 wrappers over 73 entry points; 4 wrappers call none.

| Phase | Entry points (`rm_gpu_ops_...`) |
|---|---|
| module load / unload | create_session, destroy_session |
| `UVM_REGISTER_GPU` | get_gpu_info, device_create, get_fb_info, init_fault_info, own_page_fault_intr, query_caps, address_space_create, get_ecc_info, get_nvlink_info, get_pma_object, pma_register_callbacks, memory_alloc_sys, memory_cpu_map, query_ces_caps, tsg_allocate, channel_allocate, pma_alloc_pages, set_page_directory; with two or more GPUs get_p2p_caps, dup_allocation; with NVLink peers p2p_object_create |
| `UVM_REGISTER_GPU_VASPACE` | dup_address_space, set_page_directory (pma_alloc_pages if needed) |
| `UVM_MAP_EXTERNAL_ALLOCATION` | dup_memory, get_external_alloc_ptes (pma_alloc_pages if needed) |
| `UVM_REGISTER_CHANNEL` | retain_channel, get_channel_resource_ptes, bind_channel_resources |
| `UVM_FREE` | free_duped_handle |
| `UVM_UNREGISTER_CHANNEL` | stop_channel, release_channel |
| `UVM_UNREGISTER_GPU_VASPACE` | unset_page_directory, address_space_destroy |
| last GPU reference dropped | channel_destroy, tsg_destroy, memory_cpu_ummap, memory_free, unset_page_directory, pma_free_pages, pma_unregister_callbacks, address_space_destroy, own_page_fault_intr, destroy_fault_info, device_destroy (p2p_object_destroy) |
| interrupt top half | has_pending_non_replayable_faults |
| never on a V100 for this workload | fault fetch and reporting, flush_replayable_fault_buffer, toggle_prefetch_faults, memory_alloc_fb, pma_pin_pages, the four access-counter calls, get_external_alloc_phys_addrs, the five paging-channel calls, report_fatal_error, the twelve ccsl calls, service_device_interrupts_rm (only with a pending ECC interrupt) |

Count: 40 distinct entry points for one GPU including full teardown (the names in the table above, also in
`uvm.json`), 42 with a second GPU, 44 with NVLink peers. The delegated study stated 41/43/45; the one-off difference
was not resolved.

RM -> UVM: the callbacks registered at module load (`isrTopHalf`, `suspend`, `resume`, `drainP2P`, `resumeP2P`;
`startDevice`/`stopDevice` NULL) and the PMA eviction callbacks registered per GPU.

### 4.3 Inner functions studied

| Entry point | Inner | Public name | What it does | Evidence |
|---|---|---|---|---|
| create_session | `_nv046789rm` -> `_nv046788rm` | nvGpuOpsCreateSession / nvGpuOpsCreateClient | 0x28-byte session; client by Alloc(0, 0, &h, class 0, &h, 4); Share(h, h, revoke-dup-from-all); on Share failure Free and return its status; two rwlocks | [D] REA + [E] |
| destroy_session | `_nv046793rm` | nvGpuOpsDestroySession | NULL accepted; asserts both trees empty; Free(h, h); locks destroyed | [D] + [E] |
| get_gpu_info | `_nv046818rm` | nvGpuOpsGetGpuInfo | section 4.4 | [D] + [A] (link scans) + [E] |
| (helper) | `_nv028356rm` | findDeviceClasses | class list queried twice (`0x800201`); zero classes -> `0x1a` (zero-size allocation); skips `0xc572`; keeps the largest class per category | [D] + [E] |
| (helper) | `_nv017016rm` | allocNvlinkStatus | `0x20803002`, 0x3420 bytes; `NOT_SUPPORTED` counts as an all-zero status | [D] + [E] |
| (helper) | `_nv054095rm` | rmControlToUvmNvlinkVersion | 0xff -> 0, 1 -> 2, 2 or 4 -> 3, 5 or 6 -> 4, 7 -> 5, 8 -> 6, else assert and all ones | [D] + [E] |
| (helper) | `_nv018690rm` | calculatePCIELinkRateMBps | speeds 1..6; **no division by two** (the public source of this version halves it): Gen3 x16 gives 15753 | [D] + [E] |
| dup_address_space | `_nv046800rm` | nvGpuOpsDupAddressSpace | statuses 0x31, 0x5a, 0x29 as in the source; structure is 0x90 bytes | [D†] |
| set_page_directory | `_nv046861rm` | nvGpuOpsSetPageDirectory | control `0x801813`, 0x20 bytes, flags `(vidmem ? 0 : 1) | 8`, subDeviceId instance + 1, `0x56` when a directory is already set | [D†] |
| get_external_alloc_ptes | `_nv046815rm` -> `_nv046816rm` -> `_nv046777rm` | nvGpuOpsBuildExternalAllocPtes | the sequence of error constants matches the source order (0x1f, 0x1f, 0x20, 0x2e, 0x1f, 0x1f, 0x1d, 0x56, 2, ...); bit operations not compared | [D†] |

Differences from the public source found so far: the PCIe rate (above), the size of `gpuAddressSpace`, and the class
predicate for SEC2 (the closed object files `0x95a1` and `0xcba2` under it; the source only `0xcba2`) [E].

### 4.4 `_nv046818rm` (nvGpuOpsGetGpuInfo) step by step [D] + [E]

All failures after the client exists free subdevice (handle 2), device (handle 1) and client, in that order, as far
as they were allocated.

| # | Operation | Output (`UvmGpuInfo` offset) |
|---|---|---|
| 1 | GPU by UUID (`_nv031406rm`, flags 2); absent -> `0x12`. Access check (`nv_is_gpu_accessible`); denied -> `0x1b` | |
| 2 | client (`_nv046788rm`) | |
| 3 | control `0x274` (0x110 bytes: uuid, format 2 at +0x100) | device instance +0x108, subdevice instance +0x10c |
| 4 | Alloc class 0x80 as handle 1 (0x38 bytes, deviceId); Alloc class 0x2080 as handle 2 (4 bytes) | uuid (0x40) copied |
| 5 | control `0x20801701` (16 bytes) | gpuArch, gpuImplementation (0x50, 8 bytes) |
| 6 | control `0x20800110` (0x84 bytes) | name (0): at most 63 characters and a terminator; bytes after it untouched |
| 7 | control `0x800289` on the device; mode 2 -> Alloc 0xa080, control `0xa0800301` (0x48 bytes, capability bits at +0x34: bit 11, bit 19), Free | virtMode (0x6c): 0, 1, 2 (heavy) or 3 |
| 8 | findDeviceClasses | gpuInTcc (0x64) = 0; hostClass, ceClass, computeClass (0x58..0x60), written even on failure |
| 9 | control `0x800280` | subdeviceCount (0x68) |
| 10 | direct reads of the graphics manager | gpcCount, maxGpcCount, tpcCount, maxTpcPerGpcCount (0x74..0x80); zeros when its information is missing |
| 11 | control `0x20801303` (0x404 bytes, one entry, index 0x39) | accessCntrBufferCount (0x84) |
| 12 | MIG in use: SMC branch (not reproduced) | smcEnabled.. (0x88..0x94) untouched otherwise |
| 13 | control `0x20800119` | isSimulated (0x70) |
| 14 | Alloc class 0xcb33 (4 bytes: client); control `0xcb330101` (6 bytes; feature at +3, multi-GPU mode at +5); feature 1 -> `0x56`; feature 2 or mode 1 -> control `0xcb33010c` (8 bytes), state 1 or 3 sets key rotation; Free | conf-compute caps (0x98, 0x99) |
| 15 | control `0x20801823` (0x1a4 bytes, index 0x33): 0 PCIe (index 3: speed bits 3:0, width bits 9:4), 1 NVLINK (status, scan for NPU links), 2 C2C (`0x2080182b`, 0x1c bytes; link down or remote not CPU -> `0x40`) | sysmemLink (0x9c), sysmemLinkRateMBps (0xa0) |
| 16 | KernelMemorySystem absent -> `0x57`; window only with the ATS property | systemMemoryWindowStart/Size (0xa8, 0xb0) |
| 17 | NVLINK status; scan for switch links | connectedToSwitch (0xb8); only when connected: 0xc0 and 0xd8 (KernelNvlink bases or all ones) |
| 18 | NVLINK status; scan for GPU peers of one common version | nvlDirectConnect (0xe3), window start (0xe8, all ones by default) |
| 19 | 4 x control `0x20800102` (0x234 bytes; indexes 0x3a, 0x30, 0x42, 0x44) | egmEnabled (0xc8), egmPeerId (0xc9), egmBaseAddr (0xd0), atsSupport (0xe0), nonPasidAtsSupport (0xe1), cdmmEnabled (0xe2) |

Link scans [A] (`_nv046818rm` +0x970.., +0x11b0.., `_nv029342rm`): a link counts when its bit is set in the 32-bit
mask at +0 or in the 64-bit word at +0x10 of the status, `connected` (+0x38 of the 0xd0-byte entry at
0x20 + 0xd0 x index) is non-zero and `loopProperty` (+0x39) is zero; the version byte (+0xf) is zero-extended; the
NPU and switch scans take the version of the first matching link seen while the accumulated line rate (+0x24) is
still zero; the peer scan gives "invalid" when two GPU links differ.

For a V100 on x86 the path is steps 1-11, 13, 14 (no conf compute), 15 (PCIe), 16-19: 27 RM API calls [E, case
`gpu-info-v100`]. Values the RM must supply: architecture `0x140`, classes `0xc36f` / `0xc3b5` / `0xc3c0` from the
class list, one subdevice, PCIe capability word.

### 4.5 What the other calls need [S†]

From the source study of `nv_gpu_ops.c` (about 6,500 lines for the calls the workload reaches); grouping also
recorded in `ENTRY_POINTS`:

| Group | Entry points | Engine state |
|---|---|---|
| object model and static information | device_create/destroy (session-shared device and subdevice, usermode region class 0xc361 mapped write-only, ECC and NVLink init, FB info cache, class search), query_caps, get_ecc_info, get_nvlink_info, get_p2p_caps | device and subdevice classes, class list, BAR0 mapping; `get_fb_info` needs the heap |
| GMMU | address_space_create/destroy, dup_address_space, set/unset_page_directory, get_external_alloc_ptes, memory_alloc_sys (maps into UVM's kernel VA space) | VA space objects, version-2 format tables, walker, TLB invalidate; for the kernel VA space the instance-block PDB update, which is **stripped from the public source** (`_gmmuWalkCBUpdatePdb`) |
| memory | dup_memory, free_duped_handle, get_pma_object, pma_*, memory_alloc_fb, memory_cpu_map, memory_free | Memory objects, DupObject, PMA, IOMMU mapping of system memory, BAR1 |
| channels | tsg_allocate, channel_allocate (GPFIFO, notifier, USERD in video memory through BAR1, class 0xc36f under the group, 0xc076, copy class 0xc3b5, work-submit token, schedule), query_ces_caps, retain_channel (class 0xc574 retainer, TSG and context-share duplicates), stop_channel, release_channel | KernelFifo, runlists, a working copy engine |
| faults | init_fault_info (class 0xc369, client shadow buffer), own_page_fault_intr (software mask bit only), has_pending / get_non_replayable_faults, service_device_interrupts_rm | MMU fault buffers, the interrupt top half |
| graphics context | retain_channel resources (control `0x20801219`: MAIN, PATCH, PM per group; BUNDLE_CB, PAGEPOOL, ATTRIBUTE_CB, PRIV_ACCESS_MAP, UNRESTRICTED_PRIV_ACCESS_MAP per device; eight buffers expected on a V100 [I]), get_channel_resource_ptes, bind_channel_resources (PROMOTE_CTX `0x2080012b`), stop_channel's EVICT_CTX `0x2080012c` | KernelGraphics context buffers; the PROMOTE/EVICT handlers exist only in the closed object |

`SetPageDirectory` on an **externally owned** VA space (the user's): validation, then the root memory descriptor is
stored (`pExternalPDB`); no hardware write; channels created afterwards take it for their instance block. On UVM's
own (shared-management) kernel VA space it migrates RM's root entries into the new directory and rewrites bound
instance blocks [S†]. The first is all option B needs; the second belongs to option A.

## 5. Options

### 5.1 Option A: the stock `nvidia-uvm.ko` on the Rust driver

| Aspect | Finding |
|---|---|
| Entry points to provide | 40 for the single-GPU workload (4.2); plus the callback registration, the interrupt top-half hook and the open-layer wrappers of `nv_uvm_interface.c` (ISR stack allocation, `nvidia_dev_get_uuid`, PCI info, dynamic-power reference) |
| Engine state at `UVM_REGISTER_GPU`, before any user channel exists | kernel VA space with RM-written mappings of system memory (pushbuffer, semaphore page) and the shared-management directory swap; PMA with pinned 2 MiB allocation; one channel group and two channels per usable copy engine with USERD and GPFIFO in video memory behind BAR1, usermode doorbell, copy class object; **the copy engine must execute** (init push and directory init are waited for); MMU fault buffer object with the hardware buffer enabled; fault interrupt ownership; ECC status; NVLink status (may answer not supported); P2P caps when more than one GPU registers |
| Engine state per ioctl afterwards | RM-side PTE construction for arbitrary Memory objects and for context buffers, PROMOTE_CTX, channel retain/stop |
| Coexistence | module name, `/proc/driver/nvidia-uvm`, kmem cache names and the `nvUvmInterface*` imports collide with the loaded original; a renamed build of the proprietary package's UVM source is needed (see `rmapi-implementation-notes.md` 1.3) |
| Size | RM side: about 6,500 lines of `nv_gpu_ops.c` behaviour plus the engine services underneath, of which the closed-only parts are the PDB update, PROMOTE/EVICT, internal stop, GV100 CE capability mapping, GV100 fault register mappings. UVM side: nothing to write |
| Fidelity | exact, including managed memory, faults and multi-GPU |

### 5.2 Option B: a minimal compatible UVM inside the Rust driver

| Aspect | Finding |
|---|---|
| What it implements | the sixteen ioctls and the pool `mmap`; precise refusals for the other 29 routed commands. CPU side is done (section 6.2) |
| What replaces UVM's channels | the driver writes the page tables of the user VA space itself: directory and tables in **system memory** written by the CPU, and TLB invalidation through the RM's own register path. System-memory page tables are a configuration the stock module supports (`uvm_page_table_location=sys`), so the RM-visible interface (`SetPageDirectory` with a system-memory root, PDEs with the system aperture) is one the original RM implements [S†]; the writer differs (CPU instead of copy engine) |
| RM operations it needs | the same inner functions as option A for the per-context steps: dup_address_space, set/unset_page_directory (externally owned case only: software), address_space_destroy, dup_memory, get_external_alloc_ptes, free_duped_handle, retain_channel, get_channel_resource_ptes, bind_channel_resources, stop_channel, release_channel; from registration only get_gpu_info and device_create. 14 entry points instead of 40 |
| What it does not need | UVM kernel VA space, UVM channels and pushbuffer, a copy engine for UVM's own use, PMA eviction, MMU fault buffer object, fault interrupt, P2P/NVLink |
| Its own GPU-facing work | page-table memory (DMA-mapped pages), PDE/PTE writes from RM's PTE buffers, the pool (zeroed pages, system-aperture PTEs with ATOMIC as requested, `mmap`), the reflected-message PTE, TLB invalidate, teardown order |
| Size | CPU layer 1,586 lines of Rust (done); backend estimated 1,500 to 2,500 lines plus a kernel node with `mmap` and VMA close handling [I] |
| Fidelity | observed replies exact; GPU-visible page tables functionally equal but placed in system memory and written without pushes; no managed memory, no fault handling: a GPU fault in the context is fatal for it. Other CUDA workloads that use `cuMemAllocManaged`, multi-GPU peer access or tools ioctls are refused |

### 5.3 Recommendation

Both options sit on the same RM-side functions for everything after GPU registration, and the original `nvidia.ko`
side is part of the project goal either way. Recommended order:

1. Continue the RM side (this slice: session, GPU information) with device_create, dup_address_space,
   set/unset_page_directory for the externally owned case, dup_memory, get_external_alloc_ptes, the channel calls.
   Each is needed by both options and each can be compared with the closed object in the same harness.
2. Put option B's backend on exactly those functions (not on private shortcuts), with system-memory page tables.
   This reaches the first workload with the engine state the RM path needs anyway (BAR1 mappings, user channels,
   graphics, copy engine for the user's own channels) and nothing UVM-specific.
3. Then complete option A's registration-time calls and run the stock module as a renamed second instance; it is
   the conformance test for the interface and the route to managed memory. It should replace option B as the
   default once it passes.

Trade-off stated plainly: option B first is faster to a first run and adds code that is not part of the original
(the page-table writer and pool); option A first adds nothing foreign but puts UVM's kernel channels, the copy
engine, PMA pinning and the fault buffer object on the critical path before any CUDA call can succeed.

## 6. What the Rust driver reproduces

### 6.1 RM side: `src/nvidia/src/uvm/gpu_ops.rs`

Pure functions over two provider traits: `RmApi` (the Alloc, Control, Free and Share slots of the kernel RM API
table, plus the class-list control, whose block carries a kernel pointer) and `GpuLookup` (the GPU-object reads of
2.2). Outer `Err(Unavailable)` = a provider or branch is missing; `Ok(status)` = executed original status.

| Function | Original | Oracle |
|---|---|---|
| `create_session`, `destroy_session` | `_nv046789rm`, `_nv046788rm`, `_nv046793rm` | 6 cases: success, Alloc failing (2 statuses), Share failing (2), NULL destroy |
| `get_gpu_info` (with `find_device_classes`, `nvlink_version_to_link`, `pcie_link_rate_mbps`, the three link scans) | `_nv046818rm` and helpers | 414 cases: the V100 path (1); every RM API call of it failing in turn with statuses 0x65 and 0x56 (54); UUID unknown, access denied (2); other identity values (1); name lengths 0, 1, 62..65 (6); class lists (6); virtualization modes (4), vGPU capability bits (6) and a failing call on that path (30); conf-compute feature / multi-GPU mode / key-rotation combinations (31) and a failing call (28); PCIe capability words, 16 speed codes x 6 widths (96); unknown connection types (3); C2C (5) and a failing call (21); NVLINK status blocks, 48 randomized plus one NPU case (49), and a failing call on the NPU path with two statuses (54); GPU-object variants (12); information words (5) |
| `class_kind` | `_nv028356rm` classification | executed once per class id of the original's class table (279 records at `.data+0xb620`) and of the public predicates: 280 ids, 36 classified |
| `ENTRY_POINTS` | thunk targets | 73 thunks |

Record: `target/uvm/original-gpu-ops.txt` (421 cases, 8,894 RM API calls, SHA-256
`7ca4e444eaf774c0e830050587cb7ca2577f71c06edb2cdd81cac59dbf84a314`; regenerates identically). The replay test
`uvm::gpu_ops_tests::original_gpu_ops_record_is_reproduced` compares every request in order with its parameter
bytes, the status and all 240 output bytes over a 0xa5-filled block, with no mask. Three seeded mutations (first-link
rule, key-rotation mask, direct-connect default) each made it fail.

How the oracle runs the original: the whole object is loaded and relocated (loader and fixtures of
`tools/check_rmapi_binary.py`, imported unmodified); `rmapiGetInterface` returns a table whose slots record and
answer from the case; the GPU lookup returns a fixture GPU holding only the fields of 2.2; everything else, including
all helpers, is original instructions. The `deep` lines run session create and destroy with nothing replaced, down
to the original resource server (handles `0xc1d00000`..; destroy frees the client).

Not covered: the MIG branch (refused with `Unavailable`), allocation failures of the original's heap (the Rust code
takes caller-owned scratch buffers), the assertion records (kept in the record as `asserts` lines, not compared),
and locking (the inner functions take none; the helpers lock around `serverutilGenResourceHandle` only in the MIG
branch).

Every other entry point is refused by `gpu_ops::refuse` with the engine state it needs. Producers:

| Refused group | Producer that must exist first |
|---|---|
| device_create and the calls on a device | device/subdevice classes on an initialized GPU (rmapi owners), class 0xc361 with a CPU mapping of BAR0+0x810000, ECC status control `0x2080012f`, FB information controls (heap) |
| GMMU group | VA space class 0x90f1 with the externally-owned flag, `0x801806` VA caps, `0x20801109` FIFO info, the set-page-directory control `0x801813` |
| memory group | Memory classes with page lists, DupObject, PMA |
| channels | KernelFifo channel objects (user channels of the workload), retainer class 0xc574 |
| graphics context | context buffer allocation of KernelGraphics, PROMOTE_CTX |
| faults | fault buffer object and interrupt service: option A only |

### 6.2 UVM side, CPU half: `src/nvidia/src/uvm/ioctl.rs`, `va_space.rs`

| Piece | Content | Check |
|---|---|---|
| `ioctl::ROUTES` | the 45 routed commands: number, name, block size, `rmStatus` offset, init check, heap flag | [S] compiled from both source trees: `tools/check_uvm_ioctl_layout.py`, record SHA-256 `a0e508f4...e4ed24aa`; test `ioctl_layout_matches_the_public_headers` (also the 47 field offsets the handlers use); the sixteen observed sizes equal the captured ones [O] |
| `va_space::File` | file states; `UVM_INITIALIZE`, `UVM_MM_INITIALIZE`; dispatch as `uvm_ioctl` (stale `rmStatus` overwritten, global status, `NV_ERR_ILLEGAL_ACTION` before init, `-ENOSYS` for unrouted numbers, `UVM_DEINITIALIZE` 0); `mmap` (`-EBADFD`, `-EOPNOTSUPP`, `-EINVAL`, `-EADDRINUSE`); VMA close; release | [S] transcribed unit cases |
| `va_space::VaSpace` | range tree with the five range types, external mappings per GPU, range groups, GPU and GPU VA space registration, channel registration with window placement and group sharing, semaphore pool attributes, reflected ranges, `uvm_gpu_can_address` | [S] transcribed unit cases (13 tests in `va_space_tests`); [O] capture replay |
| `va_space::Backend` | 20 operations: everything the handlers ask of RM or a GPU | not implemented (a recording mock in tests) |

Capture replay (`captured_uvm_requests_are_answered_as_by_the_original`): the 192 UVM ioctls of the payload capture
on two files, environment of the proprietary build, a backend that accepts everything. **All 192 replies are
byte-identical; no mask.** The backend reports no context buffers for the graphics channels (which buffers they have
is RM state the capture does not contain; no reply byte depends on it). After the last request no range and no
channel is left.

Statuses implemented from the source, in the order the module checks them:

| Ioctl | Checks |
|---|---|
| create external range, free, reflected range | base or length not 4 KiB aligned, zero, or wrapping -> `INVALID_ADDRESS` |
| create external range | overlap -> `UVM_ADDRESS_IN_USE` (0x68) |
| map external | range form -> `INVALID_ADDRESS`; count 0 or > 256 -> `INVALID_ARGUMENT`; no external range containing base or ending before the request -> `INVALID_ADDRESS`; per entry: mapping type > 3, caching type > 2, compression >= 2, format > 1, element bits not in {0,1,2,4,5,6}, exactly one of format and element bits default -> `INVALID_ARGUMENT`; GPU without a GPU VA space -> `INVALID_DEVICE`; no-PLC compression on a GPU without PLC -> `INVALID_DEVICE`; not addressable -> `OUT_OF_RANGE`; then backend statuses; on failure the mappings of this call are removed |
| free | not exactly one range -> `INVALID_ADDRESS`; managed or channel range -> `INVALID_ADDRESS`; pool still mapped by the CPU -> `INVALID_ARGUMENT` |
| validate | exact extent or `INVALID_ADDRESS` |
| reflected range | no GPU VA space -> `INVALID_DEVICE`; not addressable -> `OUT_OF_RANGE`; not one supported page aligned to its size -> `INVALID_ADDRESS`; overlap |
| semaphore pool | range form (page size); count > 256 -> `INVALID_ARGUMENT`; overlap first; per entry type errors -> `INVALID_ARGUMENT`, unregistered GPU -> `INVALID_DEVICE`, second cached GPU -> `INVALID_ARGUMENT`; not addressable -> `OUT_OF_RANGE` |
| register GPU | backend status; already registered -> `INVALID_DEVICE` (after the retain, then released) |
| register GPU VA space | GPU not registered -> `INVALID_DEVICE`; mm needed but not alive -> `PAGE_TABLE_NOT_AVAIL`; backend create; already has one -> `INVALID_DEVICE` (after the duplicate was made); set-page-directory status |
| register channel | no GPU VA space -> `INVALID_DEVICE`; retain status; resources and bad window -> `INVALID_ADDRESS`; same (client, channel) -> `INVALID_CHANNEL`; window end >= 2^40 -> `OUT_OF_RANGE`; no hole -> `INVALID_ADDRESS` |
| unregister channel | unknown -> `INVALID_CHANNEL` |
| destroy range group | unknown id -> `OBJECT_NOT_FOUND` |

Declared deviations and limits of the CPU half:

- Channel buffers of equal alignment are ordered by a stable insertion sort; the module uses the kernel's `sort()`
  (heapsort), whose tie order was not reproduced. It decides only which VA inside libcuda's window a buffer gets.
- A request that overlaps part of an existing external mapping needs `uvm_ext_gpu_map_split`: refused.
- Managed memory: a range created by `mmap` is tracked, but registering a GPU VA space while one exists is refused.
- No concurrency model: the adapter must serialize requests per file.
- The checks for coherent/non-coherent GPU mixes, ATS, integrated GPUs, access counters and
  `disallow_new_registers` are not modelled (not reachable on this system).
- A table full condition answers `NV_ERR_NO_MEMORY`.

There is no kernel node and no backend: nothing of this slice runs in the module yet.

## 7. Checklist to full workload support (recommended order, section 5.3)

Bring-up levels as in `HANDOFF.md` (4 BAR2, 6 FIFO host load, 7 graphics, 8 ACR); "user channels" means the RM
channel path of `rmapi-userspace.md` section 6.

| # | Step | Needs | Success criterion |
|---|---|---|---|
| 1 | done: session, GPU information, class predicates, thunk table | RM API provider | oracle replay passes |
| 2 | device_create / device_destroy with its controls (`0x274`, ECC `0x2080012f`, NVLink caps `0x20803001`, FB info `0x20801303`/`0x20801320`/`0x20800188`/`0x20801354`, class 0xc361 mapping) and query_caps, get_fb_info, get_ecc_info, get_nvlink_info | rmapi device, subdevice and usermode classes; heap figures (level 4 placement model) | oracle with the recording RM API, then against the Rust rmapi server |
| 3 | dup_address_space with `getAddressSpaceInfo`; set/unset_page_directory for an externally owned VA space | VA space class 0x90f1 with the externally-owned flag; GMMU format tables (exists for BAR2) | oracle; statuses 0x31, 0x5a, 0x29, 0x56; `bigPageSize` 0x10000 |
| 4 | dup_memory, free_duped_handle; get_external_alloc_ptes and the PTE builder `_nv046777rm` | Memory classes 0x40, 0x3e, 0x71 with page lists (video memory heap; system memory with DMA addresses) | oracle over memory descriptors: PTE bytes equal for video and system memory, 4 KiB / 64 KiB / 2 MiB |
| 5 | UVM node for option B: character device, per-file `File`, `mmap` and VMA close, launcher binding onto `/dev/nvidia-uvm` | steps 1-2 for `UVM_REGISTER_GPU` | guest test of the node; captured sequence up to `UVM_CREATE_RANGE_GROUP` replies as captured |
| 6 | option B backend, VA space part: system-memory directory and tables, `SetPageDirectory`, PDE/PTE writes from step 4's buffers, TLB invalidate through the RM register path | steps 3-4; BAR1/BAR2-independent (CPU writes to kernel pages); the existing invalidate (`bar2-tlb` work) generalized to a PDB argument | page-table bytes equal a model built from the stock formats; unmap leaves tables empty |
| 7 | semaphore pool and reflected PTE in the backend | step 6 | CPU and GPU see the same pool pages |
| 8 | retain_channel, get_channel_resource_ptes, bind_channel_resources (PROMOTE_CTX recovered from the closed object), stop_channel, release_channel | user channels (FIFO level beyond 6: channel objects, groups, instance blocks with the external PDB), graphics context buffers (level 7 and the context allocation path) | graphics channel schedulable after `UVM_REGISTER_CHANNEL`; `0xa06c0101` succeeds |
| 9 | first workload under option B | steps 5-8 and the RM checklist of `rmapi-userspace.md` | `native-hello` verifies its 64 words |
| 10 | option A, registration: address_space_create with the shared-management directory swap (PDB update from the closed object), memory_alloc_sys + CPU map, PMA object and pinned allocation, tsg/channel_allocate with USERD in video memory through BAR1, copy class, schedule, query_ces_caps (GV100 PCE-LCE mapping), init_fault_info with the fault buffer object, own_page_fault_intr, interrupt top-half forwarding | BAR1 page tables, kernel-owned channel on a copy engine that executes, fault buffer hardware state, PMA | stock module (renamed build of the proprietary package's source) registers the GPU: its init pushes complete |
| 11 | option A, workload: stock module serves the workload; then two GPUs (get_p2p_caps, dup_allocation) | step 10 | `native-hello` passes with the stock UVM on the Rust driver |

## 8. Open questions

| Question | What would settle it |
|---|---|
| Which `rm_gpu_ops_*` calls does the loaded module make for this workload, in what order, with what results? Section 3 is from source reading. | Tracing the 73 symbols of the loaded original during a baseline run (kprobes or ftrace). **Not allowed without the user's approval; not run.** A cheaper partial check that touches nothing: none known |
| Is the closed `gvaspaceExternalRootDirCommit` for an externally owned VA space really software-only (no instance-block write, no TLB invalidate)? | REA on the handler of control `0x801813` (search the control table for the method id) and its callee; [A] reading of the externally-owned branch |
| Body of PROMOTE_CTX (`0x2080012b`), EVICT_CTX (`0x2080012c`) and the internal stop-channel control: how the VAs reach the context header, and what "context bound" gates | REA from the control table entries; compare with the graphics dossier's context install `_nv019334rm` |
| Exact list, sizes and alignments of the context buffers behind the `0xea7000` window on a V100 | REA of the `0x20801219` handler and the static-info sizes; or the harness on the constructed GPU once graphics static information exists |
| Does the hardware need a TLB invalidate after an invalid -> valid PTE change in a VA space that has running channels? | Hardware experiment under option B (omit, observe faults) once channels run; until then always invalidate |
| Does `native-hello` touch the reflected-message page or rely on the pool for completion? | Run under option B with the pool pages watched (CPU-side page protection) |
| Order the kernel's `sort()` leaves equal-alignment context buffers in | Port `lib/sort.c` of 5.15 and compare with a userspace build of it |
| Does `UVM_REGISTER_GPU` on the loaded module take the NVLink peer path on this board (identity mappings, `P2pObjectCreate`)? | The trace above, or `nvidia-smi nvlink` output from the user |
| Number of usable copy engines stock UVM sees on a GV100 (number of UVM channel pools) | `query_ces_caps` in the harness once KernelCE state can be constructed; or the trace |

## Slice 2 (2026-11-20): the per-context RM side, executed

Rules as in `BRIEF.md`. New in this section: **[E2]** = the original entry point executed under Unicorn by
`tools/check_uvm_gpu_ops2_binary.py` on the GPU object the original itself constructs for the traced V100
(`check_rmapi_binary.gpu_world`: core init, probe, attach, base PreInit sweep, KernelMemorySystem PreInitLocked),
with the user's client, device, subdevice and VA spaces allocated by the original resource server. The RM API table
the entry points obtain from `rmapiGetInterface` (`_nv054239rm`) is a recording table: a request is either answered
by the case ("canned", for handlers that need engine state the fixture lacks) or passed to the original slot function
("real"). Record `target/uvm/original-gpu-ops2.txt` (211 cases, 734 operations, 4,989 requests, SHA-256
`742bf643...e7ad071c`), replayed by `uvm::gpu_ops2_tests` with no mask. [A] in this section is REA Ghidra
`procedure_assembly` of `_nv034568rm`; [D] is the on-disk Ghidra export unless REA is named.

Nothing here ran against a GPU, a node of the loaded driver, libcuda or a CUDA program.

### S2.1 Entry points: chain, requests, evidence

Interface numbers: 1 = `RMAPI_EXTERNAL_KERNEL`, 4 = `RMAPI_GPU_LOCK_INTERNAL` (requests issued after the entry
point took its lock set). Lock set = arguments of `_nvGpuOpsLocksAcquire` `_nv014211rm` (API lock flags, client lock
flags, client, GPU locks), observed at its entry [E2].

| Entry point | Chain | RM API requests in order (interface) | Lock set | Evidence, cases |
|---|---|---|---|---|
| device_create | `_nv046795rm` | 1: control `0x274`; Alloc `0x80` {deviceId, hClientShare = session}; Alloc `0x2080`; Alloc `0xc361` (no params) + MapToCpu(0, 0x10000, flags 2 = write-only); control `0x2080012f` (0x5b8); if ECC enabled on every supported unit: Alloc `0x90e6`, MapToCpu(0, 0x1000, flags 1), control `0x90e60101`, Alloc `0x7e` {session, 0, 0x7e, notifier 0x70, callback}, control `0x20800301` {0x70, 1}; control `0x20803001` (0x30); if caps byte 0 bit 0 and byte 1 bit 5: (Alloc `0x90e6` unless ECC made one), MapToCpu, `0x90e60101` (mask at +0xc), Alloc `0x7e` {notifier 0xbe}, `0x20800301` {0xbe, 2}; controls `0x20801303` (indexes 9, 0x15, 0x18, 0x1e), `0x20801320`, `0x20800188`, `0x20801354`; class list twice | none (API read lock around single lookups) | [D]+[E2] 105 cases (214 calls): V100 path; each of its 18 requests failing with 0x65 and 0x56; ECC and NVLink capability variants and each request of the NVLink-recovery paths failing; FB variants; zero-FB; class lists; two devices of one GPU in both destroy orders; SMC arguments |
| device_destroy | `_nv046796rm` (`_nv030307rm`, `_nv030306rm`, `_nv030305rm`, `_nv046858rm`) | 1: UnmapFromCpu + Free of the usermode region; `0x20800301` {0x70, 0}, UnmapFromCpu + Free of the ECC interrupt tree, Free of the event; Free subdevice; Free device (last reference only) | none | [D]+[E2] 34 calls in the same cases |
| dup_address_space | `_nv046800rm` -> `_nv029315rm` | 1: DupObject(session, device, src client, src VA space, flags 1); control `0x801806` (0xc0, hVASpace at +0xa4); control `0x20801109` (0x808; only {1, 3} initialized) | none | [D]+[E2] 12 cases of its own (failing requests, refused handles, other device, no usermode region, two duplicates); 109 calls in all |
| address_space_create | `_nv046771rm` -> `_nv029315rm` | 1: Alloc `0x90f1` {index 0, flags 0 / 4 / 0x14, vaSize, vaBase}; then as above | none | [D]+[E2] 9 cases, 9 calls |
| address_space_destroy | `_nv046772rm` | 1: Free(handle) (the allocation trees are empty on these paths) | none | [D]+[E2] 9 calls |
| set_page_directory | `_nv046861rm` (`_nv046799rm`, `_nv046805rm`) | 4: control `0x801813` (0x20: physAddress, numEntries, flags `(video ? 0 : 1) | 8`, hVASpace, chId 0, subDeviceId instance + 1, pasid) | (2, 1, session, 3) | [D]+[E2] 63 calls in 51 cases incl. entry counts, addresses, pasid, aperture byte, control / lock / page-registration failures |
| unset_page_directory | `_nv046867rm` | 4: control `0x801814` (8: hVASpace, subDeviceId) | (2, 1, session, 3) | [D]+[E2] 25 calls in the same cases |
| dup_memory | `_nv046802rm` -> `_nv026760rm` | 4: DupObject(session, device or subdevice like the original's parent, src, flags 1) | (0, 1, session, 3): API lock for writing | [D]+[E2] 16 calls in 9 cases (fixture Memory, original descriptor) |
| free_duped_handle | `_nv046808rm` | 4: Free(handle), issued whatever the lookups say | (2, 1, session, 0) | [D]+[E2] 10 calls |
| get_external_alloc_ptes | `_nv046815rm` -> `_nv046816rm` -> `_nv046777rm` | none | (0xa, 0 or 1, session, 3); the client lock is shared when system property +0x86 is set (it is in the constructed system object) | [D]+[E2] 228 calls in 28 cases |
| get_channel_resource_ptes | `_nv046811rm` -> `_nv046777rm` | none | (2, 1, session, 3) | [D]+[E2] 11 calls |
| release_channel | `_nv046853rm` -> `_nv014215rm` | 4: Free retainer, Free context-share duplicate, Free group duplicate | (2, 1, session, 3) | [D]+[E2] 6 calls (fixture retained structure) |
| bind_channel_resources | `_nv046776rm` (`_nv046810rm` = nvGpuOpsGetChannelData) | 4: control `0x2080012b` (0x230) on the RM subdevice, only when the channel has resources; then KernelChannel+0x28e = 1 | (2, 1, session, 3) | [D] only; **not implemented** |
| stop_channel | `_nv046863rm` | 4: control `0xa06f0112` (1 byte, bImmediate) with the **user's** client and channel handle; KernelChannel+0x28e = 0; for a GR channel control `0x2080012c` (0x14: engine 1, hClient = session, hChanClient, hObject) on the RM subdevice | (2, 1, session, 3) | [D] only; **not implemented** |
| retain_channel | `_nv046857rm` | per public source: DupObject of the channel group, DupObject of the context share under it, Alloc `0xc574` {hClient, hChannel}, control `0xc36f0108` on the user's channel, for GR channels control `0x20801219` | (2, 1, user's client, 3) | [S] only this slice; **not implemented** |

Structures of the closed object established by [D]+[E2] (the Rust types mirror them): `gpuDevice` 0x1a0 (rmDevice
+0, rmSubDevice +8, handle +0x10, subhandle +0x14, device/subdevice instance +0x18/+0x1c, gpuId +0x20, host +0x24,
CE +0x28, SEC2 +0x2c, compute +0x30, fault buffer +0x34, access counter +0x38, TCC/WDDM/MIG bytes +0x3c..+0x3e,
session +0x40, FB info +0x48..+0x87, UvmGpuInfo copy +0x88, descriptor map +0x178, paging mutex +0x198);
`deviceDesc` 0x60 (lock +0x38, handle +0x40, subdevice tree +0x48, count +0x50, arch +0x54, implementation +0x58,
gpuId +0x5c); `subDeviceDesc` 0xd8 (handle +0x38, refCount +0x40, SMC +0x48/+0x50, ECC offset/mask/mapping/
master/event/initialized/enabled +0x58..+0x71, NVLink the same +0x88..+0xa1, usermode region handle +0xb8 and
mapping +0xc0, P2P object +0xc8/+0xd0); `UvmGpuAddressSpaceInfo` 0x30 (bigPageSize +0, atsEnabled +8, time0/time1
pointers +0x10/+0x18 = usermode mapping + 0x80 / + 0x84 on Volta, maxSubctxCount +0x20, smcGpcCount +0x2c);
`gpuRetainedChannel` 0xb8 (device +0, session +0x18, GPU +0x20, 13 resource descriptors +0x30, engine type +0x98,
count +0x9c, channel id +0xa0, runlist +0xa4, group duplicate +0xac, context-share duplicate +0xb0, retainer +0xb4).

Behaviour of the original that differs from what the public source suggests, or that a caller must know [E2]:

- Every device_create maps the usermode region and runs ECC and NVLink set-up again, also on a shared RM
  subdevice. A failed create destroys the usermode region twice. A failed ECC or NVLink set-up leaves its
  `0x90e6` object, mapping and event allocated. The NVLink recovery flag (+0xa1) is never set, so the NVLink
  tear-down never issues a request.
- The two NvBool bytes of `0x20801354` and the FB_IS_BROKEN byte are copied unnormalized.
- dup_address_space on a VA space whose parent is a **subdevice** faults: assertion 0xaad, then a read through a
  null `Device` (+0x180). The Rust code refuses it.
- address_space_destroy does not revoke a committed directory: the next set_page_directory on a new duplicate of
  the same user VA space answers 0x56. Unset before destroy.
- unset_page_directory returns 0 also when no directory is committed.
- `bVidMemAperture` is tested as a byte (0x100 selects system memory).
- get_external_alloc_ptes with a mapping page size that divides the page size but has no page-table level
  (0x8000) faults in `_nv046777rm` (null level format). Refused in Rust.
- free_duped_handle frees the handle even when the memory lookup fails, and returns the lookup status.

Answers of the original's own handlers recorded in the cases (they belong to the VA-space slice of rmapi, which
has no body for these controls yet): `0x801813` on the user's externally owned space accepts exactly 4 entries
(1..3: 0x1f assertion 0xc53; 5 and more: 0x1f assertion 0xc54); a video-memory root is accepted at any address
(assertion 0xa2c when not page aligned); a system-memory root must be page aligned (0x1f), address 0 gives 0x3a,
a failing `nv_register_phys_pages` passes its status, one page is registered and unregistered by `0x801814`;
on a space RM manages itself the commit answers 0x56 (assertion 0xc63). On a shared-management space (what
stock UVM creates for itself) the commit returned 0x40 here because the fixture has no page-table memory:
a fixture limit, marked `fixture-limited` in the record.

### S2.2 Answers to the open questions of section 8

**(a) TLB invalidation by RM.**

| Path | Finding | Evidence |
|---|---|---|
| set_page_directory, externally owned space (the workload) | none. `_nv034568rm`: after the root descriptor exists, `vaspaceIsExternallyOwned` (vtable +0xb8) at 0x61b71c8 branches to 0x61b73e8: `_nv031390rm`(gpu) (0x40 with assertion 0x13b3 when true), then `GVAS+0xf8 = descriptor` when byte +0xf6 is set, return. The only call through GVAS vtable +0x1d8 (gvaspaceInvalidateTlb) in the function is at 0x61b721b, on the other branch | [A]; [E2]: no register read or write in any of the 63 calls |
| set_page_directory, shared-management space (UVM's own, option A) | one invalidate (vtable +0x1d8 with argument 1) **before** the root migration `0x6932540` (mmuWalkMigrateLevelInstance; FillEntries and CopyEntries callbacks replaced by 0x61b2ed0 / 0x61b2fc0; flag bit 4 of the control = ignore channel busy) | [A] for the call order; not executed (fixture limit) |
| unset_page_directory, externally owned | none: `_nv034570rm` destroys the descriptor and clears GVAS+0xf8 | [D]; [E2] no register access |
| unset_page_directory, shared management | invalidate (vtable +0x1d8, 1) first, then migration back to the RM root | [D] |
| get_external_alloc_ptes, get_channel_resource_ptes | no TLB invalidate. For a mapping of **system memory that is not volatile** the builder evicts the framebuffer L2 cache (`kmemsysCacheOp`): it reads `0x70000`, `0x70010`, `0x70004` and writes 1 to each, in that register order (reads and writes were recorded as two lists; their interleaving was not). Video memory and volatile mappings touch no register. `bNeedL2InvalidateAtUnmap` was 0 in every case | [E2] |

So with an externally owned space every TLB invalidate is the UVM side's job (option B: the driver's own register
path), including after a directory commit.

**(b) Instance block bytes changed by set_page_directory.** For the externally owned space: none, at commit or
later [A]+[E2]. The commit only records the root; an instance block receives the directory when a channel or
context share of that space is constructed afterwards (public `kernel_ctxshare.c` refuses a context share while no
directory is set, [S†] of section 3.4). Nothing is deferred: channels that exist already are not rewritten. The
entry point brackets the control with `0x2080110b` (disable, then enable) for channels of the **session's** client
bound to the space (`_nv046799rm`, `_nv046805rm`: iterator over the session's device, 64 entries at most, 0x218-byte
block, client list +0x18, channel list +0x118 [D]); a user's channels are in the user's client, so for the
workload no such request is issued [E2]. For a shared-management space the instance blocks of bound channels are
rewritten inside the walker's root migration (its default UpdatePdb callback); that callback was **not read** in
this slice.

**(c) Context buffers of a graphics channel.** Established:

- List rule [S] (`kgrctxGetCtxBuffers_IMPL`; the closed handlers exist: `0x20801218` `_nv058163rm`, `0x20801219`
  `_nv058161rm`): MAIN (id 0), PATCH (id 2), PM (id 1, only when allocated), then every allocated global buffer in
  the order BUNDLE_CB, PAGEPOOL, ATTRIBUTE_CB, RTV_CB, GFXP_POOL, GFXP_CTRL_BLK, FECS_EVENT, PRIV_ACCESS_MAP,
  UNRESTRICTED_PRIV_ACCESS_MAP, GLOBAL_PRIV_ACCESS_MAP. Per buffer: alignment = descriptor alignment rounded up to
  the page size, or the page size; size = `ActualSize`. The list is bubble-sorted by descending alignment.
- Total reported by `0x20801218` [S]: over the sorted list, `+ alignment` each time the alignment changes
  (including the first buffer), `+ ALIGN_UP(size, alignment)` per buffer.
- Size sources [D]: `0x20800a32` `_nv058191rm` forwards to `0x20800a33` `_nv057935rm`, which fills 26 {size,
  alignment} pairs from `_nv032909rm` (ids of NV0080_CTRL_FIFO_GET_ENGINE_CONTEXT_PROPERTIES).
- Executed on the constructed (not initialized) Graphics object, exploratory, not in the record: id 16 (PATCH)
  0x5000, id 23 (FECS_EVENT) 0x10000, id 24 (PRIV_ACCESS_MAP) 0x80000, alignment 0x1000 each; the other ids need
  Graphics init state and the FECS size answers.
- UVM's layout rule [S] (`uvm_user_channel.c`, reproduced in `uvm::va_space`): size rounded up to the page size,
  alignment at least the page size, sorted by descending alignment with the kernel's `sort()`, then each buffer at
  the first free address at or above the previous end, aligned up to its alignment, inside [base, base + length).

**Not established:** the eight (or however many) buffers of a V100 compute channel with their sizes; the
decomposition of 0xea7000. Known terms: MAIN 0x111800 (golden image size, [T]/[E] of the graphics dossier). A sum
with 4 KiB alignment for all buffers and the three executed values leaves 0x309000 unexplained, so at least one
assumption of that sum is wrong. It needs the per-id size functions run on a Graphics object after InitLocked with
the four FECS size answers (the graphics harnesses construct that state).

**PROMOTE_CTX and the context-bound flag.** `bind_channel_resources` fills `0x2080012b` as: engine type +0 (from
the channel's runlist through the KernelFifo HAL +0x1b8), hChanClient +0xc, hObject +0x10, entryCount +0x28,
0x20-byte entries from +0x30 with gpuVirtAddr at +0x38 and, for GR engines only, bufferId (u16) at +0x4c [D]. The
handler `_nv057863rm` routes engine types 1..8 to `_nv033820rm` (per-buffer promote; entry flags bInitialize +0x4e,
bNonmapped +0x4f) [D]; how the addresses reach the context header was not read to the end. After the control (or
without it for a channel with no resources, i.e. every copy channel) the entry point sets `KernelChannel+0x28e`
(bIsContextBound) [D]; stop_channel clears it [D]. The one reader in the public source is
`kchannelIsSchedulable_IMPL`: a **GR** channel in an externally owned VA space is not schedulable until the flag
is set (`kernel_channel.c:2244`) [S]. Copy channels are not gated by it.

### S2.3 PTE description built by RM (GV100, version-2 format) [E2]

| Field | Bits | Source |
|---|---|---|
| VALID | 0 | always 1 |
| APERTURE | 2:1 | 0 video memory, 2 coherent system memory (peer and non-coherent not generated) |
| VOL | 3 | caching type 0: the descriptor's GPU cache attribute is uncached (+0x74 == 1); 1: set; 2: clear |
| ENCRYPTED | 4 | descriptor flag bit 11 |
| PRIVILEGE | 5 | descriptor flag bit 13 |
| READ_ONLY | 6 | mapping type 3, or descriptor flag bit 33 (then types 1 and 2 answer 0x1d) |
| ATOMIC_DISABLE | 7 | mapping types 2 and 3, and every read-only mapping |
| address | from 8 | page address >> 12; video memory: the framebuffer address; system memory: the address the descriptor reports for the mapping GPU (the DMA address; identical to the CPU address in the fixture) |
| KIND | 63:56 | the MemoryManager HAL's kind for the descriptor (0 for plain memory; a kind the chip does not know becomes 0xff) |

Entry size 8 bytes for 4 KiB and 64 KiB mappings, 16 bytes for 2 MiB (PTE in the low half, high half zero).
Mapping page size defaults to the allocation's page size and must divide it. Status order: 0x1f (mapping page size),
0x20 (offset beyond the allocation rounded up to its page size), 0x2e (end beyond it), 0x1f (offset or size not
aligned), 0x1d (access type), 0x02 (buffer smaller than one entry). `numRemainingPtes` = pages of the request minus
entries written; a zero size means the whole allocation.

`dup_memory` reports (UvmGpuMemoryInfo 0x38): kind +0, sysmem +4, egm +5, deviceDescendant +6, pageSize +8, contig
+0x10, physAddr +0x18 (contiguous only), size +0x20, GPU UUID +0x28; unwritten bytes stay. System memory gets its
IOMMU mapping for the GPU here and loses it in free_duped_handle [D].

### S2.4 Provider interfaces (Rust) and what remains refused

| Trait | Module | Provided by | Methods |
|---|---|---|---|
| `RmApi` | `uvm::gpu_ops` | rmapi server (kernel interface) | slice 1 plus `interface` (1 or 4), `dup_object`, `map_to_cpu`, `unmap_from_cpu` |
| `Objects` | `uvm::objects` | rmapi slices (client, device, subdevice, VA space) | `gpu_of_device` (CliSetGpuContext: architecture, implementation, id, zero-FB, MIG, SR-IOV), `resource_ref` (class, parent, parent class, device instance), `va_space` (externally owned, ATS, committed root address), `channels_of_va_space` |
| `Locks` | `uvm::objects` | kernel adapter | `acquire(LockSet, client)`, `release`; four lock sets |
| `Memory` | `uvm::external_ptes` | **memory slice (does not exist)** | `memory(client, handle) -> MemoryView` {descriptor name, address space, owning GPU id, parent class, GPU page size after the default choice, size, ActualSize, contiguity, PTE kind, mapping kind and compressible, GPU cache attribute, read-only / encrypted / privileged / SYSCOH_OVER_BAR1 flags, EGM, device descendant}; `descriptor`, `release_descriptor` (context-buffer shadow descriptors); `page_addresses(descriptor, offset, page size)`; `map_iommu`, `unmap_iommu`; `gpu_uuid`; `evict_l2_system_memory` |
| (channel slice) | not written as a trait | **channel slice (does not exist)** | needed by retain/bind/stop, from [S]+[D]: channel by (client, handle) with its VA space, device, channel id, runlist id, engine type, instance-block descriptor (base, aperture), channel group handle and id with its local sub-context maximum and legacy flag, context-share handle and sub-context id; channel by instance address; runlist -> engine type; the context-bound byte; shadow descriptors for the buffers `0x20801219` reports |

Kernel-side providers: none exists; every entry point stays unreachable from the module. Refused inside the
implemented functions (returning `Unavailable`): architectures other than Volta, MIG in use, SMC partition creation
on a MIG GPU, VA space under a subdevice, session-client channels bound to the space at a directory change,
compression / format requests and compressible kinds, memory of another GPU, fabric and EGM memory, mapping page
sizes without a level. Refused entry points of the workload's path: retain_channel, bind_channel_resources,
stop_channel (producer: kernel channel objects and KernelGraphics context buffers). The option-B `Backend` of
`uvm::va_space` was **not** extended in this slice and the capture replay is unchanged.
