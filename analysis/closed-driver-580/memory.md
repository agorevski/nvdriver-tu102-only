# Memory subsystem dossier: MemorySystem, MemoryManager, heap/PMA, KernelBus BAR1/BAR2, GMMU

Target `nv-kernel.o_binary` 580.178.04 (SHA-256 5269a23f...6f4b), GV100 (chip HAL 0x23, RM HAL 2).
Evidence classes: **[A]** instructions read (objdump of the symbol, relocations resolved), **[D]** Ghidra
pseudocode only, **[S]** public source match (open-gpu-kernel-modules 580.178.04; matched by control-flow
shape, registry strings, constants and call order unless stated), **[T]** physical transcript
`target/trace/b3-bar0.txt` (line numbers given), **[E]** existing emulation oracle in the repo,
**[I]** inference. Machine-readable companion: `memory.json`.

## 1. Purpose and scope

Everything between "framebuffer size is read" and "a client VA is mapped and its TLB entry invalidated":
FB size and region table, reserved-memory sizing/placement, the FB heap and PMA, memory descriptors,
BAR2 (instance-memory window) and BAR1 (USERD/client window), GMMU page-table formats and walker,
MMU fault buffers, and the call chain a CUDA allocation takes.

Main result: **every placement the Rust driver currently copies from the trace is computable** from six
register values and constants (section 3.3). The chain is: `0x100ce0` -> FB size; fault-buffer and
access-counter sizes -> BAR2 hidden range -> BAR2 page-table size -> reserved size 0x60000 -> reserved
base; LTC geometry -> 32 MiB compression-tag store, which is the first internal-heap allocation and
explains why everything else sits 0x2060000 below the end of FB; then strict top-down allocation in
engine Init order.

Large parts of this subsystem are shared with the public source (the open tree carries the non-GSP
GM107/GP100/GV100 kernel bodies for `mem_mgr`, `mem_desc`, `heap`, `kern_bus`, `kern_gmmu`, PMA). The
closed-only parts are `MemorySystem` (physical FB/LTC HAL, 375+ slots) and `OBJGMMU`.

## 2. Objects and state

### 2.1 GPU object children and flags used by this subsystem

| GPU offset | Object / meaning | Evidence |
|---|---|---|
| +0x1ec0 | MemorySystem (closed physical FB engine, ordinal 16) | [D] arg of memsys HAL calls in `_nv043997rm`, `_nv041654rm` |
| +0x1ec8 | KernelMemorySystem (ordinal 17) | [D]+[S] `_nv041619rm(gpu, GPU+0x1ec8)` = `kmemsysGetStaticConfig` in `memmgrInitReservedMemory_GM107` |
| +0x1ed0 | MemoryManager (ordinal 18) | [D] `_nv039595rm`, `_nv029562rm` |
| +0x1f78 / +0x1f80 | OBJBUS / KernelBus (24, 25) | [D], existing reports |
| +0x1f90 | KernelGmmu (23) | [D] `_nv039316rm`, `_nv039445rm` |
| +0x22d0 | KernelFifo (via `_nv030608rm`) | [D] |
| +0x22f0 | OBJUVM (access-counter buffers; count at +0x220, slot +0x1b8) | [D] `_nv039316rm` |
| +0x2130[i] | OBJCE instances (`_nv018874rm` returns first non-null, i < GPU+0xdf4, i < 0x14) | [D] |
| +0x2018 | KernelGraphics (byte +0x1b1 = ucode supports priv access map) | [D]+[S] |
| +0x4120 | register-access object (`_nv053907rm(obj,0,0,reg,0)` = RD32) | [D] |
| +0x4260 | internal RM API; control entry at GPU+0x4298, hClient GPU+0x423c, hSubdevice GPU+0x4244 | [D] `_nv041683rm`, `_nv040957rm` |
| +0xe00 / +0xe01 / +0x4de7 | IS_VIRTUAL / IS_GSP_CLIENT / SR-IOV (all 0 on the traced PF) | [S] position in `memmgrPreInitReservedMemory_GM107`, `memmgrCalcReservedFbSpaceHal_GM107` |
| +0x52fc | cache-only mode; +0x916, +0x92b broken/zero FB properties | [S] same matches |
| +0x5300..+0x5314 | instance-location overrides (`instLocOverrides*`, 2-bit fields) | [S] `memdescOverrideInstLoc` = `_nv043742rm` |

### 2.2 MemoryManager (`_nv006600rm` creator, binder `_nv005935rm`)

| Offset | Field (public name) | Evidence |
|---|---|---|
| +0x41a / +0x41b / +0x41c / +0x41e | PMA supported on platform (HAL prop 0x41b=1) / enabled (`RMEnablePMA`) / initialized / PMA-managed page tables (`RMEnablePmaManagedPtables`) | [D]+[S] `_nv044120rm` = `memmgrStateInitLocked_IMPL` (identical registry-string order) |
| +0x421 | bPreferSlowRegion (0) | [D]+[S] |
| +0x468 | pHeap | [D] `_nv043851rm` |
| +0x480 | heapStartOffset | [D] |
| +0x488 / +0x490 | rsvdMemoryBase / rsvdMemorySize | [A] `_nv043997rm`, `_nv044065rm` |
| +0x820 / +0x828 / +0x830 / +0x838 | fbUsableMemSize (bytes) / fbTotalMemSizeMb / fbAddrSpaceSizeMb / mapRamSizeMb | [D] `_nv043988rm` |
| +0x840 | fbOverrideSizeMb (registry `OverrideFbSize`, default -1) | [D] `_nv044120rm` |
| +0x850 | numFBRegions | [A] |
| +0x858 + 0x28*i | fbRegion[i]: +0 base, +8 limit, +0x10 rsvdSize, +0x18 bRsvdRegion, +0x1c performance (u32), +0x20 bSupportCompressed, +0x21 bSupportISO, +0x22 bProtected, +0x23 bInternalHeap, +0x24 bLostOnSuspend, +0x25 bPreserveOnSuspend | [A] +0x18/+0x22 scan in `_nv043997rm`; [D] others in `_nv035550rm`, `_nv044072rm`; [S] `FB_REGION_DESCRIPTOR` |
| +0xb68 / +0xb70 | overrideHeapMax / rsvdMemorySizeIncrement (`RMIncreaseRsvdMemorySizeMB`) | [D] |
| +0xc38, +0xc40.. | reserved-block log (count, {type,size} x10) | [D] `_nv043815rm` |
| +0xcec | bReservedMemAtBottom (0) | [A] |
| +0x320 slot | `_nv043823rm` = `memmgrCheckReservedMemorySize_GM107`: fails (0x1a) if rsvdMemorySize >= 0x100000 | [A] |

Heap object (`Heap`): +0x60 bHasFbRegions, +0x68 base, +0x70 total, +0xd8 blacklist count, +0x128 pPmaObject [D].

### 2.3 MemorySystem (closed), fields touched here

| Offset | Meaning | Evidence |
|---|---|---|
| +0x1388 | extra reserved bytes appended after a 64 KiB round-up (0 on the trace) | [A] `_nv043997rm` 4e8df5 |
| +0x1390/+0x1394/+0x1398/+0x139c | decoded LTC register +0x3f4: bits 23:16, `0x200 << bits 27:24`, bits 31:28, bits 15:0 | [D] `_nv045238rm` |
| +0x13a4 / +0x13a8 | comptag store alignment inputs: 0x1000 and 0x20000 on GV100 | [D] `_nv045239rm` (slot 0xef0) |
| +0x13b4 / +0x13b8 / +0x13bc / +0x13c0 | comptag lines / backing-store bytes / leading pad / trailing pad | [D] `_nv044284rm`, `_nv044460rm` |
| +0x13c8 / +0x13d0 / +0x8b80 | comptag backing-store memdesc / its FB address / aligned base + pad | [D] `_nv044227rm` |
| +0x13e8,+0x13ec | comptag store aperture/attr (default FBMEM, override name "comptag store") | [D] `_nv045895rm` |
| +0x4384 | RAM type code (7 = one of the tested values) | [D] |
| +0x8cc6..+0x8cff | HAL property bytes (0x8cc9=0, 0x8ce1=1, 0x8cef=0, 0x8cfe=0 on GV100) | reports/gv100-engine-hal-bindings.json |

**Gap found in `reports/gv100-engine-hal-bindings.json`:** MemorySystem binder `_nv005936rm` (2,909 pseudocode
lines) is not in that class's binder list, so slots it fills (0xb10, 0xc30, 0xc60, 0xc68, 0xc78, 0xc88,
0xcb8, 0xbc8, 0xc08, 0xd08, 0xcd8, ...) are absent from the report [D]. `_nv045171rm` is bound to +0xc68 there.

