# RM API memory constructors: decision spec (580.178.04, GV100, PMA on)

Status: COMPLETE for the scope listed in section 8 ("what was / was not done"). Sections: 0 common, 1 class 0x40, 2 class 0x3e, 3 class 0x50a0, 4 class 0x71,
5 PMA, 6 VA heap, 7 controls, 8 differences / doubts, Appendix A page-size setter.

Source root `S` = `/home/geodd/nvidia-driver/analysis-580.178.04/reference/open-gpu-kernel-modules-580.178.04/src/nvidia`.
Line numbers are for that tree. "closed" = pseudocode under
`/home/geodd/nvidia-driver/analysis-580.178.04/decompiled/kernel-rm-all/functions/`.

## 0. Common definitions

### 0.1 NV_MEMORY_ALLOCATION_PARAMS (nvos.h:1608), 128 bytes

| off | size | field | dir |
|----|----|----|----|
| 0x00 | 4 | owner | in |
| 0x04 | 4 | type | in |
| 0x08 | 4 | flags | in (written back, see per class) |
| 0x0c | 4 | width | in |
| 0x10 | 4 | height | in |
| 0x14 | 4 | pitch (NvS32) | in/out |
| 0x18 | 4 | attr | in/out |
| 0x1c | 4 | attr2 | in/out |
| 0x20 | 4 | format | in/out |
| 0x24 | 4 | comprCovg | in/out |
| 0x28 | 4 | zcullCovg | out |
| 0x2c | 4 | (padding) | - |
| 0x30 | 8 | rangeLo | in (out for 0x50a0) |
| 0x38 | 8 | rangeHi | in (out for 0x50a0) |
| 0x40 | 8 | size | in/out |
| 0x48 | 8 | alignment | in/out |
| 0x50 | 8 | offset | in/out |
| 0x58 | 8 | limit | out |
| 0x60 | 8 | address (NvP64) | out |
| 0x68 | 4 | ctagOffset | in |
| 0x6c | 4 | hVASpace | in |
| 0x70 | 4 | internalflags | in |
| 0x74 | 4 | tag | in |
| 0x78 | 4 | numaNode (NvS32) | in |
| 0x7c | 4 | (tail padding) | - |

### 0.2 Bit fields used (nvos.h)

`flags` (NVOS32_ALLOC_FLAGS_*): 0x1 IGNORE_BANK_PLACEMENT, 0x2 FORCE_MEM_GROWS_UP, 0x4 FORCE_MEM_GROWS_DOWN,
0x8 FORCE_ALIGN_HOST_PAGE, 0x10 FIXED_ADDRESS_ALLOCATE, 0x20 BANK_HINT, 0x40 BANK_FORCE, 0x80 ALIGNMENT_HINT,
0x100 ALIGNMENT_FORCE, 0x200 BANK_GROW_DOWN, 0x400 LAZY, 0x800 FORCE_REVERSE_ALLOC, 0x1000 NO_SCANOUT,
0x2000 PITCH_FORCE, 0x4000 MEMORY_HANDLE_PROVIDED, 0x8000 MAP_NOT_REQUIRED, 0x10000 PERSISTENT_VIDMEM,
0x20000 USE_BEGIN_END, 0x40000 TURBO_CIPHER_ENCRYPTED, 0x80000 VIRTUAL, 0x100000 FORCE_INTERNAL_INDEX,
0x200000 ZCULL_COVG_SPECIFIED, 0x400000 EXTERNALLY_MANAGED, 0x800000 FORCE_DEDICATED_PDE, 0x1000000 PROTECTED,
0x2000000 KERNEL_MAPPING_MAP = MAXIMIZE_ADDRESS_SPACE, 0x4000000 SPARSE = USER_READ_ONLY,
0x8000000 DEVICE_READ_ONLY = ALLOCATE_KERNEL_PRIVILEGED, 0x10000000 SKIP_RESOURCE_ALLOC,
0x20000000 PREFER_PTES_IN_SYSMEMORY, 0x40000000 SKIP_ALIGN_PAD = WPR1, 0x80000000 ZCULL_DONT_ALLOCATE_SHARED_1X = WPR2.
VIRTUAL_ONLY mask (nvos.h:1491) = VIRTUAL | LAZY | EXTERNALLY_MANAGED | SPARSE | MAXIMIZE_ADDRESS_SPACE | PREFER_PTES_IN_SYSMEMORY
(= 0x26480400; confirmed: the closed vidmemAllocResources tests exactly `flags & 0x26480400`).
`internalflags`: 0x1 CLIENTALLOC, 0x4 SKIP_SCRUB.

`attr` (NVOS32_ATTR_*): DEPTH 2:0; COMPR_COVG 3; AA_SAMPLES 7:4; GPU_CACHE_SNOOPABLE 9:8 (0 MAPPING, 1 OFF, 2 ON, 3 INVALID);
ZCULL 11:10 (0 NONE, 1 REQUIRED, 2 ANY, 3 SHARED); COMPR 13:12 (0 NONE, 1 REQUIRED, 2 ANY, 3 DISABLE_PLC_ANY);
ALLOCATE_FROM_RESERVED_HEAP 14; FORMAT 17:16 (0 PITCH, 1 SWIZZLED, 2 BLOCK_LINEAR); Z_TYPE 18; ZS_PACKING 21:19;
PAGE_SIZE 24:23 (0 DEFAULT, 1 4KB = 0x00800000, 2 BIG = 0x01000000, 3 HUGE = 0x01800000);
LOCATION 26:25 (0 VIDMEM, 1 PCI = 0x02000000, 3 ANY = 0x06000000);
PHYSICALITY 28:27 (0 DEFAULT, 1 NONCONTIGUOUS = 0x08000000, 2 CONTIGUOUS = 0x10000000, 3 ALLOW_NONCONTIGUOUS = 0x18000000);
COHERENCY 31:29 (0 UNCACHED, 1 CACHED, 2 WRITE_COMBINE, 3 WRITE_THROUGH, 4 WRITE_PROTECT, 5 WRITE_BACK).

`attr2` (NVOS32_ATTR2_*): ZBC 1:0 (0 DEFAULT, 1 PREFER_NO_ZBC, 2 PREFER_ZBC, 3 INVALID); GPU_CACHEABLE 3:2 (0 DEFAULT, 1 YES = 0x4, 2 NO = 0x8, 3 INVALID);
P2P_GPU_CACHEABLE 5:4; 32BIT_POINTER 6; FIXED_NUMA_NODE_ID 7; SMMU_ON_GPU 9:8; USE_SCANOUT_CARVEOUT 10; ALLOC_COMPCACHELINE_ALIGN 11;
PRIORITY 13:12; INTERNAL 14; PREFER_2C 15; NISO_DISPLAY 16; ZBC_SKIP_ZBCREFCOUNT 17; ISO 18 (0x40000);
BLACKLIST = PAGE_OFFLINING 19 (0 ON, 1 OFF = 0x80000); PAGE_SIZE_HUGE 21:20 (0 DEFAULT, 1 2MB = 0x100000, 2 512MB, 3 256GB);
PROTECTION_USER 22 (1 READ_ONLY); PROTECTION_DEVICE 23 (1 READ_ONLY); USE_EGM 24; MEMORY_PROTECTION 26:25 (0 DEFAULT, 1 PROTECTED, 2 UNPROTECTED);
ALLOCATE_FROM_SUBHEAP 27 (0x08000000); ENABLE_LOCALIZED_MEMORY 30:29; REGISTER_MEMDESC_TO_PHYS_RM 31.

`type` (NVOS32_TYPE_*): 0 IMAGE, 1 DEPTH, 2 TEXTURE, 3 VIDEO, 4 FONT, 5 CURSOR, 6 DMA, 7 INSTANCE, 8 PRIMARY, 9 ZCULL, 10 UNUSED,
11 SHADER_PROGRAM, 12 OWNER_RM, 13 NOTIFIER, 14 RESERVED, 15 PMA, 16 STENCIL, 17 SYNCPOINT; NVOS32_NUM_MEM_TYPES = 18.

Heap owner constants (generated/g_heap_nvoc.h:163): HEAP_OWNER_RM_SCRATCH_BEGIN 0xDEAF0000, ..._END 0xDEAF0003,
RM_KERNEL_CLIENT 0xDEAF0004, PMA_RESERVED_REGION 0xDEAF0005, RM_CLIENT_GENERIC 0xDEAF0006.

### 0.3 Status codes used (nvstatuscodes.h)

0x03 BUSY_RETRY, 0x17 IN_USE, 0x19 INSERT_DUPLICATE_NAME, 0x1a INSUFFICIENT_RESOURCES, 0x1b INSUFFICIENT_PERMISSIONS,
0x1e INVALID_ADDRESS, 0x1f INVALID_ARGUMENT, 0x22 INVALID_CLASS, 0x23 INVALID_CLIENT, 0x26 INVALID_DEVICE, 0x29 INVALID_FLAGS,
0x2d INVALID_IRQ_LEVEL, 0x2e INVALID_LIMIT, 0x31 INVALID_OBJECT, 0x33 INVALID_OBJECT_HANDLE, 0x36 INVALID_OBJECT_PARENT,
0x37 INVALID_OFFSET, 0x39 INVALID_OWNER, 0x3a INVALID_PARAM_STRUCT, 0x40 INVALID_STATE, 0x51 NO_MEMORY, 0x56 NOT_SUPPORTED,
0x57 OBJECT_NOT_FOUND, 0x59 OPERATING_SYSTEM, 0xffff GENERIC.

### 0.4 Resource-server registration (src/kernel/rmapi/resource_list.h)

| class | internal | allowed parents | param struct | flags |
|----|----|----|----|----|
| 0x40 | VideoMemory | Device, Subdevice | NV_MEMORY_ALLOCATION_PARAMS (required) | ALLOC_NON_PRIVILEGED, GPUS_LOCK_ON_FREE, RO_API_LOCK_ON_ALLOC (line 485) |
| 0x3e | SystemMemory | Device | same | ALLOC_NON_PRIVILEGED, ACQUIRE_GPUS_LOCK, RO_API_LOCK_ON_ALLOC (527) |
| 0x50a0 | VirtualMemory | Device | same | ALLOC_NON_PRIVILEGED, GPUS_LOCK_ON_FREE, RO_API_LOCK_ON_ALLOC (516) |
| 0x71 | OsDescMemory | Device | NV_OS_DESC_MEMORY_ALLOCATION_PARAMS (required) | ALLOC_NON_PRIVILEGED, GPU_GROUP_LOCK_ON_ALLOC/FREE, GPUS_LOCK_ON_DUP (558) |

The generic resource-server failures before any constructor (unknown class, wrong parent class, wrong param size,
duplicate handle) are not derived here (not in the listed files); only the class table above is.

### 0.5 Common prologue shared by 0x40 / 0x3e / 0x50a0

P1. `memConstruct_IMPL` (mem.c:50) runs first (base class):
  - parent is Device -> pMemory->pDevice = parent; parent is Subdevice -> pSubDevice = parent, pDevice = grandparent;
    grandparent not a Device -> **0x33 INVALID_OBJECT_HANDLE** (mem.c:79).
  - pDevice != NULL: pGpu = CliGetGpuFromContext(); NULL -> **0x1f** (assert, mem.c:88). Sets thread broadcast state.
  - copy constructor (dup) -> memCopyConstruct_IMPL; otherwise nothing else.
P2. Class constructor: `dynamicCast(pClient, RmClient) == NULL` -> **0x23 INVALID_CLIENT** (assert).
P3. `stdmemValidateParams` (standard_mem.c:34). In order (it MUTATES the params as it goes; mutations made before a
    failing check stay in the buffer, see "written back on failure" below):
  1. no TLS call context -> 0x40 (assert; not reachable from user space).
  2. `privLevel < KERNEL && internalflags != 0` -> **0x1f**.
  3. `size == 0` -> **0x1f**.
  4. `flags |= 0x8000` (MAP_NOT_REQUIRED); `flags &= ~0x02000000` (KERNEL_MAPPING_MAP / MAXIMIZE_ADDRESS_SPACE); `address = NULL`.
     This is the origin of the 0x8000 bit in every reply `flags`, and it means MAXIMIZE_ADDRESS_SPACE can never reach a 0x50a0 allocation.
  5. `owner == 0 || owner == 0xFFFFFFFF || 0xDEAF0000 <= owner <= 0xDEAF0003` -> **0x39 INVALID_OWNER**.
  6. `attr2 bit 19 (PAGE_OFFLINING_OFF) set` and not a vGPU hypervisor and `privLevel < KERNEL` -> **0x1b INSUFFICIENT_PERMISSIONS**
     (release build; debug builds test rmclientIsAdmin instead).
  7. `type in {8 PRIMARY, 3 VIDEO, 5 CURSOR}` -> `attr2 |= 0x40000` (ISO_YES). No failure.
  8. `!(flags & 0x20000 USE_BEGIN_END) && (rangeLo != 0 || rangeHi != 0)` -> **0x1f** (assert).
  9. `(flags & 0x40000 TURBO_CIPHER_ENCRYPTED) && attr.LOCATION == VIDMEM(0)` -> **0x1f**.
  10. `attr2 bit 27 (ALLOCATE_FROM_SUBHEAP)` -> **0x1f** always in the public source (both branches return 0x1f). The closed build has a conditional pass here (see 8, D1).
  11. `(flags & 0x04000000 SPARSE) && (flags & 0x80000 VIRTUAL)` -> `flags &= ~0x400` (LAZY). No failure.
  Not checked here: alignment power-of-two, type range, hVASpace, PROTECTED/WPR/EXTERNALLY_MANAGED/SKIP_RESOURCE_ALLOC.

"Written back on failure": the constructors edit the caller's NV_MEMORY_ALLOCATION_PARAMS in place (pParams->pAllocParams).
Whether the edited buffer is copied out to user space when the constructor fails is decided by the RM API / escape layer
(rmapi alloc copy-out, not in the listed files) - NOT DETERMINED here. The per-class "state of the buffer at each failure
point" is given so the parent can test it against the oracle.

## 1. Class 0x40 NV01_MEMORY_LOCAL_USER (VideoMemory), `vidmemConstruct_IMPL` video_mem.c:533

### 1.1 Checks in order

Let `A` = request params (mutated in place).

| # | condition | status | source |
|----|----|----|----|
| 1 | P1 (memConstruct) | 0x33 / 0x1f | mem.c:79,88 |
| 2 | client not RmClient | 0x23 | video_mem.c:572 |
| 3 | no Device ancestor (refFindAncestorOfType) | status of lookup (0x57 OBJECT_NOT_FOUND expected, not verified) | :574 |
| 4 | dup path: see vidmemCopyConstruct (1.3) | - | :579 |
| 5 | `A.attr.PHYSICALITY == DEFAULT(0)` -> `A.attr.PHYSICALITY = pDevice->defaultVidmemPhysicalityOverride` (mutation, BEFORE validation) | - | :594 |
| 6 | P3 stdmemValidateParams | 0x1f / 0x39 / 0x1b | :602 |
| 7 | `A.attr.LOCATION != VIDMEM(0)` or `A.flags & 0x80000 (VIRTUAL)` | **0x1f** | :603 |
| 8 | bRsvdHeap = (privLevel >= KERNEL) && attr bit 14; bSubheap = attr2 bit 27 (always 0 here, P3.10); pHeap = vidmemGetHeap(); NULL | 0x40 | :610-617 |
| 9 | CC/APM feature on GPU (not GV100): forces PROTECTED etc. Otherwise: `A.attr2.MEMORY_PROTECTION == PROTECTED(1)` | **0x1f** | :634-638 |
| 10 | bIsPmaAlloc = PMA initialised && !bSubheap && !bRsvdHeap && attr2 bit10 (USE_SCANOUT_CARVEOUT) clear && !(flags & 0x40000000 WPR1) && !(flags & 0x80000000 WPR2) && (!(flags & 0x10 FIXED) \|\| heapIsPmaManaged(offset, offset+size-1)) | - | :654 |
| 11 | scrub-on-free enabled && !bIsPmaAlloc && !bSubheap && !bRsvdHeap | **0x40 INVALID_STATE** | :664 |
| 12 | `A.attr2.ENABLE_LOCALIZED_MEMORY != 0` && !bIsPmaAlloc | 0x56 | :668 |
| 13 | bIsPmaAlloc: `_vidmemPmaAllocate` (1.1.a) fails | its status | :683 |
| 14 | krcTestAllowAlloc (test hook) false | 0x1a | :719 |
| 15 | PDB_PROP_GPU_BROKEN_FB && !carveout && !cache-only | 0x56 | :725 |
| 16 | gpuIsDebuggerActive | 0x03 | :734 |
| 17 | portMemAlloc of FB_ALLOC_INFO fails | 0x51 | :741 |
| 18 | `memmgrAllocResources` (1.1.b) fails | its status | :840 |
| 19 | `vidmemAllocResources` (1.1.c) fails | its status | :844 |
| 20 | attr2.SMMU_ON_GPU == ENABLE(2) (only when memdesc RefCount == 1) | 0x56 (after memdescFree+Destroy) | :920 |
| 21 | `memConstructCommon` fails (1.3) | its status | :932 |
| 22 | kbusIncreaseStaticBar1Refcount fails other than 0x56 | its status | :1049 |

