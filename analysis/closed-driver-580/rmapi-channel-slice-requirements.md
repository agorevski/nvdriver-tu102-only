# Channel slice of the userspace interface: precise requirements (580.178.04, GV100)

Study notes only. Scope: classes 0xa06c (TSG), 0x9067 (context share), 0xc36f (GPFIFO channel), 0xc3c0
(compute), 0xc3b5 (copy), 0xc361 (usermode/doorbell), 0x79 (OS event) with `NV_ESC_ALLOC_OS_EVENT` /
`NV_ESC_FREE_OS_EVENT`, and the controls the CUDA workload issues on them.

Status of this file: written section by section; a section that is missing was not done (see section 8).

Evidence labels (BRIEF.md): **[A]** instructions read (REA `procedure_assembly` / objdump of the closed
object), **[D]** decompiler pseudocode only (`decompiled/kernel-rm-all`), **[S]** public 580.178.04 source
(match basis: NVOC class id / method id equality established in `rmapi-userspace.md` 2.5 and 3.5, plus the
structural comparison stated where used), **[T]** physical transcript `target/trace/b3-bar0.txt`, **[E]**
existing emulation oracle in the repo, **[O]** captured ioctl traffic
(`analysis-580.178.04/reports/cuda-compute-exact-allocation-ioctl-payloads.jsonl`, 1,474 records, zero-based
record numbers quoted as `#n`), **[I]** inference.

Caveat on [S]: the public tree is the GSP-client ("kernel RM") flavour. On a GV100 the closed driver is
monolithic: every place where the public code sends an RPC or an internal control to "physical RM" is,
in the closed object, a direct call into closed-only code (physical channel class 0x781dc9, OBJFIFO,
Graphics). Statements about those parts are [D] unless marked otherwise.

## 0. Capture decode used throughout [O]

Handles in the capture: client `0xc1d00363`, device `0x5c000033`, subdevice `0x5c000034`, channel VA space
(externally owned, 1st 0x90f1) `0x5c000038`, usermode object `0x5c000036`, 2 MiB GPFIFO/USERD video memory
`0x5c00005b` (class 0x40, CPU address = UVM external range `0x200400000`), compute TSG `0x5c000059`,
context share `0x5c00005a`, first compute object `0x5c000061`, debugger `0x5c0000f5`.

### 0.1 Allocation records