### 2.4 KernelBus (`_nv006539rm`, binders `_nv005902rm`, `_nv005903rm`)

| Offset | Field | Evidence |
|---|---|---|
| +0x5c0 + 0x100*gfid | bar1[gfid]: +0x5d0 apertureLength, +0x5d8 VA limit used by eheap, +0x5e0 pVAS, +0x5f0 instBlockBase, +0x5f8 pInstBlockMemDesc | [A] +0x5f0/+0x5f8; [D] rest in `_nv039462rm` |
| +0x45d0 + 0xd8*gfid | bar2[gfid]: +0x45d0 cpuVisibleBase, +0x45d8 cpuVisibleLimit, +0x45e0 cpuInvisibleBase, +0x45e8 cpuInvisibleLimit, +0x45f8 rmApertureLimit | [D] `_nv039557rm`, `_nv039317rm`; [S] |
| +0x4608 / +0x4618 | bar2 pdeBase / pteBase (constructor value 0xdeadbeef) | [A] `_nv044075rm`; [D] `_nv039330rm` |
| +0x4620 / +0x4628 | bar2 instBlockBase / pInstBlockMemDesc | [A] |
| +0x4678..+0x4684 | numPageDirs, pageDirSize, numPageTbls, pageTblSize | [D] |
| +0xacdc / +0xace4 / +0xacec,+0xacf0 | PTEBAR2Aperture+attr / PDEBAR2Aperture+attr / InstBlkAperture, InstBlkAttr (all default 2 = ADDR_FBMEM, attr 2) | [A] compare with 2 in `_nv044075rm`, `_nv044065rm` |
| +0xacbf | bIsEntireBar2RegionVirtuallyAddressible (0 -> RM aperture 16 MiB) | [D] `_nv039557rm` |
| +0xacd8 | read-CPU-pointer-to-flush enabled (HAL prop 1; cleared for broken FB / inst-in-sysmem) | [D] `_nv039330rm` |
| +0xab70, +0xab78 | P2P mailbox BAR1 address/size | [D] |

### 2.5 OBJGMMU (closed, ordinal 22) and KernelGmmu (ordinal 23)

| Offset | Field | Evidence |
|---|---|---|
| OBJGMMU+0x408 / +0x410 | "MMU read" / "MMU write" dummy-page memdescs (tags 0x84 / 0x85) | [D] `_nv029562rm` |
| OBJGMMU+0x3fb | HAL property 1 (enables `_nv029597rm` in Load, which then exits early: slot 0x350 = const 0) | [D] |
| KernelGmmu+0x468..+0x46b | property bytes (0x468=1, 0x469 fault buffer disabled = 0) | bindings report |
| KernelGmmu+0x490 | static-info buffer (0x10 bytes, control 0x20800a59) | [D] `_nv040957rm` |
| KernelGmmu+0x498 | default big page size 0x10000 | bindings report |
| KernelGmmu+0x54c, +0x588, +0x690 | fault buffer size, shadow queue, lock for index 0 | [D] `_nv040727rm` |

### 2.6 Memory descriptor (`MEMORY_DESCRIPTOR`), fields by offset

`+0x00` pGpu, `+0x08` flags (u64), `+0x18` PageCount, `+0x28` Alignment, `+0x30` Size, `+0x38` ActualSize,
`+0x68` PteAdjust (u32), `+0x6c` Allocated, `+0x6d` bDeferredFree, `+0x70` address space (1 SYSMEM,
2 FBMEM), `+0x74` GPU cache attribute, `+0x7c` CPU cache attribute, `+0x90` subdevice alloc count,
`+0x94` RefCount, `+0xa0` owner tag (`NV_FB_ALLOC_RM_INTERNAL_OWNER_*`), `+0xc8` destroy callbacks,
`+0xd0` pHeap, `+0xe8` parent, `+0x168` page-array granularity, PTE array at the tail. [D] `_nv043694rm`,
`_nv043723rm`, `_nv043700rm`; [S] `mem_desc.c`.

## 3. Control flow for a GV100, first open to steady state

### 3.1 Stage bodies (wrapper -> class body), from reports/gpu-stage-engine-worklist.json

| Engine | PreInitLocked | InitLocked | PreLoad | Load | PostLoad |
|---|---|---|---|---|---|
| MemorySystem | `_nv003981rm` -> HAL +0x10d0 `_nv045895rm` (+ PreInitUnlocked `_nv045897rm`) | `_nv045882rm`; InitUnlocked `_nv045883rm` | - | `_nv045893rm` | `_nv045894rm` |
| KernelMemorySystem | `_nv041691rm` | `_nv041688rm` | `_nv041692rm` | `_nv041689rm` | `_nv041690rm` |
| MemoryManager | `_nv044123rm` | `_nv044120rm` | - | `_nv044121rm` | `_nv044122rm` |
| OBJGMMU | - | `_nv029562rm` | - | `_nv029563rm` | `_nv029564rm` |
| KernelGmmu | - | `_nv040957rm` | - | `_nv040958rm` | `_nv040959rm` |
| KernelBus | `_nv039599rm` | `_nv039595rm` | `_nv039600rm` | `_nv039596rm` | `_nv039597rm` |

### 3.2 Ordered walk

**PreInit (trace 37526-37609).**

1. MemorySystem PreInitLocked `_nv045895rm` [D]: registry `RmProtectedMemorySizeInMB`; if the region table is
   empty calls MemoryManager+0x120 (`_nv043995rm`); slot 0xef0 `_nv045239rm` -> `_nv045238rm` decodes LTC
   register +0x3f4 (slot 0xee8 `_nv045563rm`; trace 37583: `0x17e3f4 = 0x401c0002`) and sets alignment inputs
   0x1000/0x20000; registry `RMCompbitBackingSize`, `RMZBCFlushEnable`; comptag store location default FBMEM.
2. FB region table, MemoryManager+0x340 `_nv043988rm` (GV100) [D]: one region `[0, usable-1]`, performance =
   memsys +0xb10, bSupportCompressed = bSupportISO = 1, bProtected = `_nv030875rm(gpu)` (CC feature). Usable size
   comes from KernelMemorySystem+0x110 `_nv041622rm` -> `_nv041621rm` -> KernelMemorySystem+0x108 `_nv041679rm`
   (the Rust `mmu/vram.rs` already cites 041679/043988 for the `NV_PFB_PRI_MMU_LOCAL_MEMORY_RANGE` decode).
   Trace 37530: `0x100ce0 = 0x20a` -> `0x20 << (20 + 0xa)` = 32 GiB [T]. fbUsableMemSize = fbTotal = fbAddrSpace = 32768 MB.
3. MemoryManager PreInitLocked `_nv044123rm` -> **`_nv044065rm` = `memmgrPreInitReservedMemory_GM107`** [A]+[S]:
   - tmp = 0; registry `RMBug1848110War` == 1 adds 0x10000 (closed-only);
   - display instance memory: only if GPU+0x1f70 exists with byte +0x190a clear and the +0x220 child of GPU+0x1f58
     reports a non-zero size (not on the trace: instance blocks start at offset 0 [T]);
   - `_nv044984rm` (memsys extra region, only for RAM type 7 with a successful `_nv044846rm`): size 0 on the trace [I from T];
   - instance-block aperture defaults (2,2), override name "BAR instblk" (GPU+0x5300 bits 5:4);
   - `bar1.instBlockBase = ALIGN(tmp,0x1000)`; `bar2.instBlockBase = +0x1000`; tmp += 0x2000;
   - **`_nv044075rm` = `memmgrReserveBar2BackingStore_IMPL`** [A]: `pdeBase = ALIGN4K(tmp)`, `+= KernelBus+0x158()`;
     `pteBase = ALIGN4K(tmp)`, `+= KernelBus+0x150()`; `tmp = ALIGN4K(tmp)`;
   - `rsvdMemorySize = tmp`.
4. KernelBus PreInitLocked `_nv039599rm` [D]: KernelBus+0x100 `_nv039468rm`, then `_nv039334rm` -> aperture sizes
   `_nv039557rm` = `kbusSetBarsApertureSize_GM107` [D]+[S]: registry `RMBar2ApertureSizeMB`, else
   `cpuVisibleLimit = 0x1ffffff` (32 MiB) and `rmApertureLimit = 16 MiB - 1` (KernelBus+0xacbf = 0).