On any failure after step 13 with bIsPmaAlloc: `vidmemPmaFree(pPmaAllocInfo, 0)` (video_mem.c:1094), i.e. the PMA frames are released
(with scrub, unless NO_ZERO).

#### 1.1.a `_vidmemPmaAllocate` (video_mem.c:120), run BEFORE memmgrAllocResources

1. bContig = (attr.PHYSICALITY != NONCONTIGUOUS(1))  (non-NUMA PMA). So DEFAULT, CONTIGUOUS and ALLOW_NONCONTIGUOUS all start contiguous.
2. pageSize = stdmemQueryPageSize(A) = memmgrDeterminePageSize(hClient, A.size, A.format, A.flags, copy of attr, copy of attr2); 0 -> **0x40** (assert).
   `pageSize == 0x1000` -> pageSize = 0x10000 (PMA granularity).
3. `_vidmemQueryAlignment`: align = (flags & (0x80|0x100)) ? A.alignment : 0x1000; pageSize2 = memmgrDeterminePageSize(...) (0 -> 0x40);
   `memmgrAllocDetermineAlignment(&size, &align, alignPad 0, flags, retAttr, retAttr2, hwAlign 0)` (see 1.1.d); fails -> that status (0x1f).
   Result: `size` = rounded size, `sizeAlign` = align_mask + 1.
4. PMA flags: `PINNED | FORCE_ALIGNMENT` always; `TURN_BLACKLIST_OFF` if attr2 bit 19; `PERSISTENT` if flags & 0x10000;
   `PROTECTED_REGION` if flags & 0x01000000; `REVERSE_ALLOC` if flags & 0x800; `NO_ZERO` if internalflags & 0x4;
   LOCALIZED_UGPU0/1 from attr2 30:29.
5. FIXED (0x10): offsetAlign = max(sizeAlign, pageSize); `SPECIFY_ADDRESS_RANGE`; physBegin = ALIGN_DOWN(A.offset, offsetAlign);
   physEnd = ALIGN_UP(physBegin + size, offsetAlign) - 1; size = physEnd - physBegin + 1.
6. USE_BEGIN_END (0x20000): `SPECIFY_ADDRESS_RANGE`; physBegin = ALIGN_UP(rangeLo, pageSize); e = ALIGN_DOWN(rangeHi, pageSize);
   physEnd = e > 0 ? e - 1 : 0; `physBegin > physEnd` -> **0x1f** (assert). (Overrides step 5's range if both flags are set; note
   the public code subtracts 1 from an already inclusive rangeHi that was aligned DOWN.)
7. allocOptions.alignment = max(sizeAlign, pageSize).
8. pageCount = ceil(size / pageSize); > 0xFFFFFFFF -> **0x51**.
9. retry loop: allocate PMA_ALLOC_INFO {pageSize, pageCount, allocSize = pageCount*pageSize, bContig, refCount 1, flags};
   `pmaAllocatePages(pPma, pageCount, pageSize, &allocOptions, pageArray)`.
   - failure and bContig and (attr.PHYSICALITY == ALLOW_NONCONTIGUOUS(3) || (attr.PHYSICALITY == DEFAULT && heap prop NONCONTIG_ALLOC_BY_DEFAULT)):
     clear CONTIGUOUS, bContig = false, retry once.
   - otherwise return the PMA status (0x51 NO_MEMORY when memory is short; see section 5).
   - NOTE: the non-contiguous retry is rejected by PMA with 0x1f when max(sizeAlign, pageSize) > pageSize (5.1 step 5), so "contiguous attempt out of memory + request alignment larger than the page size"
     ends as **0x1f**, not 0x51; the same holds for an explicit NONCONTIGUOUS request with alignment > page size (0x1f on the first attempt).
   - success: `A.attr.PHYSICALITY = bContig ? CONTIGUOUS(2) : NONCONTIGUOUS(1)`  <- origin of the PHYSICALITY change in the reply.

#### 1.1.b `memmgrAllocResources_IMPL` (gpu/mem_mgr/mem_utils.c:1481)

`memUtilsInitFBAllocInfo` (mem_utils.c:935) first copies A into FB_ALLOC_INFO F: F.size = F.origSize = F.adjustedSize = A.size; F.offset = ~0;
F.retAttr = A.attr; F.retAttr2 = A.attr2; F.format = A.format; F.comprCovg = A.comprCovg; F.zcullCovg = 0; F.ctagOffset = A.ctagOffset;
F.align = (flags & (0x80|0x100)) ? A.alignment : 0x1000; if FIXED: F.offset = F.desiredOffset = A.offset. F.pad = F.alignPad = 0.

1. raised IRQL -> 0x2d. 2. `A.size == 0` -> **0x1f**. 3. `A.type > 17` -> **0x1f** (mem_utils.c:1510).
   (For 0x40 with PMA this is the FIRST place `type` is range-checked, i.e. after PMA frames were already taken; they are released on the failure path.)
4. addrSpace = VIRTUAL if flags & 0x80000; else FBMEM if attr.LOCATION == VIDMEM; else (flags & PROTECTED ? FBMEM : SYSMEM).
   Non-virtual and LOCATION in {PCI, ANY}: F.retAttr.LOCATION = (addrSpace == FBMEM) ? VIDMEM : PCI. Virtual: F.retAttr.LOCATION = ANY(3).
5. pageSize = memmgrDeterminePageSize(F.hClient, F.size, F.format, flags, &F.retAttr, &F.retAttr2) (1.1.e); 0 -> **0x40**.
6. memmgrAllocDetermineAlignment(&F.size, &F.align, F.alignPad, flags, F.retAttr, F.retAttr2, 0) (1.1.d); failure -> **0x1f**.
7. memmgrAllocHwResources -> memmgrAllocHal (1.1.f). Then UNCONDITIONALLY (even if it failed):
   `A.attr = F.retAttr; A.attr2 = F.retAttr2; A.format = F.format; A.comprCovg = F.comprCovg; A.zcullCovg = F.zcullCovg`. Failure -> its status.
8. memmgrSetAllocParameters_GM107: returns OK.
9. FIXED: if `F.desiredOffset % (F.align+1) != 0`: F.alignPad = that remainder; F.desiredOffset -= F.alignPad.
10. F.adjustedSize = F.size - F.alignPad; `A.height = F.height; A.pitch = F.pitch` (unchanged copies).
11. alignment = F.align + 1; if (flags & 0x8 FORCE_ALIGN_HOST_PAGE) && addrSpace == FBMEM: alignment = LCM-style
    memUtilsLeastCommonAlignment(alignment, hostPageSize(0x1000)). `A.alignment = alignment; F.align = alignment - 1`.

#### 1.1.c `vidmemAllocResources` (video_mem.c:1211)

1. static memory-system config NULL -> 0x40.
2. `A.flags & VIRTUAL_ONLY mask` (any bit) -> **0x1f** (:1249).  Since P3.4 cleared 0x02000000, the effective mask is
   LAZY 0x400 | EXTERNALLY_MANAGED 0x400000 | SPARSE 0x04000000 | PREFER_PTES_IN_SYSMEMORY 0x20000000 (VIRTUAL already rejected in check 7).
3. FIXED && PMA-owned && NUMA onlining -> 0x1f (not GV100/x86).
4. `A.attr2 bit 6 (32BIT_POINTER)` -> **0x1f**.
5. `A.hVASpace != 0` -> **0x1f**.
6. bContig = (attr.PHYSICALITY == DEFAULT) ? !heapProp(NONCONTIG_ALLOC_BY_DEFAULT) : (attr.PHYSICALITY != NONCONTIGUOUS). (After 1.1.a the
   field is already CONTIGUOUS or NONCONTIGUOUS.)
7. memUtilsAllocMemDesc: memdescCreate(size = F.adjustedSize, align 0, bContig, ADDR_FBMEM, NV_MEMORY_UNCACHED, SKIP_RESOURCE_COMPUTE);
   pMemDesc->pHeap = pHeap; PTE kind = F.format; hwResId = F.hwResId. Failure -> its status (0x51).
8. PMA-owned: F.offset = pMemDesc->_pteArray[0] (garbage placeholder, overwritten next);
   - bContig: attr.PHYSICALITY = CONTIGUOUS; `memdescDescribe(ADDR_FBMEM, pageArray[0], F.adjustedSize)`.
   - else: attr.PHYSICALITY = NONCONTIGUOUS; `memdescFillPages(0, pageArray, pageCount, pageSize)`.
   - attr2.ENABLE_LOCALIZED_MEMORY != 0 and not supported -> 0x1f.
   (No scrub here: PMA hands out scrubbed frames. The `memmgrScrubMemory` loop at :1426 runs only for non-PMA and type != 15 PMA.)
   Non-PMA path: heapAlloc(...) (not used by the workload; out of scope).
9. `A.attr = F.retAttr; A.attr2 = F.retAttr2`; then attr.PHYSICALITY = memdesc contiguous ? CONTIGUOUS : NONCONTIGUOUS.
10. `A.offset = F.offset`.  NOTE: in the PMA path F.offset is `_pteArray[0]` read BEFORE memdescDescribe; the constructor then
    overwrites A.offset with memdescGetPhysAddr(pMemDesc, AT_GPU, 0) at the very end (video_mem.c:851,1077), so the reply offset = pageArray[0].
Failure path: memmgrFreeHwResources(F); memdescDestroy if created here.

#### 1.1.d `memmgrAllocDetermineAlignment_GM107` (arch/maxwell/mem_mgr_gm107.c:153)

Inputs: size, align (0 or a size, NOT a mask on input), alignPad, flags, retAttr, retAttr2, hwAlignment (mask, 0 on entry).
1. hw = by page-size attr: 4KB -> 0xfff; BIG -> maxBigPageSize-1 (0xffff on GV100 per the oracle); HUGE(2MB) -> 0x1fffff
   (HUGE unsupported -> **0x1f** assert); 512MB/256GB -> 0x1f if unsupported; DEFAULT/INVALID -> **0x1f**.
2. `attr.COMPR != NONE`: if PAGE_SIZE 4KB && !VIRTUAL && bSmallPageCompression: size = roundup(size + alignPad, comprPageSize);
   else hw = max(hw, comprPageSize - 1).
3. If `align != 0` and ((align > hw && align % (hw+1) == 0) || (align <= hw+1 && (hw+1) % align == 0)):
   if align <= hw+1: align = hw+1.  align -= 1 (now a mask).  size = roundup(size + alignPad, hw+1).
   Else: if `align != 0 && (flags & 0x100 ALIGNMENT_FORCE)` -> align = 0, **0x1f**.  Otherwise align = hw; size = roundup(size + alignPad, hw+1).
   Consequences: no power-of-two check on alignment; a non-multiple alignment is silently replaced by the page size unless ALIGNMENT_FORCE
   (then 0x1f). align 0 with HINT/FORCE flag falls to the else branch -> page-size alignment, no error. Size is ALWAYS rounded up to the page size (hw+1),
   never to the requested alignment.

#### 1.1.e `memmgrDeterminePageSize_IMPL` (gpu/mem_mgr/mem_mgr.c:1789)

addrSpace as in 1.1.b.4 using *pRetAttr. Precedence:
1. cache-only mode -> 4K.
2. !memmgrLargePageSupported(addrSpace) (never on Linux: FBMEM, VIRTUAL and SYSMEM all return true) -> BIG/HUGE requests return 0, else 4K.
3. by attr.PAGE_SIZE (+attr2.PAGE_SIZE_HUGE): 4KB -> 0x1000; BIG -> kgmmuGetMaxBigPageSize; HUGE+{DEFAULT,2MB} -> 0x200000 if kgmmuIsHugePageSupported else 0;
   HUGE+512MB / 256GB -> 0 unless supported (not on GV100);
   DEFAULT:
   - SYSMEM (`_memmgrPickDefaultSysmemPageSize`, mem_mgr.c:1712): if !(pMemoryManager->bSysmemPageSizeDefaultAllowLargePages && hClient != 0) -> osGetPageSize() = 0x1000;
     else largest of big/huge that fits and that the OS supports (body partly read; oracle shows 4K, i.e. the flag is false on this setup).
   - FBMEM / VIRTUAL (`_memmgrPickDefaultGpuPageSize`, :1750): `hugeSupported && size >= 0x200000` -> 0x200000;
     else if `format != 0 (PITCH) || size >= kgmmuGetMinBigPageSize() (= 0x8000) || hClient != 0 || attr2.SMMU_ON_GPU == ENABLE` -> maxBigPageSize;
     else 0x1000.
     For RM API clients hClient != 0, so every default-page-size client vidmem/virtual allocation below 2 MiB gets the BIG page (oracle: size 0x1000 -> attr 0x11000000).
     The "64 KiB from 0x8000 up, else 4 KiB" rule the parent measured is the hClient == 0 (RM-internal) leg of the same function.
4. Write-back: 0x1000 -> attr.PAGE_SIZE = 4KB; 0x10000/0x20000 -> BIG; 0x200000 -> attr.PAGE_SIZE = HUGE and attr2.PAGE_SIZE_HUGE = 2MB (0x100000).
   This is where attr 0x01800000 / attr2 0x100000 in the replies come from. `memSize` passed is the size BEFORE rounding in each caller.

#### 1.1.f `memmgrAllocHal_GM107` (mem_mgr_gm107.c:298): COMPR / ZCULL / DEPTH / FORMAT handling

Reads the REQUEST copies F.pageFormat->attr/attr2 for comprAttr, zcullAttr, format, cacheAttr; edits F.retAttr/retAttr2.
1. `!memmgrVerifyComprAttrs(type, format, comprAttr) || !memmgrVerifyDepthSurfaceAttrs(type, format) || attr.ZCULL == REQUIRED(1) || attr.ZCULL == SHARED(3)` -> **0x1f**.
   In the public tree both Verify* are the inline stub `_88bc07` (generated/g_mem_mgr_nvoc.h:2584,2600; body is `return NV_TRUE`).
   So publicly only ZCULL REQUIRED/SHARED fail; the GV100 HAL bodies of the two Verify* functions are not public (see 8). ZCULL ANY(2) passes and nothing is allocated; zcullCovg stays 0.