| # | Class | hParent | hNew | Parameter bytes before (little-endian u32 words) | Written back |
|---|---|---|---|---|---|
| 77 (per GPU) | 0xc361 | subdevice | 0x5c000036 on the used GPU (#588) | none: `pAllocParams = NULL`, `paramsSize = 0` | nothing |
| 722 | 0xa06c | device | 0x5c000059 | `00000000 00000000 00000000 00000001 00000000` | nothing |
| 723 | 0x9067 | TSG 0x5c000059 | 0x5c00005a | `5c000038 00000001 00000000` | word 2 = `0x3f` |
| 738 | 0xc36f | TSG 0x5c000059 | 0x5c000060 | w0 `5c00005f`, w1 `5c00005b`, w2..3 `0x2_00400000`, w4 `0x400`, w5 `0`, w6 `5c00005a`, w7 `0`, w8 `5c00005b`, w16 `0x2000`, all other words 0 | word 33 (+0x84) = `0x63e` |
| 740 | 0xc3c0 | channel 0x5c000060 | 0x5c000061 | `00000000 00000000 68d1c870 00007ffd` (last 8 bytes are uninitialised caller stack, see 1.5) | nothing |
| 742 | 0xc3b5 | channel 0x5c000060 | 0x5c000062 | `00000000 00000001` | nothing |
| 839 | 0x79 | subdevice (issued on fd 36 = `/dev/nvidia7`) | 0x5c000081 | `c1d00363 00000000 00000079 3800000c 00000024 00000000` | word 1 = `5c000034`; words 4..5 = kernel pointer `0xffff8cb411f7b2c8` |
| 840 | 0xa06c | device | 0x5c000082 | `00000000 00000000 5c000038 0000000b 00000000` | nothing |
| 844 | 0xc36f | TSG 0x5c000082 | 0x5c000084 | w0 `5c000083`, w1 `5c00005b`, w2..3 `0x2_00418000`, w4 `0x400`, w5 `0`, w6 `0`, w7 `0`, w8 `5c00005b`, w16 `0x1a000`, rest 0 | word 33 = `0x647` |
| 846 | 0xc3b5 | channel 0x5c000084 | 0x5c000085 | `00000000 00000002` | nothing |
| 1157 | 0x83de | device | 0x5c0000f5 | `00000000 c1d00363 5c000061` | nothing |
| 1171 | 0x79 | compute object 0x5c000061 (fd 51) | 0x5c0000fc | `c1d00363 00000000 00000079 30000001 00000033 00000000` | word 1 = `5c000061`; words 4..5 = kernel pointer |

### 0.2 All 32 channels and 7 groups

`gpFifoOffset = 0x200400000 + 0x3000*n`, `userdOffset[0] = 0x2000 + 0x3000*n`, `gpFifoEntries = 0x400`
(8 KiB of GPFIFO, then one 4 KiB USERD page per channel, all inside the one 2 MiB class 0x40 allocation),
`flags = 0`, `hVASpace = 0`, `engineType = 0`, `hObjectBuffer = hUserdMemory[0] = 0x5c00005b` for every
channel. `n` is the creation index 0..31.

| Group (TSG handle) | TSG `hVASpace` | TSG `engineType` | Channels (n) | `hContextShare` | `cid` written back at +0x84 | Work-submit token (0xc36f0108) | 0xc3b5 `engineType` param | 0x906f0101 reply engine | Subdevice event `notifyIndex` |
|---|---|---|---|---|---|---|---|---|---|
| 0x5c000059 | 0 | 1 (GR0) | 0..7 | 0x5c00005a | 0x63e..0x645 | 0x10..0x17 | 1 | 0xc3c0 -> 1; 0xc3b5 -> 0xa | 0x3800000c |
| 0x5c000082 | 0x5c000038 | 0xb | 8..11 | 0 | 0x647..0x64a | 0x18..0x1b | 2 | 0xb | 0x38000019 |
| 0x5c000090 | 0x5c000038 | 0xc | 12..15 | 0 | 0x64c..0x64f | 0x1c..0x1f | 3 | 0xc | 0x3800001a |
| 0x5c00009e | 0x5c000038 | 0xd | 16..19 | 0 | 0x651..0x654 | 0x20..0x23 | 4 | 0xd | 0x3800001b |
| 0x5c0000ac | 0x5c000038 | 0xe | 20..23 | 0 | 0x656..0x659 | 0x24..0x27 | 5 | 0xe | 0x3800001c |
| 0x5c0000ba | 0x5c000038 | 0xf | 24..27 | 0 | 0x65b..0x65e | 0x28..0x2b | 6 | 0xf | 0x3800001d |
| 0x5c0000c8 | 0x5c000038 | 0x10 | 28..31 | 0 | 0x660..0x663 | 0x2c..0x2f | 7 | 0x10 | 0x3800001e |

Observations (all [O]):

* `cid` skips exactly one value at every TSG allocation (0x645 -> 0x647, 0x64a -> 0x64c ...). [S] explains
  it: `kchangrpInit_IMPL` takes `tsgUniqueId` from the same counter `pSys->currentChannelUniqueId` that
  `kchannelConstruct_IMPL` uses for `cid` (`kernel_channel_group.c:299`, `kernel_channel.c:210`). The counter
  is system-wide and monotonic since module load (0x63e = 1,598 on the capture machine). A reimplementation
  must return a unique non-zero value; equality with the original is impossible to require.
* The tokens are consecutive across groups and equal the hardware ChID (see 3.2 for the allocation rule).
* The compute TSG carries no VA space; its VA space arrives through the context share. The copy TSGs carry
  the VA space directly and their channels use no context share.

## 1. Classes

Closed symbols for class definition, objCreate and destructor are in `rmapi-userspace.md` 2.5 and are not
repeated. "Match" column: how the closed constructor was tied to the public name in this study.

| Class | Constructor (closed = public) | Match established here |
|---|---|---|
| 0xa06c | `_nv039884rm` = `kchangrpapiConstruct_IMPL` | [D] structure: `KernelFifo+0x44a` test before storing `group+0x134` (engineType), zombie workaround test `+0x44e`, copy-constructor branch `_nv039886rm` |
| 0x9067 | `_nv040060rm` = `kctxshareapiConstruct_IMPL`; `_nv040055rm` = `kctxshareInitCommon_IMPL` | [A] `.rodata` string reference "kctxshareInitCommon_IMPL" at `.rodata+0x4c54c70` passed to the lock helper `_nv031478rm`; [A] check of 3.1 item 2 |
| 0xc36f | `_nv039920rm` = `kchannelConstruct_IMPL` | [D] strings "kchannelConstruct_IMPL", "_kchannelAllocHalData", "_kchannelDescribeMemDescsFromParams"; [A] field stores of 1.3 |
| 0xc3c0 | `_nv041197rm` = `kgrobjConstruct_IMPL` (with `_kgrAlloc` inlined), after `_nv019323rm` = `chandesConstruct_IMPL` | [D] string "kgrobjConstruct_IMPL" |
| 0xc3b5 | `_nv039843rm` = `kcectxConstruct_IMPL` (13 lines, returns 0), after `_nv019323rm` | [D] size; [S] the public body is `return NV_OK` |
| 0xc361 | `_nv059710rm` = `usrmodeConstruct_IMPL` | identity from the class table only (fifo.md 2.1) |
| 0x79 | `_nv026867rm` = `eventConstruct_IMPL` | identity from the class table only |

### 1.1 0xa06c KEPLER_CHANNEL_GROUP_A (TSG), `NV_CHANNEL_GROUP_ALLOCATION_PARAMETERS`, 20 bytes

| Off | Field | Compute group (#722) | Copy group (#840) | Written back | Use [S] |
|---|---|---|---|---|---|
| +0x00 | `hObjectError` | 0 | 0 | no | default error notifier for member channels that pass `hObjectError = 0` |
| +0x04 | `hObjectEccError` | 0 | 0 | no | same for ECC |
| +0x08 | `hVASpace` | 0 | 0x5c000038 | no | group VA space. 0 with device `vaMode = 2` (MULTIPLE_VASPACES, which the workload's device has): the group has **no** VA space and `vaspaceGetByHandleOrDeviceDefault` is not called |
| +0x0c | `engineType` (NV2080_ENGINE_TYPE) | 1 (GR0) | 0xb (COPY2) | no | see below |
| +0x10 | `bIsCallingContextVgpuPlugin` (u8 + pad) | 0 | 0 | no | copied only when SR-IOV is enabled |

| Topic | Requirement | Evidence |
|---|---|---|
| Parent | Device only (class table). `deviceGetByHandle(client, hParent)` failure gives 0x1f | [A] table; [S] |
| Locks | resource server takes the API lock read-only on alloc and the GPUs lock only on free (flags 0x2122); the constructor asserts the device GPU lock is **not** held (else 0x2f `NV_ERR_INVALID_LOCK_STATE`) and takes it itself (`rmDeviceGpuLocksAcquire`, module FIFO); closed: `_nv054100rm(gpu, 0, 0x80003)` | [S]; [D] |
| Validation order | (1) copy-ctor branch; (2) GPU lock; (3) share object `KernelChannelGroup` (0x240 bytes) allocated; (4) `gpuIsClassSupported` else 0x56; (5) client and device lookup else 0x1f; (6) `engineType` translated; stored in the group **only if** per-runlist channel RAM is supported in hardware (`KernelFifo+0x44a`, 0 on GV100) or MIG is in use; an invalid type is rejected (0x1f) only in that case; (7) without MIG a GR type other than GR0 gives 0x1f; (8) VA space lookup when `vaMode != 2` or `hVASpace != 0` (NULL result gives 0x40); (9) two context-buffer pools (`ctxBufPoolInit` on the heap) unless the client is RM-internal; (10) `kchangrpInit`; (11) dependant on the VA space ref; (12) interleave level MEDIUM; (13) internal alloc of class `KERNEL_GRAPHICS_CONTEXT` under the TSG; (14) zombie-subcontext workaround state for VEID 0 (`KernelFifo+0x44e` = 1 on GV100); after the lock is dropped: `ctxBufPoolReserve` for the GR buffer list when the group's engine type is GR | [S] order; [D] for (6) (`_nv039884rm` lines 130-132, 471-488) and (14) |
| Consequence of (6) on GV100 | `group+0x134` stays 0, so `kchangrpInit` computes `runlistId = kfifoGetDefaultRunlist(NULL engine)`; the real runlist is fixed later by the first engine object of the first channel (1.5, 1.6). The GR context-buffer reservation of step "after the lock" is keyed on the group's engine type and therefore does not run for the compute TSG on GV100 [I] from [S]+[D]; not executed | [D]+[S]+[I] |
| `kchangrpInit` (`kchangrpInit_IMPL`) | per-subdevice mask arrays; default runlist; **TSG id** from the CHID manager (`kfifoChidMgrAllocChannelGroupHwID`); default timeslice (`kfifoChannelGroupGetDefaultTimeslice`) and `kfifoChannelGroupSetTimeslice`; channel list; subcontext id heap `[0, maxSubctx)` and VA-space id heap; fault method buffers; insertion in the CHID manager's group tree; `tsgUniqueId` from the system counter (the source of the `cid` gaps, 0) | [S] |
| CPU state | `KernelChannelGroupApi` (0x158): `+0x138` group pointer, `hVASpace`, `hErrorContext`, `hEccErrorContext`, `hKernelGraphicsContext`, legacy context-share handles = 0. `KernelChannelGroup`: `+0x134` engineType, `+0x140` gfid, `+0x188` engine context descriptor, `+0x198` method buffers, `+0x228` vGPU-plugin flag, grpID, runlistId, timeslice, chanCount, `bLegacyMode = 0`, `bRunlistAssigned = 0` | [S] names; offsets [D]/[A] where they appear in 1.3, 2 and 7 |
| Hardware touch | **No BAR0 register.** One fault method buffer per runqueue (`kfifoGetNumRunqueues`): system memory, size `gpuGetCeFaultMethodBufferSize`, zeroed (`memmgrMemSet`), then mapped CPU-invisible into BAR2 (`kbusMapCpuInvisibleBar2Aperture`) = BAR2 page-table writes. The BAR2 VA later appears in RAMFC words 0x220/0x224 of every member channel (`0x2041000`, `0x2049000` for the traced kernel channels) | [S] `kernel_channel_group_gv100.c`; [T] values via fifo.md 3.5 |
| Free | `kchangrpapiDestruct_IMPL` first frees every channel that is a child of the TSG (internal `Free`), then `kchangrpDestroy`; free priority 1 | [S]; [A] table |

### 1.2 0x9067 FERMI_CONTEXT_SHARE_A, `NV_CTXSHARE_ALLOCATION_PARAMETERS`, 12 bytes

| Off | Field | Captured (#723) | Written back | Use |
|---|---|---|---|---|
| +0x00 | `hVASpace` | 0x5c000038 (externally owned space) | no | VA space of this subcontext |
| +0x04 | `flags` | 1 = `SUBCONTEXT_ASYNC` | no | 0 SYNC (VEID 0, fixed), 1 ASYNC (grows down), 2 SPECIFIED (`subctxId` is input), 3 ASYNC_PREFER_LOWER (grows up from 1; bit 31 of the reply reports success) |
| +0x08 | `subctxId` | 0 | **0x3f** | VEID. ASYNC allocates from the top of `[0, maxSubctx)`; 0x3f means `maxSubctx = 64` for this group |

| Topic | Requirement | Evidence |
|---|---|---|
| Parent | KernelChannelGroupApi only; `CliGetChannelGroup` failure gives 0x33 (`NV_ERR_INVALID_OBJECT_HANDLE`) | [A] table; [S] |
| Locks | GPU-group lock taken by the resource server (flags 0x1215c); `kctxshareInitCommon` returns 0x2f if the device GPU lock is not held (`_nv054098rm(gpu+0xc9c)`) | [S]; [D] |
| Validation order | group lookup; copy-ctor; client (0x1f); device (0x1f); VA space: legacy-mode group uses the group's space, else `vaspaceGetByHandleOrDeviceDefault(hVASpace)`; NULL space gives 0x40; share object `KernelCtxShare`; `kctxshareInitCommon`; dependants: VA space ref -> context share, and KernelGraphicsContext ref -> context share | [S] |
| **Externally owned space needs a page directory** | in `kctxshareInitCommon`, when the space is externally owned and `vaspaceGetPageDirBase(vas, gpu)` is NULL the allocation fails with **0x40** (`NV_ERR_INVALID_STATE`). So `UVM_REGISTER_GPU_VASPACE` (SetPageDirectory) must precede the context share | **[A]** `_nv040055rm`: `call *0xb8(vtbl)`; `test al`; then `call *0xd0(vtbl)` with (vas, gpu); `test rax; je` -> log id 0x193 -> `mov $0x40,%r9d` -> exit. [S] same logic |
| VEID allocation | `pSubctxIdHeap->eheapAlloc` with the flag of the table above, size 1; then the VA space gets a `vaSpaceId` from the second heap (grows up; one id per distinct VA space, refcounted in `vaSpaceMap`) | [S] |
| `kctxshareInit_HAL` | per-chip step after the ids are chosen. The GV100 body was **not read** in this study; fifo.md 3.7 lists "none" for hardware at context-share allocation | not done; [T]-level statement from fifo.md |
| CPU state | `KernelCtxShareApi` (0x148): `hVASpace`, `pShareData`; `KernelCtxShare`: `pVAS`, `subctxId`, `vaSpaceId`, group, flags | [S] |
| Free | freeing the context share while channels exist: each channel is a dependant of the context share (1.3), so the resource server invalidates those channels first (rule in `rmapi-implementation-notes.md` 9.5) | [S] + [E] rule |

### 1.3 0xc36f VOLTA_CHANNEL_GPFIFO_A, `NV_CHANNEL_ALLOC_PARAMS`, 368 bytes (0x170)

| Off | Field | Compute ch 0 (#738) | Copy ch 8 (#844) | Out | Use |
|---|---|---|---|---|---|
| +0x00 | `hObjectError` | 0x5c00005f (4 KiB class 0x3e) | 0x5c000083 | no | error notifier; 0 falls back to the TSG's |
| +0x04 | `hObjectBuffer` | 0x5c00005b | 0x5c00005b | no | "no longer used" [S]; not read by the public constructor |
| +0x08 | `gpFifoOffset` u64 | 0x200400000 | 0x200418000 | no | **GPU virtual address** of the GPFIFO in the channel VA space (RAMFC GP_BASE) |
| +0x10 | `gpFifoEntries` | 0x400 | 0x400 | no | RAMFC GP_BASE_HI bits 20:16 = log2 = 10 |
| +0x14 | `flags` (NVOS04) | 0 | 0 | privileged callers get bit 5 set (`orl $0x20,0x14(%rbx)` at two sites [A]); a user client's value is unchanged [O] | CHANNEL_TYPE must be PHYSICAL (0) else 0x56; bit 4 runqueue; bits 29:28 legacy subcontext thread; bit 31 skip ctx buffer alloc |
| +0x18 | `hContextShare` | 0x5c00005a | 0 | no | |
| +0x1c | `hVASpace` | 0 | 0 | no | must be 0 under a TSG |
| +0x20 | `hUserdMemory[8]` | [0] = 0x5c00005b | [0] = 0x5c00005b | no | client USERD memory per subdevice; 0 selects the preallocated BAR1 USERD |
| +0x40 | `userdOffset[8]` u64 | [0] = 0x2000 | [0] = 0x1a000 | no | byte offset inside `hUserdMemory[0]` |
| +0x80 | `engineType` | 0 | 0 | no | compared with the group only with per-runlist channel RAM (not GV100) |
| +0x84 | `cid` | 0 | 0 | **0x63e / 0x647** | system-wide unique channel id |
| +0x88 | `subDeviceId` | 0 | 0 | no | |
| +0x8c | `hObjectEccError` | 0 | 0 | no | |
| +0x90..+0xef | `instanceMem`, `userdMem`, `ramfcMem`, `mthdbufMem` (4 x 24 bytes) | 0 | 0 | no | reserved (GSP/SR-IOV) |
| +0xf0 | `hPhysChannelGroup` | 0 | 0 | zeroed | reserved |
| +0xf4 | `internalFlags` | 0 | 0 | zeroed | reserved; privilege comes from the caller's level, not from here, outside GSP |
| +0xf8, +0x110 | `errorNotifierMem`, `eccErrorNotifierMem` | 0 | 0 | zeroed | reserved |
| +0x128, +0x12c | `ProcessID`, `SubProcessID` | 0 | 0 | zeroed | reserved |
| +0x130..+0x167 | `encryptIv[3]`, `decryptIv[3]`, `hmacNonce[8]` | 0 | 0 | zeroed | confidential compute |
| +0x168 | `tpcConfigID` | 0 | 0 | no | |

Validation and construction order (public order [S]; closed deviations marked):

| # | Step | Failure status | Evidence |
|---|---|---|---|
| 1 | caller must hold the API lock (else RTD3 path) | 0x2f | [S]; [D] `_nv054248rm`/`_nv054240rm` select RM API interface 3 or 4 |
| 2 | `flags` CHANNEL_TYPE == PHYSICAL | 0x56 | [S] |
| 3 | field init: `refCount = 1` (`+0x288`), `bIsContextBound = 0` (**`+0x28e`**), `bSkipCtxBufferAlloc = flags >> 31` (`+0x3a0`), `cid = ++OBJSYS.currentChannelUniqueId` (`lock xadd` on `OBJSYS+0x180`; stored at `+0x3ac` and at params `+0x84`), `runqueue = (flags >> 4) & 1` (`+0x3c0`) | - | **[A]** `_nv039920rm` +0x15d..+0x1d0 |
| 4 | Device ancestor; reserved output fields zeroed | assert | [S] |
| 5 | privilege from the caller: kernel -> KERNEL, admin client -> ADMIN (both also set `flags` bit 5 in the reply), else USER | - | [S] |
| 6 | `hContextShare != 0 && hVASpace != 0` | 0x1f | [S] |
| 7 | parent is a TSG? If not (parent Device): `hContextShare` must be 0 (0x1f) and RM allocates a TSG itself with the channel's `hVASpace`/`engineType` (`bAllocatedByRm`). If it is: `hVASpace` must be 0 (0x1f) | 0x1f | [S] |
| 8 | scrubber-skip flag policy against the group's channel buffer pool; `ctxBufPoolReserve` of one instance block (`kfifoGetInstMemInfo`) | 0x1f | [S] |
| 9 | device GPU lock taken | | [S] |
| 10 | error notifier: `hObjectError` or the TSG's. Lookup as Memory: non-virtual memory -> type MEMORY with the object's memdesc (the workload's case); virtual memory -> needs an existing DMA mapping with a kernel mapping (0x40 otherwise); else as ContextDma; not found -> 0x57. On success the notifier's ref gets the channel as **dependant** | assert only (`NV_ASSERT_OK`); the construction continues with no notifier if the lookup fails | [S] |
| 11 | subcontext mode consistency: a non-empty group in legacy mode rejects `hContextShare != 0`; a non-empty group in subcontext mode rejects `hContextShare == 0` | 0x1f | [S] |
| 12 | context share: must be of class KernelCtxShareApi and its parent must be this TSG (0x36 `NV_ERR_INVALID_OBJECT_PARENT`). Without one: `kchangrpapiSetLegacyMode` creates SYNC and ASYNC legacy shares in the group's VA space and the channel uses one by `flags` 29:28 | 0x36, or the lookup status | [S] |
| 13 | `pVAS = ctxshare->pShareData->pVAS` must be non-NULL | 0x31 | [S] |
| 14 | `runlistId = kfifoGetDefaultRunlist(channel engineType)` (NULL on GV100: per-runlist CHRAM is off) | - | [S] |
| 15 | **ChID** `kchannelAllocHwID` (`_nv039911rm`): see 3.2 | status of the heap | [S]; [D] call position |
| 16 | `_kchannelAllocOrDescribeInstMem`: HAL data (`KernelChannel+0x290[sd]`, 0x18-byte record); USERD descriptor (below); `kchannelAllocMem` = instance block from the group's channel buffer pool | | [S]; [D] strings |
| 17 | `kchangrpAddChannel` (`_nv039846rm`); if the group already has a runlist, `kfifoRunlistSetId` (`_nv040415rm`) | 0x40 on conflict | [S]; [D] |
| 18 | `kchannelAllocChannel_HAL` = slot `KernelChannel+0x1b0`. **Closed, RM variant 2 (GV100): `_nv039910rm`**: copies the 0x170 parameter bytes into a 0x178 block, appends the client handle, and issues an internal `Alloc` of class **0xc572** (`PHYSICAL_CHANNEL_GPFIFO`) into the handle slot `KernelChannel+0x258`; the object (class id 0x781dc9, ctor `_nv019338rm`) lands at `KernelChannel+0x260`; missing object -> 0x31 | status of the physical ctor | [A] the indirect call `call *0x1b0(%r12)` with (channel, params) at `_nv039920rm`+0x1d53; [D] slot binding in `_nv005907rm` and body of `_nv039910rm` |
| 19 | USERD length; GPU accounting | | [S] |
| 20 | dependants: VA space (if `hVASpace`), **context share -> channel**, **KernelGraphicsContext -> channel**, RM-allocated TSG | | [S] |
| 21 | `_kchannelNotifyOfChid`: only when the notifier is a ContextDma (not the workload's case) | | [S] |
| 22 | on any failure: dependants removed, group membership undone, HAL data freed, pool reservation released, ChID freed | | [S] |

Physical channel construction (closed only, all [D] unless marked; this is where the hardware-visible state is made):

| Order | Code | Effect | Dossier / trace |
|---|---|---|---|
| a | `_nv019338rm`: looks the KernelChannel up by handle and class 0x5d8d70, copies IVs, registers with the scheduling object `OBJFIFO+0x860` (`_nv021390rm`) | CPU state | fifo.md 2.1 |
| b | `_nv019368rm` -> `_nv019335rm` (lock-name string "channelCommitPdb_GM107"): maps the instance block (`_nv043739rm`), `_nv040832rm` writes the page-directory words for the channel's VA space and subcontext, flush | instance block 0x200/0x204 (PDB), 0x208 (limit), 0x298/0x29c (valid mask), 0x2a0+16*VEID (subcontext PDB), invalid entries 1/1 | fifo.md 3.5 second table |
| c | `_nv040209rm` + map + `_nv028300rm` (RAMFC, 0x200 bytes zeroed then the slot sequence) | RAMFC words 0x48/0x4c GP_BASE(+log2 entries), 0x00/0x14 = 0, 0x10 = 0xface, 0x84, 0x94, 0x30, 0xf8, 0xe8 = ChID, 0xe4, 0xfc/0x218 = VEID, 0xf4, 0x220/0x224 method buffer, 0xac | fifo.md 3.5 (oracle `reports/native-fifo-oracle.json`) |
| d | USERD clear `_nv040419rm` = `kfifoSetupUserD_GM107` (`memmgrMemSet(userd memdesc, 0, 0x200)`), skipped only when the USERD descriptor has flag 0x100 **and** is system memory (address space 1) under a caller condition; never skipped for framebuffer USERD | 512 zero bytes written into the **client's** class 0x40 allocation at `userdOffset` | [D] `_nv019368rm` lines 64-76; [S] public body |
| e | slot `OBJFIFO+0x3a0` `_nv027749rm` | RAMFC 0x08/0x0c USERD address and target | fifo.md 3.5 |
| f | engine context commit `_nv040013rm` + `_nv019334rm`, only when the VA space is **not** externally owned (vtable `+0x1a0` false) and a context VA exists | skipped for the workload's channels | [D] lines 85-106 |
| g | `_nv028267rm(gpu, fifo, &channel, 1, 1, 0, 0, 0)` only when the fifth argument of `_nv019368rm` is set | not determined which callers set it (open question 5) | [D] |

No BAR0 register write was seen in fifo.md's transcript reading for a channel allocation before the schedule
(fifo.md 3.7: "BAR2 writes of 3.5"); the first registers are the bind/enable of the schedule (2.4).

USERD descriptor (`kchannelCreateUserdMemDescBc_GV100` -> `kchannelCreateUserdMemDesc_GV100`) [S]:

| Check | Result |
|---|---|
| `hUserdMemory[0] == 0` | preallocated USERD (BAR1 block at 0x2254 base), `bClientAllocatedUserD = 0` |
| handle is not a `Memory` object | `NV_ERR_OBJECT_NOT_FOUND` (0x57) |
| memory has `MEMDESC_ALLOC_FLAGS_PROTECTED` | 0x29 `NV_ERR_INVALID_FLAGS` |
| `addr = memdescGetPhysAddr(mem, AT_GPU, userdOffset)`; `addr_lo >> userdShift` and `addr_hi` must fit `NV_PPBDMA_USERD_ADDR` / `_HI_ADDR` | 0x1e `NV_ERR_INVALID_ADDRESS` |
| sub-descriptor of `userdSize` bytes at `userdOffset` (parent page size forced to 4 KiB for the call, then restored) | takes a reference on the parent descriptor (`memdescCreateSubMem` -> `memdescAddRef`) |
| memory alignment non-zero and below the USERD alignment | 0x1e |
| dependant on the memory ref | **only for OsDescMemory (class 0x71)**; not for class 0x40 or 0x3e |

### 1.4 0xc3c0 VOLTA_COMPUTE_A, `NV_GR_ALLOCATION_PARAMETERS`, 16 bytes (optional)

| Off | Field | Captured (#740) | Written back |
|---|---|---|---|
| +0x00 | `version` | 0 | no |
| +0x04 | `flags` | 0 | no |
| +0x08 | `size` | 0x68d1c870 | no |
| +0x0c | `caps` | 0x00007ffd | no |

The last two words are identical in all 8 records and equal a user stack address (the 0x80170d record just
before carries pointer 0x7ffd68d1c84c): libcuda does not initialise them [I]. A reimplementation must not
validate `size`/`caps`. [O]

| Topic | Requirement | Evidence |
|---|---|---|
| Parent | KernelChannel only (0x36) | [A] table; [S] |
| `chandesConstruct_IMPL` (`_nv019323rm`) | debugger active -> 0x03 `NV_ERR_BUSY_RETRY`; class descriptor by class id (0x22 `NV_ERR_INVALID_CLASS`); engine object must exist; stores `pKernelChannel`, `externalClassId`, `engDesc`; **`kfifoRunlistSetIdByEngine(channel, engDesc)`** (binds the channel and, for the first channel or an unassigned group, the TSG to the engine's runlist; a different runlist on an already set channel gives 0x40); `kchannelRegisterChild` | [S] |
| `kgrobjConstruct_IMPL` | dependant KernelGraphicsContext -> object; route to KernelGraphics; `_kgrAlloc`: static info must exist and the GPC mask be non-zero (0x1a); `kgrobjSetComputeMmio`; `kgraphicsInitializeDeferredStaticData` (FECS size discovery if not done); `kgraphicsAllocKgraphicsBuffers` + `kgrctxAllocCtxBuffers` + `kgrctxMapCtxBuffers` when RM manages the context buffers; object count; `kgrobjPromoteContext` | [S]; [D] same call sequence in `_nv041197rm` (`_nv041209rm`, `_nv041031rm`, `_nv041001rm`, `_nv041075rm`, `_nv041132rm`) |
| Externally owned VA space (the workload) | `kgrctxMapCtxBuffers` returns OK without mapping; the promote-entry builder adds nothing ("RM is not responsible for promoting the buffers when UVM is enabled"); the PM buffer is pre-allocated here because UVM registration needs every buffer to exist at allocation time. Mapping and promotion happen at `UVM_REGISTER_CHANNEL` (uvm.md 3.2, control 0x2080012b) | [S] `kernel_graphics_context.c:1614, 1884, 2535` |
| Golden context | given as established by the parent task: created on the first GR object allocation (graphics.md 3.6, transcript 169469-177784). With the row above, [S] alone would place the first physical promote at the UVM bind for an externally owned space; which of the two the closed driver does for the UVM-owned case is open question 1 | graphics.md; [S]; open |
| Hardware touch | FECS size queries (deferred static data, first object only), context buffer allocation (MAIN 0x111800, PATCH, PM 0xb300 per group; global buffers once), and the golden creation of graphics.md 3.6 when it happens here (5,455 PGRAPH writes, FECS methods 3, 9, 1, CE copy of 274 pages) | graphics.md 3.5-3.7 [T] |
| Reply to 0x20801218 afterwards | 0xea7000 total (2.7) | [O] |

### 1.5 0xc3b5 VOLTA_DMA_COPY_A, `NVB0B5_ALLOCATION_PARAMETERS`, 8 bytes (optional)

| Off | Field | Compute group (#742) | Copy groups (#846 ...) | Written back |
|---|---|---|---|---|
| +0x00 | `version` | 0 | 0 | no |
| +0x04 | `engineType` | 1 | 2 .. 7 (one value per group) | no |

| Topic | Requirement | Evidence |
|---|---|---|
| Engine selection | `kceGetEngineDescFromAllocParams`: version 0 -> `engineType` is the **CE index** (not an NV2080 type); version 1 -> NV2080 engine type; then `ceIndexFromType(device, RM_ENGINE_TYPE_COPY(index))`; unknown -> `ENG_INVALID` -> 0x22 | [S] |
| Captured mapping | index 1 -> engine 0xa (COPY1) on the compute channels, which already sit on the GR runlist through 0xc3c0; index n -> engine 9 + n = the group's `engineType` (0xb..0x10) on the copy channels | [O] 0x906f0101 replies |
| Constructor | `chandesConstruct_IMPL` as in 1.4 (runlist binding by the CE's engine descriptor), then `kcectxConstruct_IMPL` = no-op | [S]; [D] |
| Why COPY1 for compute channels | the object's runlist must equal the channel's (0x40 otherwise); fifo.md 2.5 has two more engines on runlist 0 besides GR (FIFO tags 13 and 14) | [S] rule + fifo.md [T]; the identity "tag 13/14 = COPY0/COPY1" is [I] |
| Hardware touch | none at allocation | [S] |
| Free | `kcectxDestruct` -> `chandesIsolateOnDestruct` (monolithic only): the channel is isolated (disabled/preempted) before the object goes; body not read | [S] name only |

### 1.6 0xc361 VOLTA_USERMODE_A, no parameters

| Topic | Requirement | Evidence |
|---|---|---|
| Parameters | `pAllocParams = NULL`, size 0 (class table: 0, optional). The public code reads parameters only for class >= HOPPER_USERMODE_A | [O] #77; [S] |
| Parent | Subdevice | [A] table |
| Constructor | `memConstructCommon(memory, NV01_MEMORY_LOCAL_PRIVILEGED, pKernelFifo->pRegVF)` + `memdescAddRef`: the object **is a Memory object** whose descriptor is the register-memory descriptor built at KernelFifo InitLocked (`kfifoConstructUsermodeMemdescs_GV100` = `_nv040247rm`), BAR0 offset 0x810000, 64 KiB | [S]; fifo.md 3.1 |
| Controls | none exported (0 methods) | [A] table |
| Use | `0xd01` then `RM_MAP_MEMORY` of 0x10000 bytes, mmap with `PROT_WRITE` on the device node; userspace writes the work-submit token to `+0x90` (`0x810090`) | rmapi-userspace.md 3.3 [O] |
| Hardware touch | none in the kernel; the doorbell write is done by userspace | [S] |
| Dependency | FIFO InitLocked (register descriptor), BAR0 mmap support | |

### 1.7 0x79 NV01_EVENT_OS_EVENT: section 5.

## 2. Controls issued on these objects

Handler symbols, flags and sizes are from `rmapi-userspace.md` 3.5 ([A] table decode). All records returned
status 0 [O].

### 2.1 0x80170d NV0080_CTRL_CMD_FIFO_GET_CHANNELLIST (Device, `_nv022183rm`, 24 bytes, 32 calls)

| Off | Field | Captured (#739) | Reply |
|---|---|---|---|
| +0x00 | `numChannels` | 1 | unchanged |
| +0x08 | `pChannelHandleList` (user pointer) | 0x7ffd68d1c84c | unchanged; points at one u32 = the channel handle just allocated |
| +0x10 | `pChannelList` (user pointer) | 0x7f8e005a9098 | unchanged; the kernel writes one u32 **ChID** there |

| Topic | Requirement | Evidence |
|---|---|---|
| Embedded pointers | the RM API layer copies `numChannels * 4` bytes in from `pChannelHandleList` (no copy-out) and copies `numChannels * 4` bytes out to `pChannelList`; the top-level 24 bytes are returned with the user pointers restored. A reimplementation needs `copy_from_user`/`copy_to_user` of nested buffers for this command | [S] `embedded_param_copy.c:291, 826` |
| Handler | `numChannels == 0` -> 0x1f; per handle `CliGetKernelChannel(client, handle)`: found -> `ChID`, else `0xffffffff` (INVALID_CHANNEL); always returns OK | [S] |
| Value | the capture does not contain the nested buffers; by [S] the value equals the token of 2.3 (0x10 + n) | [O] absence; [S] |
| State / hardware | reads `KernelChannel+0x274`; flags 0x109: no GPUs lock, API lock read-only; no hardware | [A] flags; fifo.md 2.4 |

### 2.2 0x906f0101 NV906F_CTRL_GET_CLASS_ENGINEID (KernelChannel, `_nv039929rm`, 16 bytes, 40 calls)

| Off | Field | In | Out for 0xc3c0 | Out for 0xc3b5 (compute / copy group k) |
|---|---|---|---|---|
| +0x00 | `hObject` | engine object handle | same | same |
| +0x04 | `classEngineID` | 0 | 0xc3c0 | 0xc3b5 |
| +0x08 | `classID` | 0 | 0xc3c0 | 0xc3b5 |
| +0x0c | `engineID` (NV2080 type) | 0 | 1 | 0xa / 0xb..0x10 |

Handler [S]: `hObject == 0` -> 0x57; `hObject == hClient` -> 0x1f; `kchannelGetClassEngineID_GM107`: child
lookup among the channel's descendants (failure status returned), `classEngineID = classID = external class`
on GV100 (no engine tag in the upper bits [O]), `gpuXlateEngDescToClientEngineId(engDesc)`. Pure CPU state:
the `resourceDesc.engDesc` stored by `chandesConstruct`. libcuda uses `classEngineID` as the operand of the
`SET_OBJECT` method (subchannel binding) [I].

### 2.3 0xc36f0108 NVC36F_CTRL_CMD_GPFIFO_GET_WORK_SUBMIT_TOKEN (KernelChannel, `_nv039941rm`, 4 bytes, 32 calls)

| Off | Field | In | Out |
|---|---|---|---|
| +0x00 | `workSubmitToken` | 0 | 0x10 + n (n = creation index), = ChID |

| Topic | Requirement | Evidence |
|---|---|---|
| Token | `kfifoGenerateWorkSubmitToken` (`_nv040267rm`) with the group's vGPU-plugin byte (`group+0x228`); GV100 leaf `KernelFifo+0x1c8` `_nv040265rm` returns the ChID (no runlist bits) | [A] call and arguments in `_nv039941rm`; leaf from fifo.md 3.7 [E] |
| Errors | channel without group api or group -> 0x40 | [A] |
| **Side effect: a write into the error notifier** | the handler tail-calls `_nv040028rm(channel, notifyIndex[1] = *(channel+0x38c), token, 0, 0xffff)` = `kchannelUpdateNotifierMem`: if the channel has a notifier descriptor (`channel+0x208`) of at least `(index+1)*16` bytes it writes `NvNotification[index]`: timestamp (8 bytes, `tmrGetCurrentTime`), `info32 = token`, `info16 = 0`, `status = 0xffff`. Default index 1 (`NV_CHANNELGPFIFO_NOTIFICATION_TYPE_WORK_SUBMIT_TOKEN`), so **bytes 0x10..0x1f of every channel's 4 KiB notifier** | **[A]** tail jump with `esi=[r13+0x38c]`, `edx=[rbx]`, `ecx=0`, `r8d=0xffff`; [D] body of `_nv040028rm` equals the public function line for line |
| Access path of that write | `memdescGetKernelMapping` (`_nv043713rm`) if the descriptor has one, else `memmgrMemBeginTransfer(.., 16, SHADOW_ALLOC)` / `EndTransfer` (`_nv044025rm`/`_nv044031rm`); failure -> 0x40 | [D]+[S] |
| Consequence | the memory slice must give the channel code kernel write access to a class 0x3e allocation **at this control**, i.e. during context creation, not only on errors | |

### 2.4 0xa06c0101 NVA06C_CTRL_CMD_GPFIFO_SCHEDULE (TSG, `_nv039890rm`, 3 bytes, 7 calls)

| Off | Field | Captured | Out |
|---|---|---|---|
| +0 | `bEnable` | 1 | same |
| +1 | `bSkipSubmit` | 0 | same |
| +2 | `bSkipEnable` | 0 | same |

| Order | Step | Evidence |
|---|---|---|
| 1 | group pointer NULL -> 0x31; class lookup | [D] |
| 2 | **every member channel must be schedulable, else 0x40** before anything else is done. `kchannelIsSchedulable` (`_nv040005rm`): VF group -> yes; channel VA space must be an OBJGVASPACE (else assert, no); if the space is externally owned (vtable `+0x1a0`) **and** the channel's engine is GR (`engDesc >> 8 == 0xd334df`) **and** `bIsContextBound` (`channel+0x28e`) is 0 -> **not schedulable** | **[A]** both functions: `_nv039890rm`+0x88..+0xbe (loop over list nodes, `test al,al`, `mov $0x40,%eax`) and the whole of `_nv040005rm` |
| 3 | runlist: start from the group's; channels with a runlist already set must agree; else default runlist of the group's engine type (`_nv040293rm(gpu, fifo, group+0x134)`); channels without one get it (`_nv040415rm`) | [S]; [D] |
| 4 | internal control 0xa06c0201 (`_nv039891rm` -> `_nv028266rm` -> `_nv028268rm`/`_nv028267rm`): per channel bind `0x800000+8*chid = 0x80000000 | target << 28 | inst >> 12`, enable (R `0x800004+8*chid`, W `| 0x400`, read back), runlist membership add; then TLB invalidate, runlist entries (TSG header `0x80030001, count, tsgid` + 16-byte channel entries with USERD and instance addresses) written into the alternate runlist buffer, W `0x2270`, W `0x2274 = runlist << 20 | length`; runlist event `0x2100` bit 30 serviced (R/W `0x2a00`) | fifo.md 3.4, 3.7 [D]; [T] 167231-167351 (kernel channels), 177785-177799 (GR channel 2) |

What sets `bIsContextBound`: only `nvGpuOpsBindChannelResources` (`nv_gpu_ops.c:10907`; cleared at 10969 in
`nvGpuOpsStopChannel` after the STOP_CHANNEL control) [S]. So for the compute group the eight `UVM_REGISTER_CHANNEL` calls are a hard precondition
of the schedule. Copy channels pass the test without it (engine is not GR), but uvm.md 3.4 notes that UVM
sets the flag for them too.

### 2.5 0xa06c0103 NVA06C_CTRL_CMD_SET_TIMESLICE (TSG, `_nv039899rm`, 8 bytes, 1 call)

| Off | Field | Captured (#1183, compute TSG) |
|---|---|---|
| +0 | `timesliceUs` u64 | 0x800 (2,048 us) |

Handler [S]: group NULL -> 0x31; class check; internal control 0xa06c0202 (`_nv039893rm`) to the physical
side. Physical effect [D]/[E] (fifo.md 3.4, 3.5 row 7, `fifo/timeslice.rs`): the group's timeslice is
re-registered with the per-runlist owner and the TSG header word 0 (`TIMESLICE_TIMEOUT`/`SCALE`, default
`0x80030001`) changes on the next runlist write; whether the control itself resubmits the runlist was not
read (open question 6). `kfifoChannelGroupSetTimeslice` [S]: below `kfifoRunlistGetMinTimeSlice` -> 0x56
(`NV_ERR_NOT_SUPPORTED`); otherwise stores the value and calls `kfifoChannelGroupSetTimesliceSched`.

### 2.6 0xa06c0105 NVA06C_CTRL_CMD_PREEMPT (TSG, `_nv039895rm`, 8 bytes, 1 call, teardown)

| Off | Field | Captured (#1220) |
|---|---|---|
| +0 | `bWait` | 1 |
| +1 | `bManualTimeout` | 0 |
| +4 | `timeoutUs` | 0 |

Flags 0x10248 (routed to physical RM): the public tree has only the routing stub; the closed body was not
read here. Hardware effect per fifo.md 3.4: W `0x2634 = 0x01000000 | tsgid`, then the pending/idle wait
(`_nv040364rm`, `_nv028338rm`; `fifo/preempt.rs` covers the runlist variant, the TSG wait is fifo.md open
question 9). [T] examples: `0x1000000` (140996), `0x1000002` (169471). `bManualTimeout = 1` bounds
`timeoutUs` by 1,000,000 [S] header.

### 2.7 0x20801218 NV2080_CTRL_CMD_GR_GET_CTX_BUFFER_SIZE (Subdevice, `_nv058163rm`, 16 bytes, 8 calls)

| Off | Field | In (#745) | Out |
|---|---|---|---|
| +0 | `hChannel` | 0x5c000060 (each compute channel in turn) | same |
| +8 | `totalBufferSize` u64 | 0 | 0xea7000 |

Handler [S]: needs API and GPU lock (0x2f); route by channel; `CliGetKernelChannel`; `kgrctxFromKernelChannel`;
`kgrctxGetBufferCount`; `kgrctxGetCtxBufferInfo` (the buffers must already be allocated: this is why it
follows the 0xc3c0 allocation); sum of `ALIGN_UP(size, alignment)` plus one extra `alignment` each time the
alignment changes between consecutive buffers. The value is the size of the VA range libcuda then hands to
`UVM_REGISTER_CHANNEL` (`base = 0x205600000`, `length = 0xea7000` in #828-#835; zero for copy channels) [O].
State read: per-group context buffer descriptors and the global buffer set (graphics.md 3.5, 3.7). No
hardware. Reproducing 0xea7000 requires the buffer list (sizes and alignments) of this board.

### 2.8 0x20801210 NV2080_CTRL_CMD_GR_SET_CTXSW_PREEMPTION_MODE (Subdevice, `_nv058205rm`, 32 bytes, 1 call)

| Off | Field | Captured (#1182) |
|---|---|---|
| +0x00 | `flags` | 1 (CILP field valid; GFXP ignored) |
| +0x04 | `hChannel` | 0x5c000059 = **the TSG handle** |
| +0x08 | `gfxpPreemptMode` | 0 |
| +0x0c | `cilpPreemptMode` | 2 (`COMPUTE_CILP`) |
| +0x10 | `grRouteInfo` (16 bytes) | 0 |

Flags 0x10348 (routed to physical). No body for this handler was found in the public tree (grep of
`src/kernel/gpu/gr`), and the closed body `_nv058205rm` was not read. What is established is only [O]: the
handle passed is the TSG, the reply is unchanged, status 0. State written and hardware effect: open question 7.

### 2.9 Class 0x83de GT200_DEBUGGER and 0x83de0309

| Item | Requirement | Evidence |
|---|---|---|
| Alloc parameters (12 bytes, #1157) | `hDebuggerClient_Obsolete = 0`, `hAppClient = 0xc1d00363` (the client itself), `hClass3dObject = 0x5c000061` (first 0xc3c0 object); nothing written back | [O]; [S] `cl83de.h` |
| Parent in the envelope | device (free record #1214 names the client as parent field) | [O] |
| Constructor `_nv042280rm` = `ksmdbgssnConstruct_IMPL` | params NULL -> 0x1f; `hAppClient == 0` -> own client; app client lookup; `hClass3dObject` must resolve in the app client to a GR object (0x36 otherwise); security-token match between caller and app client; dual-client lock (class flags 0xe173); the session becomes dependent on the GR object | [S] (first 45 lines read only) |
| 0x83de0309 `NV83DE_CTRL_CMD_DEBUG_SET_EXCEPTION_MASK` (`_nv042297rm`, 4 bytes) | `exceptionMask = 0x3a` = TRAP (2) + INT (8) + CILP (0x10) + PREEMPTION_STARTED (0x20); reply unchanged | [O]; [S] bit names |
| Effect | routed to physical (flags 0x10248); the public handler name ends in `_fcf1ac` (a generated stub), so the body exists only in the closed object and was not read. Per name: per-context SM exception enable mask, applied through the GR context (graphics side) | not done |
| The four 0x79 events on the 0xc3c0 object follow the session allocation | section 5 | [O] |

## 3. Ordering constraints

### 3.1 What must exist before what

| # | Constraint | Violation result | Evidence |
|---|---|---|---|
| 1 | Device with `vaMode = 2`, channel VA space (0x90f1, externally owned) and `UVM_REGISTER_GPU_VASPACE` before the context share | 0x9067 fails with 0x40 when the externally owned space has no page directory | **[A]** 1.2 |
| 2 | TSG before context share and before channels (parent rule) | resource server parent check | [A] class table |
| 3 | GPFIFO/USERD memory (class 0x40) before the channel: the USERD handle is resolved at channel allocation and its physical address goes into RAMFC and later into the runlist entry. Its CPU mapping (BAR1) and its UVM mapping at `gpFifoOffset` are **not** needed by the channel constructor: `gpFifoOffset` is only copied into RAMFC GP_BASE | 0x57 for a missing USERD handle | [S]; [O] order #724-#729 then #738 |
| 4 | Error notifier (class 0x3e) before the channel; the constructor only records it and adds the dependant, but 0xc36f0108 writes into it | assert + channel without notifier | [S]; [A] 2.3 |
| 5 | Compute channels: `hContextShare` set, `hVASpace = 0`, TSG `hVASpace = 0`. Copy channels: `hContextShare = 0`, TSG `hVASpace` = the channel VA space; the first channel puts the group in legacy mode (RM creates internal context shares SYNC = VEID 0 and ASYNC = VEID 1 in the group's VA space) | 0x1f for mixed use inside one group | [S] steps 6, 7, 11, 12 of 1.3 |
| 6 | Engine object before the schedule: on GV100 the first engine object fixes the channel's and the group's runlist (`kfifoRunlistSetIdByEngine`). Without one, the schedule falls back to the default runlist of a NULL engine type | wrong runlist [I] | [S]+[D] 1.1 |
| 7 | Within a compute channel: 0xc3c0 before 0xc3b5(COPY1); both resolve to runlist 0 | 0x40 if the second object's runlist differs | [S] |
| 8 | 0x20801218 after 0xc3c0 (context buffers must exist) | handler status | [S] |
| 9 | `UVM_REGISTER_CHANNEL` for every GR channel before 0xa06c0101 | schedule fails with 0x40 | **[A]** 2.4 |
| 10 | OS event: `REGISTER_FD`, then `ALLOC_OS_EVENT(hClient, fd)`, then class 0x79 with `data = fd` on that same fd | 0x79 fails with 0x57 when no OS event record `(hClient, fd)` exists | [S] `osUserHandleToKernelPtr`; section 5 |
| 11 | 0x83de after the first 0xc3c0 object; its events after it | 0x36 | [S] |
| 12 | 0x20801210 (CILP) and 0xa06c0103 after the group is scheduled in the capture; no rule found that requires it | - | [O] only |

### 3.2 Identifier allocation

| Id | Rule | Evidence |
|---|---|---|
| ChID (= work-submit token on GV100) | `kfifoChidMgrAllocChid`: global heap `[0, numChannels)` (0x2008 = 0x1000 on this board, fifo.md), mode GROW_UP, size 1. Owner isolation is on when preallocated USERD is enabled (`bDisablePreAllocatedUserD = 0` on GV100), with granularity `RM_PAGE_SIZE / userdSize = 4096 / 512 = 8`: a block of 8 consecutive ids can only be shared by channels with the same isolation id `(domain, processID, subProcessID)`; domain is HOST_KERNEL for kernel-privileged channels, HOST_USER for a process. **So: lowest free id whose 8-block is free or already owned by the same process** | [S] `kernel_fifo.c` (`_kfifoChidMgrAllocChidHeaps`, `kfifoChidMgrAllocChid_IMPL`, `_kfifoUserdOwnerComparator`) |
| Capture | 0x10..0x2f, consecutive over all seven groups: one process, four 8-blocks. Start 0x10 = blocks 0 and 1 (ids 0..0xf) were owned by another isolation id at that time: kernel channels of that GPU (RM's own and UVM's) [I]. The count of kernel channels alive on the Rust driver's GPU decides the first user token; it is not a constant | [O]; [I] |
| TSG id (grpID) | `kfifoChidMgrAllocChannelGroupHwID`; rule not read (fifo.md shows kernel groups 0, 2 in runlist headers and preempt words) | [S] name; open question 4 |
| VEID | 1.2: ASYNC from the top (0x3f), SYNC = 0. Legacy-mode groups (the six copy groups): `kchangrpapiSetLegacyMode` requires an empty subcontext heap (0x40 otherwise), sets `bLegacyMode`, and allocates internal 0x9067 objects with `hVASpace = 0`: SYNC (VEID 0) and, when more than one subcontext exists, ASYNC (asserted VEID 1). A channel with `flags` 29:28 = 0 (all captured channels) uses the SYNC share, VEID 0 | [S]; [O] |
| `cid`, `tsgUniqueId` | one system-wide atomic counter (`OBJSYS+0x180`), pre-incremented | [A] 1.3 step 3; [S] |
| Runlist | GR group: runlist 0. Copy groups: the runlist of COPY2..COPY7 in the engine table (column 3; `mmu/engine_discovery.rs`). The engine-type-to-row assignment of the six CE runlists is in the [E]-validated table and was not re-derived here | fifo.md 2.5 |

### 3.3 Teardown order in the capture and what the kernel enforces

| Capture order [O] | Records |
|---|---|
| 1. buffers; the four object events (free 0x79, then `FREE_OS_EVENT`); debugger session | #1194-#1219 |
| 2. `0xa06c0105` on the compute TSG; `0x801909(0)` | #1220, #1223 |
| 3. per group, compute first: free the subdevice event, `FREE_OS_EVENT`, `UVM_UNREGISTER_CHANNEL` per channel, then per channel: free engine objects (0xc3c0, 0xc3b5), free channel, unmap + free notifier | #1251-#1300 |
| 4. free context share, free TSG | #1301-#1302 |
| 5. copy groups likewise (no context share) | #1303-#1439 |
| 6. unmap + free the 80 MiB 0x3e; unmap (BAR1) + free the 2 MiB GPFIFO/USERD 0x40; the **last TSG is freed after it** (#1446) | #1441-#1446 |

| Kernel rule | Evidence |
|---|---|
| `freePriority` 1 for 0xa06c and 0xc36f: on client teardown (file close) they are destroyed before all priority-0 objects | [A] class table |
| TSG free frees its remaining channels first | [S] `kchangrpapiDestruct_IMPL` |
| Channel free (`kchannelDestruct_IMPL`): children (engine objects) go first by the resource tree; then physical channel free (closed; disable `0x800004 |= 0x800`, TSG/channel preempt `0x2634`, runlist removal and resubmit, unbind `0x800000+8*chid = 0`, fifo.md 3.7/3.8), graphics context detach, instance memory, group membership, RM-allocated TSG, ChID | [S] order; fifo.md [T] 140994-141012 for the register sequence of one channel |
| Dependants are invalidated before the object they depend on is freed: notifier memory -> channel; context share -> channel; KernelGraphicsContext -> channel, context share, GR object; VA space -> TSG (when `hVASpace` given) and context share; GR object -> debugger session | [S] `refAddDependant` sites; [E] invalidation semantics, `rmapi-implementation-notes.md` 9.5 |
| `UVM_UNREGISTER_CHANNEL` = stop_channel + release_channel, before the channel free | [O]; uvm.md 3.2 |

## 4. The channel's use of client memory

| Object | Who reads/writes it | Path | Evidence |
|---|---|---|---|
| GPFIFO (8 KiB per channel inside the 2 MiB class 0x40 allocation) | userspace writes entries through its BAR1 mapping; the GPU (PBDMA) reads them through the **channel VA space** at `gpFifoOffset` (mapped there by `UVM_MAP_EXTERNAL_ALLOCATION` #728-#729, same numeric address as the CPU mapping). **The kernel never touches it** and does not use `hObjectBuffer` | RAMFC 0x48 = VA low, 0x4c = `(VA >> 32) & 0xff | log2(entries) << 16`, 0x00 GP_PUT = 0, 0x14 GP_GET = 0 | [S]; fifo.md 3.5 [A] for `_nv028351rm` |
| USERD (512 bytes at `userdOffset`, one 4 KiB page per channel) | userspace: GP_PUT at `+0x8c`, reads GP_GET at `+0x88`, through BAR1. GPU: by **physical address** (framebuffer target). Kernel: zeroes the 512 bytes once at channel allocation (1.3 step d); reads it when it idles/peeks a channel ("RM attempts to peek at the client allocated UserD when waiting for a channel to go idle", `mem_desc.c` comment) | RAMFC 0x08 = `(addr >> shift) << 9 | target`, 0x0c = addr high; runlist entry w0 = `USERD_PTR_LO << 8 | USERD_TARGET << 6 | INST_TARGET << 4 | RUNQUEUE << 1`, w1 = USERD_PTR_HI | [D] 1.3; [S]; fifo.md 3.4, 3.5 |
| Kernel access method to USERD in video memory | `memmgrMemSet` on a sub-descriptor of the client allocation. Which transfer type it selects on this build (BAR2 CPU mapping, BAR1, PRAMIN window or a CE copy) was **not established**: open question 2. [T] context: the original's own kernel channels write USERD `+0x8c` through BAR1 (fifo.md 3.7) | | open |
| Instance block + RAMFC | kernel only; allocated by RM from the group's channel buffer pool (video memory), written through BAR2 | | fifo.md 3.5 [T] |
| Error notifier (4 KiB class 0x3e, system memory) | kernel writes `NvNotification` records (16 bytes: u64 timestamp, u32 info32, u16 info16, u16 status): index 1 at 0xc36f0108 (2.3); index 0 on a robust-channel error (`krcErrorWriteNotifier`: `info32 = exception type`, `info16 = engine`, `status`); userspace reads through its mmap of the control node | kernel mapping of the system-memory pages (existing mapping, or begin/end transfer) | [A]+[D] 2.3; [S] |
| Fault method buffer (per group, RM-owned system memory) | PBDMA/CE fault handling | BAR2 VA in RAMFC 0x220/0x224 | [S]; fifo.md |
| GR context buffers | allocated by RM (video memory, ctx buffer pool / global), mapped into the channel VA space by UVM, VAs promoted to RM | | graphics.md 3.7; uvm.md |

What the memory slice must expose to the channel slice:

| Need | Used by | Notes |
|---|---|---|
| Resolve a handle to a `Memory`-class object of the same client with: address space (framebuffer vs system), GPU physical address of byte offset `o` (`memdescGetPhysAddr(AT_GPU, o)`), contiguity over the 512 USERD bytes, alignment, a "protected" flag | USERD descriptor | for the 2 MiB class 0x40 block with 2 MiB pages the 512 bytes at `0x2000 + 0x3000 n` are trivially contiguous |
| A reference on the backing allocation that outlives the handle | USERD | the original takes a descriptor reference (`memdescCreateSubMem` -> `memdescAddRef`), not a resource dependency |
| Kernel write of 512 bytes into video memory at a physical address | USERD clear | method open (question 2) |
| Kernel write (and for RC paths, at interrupt/bottom-half time) of 16 bytes into a class 0x3e allocation at `index * 16` | notifier | a permanent kernel mapping of the pages is the simplest equivalent |
| Size of the allocation | notifier bound check `(index + 1) * 16 <= size`; a smaller notifier is silently skipped (returns OK) | [S]/[D] |
| A dependant hook on the memory's resource ref | notifier | freeing the notifier first invalidates the channel (destructor runs, handle stays, controls return 0x6e) |

What the original does if memory is freed first:

| Memory | Behaviour | Evidence |
|---|---|---|
| Notifier (0x3e) freed before the channel | the channel is a dependant: it is torn down (invalidated) first, then the memory | [S] `refAddDependant(pErrorContextRef, pResourceRef)`; [E] semantics |
| USERD/GPFIFO block (0x40) freed before the channel | no dependant (only class 0x71 gets one). The Memory object is destroyed, but `memdescFree` sees `RefCount > 1` on an allocated descriptor, sets `bDeferredFree` and returns: the framebuffer pages stay allocated until the channel drops its sub-descriptor. The channel keeps running on the same physical pages. The client's BAR1 CPU mapping is a separate object (unmapped by the client or with the Memory object) | [S] `mem_desc.c:1630-1642` (comment cites the sysmem-USERD crash, bug 3307574); not executed against the closed object |
| The capture never does either | notifier is freed right after its channel; the 2 MiB block after all 32 channels | [O] |

## 5. Events

### 5.1 OS event escapes (`rm_ioctl`, handled before `RmIoctl`; not under the RM thread state)

`nv_ioctl_alloc_os_event_t` = `nv_ioctl_free_os_event_t`, 16 bytes [S] `nv-ioctl.h`:

| Off | Field | Captured (#838) | Notes |
|---|---|---|---|
| +0x0 | `hClient` | 0xc1d00363 | list key part 1 |
| +0x4 | `hDevice` | 0x5c000034 (the subdevice handle; also for the object events) | **not read** by `allocate_os_event`/`free_os_event` |
| +0x8 | `fd` | 0x24 = the number of the fd the ioctl is issued on | list key part 2; not checked against the calling file |
| +0xc | `Status` | 0 -> 0 | NV status of the call; the ioctl itself returns 0 |

| Rule | Evidence |
|---|---|
| `NV_ESC_ALLOC_OS_EVENT` (0xce): wrong size -> ioctl status 0x1f. Allocates a 0x38-byte record `{hParent = hClient, nvfp = calling file, fd, active = 1, refcount = 0}`; walks the global list under the control state's spinlock; an existing `(hClient, fd)` record -> `Status = 0x1a` (the helper's 0x1f is replaced by INSUFFICIENT_RESOURCES, as is an allocation failure); else pushes at the head and sets `nvfp->bCleanupRmapi` (the "has OS events" byte, `nvfp+0x70`) | [S] `osapi.c:506-561`; offsets `rmapi-userspace.md` 2.1 [D] |
| `NV_ESC_FREE_OS_EVENT` (0xcf): unlinks the `(hClient, fd)` record; not found -> `Status = 0x28` (`NV_ERR_INVALID_EVENT`); found -> `free_os_event_under_lock` (deferred while `refcount != 0`) | [S] `osapi.c:563-600` |
| Per-fd practice of libcuda: a fresh `open("/dev/nvidiaN")`, `REGISTER_FD` with the control fd number (payload `08 00 00 00`), `ALLOC_OS_EVENT`, then `RM_ALLOC` class 0x79 **issued on that same device fd** (class 0x79 is one of the four classes `RmIoctl` accepts on a non-control node) | [O] #837-#839; [A] `rmapi-userspace.md` 3.1 |
| The kernel does not limit a file to one event record; the key only forbids two records with the same `(hClient, fd)` | [S] |
| Freeing the root client purges its records (`_nv054153rm` -> `_nv028871rm`); file close frees the clients of the file | `rmapi-userspace.md` 3.1, 4 |

### 5.2 Class 0x79, `NV0005_ALLOC_PARAMETERS`, 24 bytes

| Off | Field | Subdevice event (#839) | Object event (#1171) | Written back |
|---|---|---|---|---|
| +0x00 | `hParentClient` | 0xc1d00363 | 0xc1d00363 | no (0 would mean "the calling client") |
| +0x04 | `hSrcResource` | 0 | 0 | **the allocation's `hParent`** (0x5c000034 / 0x5c000061), written by `rmapiFixupAllocParams` for every Event-class allocation before the constructor runs |
| +0x08 | `hClass` | 0x79 | 0x79 | no (used as the class only when the envelope class is NV01_EVENT = 5) |
| +0x0c | `notifyIndex` | 0x3800000c | 0x30000001 | no |
| +0x10 | `data` u64 | 0x24 (fd) | 0x33 (fd) | **kernel address of the `nv_event_t` record** (0xffff8cb411f7b2c8) |

`notifyIndex` fields [S] `cl0005.h`, `nvos.h`: 15:0 index; 23:16 subdevice (0 in the capture); 31:24 flags:
0x04000000 `CLIENT_RM`, 0x08000000 `NONSTALL_INTR`, 0x10000000 `WITHOUT_EVENT_DATA`, 0x20000000
`SUBDEVICE_SPECIFIC`, 0x80000000 `BROADCAST`.

| Step | Requirement | Evidence |
|---|---|---|
| Fixup | `hSrcResource = hParent`; if `hParentClient != hClient` the object is re-parented under the client; the class must resolve to the Event class, else 0x22 | [S] `rmapi_specific.c:60-78` |
| `eventInit` | the source resource (`hParentClient`, `hSrcResource`) must exist and implement `INotifier` (else 0x31): Subdevice, KernelChannel, engine objects and the debugger session do (`rmapi-userspace.md` 2.5). A `NotifShare` is created on first use and referenced by the event | [S] |
| fd -> record | for callers at or below USER_ROOT privilege: `osUserHandleToKernelPtr(hClient, data)` finds the `(hClient, fd)` record (else **0x57**), increments its refcount and replaces `data` by the record's kernel address. That address is what the capture shows in the reply: the original leaks a kernel pointer to userspace. A reimplementation should return an opaque non-zero cookie; nothing in the capture feeds it back to the kernel | [S] `event.c:150-160`, `os.c:1684`; [O]; [I] for the recommendation |
| Registration | `registerEventNotification`: the entry `{hEventClient, hEvent, NotifyIndex, NotifyType = 0x79, Data, bNonStallIntrEvent, bEventDataRequired}` is inserted in the source object's notifier list. With `NONSTALL_INTR`: the source **must be a Subdevice** (else 0x1f), the index is translated to an engine by `eventGetEngineTypeFromSubNotifyIndex` (failure status returned), and the event is also inserted in `pGpu->engineNonstallIntrEventNotifications[engine]` | [S] `event_notification.c:657-740` |
| Captured indices | subdevice: 12 = `NV2080_NOTIFIERS_GRAPHICS` (GR0), 25..30 = `NV2080_NOTIFIERS_CE(2..7)`, each with flags 0x38000000. Compute object 0x5c000061: indices 1, 3, 4, 2 with flags 0x30000000 (no NONSTALL bit: ordinary object events). The meaning of object indices 1..4 was not found in the SDK headers of the reference tree (open question 8) | [O]; [S] constants |

### 5.3 Posting and poll

| Item | Finding | Evidence |
|---|---|---|
| Non-stall path | the engine's non-stall interrupt service calls `engineNonStallIntrNotify(pGpu, engine)`, which walks that engine's list under its spinlock and calls `osNotifyEvent` per entry | [S] `event_notification.c:452, 280-412` |
| Sources for the workload's seven subdevice events | GR0 non-stall (a `NON_STALL_INTERRUPT`/notify method in a compute pushbuffer) and CE2..CE7 non-stall (the same from copy pushbuffers) | [S] by index; whether libcuda's pushbuffers contain the method is not known |
| Object events | `kchannelNotifyEvent`-style calls on the object's own list (`osEventNotificationWithInfo`); for the compute object these would come from GR exception/debugger handling | [S] |
| `osNotifyEvent` for type 0x79 | `postEvent(nv_event_t, hEvent, NotifyIndex, 0, 0, bEventDataRequired)` -> `nv_post_event`: with data, a record is queued on the file (`event_data_head`, read back by `NV_ESC_RM_GET_EVENT_DATA` 0x52); **without data** (all 11 events here) only `dataless_event_pending = 1`; then the file's wait queue is woken | [S] `os.c:1451`; `nv.c:4000-4035` |
| `poll()` on the device fd | returns `POLLPRI | POLLIN` when `event_data_head != NULL` or `dataless_event_pending`, and **clears** `dataless_event_pending` in the same call (edge-like: one wakeup per poll, coalescing repeated posts) | [S] `nv.c:2296-2299` |
| Hardware state the interrupt side needs | non-stall tree armed for GR and CE; fifo.md 4: in the traced run `0x104` was read 8 times, always 0, and no non-stall interrupt was pending anywhere | fifo.md [T] |
| Observation for `native-hello` | 45 `poll` calls on a set of one eventfd plus 11 descriptors; every ready descriptor was the eventfd; none of the 11 ever reported readiness. **No driver-delivered event was needed for the workload to complete.** A reimplementation must accept `ALLOC_OS_EVENT`, class 0x79 and `poll` (returning 0 events) without error; delivery can be deferred | `rmapi-userspace.md` addendum [O], [I] |

## 6. Dependencies and a testable split

Bring-up levels as named by the parent task: 6 = FIFO host loaded, 7 = graphics load, 8 = ACR, 9 = PMU;
"FECS" = FECS/GPCCS started plus golden context (does not exist yet); "BAR1" = BAR1 address space (does not
exist yet); "UVM" = the UVM node with `REGISTER_GPU_VASPACE` / `REGISTER_CHANNEL`.

### 6.1 Dependency table

| Item | CPU-side prerequisites | Engine / level prerequisites | Hardware access during the call |
|---|---|---|---|
| 0xc361 alloc | Subdevice; Memory base class | KernelFifo InitLocked (register descriptor) = level 6 state without any load step | none |
| 0xc361 map + doorbell | `RM_MAP_MEMORY` and device-node mmap of BAR0+0x810000 | level 6 (a doorbell only means something with a loaded host) | userspace write only |
| `ALLOC/FREE_OS_EVENT` | per-file state, global list | none | none |
| 0x79 on Subdevice (non-stall) | INotifier on Subdevice, index-to-engine table | none to allocate; delivery needs the non-stall interrupt tree and GR/CE engines running | none |
| 0x79 on 0xc3c0 | INotifier on the GR object | 0xc3c0 | none |
| 0xa06c | Device, VA space lookup, CHID manager group ids, context-buffer pools on the framebuffer heap, class 0x0090 KernelGraphicsContext (internal child) | level 6 state; level 4 (BAR2) for the method-buffer mapping; system memory allocation | BAR2 page-table writes (map), system memory zeroing |
| 0x9067 | TSG; VA space with a registered page directory | UVM (`SetPageDirectory`) | none seen; `kctxshareInit_HAL` not read |
| 0xc36f | TSG (+ context share or legacy shares), memory slice (0x40 USERD handle, 0x3e notifier), ChID heap with isolation, internal class 0xc572 | level 6; BAR2 for instance block and RAMFC writes; a kernel write path into client video memory (USERD clear) | BAR2 writes (PDB words, RAMFC), 512-byte clear of USERD |
| 0x80170d, 0xc36f0108 | channel; nested user buffers; kernel write to the notifier | none | notifier write (system memory) |
| 0xc3b5 + 0x906f0101 | channel; class-to-engine database; CE engine objects (`GPU_GET_KCE`) | CE engine table (PCE-LCE map, `rmapi-implementation-notes.md` 7.8 (a)) | none |
| 0xc3c0 + 0x906f0101 | channel; KernelGraphics static info | level 7; **FECS** (size queries on the first object; context buffer sizes), level 8/9 because FECS/GPCCS boot goes through ACR and PMU; golden context if the original creates it here (open question 1) | FECS mailbox methods; PGRAPH init on golden creation |
| 0x20801218 | context buffer list of the group | FECS (sizes) | none |
| `UVM_REGISTER_CHANNEL` (not this slice, but gates the schedule) | retain/bind entry points; sets `bIsContextBound` | UVM; context buffers; promote control 0x2080012b | PTE writes by UVM; instance block engine-context words (fifo.md 3.6) |
| 0xa06c0101 | group, channels, runlist owner of the engine's runlist | level 6 fully loaded (runlist buffers, PBDMA setup, scheduling enabled); stall interrupt service for the runlist event | CCSR bind/enable `0x800000/0x800004 + 8*chid`, TLB invalidate, runlist buffer writes, `0x2270`, `0x2274`, `0x2a00` |
| 0xa06c0103 | group | level 6 | possibly a runlist resubmit (open) |
| 0xa06c0105 | group | level 6 | `0x2634`, status polling |
| 0x20801210 | TSG -> KernelGraphicsContext | FECS / GR context | open |
| 0x83de, 0x83de0309 | first 0xc3c0 object, dual-client lock | GR context | open |
| Work execution | - | everything above, plus BAR1 for the userspace GPFIFO/USERD mapping and UVM for the GPFIFO VA mapping | doorbell by userspace |

### 6.2 Proposed steps, each with its oracle

The oracle (`tools/check_rmapi_binary.py`) executes the original escape path on a GPU object built by the
original's own attach, with register reads fed from the transcript and writes recorded. "CPU-side" below
means: the constructor needs no value that only live hardware can produce.

| Step | Content | Oracle feasibility | Needs from other slices |
|---|---|---|---|
| C1 | `ALLOC_OS_EVENT`, `FREE_OS_EVENT`, class 0x79 on the Subdevice (seven indices) and free; duplicate (0x1a), missing record (0x57 on 0x79, 0x28 on free), non-Subdevice source with NONSTALL (0x1f) | **CPU-side.** 0xce/0xcf are handled in `rm_ioctl`, in front of `_nv000800rm`: the oracle must enter at `rm_ioctl` and provide `nv_get_ctl_state` with the event list head and spinlock. The reply's `data` field is a kernel address and must be masked in comparisons | Subdevice (exists) |
| C2 | 0xc361 alloc, `0xd01`, map parameters, free | **CPU-side** once KernelFifo InitLocked has run in the emulated GPU (the descriptor comes from `_nv040247rm`) | BAR0 mmap context (memory slice) |
| C3 | 0xa06c alloc/free for GR0 and a copy type, with and without `hVASpace`; error cases of 1.1 | **Mostly CPU-side.** Needs the emulated GPU at "FIFO InitLocked done" (CHID manager, engine table), a heap for `ctxBufPoolInit`, system-memory allocation, and BAR2 mapped so that `kbusMapCpuInvisibleBar2Aperture` can write PTEs (writes recorded). The internal KernelGraphicsContext child needs KernelGraphics constructed. Outputs to compare: status, grpID (through a later runlist header or 0xa06c0106 GetInfo), recorded BAR2 writes | VA space slice |
| C4 | 0x9067: ASYNC, SYNC, SPECIFIED, PREFER_LOWER; externally owned space with and without page directory | **CPU-side**, provided the page directory can be set in the emulation (run the original's `0x801813` path or `rm_gpu_ops_set_page_directory` first; `rmapi-implementation-notes.md` 9.4 notes an exploratory call returned 0x1f, so the right request must be built first). The no-directory case (0x40) needs nothing | VA space slice |
| C5 | 0xc36f alloc/free (compute style and copy/legacy style), 0x80170d, 0xc36f0108; error cases of 1.3; ChID isolation across two clients with different process ids | **CPU-side with recorded memory writes**: instance block and RAMFC through BAR2 (compare with fifo.md 3.5 and the existing `native-fifo-oracle`), USERD clear (this run answers open question 2), notifier bytes 0x10..0x1f (timestamp masked). Needs the original's own 0x40 and 0x3e constructors in the same emulated session for the handles, and the internal 0xc572 allocation | memory slice (0x40, 0x3e) |
| C6 | 0xc3b5 alloc on compute and copy channels, 0x906f0101; runlist conflict (0x40) | **CPU-side** if the CE engine objects and class database are populated in the emulated GPU (the same producer the engine list control needed, 7.8 (a)) | CE map |
| C7 | 0xa06c0101 on a copy group (no GR), 0xa06c0103, 0xa06c0105, channel and group free | **Register-scripted**: reads of `0x800004+8*chid` (enable read-back), `0x2638`/`0x2634` pending bits, PBDMA/engine status in the preempt wait, `0x2100`/`0x2a00` must be answered; fifo.md's transcript lines for the kernel channels (167231-167351, 140994-141012) give the shapes. Writes compared against `fifo/context.rs`, `fifo.rs` encoders. Runlist buffer contents are memory writes through BAR2 | level 6 oracle state (`tools/check_gpu_fifo_load_binary.py` already builds it) |
| C8 | 0xc3c0 alloc, 0x20801218, 0x906f0101 | **Needs hardware responses**: FECS size queries (mailbox replies) on the first object and, if the golden context is created here, the full FECS/PGRAPH exchange of graphics.md 3.6 (5,455 writes, method completions, a CE copy through a kernel channel). Replaying the transcript's read values (169469-177784) is the only CPU-side route and covers exactly one history | FECS, levels 7-9 |
| C9 | `UVM_REGISTER_CHANNEL` then 0xa06c0101 on the GR group (the 0x40 gate of 2.4 can be tested without FECS: schedule before registration) | gate: **CPU-side** given C5 + a GR engine object; the success path needs C8 | UVM |
| C10 | 0x83de, 0x83de0309, 0x20801210, object events | bodies unread; classify after reading `_nv042280rm`, `_nv042297rm`, `_nv058205rm` | C8 |

Order that keeps each step testable in isolation: C1, C2 (no engine state) -> C3, C4, C5, C6 (FIFO InitLocked
state, memory slice, VA space) -> C7 (level 6 loaded; copy groups only: a complete, schedulable, GR-free
path) -> C8, C9, C10 (FECS).

## 7. Assembly-level spot checks made in this study

| # | Claim | Result | How |
|---|---|---|---|
| 1 | Scheduling a TSG fails with 0x40 unless every GR channel in an externally owned VA space has been bound by UVM | **Confirmed [A]**. `_nv040005rm` (`kchannelIsSchedulable`): returns 1 if `group+0x140` (gfid) != 0; casts `channel+0x250` to the class at 0x5ea4800 (assert id 0x973 if NULL, unless `GPU+0x4de3`); engine via the call at 0x06689360 (failure -> 0, id 0x975); `call *0x1a0(vtbl)` on the space; `shr $8; cmp $0xd334df`; `movzx 0x28e(%r12)`; zero -> log id 0x979 with `runlist << 24 | chid` and return 0. `_nv039890rm`+0x88: list walk (`node+0` channel, `node+8` next), `call _nv040005rm; test al,al; jne next`; fall-through logs id 0x483 and `mov $0x40,%eax; ret`, before any lock or runlist work | REA `procedure_assembly` (`_nv040005rm`); objdump with relocations (`_nv039890rm`) |
| 2 | A context share in an externally owned VA space fails with 0x40 when no page directory is registered | **Confirmed [A]**. `_nv040055rm`+0x9f: `mov (%r12),%rax; call *0xb8(%rax)`; `test al; je skip`; per GPU `call *0xd0(%rax)` with (vas, gpu); `test rax; je +0x4a8`; there: log id 0x193 (file tag 0xeb39da7), lock release, `mov $0x40,%r9d`, jump to the common exit | objdump with relocations |
| 3 | 0xc36f0108 writes the token into the error notifier (index from `channel+0x38c`, status 0xffff) | **Confirmed [A]** for the call: `_nv039941rm` ends with `mov 0x38c(%r13),%esi; mov (%rbx),%edx; mov %r13,%rdi; xor %ecx,%ecx; mov $0xffff,%r8d; jmp _nv040028rm`, reached only when `_nv040267rm` returned 0. The callee's body (size test `(index+1)*16 <= memdesc+0x30`, mapping or begin/end transfer, timestamp, fill) is [D] and matches `kchannelUpdateNotifierMem_IMPL` | REA `procedure_assembly` (`_nv039941rm`); on-disk pseudocode (`_nv040028rm`) |
| 4 | The value written back at params +0x84 is a pre-incremented system-wide counter; `bIsContextBound` starts 0 | **Confirmed [A]**. `_nv039920rm`+0x15d: `movb $0,0x28e(%r12)`; +0x190: `lock xadd %eax,0x180(%r14)`; `add $1,%eax`; `mov %eax,0x3ac(%r12)`; `mov %eax,0x84(%rbx)` | objdump |
| 5 | The channel constructor delegates hardware-side construction through the slot at `KernelChannel+0x1b0` | **Confirmed [A]** for the call (`mov 0x1b0(%r12),%rax; mov %rbx,%rsi; mov %r12,%rdi; call *rax`). The slot's GV100 target `_nv039910rm` and its class 0xc572 allocation are [D] (`_nv005907rm`: RM variant index 2 selects `_nv039910rm`, the others the empty `_nv039908rm`) | objdump; pseudocode |

Not confirmed at [A] although used above: the USERD clear condition in `_nv019368rm`; the TSG constructor's
conditional store of `engineType`; every statement about `_nv040028rm`'s body; the physical channel
construction order.

## 8. What was and was not done

Done: capture decode of all 32 channels, 7 groups, 11 events and the listed controls (section 0); public
source read for the constructors of 0xa06c, 0x9067, 0xc36f, 0xc3b5, 0xc361, 0x79, the first half of the
0xc3c0 path, the OS event escapes, and the handlers 0x80170d, 0x906f0101, 0xc36f0108, 0xa06c0101,
0xa06c0103, 0x20801218; closed pseudocode read for `_nv039920rm` (call order only), `_nv039910rm`,
`_nv019368rm`, `_nv019335rm` (call order), `_nv039941rm`, `_nv040028rm`, `_nv039890rm`, `_nv040055rm` (head),
`_nv039884rm` (engine-type lines); five [A] checks (section 7).

Not done: the closed bodies of `_nv058205rm`, `_nv039895rm`, `_nv042280rm`, `_nv042297rm`, `_nv039899rm`,
`_nv058163rm`, `_nv026867rm`, `_nv059710rm`, `_nv019323rm`; `kctxshareInit_HAL`; the physical free path; any
new transcript reading (all [T] statements are quoted from fifo.md and graphics.md); the nested buffers of
0x80170d are absent from the capture; nothing was executed in the emulation harness. The Rust tree was only
skimmed for existing encoders: `src/nvidia/src/fifo.rs` (`initialize_ramfc`, `ccsr_binding`,
`runlist_command`, `userd_words`, `single_channel_runlist`, `ccsr_enable_command`, `gv100_submit_token`),
`fifo/ids.rs` (a channel/group id registry whose policy is not the isolation rule of 3.2), `fifo/context.rs`,
`fifo/preempt.rs`, `fifo/timeslice.rs`, `mmu/instance.rs`, `compute/gv100.rs`; the `rmapi/` modules have no
channel class yet.

## Open questions

| # | Question | Experiment that settles it |
|---|---|---|
| 1 | For a channel in an externally owned VA space, is the golden context created (and are FECS methods issued) at the 0xc3c0 allocation or at the first `UVM_REGISTER_CHANNEL` (physical PROMOTE_CTX)? [S] says RM promotes nothing at object allocation in that case; the graphics dossier's transcript reading places creation at "the first GR object allocation" | In the transcript, find which API call brackets lines 169469-177784: correlate the kernel log / ftrace timestamps of `rm_ioctl(0x2b, class 0xc3c0)` and `rm_gpu_ops_bind_channel_resources` with the mmiotrace timeline on a baseline run (kprobes on `_nv041197rm` and `_nv046776rm` with `trace_printk`, no driver change). Statically: read whether `_nv041197rm` reaches the PROMOTE control (`_nv057863rm`) when `kgrobjGetPromoteIds` yields entries with `bInitialize` only |
| 2 | Which path does `kfifoSetupUserD` (`_nv040419rm` -> `memmgrMemSet`) use to clear USERD in a client class 0x40 allocation: BAR2 mapping, BAR1, PRAMIN, or CE? | Step C5 in the oracle: record the memory/MMIO writes of one 0xc36f allocation; or read `_nv040419rm` and the transfer-type selector it reaches at [A] |
| 3 | `kctxshareInit_HAL` on GV100: any state beyond the two heap ids (subcontext mask updates, zombie workaround state)? | Read the slot target called from `_nv040055rm` after the heap allocations; oracle step C4 |
| 4 | TSG id allocation rule (`kfifoChidMgrAllocChannelGroupHwID`) and the ids of the seven groups; number of kernel channels alive when a client starts (decides the first user token: 0x10 in the capture, possibly 8 or 0x10 on a one-GPU Rust system) | Read `kfifoChidMgrAllocChannelGroupHwID` (public) and compare with the closed callee in `_nv039884rm`; on a baseline run, read the first token with the ioctl capture tool on b3 alone |
| 5 | Fifth argument of `_nv019368rm` (when is `_nv028267rm(.., 1, 1, 0, 0, 0)` run at allocation) and what that call does before any schedule | Read `_nv019338rm` around the call at pseudocode line 413 and the first branch of `_nv028267rm` at [A] |
| 6 | Does 0xa06c0103 resubmit the runlist immediately, and what are the new TSG header bits for 2,048 us? | Oracle step C7: issue the control on a scheduled group and compare `0x2270/0x2274` and the header word with `fifo/timeslice.rs` |
| 7 | Bodies and effects of 0x20801210 (`_nv058205rm`), 0xa06c0105 (`_nv039895rm`), 0x83de (`_nv042280rm`) and 0x83de0309 (`_nv042297rm`) | REA pseudocode + [A] on the register-touching leaves; for the two GR ones decide whether they write the context image (needs the buffer mapped) or only CPU state |
| 8 | Meaning of object notifier indices 1..4 on the 0xc3c0 object | Search libcuda for the constants next to the 0x83de usage, or read the posting sites that walk the GR object's notifier list in the closed object |
| 9 | Does libcuda tolerate failure of the six copy groups, of the events, or of 0x83de (which would shrink the first deliverable)? | Run `native-hello` against the Rust node with those classes returning 0x56 once C1-C7 exist; not testable against the original |
| 10 | Is `hObjectBuffer` unused by the closed driver? Partly answered: the objdump listing of `_nv039920rm` has no access to `0x4(%rbx)` (the parameter block is in `rbx` throughout: `+0x14`, `+0x18`, `+0x1c`, `+0x80`, `+0x84`, `+0x8c`, `+0xf0..` are accessed) [A]. But the whole 0x170-byte block is copied to the physical constructor `_nv019338rm`, which was not checked | oracle C5 with a bogus `hObjectBuffer`; grep `_nv019338rm` for the copied block's `+4` |
| 11 | On GV100, with `group+0x134` left 0, which runlist does `kchangrpInit` record and does the GR context-buffer pool reservation run for the compute TSG? | Oracle C3: allocate the GR0 TSG and inspect `runlistId` and the pool reservation calls |
| 12 | USERD/GPFIFO block freed before the channels: is the deferred free also what the closed object does? | Oracle C5: free the 0x40 handle first, then the channel; watch the heap free call |