5. Hidden BAR2 range, KernelBus+0x168 **`_nv039317rm` = `kbusCalcCpuInvisibleBar2Range_GP100`** [D]+[S]: if
   cpuInvisibleLimit == 0 and size != 0: base = cpuVisibleLimit + 1 (when base == 0), limit = base + size - 1.
   Size = KernelBus+0x170 **`_nv039316rm`** (= `kbusCalcCpuInvisibleBar2ApertureSize_GV100` plus a closed-only term) [D]:
   `ALIGN4K( ALIGN4K(kgmmu+0x368(idx 1)) + ALIGN4K(kgmmu+0x368(idx 0)) + sum_i uvm+0x1b8(i) + kfifo+0x218(gpu,kfifo,0) )`.
   - `_nv040937rm` (KernelGmmu+0x368, [E] gpu/gmmu_fault_buffer_size.rs): `(reg & 0xfffff) << 5`; trace 37591-37596:
     `0x100e34 = 0x60002061` -> 0x40c20 -> 0x41000; `0x100e48 = 0x40001800` -> 0x30000;
   - `_nv059748rm` (OBJUVM+0x1b8, closed-only access-counter buffer): `RD32(0x100a0c) << 5`; trace 37590: 0x1000 -> 0x20000;
   - `_nv040202rm` (KernelFifo+0x218 = `kfifoCalcTotalSizeOfFaultMethodBuffers_GV100`) [D]+[S]:
     `KernelFifo+0x220() * KernelFifo+0x190() * ceSize`, with run queues `_nv040337rm` = 2, CE size from GPU+0x488
     `_nv030432rm` -> OBJCE+0x378 `_nv018898rm` = `ALIGN4K((n*13 + 2) * 0x87)`, n = popcount16 of a CE register
     (OBJCE+0x320 `_nv018880rm`). The traced total needs the product to be 0x8000000 = 4096 groups x 2 x 0x4000 (n in 7..9) [I].
   - Total 0x41000 + 0x30000 + 0x20000 + 0x8000000 = **0x8091000**; base 0x2000000; **limit 0xa090fff** [T matches].
6. Page-table sizes [E] (executed in `tools/check_gpu_bar2_setup_binary.py`) [S] `kbusGetSizeOfBar2PageDirs_GM107`,
   `kbusGetSizeOfBar2PageTables_GM107`: KernelBus+0x158 `_nv039445rm` = 4 directory pages (0x4000);
   KernelBus+0x150 `_nv039447rm` = ceil(0xa091000 / 2 MiB) = 81 tables (0x51000).
   Hence `rsvdMemorySize = 0x2000 + 0x4000 + 0x51000 = 0x57000` after PreInit.

**Init.**

7. MemorySystem InitUnlocked/InitLocked `_nv045883rm`, `_nv045882rm` (trace 73826-73937): LTC `0x17e2b0`, `0x17e2bc`,
   `0x100c80`, FBPA `0x9a0388`, `0x9a0474..0x9a048c`, `0x100c10 = 0x5fbf50` (`NV_PFB_NISO_FLUSH_SYSMEM_ADDR`:
   a sysmem flush page, address >> 8) [T]; bodies not read beyond callee lists.
8. MemoryManager InitLocked `_nv044120rm` = `memmgrStateInitLocked_IMPL` [D]+[S]:
   - **`_nv043997rm(gpu, mm, fbAddrSpaceSizeMb << 20)` = `memmgrInitReservedMemory_GM107`** [A]:
     `rsvd += *(memsys+0x8ad8)->Size` only if GPU+0x998; if memsys+0x1388 != 0: `rsvd = ALIGN64K(rsvd) + that`;
     `rsvd = ALIGN64K(rsvd)` -> **0x60000**; MemoryManager+0x320 check (< 1 MiB); pick the last region with
     bRsvdRegion == 0 and matching protection; `top = min(region.limit + 1, fbAddrSpaceSizeMb << 20)`;
     `base = (top - rsvd) & ~0xfff` -> **0x7fffa0000**; `rsvd = top - base`; `fbUsableMemSize -= ALIGN4K(rsvd)`;
     insert region `[base, base+rsvd-1]` with bRsvdRegion = 1 through `_nv044000rm` = `memmgrInsertFbRegion_IMPL`;
     create both instance-block memdescs (`_nv043694rm`, 0x1000/0x1000, contiguous) and describe them at
     `base + instBlockBase` (`_nv043698rm`): **BAR1 block 0x7fffa0000, BAR2 block 0x7fffa1000** [T: 0x1704, 0x1714].
   - registry block, scrub init, FIFO scheduling handlers (`_nv044064rm`/`_nv044066rm` via `_nv040200rm`), console region
     slots +0x130/+0x138, then **`_nv043851rm` = `memmgrCreateHeap_IMPL`** [D]+[S]:
     `_nv044062rm` = `memmgrPmaInitialize`; `_nv035551rm` = `heapInit` over `[heapStartOffset, fbAddrSpace)`;
     inside it `_nv044073rm` = `memmgrRegionSetupForPma` -> `_nv043817rm` (`memmgrCalcReservedFbSpace`, HAL +0x300
     `_nv043815rm`) + `_nv044072rm` (`memmgrRegionSetupCommon`): the top `rsvdSize` bytes of region 0 become a
     region with bInternalHeap = 1; every other region is reserved inside the heap (PMA-owned or RM-reserved);
     `_nv044063rm` = `memmgrPmaRegisterRegions`; slots +0x390/+0x398/+0x3a0, `_nv044080rm`; finally
     **KernelMemorySystem+0x190 `_nv041654rm` (`kmemsysPostHeapCreate`) -> MemorySystem+0xeb8 `_nv044227rm`**, which
     allocates the comptag backing store (tag 0xb) - the first internal-heap allocation (section 3.3).
   - `_nv044060rm` = `memmgrPageLevelPoolsCreate`, FBSR init, RUSD, internal client objects.
9. OBJGMMU InitLocked `_nv029562rm` [D]: size = OBJGMMU+0x1b0 `_nv029392rm` (registry `RMSetMmuDummyPageSize`, else
   `_nv040786rm(kgmmu)` = 64 KiB); creates and allocates "MMU read" (OBJGMMU+0x408, tag 0x84) then "MMU write"
   (+0x410, tag 0x85), each `size`/align `size`, contiguous, FBMEM preferred (`_nv043692rm` with list `_nv000009rm`),
   and zero-fills each with `_nv043684rm` (trace 74922-107702: 16,384 PRAMIN words at 0x7fdf90000, then 0x7fdf80000).
   **These are the "two 64 KiB zero-filled buffers"; they are MMU dummy/debug pages, not fault buffers.**
   The segment map attributes this fill to KernelBus/KernelGmmu; the allocator is OBJGMMU.
10. KernelGmmu InitLocked `_nv040957rm` = `kgmmuStateInitLocked` [D]+[S]: static info control 0x20800a59;
    fault buffer init +0x338 `_nv040727rm` = `kgmmuFaultBufferInit_GV100`: size from +0x368, `_nv040711rm` =
    `kgmmuFaultBufferAlloc` (sysmem by default; no PRAMIN access is seen for it [T]), shadow queue of size/32 entries.
11. KernelBus InitLocked `_nv039595rm` [D] ([E] for the BAR2 half): `_nv044135rm(gpu, mm)`; `_nv039592rm` (default
    window `0x1700 = 0x7fff0`, i.e. FB end - 1 MiB; BAR2 VA space build at `base+0x2000`/`base+0x6000`; bind
    `0x1714 = 0xc07fffa1`; self-map of the 85 page-table pages top-down below the last page of the 16 MiB RM
    aperture; flush pointer; pattern test); KernelBus+0x110 `_nv039594rm` -> MemorySystem+0xde0 `_nv044252rm`;
    `_nv044030rm(mm, bar1 instance block memdesc, 0, 0)`.
    - Flush page: KernelBus+0x1c0 `_nv039577rm` = `kbusSetupCpuPointerForBusFlush_GV100` [S]: 4 KiB FBMEM uncached,
      LOST_ON_SUSPEND, persistent BAR2 mapping (VA 0xfa9000) -> **0x7fdf7f000**.
    - Pattern test KernelBus+0x408 `_nv039656rm` (`kbusVerifyBar2`): 4 KiB test page -> **0x7fdf7e000**;
      writes 0xabcdabcd through PRAMIN (`0x70e000` with window 0x7fdf7), calls **`_nv041683rm`**, reads/writes
      through BAR2 offset 0, repeats with 0xabcdabdd.
    - **`_nv041683rm` = `kmemsysSendL2InvalidateEvict`** [D]+[S]: only issues internal control **0x20800a6c** with
      one u32 flag argument through GPU+0x4298. The physical handler was not located by constant search. Its
      register effect [T 138523-138650, three times]: read `0x12006c` (16 LTCs); `W 0x17e2a4 = 0x70010301`; read
      `0x1402a4 + 0x2000*i` for i = 0..15 (all 0x70010300, bit 0 clear = done); `W 0x17e2a0 = 0x70000301`; read
      `0x1402a0 + 0x2000*i` (0x70000300).