2. attr2.GPU_CACHEABLE == DEFAULT: retAttr2.GPU_CACHEABLE = (addrSpace == SYSMEM) ? NO(2 -> 0x8) : YES(1 -> 0x4).   <- attr2 bit 2 / bit 3 in replies.
3. retAttr.COMPR != NONE: bDisableCompbitBacking -> COMPR = NONE; else !memmgrComprSupported(addrSpace): REQUIRED -> **0x56**, other -> NONE.
   (memmgrComprSupported: FBMEM/VIRTUAL true when KernelGmmu exists; SYSMEM false unless unified memory.)
4. `memmgrChooseKind_HAL(pageFormat, COMPR, &kind)` fails -> **0x1f**. F.pageFormat->kind = kind.
5. kind not compressible -> retAttr.COMPR = NONE.
6. PAGE_SIZE == 4KB && COMPR != NONE && !bSmallPageCompression: REQUIRED -> **0x56**; else bComprWar (keep attr, allocate nothing).
7. F.hwResId = 0. COMPR != NONE && !SKIP_RESOURCE_ALLOC && !bComprWar && !VIRTUAL: kmemsysAllocComprResources_KERNEL(F, F.origSize, 1, &retAttr, retAttr2); fail -> status.
8. attr2.ZBC_SKIP_ZBCREFCOUNT == NO(0): kind is a ZBC kind && !VIRTUAL -> retAttr2.ZBC = PREFER_ZBC(2), and unless SKIP_RESOURCE_ALLOC zbcSurfaces++ (first one issues
   NV0080_CTRL_CMD_INTERNAL_MEMSYS_SET_ZBC_REFERENCED); else retAttr2.ZBC = PREFER_NO_ZBC(1).   <- attr2 bit 0 in every reply.
   ZBC_SKIP_ZBCREFCOUNT == YES: retAttr2 unchanged (assert that it is PREFER_NO_ZBC).
9. `F.format = kind` -> reply `format` = the chosen PTE kind (NOT the request value).
SKIP_RESOURCE_ALLOC (0x10000000) is not privileged and not rejected: it only suppresses steps 7 and the zbc counter ("align phase").
DEPTH / AA_SAMPLES / Z_TYPE / ZS_PACKING / FORMAT bits are only inputs to ChooseKind; they are returned unchanged in attr.

### 1.2 Reply derivation (success path, PMA)

Let ps = page size from 1.1.e computed on the (possibly PHYSICALITY-overridden) request with request size; hw = ps - 1.

| field | reply |
|----|----|
| owner, type, width, ctagOffset, hVASpace(=0), internalflags, tag, numaNode, rangeLo, rangeHi | unchanged |
| flags | `(req | 0x8000) & ~0x02000000`. Nothing else is touched on GV100 (PROTECTED is only forced when CC/APM is on) |
| height, pitch | unchanged (copied through F) |
| attr | req with: PHYSICALITY := CONTIGUOUS(2) or NONCONTIGUOUS(1) (actual result; DEFAULT first replaced by the device override); PAGE_SIZE := 4KB/BIG/HUGE by ps; LOCATION stays VIDMEM(0); COMPR := possibly NONE (1.1.f.3/5); all other bits preserved |
| attr2 | req with: ISO(0x40000) set for type 3/5/8; PAGE_SIZE_HUGE := 2MB (0x100000) iff ps == 2MB (otherwise the request bits are preserved); GPU_CACHEABLE := YES(0x4) if it was DEFAULT; ZBC := PREFER_NO_ZBC(1) or PREFER_ZBC(2) unless ZBC_SKIP_ZBCREFCOUNT |
| format | PTE kind chosen by memmgrChooseKind (GV100 body not public, see 8) |
| comprCovg | F.comprCovg: request value unless kmemsysAllocComprResources changes it |
| zcullCovg | 0 |
| size | pMemDesc->Size = F.adjustedSize = roundup(req.size, hw+1) (FIXED: minus alignPad) |
| alignment | step 1.1.d result + 1: `a = (HINT|FORCE) ? req.alignment : 0x1000`; valid multiple/divisor -> max(a, ps); else ps; then FORCE_ALIGN_HOST_PAGE LCM with 0x1000 |
| offset | memdescGetPhysAddr(AT_GPU, 0) = first PMA frame address (pageArray[0]), also for non-contiguous |
| limit | size - 1 |
| address | 0 (NULL), always |

Oracle cross-check (all consistent with the public code): {flags 0x1c101, attr 0x18000000, size 0x280000, align 0x200000} -> ps 2MB, attr 0x11800000,
attr2 0x100005, size 0x400000, alignment 0x200000. {flags 0, attr 0, size 0x1000} -> ps 64K (client), a = 0x1000 divides 0x10000 -> alignment 0x10000,
size 0x10000, attr 0x11000000 (so defaultVidmemPhysicalityOverride left DEFAULT and PMA contiguous succeeded), attr2 5, flags 0x8000.
{attr 0x08000000, flags 0x100, align 0x1000, size 0x300000} -> NONCONTIGUOUS kept: 0x09800000. {attr 0x18800000, size 0x10000} -> 4KB attr kept,
alignment 0x1000, size 0x10000 (already a multiple; PMA still allocates one 64K frame). {attr 0x19000000, size 0x200000} -> BIG, alignment 0x10000, attr2 5
(PAGE_SIZE_HUGE bits not set because ps != 2MB).

Buffer state at failure points (if the layer above copies out on failure): after check 5 the PHYSICALITY override is in attr; after P3.4 flags/address are
edited; after 1.1.a success attr.PHYSICALITY is the result; after 1.1.b.7 attr/attr2/format/comprCovg/zcullCovg are the HAL values and (1.1.b.11) alignment is set;
size/offset/limit are only written at the very end (limit at :858, size/offset at :1076), so they hold the request values on every failure before that.

### 1.3 State created / destruction

`memConstructCommon(pMemory, 0x40, A.flags, pMemDesc, A.owner, pHeap, A.attr, A.attr2, Pitch 0, A.type, A.tag, &hwResource)` (mem.c:331):
- Memory: categoryClassId 0x40, pMemDesc, Length = pMemDesc->Size, RefCount 1, HeapOwner = A.owner, pHeap, Attr, Attr2, Pitch 0, Type, Flags (final), tag,
  isMemDescOwner = true, bRpcAlloc = false, bConstructed = true, node keyed by hMemory inserted in pDevice->DevMemoryTable (btree; duplicate -> 0x19),
  dupListItem self-linked.
- pHwResource copy is made only if hwResource.hwResId != 0 (compression) - not for plain allocations.
- memdesc flags from attr2/flags: TURBO_CIPHER -> MEMDESC_FLAGS_ENCRYPTED; PROTECTION_USER READ_ONLY -> USER_READ_ONLY; PROTECTION_DEVICE READ_ONLY -> DEVICE_READ_ONLY;
  P2P_GPU_CACHEABLE YES -> GpuP2PCacheAttrib CACHED else UNCACHED (value 3 asserts then UNCACHED).
- `memmgrSetMemDescPageSize_HAL(pMemDesc, AT_GPU, dmaNvos32ToPageSizeAttr(attr, attr2))` fails -> status returned (body: Appendix A).
- attr2 bit 31 -> memRegisterWithGsp (no-op without GSP; not verified for GV100).
- pDevice == NULL (not possible for these classes) skips everything after the field copy.

Memory descriptor (vidmem, PMA): AddressSpace ADDR_FBMEM; Size = rounded size; contiguity = bContig; PTE array = one base address (contiguous, memdescDescribe)
or pageCount entries at PMA page granularity expanded by memdescFillPages; CPU cache attr NV_MEMORY_UNCACHED (memdescCreate argument; vidmem ignores COHERENCY bits);
GPU cache attr NV_MEMORY_CACHED unconditionally when RefCount == 1 (video_mem.c:896,912), regardless of attr2.GPU_CACHEABLE = NO; PTE kind = chosen kind; hwResId;
pHeap = global heap; pPmaAllocInfo = the PMA_ALLOC_INFO (page array, pageSize, pageCount, allocSize, bContig, refCount, flags); page size per SetMemDescPageSize;
flag MEMDESC_FLAGS_SKIP_RESOURCE_COMPUTE. `PRESERVE_CONTENT_ON_SUSPEND` is set only in the heap path; in the PMA path PERSISTENT_VIDMEM lives in the PMA frame attribute.
Then: static-BAR1 refcount increase (0x56 tolerated), GPU accounting peak update for non-kernel clients.

Dup (`vidmemCopyConstruct`, :457): static BAR1 refcount (0x56 ok); custom heap NONE -> `heapReference(pGpu, pSrcMemDesc->pHeap, pMemorySrc->HeapOwner, pSrcMemDesc)`;
then memCopyConstruct (mem.c:969) copies categoryClassId, Length, HeapOwner, pHeap, pMemDesc, Attr, Attr2, Pitch, Type, Flags, tag, pHwResource (refCount++),
isMemDescOwner = false, inserts into the destination device table, memdescAddRef, DupCount++, Allocated++ if nonzero, links after the source in the dup ring.
Checks there: both parents present (0x36), source ready (pMemDesc != NULL else 0x31), device-vs-subdevice parent kind must match (0x36), memCheckCopyPermissions.

Destruction (`vidmemDestruct_IMPL`, :1108), order:
1. CliUnregisterMemoryFromThirdPartyP2P.
2. memDestructCommon: (GSP unregister), clear subdevice notifier references to this handle, free pHwResource when its refCount hits 0 (memmgrFreeHwResources),
   btreeUnlink from DevMemoryTable, pMemDesc->DupCount--, pass isMemDescOwner to next in ring, unlink from ring, bConstructed = false; unmap kernel mapping if any.
3. kbusDecreaseStaticBar1Refcount.
4. custom heap NONE: `memmgrFree(pGpu, pMemoryManager, pMemDesc->pHeap, hClient, hParent, 0, HeapOwner, pMemDesc)` (see 5.3 for the PMA leg).
5. base memDestruct_IMPL then finds bConstructed false and does nothing more.

## 2. Class 0x3e NV01_MEMORY_SYSTEM (SystemMemory), `sysmemConstruct_IMPL` system_mem.c:144

### 2.1 Checks in order

| # | condition | status | source |
|----|----|----|----|
| 1 | P1 (parent must be a Device per the class table) | 0x33 / 0x1f | mem.c |
| 2 | client not RmClient | 0x23 | :169 |
| 3 | dup path: returns OK directly (scanout-carveout special case aside); memCopyConstruct already ran in P1 | - | :178 |
| 4 | P3 stdmemValidateParams (so `owner` must be valid although sysmem never uses it) | 0x1f / 0x39 / 0x1b | :193 |
| 5 | `attr.LOCATION == VIDMEM(0)` or `flags & 0x80000 (VIRTUAL)` | **0x1f** | :194 |
| 6 | krcTestAllowAlloc false (test hook) | 0x1a | :225 |
| 7 | bRetry = (attr.PAGE_SIZE == DEFAULT) && pMemoryManager->bSysmemPageSizeDefaultAllowLargePages | - | :234 |
| 8 | loop: `sysmemInitAllocRequest` = `_HMM` variant on a discrete GPU (2.1.a) fails | its status | :243 |
| 9 | pMemDesc NULL | 0x40 | :247 |
| 10 | `A.limit = pMemDesc->Size - 1` (written here, before the checks below) | - | :252 |
| 11 | memSetSysmemCacheAttrib (mutates attr2, see 2.2) then `memSetGpuCacheSnoop`: if bPlatformFullyCoherent and attr.GPU_CACHE_SNOOPABLE == INVALID(3) | **0x1f** (NOTE: plain return, the memdesc created in step 8 is not destroyed on this path in the public source) | :257, mem.c:1354 |
| 12 | attr2 bit 7 FIXED_NUMA_NODE_ID: unprotected-memory flag set -> 0x1f; `pGpu->cpuNumaNodeId != NO_NUMA_NODE && A.numaNode != pGpu->cpuNumaNodeId` -> **0x1f**; else memdescSetNumaNode(A.numaNode) | 0x1f | :293 |
| 13 | memmgrSetMemDescPageSize(AT_GPU, attr page size) fails (Appendix A: sysmem + HUGE requires hugepage support and a 2MB-aligned first PTE - but no pages exist yet, PTE[0] is whatever memdescCreate left) | 0x56 / 0x37 / 0x1f | :316 |
| 14 | `memdescAlloc` (memdescTagAlloc, :336) fails: with bRetry step the page size down (HUGE -> BIG -> 4KB via `_sysmemGetNextPageSize`; when already at the OS page size it returns 0 -> fail) and redo from step 8; otherwise fail | OS status (0x51 expected) | :336-357 |
| 15 | attr2 bit 16 NISO_DISPLAY: KernelDisplay / static info NULL -> 0x40; remapper range check | 0x40 / status | :368 |
| 16 | attr2.SMMU_ON_GPU == ENABLE(2) | **0x56** (assert) | :404 |
| 17 | (PAGE_SIZE BIG or HUGE) && PHYSICALITY NONCONTIGUOUS: supported on UNIX -> no failure | - | :407 |
| 18 | memConstructCommon(pMemory, 0x3e, **os02-style flags**, pMemDesc, heapOwner 0, pHeap NULL, attr, attr2, Pitch 0, **type 0**, tag, &hwResource) fails | its status | :445 |
| 19 | `A.type == 13 (NOTIFIER)`: memCreateKernelMapping(READ_WRITE, bClear false) fails | its status | :455 |

#### 2.1.a `sysmemInitAllocRequest_HMM` (:676) = memUtilsInitFBAllocInfo + memmgrAllocResources + sysmemAllocResources

memmgrAllocResources is 1.1.b verbatim with addrSpace = SYSMEM (or FBMEM if flags & PROTECTED: then LOCATION is rewritten to VIDMEM in retAttr while a sysmem
memdesc is still created - public-source oddity, not exercised). Relevant outcomes:
- `type > 17` -> **0x1f**. `size == 0` already rejected.
- LOCATION PCI or ANY -> retAttr.LOCATION = PCI(1). So request LOCATION ANY (0x06000000) is returned as PCI (0x02000000).
- page size (1.1.e): DEFAULT -> 0x1000 on this setup; explicit 4KB -> 0x1000; BIG -> maxBigPageSize; HUGE -> 2MB. Explicit BIG/HUGE are honoured for sysmem on Linux.
- alignment/size (1.1.d) exactly as vidmem: size rounded up to the page size; alignment = max(valid request alignment, page size); ALIGNMENT_FORCE with an incompatible value -> **0x1f**.
- memmgrAllocHal_GM107 (1.1.f): ZCULL REQUIRED/SHARED -> **0x1f**; GPU_CACHEABLE DEFAULT -> NO (0x8); COMPR != NONE: memmgrComprSupported(SYSMEM) is false -> REQUIRED -> **0x56**, ANY -> cleared to NONE;
  ZBC -> PREFER_NO_ZBC (0x1) unless the kind is a ZBC kind; format := chosen kind.
- FIXED: alignPad logic runs, then sysmemAllocResources rejects it.

`sysmemAllocResources` (:716), in order:
1. bContig = (attr.PHYSICALITY == CONTIGUOUS(2)). DEFAULT(0), NONCONTIGUOUS(1) and ALLOW_NONCONTIGUOUS(3) are all non-contiguous.
2. `flags & VIRTUAL_ONLY mask` (effective: 0x400 | 0x400000 | 0x04000000 | 0x20000000) -> **0x1f**.
3. attr2 bit 6 (32BIT_POINTER) -> **0x1f**.
4. `hVASpace != 0` -> **0x1f**.
5. `flags & 0x10 (FIXED_ADDRESS_ALLOCATE)` -> **0x1f**.
6. memUtilsAllocMemDesc: memdescCreate(size = F.adjustedSize, 0, bContig, ADDR_SYSMEM, NV_MEMORY_UNCACHED, SKIP_RESOURCE_COMPUTE); pHeap NULL; PTE kind = F.format; hwResId.
7. `A.attr = F.retAttr; A.attr2 = F.retAttr2`; attr.PHYSICALITY := CONTIGUOUS(2) if bContig else NONCONTIGUOUS(1); `A.offset = F.offset` (= ~0, overwritten with 0 at the end).
WPR1/WPR2 (0x40000000/0x80000000) only hit an NV_ASSERT (no failure in release). PROTECTED, EXTERNALLY_MANAGED is in the VIRTUAL_ONLY mask (-> 0x1f), KERNEL_PRIVILEGED (0x08000000 =
DEVICE_READ_ONLY alias), TURBO_CIPHER (allowed for sysmem: sets MEMDESC_FLAGS_ENCRYPTED), USE_BEGIN_END (ranges ignored), SKIP_RESOURCE_ALLOC: no check, no privilege requirement.

