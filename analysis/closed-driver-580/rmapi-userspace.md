# RM API and the userspace interface a CUDA compute job needs (580.178.04, GV100)

Dossier for `analysis/closed-driver-580/`. Machine-readable companion: `rmapi-userspace.json` (all 279 class
records, 113 class definitions, 2,105 exported control methods with handler symbols, and the 1,487-record ordered
ioctl sequence of the native workload).

Evidence classes used below:

- **[A]** instructions or bytes read directly from `nv-kernel.o_binary`: capstone disassembly of `.text` with the
  object's own `.rela.text` applied, `.data`/`.rodata` bytes with `.rela.data`/`.rela.rodata` applied (pyelftools), or
  REA `procedure_assembly`. Table decodes are [A] because they are relocation records, not decompiler output.
- **[D]** decompiler pseudocode only (REA `procedure_pseudo_code` or the on-disk export).
- **[S]** public source match (open-gpu-kernel-modules 580.178.04). The match method is stated each time; for
  classes and controls it is the NVOC `classId` / `methodId` stored in the closed tables.
- **[O]** observed user/kernel traffic of the original driver on a V100: Frida ioctl capture
  `reports/native-hello-original-580/rea-ioctl-phases-v2.json` (1,487 ioctls, per-CUDA-API phase markers, workload
  passed), its `strace` twin `syscalls-317735713.log` (only `openat, ioctl, mmap, munmap, close` were traced), and the
  older allocation-parameter capture `analysis-580.178.04/reports/cuda-compute-exact-allocation-ioctl-payloads.jsonl`
  (a different one-thread fixture, same libcuda context creation).
- **[T]** physical register transcript `target/trace/b3-bar0.txt`.
- **[I]** inference.

## 1. Purpose and scope

The layer between the original userspace (`libcuda.so.580.178.04`, which embeds its own RM client) and the engines:
the three device nodes, the escape dispatcher, the RM API (alloc, free, control, map), the resource server tables,
the event path, and the `rm_gpu_ops_*` interface that `nvidia-uvm.ko` consumes. The question answered is what the
native workload `target/hardware-hello/native-hello` (source `tests/hardware/native_hello.rs`, kernel
`tests/hardware/native_hello.cu`) needs from this layer when it runs unmodified.

Headline results:

1. The workload issues 1,487 ioctls: 734 in `cuInit`, 474 in `cuCtxCreate_v2`, 4 in `cuMemAlloc_v2`, 3 in
   `cuMemFree_v2`, 272 in `cuCtxDestroy_v2`, and **none** in `cuModuleLoad`, `cuMemsetD8_v2`, `cuLaunchKernel`,
   `cuCtxSynchronize`, `cuMemcpyDtoH_v2` or `cuModuleUnload` [O]. Submission and completion are done entirely
   through mapped memory.
2. It uses 20 resource classes and 68 control commands (67 with an exported handler in the object, 1 through the
   deprecated-control converter), 13 escapes on `/dev/nvidiactl` and `/dev/nvidiaN`, and 16 UVM ioctls.
3. UVM is mandatory for unmodified libcuda. No `NV_ESC_RM_MAP_MEMORY_DMA` occurs; every GPU virtual mapping is made
   by `UVM_MAP_EXTERNAL_ALLOCATION`, the channel address space is created with
   `IS_EXTERNALLY_OWNED | ENABLE_PAGE_FAULTING`, and all 32 channels are handed to UVM with
   `UVM_REGISTER_CHANNEL` before they are scheduled [O].
4. The class table and the control tables are static data and are fully decoded: 279 class records at
   `.data+0xb620`, 113 NVOC class definitions, 2,105 exported methods in 2,094 distinct ids, 811 of which are absent
   from the public generated tables [A].

## 2. Objects and state

### 2.1 Device nodes and file-private state

| Node | Opened by the workload | Role | Evidence |
|---|---|---|---|
| `/dev/nvidiactl` | 1 long-lived fd, plus a fresh fd for every system-memory mapping (40 opens in one run) | all RM escapes except those listed for `nvidiaN`; mmap of system memory | [O] strace |
| `/dev/nvidia0` (`nvidiaN`) | 1 long-lived fd per GPU, plus a fresh fd per BAR mapping and per OS event (17 opens) | `REGISTER_FD`, `NUMA_INFO`, `ALLOC_OS_EVENT`/`FREE_OS_EVENT`, `RM_ALLOC` of class 0x79, `RM_ALLOC_MEMORY` of class 0x71; mmap of BAR0/BAR1; poll for events | [O] |
| `/dev/nvidia-uvm` | 2 fds | 16 UVM ioctls; one `mmap` at offset `0x206a00000` (2 MiB) | [O] |

`nv_file_private_t` fields touched by the closed code [A unless noted]:

| Offset | Meaning | Evidence |
|---|---|---|
| +0x58 | `ctl_nvfp`: control file bound by `REGISTER_FD` (CAS from NULL) | [A] `_nv000800rm` 0xc9 branch; prior report `deep-rm-abi-lifetime.txt` |
| +0x60 | OS file reference for `ctl_nvfp` | same |
| +0x68 | file type enum: 0 none, 1 refcounted (target of control `0xe00101`/`0xfd0104`), 2 registered | [A] `lock cmpxchg` in `_nv000800rm` |
| +0x6c | `event_posting_refcount` | prior report |
| +0x70 | "has OS events" byte, set by `ALLOC_OS_EVENT` | [D] `rm_ioctl` |

`nv_state_t+0x10` bit 2 (`NV_FLAG_CONTROL`) distinguishes the control node in every escape branch
(`test byte ptr [rax+0x10], 4`) [A]. The global OS-event list hangs off the control state: head at `ctl+0x298`,
spinlock at `ctl+0x2a0`; each record is 0x38 bytes (`hParent` +0, `nvfp` +0x18, `fd` +0x20, `active` +0x24,
`refcount` +0x28, `next` +0x30) [D] `rm_ioctl`.

### 2.2 Resource server class table [A]

`RS_RESOURCE_DESC[279]` at `.data+0xb620`, 56 bytes each, sorted by external class id and binary-searched by
`_nv000856rm` (`RsResInfoByExternalClassId`: `mov eax,0x117`, stride `rcx*56`, key at +0) [A].
`_nv000858rm` returns the table and the count 0x117; `_nv000859rm` sorts it at init (called from the RM API
initializer `_nv054244rm`) [A].

| Offset | Field | Offset | Field |
|---|---|---|---|
| +0x00 | `externalClassId` u32 | +0x18 | `pParentList` -> zero-terminated u32 internal class ids |
| +0x04 | `internalClassId` u32 (= NVOC classId) | +0x20 | `freePriority` u32 (16 classes have 1, all others 0) |
| +0x08 | `pClassInfo` -> `NVOC_CLASS_DEF` in `.rodata` | +0x24 | `flags` u32 (`RS_FLAGS_*`) |
| +0x10 | `allocParamSize` u32 | +0x28 | `pRightsRequired` |
| +0x14 | `bParamRequired`, +0x15 `bMultiInstance`, +0x16 `bAnyParent` | +0x30 | rights count (0 for all 279) |

`NVOC_CLASS_DEF` (closed build, no name strings): `size` +0, `classId` +4, `providerId` +8, `objCreatefn` +0x10,
`pCastInfo` +0x18 (`numRelatives`, then `NVOC_RTTI*[]`, each RTTI = `pClassDef`, `dtor`, `offset`; relative 0 is the
class itself, so its `dtor` is the class destructor), `pExportInfo` +0x20 (`numEntries` u32, `pExportEntries`) [A].
The 279 external classes share 113 class definitions; 96 of them carry a classId that exists in the public generated
NVOC headers, 17 are closed-only [A]+[S].

`RS_FLAGS` bits seen on the workload's classes [S] `resource_desc_flags.h`: bit0 GPUs lock on alloc, bit1 GPUs lock on
free, bit2/3 GPU-group lock on alloc/free, bit4 RPC to vGPU host, bit5 read-only API lock on alloc, bit6 RPC to
physical RM, bit8 non-privileged, bit13 vGPU-GSP plugin, bit14 dual client lock, bit15 GPUs lock on dup.

### 2.3 Exported control tables [A]

`NVOC_EXPORTED_METHOD_DEF` is 32 bytes: `pFunc` +0, `flags` +8 (`RMCTRL_FLAGS_*`), `accessRight` +0xc,
`methodId` +0x10, `paramSize` +0x14, `pClassInfo` +0x18. Each class's array is sorted by `methodId`;
`_nv047878rm` (`nvocGetExportedMethodDefFromMethodInfo_IMPL`) binary-searches it (`shl r8,5`, compare `[r8+0x10]`) [A].
`_nv054283rm` (`rmapiutilGetControlInfo`) takes the class from `cmd >> 16`, looks the class up with `_nv000856rm`,
follows `pClassInfo+0x20` and returns flags (+8), access right (+0xc) and parameter size (+0x14) [D, REA].

Totals: 2,105 methods in 2,094 distinct ids. Largest tables: Subdevice 1,141, DispCommon 248, RmClientResource 129,
Device 90, GenericEngineApi 47, KernelChannel 32, KernelSMDebuggerSession 31. Only 5 methods have a nonzero
`accessRight`; none has a NULL `pFunc`. 811 method ids do not occur in the public generated tables.

### 2.4 RM API interface table [A]

`_nv054239rm(i)` returns `.bss+0x5b60 + i*0xe8` (`g_RmApiList[i]`); `_nv054244rm` fills five interfaces with
22 pointers each. Index 0 (`RMAPI_EXTERNAL`) is what the escape thunks use:

| Slot | Public member [S: member order in `rmapi.h`; the 11 slots where interfaces 3 and 4 differ from 0..2 are exactly the 11 members that have a TLS variant in `_rmapiInitInterface`] | Symbol |
|---|---|---|
| +0x10 | `AllocWithSecInfo` (TLS wrapper; non-TLS twin `_nv054201rm`) | `_nv054202rm` |
| +0x20 | `FreeWithSecInfo` (`_nv054234rm`) | `_nv054235rm` |
| +0x40 | `ControlWithSecInfo` (`_nv054219rm` -> `_nv015942rm` `_rmapiRmControl`) | `_nv054220rm` |
| +0x58 | `DupObjectWithSecInfo` | `_nv054228rm` |
| +0x68 | `ShareWithSecInfo` | `_nv054272rm` |
| +0x78 / +0x80 | `MapToCpuWithSecInfo` / `...V2` (the escape uses +0x80) | `_nv054255rm` / `_nv054256rm` |
| +0x90 | `UnmapFromCpuWithSecInfo` | `_nv054277rm` |
| +0xa0 / +0xb0 | `MapWithSecInfo` / `UnmapWithSecInfo` (GPU VA map; not used by the workload) | `_nv054259rm` / `_nv054279rm` |