12. Later Init allocations (LSFM/ACR): the WPR primary (0xe0000, align 0x20000) lands at **0x7fde80000**;
    HS ACR later reports WPR start `0x7fde802`, end `0x7fdf403` through `0x100cd4` [T 147254].

**PreLoad / Load.**

13. KernelBus PreLoad `_nv039600rm` [D]: KernelBus+0x3e0 `_nv039556rm(gpu, kbus, (fbAddrSpaceSizeMb << 20) - 0x100000)`
    = default PRAMIN window at FB end - 1 MiB (`0x1700 = 0x7fff0`).
14. MemorySystem Load `_nv045893rm` [D]: slots +0xaa8 (empty), +0xc30, +0xf60, +0xf68, **+0xc68 = `_nv045171rm`**,
    +0x1e0 `_nv045891rm`, +0xdd8 (0), +0xbc8, +0xc08, +0xd08, +0xa40 `_nv045319rm`, +0x12e8 (empty).
    `_nv045171rm` [D]: if fbOverrideSizeMb < fbTotalMemSizeMb or (GPU+0x998 with GPU+0x69e4 == 4 ...) it first calls
    OBJVBIOS+0x1a8; then memsys+0xcb8 (already-scrubbed predicate): true -> +0xc78; false -> loop with timeout
    (`_nv059509rm`/`_nv059505rm`) polling +0xc60 until its done flag, failing 0x65 on timeout, 0x10/0xf on GPU lost.
    Trace: VPR info through `0x100cd0` (index 0 -> 0x1ffff000, 1 -> 1, 2 -> 0x2a) at 139269 and again at 140309
    after the NVDEC HS run (139279-140308, [E] gpu/nvdec_hs_run.rs); then `0x100cd8 = 2`, `= 3` (140315).
15. OBJGMMU Load `_nv029563rm` [D]: slots +0x278, +0x1f8, +0x3a0, +0x3f0 empty; +0x280 `_nv029497rm`; `_nv029597rm`
    returns early. The dummy-page registers are **written by Graphics Load**, not here: trace 156726-156733
    `0x100cc8 = 0x7fdf800`, `0x100ccc = 0x7fdf900` (address >> 8), `0x100cc4 = 0x20000`, mirrored to
    `0x1facc4..0x1faccc` and `0x4188b0..0x4188b8`. So +0x410 ("MMU write", 0x7fdf80000) pairs with 0x100cc8 and
    +0x408 ("MMU read", 0x7fdf90000) with 0x100ccc [I from allocation order].
16. KernelGmmu Load `_nv040958rm` = `kgmmuStateLoad` -> +0x348 `_nv040729rm` = `kgmmuFaultBufferLoad_GV100(index 0)`
    [D]+[S]: +0x328 map (BAR2 hidden range through `kbusMapCpuInvisibleBar2Aperture`), +0x318 size, +0x358 enable.
    Trace 140553-140572: `0x100a2c` W 0x80000000; invalidate; `0x100e28 = 0`, **`0x100e24 = 0x2000000`** (fault
    buffer 0 at the first hidden BAR2 address), `0x100e34 = 0x60002061` then `0xe0002061` (bit 31 = enable);
    `0x100a2c` W 0x20000000, 0x40000000. Index 1 (replayable) is loaded only when KernelGmmu+0x46a and GPU+0x90b.
17. KernelBus Load `_nv039596rm` [D]: on a PF only KernelBus+0x3a8 (empty) / +0x3b0 (0).

**PostLoad.**

18. KernelBus PostLoad `_nv039597rm` [D]: KernelBus+0x470 **`_nv039462rm` = `kbusInitBar1_GM107`** [D]+[S]:
    `_nv060601rm(vmm, class 0x90f1, 0, 1 << gpuInst, vaBase 0, vaLimit apertureLength-1, ..., flags 0x04080081 |
    0x80000000 for gfid 0, &bar1.pVAS)`; eheap range `[0, apertureLength - 0x1001]`; P2P mailbox slots
    +0x2c0/+0x2c8 (512 MiB alignment); **bind +0x498 `_nv039293rm`**; then +0x198 `_nv039512rm`.
    Trace 165462-165465: flush `0x70000 = 1`, read back 0, **`0x1704 = 0x807fffa0`** (bit 31 virtual mode,
    instance block 0x7fffa0000 >> 12), read `0x1710`.
19. USERD in BAR1: trace 167137 `0x2254 = 0x107ffdf0` = valid bit 28 | (BAR1 VA >> 12). VA 0x7ffdf0000 =
    `ALIGN_DOWN(0x800000000 - 0x1001 - 0x200000 + 1, 0x10000)`: a 2 MiB USERD (4096 channels x 0x200) mapped
    top-down, 64 KiB aligned, in a 32 GiB BAR1 space [I, arithmetic matches T]. The segment map labels this
    register "PBDMA timeout"; it is the PFIFO BAR1 USERD base.

### 3.3 Placement derivation (the Rust `OBSERVED_*` constants)

Internal FBMEM allocations go through `_nv043691rm` = `memdescAlloc` -> `_memdescAllocInternal` [S]: owner
`HEAP_OWNER_RM_CHANNEL_CTX_BUFFER`, type IMAGE, contiguous, `ALIGNMENT_FORCE`, `ATTR2_INTERNAL`, and
`FORCE_MEM_GROWS_DOWN` because bReservedMemAtBottom = 0; then `heapAlloc_IMPL` [S]:
`allocLo = floor((blockHi - size + 1) / align) * align` in the highest free block of the internal-heap region.
So the policy is: **one free block `[internalBase, rsvdBase)`, strict top-down, each allocation aligned down.**
(The closed `heapAlloc` body was not read; the policy is confirmed by all seven traced addresses.)

| Step | Formula | Inputs | Result | Trace |
|---|---|---|---|---|
| FB size | `mag << (20 + scale)` | `0x100ce0 = 0x20a` | 0x800000000 | - |
| Hidden BAR2 | section 3.2 step 5 | `0x100e34`, `0x100e48`, `0x100a0c`, CE/FIFO constants | 0x2000000..0xa090fff | instance block limit words 0x0a090fff |
| Reserved size | `ALIGN64K(0x2000 + 0x4000 + 0x1000*ceil(0xa091000/2MiB))` | above | 0x60000 | - |
| Reserved base | `(fb - rsvd) & ~0xfff` | - | 0x7fffa0000 | `0x1700 = 0x7fffa`, `0x1704`, `0x1714` |
| Comptag store | `ALIGN_UP(perLine*lines, a) * n * ltcs`, lines = min(ceil(fbUsable/64 KiB), 0x3ffff) | `0x17e3f4 = 0x401c0002` (perLine 2, a 0x200, n 4), `0x12006c & 0x1f = 16` | 0x2000000, align lcm(0x1000*16, 0x20000) = 0x20000 -> **0x7fdfa0000** | no register in BAR0 trace; the 32 MiB gap |
| MMU read page | 64 KiB / 64 KiB | - | **0x7fdf90000** | `0x1700 = 0x7fdf9` (74922), `0x100ccc` |
| MMU write page | 64 KiB / 64 KiB | - | **0x7fdf80000** | `0x1700 = 0x7fdf8` (91314), `0x100cc8` |
| BAR2 flush page | 4 KiB | - | **0x7fdf7f000** | BAR2 reads at 0xfa9000 |
| BAR2 verify page | 4 KiB | - | **0x7fdf7e000** | `0x1700 = 0x7fdf7`, `0x70e000` |
| WPR primary | 0xe0000 / 0x20000 | any top in (0x7fdf60000, 0x7fdf7e000] | **0x7fde80000** | `0x100cd4` index 2 = 0x7fde802 |

All ten rows were recomputed numerically (script in memory.json `check`). Evidence for the comptag row is [D]
(`_nv045238rm`, `_nv044284rm`, `_nv044460rm`, `_nv044227rm`, `_nv044750rm`-family) plus the exact 32 MiB fit [T];
it is the least directly verified step. The shadow WPR copy and later allocations (instance blocks at
0x7fdf7d000, 0x7fdf77000, 0x7fdf76000, ..., runlists 0x7fd87.., channel 0x7fdb9..) continue downward [T].