### 2.2 Reply derivation (success)

| field | reply |
|----|----|
| owner, type, width, height, pitch, rangeLo, rangeHi, ctagOffset, hVASpace, internalflags, tag, numaNode | unchanged |
| flags | `(req | 0x8000) & ~0x02000000` |
| attr | req with LOCATION := PCI(1); PHYSICALITY := CONTIGUOUS(2) iff request was CONTIGUOUS else NONCONTIGUOUS(1); PAGE_SIZE := 4KB(1)/BIG(2)/HUGE(3) per the chosen page size (after any retry step-down); COMPR := NONE; other bits (COHERENCY, DEPTH, FORMAT...) preserved |
| attr2 | req with ISO for type 3/5/8; GPU_CACHEABLE := NO(0x8) if DEFAULT (set in AllocHal and again in memSetSysmemCacheAttrib; YES stays YES); ZBC := PREFER_NO_ZBC(1) (unless ZBC_SKIP_ZBCREFCOUNT or a ZBC kind); PAGE_SIZE_HUGE := 2MB only when the page size is 2MB |
| format | chosen PTE kind |
| comprCovg | request value; zcullCovg 0 |
| size | pMemDesc->Size = roundup(req.size, pageSize) |
| alignment | max(valid req alignment or 0x1000, pageSize) (1.1.d) |
| offset | 0 |
| limit | size - 1 |
| address | 0 |

Oracle cross-check: {flags 0xc001, attr 0x3a000000, size 0x1000, type 13} -> attr: COHERENCY 1 kept (0x20000000), PHYSICALITY 3 -> 1 (0x08000000), LOCATION PCI (0x02000000),
PAGE_SIZE 4KB (0x00800000) = 0x2a800000; attr2 = 0x8 | 0x1 = 9; alignment 0x1000; limit 0xfff. attr 0x5a000000 (COHERENCY 2 WRITE_COMBINE) -> 0x4a800000. attr2 4 -> 5. All match.

### 2.3 State created / destruction