### 2.5 Classes used by the workload

Counts are for the captured run, where `cuInit` visited all eight GPUs and then released seven; per GPU the
device-level classes occur once. "Constructor body" is the class-specific callee of the NVOC `objCreate`
function, identified by call edge and size, not by a public-source comparison.

| # | class | SDK name | n | NVOC class (internal id) | obj size | param size (req) | RS flags | prio | allowed parents | class def / objCreate / dtor | constructor body [I] | ctrl methods |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 3 | `0x0000` | NV01_ROOT (rewritten to 0x41 NV01_ROOT_CLIENT) | 2 | RmClientResource | 0x110 | 4 (opt) | `0xa001` | 0 | (root) | `_nv003245rm` / `_nv006383rm` / `_nv005186rm` | `via _nv003414rm` | 129 |
| 11 | `0xcb33` | NV_CONFIDENTIAL_COMPUTE | 1 | ConfidentialComputeApi | 0xe0 | 4 (opt) | `0x8103` | 0 | RmClientResource | `_nv002898rm` / `_nv006075rm` / `_nv004839rm` | - | 11 |
| 35 | `0x0080` | NV01_DEVICE_0 | 8 | Device | 0x1e8 | 56 (opt) | `0xa123` | 0 | RmClientResource | `_nv002907rm` / `_nv006083rm` / `_nv004848rm` | `_nv022139rm` | 90 |
| 43 | `0x2080` | NV20_SUBDEVICE_0 | 8 | Subdevice | 0x6c0 | 4 (opt) | `0xa123` | 0 | Device | `_nv003269rm` / `_nv006405rm` / `_nv005210rm` | `_nv057381rm` | 1141 |
| 44 | `0x2081` | NV2081_BINAPI | 8 | BinaryApi | 0x138 | 4 (opt) | `0xa173` | 0 | Subdevice | `_nv002884rm` / `_nv006062rm` / `_nv004825rm` | - | 19 |
| 78 | `0xc361` | VOLTA_USERMODE_A | 8 | UserModeApi | 0x228 | 0 (opt) | `0xa103` | 0 | Subdevice | `_nv003287rm` / `_nv006421rm` / `_nv005228rm` | `_nv059710rm` | 0 |
| 81 | `0x90e6` | GF100_SUBDEVICE_MASTER | 8 | GenericEngineApi | 0x138 | 0 (opt) | `0xa173` | 0 | Subdevice | `_nv002948rm` / `_nv006121rm` / `_nv004889rm` | `_nv029257rm` | 47 |
| 86 | `0x90f1` | FERMI_VASPACE_A | 16 | VaSpaceApi | 0x148 | 56 (req) | `0x2122` | 0 | Device, Subdevice | `_nv003290rm` / `_nv006424rm` / `_nv005231rm` | `_nv059869rm` | 6 |
| 732 | `0x50a0` | NV50_MEMORY_VIRTUAL | 1 | VirtualMemory | 0x278 | 128 (req) | `0x2122` | 0 | Device | `_nv003297rm` / `_nv006431rm` / `_nv005238rm` | `_nv060585rm` | 0 |
| 733 | `0x503c` | NV50_THIRD_PARTY_P2P | 1 | ThirdPartyP2P | 0x9e8 | 4 (opt) | `0x8123` | 0 | Subdevice | `_nv003281rm` / `_nv006416rm` / `_nv005222rm` | `_nv059452rm` | 5 |
| 742 | `0x0040` | NV01_MEMORY_LOCAL_USER | 16 | VideoMemory | 0x260 | 128 (req) | `0x2122` | 0 | Device, Subdevice | `_nv003294rm` / `_nv006428rm` / `_nv005235rm` | `_nv060578rm` | 0 |
| 754 | `0xa06c` | KEPLER_CHANNEL_GROUP_A | 7 | KernelChannelGroupApi | 0x158 | 20 (req) | `0x2122` | 1 | Device | `_nv003000rm` / `_nv006167rm` / `_nv004941rm` | `_nv039884rm` | 18 |
| 755 | `0x9067` | FERMI_CONTEXT_SHARE_A | 1 | KernelCtxShareApi | 0x148 | 12 (req) | `0x1215c` | 0 | KernelChannelGroupApi | `_nv003003rm` / `_nv006169rm` / `_nv004944rm` | `_nv040060rm` | 3 |
| 762 | `0x003e` | NV01_MEMORY_SYSTEM | 38 | SystemMemory | 0x260 | 128 (req) | `0x8123` | 0 | Device | `_nv003275rm` / `_nv006411rm` / `_nv005216rm` | `_nv058782rm` | 2 |
| 770 | `0xc36f` | VOLTA_CHANNEL_GPFIFO_A | 32 | KernelChannel | 0x478 | 368 (req) | `0x2122` | 1 | Device, KernelChannelGroupApi | `_nv002998rm` / `_nv006165rm` / `_nv004939rm` | `_nv039920rm` | 32 |
| 772 | `0xc3c0` | VOLTA_COMPUTE_A | 8 | KernelGraphicsObject | 0x230 | 16 (opt) | `0x8173` | 0 | KernelChannel | `_nv003013rm` / `_nv006178rm` / `_nv004954rm` | `_nv041197rm (+ChannelDescendant _nv019323rm)` | 0 |
| 774 | `0xc3b5` | VOLTA_DMA_COPY_A | 32 | KernelCeContext | 0x1f8 | 8 (opt) | `0xa173` | 0 | KernelChannel | `_nv002997rm` / `_nv006164rm` / `_nv004938rm` | `_nv039843rm (+ChannelDescendant _nv019323rm)` | 0 |
| 871 | `0x0079` | NV01_EVENT_OS_EVENT | 11 | Event | 0xf0 | 24 (req) | `0xe123` | 0 | (root) | `_nv002926rm` / `_nv006101rm` / `_nv004867rm` | `_nv026867rm` | 0 |
| 1182 | `0x83de` | GT200_DEBUGGER | 1 | KernelSMDebuggerSession | 0x1c8 | 12 (req) | `0xe173` | 0 | Device | `_nv003029rm` / `_nv006194rm` / `_nv004970rm` | `_nv042280rm` | 31 |
| 1143 | `0x0071` | NV01_MEMORY_SYSTEM_OS_DESCRIPTOR (through `NV_ESC_RM_ALLOC_MEMORY`) | 5 | OsDescMemory | 0x220 | 40 (req) | `0x2812c` | 0 | Device | `_nv003179rm` / `_nv006330rm` / `_nv005120rm` | - | 0 |

Ancestor chains from the cast tables [A]: every class ends in `RmResource (0x03610d) -> RmResourceCommon ->
RsResource -> Object`; GPU-bound classes insert `GpuResource (0x5d5d9f)`; memory classes are
`X -> StandardMemory (0x897bf7) -> Memory (0x4789f2) -> RmResource`; engine objects are
`X -> ChannelDescendant (0x43d7c4) -> GpuResource`; Subdevice, KernelChannel, the engine objects and the debugger
session also inherit `Notifier (0xa8683b) -> INotifier`.