Internal-heap size R (lower end of the free block) = `memmgrCalcReservedFbSpaceHal` [D] `_nv043815rm`:
comptag store + attribute buffer (+0x308) + 1 MiB + [1 MiB + small-page PTEs `ALIGN4K(fbUsable/4K*8)` (64 MiB)
+ big-page PTEs + USERD (+0x318) + runlists (+0x310) + max context (+0x1d8) + fault buffers in FB (kgmmu+0x128)
+ fault method buffers (kfifo+0x218, arg 1) + access map], rounded to 64 KiB. Not needed for the addresses above.

### 3.4 BAR2 CPU mapping policy

[S] `kbusMapBar2ApertureCached`/`kbusInitVirtualBar2` with [E] confirmation of the first mappings: eheap over
`[0, rmApertureLimit - 4 KiB]`; persistent mappings (`TRANSFER_FLAGS_PERSISTENT_CPU_MAPPING`, page tables, flush
page) grow down from the top; transient mappings are cached in an LRU keyed by memdesc and reuse VA from the
bottom (test page at VA 0). The Linux CPU mapping is write-combined in the original (`InstBlkAttr` 2); the Rust
level-4 run used uncached.

### 3.5 GMMU formats (version 2, GV100)

[S] `gmmu_fmt.c`/`kern_gmmu_fmt_gp100.c`, [E] BAR2 tables written by `mmu/bar2_setup.rs` equal the trace.

| Level | VA bits | Entries | Entry | Notes |
|---|---|---|---|---|
| PD3 (root) | 48:47 | 4 | 8 B PDE | instance block PDB word |
| PD2 | 46:38 | 512 | 8 B | |
| PD1 | 37:29 | 512 | 8 B | may be a 512 MiB PTE on later chips; not GV100 |
| PD0 | 28:21 | 256 | 16 B dual PDE | small-table pointer (4 KiB PT) and big-table pointer (64 KiB PT); or 2 MiB PTE |
| PT | 20:12 / 20:16 | 512 / 32 | 8 B PTE | 4 KiB / 64 KiB pages |

Traced encodings [T]: directory entry `0x7fffa302` = (table address >> 12) << 8 | aperture video (bits 2:1 = 1) |
no-ATS bit; invalid sparse PTE = 8 (volatile bit only); instance block word 0x200 = `0xfffa2c00` | flags,
0x204 = 7, limit words 0x208/0x20c = `0x0a090fff`/0. Big page default 64 KiB (KernelGmmu+0x498), 2 MiB via PD0.

## 4. Interfaces to other subsystems

| Direction | Symbol(s) | Meaning |
|---|---|---|
| any engine -> memdesc | `_nv043694rm(ppMd, gpu, size, align, contig, addrSpace, cpuAttr, flags)` | `memdescCreate` (addrSpace 0 = let instloc decide; flags bit 3 = preallocated struct, 0x2000000 = LOST_ON_SUSPEND-class flag seen on BAR2 objects) |
| | `_nv043691rm(md)` / `_nv043692rm(md, list)` | `memdescAlloc` / `memdescAllocList` (`_nv000009rm` FBMEM-preferred, `_nv000010rm` other list) |
| | `_nv043704rm` / `_nv043700rm` | `memdescFree` / `memdescDestroy` |
| | `_nv043698rm(md, addrSpace, base, size)` | `memdescDescribe` (fixed physical range, no heap) |
| | `_nv043721rm(md, AT, offset)` -> `_nv043723rm` | `memdescGetPhysAddr` (AT 1 = GPU) |
| | `_nv043705rm(md)` | `memdescGetAddressSpace` (md+0x70) |
| | `_nv043756rm(md, attr)` / `_nv043759rm(md, off)` | `memdescSetGpuCacheAttrib` / `memdescSetHeapOffset` (asserts FBMEM) |
| | `_nv043755rm`, `_nv043763rm`, `_nv043742rm`/`_nv043743rm` | `memdescSetFlag`, `memdescSetName`, `memdescOverrideInstLoc`/`List` |
| | `_nv043684rm(gpu, md, value)` | `memmgrMemDescMemSet` (PRAMIN/BAR2 fill; used for the dummy pages) |
| MemoryManager -> KernelBus | KernelBus+0x150/+0x158/+0x160 | BAR2 table sizes, VA limit |
| MemoryManager -> MemorySystem | +0xb10, +0x1070, `_nv044984rm`, +0xeb8 via kmemsys+0x190 | LTC count, reserved extras, comptag store |
| MemoryManager -> KernelGmmu / KernelFifo / Graphics | kgmmu+0x128, kfifo+0x218, `_nv040816rm` | reserved sizing |
| KernelBus -> KernelGmmu | +0x160 `_nv040639rm`, +0x168 `_nv040663rm`, +0x170 `_nv040941rm` | TLB invalidate (`0x100cb8` PDB, `0x100cec`, `0x100cbc` trigger 0x80000005 = all VA, all PDB off, replay none) [E] mmu/rm_tlb.rs |
| KernelBus -> OBJBUS | OBJBUS+0x268 `_nv018613rm` | `NV_UFLUSH_FB_FLUSH 0x70000 = 1`, poll 0 |
| KernelBus -> KernelMemorySystem | `_nv041683rm` | L2 invalidate/evict (control 0x20800a6c) |
| KernelBus -> VMM | `_nv060601rm` | BAR1 VA space (class 0x90f1) |
| OBJACR/LSFM -> memdesc | `_nv043694rm`/`_nv043691rm` | WPR primary and shadow |
| Graphics -> OBJGMMU | OBJGMMU+0x408/+0x410 | dummy page addresses for `0x100cc8`/`0x100ccc` |
| KernelFifo -> MemoryManager | `_nv044064rm` (-> `_nv043996rm`), `_nv044066rm` (-> `_nv043855rm`) | post-scheduling-enable / pre-scheduling-disable handlers (CE utils, scrubber) |

## 5. Rust driver coverage

| Piece | Module | Oracle / status |
|---|---|---|
| FB size decode | `src/nvidia/src/mmu/vram.rs`, `kernel/vram.rs` | present; single owned heap, not the original region/heap policy |
| Fault buffer size register | `gpu/gmmu_fault_buffer_size.rs` | 3,334 cases, not wired |
| BAR2 VA space, bind, self-map, flush, invalidate | `mmu/bar2_setup.rs`, `mmu/bar2.rs`, `mmu/rm_tlb.rs`, `mmu/pramin.rs`, `mmu/table_store.rs` | 175 cases; ran on hardware (level 4) |
| Placement | `kernel/adapter_start.rs` `OBSERVED_*` | copied from trace; refuses other FB sizes |
| NVDEC scrub run | `gpu/nvdec_hs_run.rs` | 754 cases, not on hardware |
| WPR region read | `gpu/acr_wpr_region.rs` | verified, not wired |
| Fault setup, decode | `mmu/fault_setup.rs`, `mmu/fault_*` | partial |

Missing: reserved-size producers (`_nv044065rm`, `_nv044075rm`, `_nv039316rm`, `_nv039317rm`, `_nv039557rm`,
`_nv043997rm`), FB region table and insert (`_nv043988rm`, `_nv044000rm`), comptag sizing, the internal heap
(top-down allocator with alignment), PMA, memdesc layer, `_nv041683rm` and its physical handler, MMU dummy pages,
fault-buffer hidden-BAR2 mapping and enable, BAR1 VA space/bind/USERD, client VA spaces, memsys Init/Load register
programming.

## 6. Minimal compute bring-up checklist

| # | Step | Inputs | Success criterion |
|---|---|---|---|
| 1 | FB size | `0x100ce0` | 0x800000000 on b3 |
| 2 | Hidden BAR2 size | `0x100e34`, `0x100e48` (via `_nv040937rm` sequence), `0x100a0c`, CE count, 4096 x 2 | limit 0xa090fff |
| 3 | Reserved size/base, instance blocks, PD/PT bases | step 2 | 0x60000 / 0x7fffa0000 / +0, +0x1000, +0x2000, +0x6000 |
| 4 | Region table: `[0, base-1]`, `[base, end]` reserved | step 3 | - |
| 5 | Comptag store reservation (allocate, do not program) | `0x17e3f4`, `0x12006c` | 0x7fdfa0000..0x7fff9ffff held |
| 6 | Top-down internal allocator `alloc(size, align)` from 0x7fdfa0000 | step 5 | reproduces 0x7fdf90000, 0x7fdf80000, 0x7fdf7f000, 0x7fdf7e000, 0x7fde80000 in that call order |
| 7 | Dummy pages: allocate, zero through PRAMIN | step 6 | PRAMIN reads back 0; later `0x100cc8`/`0x100ccc` = addr >> 8, `0x100cc4 = 0x20000` |
| 8 | BAR2 setup (existing level 4) with computed placement | steps 3, 6 | `0x1714 = 0xc07fffa1`, self-map read |
| 9 | L2 invalidate/evict | `0x12006c` | `0x17e2a4 = 0x70010301`, all `0x1402a4+0x2000*i` bit 0 clear; same for `0x17e2a0`/`0x70000301`; pattern test passes |
| 10 | Memsys Load: VPR info, NVDEC scrub wait, `0x100cd8` | existing nvdec run | `0x100cd0` index 0 = 0x1ffff000 unchanged, scrub done |
| 11 | Fault buffer 0: sysmem pages mapped at hidden BAR2 VA 0x2000000, `0x100e28 = 0`, `0x100e24 = 0x2000000`, size, enable bit 31, `0x100a2c` enables | step 8 | `0x100e34` reads 0xe0002061 |
| 12 | BAR1: VA space 32 GiB, instance block at 0x7fffa0000, `0x70000` flush, `0x1704 = 0x807fffa0` | step 3 | `0x1710` read 0 |
| 13 | USERD: 2 MiB mapped at BAR1 VA 0x7ffdf0000, `0x2254 = 0x107ffdf0` | step 12, FIFO | USERD writes through BAR1 reach the channel |
| 14 | Client VA space + allocations (section 7) | PMA region `[0, internalBase)` | page tables in internal heap or PMA pool; invalidate per PDB |