- memdesc: ADDR_SYSMEM; Size = rounded size; contiguity per 2.1.a.1; page array filled by memdescAlloc -> osAllocPages (oracle: nv_alloc_pages(page_count, 0x1000, contiguous, cache_type, zeroed 1, unencrypted 0, node -1));
  CPU cache attribute from attr.COHERENCY (memSetSysmemCacheAttrib, mem.c:1250): UNCACHED(0) -> NV_MEMORY_UNCACHED, CACHED(1) -> NV_MEMORY_CACHED, WRITE_COMBINE(2) -> NV_MEMORY_WRITECOMBINED,
  WRITE_THROUGH/WRITE_PROTECT/WRITE_BACK(3,4,5) -> NV_MEMORY_CACHED, 6/7 -> 0. (The numeric NV_MEMORY_* values are not in the listed files; the oracle's "cache_type 0 or 2" should be matched against them.)
  GPU cache attribute: CACHED iff attr2.GPU_CACHEABLE == YES after defaulting, else UNCACHED.
  Flags: MEMDESC_FLAGS_NON_IO_COHERENT = !memmgrIsMemoryIoCoherent(); GPU cache snoop from attr 9:8 (MAPPING -> defer to map, ON -> enable, OFF -> disable) when bPlatformFullyCoherent;
  KERNEL_MODE cleared for callers below KERNEL privilege; ENCRYPTED if TURBO_CIPHER; MEMORY_TYPE_DISPLAY_NISO if attr2 bit 16; SYSMEM_OWNED_BY_CLIENT always; numa node if FIXED_NUMA_NODE_ID;
  page size (AT_GPU) per 3.3; PTE kind; SKIP_RESOURCE_COMPUTE.
- Memory object: categoryClassId 0x3e; Length = Size; HeapOwner 0; pHeap NULL; Attr/Attr2 final; **Type = 0 (NOT the request type)**; tag = req.tag;
  **Flags = NVOS02 word**: LOCATION_PCI (0) | MAPPING_NO_MAP (1 << 30 = 0x40000000) | (attr.COHERENCY << 12), i.e. `0x40000000 | (coherency << 12)` - not the NVOS32 flags.
- type 13 NOTIFIER: a kernel mapping of the whole object (memdescMap, read-write, not cleared by this call) is created and recorded in KernelVAddr/KernelMapPriv and in the memdesc.
- Dup: memCopyConstruct only (shares the memdesc; DupCount++, RefCount++, Allocated++).
- Destruction: `sysmemDestruct_IMPL` (:829) only does work for carveout or when `DupCount <= 1 && pHwResource && hwResId != 0` (sysmem scrubber). Then base `memDestruct_IMPL` (mem.c:153):
  if bConstructed: memDestructCommon (unlink from device table, DupCount--, ring unlink, unmap kernel mapping) then `memdescFree(pMemDesc)` then `memdescDestroy(pMemDesc)`
  (reference counted: pages go back to the OS when the last duplicate releases; no scrub on free in the public source for the plain case).

## 3. Class 0x50a0 NV50_MEMORY_VIRTUAL (VirtualMemory), `virtmemConstruct_IMPL` virtual_mem.c:292

### 3.1 Checks in order

| # | condition | status | source |
|----|----|----|----|
| 1 | P1; parent must be a Device (class table) | 0x33 / 0x1f | mem.c |
| 2 | client not RmClient | 0x23 | :326 |
| 3 | dup path: `_virtmemCopyConstruct` (3.3) | - | :329 |
| 4 | init: hVASpace = RM_INVALID_VASPACE_HANDLE, bAllowUnicastMapping = bReserveVaOnAlloc = bFlaVAS = false, pDmaMappingList = NULL | - | :344 |
| 5 | external class is NV01_MEMORY_VIRTUAL (0x70): return OK here (not 0x50a0) | - | :351 |
| 6 | P3 stdmemValidateParams. Side effects that matter here: flags bit 0x02000000 (MAXIMIZE_ADDRESS_SPACE) is always cleared; SPARSE clears LAZY | 0x1f / 0x39 / 0x1b | :354 |
| 7 | `!(flags & 0x80000 VIRTUAL)` | **0x1f** | :355 |
| 8 | If PMA initialised && !(flags & 0x400 LAZY) && !(flags & 0x400000 EXTERNALLY_MANAGED): `deviceGetByHandle(hParent)` fails -> status; `_virtmemQueryVirtAllocParams` (3.1.a) fails -> status; `vaspaceReserveMempool(pVAS, pGpu, pDevice, size, pageSizeLockMask, NONE)` fails -> status. (Page-table memory pool pre-reservation; skipped entirely for LAZY, which the workload sets.) | status | :382-415 |
| 9 | krcTestAllowAlloc false | 0x1a | :444 |
| 10 | `vaspaceGetByHandleOrDeviceDefault(pClient, hParent, A.hVASpace, &pVAS)` (3.1.b) | **0x33 / 0x40 / lookup status** | :450 |
| 11 | bFlaVAS, bOptimizePageTableMempoolUsage from the VAS flags; bRpcAlloc false on bare metal | - | :454 |
| 12 | alloc of FB_ALLOC_INFO fails | 0x51 | :484 |
| 13 | memUtilsInitFBAllocInfo + `memmgrAllocResources` (1.1.b with addrSpace VIRTUAL) | 0x1f / 0x40 / 0x56 | :498 |
| 14 | `virtmemAllocResources` (3.1.c) | 0x1b / 0x1f / **0x1a** / status | :502 |
| 15 | memConstructCommon(pMemory, 0x50a0, A.flags, pMemDesc, A.owner, NULL, A.attr, A.attr2, 0, A.type, NVOS32_MEM_TAG_NONE(0), NULL) | status | :583 |
| 16 | `A.hVASpace != 0`: clientGetResourceRef(hVASpace) fails -> status; else refAddDependant(VAS ref, this) so freeing the VA space frees this object first | status | :592 |

Failure after step 14 succeeded: memDestructCommon if constructed, then `memmgrFree(pGpu, pMemoryManager, NULL, hClient, hParent, A.hVASpace, A.owner, pMemDesc)` -> vaspaceFree(offset) + memdescDestroy.

#### 3.1.a `_virtmemQueryVirtAllocParams` (:69) (only when not LAZY / not EXTERNALLY_MANAGED)
size = A.size, align = A.alignment; pageSizeLockMask = stdmemQueryPageSize(A) (the single page size from 1.1.e; 0 -> **0x40**);
vaspaceGetByHandleOrDeviceDefault (asserting; same statuses as 3.1.b); vaspaceApplyDefaultAlignment (3.1.d) with an FB_ALLOC_INFO whose `retAttr` is ZERO
(only pageFormat attr/attr2/flags are filled), so for DEFAULT page size the mask here is {4K, big} and never includes 2MB.

#### 3.1.b hVASpace lookup, `vaspaceGetByHandleOrDeviceDefault_IMPL` (vaspace.c:183)
1. hVASpace == 0: hParent == 0 -> 0x33. Device = deviceGetByHandle(hParent) else subdeviceGetByHandle(hParent)->pDevice (both fail -> that status).
   `pDevice->vaMode == NV_DEVICE_ALLOCATION_VAMODE_MULTIPLE_VASPACES (2)` -> **0x40 INVALID_STATE** (oracle-confirmed). Else deviceGetDefaultVASpace(pDevice) (its status on failure).
2. hVASpace != 0: `serverutilGetResourceRefWithType(hClient, hVASpace, classId(VaSpaceApi))` fails -> its status (handle absent or not a VaSpaceApi; exact code not in the listed files:
   expect 0x57 OBJECT_NOT_FOUND / 0x33 - verify with the oracle). Device = parent of the VA-space object (NOT hParent of the memory object: public source does not check that the
   VA space belongs to the same device as the memory's parent). `pDevice->vaMode == SINGLE_VASPACE (1)` -> **0x40**. pVAS = pVaSpaceApi->pVASpace.
   NV_MEMORY_VIRTUAL_SYSMEM_DYNAMIC_HVASPACE is not special-cased in this constructor.

#### 3.1.c `virtmemAllocResources` (:720)
1. memUtilsAllocMemDesc: memdescCreate(F.adjustedSize, 0, contiguous TRUE, ADDR_VIRTUAL, UNCACHED, SKIP_RESOURCE_COMPUTE); pHeap NULL; PTE kind = F.format.
2. `flags & 0x08000000 (ALLOCATE_KERNEL_PRIVILEGED)`: privLevel (TLS call context, else cached client privilege) >= KERNEL -> F.bIsKernelAlloc = true; else **0x1b INSUFFICIENT_PERMISSIONS**.
3. FIXED (0x10): F.offset = A.offset - F.alignPad (alignPad = A.offset % (F.align+1) from 1.1.b.9, where F.align+1 is the 1.1.d alignment).
4. bare metal branch: align = F.align + 1; F.internalflags = CLIENTALLOC.
   - pVAS lookup again (3.1.b) -> status.
   - OBJGVASPACE with VASPACE_FLAGS_REQUIRE_FIXED_OFFSET and !(flags & FIXED) -> **0x1f**.
   - `vaspaceFillAllocParams` (vaspace.c:52; 3.1.e). On failure the code only logs (+ DBG_BREAKPOINT), SKIPS vaspaceAlloc, runs steps 5-6 and ends with the literal
     `return NV_OK` (:933): the failure status is dropped. The closed pseudocode (`_nv060583rm`) does exactly the same (else-branch logs, falls into the tail, returns 0).
     Result of e.g. a range smaller than the size: constructor continues with an ADDR_VIRTUAL memdesc that was never described (address 0, size = F.adjustedSize);
     the constructor then reports offset = memdescGetPhysAddr() of that undescribed memdesc (value not derivable from source; probe with the oracle). See 8 (D6).
   - `vaspaceAlloc(pVAS, F.size, align, A.rangeLo, A.rangeHi, pageSizeLockMask, flags, &F.offset)` (gvaspaceAlloc, section 6) fails with ANY status -> **0x1a INSUFFICIENT_RESOURCES**.
   - memdescSetPageSize(AT_GPU_VA, largest page size in pageSizeLockMask); memdescDescribe(ADDR_VIRTUAL, F.offset, F.size); F.align = align - 1; `A.alignment = align`.
5. request attr.PAGE_SIZE == DEFAULT -> F.retAttr.PAGE_SIZE := DEFAULT (0).   <- why the reply attr has no page-size bits while attr2 keeps PAGE_SIZE_HUGE_2MB.
6. `A.attr = F.retAttr; A.attr2 = F.retAttr2`; attr.PHYSICALITY := CONTIGUOUS(2) (memdesc is contiguous); `A.offset = F.offset`.
Failure path: memmgrFreeHwResources; memdescDestroy.

#### 3.1.d `gvaspaceApplyDefaultAlignment_IMPL` (gpu_vaspace.c:1835)
bigPageSize = pGVAS->bigPageSize (64K here), compPageSize = pGVAS->compPageSize. By REQUEST page-size attr (pageFormat->attr/attr2):
- 4KB: mask |= 4K, max = 4K. - BIG: mask |= big, max = big. - HUGE(2MB): mask |= 2M, max = 2M (unsupported -> 0x56). - 512MB/256GB: 0x56 on GV100. - INVALID -> 0x1f.
- DEFAULT: mask |= 4K | big, max = big; and if `retAttr.PAGE_SIZE == HUGE` (set by memmgrDeterminePageSize when size >= 2MB): mask |= 2M, max = 2M.
Then `*pPageSizeLockMask |= mask`; `size = ALIGN_UP(size, max)`; if !(flags & 0x100 ALIGNMENT_FORCE): `align = max(align, max(max, compPageSize))`;
EXTERNALLY_MANAGED: align = max(align, extManagedAlign), size = ALIGN_UP(size, extManagedAlign).
(With ALIGNMENT_FORCE the incoming align - already >= page size from 1.1.d - is used untouched.)

#### 3.1.e `vaspaceFillAllocParams_IMPL` (vaspace.c:52)
1. 3.1.d. 2. bClientAllocation = internalflags & CLIENTALLOC (true).
3. FIXED: `rangeLo = F.offset; rangeHi = F.offset + size - 1` (size after 3.1.d rounding).
   else if !(flags & USE_BEGIN_END): rangeLo = pVAS->vasStart; rangeHi = pVAS->vasLimit; if pDma->bDmaRestrictVaRange && !FLA: rangeHi = min(rangeHi, 2^40 - 1).
   else (USE_BEGIN_END): caller's rangeLo/rangeHi kept.
4. attr2 bit 6 (32BIT_POINTER): rangeHi = min(rangeHi, 2^32 - 1).
   else if pDma->bDmaEnforce32BitPointer && !FIXED && !USE_BEGIN_END && (rangeHi - rangeLo + 1 - size) > 2^32 && !FLA: `rangeLo = max(rangeLo, 2^32)`.
   (This is the 4 GiB rule: non-fixed client allocations in a large space are kept ABOVE 4 GiB so that the low 4 GiB stays free for 32-bit-pointer allocations.
   Oracle: non-fixed request -> rangeLo 0x100000000.)
5. `(rangeHi - rangeLo + 1) < size` -> **0x1a** (assert) - but see the doubt in 3.1.c.4 about how that status propagates.
6. flags: bReverse = flags & 0x4 (FORCE_MEM_GROWS_DOWN); bPreferSysmemPageTables = 0x20000000; bExternallyManaged = 0x400000; bLazy = 0x400; bSparse = 0x04000000;
   bPrivileged = F.bIsKernelAlloc. `bFixedAddressAllocate` is NOT set here (only BAR code sets it), so a fixed request is implemented purely as the one-slot range of step 3.
rangeLo/rangeHi are written THROUGH to A.rangeLo / A.rangeHi (pointers into the user params) -> they are reply fields.

### 3.2 Reply derivation (success)

ps = page size by 1.1.e with addrSpace VIRTUAL (DEFAULT: 2MB if size >= 2MB else 64K for clients; explicit attr honoured).

| field | reply |
|----|----|
| owner, type, width, height, pitch, ctagOffset, hVASpace, internalflags, tag, numaNode | unchanged |
| flags | `(req | 0x8000) & ~0x02000000`, and `& ~0x400` if SPARSE |
| attr | req with LOCATION := ANY(3) (0x06000000); PHYSICALITY := CONTIGUOUS (0x10000000); PAGE_SIZE := 0 if the request had DEFAULT, else the request value; COMPR as 1.1.f |
| attr2 | req with ISO for type 3/5/8; PAGE_SIZE_HUGE := 2MB (0x100000) iff ps == 2MB; GPU_CACHEABLE := YES (0x4) if DEFAULT (AllocHal: addrSpace != SYSMEM); ZBC := PREFER_NO_ZBC (0x1) (the ZBC branch is skipped for VIRTUAL) |
| format | chosen kind; comprCovg request; zcullCovg 0 |
| rangeLo, rangeHi | 3.1.e result (FIXED: offset-alignPad .. +size-1; else VA-space start/limit with the 4 GiB adjustment; USE_BEGIN_END: unchanged) |
| size | pMemDesc->Size = F.size after 1.1.d rounding (to ps) and 3.1.d rounding (to max page size / extManagedAlign) |
| alignment | 3.1.d result: max(1.1.d alignment, max page size, compPageSize) (or just the 1.1.d value with ALIGNMENT_FORCE) |
| offset | allocated VA (memdescGetPhysAddr of the virtual memdesc) |
| limit | size - 1 |
| address | 0 |

Oracle cross-check: {flags 0x8c415, size 0xfb000000, offset 0x5000000} -> ps 2MB, attr 0x16000000, attr2 0x100005, rangeLo 0x5000000, rangeHi 0x5000000 + 0xfb000000 - 1 = 0xffffffff,
alignment 0x200000, limit 0xfaffffff. NOTE: rangeHi 0xffffffff here is simply offset + size - 1 of the fixed request, not a 4 GiB clamp. Second identical request: eheapAlloc finds no free
block covering the range -> gvaspaceAlloc 0x51 -> converted to 0x1a. Non-fixed 0x8c405: rangeLo = max(vasStart, 2^32) = 0x100000000, rangeHi = vasLimit 0x1ffffffffffff, grows down (bit 0x4):
offset = floor((rangeHi - size + 1) / align) * align = 0x1ffffff000000 for size 0x1000000. Fixed 0x100000000 / 0x1000000 -> 0x100000000..0x100ffffff.

Buffer state on failure: flags (P3.4) always edited; after memmgrAllocResources attr/attr2/format/comprCovg/zcullCovg/alignment are edited; rangeLo/rangeHi are edited by
vaspaceFillAllocParams BEFORE vaspaceAlloc, so a 0x1a collision leaves rangeLo/rangeHi (and alignment from 1.1.b only) rewritten; size/offset/limit not yet written.

### 3.3 State created / destruction

- memdesc: ADDR_VIRTUAL; base = VA; Size; contiguous; page size AT_GPU_VA = largest locked page size; GPU cache attr = CACHED iff attr2.GPU_CACHEABLE == YES (after the HAL default: YES) -
  set at :603 after construction; PTE kind; memmgrSetMemDescPageSize is a no-op for ADDR_VIRTUAL.
- Memory: categoryClassId 0x50a0, HeapOwner = req.owner (must be nonzero: asserted at destruct), pHeap NULL, Type = req.type, Flags = final flags, **tag = 0** (request tag dropped), no hwResource.
- VirtualMemory: hVASpace = req.hVASpace; bReserveVaOnAlloc = true; bFlaVAS; bOptimizePageTableMempoolUsage; pDmaMappingList = NULL (later mappings are tracked there).
- VA heap block (GVAS_BLOCK): flags (lazy/sparse/externally managed/privileged/reverse...), pageSizeLockMask, management = PDES_ONLY if EXTERNALLY_MANAGED; refCount 1.
  Not lazy & not externally managed & mask != 0: page-table entries are reserved for every page size in the mask (mmuWalkReserveEntries); SPARSE (or BAR1): mmuWalkSparsify + TLB invalidate.
  LAZY: no page tables touched.
- Dup (`_virtmemCopyConstruct`, :158): FLA and SYSMEM_DYNAMIC cases aside, the source VAS (src client, src device, src hVASpace) must equal the DESTINATION device's default VAS
  (vaspaceGetByHandleOrDeviceDefault(dstClient, dstDevice, 0)) else **0x26 INVALID_DEVICE**; lookups failing return their status (so a dup into a device in VA mode 2 fails 0x40).
  dst hVASpace = 0; copies bAllowUnicastMapping/bReserveVaOnAlloc/bFlaVAS; if bReserveVaOnAlloc: vaspaceIncAllocRefCnt(pVASSrc, vaddr) (eheap block refCount++).
- Destruction (`virtmemDestruct_IMPL`, :653): if !bConstructed return; memDestructCommon; then `memmgrFree(pGpu, pMemoryManager, NULL, hClient, hParent, hVASpace, HeapOwner, pMemDesc)`:
  ADDR_VIRTUAL leg (mem_mgr.c:2263): vaspaceGetByHandleOrDeviceDefault(client, hParent, hVASpace) -> `vaspaceFree(pVAS, VA)` -> memdescDestroy.
  gvaspaceFree (gpu_vaspace.c:1721): eheapGetBlock(VA) NULL -> 0x1f; block refCount > 1 -> refCount-- only; else unmap every mapping still in the block's map tree
  (gvaspaceUnmap), release unreserved PTEs for each locked page size, flush + TLB invalidate (PTE_DOWNGRADE), eheapFree(block begin).

## 4. Class 0x71 NV01_MEMORY_SYSTEM_OS_DESCRIPTOR through NV_ESC_RM_ALLOC_MEMORY

Path: `RmIoctl` (arch/nvalloc/unix/src/escape.c:320) -> `RmAllocOsDescriptor` (:211) -> `RmCreateOsDescriptor` (:134) -> `Nv04VidHeapControlWithSecInfo`
-> `RmDeprecatedVidHeapControl` / `_nvos32FunctionAllocOsDesc` (interface/deprecated/rmapi_deprecated_vidheapctrl.c:551) -> RmAlloc(class 0x71) -> `osdescConstruct_IMPL` (os_desc_mem.c:41)
-> `osCreateMemFromOsDescriptor` (arch/nvalloc/unix/src/osmemdesc.c:58).

Ioctl payload `nv_ioctl_nvos02_parameters_with_fd` = NVOS02_PARAMETERS + int fd. NVOS02_PARAMETERS (nvos.h:281): hRoot @0x00, hObjectParent @0x04, hObjectNew @0x08, hClass @0x0c,
flags @0x10, (pad @0x14), pMemory @0x18 (NvP64), limit @0x20 (NvU64), status @0x28, (pad @0x2c) = 0x30 bytes; fd @0x30; total 0x38 (computed from the declaration, not from a sizeof in the source).

NVOS02_FLAGS fields: PHYSICALITY 7:4 (0 CONTIGUOUS, 1 NONCONTIGUOUS); LOCATION 11:8 (0 PCI, 2 VIDMEM); COHERENCY 15:12 (0 UNCACHED, 1 CACHED, 2 WC, 3 WT, 4 WP, 5 WB);
ALLOC 17:16 (1 NONE); GPU_CACHEABLE 18; KERNEL_MAPPING 19; ALLOC_NISO_DISPLAY 20; ALLOC_USER_READ_ONLY 21; ALLOC_DEVICE_READ_ONLY 22; PEER_MAP_OVERRIDE 23;
ALLOC_TYPE_SYNCPOINT 24; MEMORY_PROTECTION 26:25 (1 PROTECTED, 2 UNPROTECTED); REGISTER_MEMDESC_TO_PHYS_RM 27; MAPPING 31:30 (0 DEFAULT, 1 NO_MAP, 2 NEVER_MAP).

### 4.1 Checks in order

| # | condition | status | where it is reported | source |
|----|----|----|----|----|
| 1 | ioctl size != sizeof(nv_ioctl_nvos02_parameters_with_fd) | 0x1f | RmIoctl return value (params.status untouched) | escape.c:325 |
| 2 | fd is the control device (`nv->flags & NV_FLAG_CONTROL`) | 0x1f | RmIoctl return value | :334 |
| 3 | hClass != 0x71 -> legacy `Nv01AllocMemoryWithSecInfo` path (NOT covered here; that is how 0x3e can also be reached with NVOS02 flags) | - | - | :338 |
| 4 | `flags.LOCATION != PCI(0)` or `flags.MAPPING != NO_MAP(1)` | **0x29 INVALID_FLAGS** | params.status | :217 |
| 5 | COHERENCY: CACHED(1) or WRITE_BACK(5) -> attr.COHERENCY = WRITE_BACK(5); UNCACHED(0) -> UNCACHED; anything else | **0x29** | params.status | :226-236 |
| 6 | PHYSICALITY CONTIGUOUS(0) -> attr.PHYSICALITY = CONTIGUOUS(2); else NONCONTIGUOUS(1). GPU_CACHEABLE YES -> attr2.GPU_CACHEABLE = YES(1) else NO(2). MEMORY_PROTECTION UNPROTECTED -> attr2.MEMORY_PROTECTION = UNPROTECTED | - | | :238-249 |
| 7 | NVOS32_PARAMETERS allocation fails | 0x51 | params.status | :251 |
| 8 | build NVOS32 AllocOsDesc request: hRoot, hObjectParent, function = ALLOC_OS_DESCRIPTOR, hMemory = hObjectNew, `flags = 0xc000` (MEMORY_HANDLE_PROVIDED | MAP_NOT_REQUIRED), attr = LOCATION_PCI (0x02000000) | COHERENCY | PHYSICALITY, attr2 = GPU_CACHEABLE | (ALLOC_USER_READ_ONLY -> PROTECTION_USER_READ_ONLY 0x400000) | (ALLOC_DEVICE_READ_ONLY or ALLOC_USER_READ_ONLY -> PROTECTION_DEVICE_READ_ONLY 0x800000) | MEMORY_PROTECTION, descriptor = pMemory, limit = limit, descriptorType = VIRTUAL_ADDRESS(0), type = 0, tag = 0 | - | | :259-280 |
| 9 | `pMemory & (os_page_size - 1) != 0` (descriptor not page aligned) | **0x56 NOT_SUPPORTED** | params.status | :145 |
| 10 | `limit + 1 == 0` | **0x2e INVALID_LIMIT** | params.status | :152 |
| 11 | pageCount = 1 + limit / os_page_size (i.e. 1 + ((limit+1) - 1)/4096); writable = (attr2.PROTECTION_USER == READ_WRITE); `os_lock_user_pages(pMemory, pageCount, &pPageArray, WRITE = writable)`: OK -> descriptor = page array, descriptorType = OS_PAGE_ARRAY(1). Returns 0x1e INVALID_ADDRESS -> `os_lookup_user_io_memory(pMemory, pageCount, &pPteArray)`: OK -> descriptor = pte array, descriptorType = OS_IO_MEMORY(2). Any other / remaining failure | that status | params.status | :161-180 |
| 12 | RmDeprecatedVidHeapControl: ivcHeapNumber > DONT_ALLOCATE (0 here) -> 0x56; then RmAlloc(hRoot, hObjectParent, &hMemory, 0x71, NV_OS_DESC_MEMORY_ALLOCATION_PARAMS) with secInfo.paramLocation = KERNEL (deprecated_context.c:192), privLevel = caller's (USER or USER_ROOT) | resource-server statuses | params.status | vidheapctrl.c:86,574 |
| 13 | osdescConstruct: dup -> OK | - | | os_desc_mem.c:67 |
| 14 | attr2.PROTECTION_USER READ_ONLY or flags & 0x04000000 (USER_READ_ONLY): attr2.PROTECTION_DEVICE := READ_ONLY, flags |= 0x08000000 (mutation) | - | | :78 |
| 15 | `RmDeprecatedConvertOs32ToOs02Flags(attr, attr2, flags)` (4.1.a) fails | 0x29 | | :93 |
| 16 | descriptorType == OS_PHYS_ADDR(3) && privLevel < KERNEL | 0x56 (not reachable from the escape) | | :100 |
| 17 | descriptorType == OS_PAGE_ARRAY(1) && paramLocation != KERNEL | 0x56 (not hit through the escape; hit if a user passes type 1 directly through NV_ESC_RM_ALLOC with class 0x71) | | :112 |
| 18 | descriptorType == OS_IO_MEMORY(2): os02.MAPPING := NEVER_MAP, os02.PEER_MAP_OVERRIDE := REQUIRED. type == 17 SYNCPOINT: os02.ALLOC_TYPE_SYNCPOINT := APERTURE | - | | :118-139 |
| 19 | `osCreateMemFromOsDescriptor` (4.1.b) | see below | | :145 |
| 20 | page array / io memory: `pUserParams->descriptor = NULL` (so the page array is not unlocked twice by the escape on later failure - see 4.3) | - | | :155 |
| 21 | memdesc non-contiguous (AT_PA): os02.PHYSICALITY := NONCONTIGUOUS, attr.PHYSICALITY := NONCONTIGUOUS | - | | :162 |
| 22 | pMemoryManager->bAllowSysmemHugePages && pMemDesc->bForceHugePages: attr.PAGE_SIZE := HUGE, attr2.PAGE_SIZE_HUGE := DEFAULT | - | | :174 |
| 23 | memSetGpuCacheSnoop(attr) (attr 9:8 is 0 from the escape -> OK) | 0x1f | then memdescFree+Destroy | :180 |
| 24 | memConstructCommon(pMemory, 0x71, flags (0xc000 [| 0x08000000]), pMemDesc, heapOwner 0, NULL, attr, attr2, 0, type 0, tag, NULL) | status | | :183 |
| 25 | refAddMapping(pResourceRef, dummy, parent ref, &pCpuMapping) fails; CliUpdateMemoryMappingInfo(pCpuMapping, bKernel = privLevel >= KERNEL, pLinearAddress = descriptor (NULL after step 20), NULL, limit+1, flags = NVOS33 OS_DESCRIPTOR_ENABLE) fails | status | | :193-203 |
| 26 | attr.COMPR != NONE (never from the escape): !bUseRawModeComptaglineAllocation -> 0x56 ... | 0x56 | | :233 |
| 27 | `memmgrChooseKind_HAL(pageFormat{flags, type, attr, attr2}, COMPR, &kind)` fails | status | | :257 |
| 28 | `!memmgrIsKind_HAL(FB_IS_KIND_SUPPORTED, kind)` -> `goto failure` with status still NV_OK: public source frees the memdesc and returns **0 (success)** with a destroyed memdesc. See 8 (D8). | (0) | | :262 |
| 29 | memdescSetPteKind(kind); return OK | | | :270 |

Failure exits from step 23 on: `memdescFree(pMemDesc); memdescDestroy(pMemDesc)` (which runs the registered destroy callback -> unregister/unlock user pages).
Escape after the call: `params.status = status`; if status != OK and the (copied) AllocOsDesc.descriptor is still non-NULL and type is OS_PAGE_ARRAY -> `os_unlock_user_pages(pageCount, pPageArray, flags)`;
pPteArray is always freed. Only `status` is written back into NVOS02_PARAMETERS (hObjectNew/pMemory/limit/flags unchanged).

#### 4.1.a `RmDeprecatedConvertOs32ToOs02Flags` (interface/deprecated/rmapi_deprecated_utils.c:179)
attr.PHYSICALITY: DEFAULT/CONTIGUOUS -> os02 CONTIGUOUS(0); NONCONTIGUOUS -> 1; ALLOW_NONCONTIGUOUS(3) -> **0x29**. attr.LOCATION: PCI/ANY -> PCI; VIDMEM -> VIDMEM(2); value 2 -> **0x29**.
attr.COHERENCY 0..5 copied 1:1; 6,7 -> **0x29**. attr2.GPU_CACHEABLE YES -> YES; DEFAULT/NO -> NO; 3 -> **0x29**. attr2 bit 31 -> REGISTER_MEMDESC_TO_PHYS_RM.
MAPPING := NO_MAP; flags & 0x02000000 -> KERNEL_MAPPING_MAP; flags & 0x04000000 or attr2.PROTECTION_USER RO -> ALLOC_USER_READ_ONLY; flags & 0x08000000 or attr2.PROTECTION_DEVICE RO -> ALLOC_DEVICE_READ_ONLY;
attr2 bit 16 -> ALLOC_NISO_DISPLAY; attr2.MEMORY_PROTECTION PROTECTED/UNPROTECTED copied. All switches are evaluated; the last failing one decides; output written only on success.

#### 4.1.b `osCreateMemFromOsDescriptor` (osmemdesc.c:58)
1. `descriptor == NULL || *pLimit == 0 || client lookup NULL` -> **0x3a INVALID_PARAM_STRUCT**. NOTE: `limit == 0` (a 1-byte object) is rejected here, after the pages were locked.
2. NV_RM_PAGE_SIZE != os_page_size (non-aarch64) -> 0x56.
3. client cached privilege >= KERNEL and type not in {PHYS_ADDR, FILE_HANDLE, DMA_BUF_PTR, SGT_PTR} -> 0x56 (kernel clients may not use page-array / io-memory).
4. client < KERNEL and type in {DMA_BUF_PTR, SGT_PTR} -> 0x56.
5. by type: VIRTUAL_ADDRESS(0) -> **0x56**; OS_PHYS_ADDR(3) needs KERNEL; OS_IO_MEMORY(2) -> 4.1.c; OS_PAGE_ARRAY(1) -> 4.1.d; FILE_HANDLE(4); DMA_BUF(5); SGT(6); other (incl. 7) -> **0x1f**.

4.1.d page array (`osCreateOsDescriptorFromPageArray`, :306):
- `(os02.COHERENCY not in {CACHED, WRITE_BACK}) || os02.PHYSICALITY == CONTIGUOUS` -> **0x29**. Through the escape: NVOS02 UNCACHED + user RAM -> 0x29; NVOS02 CONTIGUOUS + user RAM -> 0x29.
- osCreateMemdescFromPages(size = limit + 1, flags, NV_MEMORY_CACHED): size = ALIGN_UP(size, os_page_size); memdescCreate(size, 0, NONCONTIGUOUS, ADDR_SYSMEM, CACHED,
  flags {DISPLAY_NISO, ALLOC_IN_UNPROTECTED_MEMORY, USER_READ_ONLY+DEVICE_READ_ONLY, DEVICE_READ_ONLY} from os02); `nv_register_user_pages(nv, osPageCount, pteArray, NULL, &priv, bUnprotected)` fails -> status;
  GPU cache attr = CACHED iff os02.GPU_CACHEABLE; address NULL; KERNEL_MODE false; EXT_PAGE_ARRAY_MEM true; first PTE not page aligned -> 0x1f; memdescSetAllocSizeFields(size, 4K); memData = priv;
  `memdescMapIommu(pMemDesc, pGpu->busInfo.iovaspaceId)` fails -> unregister + destroy, status.
- destroy callback = osDestroyOsDescriptorPageArray.

4.1.c io memory (`osCreateOsDescriptorFromIoMemory`, :425):
- `os02.COHERENCY != UNCACHED || os02.PHYSICALITY != CONTIGUOUS` -> **0x29**. Through the escape: user IO mapping needs NVOS02 UNCACHED + CONTIGUOUS.
- PEER_MAP_OVERRIDE REQUIRED (always, step 18): `!pKernelBif->peerMappingOverride && !osIsAdministrator()` -> **0x1b**.
- range [base, base + limit] overlaps any attached GPU's BAR0 / FB BAR / instance BAR -> **0x1e INVALID_ADDRESS**.
- memdescCreate(ALIGN_UP(limit+1, page), 0, CONTIGUOUS, ADDR_SYSMEM, UNCACHED, NONE); GPU cache attr from os02; KERNEL_MODE false; PEER_IO_MEM true; PTE[0] = base (must be page aligned else 0x1f);
  MAPPING != NEVER_MAP -> nv_register_peer_io_mem (never through this path, step 18 forces NEVER_MAP); memdescMapIommu; destroy callback osDestroyOsDescriptorFromIoMemory.

### 4.2 Reply derivation

Through the escape the only reply field is `NVOS02_PARAMETERS.status` (offset 0x28). Internal NV_OS_DESC_MEMORY_ALLOCATION_PARAMS (32 bytes: type @0, flags @4, attr @8, attr2 @0xc,
descriptor @0x10, limit @0x18, descriptorType @0x20, tag @0x24 -> 0x28 total) is mutated (flags/attr/attr2/descriptor) but only `descriptor` is copied back into the kernel-side NVOS32 copy.

### 4.3 State created / destruction

- memdesc: ADDR_SYSMEM; Size = ALIGN_UP(limit + 1, 4K); page array = pinned user pages (non-contiguous) or one contiguous IO base; CPU cache attr CACHED (pages) / UNCACHED (io);
  GPU cache attr per GPU_CACHEABLE (escape default NO); flags EXT_PAGE_ARRAY_MEM or PEER_IO_MEM, KERNEL_MODE off, read-only flags; IOMMU-mapped for the GPU; PTE kind = chosen kind;
  page size (AT_GPU) set by memConstructCommon from attr (DEFAULT -> `_memmgrGetOptimalSysmemPageSize`: 4K unless contiguous and 2M/big aligned).
- Memory: categoryClassId 0x71; Length = Size; HeapOwner 0; pHeap NULL; Type 0; Flags = NVOS32 flags (0xc000, plus 0x08000000 if user-read-only); tag 0; Attr = 0x02000000 | COHERENCY<<29 | PHYSICALITY
  (NONCONTIGUOUS forced when the memdesc is non-contiguous); Attr2 as built.
- A CPU-mapping record (RsCpuMapping) is added to the object at construction, flagged OS_DESCRIPTOR, length limit+1, pLinearAddress = descriptor (NULL for page array / io memory).
- Destruction: `osdescDestruct_IMPL` (:282) does nothing on bare metal; base memDestruct: memDestructCommon; memdescFree; memdescDestroy -> last reference runs the destroy callback:
  osDestroyOsDescriptorPageArray: nv_unregister_user_pages, then os_unlock_user_pages with WRITE = !MEMDESC_FLAGS_USER_READ_ONLY (osmemdesc.c:1129-1175, tail not read line by line).

## 5. PMA (phys_mem_allocator.c, phys_mem_allocator_util.c, regmap.c); NUMA ignored

Frame = 64 KiB (PMA_GRANULARITY 0x10000, PMA_PAGE_SHIFT 16). Region r has base/limit; frame f of r is at `base + (f << 16)`.
Per-frame bits (one bitmap per bit, 64 frames per NvU64 word; map_defines.h:65): 0 ALLOC_UNPIN (STATE_UNPIN 0x01), 1 ALLOC_PIN (STATE_PIN 0x02), 2 EVICTING (0x04), 3 SCRUBBING (0x08),
4 PERSISTENT (0x10), 5 NUMA_REUSE (0x20), 6 BLACKLIST (0x40), 7 LOCALIZED (0x80). STATE_FREE = neither bit 0 nor bit 1.
PMA_ALLOCATE flags: DONT_EVICT 0x1, PINNED 0x2, SPECIFY_MINIMUM_SPEED 0x4, SPECIFY_ADDRESS_RANGE 0x8, SPECIFY_REGION_ID 0x10, PREFER_SLOWEST 0x20, CONTIGUOUS 0x40, PERSISTENT 0x80,
PROTECTED_REGION 0x100, FORCE_ALIGNMENT 0x200, NO_ZERO 0x400, TURN_BLACKLIST_OFF 0x800, ALLOW_PARTIAL 0x1000, REVERSE_ALLOC 0x2000, LOCALIZED_UGPU0 0x4000, LOCALIZED_UGPU1 0x8000.
For client vidmem (1.1.a) the flags are always `PINNED | FORCE_ALIGNMENT` plus `CONTIGUOUS` unless NONCONTIGUOUS; eviction is allowed (DONT_EVICT not set).

### 5.1 `pmaAllocatePages(pPma, count, pageSize, opts, pPages)` (phys_mem_allocator.c:584)

1. `pPma == NULL || pPages == NULL || count == 0 || pageSize not in {64K, 128K, 2M, 512M} || opts == NULL` -> **0x1f**.
2. bScrubOnFree = pPma->bScrubOnFree && !NO_ZERO; opts->resultFlags = bScrubOnFree ? RESULT_IS_ZERO : 0.
3. `TURN_BLACKLIST_OFF && !CONTIGUOUS` -> **0x1f**. `bScrubOnFree && TURN_BLACKLIST_OFF` -> **0x1f**.
4. SPECIFY_ADDRESS_RANGE: physBegin or physEnd+1 not multiple of pageSize -> **0x1f**.
5. FORCE_ALIGNMENT: `alignment` not a multiple of 64K or not a power of two -> **0x1f**; alignment = max(pageSize, opts->alignment);
   `!CONTIGUOUS && alignment > pageSize` -> **0x1f**.
   Consequences for class 0x40: (a) a request alignment that passed 1.1.d but is not a power of two (e.g. 0x600000 with a 2 MiB page) fails here with 0x1f;
   (b) NONCONTIGUOUS (or the ALLOW_NONCONTIGUOUS retry) with a request alignment larger than the page size fails with 0x1f, so the non-contiguous fallback only ever succeeds when alignment <= page size.
6. LOCALIZED: not on GV100 (stride = 0, strideStart = 0 when unset).
7. framesPerPage = pageSize >> 16; pinOption = (PINNED ? STATE_PIN : STATE_UNPIN) | (PERSISTENT or pPma->bForcePersistence ? ATTRIB_PERSISTENT : 0).
8. scan = CONTIGUOUS ? pmaRegmapScanContiguous : pmaRegmapScanDiscontiguous.
9. `pmaSelector` (util.c:657): candidate regions in index order, skipping: wrong region id (SPECIFY_REGION_ID), `PROTECTED_REGION flag != region.bProtected`, no overlap with [physBegin, physEnd]
   (SPECIFY_ADDRESS_RANGE), performance below minimum. Insertion sort: REVERSE_ALLOC -> descending region limit; PREFER_SLOWEST -> ascending performance; default -> DESCENDING performance
   (equal performance keeps registration order). Unused slots = -1. No candidate -> **0x51 NO_MEMORY**.
10. bScrubOnFree: take the alloc mutex; scrubber not valid -> **0x40**.
11. retry label: bScrubOnFree -> `_pmaCheckScrubbedPages(0 pages)` (collects finished scrub ranges and clears their SCRUBBING bits; failure -> scrub_fatal).
12. Take the PMA spinlock. prediction = `_pmaPredictOutOfMemory`: if (FORCE_ALIGNMENT && alignment == 2M) || pageSize == 2M: free 2M pages (unprotected = numFree2mbPages - numFree2mbPagesProtected)
    < count -> NO_MEMORY; then bytesFree (unprotected free frames << 16) < pageSize * count -> NO_MEMORY. Only used when eviction is not allowed: `!tryEvict && prediction == NO_MEMORY` -> **0x51**.
13. For each region in order: (-1 -> status 0x51, stop). rangeStart/rangeEnd = SPECIFY_ADDRESS_RANGE ? (phys - regionBase clamped at 0) : 0/0; rangeStart > rangeEnd -> **0x1f**.
    `status = scan(map, regionBase, rangeStart, rangeEnd, pagesLeft, curPages, pageSize, alignment, stride 0, strideStart 0, &got, bSkipEvict = !tryEvict, reverse)`.
    pagesLeft -= got; curPages += got.
    - `status == IN_USE(0x17) && !tryEvict` -> NO_MEMORY.
    - OK -> done.
    - NO_MEMORY -> next region (discontiguous keeps the pages already found and continues with the remainder in the next region).
    - IN_USE and tryEvict: contiguous -> `_pmaEvictContiguous(evictStart = *curPages, evictEnd = evictStart + totalFrames*64K - 1)`; discontiguous -> `_pmaEvictPages(curPages, pagesLeft, pPages, pagesSoFar, pageSize, range)`.
      Eviction marks the frames EVICTING (contiguous) / temporarily pins the already found ones (discontiguous), drops the lock, calls the UVM eviction callback, with scrub-on-free waits for those pages to be scrubbed,
      re-takes the lock and clears EVICTING. OK -> all pages allocated (pagesSoFar = count). Failure status stays; INSUFFICIENT_RESOURCES(0x1a) -> scrub_fatal (scrubber invalidated).
      (Without a UVM client holding UNPINNED memory this never triggers: client vidmem is PINNED and is never an eviction victim.)
14. After the loop: `status == NO_MEMORY` and initial scrubbing still in progress -> drop lock, wait until done, goto 11.
15. `status == NO_MEMORY && ALLOW_PARTIAL && got some` -> OK (not used by vidmem).
16. `status == NO_MEMORY && bScrubOnFree`: drop lock; `scrubCheckAndWaitForSize(pagesLeft, pageSize)` (wait for pending scrub work that could satisfy the request) and clear the finished SCRUBBING bits;
    first time: tryAlloc = false, tryEvict = false, goto 11 (ONE retry, now without eviction); second time: return **0x51**.
17. OK: (scrubber became invalid -> 0x1a scrub_fatal). opts->numPagesAllocated = count. Contiguous: `pmaMapChangeBlockStateAttrib(map, frameBase, count*framesPerPage, pinOption, MAP_MASK)` (all 8 bits rewritten: state + PERSISTENT, everything else cleared);
    discontiguous: per page `pmaMapChangePageStateAttrib(map, frame, pageSize, pinOption, MAP_MASK)`. Stats callback with numFreeFrames. Release locks.
Returned addresses: contiguous -> only pPages[0] (base); discontiguous -> pPages[0..count-1], one per page of `pageSize`.

### 5.2 Scans (regmap.c)

A frame is "free for allocation" iff ALL eight bitmaps are 0 for it (state, EVICTING, SCRUBBING, PERSISTENT, NUMA_REUSE, BLACKLIST, LOCALIZED): the search loops walk every bit index i in 0..7 and
require zero. In the "evictable" pass, bits ALLOC_UNPIN and PERSISTENT are ignored (an UNPINNED frame counts as obtainable); a PINNED frame never is. With a stride (localized) LOCALIZED is ignored; stride is 0 here.
`alignUpToMod(f, a, m) = ((f - m + a - 1) & ~(a - 1)) + m`; `alignDownToMod(f, a, m) = ((f - m) & ~(a - 1)) + m` (frames; a = alignment in frames, power of two).

`pmaRegmapScanContiguous` (:1421):
```
framesPerPage = pageSize >> 16; numFrames = framesPerPage * numPages; fa = alignment >> 16
pad = (ALIGN_UP(regionBase, alignment) - regionBase) >> 16      # so that base + (frame<<16) is aligned ABSOLUTELY, not region-relative
if rangeStart != 0 or rangeEnd != 0: lo = rangeStart >> 16; hi = min(rangeEnd >> 16, totalFrames - 1)
else:                                 lo = 0;               hi = totalFrames - 1
lo = alignUpToMod(lo, fa, pad)
forward (default):  f = lo
    loop: if f + numFrames - 1 > hi: fail
          for each bit i (0..7): find first set bit in [f, f + numFrames); if found at frame b:
                 f = alignUpToMod(first clear frame of bitmap i after b (searching word by word up to hi, none -> fail), fa, pad); restart loop
          return f                      # lowest aligned address whose whole run is free: bottom-up first fit
reverse (REVERSE_ALLOC): realAlign = (pad + numFrames) & (fa - 1); top = alignDownToMod(hi + 1, fa, realAlign)   # exclusive end, chosen so that (top - numFrames) is aligned
    loop: if lo + numFrames > top: fail
          for each bit i: scan downward from top-1 to top-numFrames; on a set bit at b: top = alignDownToMod(first clear frame below b + 1, fa, realAlign); restart
          return top - numFrames        # highest aligned run: top-down first fit
found -> freeList[0] = regionBase + (frame << 16); *numPagesAlloc = numPages; NV_OK
not found: *numPagesAlloc = 0; if bSkipEvict -> NO_MEMORY (0x51)
           else repeat the same search ignoring ALLOC_UNPIN and PERSISTENT: found -> freeList[0] = that address, IN_USE (0x17) (caller evicts exactly that range); else NO_MEMORY
```
`pmaRegmapScanDiscontiguous` (:1550) (alignment == pageSize asserted):
```
framesPerPage, pad as above; lo/hi as above (no extra alignUp of lo outside the loop; the loop starts at f = alignUpToMod(lo, fa, pad))
forward: found = 0; evictSlot = numPages
    loop: if f + framesPerPage - 1 > hi: stop
          for each bit i:
              if i not in {ALLOC_UNPIN, PERSISTENT} or evictSlot <= found:     # hard bits (and soft bits once enough evictable candidates are recorded)
                    a set bit at b inside the page -> f = alignUpToMod(next clear frame of bitmap i after b, fa, pad) (none up to hi -> stop); restart
              else: a set bit inside the page -> mark page "evictable"; break
          if evictable: evictSlot -= 1; freeList[evictSlot] = f; f += framesPerPage; continue   # evictable pages fill the list from the END
          freeList[found++] = f; f += framesPerPage; if found == numPages: stop
    numEvictable = numPages - evictSlot (0 when all pages were found free)
reverse: same, walking down from alignDownToMod(hi + 1, fa, (pad + framesPerPage) & (fa - 1)), page = [top - framesPerPage, top)
*numPagesAlloc = found (free pages)
evict = min(numEvictable, numPages - found)
if found + evict != numPages or (bSkipEvict and found != numPages): status = NO_MEMORY
elif evict != 0: status = IN_USE
if !bSkipEvict: reverse the tail freeList[found .. numPages) (evictable part, so it is in scan order)
convert the first (bSkipEvict ? found : found + evict) entries to addresses: regionBase + (frame << 16)
```
So free pages are taken strictly in address order (ascending by default, descending with REVERSE_ALLOC), each aligned to pageSize, skipping partially used pages.
NOTE: on NO_MEMORY the pages already written to freeList are NOT marked allocated; pmaAllocatePages still advances curPages/pagesLeft by `found` and continues in the next region,
and nothing is committed unless the final status is OK.

Options when unset: stride = 0 (no UGPU striping; LOCALIZED bit then counts as "in use" for normal allocations), reverse = false, range = whole region, eviction allowed.
PINNED vs UNPINNED: PINNED frames (all RM/client vidmem from class 0x40) are never evicted; UNPINNED is what UVM allocates for its own chunks and may be reclaimed through the eviction callbacks.
`pmaPinPages` converts UNPIN -> PIN. PERSISTENT (flags 0x10000 PERSISTENT_VIDMEM or bForcePersistence) sets ATTRIB_PERSISTENT on the frames: used to build the list of ranges saved across suspend
(pmaBuildPersistentList); it also makes the frame non-evictable-for-free in the first pass but is ignored (like UNPIN) in the evictable pass.

### 5.3 Free: `vidmemPmaFree` (video_mem.c:368) and `pmaFreePages` (phys_mem_allocator.c:1391)

`memmgrFree` (mem_mgr.c:2235) for a memdesc with pPmaAllocInfo: flags 0 on Linux release builds (PMA_FREE_SKIP_SCRUB only under MODS for non-compressible kinds); `vidmemPmaFree`; then `memdescDestroy(pMemDesc)`.
`vidmemPmaFree`: `--refCount != 0` -> return (dup: `heapReference_IMPL` heap.c:2142 does `pPmaAllocInfo->refCount++` when it is nonzero and returns OK, so the frames are released by the last duplicate); flags |= SKIP_SCRUB if the allocation had NO_ZERO;
contiguous -> `pmaFreePages(pPma, pageArray, 1, allocSize, flags)`; else `pmaFreePages(pPma, pageArray, pageCount, pageSize, flags)`; free the info struct.

`pmaFreePages(pPma, pPages, pageCount, size, flag)`:
1. bNeedScrub = pPma->bScrubOnFree && !(flag & SKIP_SCRUB).
2. bNeedScrub: read-lock scrubber-valid; if valid: `_pmaCheckScrubbedPages(0)` fails -> scrubber invalid, bScrubValid = false; if not valid: bScrubValid = false.
3. PMA spinlock. framesPerPage = size >> 16. For each page i, for each frame j: `_pmaReallocBlacklistPages(region, pPages[i], pageCount*size)`;
   `pmaMapChangeStateAttrib(map, frame, newStatus, ~(EVICTING | BLACKLIST | LOCALIZED))` with newStatus = (bScrubValid && bNeedScrub) ? ATTRIB_SCRUBBING (0x08) : STATE_FREE (0).
   I.e. state bits, PERSISTENT, NUMA_REUSE and SCRUBBING are overwritten; EVICTING, BLACKLIST, LOCALIZED are preserved. A frame with SCRUBBING set is NOT allocatable (5.2) until the scrubber finishes.
4. (localized bookkeeping - not GV100.) Stats callback. Release spinlock.
5. bScrubValid && bNeedScrub: `scrubSubmitPages(pScrubObj, size, pPages, pageCount, &list, &count, flags)`; OK and count > 0 -> `_pmaClearScrubBit` (clears SCRUBBING for ranges already finished);
   failure -> scrubber invalid. Release the read lock.
Scrub pending is therefore visible to allocation as: frames not free until `pmaScrubComplete` / a later `_pmaCheckScrubbedPages` clears ATTRIB_SCRUBBING; an allocation that hits NO_MEMORY
waits for pending scrubs once (5.1 step 16).
Whether scrub-on-free is enabled on GV100 (pPma->bScrubOnFree, set from PMA_INIT_SCRUB_ON_FREE in memmgrPmaInitialize) was not derived here; check 11 of 1.1 relies on memmgrIsScrubOnFreeEnabled.

## 6. VA heap of an RM-managed VA space: `gvaspaceAlloc_IMPL` (gpu_vaspace.c:1396) and `eheapAlloc` (libraries/containers/eheap/eheap_old.c:294)

`gvaspaceAlloc(pGVAS, size, align, rangeLo, rangeHi, pageSizeLockMask, flags, &addr)`:
1. pGVAS->bIsExternallyOwned -> **0x56**.  2. FLA special case (not GV100).
3. rangeLo = max(rangeLo, heap.rangeLo); rangeHi = min(rangeHi, heap.rangeHi) (the heap's current default range).
4. gvaspaceIsInternalVaRestricted (VASPACE_FLAGS_RESTRICTED_RM_INTERNAL_VALIMITS): RM-internal allocations use [vaStartInternal, vaLimitInternal]; client allocations must avoid it
   (non-fixed: moved above or below, else **0x1a**; `flags.bFixedAddressRange` overlapping -> 0x3b; that flag is never set by the 0x50a0 path).
5. pGVAS->bIsMirrored (UVM-mirrored space): privileged -> range confined to the top UVM_KERNEL_PRIVILEGED_REGION; else rangeHi = min(rangeHi, vaLimitInternal - UVM_KERNEL_PRIVILEGED_REGION_LENGTH);
   violations -> 0x5b OUT_OF_RANGE (asserts).
6. `size > rangeHi - rangeLo + 1` -> **0x1f**; sanity asserts on the range -> 0x1f; `eheapSetAllocRange(rangeLo, rangeHi)` (clamped to heap base/limit; rangeHi < rangeLo -> 0x1f).
7. eheapFlags = (flags.bReverse || VASPACE_FLAGS_REVERSE) ? FORCE_MEM_GROWS_DOWN : 0; | FIXED_ADDRESS_ALLOCATE only if flags.bFixedAddressAllocate (never for 0x50a0).
8. `eheapAlloc(heap, owner VAS_EHEAP_OWNER_NVRM, &eheapFlags, &addr, &size, offsetAlign = align, sizeAlign = 1, &block, NULL, NULL)` any failure -> **0x51** (then 0x1a in virtmemAllocResources).
9. block data: flags, pageSizeLockMask, management = PDES_ONLY if externally managed.
10. sparse/BAR1 -> mmuWalkSparsify; else if !(lazy || externallyManaged) && mask != 0 -> mmuWalkReserveEntries per page size; failures are unwound and returned
    (PUBLIC SOURCE: on those failures `goto catch` restores the range but does NOT free the eheap block - see 8 (D7)).
11. always: eheapSetAllocRange(original range).

`eheapAlloc` as called here (no owner isolation, sizeAlign 1, FIXED flag clear):
```
rangeLo/rangeHi = heap alloc range (0/0 -> whole heap); rangeHi clamped to base + total - 1; rangeLo > rangeHi -> 0x1f
size == 0 -> 0x1f;  allocSize = size;  heap.free < allocSize -> 0x51
first = heap.pFreeBlockList (free blocks form a circular list in ascending address order; head = lowest free block)
if GROWS_DOWN: first = first.prevFree      # highest free block
for block = first, then nextFree (or prevFree when GROWS_DOWN), until back at first:
    skip if block.end < rangeLo or block.begin > rangeHi
    blockLo = max(rangeLo, block.begin); blockHi = min(rangeHi, block.end)
    GROWS_DOWN: allocLo = floor((blockHi - allocSize + 1) / align) * align     # unsigned arithmetic: may wrap if blockHi+1 < allocSize; rejected by the test below
    else:       allocLo = ceil(blockLo / align) * align
    allocHi = allocLo + allocSize - 1
    accept iff allocLo >= block.begin and allocHi <= block.end and allocLo <= allocHi and allocLo >= rangeLo and allocHi <= rangeHi
none accepted -> 0x51
split the free block (exact fit / head / tail / middle -> up to two new nodes; node allocation failure -> 0x51); heap.free -= allocSize; *offset = allocLo; *size = allocSize
```
So: default (no flag) = lowest fitting address, first fit over ascending free blocks; GROWS_DOWN (request flag 0x4, as the workload sets, or a VASPACE_FLAGS_REVERSE space) = highest fitting
address in the highest free block that intersects the range. Alignment is plain division by `align` (absolute address; align need not be a power of two here).
A FIXED 0x50a0 request is the degenerate case rangeLo = offset, rangeHi = offset + size - 1: it succeeds iff one free block covers the whole range AND `offset` is a multiple of `align`
(otherwise ceil/floor moves allocLo out of the one-slot range) -> else 0x51 -> **0x1a**. Hence "second identical request = 0x1a" and also "fixed offset not aligned to the page size / request
alignment = 0x1a" (for offsets that are not page-size multiples the alignPad logic of 1.1.b.9 first moves the offset down and shrinks adjustedSize; then rangeHi = offset' + F.size - 1 where
F.size was rounded up, so the range still fits exactly).
The heap covers [pVAS->vasStart, pGVAS->vaLimitMax] (constructObjEHeap at gpu_vaspace.c:595); [vasLimit+1, vaLimitMax] is pre-reserved (owner VAS_EHEAP_OWNER_RSVD) when vasLimit != vaLimitMax,
and with VASPACE_FLAGS_MINIMIZE_PTETABLE_SIZE extra partial-page-table ranges (up to 2^28 bytes, one ending at 4 GiB when bDmaEnforce32BitPointer, one at the top) get reserved blocks at
construction (:636-770, not transcribed) - these pre-existing blocks can make a fixed request near 4 GiB or near the top fail with 0x1a.

Free: `eheapFree(begin)` merges with free neighbours (not transcribed); `eheapGetBlock(addr, 0)` finds the block containing addr.

## 7. Controls and other entry points on memory objects

`memControl_IMPL` (mem.c:956) prologue for every control on a Memory object: `memIsReady(pMemory)` = `pMemDesc == NULL` -> **0x31 INVALID_OBJECT**; then resControl dispatch
(unknown command for the class -> resource-server status, not derived). Exported methods (generated/g_mem_nvoc.c; RMCTRL flags: 0x4 PRIVILEGED, 0x8 NON_PRIVILEGED, 0x1 NO_GPUS_LOCK, 0x100 API_LOCK_READONLY,
0x200 ROUTE_TO_VGPU_HOST, 0x10000 GSP_PLUGIN):

| cmd | function (gpu/mem_mgr/mem_ctrl.c) | flags | behaviour |
|----|----|----|----|
| 0x410103 GET_SURFACE_PHYS_ATTR | memCtrlCmdGetSurfacePhysAttrLvm | 0x4 (PRIVILEGED) | memdescFillMemdescForPhysAttr(AT_GPU, &memOffset in/out, aperture, format, gpuCacheAttr, gpuP2PCacheAttr, contigSegmentSize): ADDR_VIRTUAL -> 0x56, unknown -> 0xffff; aperture VIDMEM for FBMEM, SYSMEM for SYSMEM; memOffset := phys addr at offset; memFormat := PTE kind; contigSegmentSize = bytes to the end (non-contiguous: to the end of the 4K page); then compression info (non-compressible kind: comprFormat 0, comprOffset 0) |
| 0x410110 GET_SURFACE_INFO | memCtrlCmdGetSurfaceInfoLvm | 0x8 | list of {index,data}; empty/NULL list -> OK. ATTRS: from pHwResource->attr (COMPR REQUIRED / ZCULL REQUIRED bits), 0 if no hw resource; COMPR_COVERAGE; PHYS_SIZE_LO/HI = memdesc size halves; PHYS_SIZE = size / scale (overflow -> 0x5b); PHYS_ATTR = pHwResource->attr masked (0 without hw resource); ADDR_SPACE_TYPE: SYSMEM -> SYSMEM (BAR0_REFLECT -> REGMEM, BAR1_REFLECT -> VIDMEM), FBMEM -> VIDMEM, else INVALID; unknown index -> **0x1f** (data of that and later entries not written) |
| 0x410112 GET_SURFACE_COMPRESSION_COVERAGE | memCtrlCmdGetSurfaceCompressionCoverageLvm | 0x10208 | hSubDevice != 0: subdeviceGetByHandle fails -> status; returns format/lineMin/lineMax (non-compressible: format 0, lineMin = lineMax = ~0) |
| 0x410116 SURFACE_FLUSH_GPU_CACHE | memCtrlCmdSurfaceFlushGpuCache | 0x8 | pGpu NULL -> 0x56; flags: WRITE_BACK+INVALIDATE -> EVICT, INVALIDATE -> INVALIDATE, WRITE_BACK -> WRITEBACK, neither -> **0x1f**; pMemDesc NULL -> 0x40; memdesc GPU cache attr != CACHED -> **0x1f**; address space FBMEM -> video, SYSMEM -> system, else **0x1f**; kmemsysCacheOp_HAL |
| 0x410118 GET_MEM_PAGE_SIZE | memCtrlCmdGetMemPageSize | 0x8 | pageSize = memdescGetPageSize(pMemDesc, AT_GPU) (0 for a virtual object: its page size is stored under AT_GPU_VA - check against the oracle) |
| 0x410120 SET_TAG / 0x410121 GET_TAG | memCtrlCmdSetTag / GetTag | 0x8 | pMemory->tag := / =: tag |
| 0x410122 MAP_MEMORY_FOR_GPU_ACCESS | memCtrlCmdMapMemoryForGpuAccess | 0x0 (kernel privileged) | address space != SYSMEM -> 0x1f; subdevice lookup; memdescMapIommu; returns first GPU phys address |
| 0x410153 UNMAP_MEMORY_FOR_GPU_ACCESS | memCtrlCmdUnmapMemoryForGpuAccess | 0x0 | same checks; memdescUnmapIommu |
| 0x3e0102 GET_SURFACE_NUM_PHYS_PAGES | sysmemCtrlCmdGetSurfaceNumPhysPages (system_mem.c:528) | 0x101 (kernel privileged, no GPUs lock, RO API lock) | address space != SYSMEM -> 0x56 (assert); osGetNumMemoryPages |
| 0x3e0103 GET_SURFACE_PHYS_PAGES | sysmemCtrlCmdGetSurfacePhysPages (:550) | 0x101 | same; osGetMemoryPages(pPages, &numPages) |

`memCtrlCmdUpdateSurfaceCompression_IMPL` exists in mem_ctrl.c:402 but is not in the exported table of this build.
0x3e controls exist only on SystemMemory objects; 0x41 controls on every Memory subclass (0x40, 0x3e, 0x50a0, 0x71).

Other entry points: `memGetMapAddrSpace_IMPL` (mem.c:112): pGpu NULL -> 0x31; addrSpace = kbusGetEffectiveAddressSpace_HAL(pGpu, memdesc, mapFlags) (for a discrete GPU: the memdesc address space,
subject to map flags; body in kern_bus, not read); SYSMEM with BAR0_REFLECT -> REGMEM, BAR1_REFLECT -> FBMEM. `memGetMemInterMapParams_IMPL` (:1135): memIsReady; fills pSrcGpu (device or
subdevice parent's GPU), hMemoryDevice, pSrcMemDesc = pMemory->pMemDesc; FlaMemory special case. `memGetMemoryMappingDescriptor` -> per-GPU memdesc. `memIsDuplicate(hMemory)`: same pMemDesc pointer.
`memGetByHandle`: handle absent -> lookup status; not a Memory -> 0x33; `memGetByHandleAndDevice`: device mismatch -> 0x57.

NV0000 control 0xd01 `cliresCtrlCmdClientGetAddrSpaceType_IMPL` (rmapi/client_resource.c:4951): client lookup / `clientGetResourceRef(hObject)` failure -> that status (asserting);
object is a Memory -> memGetMapAddrSpace(mapFlags) (failure returned); FBMEM + FlaMemory -> FABRIC_V2; object is a GpuResource (device, subdevice, VA space, channel...) -> gpuresGetMapAddrSpace
(gpu_resource.c:337): `gpuresGetRegBaseOffsetAndSize` status (default implementation gives **0x56** for resources without a register window; overriding classes give REGMEM); neither -> **0x31 INVALID_OBJECT**.
Mapping: SYSMEM/EGM -> 1 (SYSMEM), FBMEM -> 2 (VIDMEM), REGMEM -> 3 (REGMEM) FABRIC_V2 / FlaMemory -> 4, FABRIC_MC -> 5 (numeric values read from the closed pseudocode `_nv019591rm`, which matches this function),
ADDR_VIRTUAL -> addrSpaceType = 0 (INVALID) and **0x1f**; any other value -> addrSpaceType = 0 and **0x1f** (closed). Matches the oracle: 0x3e -> 1, 0x40 -> 2, 0x50a0 -> 0x1f, VA space / device -> 0x56.

## 8. Differences or doubts

Closed pseudocode compared function by function (same control flow unless listed): `_nv043861rm` memmgrDeterminePageSize, `_nv043790rm` memmgrAllocDetermineAlignment_GM107,
`_nv043803rm` memmgrAllocResources, `_nv060574rm` vidmemAllocResources, `_nv060583rm` virtmemAllocResources, `_nv057355rm` stdmemValidateParams, `_nv019591rm` 0xd01 control (all read in full);
`_nv060578rm` vidmemConstruct (prologue, PMA flag assembly, retry loop and status constants read; SLI/accounting tail skimmed), `_nv058782rm` sysmemConstruct (read to the RPC tail),
`_nv060585rm` virtmemConstruct (call sequence and status constants only), `_nv051433rm` pmaAllocatePages (argument validation only). `_nv035538rm` heapAlloc was NOT compared (non-PMA path).

Visible differences closed vs public:

- D1 stdmemValidateParams, ALLOCATE_FROM_SUBHEAP (attr2 bit 27). Closed: TURBO_CIPHER clear and bit 27 set: LOCATION != VIDMEM -> 0x1f; else `_nv060473rm(pGpu, &b)` (failure -> its status);
  `!b || !pGpu[+0x52f8] || !pGpu[+0x52f9]` -> 0x1f; otherwise CONTINUE (allowed). TURBO_CIPHER set: LOCATION == VIDMEM -> 0x1f; bit 27 set -> 0x1f. Public: bit 27 is always 0x1f.
  The three inputs look like vGPU/SR-IOV state (the same +0x52f9 byte gates vGPU branches elsewhere); on bare-metal GV100 the expected result is 0x1f but this was not proven. Oracle test: attr2 = 0x08000000.
- D2 stdmemValidateParams / virtmemAllocResources privilege tests. Closed: PAGE_OFFLINING_OFF fails 0x1b iff `privLevel < KERNEL && !os_is_vgx_hyper()`; ALLOCATE_KERNEL_PRIVILEGED (flags 0x08000000 on 0x50a0)
  fails 0x1b iff `privLevel < KERNEL && !os_is_vgx_hyper()`. Public has the hypervisor exemption only for the first. On plain Linux os_is_vgx_hyper() is false -> same result.
- D3 sysmemConstruct. Closed has an extra block before the allocation loop, taken only when `pGpu[+0xe00] != 0 && !(pGpu[+0x4de7] && !pGpu[+0x52f9])` (the same +0xe00 flag selects the RPC tail, i.e. IS_VIRTUAL)
  and attr.PAGE_SIZE == DEFAULT: `_nv057356rm` computes the page size with memmgrDeterminePageSize, clamps it to a per-GPU maximum (`[+0xa728]` of a static-info object) and writes attr.PAGE_SIZE / attr2.PAGE_SIZE_HUGE.
  Not reachable on bare metal. The same helper is called from the closed virtmemConstruct under what looks like the same condition.
- D4 none in memmgrDeterminePageSize / DetermineAlignment / memmgrAllocResources / vidmemAllocResources: byte-for-byte the public logic. kgmmuGetMaxBigPageSize (`_nv040816rm`) is the public
  `_GM107` body: `bPerVaspaceBigPageEn ? 128K : KernelGmmu big page size`; the oracle's 64K means the flag is clear on GV100.
- D5 0xd01: identical; numeric results SYSMEM 1 (also EGM), VIDMEM 2, REGMEM 3, FABRIC 4, FABRIC_MC 5, else 0 + 0x1f; non-Memory non-GpuResource -> 0x31.

Public-source behaviours that look like bugs and that the closed code shares or may share (worth one oracle probe each, do not "fix" them in the Rust port without checking):

- D6 virtmemAllocResources swallows a vaspaceFillAllocParams failure and returns OK (closed: same). Reachable with USE_BEGIN_END and rangeHi - rangeLo + 1 < size (FillAllocParams 0x1a assert),
  or with a page-size attr the VA space rejects (0x56/0x1f from ApplyDefaultAlignment). Expected observable: status 0 and a virtual object (offset = whatever the undescribed memdesc returns) that owns no VA block;
  its destruction then calls vaspaceFree on an address with no block (gvaspaceFree: 0x1f assert, ignored).
- D7 gvaspaceAlloc: when mmuWalkSparsify / mmuWalkReserveEntries fails after eheapAlloc succeeded, the eheap block is not freed (public). Only reachable for non-LAZY / SPARSE requests under memory pressure.
- D8 osdescConstruct: unsupported kind after memConstructCommon -> memdesc freed, status 0 returned (public). Not reachable with COMPR NONE unless ChooseKind returns an unsupported kind.
- D9 sysmemConstruct: memSetGpuCacheSnoop failure (attr bits 9:8 == 3) returns 0x1f without destroying the memdesc created by sysmemInitAllocRequest (public: plain NV_CHECK_OK_OR_RETURN). Leak only; status is 0x1f.
- D10 _vidmemPmaAllocate USE_BEGIN_END: physEnd = ALIGN_DOWN(rangeHi, pageSize) - 1 (rangeHi treated as exclusive after aligning down) - closed identical (`(x - 1) + (x == 0)`).
  A range whose rangeHi is below pageSize gives physEnd 0; `physBegin > physEnd` -> 0x1f.
- D11 0x40 ordering: with PMA the frames are allocated BEFORE memmgrAllocResources validates `type > 17`, COMPR/ZCULL attributes and before vidmemAllocResources rejects VIRTUAL_ONLY flags, 32BIT_POINTER and
  hVASpace != 0. Those failures therefore go through a PMA allocate + free (with scrub-on-free the freed frames stay SCRUBBING for a while and the next first-fit result can move).

Could not be determined from the public tree (GV100 HAL bodies absent or not read):

- U1 `memmgrChooseKind_HAL` for GV100: the public table only binds `_TU102` and a stub; maxwell/pascal files only contain `memmgrChooseKindCompressC_*`. So the reply `format` value (PTE kind) for
  each (type, attr.FORMAT, DEPTH, AA, Z fields, COMPR) is unknown from source; take it from the oracle (the pitch/uncompressed kind for the workload's requests).
  Same for `memmgrIsKind_HAL(FB_IS_KIND_ZBC / COMPRESSIBLE / SUPPORTED)` (public: TU102/GB bodies only) which decides attr2.ZBC (1 vs 2), whether attr.COMPR is cleared, and the D8 path.
- U2 `memmgrVerifyComprAttrs_HAL` / `memmgrVerifyDepthSurfaceAttrs_HAL`: public stubs return true; GV100 bodies unknown. They may reject (type, FORMAT, COMPR) combinations with 0x1f.
- U3 `kmemsysAllocComprResources` on GV100 (COMPR REQUIRED/ANY on vidmem with a compressible kind): public body is the `_KERNEL` variant, not read; comprCovg / hwResId / attr.COMPR results for compressed
  requests are not specified here. Everything in this spec is exact only for attr.COMPR == NONE (or COMPR that gets cleared).
- U4 Whether scrub-on-free is enabled for the GV100 PMA (pPma->bScrubOnFree, memmgrIsScrubOnFreeEnabled; gm107 registry-override code can clear it) and what `kbusIncreaseStaticBar1Refcount_HAL` does on GV100 (0x56 expected).
- U5 `kbusGetEffectiveAddressSpace_HAL` (used by memGetMapAddrSpace / 0xd01): body not read; the oracle results (1, 2) are consistent with "memdesc address space" for default map flags.
- U6 Resource-server layer: status for unknown class, wrong parent class, parameter size != 128, duplicate handle, and whether the parameter buffer is copied back to user space when the constructor fails
  (all per-field "state at failure" notes above describe the kernel copy only).
- U7 `serverutilGetResourceRefWithType` / `deviceGetByHandle` / `refFindAncestorOfType` failure codes (hVASpace not found, not a VA space): expected 0x57 / 0x33, not read.
- U8 VA-space construction details that shape the heap before the first 0x50a0 allocation (reserved top range, partial-page-table reservations under MINIMIZE_PTETABLE_SIZE, bRMInternalRestrictedVaRange,
  bIsMirrored limits for UVM-registered spaces, pGVAS->compPageSize and extManagedAlign values) were only located, not transcribed (gpu_vaspace.c:470-800).
  pDma->bDmaEnforce32BitPointer = true is inferred from the oracle (rangeLo 0x100000000 for the non-fixed request); it is a HAL field in generated/g_virt_mem_allocator_nvoc.c.
- U9 NV_MEMORY_* numeric values for the CPU cache attribute (to match the oracle's nv_alloc_pages cache_type 0 / 2), and memdescAlloc -> osAllocPages argument derivation, are outside the listed files.
- U10 0x71: `os_lock_user_pages` / `os_lookup_user_io_memory` / `nv_register_user_pages` are kernel-interface-layer functions (kernel-open), their failure codes were not traced beyond "0x1e triggers the IO lookup".
  The tail of osDestroyOsDescriptorPageArray was read only to the unregister call.
- U11 Legacy NVOS02 path of NV_ESC_RM_ALLOC_MEMORY for hClass != 0x71 (Nv01AllocMemoryWithSecInfo -> RmDeprecatedAllocMemory -> 0x3e/0x40 with RmDeprecatedConvertOs02ToOs32Flags) was not analysed.
- U12 eheapFree / _eheapBlockFree merge rules and gvaspaceFree's PTE release were not transcribed (only the call order).

What was / was not done: sections 0-7 cover every item of the request that the listed public files determine, read from source (not inferred), with the closed pseudocode cross-check listed at the top of this section.
Not done: heap.c non-PMA allocation path (heapAlloc and its noncontiguous fallback), NUMA PMA, SLI/broadcast branches, vGPU/GSP RPC branches, compression/zcull resource allocation, the U-items above.

## Appendix A. `memmgrSetMemDescPageSize_GM107(pMemDesc, addressTranslation, pageSizeAttr)` (arch/maxwell/mem_mgr_gm107.c:1210)

Called by memConstructCommon (AT_GPU, attr from the final attr/attr2), by sysmemConstruct before the pages are allocated, and by memCopyConstruct (DEFAULT) when the page size is still 0.
```
ADDR_VIRTUAL: return OK (nothing set)
physAddr = PTE[0] of the memdesc; new = 4K
ADDR_SYSMEM:
  DEFAULT: contiguous && physAddr and Size both 2M-aligned -> 2M; contiguous && both big-page-aligned -> big page size; else OS page size (4K)
  4KB -> 4K;  BIG -> big page size (no alignment check)
  HUGE -> !hugeSupported: 0x56; physAddr & (2M-1): 0x37 INVALID_OFFSET; else 2M
  512MB / 256GB -> 0x56 on GV100;  INVALID -> 0x1f
ADDR_FBMEM:
  DEFAULT: hugeSupported && Size >= 2M && physAddr 2M-aligned -> 2M
           else if (Size >= 0x8000 || kind compressible) && physAddr aligned to maxBigPageSize -> big page size;  else 4K
  4KB -> 4K;  BIG -> big page size, physAddr not aligned -> 0x37;  HUGE -> !hugeSupported 0x56, physAddr not 2M-aligned 0x37, else 2M
  512MB / 256GB -> 0x56;  INVALID -> 0x1f
old = memdescGetPageSize(pMemDesc, addressTranslation)
old == 0 -> set new;  else if attr != DEFAULT and old != new -> 0x1f (assert)
```
For class 0x40 the attr is never DEFAULT at this point (memmgrDeterminePageSize has written 4KB/BIG/HUGE) and PMA alignment >= page size guarantees the 0x37 checks pass.
The memdesc page size is what NV0041 control 0x410118 returns and what the GPU mapping code uses to pick PTE size.