Allocation parameters observed [O] (sizes equal the table's `allocParamSize` in every case):

| Class | Parameter content |
|---|---|
| 0x0080 | `deviceId=0`, `hClientShare=hClient`, `vaMode=2` at +0x30 (56 bytes) |
| 0x90f1 (1st) | `index=0`, `flags=0x48` (`IS_EXTERNALLY_OWNED|ENABLE_PAGE_FAULTING`), `vaBase=0x1000`; returns `vaSize=0x1fffffffff000`. This is the channel address space |
| 0x90f1 (2nd) | `flags=0`, `vaBase=0x5000000`; returns `vaSize=0x1fffffb000000`. RM-managed; only the 0x50a0 reservation lives in it |
| 0x50a0 | `flags=0x8c415`, `size=0xfb000000`, `hVASpace=`2nd VA space; returns `offset=0x5000000` |
| 0x503c | `flags=1`; then `0x503c0102` registers the 1st VA space |
| 0x0040 | `flags=0x1c101`, `attr=0x18000000`, `alignment=0x200000`, sizes 2 MiB to 250 MiB; returns `attr=0x11800000`, `attr2=0x100005`, heap `offset` |
| 0x003e | `flags=0xc001`, `attr=0x3a000000` or `0x5a000000`; 32 of them are `type=13` 4 KiB error notifiers owned by the device |
| 0xa06c | `hVASpace=0` and `engineType=1` (GR0) for the compute group; `hVASpace=`1st VA space and `engineType=0xb..0x10` (COPY2..COPY7) for six copy groups |
| 0x9067 | `hVASpace=`1st VA space, `flags=1` (ASYNC); returns `subctxId=0x3f` |
| 0xc36f | `hObjectError`=its notifier; `hObjectBuffer` and `hUserdMemory[0]` are both the 2 MiB 0x0040 allocation made right after the context share; `gpFifoOffset=0x200400000+n*0x3000` (GPU VA of that allocation, equal to its CPU address), `gpFifoEntries=1024`, `userdOffset[0]=0x2000+n*0x3000`, `hContextShare` in the compute group only; one field at +0x84 is written back |
| 0xc3c0 | 16 bytes, first 8 zero |
| 0xc3b5 | `{version=0, engineType}` = `{0,1}` in the compute group, `{0,2}..{0,7}` in the copy groups |
| 0x0079 | `hParentClient`, `hSrcResource` (written back), `hClass=0x79`, `notifyIndex`, `data`=fd |
| 0x83de | `hAppClient=hClient`, `hClass3dObject`=first 0xc3c0 object |
| 0x0071 | NVOS02: `flags=0x40001010` (one `0x40041010`), `pMemory`=user address, `limit=0x1fffff` |

## 3. Control flow from first open to steady state

### 3.1 Escape dispatch

`nvidia_ioctl` in the open kernel interface layer handles `NV_ESC_CARD_INFO` (0xc8), `ATTACH_GPUS_TO_FD` (0xd4),
`CHECK_VERSION_STR` (0xd2), `SYS_PARAMS` (0xd6), `NUMA_INFO` (0xd7), `SET_NUMA_STATUS`, `QUERY_DEVICE_INTR`,
`EXPORT_TO_DMABUF_FD` and the `IOCTL_XFER_CMD` (0xd3) envelope itself, and passes everything else to `rm_ioctl` [S]
`kernel-open/nvidia/nv.c:2507-2763`. The workload never sends `CHECK_VERSION_STR`, `ATTACH_GPUS_TO_FD` or the XFER
envelope [O].

`rm_ioctl` [A]: compares the command with 0xce, 0xcf and 0x52 and handles those inline (OS event allocate, free, and
`NV_ESC_RM_GET_EVENT_DATA` through `nv_get_event`); otherwise `_nv059482rm` (thread state init) ->
`_nv000800rm` (`RmIoctl`) -> `_nv059473rm` (thread state free). It runs on the private RBP data stack described in
`deep-rm-abi-lifetime.txt`.

`_nv000800rm` [A: every compare constant and call target below was read from the instructions]:

| Escape | Size check | Node rule | Callee and public name [S: `escape.c` case order and call sequence] | Used |
|---|---|---|---|---|
| 0x27 `RM_ALLOC_MEMORY` | 0x38 | must **not** be the control node | class 0x71: builds an NVOS32 (function 0x1b) and calls `_nv000732rm`; else `_nv000636rm` (`Nv01AllocMemoryWithSecInfo`), then `_nv054155rm` for class 0x3e | yes, 5 (0x71) |
| 0x28 `RM_ALLOC_OBJECT` | 0x14 | control | `_nv000637rm` | no |
| 0x29 `RM_FREE` | 0x10 | control | `_nv000641rm` (`Nv01FreeWithSecInfo`, RM_API +0x20); if status 0 and `hObjectOld == hRoot`, `_nv054153rm` -> `_nv028871rm` (purge the client's OS events) | yes, 188 |
| 0x2a `RM_CONTROL` | 0x20 | control | commands `0xe00101`/`0xfd0104` first resolve an fd in the parameters (`_nv054260rm`, `nv_get_file_private`, CAS on +0x68); then `_nv000653rm` -> `_nv014199rm` | yes, 746 |
| 0x2b `RM_ALLOC` | 0x20 or 0x30 | classes 0, 1, 0x41 are rewritten to 0x41 and need the control node; classes 5, 0x78, 0x79, 0x7e are accepted on any node; all others need the control node | size 0x30: `_nv000646rm` (`Nv04AllocWithAccessSecInfo`); size 0x20: `_nv000647rm`; both call RM_API +0x10 | yes, 207 (all 0x30) |
| 0x32/0x33/0x37/0x38 config get/set | 0x14/0x18/0x20/0x20 | not control | `_nv000638rm`/`_nv000639rm`/`_nv000650rm`/`_nv000651rm` | no |
| 0x34 `RM_DUP_OBJECT`, 0x35 `RM_SHARE` | 0x1c, 0x18 | control | `_nv000655rm`, `_nv000663rm` | no |
| 0x39 I2C, 0x41 idle channels | 0x20, 0x38 | not control / control | `_nv000656rm`, `_nv000657rm` | no |
| 0x4a `RM_VID_HEAP_CONTROL` | 0xb8 | control | function 0x1b -> `_nv000732rm`, else `_nv000669rm` | no |
| 0x4d `RM_ACCESS_REGISTRY` | 0x48 | control | `_nv054151rm` | no |
| 0x4e `RM_MAP_MEMORY` | 0x38 | control | `flags = (flags & 0xfc7fffff) | 0x3000000` (caching type forced to default), `_nv000661rm` (RM_API +0x80); on status 0 `_nv054155rm` (`rm_create_mmap_context`) with caching type `(flags>>23)&7` and the fd; if that fails, `_nv000667rm` unmaps | yes, 55 |
| 0x4f `RM_UNMAP_MEMORY` | 0x20 | control | `_nv000667rm` | yes, 53 |
| 0x54, 0x57, 0x58, 0x59 context DMA and GPU VA map | 0x38, 0x40, 0x30, 0x10 | control | `_nv000644rm`, `_nv000659rm`, `_nv000665rm`, `_nv000649rm` | **no** |
| 0x5e `RM_UPDATE_DEVICE_MAPPING_INFO` | 0x28 | control | `_nv054198rm` | yes, 1 |
| 0x5f lockless diagnostic | 0x3c34 | control | `_nv019661rm`..`_nv019663rm` | no |
| 0xc9 `REGISTER_FD` | 4 | called on the device fd | `_nv054246rm(0, 0x1000)` (API lock), `nv_get_file_private(ctl fd)`, CAS type 0 -> 2 at +0x68, CAS pointer at +0x58, `_nv054250rm` | yes, 27 |
| 0xd1 `STATUS_CODE` | 0xc | control | `nv_get_adapter_state`, `_nv054156rm` | no |
| other | - | - | log and return 0xffff | - |

A wrong size returns `NV_ERR_INVALID_ARGUMENT` (0x1f) as the ioctl-level status; the per-call NV status is written
into the parameter block and the ioctl itself returns 0 [A]+[O].

### 3.2 Control path

`_nv014199rm` [D]: `_nv000745rm` (`RmDeprecatedGetControlHandler`) is consulted first; if it returns a converter the
command is rewritten (the workload's only case is `0x101 NV0000_CTRL_CMD_SYSTEM_GET_BUILD_VERSION`, which has no
exported method; the public table also lists `BIOS_GET_INFO`, `BUS_GET_INFO`, `BSP_GET_CAPS`, `GPU_GET_INFO`,
`DP_SET_MSA_PROPERTIES`, `MSENC_GET_CAPS`, `FB_GET_INFO` [S]). Otherwise RM_API +0x40.

`_nv015942rm` = `_rmapiRmControl` [D, structure matches `control.c`]: a zero command or a command whose low 14 bits
are zero returns OK (NULL command); `_nv056384rm` validates the client (0x23 if absent); `_nv054283rm` fetches flags,
access right and size, and a size different from the caller's returns 0x1f; `paramsSize != 0` must agree with
`pParams != NULL`; cacheable commands (flags bit 10 or 17) try the control cache (`_nv056304rm`/`_nv056305rm`);
then `_nv056303rm` (`serverControl`) with `_nv029076rm` (`g_resServ`). `serverControl` reaches the handler through
the object's own export table and its ancestors [S] (`objGetExportedMethodDef`).

### 3.3 Mapping path

`NV_ESC_RM_MAP_MEMORY` only prepares a mapping. The sequence is always [O]: `open()` a fresh node fd, ioctl 0x4e on
the long-lived control fd with that fd in the wrapper, `mmap(fd, offset 0)`, `close(fd)`. A file can hold one mapping
context; a second attach returns `NV_ERR_STATE_IN_USE` [S] `nv-usermap.c:53`. `_nv054155rm` calls the API lock
(`_nv054246rm`), a client lookup, the GPUs lock (`_nv054115rm`) and `nv_add_mapping_context_to_file`
[A: call targets; their order is from the public `rm_create_mmap_context`]. BAR addresses go to the device node's file, system memory to the
control node's [S] `RmCreateMmapContextLocked`.

| Mapped object | Node | Length, protection | Returned `pLinearAddress` | What it is |
|---|---|---|---|---|
| 0xc361 VOLTA_USERMODE_A | `nvidia0` | 0x10000, `PROT_WRITE` | BAR0 + 0x810000 (`0xa9810000`) | usermode region with the doorbell `NV_USERMODE_NOTIFY_CHANNEL_PENDING` at +0x90 |
| 0x90e6 GF100_SUBDEVICE_MASTER | `nvidia0` | 0x1000, `PROT_READ` | BAR0 + 0 (`0xa9000000`) | PMC page; `0x90e60101` returns offset 0x100 and masks for it |
| 0x0040 video memory (first one, 2 MiB) | `nvidia0` | 0x200000, RW, `MAP_FIXED` at `0x200400000` | BAR1 address `0x387000400000` | GPFIFOs and USERD of all 32 channels; followed by `RM_UPDATE_DEVICE_MAPPING_INFO` with the user address |
| 0x003e system memory (38 mappings) | `nvidiactl` | 4 KiB x32, 2 MiB x4, 80 MiB, 0x368d10 | kernel cookie | error notifiers, pushbuffers and other CPU-written buffers |

Output flags: caching type field becomes 6 for registers and system memory (`0x03080002`, `0x030c8000`) and 2 for
the BAR1 mapping (`0x010d0000`) [O].

### 3.4 Ordered sequence of the workload

`rmapi-userspace.json` (`native_hello_sequence`) has every record. Collapsed, with first sequence numbers:

**A. Process start (`cuInit`, 1-30).** Open `nvidiactl`; `SYS_PARAMS` (8 bytes, memory block size); `CARD_INFO`
(2,304 bytes); root alloc; control `0x101`; free root. Then again `SYS_PARAMS`, `CARD_INFO`, root alloc (client
`0xc1d00723`); `0xd04` x2; alloc `0xcb33`; `0x1f0`; open `nvidia-uvm` twice, `UVM_INITIALIZE`, `UVM_MM_INITIALIZE`,
`UVM_PAGEABLE_MEM_ACCESS`; `0x214` probed ids; `0xa04`; then per GPU: read `/proc/driver/nvidia/params`, open `/dev/nvidiaN`, `0x215` attach [O strace];
`0xcb330101`; `0x288`.

**B. Per GPU (`cuInit`, 31-92, 62 ioctls, 50 of them controls).** `0x205`; free of the handle about to be used (returns 0 although
nothing exists, [O]; consistent with `RS_COMPATABILITY_MODE` in `serverFreeResourceTreeLockAndFindResource` [S]);
`0x201`; `0x202`; `REGISTER_FD` and `NUMA_INFO` on `nvidiaN`; alloc **0x80**; `0x801402`, `0x800292`, `0x800280`;
alloc **0x2080**, **0x2081**; `0x20801303` x2, `0x2080014a`, `0x800289`, `0x20810108`, `0x20801303`, `0x20800102`,
`0x20801701`, `0x20801823`, `0x20801801`, `0x20801823`, `0x20801803`, `0x2080182a`, `0x2080012f`, `0x20801303`,
`0x20800170`, `0x20800119`, `0x27b`, `0x20801201`, `0x2080122a`, `0x2080122b` x6, `0x20801227`, `0x20802a0a`,
`0x20800195`, `0x2080121b`, `0x20803801`, `0x801307`, `0x20801303`; alloc **0xc361**, `0xd01`, map; alloc **0x90e6**,
`0xd01`, map, `0x90e60101`; `0x20803601`; alloc **0x90f1** x2; `0x20800111`, `0x20800110`, `0x2080014a`,
`0x20800131`, `0x20808159`.

**C. After all GPUs (`cuInit`, 604-734).** `0x136`; per GPU `0x2080220c`, `0x20802210`; `0x13a`; `0x20808162`;
`0x2080182a` per peer pair (all 28 return 0x56); `0x20803002`, `0x2080182b`; `0x2080220c`; unmap and free of the
unused GPUs and `0x216`; `UVM_REGISTER_GPU`; `UVM_CREATE_RANGE_GROUP`; alloc **0x50a0** (in the RM-managed VA
space); alloc **0x503c**; `0x503c0102`.

**D. Context (`cuCtxCreate_v2`, 739-1212).**

| Step | Records |
|---|---|
| reserve | `0x20803601`; `0x20800145` (compute-mode reservation); `UVM_REGISTER_GPU_VASPACE` |
| heaps | 4 x (alloc **0x40**, `UVM_CREATE_EXTERNAL_RANGE`, `UVM_MAP_EXTERNAL_ALLOCATION`) |
| compute group | alloc **0xa06c** (GR0); alloc **0x9067**; alloc 0x40 (2 MiB), `0xd01`, map through BAR1, `RM_UPDATE_DEVICE_MAPPING_INFO`, UVM map; alloc 0x3e (80 MiB), `0xd01`, map, UVM map |
| 8 compute channels, each | alloc 0x3e (4 KiB notifier), `0xd01`, map; alloc **0xc36f**; `0x80170d`; alloc **0xc3c0**; `0x906f0101`; alloc **0xc3b5**; `0x906f0101`; `0xc36f0108`; `0x20801218` |
| start group | `UVM_REGISTER_CHANNEL` x8; `0xa06c0101` (enable); open `nvidia0`, `REGISTER_FD`, `ALLOC_OS_EVENT`, alloc **0x79** on the subdevice |
| 6 copy groups, each | alloc 0xa06c (COPY2..COPY7); 4 x (alloc 0x3e notifier, `0xd01`, map; alloc 0xc36f; `0x80170d`; alloc 0xc3b5; `0x906f0101`; `0xc36f0108`); `UVM_REGISTER_CHANNEL` x4; `0xa06c0101`; `REGISTER_FD`, `ALLOC_OS_EVENT`, alloc 0x79 |
| buffers | more 0x3e/0x40 allocations with maps; `0x2080012f` x2; `0x2080200a`; `UVM_ALLOC_SEMAPHORE_POOL`; `UVM_VALIDATE_VA_RANGE`; `UVM_CREATE_RANGE_GROUP` x7; 5 x `RM_ALLOC_MEMORY` class 0x71 with UVM maps; `UVM_MAP_DYNAMIC_PARALLELISM_REGION` |
| debugger and policy | alloc **0x83de**; 4 x (`REGISTER_FD`, `ALLOC_OS_EVENT`, alloc 0x79 on the first 0xc3c0 object); `0x83de0309` (mask 0x3a); `0x20801210` (CILP mode 2 on the compute group); `0xa06c0103` (timeslice 0x800); alloc 0x40 + UVM map; `0x801909` (1) |

**E. Work.** `cuMemAlloc_v2`: alloc 0x40 (2 MiB), `0x503c0104`, `UVM_CREATE_EXTERNAL_RANGE`,
`UVM_MAP_EXTERNAL_ALLOCATION`. Module load, memset, launch, synchronize and copy-back: no ioctl.
`cuMemFree_v2`: `0x503c0105`, `UVM_FREE`, free.

**F. Teardown (`cuCtxDestroy_v2`, 1238-1509).** `UVM_FREE` and frees of buffers; free of the four object events and
`FREE_OS_EVENT`; `0xa06c0105` (preempt the compute group); `0x801909` (0); `0x2080200a`; per group: free event,
`FREE_OS_EVENT`, `UVM_UNREGISTER_CHANNEL` per channel, then per channel free engine objects, free channel, unmap and
free notifier, then free context share and group; remaining buffers; `UVM_UNREGISTER_GPU_VASPACE`; `0x20800146`.
The device, subdevice, VA spaces and client are not freed explicitly; they go with the file close.

### 3.5 Controls used, with handlers [A for handler, flags and size; S for names]

`bytes` equals the table's `paramSize` in all 67 table-backed commands. Phase: init, ctx, alloc, free, destroy.
The last column is [S]/[I] (what the public handler of that name reads), not a reading of the closed handler body.

| first seq | command | SDK name (public handler) | bytes | calls (phase) | closed handler | owner class | flags | decoded lock/priv flags | depends on |
|---|---|---|---|---|---|---|---|---|---|
| 4 | `0x101` | NV0000_CTRL_CMD_SYSTEM_GET_BUILD_VERSION | 40 | 1 (init) | converter (`_nv000745rm` lookup) | deprecated table | - | - | none (version strings); deprecated-control converter -> 0x13e |
| 9 | `0xd04` | NV0000_CTRL_CMD_CLIENT_SET_INHERITED_SHARE_POLICY (cliresCtrlCmdClientSetInheritedSharePolicy) | 12 | 2 (init) | `_nv019597rm` | RmClientResource | `0x9` | NO_GPUS_LOCK+NON_PRIV | none (client share policy) |
| 12 | `0x1f0` | NV0000_CTRL_CMD_SYSTEM_GET_FEATURES (cliresCtrlCmdSystemGetFeatures) | 4 | 1 (init) | `_nv019699rm` | RmClientResource | `0x8` | NON_PRIV | none; returns 0x9 |
| 16 | `0x214` | NV0000_CTRL_CMD_GPU_GET_PROBED_IDS (cliresCtrlCmdGpuGetProbedIds) | 384 | 1 (init) | `_nv019633rm` | RmClientResource | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | PCI probe table |
| 17 | `0xa04` | NV0000_CTRL_CMD_SYNC_GPU_BOOST_GROUP_INFO (cliresCtrlCmdSyncGpuBoostGroupInfo) | 2244 | 1 (init) | `_nv019686rm` | RmClientResource | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | none (empty groups) |
| 18 | `0x215` | NV0000_CTRL_CMD_GPU_ATTACH_IDS (cliresCtrlCmdGpuAttachIds) | 132 | 8 (init) | `_nv019618rm` | RmClientResource | `0x10109` | NO_GPUS_LOCK+NON_PRIV+API_RO | GPU manager attach; GPU must be initialisable |
| 26 | `0xcb330101` | NV_CONF_COMPUTE_CTRL_CMD_SYSTEM_GET_CAPABILITIES (confComputeApiCtrlCmdSystemGetCapabilities) | 6 | 1 (init) | `_nv021482rm` | ConfidentialComputeApi | `0x8` | NON_PRIV | none; all-zero caps |
| 27 | `0x288` | NV0000_CTRL_CMD_GPU_GET_ACTIVE_DEVICE_IDS (cliresCtrlCmdGpuGetActiveDeviceIds) | 3076 | 1 (init) | `_nv019622rm` | RmClientResource | `0x10b` | NO_GPUS_LOCK+NO_GPUS_ACCESS+NON_PRIV+API_RO | attached-GPU table |
| 28 | `0x205` | NV0000_CTRL_CMD_GPU_GET_ID_INFO_V2 (cliresCtrlCmdGpuGetIdInfoV2) | 32 | 16 (init) | `_nv019625rm` | RmClientResource | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | attached-GPU table |
| 30 | `0x201` | NV0000_CTRL_CMD_GPU_GET_ATTACHED_IDS (cliresCtrlCmdGpuGetAttachedIds) | 128 | 16 (init) | `_nv019623rm` | RmClientResource | `0x10b` | NO_GPUS_LOCK+NO_GPUS_ACCESS+NON_PRIV+API_RO | attached-GPU table |
| 31 | `0x202` | NV0000_CTRL_CMD_GPU_GET_ID_INFO (cliresCtrlCmdGpuGetIdInfo) | 40 | 80 (init) | `_nv019626rm` | RmClientResource | `0x10109` | NO_GPUS_LOCK+NON_PRIV+API_RO | attached-GPU table |
| 36 | `0x801402` | NV0080_CTRL_CMD_HOST_GET_CAPS_V2 (deviceCtrlCmdHostGetCapsV2) | 3 | 8 (init) | `_nv022229rm` | Device | `0x518` | NON_PRIV+DEV_ONLY_LOCK+API_RO+CACHEABLE | KernelFifo host caps |
| 37 | `0x800292` | NV0080_CTRL_CMD_GPU_GET_CLASSLIST_V2 (deviceCtrlCmdGpuGetClasslistV2) | 804 | 8 (init) | `_nv022202rm` | Device | `0x1010b` | NO_GPUS_LOCK+NO_GPUS_ACCESS+NON_PRIV+API_RO | engine/class database (99 classes returned) |
| 38 | `0x800280` | NV0080_CTRL_CMD_GPU_GET_NUM_SUBDEVICES (deviceCtrlCmdGpuGetNumSubdevices) | 4 | 8 (init) | `_nv022207rm` | Device | `0x509` | NO_GPUS_LOCK+NON_PRIV+API_RO+CACHEABLE | none (1) |
| 45 | `0x20801303` | NV2080_CTRL_CMD_FB_GET_INFO_V2 (subdeviceCtrlCmdFbGetInfoV2) | 1028 | 40 (init) | `_nv057667rm` | Subdevice | `0x10118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | MemoryManager/heap/PMA sizes |
| 47 | `0x2080014a` | NV2080_CTRL_CMD_GPU_GET_GID_INFO (subdeviceCtrlCmdGpuGetGidInfo) | 268 | 16 (init) | `_nv057810rm` | Subdevice | `0x10118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | GPU UUID (SHA-1 GID) |
| 48 | `0x800289` | NV0080_CTRL_CMD_GPU_GET_VIRTUALIZATION_MODE (deviceCtrlCmdGpuGetVirtualizationMode) | 8 | 8 (init) | `_nv022213rm` | Device | `0x10b` | NO_GPUS_LOCK+NO_GPUS_ACCESS+NON_PRIV+API_RO | hypervisor mode (0) |
| 49 | `0x20810108` | (private) (closed-only) | 992 | 8 (init) | `_nv017850rm` | BinaryApi | `0x10208` | NON_PRIV+VGPU_HOST | licensing; zero reply |
| 51 | `0x20800102` | NV2080_CTRL_CMD_GPU_GET_INFO_V2 (subdeviceCtrlCmdGpuGetInfoV2) | 564 | 8 (init) | `_nv057817rm` | Subdevice | `0x30118` | NON_PRIV+DEV_ONLY_LOCK+API_RO+CACHE_BY_INPUT | GPU static info (11 queries) |
| 52 | `0x20801701` | NV2080_CTRL_CMD_MC_GET_ARCH_INFO (subdeviceCtrlCmdMcGetArchInfo) | 16 | 8 (init) | `_nv058218rm` | Subdevice | `0x1050b` | NO_GPUS_LOCK+NO_GPUS_ACCESS+NON_PRIV+API_RO+CACHEABLE | PMC_BOOT_0/42 decode |
| 53 | `0x20801823` | NV2080_CTRL_CMD_BUS_GET_INFO_V2 (subdeviceCtrlCmdBusGetInfoV2) | 420 | 16 (init) | `_nv057427rm` | Subdevice | `0x10118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | bus/PCIe config |
| 54 | `0x20801801` | NV2080_CTRL_CMD_BUS_GET_PCI_INFO (subdeviceCtrlCmdBusGetPciInfo) | 16 | 8 (init) | `_nv057435rm` | Subdevice | `0x10518` | NON_PRIV+DEV_ONLY_LOCK+API_RO+CACHEABLE | PCI ids |
| 56 | `0x20801803` | NV2080_CTRL_CMD_BUS_GET_PCI_BAR_INFO (subdeviceCtrlCmdBusGetPciBarInfo) | 200 | 8 (init) | `_nv057434rm` | Subdevice | `0x10518` | NON_PRIV+DEV_ONLY_LOCK+API_RO+CACHEABLE | BAR bases/sizes |
| 57 | `0x2080182a` | NV2080_CTRL_CMD_BUS_GET_PCIE_SUPPORTED_GPU_ATOMICS (subdeviceCtrlCmdBusGetPcieSupportedGpuAtomics) | 112 | 36 (init) status {0x0: 8, 0x56: 28} | `_nv057446rm` | Subdevice | `0x40048` | NON_PRIV+ROUTE_PHYS | PCIe atomics; 0x56 for every peer query |
| 58 | `0x2080012f` | NV2080_CTRL_CMD_GPU_QUERY_ECC_STATUS (subdeviceCtrlCmdGpuQueryEccStatus) | 1464 | 10 (ctx/init) | `_nv057871rm` | Subdevice | `0x50158` | NON_PRIV+DEV_ONLY_LOCK+ROUTE_PHYS+API_RO | ECC status/counters |
| 60 | `0x20800170` | NV2080_CTRL_CMD_GPU_GET_ENGINES_V2 (subdeviceCtrlCmdGpuGetEnginesV2) | 340 | 8 (init) | `_nv057800rm` | Subdevice | `0x10109` | NO_GPUS_LOCK+NON_PRIV+API_RO | FIFO engine table (15 engines) |
| 61 | `0x20800119` | NV2080_CTRL_CMD_GPU_GET_SIMULATION_INFO (subdeviceCtrlCmdGpuGetSimulationInfo) | 4 | 8 (init) | `_nv057843rm` | Subdevice | `0x50b` | NO_GPUS_LOCK+NO_GPUS_ACCESS+NON_PRIV+API_RO+CACHEABLE | none |
| 62 | `0x27b` | NV0000_CTRL_CMD_GPU_GET_MEMOP_ENABLE (cliresCtrlCmdGpuGetMemOpEnable) | 4 | 8 (init) | `_nv019630rm` | RmClientResource | `0x509` | NO_GPUS_LOCK+NON_PRIV+API_RO+CACHEABLE | none |
| 63 | `0x20801201` | NV2080_CTRL_CMD_GR_GET_INFO (subdeviceCtrlCmdKGrGetInfo) | 32 | 8 (init) | `_nv058173rm` | Subdevice | `0x118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | GR static info |
| 64 | `0x2080122a` | NV2080_CTRL_CMD_GR_GET_GPC_MASK (subdeviceCtrlCmdKGrGetGpcMask) | 24 | 8 (init) | `_nv058170rm` | Subdevice | `0x10118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | GR static info (GPC mask 0x3f) |
| 65 | `0x2080122b` | NV2080_CTRL_CMD_GR_GET_TPC_MASK (subdeviceCtrlCmdKGrGetTpcMask) | 24 | 48 (init) | `_nv058182rm` | Subdevice | `0x10118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | GR static info (TPC masks) |
| 71 | `0x20801227` | NV2080_CTRL_CMD_GR_GET_CAPS_V2 (subdeviceCtrlCmdKGrGetCapsV2) | 48 | 8 (init) | `_nv058160rm` | Subdevice | `0x10a` | NO_GPUS_ACCESS+NON_PRIV+API_RO | GR caps |
| 72 | `0x20802a0a` | NV2080_CTRL_CMD_CE_GET_ALL_CAPS (subdeviceCtrlCmdCeGetAllCaps) | 136 | 8 (init) | `_nv057478rm` | Subdevice | `0x10108` | NON_PRIV+API_RO | CE caps per engine |
| 73 | `0x20800195` | NV2080_CTRL_CMD_GPU_GET_COMPUTE_POLICY_CONFIG (subdeviceCtrlCmdGpuGetComputePolicyConfig) | 260 | 8 (init) | `_nv057789rm` | Subdevice | `0x10b` | NO_GPUS_LOCK+NO_GPUS_ACCESS+NON_PRIV+API_RO | compute policy (timeslice) |
| 74 | `0x2080121b` | NV2080_CTRL_CMD_GR_GET_GLOBAL_SM_ORDER (subdeviceCtrlCmdKGrGetGlobalSmOrder) | 9240 | 8 (init) | `_nv058169rm` | Subdevice | `0x118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | GR static info (SM order) |
| 75 | `0x20803801` | NV2080_CTRL_CMD_GRMGR_GET_GR_FS_INFO (subdeviceCtrlCmdGrmgrGetGrFsInfo) | 1928 | 8 (init) | `_nv057954rm` | Subdevice | `0x10248` | NON_PRIV+ROUTE_PHYS+VGPU_HOST | GR manager floorsweep info |
| 76 | `0x801307` | NV0080_CTRL_CMD_FB_GET_CAPS_V2 (deviceCtrlCmdFbGetCapsV2) | 3 | 8 (init) | `_nv022176rm` | Device | `0x509` | NO_GPUS_LOCK+NON_PRIV+API_RO+CACHEABLE | FB caps |
| 79 | `0xd01` | NV0000_CTRL_CMD_CLIENT_GET_ADDR_SPACE_TYPE (cliresCtrlCmdClientGetAddrSpaceType) | 12 | 55 (ctx/init) | `_nv019591rm` | RmClientResource | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | resource address-space lookup |
| 84 | `0x90e60101` | NV90E6_CTRL_CMD_MASTER_GET_ERROR_INTR_OFFSET_MASK (genapiCtrlCmdMasterGetErrorIntrOffsetMask) | 16 | 8 (init) | `_nv029304rm` | GenericEngineApi | `0x48` | NON_PRIV+ROUTE_PHYS | interrupt tree constants |
| 85 | `0x20803601` | NV2080_CTRL_CMD_GSP_GET_FEATURES (subdeviceCtrlCmdGspGetFeatures) | 72 | 9 (ctx/init) | `_nv057956rm` | Subdevice | `0x40549` | NO_GPUS_LOCK+NON_PRIV+ROUTE_PHYS+API_RO+CACHEABLE | none on non-GSP (zero reply) |
| 88 | `0x20800111` | NV2080_CTRL_CMD_GPU_GET_SHORT_NAME_STRING (subdeviceCtrlCmdGpuGetShortNameString) | 64 | 8 (init) | `_nv057842rm` | Subdevice | `0x50a` | NO_GPUS_ACCESS+NON_PRIV+API_RO+CACHEABLE | static name |
| 89 | `0x20800110` | NV2080_CTRL_CMD_GPU_GET_NAME_STRING (subdeviceCtrlCmdGpuGetNameString) | 132 | 8 (init) | `_nv057825rm` | Subdevice | `0x2010a` | NO_GPUS_ACCESS+NON_PRIV+API_RO+CACHE_BY_INPUT | static name |
| 91 | `0x20800131` | NV2080_CTRL_CMD_GPU_QUERY_COMPUTE_MODE_RULES (subdeviceCtrlCmdGpuQueryComputeModeRules) | 4 | 8 (init) | `_nv057864rm` | Subdevice | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | compute mode |
| 92 | `0x20808159` | (private) (closed-only) | 332 | 8 (init) | `_nv057845rm` | Subdevice | `0x83034a` | NO_GPUS_ACCESS+NON_PRIV+ROUTE_PHYS+API_RO+VGPU_HOST+CACHE_BY_INPUT | GPU+0x6d66 byte table |
| 604 | `0x136` | NV0000_CTRL_CMD_SYSTEM_GET_FABRIC_STATUS (cliresCtrlCmdSystemGetFabricStatus) | 4 | 1 (init) | `_nv019698rm` | RmClientResource | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | none |
| 605 | `0x2080220c` | NV2080_CTRL_CMD_RC_RELEASE_WATCHDOG_REQUESTS (subdeviceCtrlCmdRcReleaseWatchdogRequests) | 0 | 15 (init) | `_nv058617rm` | Subdevice | `0x18` | NON_PRIV+DEV_ONLY_LOCK | KernelRc watchdog |
| 606 | `0x20802210` | NV2080_CTRL_CMD_RC_SOFT_DISABLE_WATCHDOG (subdeviceCtrlCmdRcSoftDisableWatchdog) | 0 | 8 (init) | `_nv058619rm` | Subdevice | `0x18` | NON_PRIV+DEV_ONLY_LOCK | KernelRc watchdog |
| 621 | `0x13a` | NV0000_CTRL_CMD_SYSTEM_GET_P2P_CAPS_MATRIX (cliresCtrlCmdSystemGetP2pCapsMatrix) | 1352 | 1 (init) | `_nv019705rm` | RmClientResource | `0x10108` | NON_PRIV+API_RO | P2P/NVLink topology |
| 622 | `0x20808162` | (private) (closed-only) | 1 | 8 (init) | `_nv057749rm` | Subdevice | `0x1074a` | NO_GPUS_ACCESS+NON_PRIV+ROUTE_PHYS+API_RO+VGPU_HOST+CACHEABLE | GPU predicate bytes |
| 658 | `0x20803002` | NV2080_CTRL_CMD_NVLINK_GET_NVLINK_STATUS (subdeviceCtrlCmdBusGetNvlinkStatus) | 13344 | 8 (init) | `_nv057433rm` | Subdevice | `0x10108` | NON_PRIV+API_RO | NVLink state (13,344-byte reply) |
| 659 | `0x2080182b` | NV2080_CTRL_CMD_BUS_GET_C2C_INFO (subdeviceCtrlCmdBusGetC2CInfo) | 28 | 8 (init) | `_nv057419rm` | Subdevice | `0x50048` | NON_PRIV+ROUTE_PHYS | C2C (none) |
| 687 | `0x216` | NV0000_CTRL_CMD_GPU_DETACH_IDS (cliresCtrlCmdGpuDetachIds) | 128 | 7 (init) | `_nv019619rm` | RmClientResource | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | GPU manager detach |
| 734 | `0x503c0102` | NV503C_CTRL_CMD_REGISTER_VA_SPACE (thirdpartyp2pCtrlCmdRegisterVaSpace) | 16 | 1 (init) | `_nv059454rm` | ThirdPartyP2P | `0x8` | NON_PRIV | P2P bookkeeping on VA space |
| 740 | `0x20800145` | NV2080_CTRL_CMD_GPU_ACQUIRE_COMPUTE_MODE_RESERVATION (subdeviceCtrlCmdGpuAcquireComputeModeReservation) | 0 | 1 (ctx) | `_nv057773rm` | Subdevice | `0x118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | compute-mode reservation (GPU+0x1e34) |
| 771 | `0x80170d` | NV0080_CTRL_CMD_FIFO_GET_CHANNELLIST (deviceCtrlCmdFifoGetChannelList) | 24 | 32 (ctx) | `_nv022183rm` | Device | `0x109` | NO_GPUS_LOCK+NON_PRIV+API_RO | FIFO: channel id per handle |
| 773 | `0x906f0101` | NV906F_CTRL_GET_CLASS_ENGINEID (kchannelCtrlCmdGetClassEngineid) | 16 | 40 (ctx) | `_nv039929rm` | KernelChannel | `0x10008` | NON_PRIV | class->engine map (GR=1, CE=0xa) |
| 776 | `0xc36f0108` | NVC36F_CTRL_CMD_GPFIFO_GET_WORK_SUBMIT_TOKEN (kchannelCtrlCmdGpfifoGetWorkSubmitToken) | 4 | 32 (ctx) | `_nv039941rm` | KernelChannel | `0x10008` | NON_PRIV | FIFO: token = channel id (0x10..0x2f observed) |
| 777 | `0x20801218` | NV2080_CTRL_CMD_GR_GET_CTX_BUFFER_SIZE (subdeviceCtrlCmdKGrGetCtxBufferSize) | 16 | 8 (ctx) | `_nv058163rm` | Subdevice | `0x18` | NON_PRIV+DEV_ONLY_LOCK | GR ctx buffer sizes (0xea7000 total) |
| 868 | `0xa06c0101` | NVA06C_CTRL_CMD_GPFIFO_SCHEDULE (kchangrpapiCtrlCmdGpFifoSchedule) | 3 | 7 (ctx) | `_nv039890rm` | KernelChannelGroupApi | `0x10008` | NON_PRIV | FIFO runlist: enable TSG, write runlist |
| 1125 | `0x2080200a` | NV2080_CTRL_CMD_PERF_BOOST (subdeviceCtrlCmdKPerfBoost) | 8 | 2 (ctx/destroy) | `_nv058209rm` | Subdevice | `0x10318` | NON_PRIV+DEV_ONLY_LOCK+API_RO+VGPU_HOST | perf boost (PMU/perf) |
| 1206 | `0x83de0309` | NV83DE_CTRL_CMD_DEBUG_SET_EXCEPTION_MASK (ksmdbgssnCtrlCmdDebugSetExceptionMask_fcf1ac) | 4 | 1 (ctx) | `_nv042297rm` | KernelSMDebuggerSession | `0x10248` | NON_PRIV+ROUTE_PHYS+VGPU_HOST | GR per-channel exception mask |
| 1207 | `0x20801210` | NV2080_CTRL_CMD_GR_SET_CTXSW_PREEMPTION_MODE (subdeviceCtrlCmdKGrSetCtxswPreemptionMode) | 32 | 1 (ctx) | `_nv058205rm` | Subdevice | `0x10348` | NON_PRIV+ROUTE_PHYS+API_RO+VGPU_HOST | GR ctx preemption mode (CILP=2) on TSG |
| 1208 | `0xa06c0103` | NVA06C_CTRL_CMD_SET_TIMESLICE (kchangrpapiCtrlCmdSetTimeslice) | 8 | 1 (ctx) | `_nv039899rm` | KernelChannelGroupApi | `0x10008` | NON_PRIV | FIFO runlist timeslice (0x800 us) |
| 1212 | `0x801909` | NV0080_CTRL_CMD_PERF_CUDA_LIMIT_SET_CONTROL (deviceCtrlCmdKPerfCudaLimitSetControl) | 1 | 2 (ctx/destroy) | `_nv022243rm` | Device | `0x118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | perf limit bookkeeping |
| 1218 | `0x503c0104` | NV503C_CTRL_CMD_REGISTER_VIDMEM (thirdpartyp2pCtrlCmdRegisterVidmem) | 32 | 1 (alloc) | `_nv059456rm` | ThirdPartyP2P | `0x8` | NON_PRIV | P2P vidmem registration |
| 1231 | `0x503c0105` | NV503C_CTRL_CMD_UNREGISTER_VIDMEM (thirdpartyp2pCtrlCmdUnregisterVidmem) | 4 | 1 (free) | `_nv059458rm` | ThirdPartyP2P | `0x8` | NON_PRIV | P2P bookkeeping |
| 1263 | `0xa06c0105` | NVA06C_CTRL_CMD_PREEMPT (kchangrpapiCtrlCmdPreempt) | 8 | 1 (destroy) | `_nv039895rm` | KernelChannelGroupApi | `0x10248` | NON_PRIV+ROUTE_PHYS+VGPU_HOST | FIFO TSG preempt (hardware) |
| 1509 | `0x20800146` | NV2080_CTRL_CMD_GPU_RELEASE_COMPUTE_MODE_RESERVATION (subdeviceCtrlCmdGpuReleaseComputeModeReservation) | 0 | 1 (destroy) | `_nv057886rm` | Subdevice | `0x118` | NON_PRIV+DEV_ONLY_LOCK+API_RO | compute-mode reservation release |

Flag bits [S] `control.h`: 0x1 no GPUs lock, 0x2 no GPU access, 0x4 privileged, 0x8 non-privileged, 0x10 lock one
device only, 0x40 route to physical RM, 0x100 read-only API lock, 0x200 route to vGPU host, 0x400 cacheable,
0x20000 cacheable by input. No command used by the workload has the privileged bit or an access right.

### 3.6 UVM

Observed UVM ioctls (single visible GPU) [O]; RM entry points per ioctl are from reading the UVM source in the
reference tree [S], not from a trace:

| Ioctl | n | RM entry points reached (`nvUvmInterface*` -> `rm_gpu_ops_*`) |
|---|---|---|
| `UVM_INITIALIZE` 0x30000001, `UVM_MM_INITIALIZE` 0x4b (returns `NV_WARN_NOTHING_TO_DO` in the older capture), `UVM_PAGEABLE_MEM_ACCESS` 0x27 | 1 each | none |
| `UVM_REGISTER_GPU` 0x25 | 1 | `RegisterGpu` (takes a device reference, so the adapter is initialised), `SessionCreate`, `GetGpuInfo`, `DeviceCreate`, `GetFbInfo`, `GetEccInfo`, `QueryCaps`, `QueryCopyEnginesCaps`, `AddressSpaceCreate`, `GetPmaObject`, `PmaRegisterEvictionCallbacks`, `PmaAllocPages`/`PmaPinPages`, `MemoryAllocSys`/`MemoryAllocFB`/`MemoryCpuMap`, `TsgAllocate`, `ChannelAllocate`, `InitFaultInfo`, `OwnPageFaultIntr`, `InitAccessCntrInfo`, `GetNvlinkInfo`, `GetP2PCaps` |
| `UVM_REGISTER_GPU_VASPACE` 0x19 / `UNREGISTER` 0x1a | 1 / 1 | `DupAddressSpace`, `SetPageDirectory`; `UnsetPageDirectory`, `AddressSpaceDestroy` |
| `UVM_REGISTER_CHANNEL` 0x1b / `UNREGISTER` 0x1c | 32 / 32 | `RetainChannel`, `BindChannelResources`, `GetChannelResourcePtes`; `StopChannel`, `ReleaseChannel` |
| `UVM_CREATE_EXTERNAL_RANGE` 0x49 + `UVM_MAP_EXTERNAL_ALLOCATION` 0x21 | 27 + 27 | `DupMemory`, `GetExternalAllocPtes`, `FreeDupedHandle` |
| `UVM_FREE` 0x22 | 29 | none directly (page table updates go through UVM's own channel) |
| `UVM_CREATE_RANGE_GROUP` 0x17 / `DESTROY` 0x18 | 8 / 7 | none |
| `UVM_ALLOC_SEMAPHORE_POOL` 0x44, `UVM_VALIDATE_VA_RANGE` 0x48, `UVM_MAP_DYNAMIC_PARALLELISM_REGION` 0x41 | 1 each | none directly |

The closed object exports 73 `rm_gpu_ops_*` functions, each a ~100-byte runtime-entry thunk around one inner
function `_nv0467xxrm`..`_nv0468xxrm` (for example `retain_channel` -> `_nv046857rm`, `bind_channel_resources` ->
`_nv046776rm`, `get_external_alloc_ptes` -> `_nv046815rm`, `set_page_directory` -> `_nv046861rm`,
`dup_address_space` -> `_nv046800rm`, `channel_allocate` -> `_nv046786rm`, `pma_alloc_pages` -> `_nv046847rm`) [A].
The inner functions for the calls listed above are in section 4.

Consequences:

- The channel VA space is externally owned, so RM builds no page tables for it. UVM installs its own page directory
  (`SetPageDirectory`) and writes PTEs with its own kernel channel on a copy engine [S]. The transcript shows 279
  kernel writes to the doorbell register `0x810090` with tokens 0, 1 and 2 during the traced run [T], which is
  consistent with kernel-owned channels (ACR copy, UVM) using the same submission path as userspace; which token
  belongs to which owner is not established.
- GR context buffers of a channel in such a VA space are mapped by UVM through `BindChannelResources` and
  `GetChannelResourcePtes` [S]. The observed order agrees: libcuda registers all channels of a group with UVM before it
  enables the group with `0xa06c0101` [O].

### 3.7 Events and waiting

OS event mechanics (allocation in `rm_ioctl`, posting through `_nv052752rm` -> `nv_post_event`, poll in the open
layer) are documented in `analysis-580.178.04/reports/deep-rm-abi-lifetime.txt` and were not re-derived. What the
workload does [O]:

| Events | Parent | `notifyIndex` | Decoded |
|---|---|---|---|
| 1 | subdevice | `0x3800000c` | `SUBDEVICE_SPECIFIC|WITHOUT_EVENT_DATA|NONSTALL_INTR`, notifier 12 `NV2080_NOTIFIERS_GRAPHICS` |
| 6 | subdevice | `0x38000019`..`0x3800001e` | same flags, notifiers 25..30 = `CE2`..`CE7` |
| 4 | first 0xc3c0 object | `0x30000001`, `3`, `4`, `2` | `SUBDEVICE_SPECIFIC|WITHOUT_EVENT_DATA`, object notifiers 1..4 |

Each event has its own `/dev/nvidia0` fd: `open`, `REGISTER_FD(ctl fd)`, `ALLOC_OS_EVENT{hClient, hDevice, fd}`, then
`RM_ALLOC` class 0x79 issued on that fd with `data = fd`. All are dataless, so a post sets
`dataless_event_pending` and `poll()` returns `POLLPRI|POLLIN` [S] `nv.c:2296`.

How completion is detected:

- Between entry to `cuLaunchKernel` and return from `cuMemcpyDtoH_v2` there is no ioctl [O]. `poll`, `read`, `futex`
  and `ppoll` were not in the strace filter, so blocking on an event fd is neither shown nor excluded.
- Submission needs only mapped state: the write-only usermode mapping (doorbell), the BAR1 mapping holding GPFIFO
  and USERD, and the work-submit token (`0xc36f0108` returned `0x10`..`0x2f` for the 32 channels, i.e. the channel
  ids) [O]. Writing the token to `0x810090` after advancing `GP_PUT` in USERD is the public Volta protocol [S]; the
  userspace writes themselves are not captured anywhere.
- The context is created with flags 0 (`CU_CTX_SCHED_AUTO`) in the workload source. Whether libcuda then spins on
  a semaphore value or sleeps on the GR0 nonstall event is [I] only. Either way the nonstall interrupt for GR0 and
  CE2..CE7 will be raised by the pushbuffers libcuda builds if they contain the nonstall method, and must be
  acknowledged by the driver.
- Error reporting uses the 32 per-channel 4 KiB notifiers (`hObjectError`), which the kernel writes and userspace
  reads through its mapping, and the four object events.

## 4. Interfaces to other subsystems

| Direction | Interface | Notes |
|---|---|---|
| open layer -> RM | `rm_ioctl`, `rm_perform_version_check`, `rm_cleanup_file_private`, `rm_init_adapter`/`rm_shutdown_adapter`/`rm_disable_adapter`, `rm_isr`/`rm_isr_bh`, `rm_acquire_api_lock`/`rm_release_api_lock`, `rm_acquire_gpu_lock`, `rm_get_gpu_uuid`, `rm_get_gpu_numa_info`, `rm_is_supported_pci_device`, `rm_kernel_rmapi_op`, `rm_gpu_ops_*` (73), `rm_p2p_*`, `rm_dma_buf_*` | all present as named functions in the object [A]; 226 named functions in total, the rest are `_nv` symbols |
| RM -> open layer | `nv_get_file_private`, `nv_put_file_private`, `nv_get_ctl_state`, `nv_get_adapter_state`, `nv_add_mapping_context_to_file`, `nv_check_usermap_access_params`, `os_match_mmap_offset`, `nv_get_event`, `nv_post_event`, `os_alloc_mem`, `os_memcpy_to_user` | undefined symbols referenced from `rm_ioctl`, `_nv000800rm`, `_nv054155rm` [A] |
| RM API -> resource server | `_nv029076rm` (`g_resServ`), `_nv056303rm` (`serverControl`), `_nv056384rm` (client lookup), `_nv000856rm`, `_nv047878rm` | [A]/[D] |
| RM API -> engines | through the class constructors and control handlers in the tables of 2.5 and 3.5 | FIFO: 0xa06c, 0x9067, 0xc36f, 0xc361 and the `0xa06c*`, `0xc36f*`, `0x906f*`, `0x80170d` controls. GR: 0xc3c0, 0x83de and the `0x208012xx` controls. CE: 0xc3b5, `0x20802a0a`. Memory: 0x40, 0x3e, 0x71, 0x50a0, 0x90f1, `0x20801303`, `0x801307`. Bus: mappings, `0x208018xx` |
| UVM -> RM | `rm_gpu_ops_*` inner functions: address_space_create `_nv046771rm`, address_space_destroy `_nv046772rm`, bind_channel_resources `_nv046776rm`, channel_allocate `_nv046786rm`, channel_destroy `_nv046787rm`, create_session `_nv046789rm`, destroy_fault_info `_nv046791rm`, destroy_session `_nv046793rm`, device_create `_nv046795rm`, device_destroy `_nv046796rm`, dup_address_space `_nv046800rm`, dup_allocation `_nv046801rm`, dup_memory `_nv046802rm`, free_duped_handle `_nv046808rm`, get_channel_resource_ptes `_nv046811rm`, get_ecc_info `_nv046812rm`, get_external_alloc_ptes `_nv046815rm`, get_fb_info `_nv046817rm`, get_gpu_info `_nv046818rm`, get_non_replayable_faults `_nv046820rm`, get_nvlink_info `_nv046821rm`, get_p2p_caps `_nv046822rm`, get_pma_object `_nv046823rm`, has_pending_non_replayable_faults `_nv046825rm`, init_access_cntr_info `_nv046827rm`, init_fault_info `_nv046828rm`, memory_alloc_fb `_nv046833rm`, memory_alloc_sys `_nv046834rm`, memory_cpu_map `_nv046836rm`, memory_free `_nv046838rm`, own_page_fault_intr `_nv046839rm`, pma_alloc_pages `_nv046847rm`, pma_free_pages `_nv046848rm`, pma_pin_pages `_nv046849rm`, pma_register_callbacks `_nv051475rm`, query_caps `_nv046850rm`, query_ces_caps `_nv046851rm`, release_channel `_nv046853rm`, retain_channel `_nv046857rm`, service_device_interrupts_rm `_nv046860rm`, set_page_directory `_nv046861rm`, stop_channel `_nv046863rm`, tsg_allocate `_nv046865rm`, tsg_destroy `_nv046866rm`, unset_page_directory `_nv046867rm` | [A] first call target in each thunk |

Locks and lifetime rules visible at this layer:

| Rule | Evidence |
|---|---|
| One RM API lock (read/write): `_nv054246rm(flags, module)` acquires, `_nv054250rm` releases. `REGISTER_FD`, `rm_create_mmap_context` and `rm_update_device_mapping_info` take it explicitly | [A] call lists; names by [S] position in `osapi.c`/`escape.c` |
| GPUs lock: `_nv054115rm`/`_nv054117rm`, taken after the API lock in `rm_create_mmap_context` and conditionally in `_rmapiRmControl` | [A] call order in `_nv054155rm`; [D] |
| Controls: API lock read-only when flag 0x100, otherwise write; no GPUs lock when flag 0x1; one device only when 0x10. In the workload, 47 of the 67 table-backed commands are read-only-API, 23 run without the GPUs lock and 19 lock one device only | flags [A]; rule [S] `serverControlLookupLockFlags` |
| Allocation: classes with flag bit5 take the API lock read-only on alloc (all channel, memory and device classes here); bit0/bit1 make the resource server take the GPUs lock on alloc/free. 0x90f1, 0x50a0, 0x40, 0xa06c, 0xc36f (`0x2122`) take it only on free; their constructors lock internally. 0x9067 (`0x1215c`) uses the GPU-group lock. 0x79 and 0x83de (`0xe123`, `0xe173`) lock two clients | flags [A]; meaning [S] |
| Lock order: API lock, then client lock, then GPUs lock | [S] `rs_server.c`; consistent with [A] order in `_nv054155rm` |
| Free order on client teardown: `freePriority` 1 first. The 16 priority-1 classes include 0xa06c and 0xc36f | [A] table |
| Freeing the root (`hObjectOld == hRoot`, status 0) purges the client's OS events; closing the file frees every client it owns (`rm_cleanup_file_private`), which is how the device, subdevice and VA spaces of this workload are released | [A] dispatcher; [S] |
| Freeing a handle that does not exist returns `NV_OK` | [O] records 29, 94; [S] `RS_COMPATABILITY_MODE` |
| OS events are keyed by `(hClient, fd)`; duplicate returns 0x1a, missing free returns 0x28 | [D] `rm_ioctl` |
| A node fd carries at most one mapping context and at most one registered control fd | [S] `nv-usermap.c`; [A] CAS at +0x58/+0x68 |

## 5. What the Rust driver already reproduces, and what it lacks

From a read-only survey of the tree (file references in the survey were not re-checked line by line):

| Area | Present | Missing |
|---|---|---|
| Nodes | `/dev/nvidia-rsctl` (misc, 0600) with open/release/ioctl/compat_ioctl; `/dev/nvidia-rs-<BDF>` with open only (`kernel-open/nvidia/diagnostic.c`, `gpu_owner.c`) | `/dev/nvidiactl` (195:255), `/dev/nvidiaN` (195:N), `/dev/nvidia-uvm`, `/proc/driver/nvidia/params`; no `mmap`, no `poll` |
| Escapes | 0x29, 0x2a, 0x2b envelopes; 0xc8 with an empty inventory; 0xce/0xcf bookkeeping; 0xd2; 0xd3 (`src/nvidia/kernel/protocol.rs`, `src/nvidia/src/transport.rs`) | 0x27, 0x4e, 0x4f, 0x5e, 0xc9, 0xd6, 0xd7 return `-ENOTTY`; ABI structs for several exist in `src/common/abi/src/lib.rs` but are unused |
| Class table | all 279 records generated from the same table (`src/nvidia/src/resources.rs`, `tools/generate_resources.py`), parent and multi-instance checks, parameter-size policy | `freePriority` and flags are not acted on; backend is `NoHardware` (`src/nvidia/src/rm.rs`), so only 0x0/0x1/0x41 allocate; all 19 other workload classes return 0x56 |
| Controls | NULL command, 0xd02, validation of 0xd01; unreachable helpers for 0x801402, 0x800292, 0x800280, 0x20808159, 0x20808162, 0x20810108 | no control table (flags, access, size per command); none of the 68 workload commands is answered on the live path |
| Locks | per-file and device mutexes on the ioctl path; an `rm_api` mutex used by first open only | API read/write lock, client lock and GPUs lock on the ioctl path |
| Events | record table with begin/finish posting discipline (`src/nvidia/src/events.rs`) | delivery queue, wakeup, `poll`, nonstall interrupt source |
| UVM | none | everything in 3.6 |
| Channels | encoders and builders for GPFIFO entries, RAMFC, USERD, runlist, the hello QMD and pushbuffer (`src/nvidia/src/compute/`, `src/nvidia/kernel/native_channel.rs`, `native_program.rs`), all dead code outside tests | no path from an ioctl to any of it |

Ledger states (`reports/parity-ledger.json`): `kernel_interface` "partial_live_software_compat",
`client_resource_management` "partial", `events_sync` "partial", `uvm` "unimplemented", `cuda_execution`
"original_native_sm70_baseline_verified_replacement_execution_unimplemented".

## 6. Minimal bring-up checklist for unmodified `native-hello`

Engine preconditions: first open complete; memory manager with a video heap and BAR1; FIFO with runlists for GR0
and COPY2..COPY7 and the usermode region; GR loaded with static info and a golden context; copy engines; stall and
nonstall interrupt service.

| # | Item | Inputs | Depends on | Success criterion |
|---|---|---|---|---|
| 1 | Nodes `nvidiactl` 195:255, `nvidia0` 195:0 with ioctl, mmap, poll, release; `/proc/driver/nvidia/params` (read 52 times) and the major in `/proc/devices` | open layer | none | libcuda opens both; `SYS_PARAMS`, `CARD_INFO` (72 bytes per GPU slot, 32 slots), `NUMA_INFO` (560 bytes), `REGISTER_FD` answer as in records 1-2, 32-33 |
| 2 | Root client: class 0 -> 0x41; free; implicit free on close; free of unknown handle returns OK | - | resource server | records 3-8 |
| 3 | Client controls `0x101`, `0xd04`, `0x1f0`, `0x214`, `0xa04`, `0x215`, `0x288`, `0x205`, `0x201`, `0x202`, `0x27b`, `0xd01`, `0x136`, `0x13a`, `0x216`; class 0xcb33 and `0xcb330101` | PCI probe table, attached-GPU table | adapter initialised by `0x215`/node open | status 0 and replies consistent with a one-GPU system (the capture is from an eight-GPU system) |
| 4 | 0x80, 0x2080, 0x2081 and the per-GPU controls of 3.4 B (36 distinct commands, 50 calls) | static GPU info, FB sizes, GR static info, CE caps, ECC, engine list | memory manager, FIFO engine table, GR static info, CE | replies equal the original's for the same board, except live counters |
| 5 | 0xc361 and 0x90e6 with `RM_MAP_MEMORY` + mmap of BAR0 `+0x810000` (64 KiB, write) and `+0` (4 KiB, read); `0x90e60101` | BAR0 | bus | userspace mapping reads PMC and can write the doorbell |
| 6 | 0x90f1 twice (externally owned with faulting; RM-managed at 0x5000000) | params in 2.5 | GMMU | returned `vaSize` values as observed |
| 7 | Post-loop controls `0x2080220c`, `0x20802210`, `0x20808162`, `0x20803002`, `0x2080182b` | - | RC watchdog state, NVLink state | status 0 |
| 8 | UVM: either the stock module on a Rust `rm_gpu_ops` layer, or a replacement that honours the 16 ioctls | 3.6 | PMA, CE channel for UVM, fault buffers, external page directory | `UVM_REGISTER_GPU` and `UVM_REGISTER_GPU_VASPACE` return 0 |
| 9 | 0x50a0, 0x503c, `0x503c0102`; `0x20803601`; `0x20800145` | - | VA space | status 0 |
| 10 | 0x40 (video heap) with `UVM_MAP_EXTERNAL_ALLOCATION`; BAR1 CPU mapping and `RM_UPDATE_DEVICE_MAPPING_INFO`; 0x3e with CPU mapping; 0x71 from user pages | sizes in 2.5 | heap/PMA, BAR1, system memory, DMA | userspace can write a GPFIFO entry and USERD through BAR1; GPU sees mapped buffers |
| 11 | 0xa06c (GR0), 0x9067, then per channel 0x3e notifier, 0xc36f with client USERD in video memory, `0x80170d`, 0xc3c0, `0x906f0101`, 0xc3b5, `0xc36f0108`, `0x20801218` | params in 2.5 | FIFO channel and TSG state, instance block, GR context and subcontext, CE context | channel ids returned; token equals channel id |
| 12 | `UVM_REGISTER_CHANNEL` (context buffers mapped into the external VA space), then `0xa06c0101` | - | UVM item 8, runlist submit | group on the runlist, enabled |
| 13 | The same for COPY2..COPY7 (4 channels each) | engineType 0xb..0x10 | six CE runlists | 24 more channels |
| 14 | 0x79 on the subdevice (GR0, CE2..CE7 nonstall) and on the compute object; `ALLOC_OS_EVENT`; poll | 3.7 | nonstall interrupt path, event queue | a nonstall interrupt wakes the right fd |
| 15 | 0x83de, `0x83de0309`, `0x20801210`, `0xa06c0103`, `0x801909`, `0x2080200a`, `0x2080012f` | - | GR context (CILP), runlist timeslice, perf | status 0 |
| 16 | Run: no kernel entry; GPU executes GPFIFO work on doorbell; faults and errors reach the notifiers | - | everything above | 64 output words verified |
| 17 | Teardown: `0xa06c0105`, `UVM_UNREGISTER_CHANNEL`, frees in the order of 3.4 F, `0x20800146`, close | - | TSG preempt, channel disable, runlist update | no leak; next run passes |

The smallest class set is therefore the 20 classes of 2.5; nothing in the capture suggests libcuda tolerates a
failure of any of them (every allocation and every control except the 28 peer `0x2080182a` queries returned 0), but
tolerance was not tested.

## 7. Open questions

| Question | How to settle |
|---|---|
| Does libcuda block in `poll()` on the GR0 event fd during `cuCtxSynchronize`, or spin? | Re-run the baseline with `strace -f` including `poll,ppoll,read,futex,epoll_wait`, or a Frida hook on `poll` |
| Which `rm_gpu_ops_*` functions does stock UVM call for this workload on a V100, and in what order? | kprobes or ftrace on the 73 `rm_gpu_ops_*` symbols during a baseline run |
| Which controls and classes can fail without libcuda aborting (for example NVLink status, ECC, P2P, debugger, perf boost, the six copy groups)? | Fault-injection against the original is not possible; test against the Rust node once items 1-4 exist, or read libcuda |
| What does the compute channel pushbuffer contain (nonstall method, semaphore release target)? | Dump the GPFIFO and pushbuffer pages from the process after `cuLaunchKernel` on the original driver |
| Exact reply bytes of `CARD_INFO`, `NUMA_INFO`, `0x800292`, `0x20800102`, `0x20801303` for a one-GPU system | The capture holds them for an eight-GPU system; diff against the first Rust replies |
| Meaning of the field written back at +0x84 of the channel parameters and of the 16 bytes of the 0xc3c0 parameters | Read `_nv039920rm` and `_nv041197rm` at assembly level (fifo and graphics dossiers) |
| Constructor identities in 2.5 are by call edge and size only | Compare each against the public `*Construct_IMPL` |
| Are `SetPageDirectory` and channel resource binding usable on GV100 without replayable-fault ownership? | Read `_nv046861rm`, `_nv046828rm`, `_nv046839rm` |
| Owner of doorbell tokens 0, 1, 2 in the transcript | Correlate with channel allocation in the fifo dossier |

## Addendum 2026-11-19: how the baseline workload waits (original-driver observation)

Method: `strace -f` of `target/hardware-hello/native-hello` on `0000:b3:00.0` under the original
driver, tracing `poll, ppoll, openat, eventfd2, pipe2, close` (and, in a first run, `futex, read,
select, epoll_*`). Captures: `target/observe/native-hello-wait.strace` and
`native-hello-wait2.strace`. Both runs verified 64 words.

- [O] 45 `poll` calls and 65 `futex` calls in the whole run; no `ppoll`, `select` or `epoll`.
- [O] A helper thread polls a growing set of descriptors with timeouts of 100 ms or less: one
  eventfd plus 11 further descriptors (37, 39, ..., 49, 52, 54, 56, 58 in the second run). Their
  creating call was not captured by the traced syscall set. [I] Their count equals the 11 OS
  events of finding 9, so they are probably the per-event device descriptors.
- [O] Of 29 polls that returned ready, every ready descriptor was an eventfd. None of the 11
  other descriptors ever reported `POLLIN`, in either run.
- [I] So for this workload no driver-delivered event was needed for completion: the wait is
  satisfied without the device descriptors becoming readable. A reimplementation must still accept
  `poll` on those descriptors without error; delivering events is not required for `native-hello`.
- Open: identify the creating syscall of the 11 descriptors (add `open, dup, dup3, fcntl` to the
  trace), and repeat with a longer kernel to see whether an event is ever delivered.