Declared simplifications that keep the register footprint identical: sysmem fault buffers (as original),
no compression (store reserved only), PMA replaced by a bump/bitmap allocator over region 0 below the internal heap.

## 7. Client allocation and mapping path (call-chain level)

All [S] (public `video_mem.c`, `heap.c`, `phys_mem_allocator`, `gpu_vaspace.c`, `virt_mem_allocator_gm107.c`,
`gmmu_walk.c`) with closed symbols only where matched above; the closed bodies below `_nv043851rm` were not read.

1. `NV01_MEMORY_LOCAL_USER`/`NV50_MEMORY_VIRTUAL` alloc -> `vidmemConstruct` -> `memmgrAllocResources` (page size,
   alignment, comptag/zcull decisions) -> `vidmemAllocResources`.
2. Physical: with PMA initialized (GV100 Linux default) client allocations use `pmaAllocatePages` (64 KiB frames,
   2 MiB when big pages requested; `PMA_ALLOCATE_CONTIGUOUS`/`PINNED`; scrub-on-free state) over the PMA regions
   registered by `_nv044063rm` (= region 0 below the internal heap). RM-internal objects (instance blocks,
   runlists, context buffers outside ctx-buf pools) use the top-down internal heap of section 3.3. Page tables
   come from the page-level pools (`_nv044060rm`), which reserve from PMA.
3. Result is a `MEMORY_DESCRIPTOR` (FBMEM, PTE array of 4 KiB/64 KiB/2 MiB granularity).
4. VA space: `NV_VASPACE_ALLOCATION` -> `gvaspaceConstruct_` (GMMU v2, VA limit 2^49 - 1, eheap for VA, per-GPU
   `MMU_WALK` with `gmmu_walk.c` callbacks; root PD3 allocated at first use; instance block gets PDB + limit).
5. Mapping: `NV0080_CTRL_DMA`/`RmMapMemoryDma` -> `dmaAllocMapping_GM107` -> `gvaspaceAlloc` (VA) ->
   `dmaUpdateVASpace_GF100` -> `mmuWalkMap` with the fill-PTE iterator (PTE = address field | aperture | RO/priv/vol
   bits | valid) -> `gvaspaceInvalidateTlb` -> `kgmmuInvalidateTlb_HAL`: `0x100cb8` = PDB >> 12 << 4 | aperture,
   `0x100cec = 0`, `0x100cbc = 0x80000005` or `0x800000c1`/`0x800000c5` (per-VA / cancel variants seen 26 times
   in the trace), poll bit 31 clear, bracketed by `0x100c80` reads.
6. UVM-managed CUDA memory instead takes PMA pages through `nvGpuOpsPmaAllocPages` and writes page tables itself
   via its own channel; RM then only supplies the VA space, PDB and fault buffer ownership (replayable buffer
   index 1 is handed to UVM).

## 8. Open questions

| # | Question | Settling experiment |
|---|---|---|
| 1 | Physical handler of control 0x20800a6c and its timeout/poll rule | Follow the subdevice internal-control export table for 0x20800a6c in REA (`xrefs` to the constant in .rodata), or emulate `_nv039656rm` with the control hooked and log register calls |
| 2 | Comptag store size at [A]/[E] level (currently [D]+fit) and whether +0x13bc/+0x13c0 are really 0 | Emulate `_nv045895rm` -> `_nv044460rm` with binder `_nv005936rm` applied and trace register values `0x17e3f4`, `0x12006c` |
| 3 | Closed `heapAlloc` equals the public body (block choice with several free blocks, blacklist pages from InfoROM PBL read at 73938) | Disassemble the callee of `vidmemAllocResources` reached from `_nv043691rm`; check retired-page handling on a board with a non-empty PBL |
| 4 | Exact CE count n and max channel groups in the 128 MiB fault-method term | Read `_nv040275rm`/OBJFIFO+0x1a8 and the CE register behind OBJCE+0x578 method 0x28 |
| 5 | Which of `0x100cc8`/`0x100ccc` is read vs write dummy page | Read the Graphics Load writer near trace 156726 |
| 6 | MemorySystem slots filled by `_nv005936rm` (0xc30, 0xbc8, 0xc08, 0xd08, 0xcb8, 0xc60, 0xc78) | Re-run `tools/gpu_engine_hal_bindings.py` with that binder added |
| 7 | InitLocked/InitUnlocked FBPA/LTC programming (`_nv045882rm`, `_nv045883rm`, 364 lines) | Instruction harness against trace 73826-73937 |
| 8 | Fault buffer address space on this board (sysmem assumed from absence of PRAMIN traffic) | Read `kgmmuFaultBufferGetAddressSpace` closed body and GPU+0x5308 bits |
| 9 | BAR1 aperture length source (32 GiB assumed from USERD VA) and USERD mapping flags | Read PCI BAR1 size on b3; read KernelFifo USERD pre-map body |
| 10 | `_nv044135rm` and `_nv044030rm` in KernelBus InitLocked | Read both (short) |

## Placement verification (2026-11-19)

Appended by the placement implementation task; nothing above was changed. Evidence labels as in section
header, with **[E]** now also meaning the new oracle `target/gpu-stage/original-memory-placement.txt`
(`tools/check_gpu_memory_placement_binary.py`, 10,065 cases, SHA-256 `6eafbaaf...6f75af6e084`; report
`reports/gpu-memory-placement-validation.json`; Rust `src/nvidia/src/mmu/placement.rs`). REA
`procedure_assembly` on the shared Ghidra session was used for `_nv039316rm`, `_nv039317rm`, `_nv040202rm`,
`_nv040312rm`, `_nv040413rm`, `_nv018898rm`, `_nv018880rm`, `_nv027729rm`; `objdump` for `_nv044284rm`,
`_nv045880rm`, `_nv043817rm`, `_nv039656rm`; the rest is pseudocode plus execution.

### What is settled

| Item (section above) | Result | Evidence |
|---|---|---|
| FIFO term of the hidden range (3.2 step 5, open question 4) | `RD32(0x2008)` channels (OBJFIFO+0x1a8 `_nv027729rm`, reached through KernelFifo+0x220 `_nv040312rm` -> +0x118 `_nv040413rm`; limited by KernelFifo+0x458 only when byte +0x456 is set) x 2 run queues (`_nv040337rm`) x `ALIGN4K((popcount16(RD32(CE aperture + 0x28)) * 13 + 2) * 0x87)`. Trace 37597 `0x2008 = 0x1000`, 37598 `0x104028 = 0x1ff` (nine bits): 4096 x 2 x 0x4000 = 0x8000000. The "4096 groups, n in 7..9" inference is replaced by these two registers; **the placement needs eight register values, not six** | [A]+[E]+[T] |
| Hidden size formula | `(ALIGN4K(f1) + ALIGN4K(f0) + counters + 0xfff + fifo) & ~0xfff`, all 32-bit: the access-counter and FIFO terms are not page-rounded individually (equal for the traced values). Call order: access counters, fault 0, fault 1, FIFO = trace 37590-37598 | [A]+[E]+[T] |
| OBJUVM buffer count | OBJUVM+0x220 = 1 on GV100 (property initializer `_nv005845rm`) | [E] bindings report |
| `_nv039317rm` | as section 3.2 step 5; the size function is called only while the hidden limit is 0 | [A]+[E] |
| Reserved size and base (3.2 steps 3, 8) | as described; additionally the chosen region is the **last** one that is not reserved and whose bProtected equals the confidential-computing state (`_nv030875rm`), the bottom branch (MemoryManager+0xcec) takes `ALIGN4K(region base)`, and the inserted region has bInternalHeap and bLostOnSuspend set (bytes +0x23, +0x24) | [A] (dossier) + [E] 5,760 cases |
| Region table source | MemoryManager+0x120 `_nv043995rm` -> +0x340 `_nv043988rm` reads `0x12006c` then `0x100ce0` (trace 37529-37530); +0x128 `_nv044084rm` (display, VGA console) and +0x1d0 `_nv043993rm` -> MemorySystem+0xe90 `_nv045875rm` (OS console framebuffer, OBJFUSE feature 0xff00003d) can add regions and MemorySystem+0x1388; both are inert without a display engine and a console | [E] (executed with no console) + [D] |
| Comptag store (3.3, open question 2) | 32 MiB / 0x20000 confirmed by executing `_nv045239rm`, `_nv044284rm`, `_nv044460rm`: granule 64 KiB (`_nv044826rm` = 16), max 0x3ffff lines (`_nv045025rm`), +0x13bc and +0x13c0 are 0. Line count uses fbUsableMemSize **before** `_nv043997rm` subtracts the reserved size (MemorySystem InitLocked runs first; argument at `_nv045880rm`+0x42b). The store's descriptor gets a 4 KiB page size (MemoryManager+0x358 `_nv044111rm`), which is why it is aligned to 0x20000 and not to 2 MiB | [A]+[E] 2,080 cases |
| Memsys init slot | MemorySystem+0x1c8 = `_nv045881rm` -> `_nv045880rm`; +0xb10 = `_nv044754rm` (`RD32(0x12006c) & 0x1f`), both from binder `_nv005936rm` | [E] |
| Internal heap size (3.3 end) | formula confirmed by executing `_nv043815rm`; with zero cross-object terms on the trace values 0x6600000, region 0x7f99a0000..0x7fffa0000. Its fault-method read pair is trace 74914-74915, immediately before the first dummy-page window write (74922) | [E]+[T] |
| Closed heapAlloc (open question 3) | `_nv035538rm`, reached as `_nv014072rm` -> `_nv043803rm` -> `_nv060574rm`, executed for 3,640 requests and releases: highest free range first, `lo = floor((hi - size + 1) / align) * align`, both neighbours joined on release. It equals the public grow-down branch for these requests | [E]; body not read at [A] |
| Page size and alignment of a request | `_nv043861rm`: 2 MiB from 2 MiB up (**KernelGmmu+0x6728 is 1 on GV100 in the closed driver**, unlike the public tree), 64 KiB from 0x8000 up (`_nv040818rm`), else 4 KiB; a descriptor page size of 4 KiB overrides. MemoryManager+0x1c8 `_nv043790rm`: size rounded up to the page; alignment = requested if a multiple of the page, the page if a multiple of the request, else status 0x1f | [D]+[E] |
| Allocation order and addresses (3.3 table) | store 0x7fdfa0000, MMU read 0x7fdf90000, MMU write 0x7fdf80000, flush 0x7fdf7f000, test page 0x7fdf7e000, all reproduced by the original callers (`_nv044227rm`, `_nv029562rm`, `_nv039577rm`, `_nv039656rm`) on the original heap. The test page is a 16-byte request aligned to 4 KiB | [E]+[T] |
| Descriptor flag 0x80000 on the store | MEMDESC_FLAGS_HIGH_PRIORITY (attr2 priority), not a page-size flag; it has no effect on placement in these cases | [S]+[E] |

### Corrections to the text above

* "Strict top-down, one free block" (3.3) holds for the traced board only because 0x7fffa0000 is a multiple
  of 0x20000. With another alignment (for example 24 LTCs: store aligned to 0x60000) a gap stays above the
  store and the next 64 KiB request is placed **in that gap**, above the store [E].
* The dummy pages are created with address space 0 and the list `_nv000009rm`; their size is rounded to the
  OS page size first (`_nv043694rm` with `os_page_size`) [D]+[E].
* `reports/gv100-engine-hal-bindings.json` lacks MemorySystem binder `_nv005936rm` (already noted); the
  harness applies it.

### Still inferred or open

* [I] No other internal-heap allocation between heap creation and the dummy pages, and between the test
  page and the WPR primary; known only from the traced addresses. A 0xe0000 request aligned to 0x20000 made
  after the test page is released lands at 0x7fde80000 on the original heap [E], which matches the trace,
  but the WPR allocation's own descriptor was not read.
* [I] The first copy engine object is the one at aperture 0x104000 (taken from trace 37598).
* [I] The KernelFifo channel override (+0x456) is clear when `_nv039316rm` runs (consistent with the result).
* Not executed: `_nv043851rm` around heapInit (PMA, `_nv044063rm`, slots +0x390..+0x3a0, `_nv044080rm`) and
  the blacklist step `_nv035539rm`. Retired pages inside the top of the internal region would change the
  addresses; this was not examined.
* The cross-object terms of `_nv043815rm` (MemoryManager+0x308, +0x310, +0x318, +0x1d8, KernelGmmu+0x128)
  were inputs of the harness, not derived.

## BAR1 bring-up, mappings and unload (2026-11-20)

Appended by the BAR1 level task; nothing above was changed. Labels as in the header; **[A]** here is REA
`procedure_assembly` on the shared Ghidra session (`_nv039597rm`, `_nv039462rm`) or relocation-aware `objdump`
(`_nv039293rm`, `_nv039290rm`, `_nv039617rm`, `_nv039601rm`, `_nv040417rm`); **[E]** is the new oracle
`target/gpu-stage/original-bar1-setup.txt` (`tools/check_gpu_bar1_setup_binary.py`, 220 rows, 275 original
functions executed after the BAR2 bring-up; report `reports/gpu-bar1-setup-original.json`). Rust:
`src/nvidia/src/mmu/bar1_setup.rs`, `placement::bar1_levels`, kernel `src/nvidia/kernel/bar1_bringup.rs`;
validation `reports/gpu-bar1-setup-validation.json`.

### The chain

| Step | Original | What it does | Evidence |
|---|---|---|---|
| Aperture length | `_nv039375rm` (PreInit) | KernelBus+5d0 = PCI size of BAR1 (KernelBus+558; sizes at +550+8n, count +50c, reader `_nv039440rm`), lowered to registry `RMBar1ApertureSizeMB` << 20 when that is present, non-zero and smaller. 32 GiB on b3 | [D]+[E] |
| Instance block zero fill | `_nv044030rm(mm, bar1 block descriptor, 0, 0)`, last call of KernelBus InitLocked `_nv039595rm` | maps the block (reserved base + 0) at the lowest free BAR2 offset (0 on the trace) and zero-fills 4 KiB; the mapping stays | [E]; [T] BAR2 `U fae000 8`, `Z 0 4096` at 217483.8526, BAR0 138651-138655 |
| PostLoad gate | `_nv039597rm` | calls KernelBus+470 unless GPU+69e4 == 4 or KernelBus+acf5 != 0; P2P and +4f8 follow under their own conditions | [A] |
| kbusInitBar1 | KernelBus+470 `_nv039462rm(gpu, kbus, gfid 0)` | returns 0 if +5e0 (pVAS) is set; `_nv060601rm(vmm, 0x90f1, 0, 1 << GPU+c9c, 0, length - 1, 0, 0, 0, 0x04080081, &pVAS)`; reuse database `_nv054078rm` (callbacks `_nv013915rm`/`_nv013916rm`) and two maps; heap range [0, length - 0x1001] through pVAS vtable +90 / heap +48; +5d8 = length - 0x1001; console only with +acba; mailbox; +2c0/+2c8 (stubs, 0x56); +498; +198; GPU+e28 = 0 | [A]+[E] |
| Page levels | inside `_nv060601rm` (pin root, sparsify the whole range) | three requests of 0x1000 bytes, alignment 0x1000, 4 KiB pages, tag 0xb0 (walker callback `_nv013506rm`): root, PD2, PD1. Each is mapped through BAR2 (next free offsets: 0x250000, 0x251000, 0x252000 on the trace), zeroed; root gets a second 32-byte clear; PD3[0] and PD2[0] = `(child >> 12) << 8 \| 2`; PD1[0..length/512 MiB) = 8 (sparse). An aperture that ends inside a 512 MiB entry gets a lowest directory for the part | [E]; [T] extents at 217520.5437-.6167 |
| Mailbox | KernelBus+1f0 `_nv039280rm`, unless KernelBif+350 == 1 or both +331 and +332 are set (GV100 properties: 0, 0) | reserves 0x80000 bytes aligned 0x10000 below min(length - 0x1001, 0x3ffffffff): VA [0, 0x80000); then an invalidate of the BAR1 space (0x100cb8 = root >> 12 << 4, 0x100cbc = 0x80000005) | [A] condition, [E]; [T] 165457-165461 |
| Instance block | KernelBus+498 `_nv039293rm` -> `_nv040832rm(kgmmu, block, pVAS, 0xffffffff, zeroed params)` | through the BAR2 mapping: 64-bit store +0x208 = length - 1, +0x204 = root >> 32, +0x200 = root low \| 0xc00; nothing else of the block is written | [A]+[E]; [T] 217520.644140-.644143 |
| Flush | KernelBus+4a8(gpu, kbus, 1) and `_nv039553rm` | reads of the BAR2 flush page, then 0x70000 = 1 polled until bits 1:0 clear (after an expired check: two more reads, then on) | [A]+[E]; [T] 165462-165463 |
| Bind | KernelBus+4e8 `_nv039290rm` | aperture of the block (`_nv040817rm`): 1 -> 0, 3 -> 0x30000000, 4 -> 0x20000000, else status 0x40. `0x1704 = (block >> 12 & 0x0fffffff) \| target \| 0x80000000`; no wait with GPU+917, word +918 or +926; else poll 0x1710 until bits 1:0 clear, 0x65 when a check expired with the bits still set (line tag 0x1b8a). On 0x65 `_nv039462rm` destroys the space again | [A]+[E]; [T] 165464-165465 |

b3 values: block 0x7fffa0000, root 0x7fdf77000, `0x1704 = 0x807fffa0`, `0x1710` reads 0 at once.

### What determines each address, and the 0x7fdf77000 question

The instance block is the reserved base (section 3.2 step 8). The three levels are ordinary internal-heap requests, so
they are whatever the heap has highest when PostLoad runs. On the traced boot page 0x7fdf77000 has three owners
one after the other, never two at once:

1. the instance block of the copy-engine utility channel of the early FIFO load (line 140982, `0x800000 =
   0x807fdf77`), released by that channel's teardown (140994-141012);
2. the root of the SEC2 HS address space (`placement::HsLoad`: image 0x7fdf79000, instance block 0x7fdf78000, root
   0x7fdf77000 and four more levels; the level 8 hardware run of 2026-11-20 used exactly 0x7fdf79 / 0x7fdf78), all
   released when the HS run ends (`_nv028781rm`);
3. the BAR1 root. By then the PMU holds 0x7fdf7e000 (instance block, InitLocked) and 0x7fdf7d000..0x7fdf78000 (the
   six page levels of its Load; root 0x7fdf7d on hardware, level 9 run), and they stay through PostLoad, so the next
   three 4 KiB requests are 0x7fdf77000, 0x7fdf76000, 0x7fdf75000.

`placement::bar1_levels` makes the three requests; test `bar1_levels_follow_the_pmu_levels_on_the_traced_heap` runs
the whole chain from the eight placement registers. The root is [T] (0x100cb8 = 0x7fdf770, line 165458); the two
directories are [E] for the request order plus the heap model, since their BAR2 entries (`U faf288`, `U faf290`) carry
no data in the extract. Assumption: nothing else takes a 4 KiB page between the PMU Load and KernelBus PostLoad
(consistent with the traced root, not otherwise established).

### Address layout of the space [E]

| Range | Owner | Rule |
|---|---|---|
| [0, 0x80000) | peer mailbox reservation | above |
| from 0x80000 upward | every mapping without the downward flag | lowest free address aligned to max(page size, 64 KiB); a mapping always covers whole 64 KiB groups, and entries past the memory's last 4 KiB page repeat its pages from the first (page array indexed modulo its length) |
| first 2 MiB slot, 0x200000 | first mapping with 2 MiB pages | one 16-byte PD0 entry per 2 MiB, second half zero |
| top, downward | mappings with flag bit 2 (`BUS_MAP_FB_FLAGS_MAP_DOWNWARDS`) | highest free address at or below length - 0x1001 - size, aligned down: the preallocated USERD (0x200000 bytes, 4 KiB pages, flags 0x4a4) lands at 0x7ffdf0000 |

Page-table shapes: PD0 is a 4 KiB page (256 entries of 16 bytes: `(pieces >> 8) << 4 \| 2` then `(table >> 12) << 8
\| 2`); a table of 64 KiB pages is a 0x100-byte piece of one 4 KiB page that `_nv013506rm` splits in sixteen (taken
from offset 0xf00 down; each request first asks for a fresh page and returns it when a piece is free; each piece
gets its own BAR2 mapping of that page); a table of 4 KiB pages is a page. Page entry `(page >> 12) << 8 \| 1`, bit 6
for a read-only mapping (flag bit 3), nothing for write-only (bit 4). When the 4 KiB table of a slot maps all of it,
the 64 KiB table leaves the directory entry; a 4 KiB table left with only zeros is released when a 64 KiB table
exists. Every map is: sparse entries for the range in existing tables, invalidate 0x80000005, levels and entries,
flush read, invalidate **0x800000c5**, two bus flushes. Every unmap: sparse entries, the same tail. These answer
open questions 1, 2 and 5 of `rmapi-memory-mapping-notes.md`.

Entry points (question 3 there): KernelBus+480 `_nv039502rm` = kbusMapFbAperture (flag bit 9: direct through
`_nv013917rm` -> `_nv026096rm`; else the reuse database `_nv054079rm`, which answers a second mapping of the same
range with the first address and no device access), single-range wrapper `_nv039501rm`; KernelBus+488 `_nv039630rm`
and `_nv039629rm` for the removal (`_nv013916rm` -> `_nv026107rm`).

### USERD and register 0x2254

KernelFifo PostLoad `_nv040427rm` [D]: `_nv040366rm` (descriptor of channels << 9 bytes, alignment 0x200, tag 0x72,
4 KiB page size through MemoryManager+358, mapped with `_nv039501rm`, flags 0x24 | 0x480) and then KernelFifo+208
`_nv040417rm(gpu, kfifo, 1, offset)` [A]: `0x2254 = enable ? (offset >> 12 & 0x0fffffff) | 0x10000000 : 0`.
The register has three writes in the transcript, all the same setter:

| Line | Value | Caller |
|---|---|---|
| 140934 | 0x10000000 | the FIFO-lite bring-up `_nv028064rm` of the ACR bootstrap, with offset 0, before BAR1 exists (`fifo/load.rs` reproduces it) |
| 141004 | 0 | that channel's teardown |
| 167137 | 0x107ffdf0 | KernelFifo PostLoad, after the USERD mapping (167098-167136) |

OBJFIFO Load itself (140621-140933 and 165084-165396) does not write it. KernelFifo PreUnload `_nv040428rm` writes 0.

### Unload (question 7 of the mapping notes)

KernelBus PreUnload `_nv039601rm` [A], when flag bit 0 is clear and GPU+69e4 != 1: `_nv039357rm(gpu, kbus, 0)`
(mailbox VA given back through pVAS vtable +40 with an invalidate and two bus flushes; console unmap; `_nv060602rm`:
remaining mappings removed, every level zeroed from the lowest up and released; reuse database and maps) and then
KernelBus+478 `_nv039617rm` [A]: **read 0x1704, write it back & 0x4fffffff** (mode bit 31 and target bits 29:28
clear; nothing is polled). So the original does unbind BAR1 at unload, and it rebinds at its own PostLoad. The
instance block words and the level pages are not restored; the next first open zero-fills the block (InitLocked)
and every level it allocates.

### Transcript attribution

| Lines / times | Accesses | Attribution |
|---|---|---|
| BAR0 138651-138655; BAR2 217483.852627-.860593 | 5 + 4 | instance block mapping, BAR2 invalidate, zero fill (`_nv044030rm`) |
| BAR0 165442-165456; BAR2 217520.543671-.616713 | 15 + 20 | three levels: BAR2 entry, BAR2 invalidate, zero, parent entry; 64 sparse entries |
| 165457-165461 | 5 | invalidate of the BAR1 space after the mailbox reservation |
| BAR2 217520.644119-.644153 | 7 | flush read, instance block words, three flush reads |
| 165462-165465 | 4 | bus flush, bind, bind status |
| 167098-167137; BAR2 217521.346866-.431786 | 40 + 46 | USERD: reserve invalidate, PD0 for directory 63, two 64 KiB tables, two 4 KiB tables with 16 + 496 entries, invalidate 0x800000c5, two flushes, 0x2254 |

All of these are compared access for access by the harness (24 + 27, 40 + 46 and 5 + 4 equal) and by
`mmu::bar1_setup::tests::traced_setup_is_reproduced`.
