# First-open spine and GPU object model (580.178.04, GV100)

Target `nv-kernel.o_binary` SHA-256 `5269a23f...6f4b`. Addresses are ELF `.text` offsets unless marked
"Ghidra" (Ghidra address = ELF offset + 0x0616f810). Machine-readable companion:
`analysis/closed-driver-580/first-open-spine.json` (child table, order list, stage slots, engine sequences,
GPU property bytes, fourth-binder slots).

Evidence classes: **[A]** instructions read (relocation-aware objdump of the object, same content as REA
`inspect_with_objdump`; REA Ghidra `procedure_callers`/`procedure_pseudo_code` used for cross-checks),
**[A-emu]** original instructions executed in Unicorn *for this dossier* (not a repo oracle),
**[D]** decompiler pseudocode only, **[S]** public-source match (580.178.04 open tree; match by control
flow, strings and call shape), **[T]** `target/trace/b3-bar0.txt`, **[E]** existing repo oracle, **[I]** inference.

## 1. Purpose and scope

The spine is everything between `rm_init_adapter` and "RmInitAdapter succeeded": mapping BAR0, attaching the
GPU to the GPU manager (which is where the `OBJGPU` and all engine children are **constructed** — at first
open, not at probe), the closed-only VBIOS/reset block, the three stage wrappers, and the tail. This dossier
settles: the ordered step list of `_nv000790rm`; the reset arm a V100 takes; the complete child table of the
GPU object; the GV100 engine order for every stage with wrapper and class body; the lock context; the
matching shutdown path. It does not analyse engine bodies (other dossiers).

## 2. Objects and state

### 2.1 OS-layer structures

| Object | Field (offset) | Meaning | Evidence |
|---|---|---|---|
| `nv_state_t` (`nv`, arg of `_nv000790rm`) | +0x00 | `priv` → `nv_priv_t` | [D][S] |
| | +0x10 | `flags`: 0x8 P2P_UNSUPPORTED_CHIPSET, 0x10 SOC display, 0x80 PASSTHRU, 0x200 (set from GPU+978), 0x400 TRIGGER_FLR, 0x800 PERSISTENT_SW_STATE, 0x1000 IN_RECOVERY | [A] masks at d6e0f5.., [S] names |
| | +0x14/+0x18/+0x19/+0x1a, +0x1c/+0x1e | PCI domain/bus/slot/function, vendor/device id | [D] |
| | +0x28 | `iovaspace_id` (−1 = none) | [D][S] |
| | +0x108 (`[0x21]`) | `regs` → {cpu_address, size, …, +0x18 map, +0x20 map_u} | [D][S] |
| | +0x140 (`[0x28]`) | `fb` (BAR1) | [D][S] |
| | +0x148/+0x150 | `ud.cpu_address`, `ud.size` (USERD BAR1 window, written at the tail) | [D][S] |
| | +0x17c | `interrupt_line` | [D][S] |
| | +0x28b, +0x30c | `primary_vga`, `client_managed_console` | [D][S] |
| | +0x2c8..+0x2cb | `request_firmware`, `request_fw_client_rm`, `allow_fallback_to_monolithic_rm`, log-firmware flag | [D][S] |
| | +0x2ce, +0x2cf | `is_external_gpu`, `preserve_vidmem_allocations` | [D][S] |
| | +0x2e0.. | RM API handles (client, device, subdevice, i2c, display-common) | [D][S] |
| `nv_priv_t` (`nvp`) | +0x00 | `pGpu` | [D] (`_nv000842rm`) |
| | +0x48 | init flags: 0x1 HAL, 0x2 HAL_COMPONENTS, 0x4 GPU_STATE, 0x8 GPU_STATE_LOAD, 0x10 FIFO_WATCHDOG, 0x20 CORE_LOGIC, 0x40 GPUMGR_ATTACH, 0x80 PUBLIC_I2C, 0x100 SCALABILITY, 0x200 DMA | [A] `orl` sites + [S] order of setting; consumers in `_nv000842rm` [D] |
| | +0x4c | `status` (0x59 at entry, 0 on success; 0x56/0x1c/0x45 on specific failures) | [D][S] |
| | +0x1d0/+0x1d8 | cached VBIOS image pointer / size (survives re-init) | [A] d6f3c4..d6f40e |
| | +0x240/+0x241 | from GPU_GET_INFO_V2 (index 0x33, 0x35) | [D] |
| | +0x254 | `pmc_boot_42` | [D][S] |
| `OBJSYS` (`_nv029075rm` global) | +0x208 `pCl`, +0x210, +0x230 `pVmm`, +0x238 hypervisor, +0x1e0 `pGpuMgr`, +0x250 (arg of `_nv026019rm`) | | [D][S] by use |

### 2.2 GPU object (`OBJGPU`): non-child fields used by the spine

| Offset | Meaning | Evidence |
|---|---|---|
| +0x80 / +0x88 | → chip HAL / RM-variant HAL descriptor; u16 index at +0x10 of each (GV100: 0x23 / 2) | [A] `_nv005825rm` head |
| +0xa0..+0x848 | HAL function slots from binders `_nv005978rm`, `_nv005980rm`, `_nv005982rm` (246 slots, `reports/gv100-engine-hal-bindings.json`) | [E] |
| **+0x850..+0x900** | 23 more slots from a **fourth binder `_nv005984rm`**, missing from the repo table (§2.5) | [A-emu] |
| +0xb0/+0xb8/+0xc0 | PF PreInit `_nv031221rm` / PF StateLoad `_nv031218rm` / StateDestroy `_nv031210rm` | [A] callers `_nv031503rm`, `_nv031502rm`, `_nv000842rm` |
| +0x90f | PRIMARY_DEVICE | [D][S] |
| +0x911, +0x912 | ALTERNATE_TREE_ENABLED, ALTERNATE_TREE_HANDLE_LOCKLESS (set to 1,1 in the spine) | [D][S] |
| +0x915, +0x917, +0x918(u16), +0x91d | sanity gate of `_nv031503rm` (must be 1, 0, 0, 0) | [A] 3a0f2..3a115 |
| +0x91f | ALLOW_PAGE_RETIREMENT | [D][S] |
| +0x921, +0x923, +0x924, +0x929 | TEGRA_SOC_NVDISPLAY, TRIGGER_PCIE_FLR, CLKS_IN_TEGRA_SOC, "VBIOS query true" (set from `_nv060180rm`, gates POST) | [D][S]/[D] |
| +0x94d | IS_EXTERNAL_GPU | [D][S] |
| +0x96f | set to 1 right after the first-open reset + timer init | [A] d6f49e, d6f264 |
| +0x978, +0x979 | IS_SOC_SDM, DISP_PB_REQUIRES_SMMU_BYPASS | [D][S] |
| +0x984, +0x985 | set by `_nv031221rm` from OBJVBIOS+0x58c and chipset ids | [D] REA Ghidra |
| +0x9a0 | selects reset arm B when non-zero; **0 on GV100** | [A] d6eeda, [A-emu] |
| +0x9d8 | `pOsGpuInfo` (= `nv`) | [D] |
| +0xc98 | simulation-like flag that skips the PCI subsystem read | [D] |
| +0xc9c, +0xca4, +0xcac | gpuInstance, gpuId, deviceInstance | [A] `_nv031028rm`, `_nv031503rm`, [D] `_nv000842rm` |
| +0xd48, +0xd64 | fb physical address, IntLine | [D][S] |
| +0xd80 / +0xd88 | `pChildrenPresent` / `numChildrenPresent` | [A] 5da962..5da986 |
| +0xd90 | class DB array | [A] 5dab05 |
| +0xda0, +0xdb0, +0xdb8, +0xda8, +0xdc0 | engine descriptor lists init / load / unload / destroy, count | [A] 5da9a9..5daa28 |
| +0xe00, +0xe01, +0xe02 | IS_VIRTUAL, IS_GSP_CLIENT, IS_DCE_CLIENT (all 0 on bare-metal GV100) | [D][S], [A-emu] initial 0 |
| +0x1e58 | simMode = −1 | [A] 5da747 |
| +0x4120 | `registerAccess` (arg of `regRead032` = `_nv053907rm`) | [A] |
| +0x4128 | fb mapping | [D][S] |
| +0x416c | `sriovState.virtualRegPhysOffset` | [A][S] |
| +0x4298 | physical RM API control function pointer | [D] |
| +0x4de6 | IS_PASSTHRU | [D][S] |

GV100 values of every byte written by the GPU data-field initializer `_nv005825rm` are in the JSON
(`gpu_object_properties_gv100`, 120 bytes) [A-emu]. Non-zero ones: 0x915, 0x932, 0x937, 0x95f, 0x96e, 0x979,
0x999, 0xcac=0x20, 0x4140, 0x4dd8, 0x5310, 0x5421, 0x5440, 0x546a, 0x6aac=2, 0x6d2a, 0x6d2b, 0x6d3c, 0x6d47,
0x6d4f, 0x6d50, 0x6d52, 0x6d53, 0x6d54, 0x6d56, 0x6d57, 0x6d58. The repo report has `gpu_object.hal_properties`
empty; this fills it.

### 2.3 Child table of the GPU object (definitive)

Source: the 96 call sites of the local `gpuCreateObject` (0x5d3250) inside `gpuCreateChildObjects`
`_nv030241rm` (0x5d3520): `esi` = class id, `rdx` = instance, `rcx` = `&pGpu->child` [A]. Names: class id
looked up in `__nvoc_class_id_*` of the public tree [S]. "GV100" = instance count in the children-present
table `.rodata+0x4c63760` (75 entries × {classId, instances, pClassDef}) returned by `_nv030452rm` = GPU HAL
slot +0x2e0 [A]. Class def = `{u32 size, u32 classId, u32 providerId, pad, objCreate fn, …}` [A]. "Construct"
= ConstructEngine wrapper → class body (wrapper jumps through the object's metadata block) [A].
Engine ordinal / load position = index in the **runtime** 78-entry lists (§3.4), equal to
`reports/gpu-stage-engine-worklist.json` (no mismatch over all 78 entries and load positions).

| GPU off | slots | class id | class | create pass | GV100 | class def / objCreate / size | ConstructEngine wrapper→body | ord | load |
|---|---|---|---|---|---|---|---|---|---|
| +0x1e70 | 1 | 0xd73cf9 | Jtag | early | 1 | `_nv002991rm` / `_nv006158rm` / 0x118 | default | – | – |
| +0x1e78 | 1 | 0x95ba71 | OBJFUSE | early | 1 | `_nv003106rm` / `_nv006265rm` / 0x318 | `_nv004206rm`→`_nv028937rm` | – | – |
| +0x1e80 | 1 | 0xba06f5 | Pxuc | early | — | | | | |
| +0x1e88 | 1 | 0xd1c956 | OBJBIF | early | 1 | `_nv003083rm` / `_nv006243rm` / 0x12d8 | `_nv004040rm`→`_nv017157rm` | 1 | 1 |
| +0x1e90 | 1 | 0xdbe523 | KernelBif | early | 1 | `_nv002992rm` / `_nv006159rm` / 0x23e8 | `_nv003757rm`→`_nv039104rm` | 2 | 2 |
| +0x1e98 | 1 | 0x2487e2 | Nne | early | — | | | | |
| +0x1ea0 | 1 | 0x9aad0e | OBJMC | late | 1 | `_nv003135rm` / `_nv006292rm` / 0x1d8 | `_nv004305rm`→`_nv043560rm` | 7 | 7 |
| +0x1ea8 | 1 | 0x3827ff | KernelMc | late | 1 | `_nv003023rm` / `_nv006188rm` / 0x110 | default | 8 | 8 |
| +0x1eb0 | 1 | 0x4c57c4 | PrivRing | late | 1 | `_nv003233rm` / `_nv006373rm` / 0x200 | `_nv004699rm`→`_nv053008rm` | 9 | 9 |
| +0x1eb8 | 1 | 0x5ca633 | SwIntr | late | 1 | `_nv003271rm` / `_nv006407rm` / 0x190 | default | 10 | 10 |
| +0x1ec0 | 1 | 0x174e21 | MemorySystem | late | 1 | `_nv003061rm` / `_nv006224rm` / 0x8da0 | `_nv003975rm`→`_nv044436rm` | 16 | 16 |
| +0x1ec8 | 1 | 0x7faff1 | KernelMemorySystem | late | 1 | `_nv003024rm` / `_nv006189rm` / 0x518 | `_nv003873rm`→`_nv041583rm` | 17 | 17 |
| +0x1ed0 | 1 | 0x22ad47 | MemoryManager | late | 1 | `_nv003058rm` / `_nv006221rm` / 0xd10 | `_nv003951rm`→`_nv043850rm` | 18 | 18 |
| +0x1ed8 | 1 | 0x8a20bf | OBJFBFLCN | late | 1 | `_nv003101rm` / `_nv006261rm` / 0x288 | `_nv004173rm`→`_nv027196rm` | 26 | 30 |
| +0x1ee0 | 1 | 0xbb32b9 | OBJHSHUBMANAGER | late | 1 | `_nv003127rm` / `_nv006285rm` / 0x138 | default | 14 | 14 |
| +0x1ee8 | 12 | 0x5b3331 | Hshub | late | 1 | `_nv002976rm` / `_nv006147rm` / 0x308 | `_nv003723rm`→`_nv035667rm` | 15 | 15 |
| +0x1f48 | 1 | 0x45da4a | OBJSEQ | late | 1 | `_nv003158rm` / `_nv006311rm` / 0x350 | `_nv004472rm`→`_nv056226rm` | – | – |
| +0x1f50 | 1 | 0x9d93b2 | GpuMutexMgr | late | 1 | `_nv002959rm` / `_nv006130rm` / 0x528 | default | – | – |
| +0x1f58 | 1 | 0x55952e | KernelDisplay | late | 1 (removed) | `_nv003004rm` / `_nv006170rm` / 0x368 | `_nv003805rm`→`_nv040082rm` | – | – |
| +0x1f60 | 1 | 0x9ddede | **OBJTMR** | early | 1 | `_nv003164rm` / `_nv006317rm` / 0x2530 | `_nv004475rm`→`_nv059547rm` | 12 | 12 |
| +0x1f68 | 1 | 0x4a89e4 | (no public id) | late | — | | | | |
| +0x1f70 | 1 | 0xd1755e | OBJDISP | late | 1 (removed) | `_nv003095rm` / `_nv006255rm` / 0x580e0 | `_nv004125rm`→`_nv022921rm` | – | – |
| +0x1f78 | 1 | 0xcc4c31 | OBJBUS | late | 1 | `_nv003086rm` / `_nv006246rm` / 0x670 | `_nv004079rm`→`_nv018445rm` | 24 | 24 |
| +0x1f80 | 1 | 0xd2ac57 | KernelBus | late | 1 | `_nv002993rm` / `_nv006160rm` / 0xad10 | `_nv003762rm`→`_nv039327rm` | 25 | 25 |
| +0x1f88 | 1 | 0xd7a41d | OBJGMMU | late | 1 | `_nv003107rm` / `_nv006266rm` / 0x900 | `_nv004207rm`→`_nv029403rm` | 22 | 22 |
| +0x1f90 | 1 | 0x29362f | KernelGmmu | late | 1 | `_nv003008rm` / `_nv006173rm` / 0x6730 | `_nv003826rm`→`_nv040666rm` | 23 | 23 |
| +0x1f98 | 1 | 0x2f36c9 | KernelSec2 | late | — | | | | |
| +0x1fa0 | 1 | 0x311d4e | KernelGsp | late | — | | | | |
| +0x1fa8 | 1 | 0x61649c | OBJDCECLIENTRM | late | — | | | | |
| +0x1fb0 | 1 | 0x899e48 | VirtMemAllocator | late | 1 | `_nv003296rm` / `_nv006430rm` / 0x138 | `_nv004804rm`→`_nv026097rm` | 27 | 35 |
| +0x1fb8 | 1 | 0x2f465a | GraphicsManager | late | 1 | `_nv002965rm` / `_nv006136rm` / 0x698 | `_nv003636rm`→`_nv033946rm` | 29 | 36 |
| +0x1fc0 | 1 | 0xfd75d0 | MIGManager | late | 1 | `_nv003046rm` / `_nv006210rm` / 0x2e8 | `_nv003932rm`→`_nv046091rm` | 30 | 37 |
| +0x1fc8 | 1 | 0x01c1bf | KernelMIGManager | late | 1 | `_nv003022rm` / `_nv006187rm` / 0x3ef8 | `_nv003868rm`→`_nv041718rm` | 31 | 38 |
| +0x1fd0 | 1 | 0xd22179 | KernelGraphicsManager | late | 1 | `_nv003012rm` / `_nv006177rm` / 0x3e8 | `_nv003839rm`→`_nv041162rm` | 32 | 39 |
| +0x1fd8 | 8 | 0xd334df | Graphics | late | 1 | `_nv002962rm` / `_nv006133rm` / 0x45f8 | `_nv003640rm`→`_nv031719rm` | 33 | 40 |
| +0x2018 | 8 | 0xea3fa9 | KernelGraphics | late | 1 | `_nv003009rm` / `_nv006174rm` / 0x580 | `_nv003842rm`→`_nv041005rm` | 34 | 41 |
| +0x2058 | 1 | 0xbcadd3 | ClockManager | late | 1 | `_nv002891rm` / `_nv006069rm` / 0x1ec8 | `_nv003457rm`→`_nv020141rm` | 4 | 4 |
| +0x2060 | 1 | 0xadd018 | Fan | late | 1 | `_nv002934rm` / `_nv006109rm` / 0x1928 | `_nv003563rm`→`_nv027001rm` | 28 | 45 |
| +0x2068 | 1 | 0xed0b65 | Perf | late | 1 | `_nv003183rm` / `_nv006334rm` / 0x8f228 | `_nv004534rm`→`_nv050383rm` | 42 | 33 |
| +0x2070 | 1 | 0xc53a57 | KernelPerf | late | 1 | `_nv003026rm` / `_nv006191rm` / 0x128 | `_nv003889rm`→`_nv042114rm` | 43 | 34 |
| +0x2078 | 1 | 0x6c1e56 | Therm | late | 1 | `_nv003277rm` / `_nv006413rm` / 0x7798 | `_nv004783rm`→`_nv058930rm` | 13 | 13 |
| +0x2080 | 8 | 0x8f99e1 | OBJBSP (NVDEC) | late | 1 | `_nv003085rm` / `_nv006245rm` / 0x4f8 | `_nv004055rm`→`_nv018171rm` | 44 | 43 |
| +0x20c0 | 1 | 0x8dd911 | OBJCIPHER | late | 1 | `_nv003088rm` / `_nv006248rm` / 0x5a0 | `_nv004105rm`→`_nv019385rm` | 45 | 44 |
| +0x20c8 | 1 | 0x5dc772 | OBJVBIOS | late | 1 | `_nv003168rm` / `_nv006319rm` / 0x1748 | default | 0 | 0 |
| +0x20d0 | 1 | 0xf931d4 | OBJDCB | late | 1 | `_nv003092rm` / `_nv006252rm` / 0xb58 | `_nv004112rm`→`_nv021795rm` | – | – |
| +0x20d8 | 1 | 0x05c7b5 | OBJGPIO | late | 1 | `_nv003108rm` / `_nv006267rm` / 0x39a8 | `_nv004219rm`→`_nv029904rm` | – | – |
| +0x20e0 | 1 | 0xa68120 | OBJVOLT | late | 1 | `_nv003173rm` / `_nv006324rm` / 0xc40 | default | 6 | 6 |
| +0x20e8 | 1 | 0x48e035 | I2c | late | 1 | `_nv002977rm` / `_nv006148rm` / 0x1008 | `_nv003728rm`→`_nv036632rm` | – | – |
| +0x20f0 | 1 | 0x824313 | Spi | late | 1 | `_nv003265rm` / `_nv006401rm` / 0x468 | `_nv004755rm`→`_nv057297rm` | – | – |
| +0x20f8 | 1 | 0x4888db | KernelRc | late | 1 | `_nv003028rm` / `_nv006193rm` / 0x2c0 | `_nv003897rm`→`_nv042138rm` | – | – |
| +0x2100 | 1 | 0x42d150 | OBJRC | late | 1 | `_nv003149rm` / `_nv006303rm` / 0x3e8 | `_nv004383rm`→`_nv053781rm` | – | – |
| +0x2108 | 1 | 0xbbc45d | Stereo | late | 1 | `_nv003268rm` / `_nv006404rm` / 0x3e0 | `_nv004759rm`→`_nv057360rm` | – | – |
| +0x2110 | 1 | 0xc06e44 | Intr | late | 1 | `_nv002987rm` / `_nv006155rm` / 0x27a0 | `_nv003734rm`→`_nv037522rm` | 11 | 11 |
| +0x2118 | 1 | 0xfd2ab9 | OBJDPAUX | late | 1 | `_nv003098rm` / `_nv006258rm` / 0x6c0 | `_nv004144rm`→`_nv026169rm` | 70 | 70 |
| +0x2120 | 1 | 0xf3d722 | **Pmu** | late | 1 | `_nv003200rm` / `_nv006347rm` / 0x18e8 | `_nv004668rm`→`_nv004593rm` | 38 | 28 |
| +0x2128 | 1 | 0xab9d7d | KernelPmu | late | 1 | `_nv003027rm` / `_nv006192rm` / 0x1ef0 | `_nv003894rm`→`_nv042123rm` | 39 | 29 |
| +0x2130 | 20 | 0x793ceb | OBJCE | late | 9 | `_nv003087rm` / `_nv006247rm` / 0x5b0 | `_nv004090rm`→`_nv018837rm` | 46–54 | 46–54 |
| +0x21d0 | 20 | 0x242aca | KernelCE | late | 9 | `_nv002994rm` / `_nv006161rm` / 0x268 | `_nv003772rm`→`_nv039703rm` | 55–63 | 55–63 |
| +0x2270 | 8 | 0xe97b6c | OBJMSENC | late | 3 | `_nv003136rm` / `_nv006293rm` / 0x340 | `_nv004315rm`→`_nv046273rm` | 64–66 | 64–66 |
| +0x22b0 | 1 | 0xd3bfb4 | OBJHDA | late | 1 (removed) | `_nv003120rm` / `_nv006279rm` / 0x178 | `_nv004265rm`→`_nv034621rm` | – | – |
| +0x22b8 | 1 | 0xa576e2 | OBJHDACODEC | late | 1 | `_nv003121rm` / `_nv006280rm` / 0x228 | `_nv004258rm`→`_nv034654rm` | 21 | 21 |
| +0x22c0 | 1 | 0x4507c4 | GCX | late | 1 | `_nv002941rm` / `_nv006115rm` / 0x8d0 | `_nv003574rm`→`_nv029131rm` | 41 | 32 |
| +0x22c8 | 1 | 0x112230 | Lpwr | late | 1 | `_nv003037rm` / `_nv006202rm` / 0x1230 | `_nv003918rm`→`_nv042751rm` | 40 | 31 |
| +0x22d0 | 1 | 0xf3e155 | KernelFifo | late | 1 | `_nv003006rm` / `_nv006171rm` / 0x740 | `_nv003816rm`→`_nv040243rm` | 68 | 68 |
| +0x22d8 | 1 | 0xb02365 | OBJFIFO | late | 1 | `_nv003103rm` / `_nv006263rm` / 0x8a0 | `_nv004194rm`→`_nv027761rm` | 69 | 69 |
| +0x22e0 | 1 | 0x0e1639 | OBJINFOROM | late | 1 | `_nv003130rm` / `_nv006288rm` / 0x1fa8 | `_nv004285rm`→`_nv036924rm` | 37 | 42 |
| +0x22e8 | 1 | 0x894574 | Pmgr | late | 1 | `_nv003195rm` / `_nv006344rm` / 0x2a18 | `_nv004555rm`→`_nv051507rm` | 5 | 5 |
| +0x22f0 | 1 | 0xf9a17d | OBJUVM | late | 1 | `_nv003166rm` / `_nv006318rm` / 0x238 | default | 71 | 71 |
| +0x22f8 | 1 | 0x7e80a2 | NvDebugDump | late | 1 | `_nv003075rm` / `_nv006235rm` / 0x110 | `_nv004021rm`→`_nv046897rm` | 3 | 3 |
| +0x2300 | 1 | 0x12018b | SMDebugger | late | 1 | `_nv003257rm` / `_nv006393rm` / 0x188 | `_nv004749rm`→`_nv056673rm` | – | – |
| +0x2308 | 1 | 0x28c408 | OBJSEC2 | late | 1 | `_nv003157rm` / `_nv006310rm` / 0x10e0 | `_nv004434rm`→`_nv055607rm` | 67 | 67 |
| +0x2310 | 1 | 0x9a25e4 | OBJLSFM | late | 1 | `_nv003134rm` / `_nv006291rm` / 0x1c8 | `_nv004300rm`→`_nv043185rm` | 35 | 26 |
| +0x2318 | 1 | 0xdb32a1 | OBJACR | late | 1 | `_nv003082rm` / `_nv006242rm` / 0x538 | `_nv004034rm`→`_nv016731rm` | 36 | 27 |
| +0x2320 | 1 | 0xce6818 | KernelNvlink | late | 1 | `_nv003025rm` / `_nv006190rm` / 0x16b8 | `_nv003882rm`→`_nv041910rm` | 20 | 20 |
| +0x2328 | 1 | 0x790a3c | Nvlink | late | 1 | `_nv003081rm` / `_nv006241rm` / 0x32338 | `_nv004023rm`→`_nv047197rm` | 19 | 19 |
| +0x2330 | 1 | 0xdd19be | OBJGPULOG | late | 1 | `_nv003112rm` / `_nv006271rm` / 0x110 | default | 72 | 72 |
| +0x2338 | 1 | 0x2b424b | OBJGPUMON | late | 1 | `_nv003114rm` / `_nv006273rm` / 0x100 | default | 73 | 73 |
| +0x2340 | 1 | 0x97e43b | OBJHWPM | late | 1 | `_nv003128rm` / `_nv006286rm` / 0x8e8 | default | 75 | 75 |
| +0x2348 | 1 | 0xc8c00f | KernelHwpm | late | 1 | `_nv003020rm` / `_nv006185rm` / 0x150 | default | 74 | 74 |
| +0x2350 | 1 | 0x20fd5a | OBJGRIDDISPLAYLESS | late | 1 | `_nv003115rm` / `_nv006274rm` / 0x130 | `_nv004230rm`→`_nv033834rm` | 77 | 77 |
| +0x2358 | 1 | 0x95a6f5 | OBJSWENG | late | 1 | `_nv003161rm` / `_nv006314rm` / 0x100 | `_nv004474rm`→`_nv058741rm` | 76 | 76 |
| +0x2360 | 1 | 0xdf8918 | OBJVMMU | late | — | | | | |
| +0x2368 | 8 | 0x2b3a54 | OBJNVJPG | late | — | | | | |
| +0x23a8 | 1 | 0xd39158 | OBJFSP | late | — | | | | |
| +0x23b0 | 1 | 0x87fb96 | KernelFsp | early | — | | | | |
| +0x23b8 | 1 | 0x261ee8 | Spdm | early | — | | | | |
| +0x23c0 | 1 | 0x9798cc | ConfidentialCompute | early | — | | | | |
| +0x23c8 | 1 | 0xda3de4 | Gsp | late | — | | | | |
| +0x23d0 | 2 | 0xdd7bab | OBJOFA | late | — | | | | |
| +0x23e0 | 1 | 0x76a297 | (no public id) | late | — | | | | |
| +0x23e8 | 1 | 0x5d5b68 | KernelCcu | late | — | | | | |
| +0x23f0 | 4 | 0x4f32fd | (no public id) | late | — | | | | |
| +0x2410 | 4 | 0x927969 | KernelGsplite | late | — | | | | |
| +0x2430 | 1 | 0xa9fc13 | KernelHFRP | late | — | | | | |
| +0x2438 | 1 | 0x38e80e | (no public id) | late | — | | | | |

Consequences for names used elsewhere in the repo (all now [A]+[S] instead of inferred):
+0x1e78 OBJFUSE, +0x1e88 OBJBIF, +0x1e90 KernelBif, +0x1ea0 OBJMC, +0x1ec0 MemorySystem, +0x1ec8
KernelMemorySystem, +0x1ed0 MemoryManager, **+0x1f60 OBJTMR** (not a bus object), +0x1f70 OBJDISP, +0x1f78
OBJBUS, +0x1f80 KernelBus, +0x1f90 KernelGmmu, +0x1fb8 GraphicsManager, +0x1fd8 Graphics[0], +0x2080
OBJBSP[0] (NVDEC), +0x20c8 OBJVBIOS, +0x2110 Intr, **+0x2120 Pmu** (the class the worklist could not label,
ordinal 38), +0x22c8 Lpwr, +0x2308 OBJSEC2, +0x2310 OBJLSFM, +0x2318 OBJACR, +0x2328 Nvlink.
The ten unlabelled worklist ordinals are: 0 OBJVBIOS, 9 PrivRing, 10 SwIntr, 32 KernelGraphicsManager, 38 Pmu,
45 OBJCIPHER, 72 OBJGPULOG, 73 OBJGPUMON, 76 OBJSWENG, 77 OBJGRIDDISPLAYLESS.

Children with no engine-order entry (constructed, never stage-dispatched): Jtag, OBJFUSE, OBJSEQ, GpuMutexMgr,
OBJDCB, OBJGPIO, I2c, Spi, KernelRc, OBJRC, Stereo, SMDebugger [A] (absent from the order table).

### 2.4 Engine order table and NVOC layout

- Order table: `.rodata+0x4c60ee0`, 100 entries × {u32 classId, u32 flags}, returned by `_nv030434rm` (GPU
  slot +0x2d8) [A]. Flags: 1 INIT, 2 LOAD, 4 UNLOAD, 8 DESTROY [A] (`_nv031028rm` builds the four lists with
  the constants 1, 2, 4, 8) [S] names. Entries with split flags: OBJLSFM, OBJACR, Pmu, KernelPmu, Lpwr, GCX,
  Perf, KernelPerf appear once with 0xe (early in load/unload/destroy) and once with 0x1 (late in init);
  OBJDISP, KernelDisplay, OBJHDA, Fan appear three times (0x8, 0x1, 0x6); OBJGPULOG twice (0x3, 0xc). This is
  why init and load orders differ. Full table in the JSON (`order_list`).
- Iterator `_nv030646rm` (0x5d26b0): walks the table forward for INIT/LOAD and backward when the list flag has
  bit 2 or 3; emits `(classId << 8) | instance` for each instance below the children-present count [A].
- Object layout: `obj+0` → metadata block in `.rodata`: RTTI array of 0x18-byte entries
  {class def, dtor, offset} then the virtual table; the `OBJENGSTATE` sub-object is at `obj+8`; the 14 engine
  slots in the block are thunks (`mov -8(%rsi)…; jmp *slot(%rax)`) that re-enter the same block at a
  class-specific slot [A] (e.g. `_nv004494rm`). Slot order: ConstructEngine, InitMissing, PreInitLocked,
  PreInitUnlocked, InitLocked, InitUnlocked, PreLoad, Load, PostLoad, PreUnload, Unload, PostUnload,
  StateDestroy, IsPresent; in the engstate vtable these sit at +0x30..+0x98 [A] (`_nv026844rm` uses +0x58/+0x50,
  `_nv026850rm` +0x48/+0x40, Load pass +0x60/+0x68, PostLoad +0x70, IsPresent +0x98).
- Stage slots for every present class were re-derived from the class-definition relocations; they equal the
  worklist `static_slots` for 68 of 68 labelled engines, and add the 13 classes it lacked (JSON
  `children[].stage_slots`).

### 2.5 GPU HAL binders and the missing fourth table

`_nv006647rm` (objCreate OBJGPU) → `_nv005722rm` (init: base inits `_nv005738rm`, `_nv005685rm`,
`_nv005758rm`, `_nv005736rm`, then binders `_nv005978rm`, `_nv005980rm`, `_nv005982rm`, **`_nv005984rm`**) →
`_nv003368rm` (ctor; calls the data-field initializer `_nv005825rm`) [A call lists].
GV100 result of `_nv005984rm` [A-emu; the same harness reproduces 77/77 slots of `_nv005978rm` in the repo
report]:

| slot | fn | slot | fn | slot | fn | slot | fn |
|---|---|---|---|---|---|---|---|
| 0x850 | `_nv030683rm` | 0x880 | `_nv030473rm` | 0x8b0 | `_nv030940rm` | 0x8e0 | `_nv030250rm` |
| 0x858 | `_nv030565rm` | 0x888 | `_nv030637rm` | 0x8b8 | `_nv030207rm` | 0x8e8 | `_nv030678rm` |
| 0x860 | `_nv030283rm` | 0x890 | `_nv030912rm` | 0x8c0 | `_nv031082rm` | 0x8f0 | `_nv030903rm` |
| 0x868 | `_nv030962rm` | 0x898 | `_nv030906rm` | 0x8c8 | `_nv030736rm` | 0x8f8 | `_nv031227rm` |
| 0x870 | `_nv030787rm` | 0x8a0 | `_nv030318rm` | 0x8d0 | `_nv030628rm` | 0x900 | `_nv031020rm` |
| 0x878 | `_nv030768rm` | 0x8a8 | `_nv030909rm` | 0x8d8 | `_nv030858rm` | | |

Users seen in the spine: +0x880/+0x888 (4-instruction bodies) in `_nv060116rm`; +0x8b8 in PF StateLoad
`_nv031218rm`; +0x8c8 in Init `_nv031215rm`; +0x8f8 in `_nv031028rm`.

## 3. Control flow for a GV100

### 3.0 Before first open

| When | Routine | Effect on GPU-related state | Evidence |
|---|---|---|---|
| module load | `rm_init_rm` → `_nv000796rm` → `_nv021662rm` | creates OBJSYS and its children (GPU manager, CL, OS, VMM); no GPU access | [A] call list, [S] |
| PCI probe | `rm_is_supported_pci_device`, then `rm_init_private_state` → `_nv000794rm` (RmInitPrivateState) | temporary one-page map of BAR0, reads PMC_BOOT_0, BOOT_1, BOOT_42, unmaps; allocates `nv_priv_t`; registers the GPU id (`_nv031508rm`); looks up GpuArch (`_nv031399rm`), sets DMA width; `nvp->status = INVALID_STATE` | [A] call list (`os_map_kernel_space`/`os_unmap_kernel_space`), [S] |
| probe | `rm_init_dynamic_power_management`, `rm_enable_dynamic_power_management`, `rm_notify_gpu_addition` | software state only | [S] kernel-open `nv-pci.c` |
| open | `nv_start_device` (kernel-open): dynamic-power refs, MSI/MSI-X setup, `request_threaded_irq`, bottom-half and `nv_queue` kthreads, **then** `rm_init_adapter` | interrupt line registered before RM init | [S] kernel-open `nv.c` |

No `OBJGPU` exists before first open. Probe leaves three register reads and nothing else on the device.

### 3.1 `rm_init_adapter` (0xd649e0) [A]

`_nv059482rm(&ts, 0x80)` threadStateInit(DEVICE_INIT) → `_nv054246rm(0, 0x400000)` rmapiLockAcquire(NONE,
RM_LOCK_MODULES_INIT) → `_nv031472rm(nv->gpu_id, &en, 0)` gpumgrQueryGpuDrainState; unless draining:
`nv->flags & 0x800` ? `_nv000815rm` (RmPartiallyInitAdapter) : **`_nv000790rm`** → `_nv054250rm` rmapiLockRelease →
`_nv059473rm` threadStateFree. Sole caller of `_nv000790rm` is `rm_init_adapter` (REA Ghidra callers: 0x6ed41f0).

### 3.2 `_nv000790rm` (RmInitAdapter, 0xd6dc70, 8,646 bytes) step by step

Order is from the decompiler [D] with every call site located in the listing [A]; names by [S] unless noted
"closed-only". "V100" = what a bare-metal Tesla V100 does.

| # | Call site | Step | Requires → produces | V100 |
|---|---|---|---|---|
| 1 | d6ddcf | RmSetupRegisters: `_nv049742rm(regs->cpu_address, size, 1, 3)` maps BAR0 → `regs->map` (dpaux/hdacodec loops are empty on PCI) | BAR0 resource → mapping | yes |
| 2 | d6e081 | `nvp->status = 0x59`; RmInitDeviceDma: if `iovaspace_id != -1`, `_nv060601rm(pVmm, 0xf2, id, …, 0x4000000, …)` vmmCreateVaspace; `nvp->flags |= 0x200` | IOMMU id → IO VA space | if IOMMU remap |
| 3 | d6e260, d6e773 | GSP firmware fetch only if `nv->request_firmware`; family from `pmc_boot_42 >> 20` (0x160..0x1b0 handled, else type 0) | — | not taken [I] (GV100 has no GSP path; GPU+e01 stays 0) |
| 4 | d6e0da | `_nv031506rm` gpumgrThreadEnableExpandedGpuVisibility (fail 0x27) | thread state | yes |
| 5a | d6e306, d6e319, d6e339 | osInitNvMapping: `_nv031359rm` gpumgrAllocGpuInstance → `_nv054107rm` rmGpuLockAlloc → `_nv031377rm(&devInst, 1<<inst, 0)` gpumgrCreateDevice (fail 0x20/0x21) | GPU manager tables → instance, per-GPU lock, device instance | yes |
| 5b | d6e34e..d6e46e | 0x12d0-byte GPUATTACHARG: [0] regs map, [3] regs phys, [4] fb phys, [5] BAR2/IMEM phys, [8]/[9]/[10] lengths, +0xf74 iovaspace, +0xf7c NUMA node, [7] DBDF, [0xb] `nv`, +0xf78 request_fw_client_rm; **`_nv031364rm` gpumgrAttachGpu** (fail 0x22); `nvp->flags |= 0x40` | mapped BAR0 → OBJGPU + all children (§3.3) | yes |
| 5c | d6e493..d6e4fc | `_nv031398rm` gpumgrGetGpu; `_nv058765rm` sysInitRegistryOverrides (reads RMEnableEventTracer, RmValidateClientData, RmStreamMemOps, RMPriorityBoost, …); `_nv058758rm` sysApplyLockingPolicy; `_nv026019rm(pSys+0x250)` (closed-only, 31 insns, purpose not established); GPU+d64 = IRQ line, GPU+4128/+d48 = fb map/phys; `_nv031492rm` gpumgrSetParentGPU | — | yes |
| 5d | d6e517, d6e54b, d6f1b4 | GPU+911 = GPU+912 = 1; registry `RMProcessNonStallIntrInLocklessIsr` (0 clears +912); GPU+91f = 1 (vgx: `RMvGpuAllowPageRetirement`); `PreserveVideoMemoryAllocations` ≠ 0 → MemoryManager+41d = 1, KernelMemorySystem+280 = 1 unless MemoryManager+d04, `nv+0x2cf = 1`; GPU+979 = (NISO stream id == −1); GPU+923 → `nv->flags |= 0x400`; GPU+978 → `|= 0x200` | registry | defaults |
| 6 | d6e609 | osInitScalability: `_nv019457rm(pGpu, pCl)` clInitPcie → `nvp->flags |= 0x100`; any error but 0x56 fails (0x40) | chipset object | yes; [T] lines 198–202 (0x88080 rewritten twice, 0x88114) are the first recorded accesses and fit this step [I] |
| 7 | d6e7db | `_nv030180rm` gpuBootGspRmProxy when GPU+e00 (u16) == 0 (fail 0x62) | — | called; GV100 bodies not analysed |
| 8 | d6e835..d6e91e | RmDeterminePrimaryDevice: `nv_set_primary_vga_status`, else KernelBif slots +0x190/+0x198 and `_nv019487rm`; `_nv054158rm` UEFI console → `nv+0x30c`; GPU+90f | KernelBif | yes |
| 9 | d6e9c2, d6e9d8 | RmSetConsolePreservationParams: `(GPU+0x368)(pGpu)` = `_nv030372rm` reads **0x21c04** and returns `!bit0` [A]; only if true: `_nv054157rm` console size → KernelBus+acba, MemoryManager+b30 | fuse | [T] line 203 reads 1 → display unsupported → skipped |
| 10 | d6ea26 | `_nv000788rm` RmInitAcpiMethods | ACPI | yes |
| 11 | d6efd2, d6efa1.. | `os_disable_console_access` if client-managed console; Tegra clocks if GPU+924 | — | no |
| 12 | d6ef37, d6f124 | GPU+e01 → `_nv041368rm` kgspInitRm(pGpu, GPU+1fa0, &gspFw); GPU+e02 → `_nv021866rm`; else fallback policy check | — | none (both 0) |
| 13 | d6eaa5 | KernelDisplay (GPU+1f58) ≠ NULL → `_nv040169rm(.,1)`; GPU+4de6 → `nv->flags |= 0x80` | — | object expected to exist still (removal is in PreInit, §3.4) [I] |
| 14 | d6eadb | closed-only: OBJVBIOS present → `_nv060180rm(pVbios, pGpu, &b)`; success and `b` → **GPU+929 = 1**; OBJDISP present → OBJDISP+1940 = 1 | OBJVBIOS HAL +0x238, +0x518 | [T] two reads of 0x1580 (lines 204–205) fit this query [I] |
| 15 | d6eb01, d6eb0d | "RmInitNvHal" bracket: `nvp->flags |= 1` … reset block (§3.2.1) … `nvp->flags |= 2` (d6ef1d) | OBJVBIOS, OBJMC, OBJTMR | arm A |
| 16 | d6eb57 | `_nv000799rm` RmInitX86Emu (fail 0x32) | — | yes, no MMIO |
| 17 | d6eb8a, d6fcad | initVendorSpecificRegistry inline: if GPU+c98 == 0, `(GPU+0x210)(pGpu, 0x2c, &v)` reads PCI subsystem id; table match (first vendor 0x174b) → `RmOverrideSupportChipsetAspm = 2` | — | [T] line 37296 `R 08802c = 0x124910de` |
| 18 | d6f52f | `_nv037440rm` initNbsiTable (not virtual, not SOC) | — | yes |
| 19 | d6ec18, d6ec53, d6ec8f | closed-only POST gate: `((GPU+929 == 0 && GPU+e00 == 0 && (GPU+0x608)(pGpu, 2) == 0 && pVbios) || nv->flags & 0x1000)` and GPU+e01 == 0 → `_nv000283rm(pGpu, &out)` (717 insns; strings `EXECUTE_DRAM_INIT_SEQUENCE`, `entering_section`; fail 0x31), optional OBJDISP calls, `_nv060115rm(pGpu, pVbios)` | VBIOS tables | GPU+0x608 = `_nv031121rm`: selector 2 returns bit 1 of **0x2240c** (or GPU+0x778 when OBJVBIOS+2de) [A]; [T] line 37297 reads 2 → returns 1 → **POST not run** |
| 20 | d6ecb5 | Gsp child (GPU+23c8) slot +0x268 | — | absent |
| 21 | d6ed0d | RmInitNvDevice inline: **`_nv031503rm`** gpumgrStatePreInitGpu (fail 0x23) | §3.5 | yes |
| 22 | d6ed2c | `_nv000725rm` RmCheckForExternalGpu → GPU+94d = 1, `nv+0x2ce = 1` | chipset | false on a server slot [I] |
| 23 | d6ed4a | **`_nv031501rm`** gpumgrStateInitGpu (fail 0x24); `nvp->flags |= 4` | §3.5 | yes |
| 24 | d6ed71, d6ed84 | KernelBif ≠ NULL → `_nv039091rm` kbifCheckAndRearmMSI; Intr ≠ NULL → `_nv037755rm(pIntr, 0)` intrSetIntrEn(DISABLED) | — | yes |
| 25 | d6ed8e | **`_nv031502rm(pGpu, 0)`** gpumgrStateLoadGpu (fail 0x25; status 0x1c → `nvp->status = 0x1c`); `nvp->flags |= 8` | §3.5 | yes |
| 26 | d6eda9 | `_nv000797rm` RmInitScalability (503 insns, multi-GPU bookkeeping) | — | yes |
| 27 | d6f501, d6edb8 | console re-enable; `_nv031505rm` gpumgrThreadDisableExpandedGpuVisibility | — | yes |
| 28 | d6edc6, d6f2e5, d6f2f1 | `_nv054115rm(0, 0x400000)`; `_nv049854rm` osVerifySystemEnvironment (interrupt self-test); `_nv054117rm(0,0)` (fail 0x11; 0x45 → `nvp->status`) | working IRQ | yes; [T] segment 80 (0x1a0 = 1 seen in 0x100) |
| 29 | d6f310 | `_nv037755rm(pIntr, 1)` intrSetIntrEn(HARDWARE) | — | yes |
| 30 | d6f31c..d6f62d | GPU lock; KernelRc (GPU+20f8): `_nv042168rm` krcWatchdogInit; OK → `_nv042164rm` krcWatchdogDisable, `nvp->flags |= 0x10`; 0x56 tolerated; else fail 0x41; unlock | — | yes |
| 31 | d6f635 | `nv_start_rc_timer`; `nvp->status = 0` | — | yes |
| 32 | d6f662..d6f7af | RmUnixAllocRmApi inline: `_nv054239rm(3)` interface; client, device (class 0x80), subdevice (0x2080), 0x402c, 0x73 allocations into `nv+0x2e0..` (fail 0x44 after `_nv000847rm`) | RM API on a loaded GPU | yes |
| 33 | d6f7cd..d6f915 | RmInitGpuInfoWithRmApi inline: GPU lock, control 0x20800102 (GPU_GET_INFO_V2) with indices 0x33, 0x35, 0x3d, 0x44 → `nvp+0x240/+0x241`, `nv+0x2f4/+0x2f7/+0x2f8/+0x2f9` (fail 0x45) | — | yes |
| 34 | d6f928 | `_nv000780rm` RmI2cAddGpuPorts; `nvp->flags |= 0x80` | — | yes |
| 35 | d6f93b, d6f962 | `_nv030608rm` (KernelFifo getter) → `_nv040345rm` kfifoGetUserdBar1MapInfo → `nv->ud` (fail 0x42 unless 0x56) | KernelFifo loaded | yes |
| 36 | d6f9a5 | `nv->flags &= ~0x1000`; OS property +0x4a = 1; `_nv000793rm` RmInitPowerManagement | — | yes |
| 37 | d6fd9f, d6fdba | RmRegisterGpudb: `_nv000771rm`, `_nv031327rm(., pGpu+0x2450, GPU+d70)` (fail 0x43) | — | yes |
| 38 | d6fd5a..d6fd8e | mobile config only: `_nv054115rm(0, 0)`, `_nv000818rm` power-source event | — | no |
| 39 | — | chipset id (pCl+0xb4) ∈ {0x104c, 0x1055, 0x1066} → `nv->flags |= 8`; "RmInitAdapter succeeded!"; `nv_put_firmware` ×2; return 1 | — | yes |

Failure paths: every `goto shutdown` clears `nv->flags & 0x1000`, calls `_nv031505rm`, re-enables the console
if needed and calls **`_nv000842rm` (RmShutdownAdapter)**; then prints "RmInitAdapter failed! (0x%x:0x%x:%d)"
with the init-status code listed above [D].

#### 3.2.1 The two arms around the engine reset (step 15) [A]

```
d6eb11  testb $0x10,0x10(%r12)        ; SOC display? (else branch d6eb1d: OBJDCB path)
d6eec3  rax = GPU+0x20c8 (OBJVBIOS);  r9 = GPU+0x1f60 (OBJTMR)
d6eed5  rax == NULL            -> arm B (d6eee8)
d6eeda  cmpb $0,0x9a0(GPU); !=0 -> arm B ; ==0 -> arm A (d6f3c4)
```

| | Arm A (d6f3c4) — OBJVBIOS present and GPU+9a0 == 0 | Arm B (d6eee8) |
|---|---|---|
| 1 | `_nv059933rm(pGpu, pVbios, nvp+0x1d0 image, nvp+0x1d8 size)` (d6f3df): VBIOS image acquisition (999 insns; registry `vbios`, `vbiosSource`); passthrough (GPU+4de6) adds `_nv059492rm`; failure → "Failed to copy vbios to system memory", 0x30 | — |
| 2 | first init only (`nvp+0x1d0 == NULL`, OBJVBIOS+2f0 ≠ 0): copy OBJVBIOS+2e8 (size +2f0) into a new `nvp` buffer | — |
| 3 | `_nv060116rm(pGpu, pVbios)` (d6f423): devinit policy (registry `RMExecuteDevinitOnPmu`, `RmDevinitDmaUseSPA`, `RmDisableFwseclic`, `RMSbProgressProfiling`, `RMExecuteFwsecOnSec2`, `RMDevinitBySecureBoot`; OBJVBIOS slots +0x110/+0x138/+0x1c0/+0x278/+0x280/+0x290, GPU slots +0x550/+0x880/+0x888); failure → 0x30 | — |
| 4 | OBJMC present: `_nv017895rm(&list, 0xb3)` then `(OBJMC+0x130)(pGpu, pMc, &list, 0)` at **d6f478** → GV100 `_nv043609rm` | same call at **d6f23e** |
| 5 | `(*pTmr)[0x168](pGpu, pTmr)` (d6f495; d6f5b9 when no OBJMC) | same (d6f25b; d6ef0c when no OBJMC) |
| 6 | GPU+96f = 1 | GPU+96f = 1 |
| 7 | `_nv059940rm(pGpu, pVbios)` (d6f4ad): `_nv060181rm` (registry `LidBehavior`), OBJVBIOS slot +0x100 `_nv059997rm`, `_nv000059rm`, `_nv020542rm` | — |

**A V100 takes arm A and resets at call site 0xd6f478.** Basis: OBJVBIOS is in the GV100 children-present
table [A]; GPU+9a0 is written only by `_nv005825rm` among GPU-object writers found, and that initializer
stores 0 for chip HAL 0x23 [A-emu]; [T] shows the VBIOS read (lines 206–24753) before the reset (37279–37291).

`(*pTmr)[0x168]` is slot 0x168 of the OBJTMR metadata block `.rodata+0x4dcf4a0` = **`_nv059663rm`, the same
function the engine table binds as OBJTMR StateInitLocked** (§3.5) [A]. So the pre-stage runs the timer's
InitLocked body once directly after the reset, and the Init stage runs it again: [T] lines 37293–37295
(`R 9430`, `W 9410`, `W 9400`) and 48182–48184 show the same three accesses. `_nv059663rm` takes a spin flag
at OBJTMR+0x2518, and unless GPU+998 with GPU+69e4 == 4, or GPU+e01, calls OBJTMR HAL +0x190 (`_nv059661rm`
on GV100) [A].

Trace mapping of the pre-stage [T], with attribution: 198–202 step 6 [I]; 203 step 9 [A]; 204–205 step 14 [I];
206–24753 arm A.1 [I by content]; 24754–37278 (PMU IRQSTAT poll until bit 4, `IRQSCLR`, 0x1594, two DMEM
reads) inside arm A.1–A.3, exact function not established (Q3); 37279–37292 `_nv043609rm` [E]
(`reports/gpu-mc-reset-validation.json`); 37293–37295 `_nv059663rm` [A]; 37296 step 17 [A]; 37297 step 19 [A].
**Correction to the segment map:** lines 37296 and 37297 belong to `_nv000790rm`, not to PreInit; PreInit
starts at 37298.

### 3.3 `gpumgrAttachGpu` `_nv031364rm` and `gpuPostConstruct` `_nv031028rm`

`_nv031364rm` [A call order][S]: `_nv054248rm` (API-lock owner assert), `_nv031399rm` (HAL factor / GpuArch),
`_nv006647rm` objCreate(OBJGPU) (binders + properties, §2.5), `_nv030179rm` gpuBindHalLegacy, `_nv031398rm`,
attach-info copy, `_nv049624rm`/`_nv049623rm` OS attach, attach mask update, RM caps, **`_nv031028rm`**,
enc-session state (registry `EncSessionStatsReportingState`, `GridLicensedFeatures`), then on the Intr child:
slot +0x3a0 (get enable from hardware) and, if not disabled, +0x398 and +0x190 (disable in hardware), nvlink
and MIG topology bookkeeping (`_nv030871rm`, `_nv030877rm`, `_nv030876rm`).

`_nv031028rm` (0x5da6e0) [A call order][S names]:

| Order | Call | Meaning |
|---|---|---|
| 1 | `_nv031353rm(1 << inst)`; `_nv053897rm(GPU+0x4120, pGpu)` | gpumgrAddDeviceInstanceToGpus; regAccessConstruct |
| 2 | `(GPU+0x2a8)()` → GPU+416c; GPU+1e58 = −1 | virtual register offset (GV100 constant 0 [E]) |
| 3 | `_nv030705rm` (returns 0..4; sets GPU+4de5/+4de2 on 1) ; `_nv030823rm`; `(GPU+0x2d0)` `_nv030843rm`; `_nv030827rm`; `(GPU+0x1e8)` `_nv031071rm` | chip info, registry overrides, inst-loc overrides, priv-sec overrides |
| 4 | gpuDetermineVirtualMode inline: when GPU+c98 == 0 and GPU+921 == 0, `_nv053907rm(regs, 0, 0, 4, 0)` = **read of PMC_BOOT_1**, hypervisor checks | [A] 5da830 |
| 5 | `(GPU+0x4d0)` → GPU+957; PCI handle | ctx-buffers-in-PMA (GV100 constant 0 [E]) |
| 6 | `(GPU+0x2e0)(pGpu, &GPU+0xd88)` → GPU+d80 | children present (GV100 `_nv030452rm`, 75 entries) |
| 7 | four passes of `_nv030646rm` → lists at GPU+da0/+db0/+db8/+da8, count GPU+dc0 | engine order lists (81 entries on GV100 before removals) |
| 8 | `(GPU+0x2e8)` `_nv030507rm` (0x42 entries `.rodata+0x20d40`), `_nv030557rm`, `(GPU+0x2f0)` `_nv030666rm` → GPU+d90 | class DB |
| 9 | `_nv059507rm` | timeoutInitializeGpuDefault |
| 10 | `_nv030172rm`; **`_nv030241rm(pGpu, 1)`** | scheduler policy; early children: Jtag, OBJFUSE, OBJBIF, KernelBif, OBJTMR (and absent Pxuc, Nne, KernelFsp, Spdm, ConfidentialCompute) |
| 11 | `(GPU+0x270)`, `(GPU+0x278)`, `_nv054239rm`, … `_nv030233rm`, `_nv031235rm` | id info, physical RM API, engine table construct/update |
| 12 | **`_nv030241rm(pGpu, 0)`** | all other children in §2.3 order, OBJMC first |
| 13 | `(GPU+0x3c8)`, `(GPU+0x450)`, `(GPU+0x168)`, `_nv019458rm`, `(GPU+0x480)`, `_nv030313rm`, `(GPU+0x798)`, `_nv031135rm` | FB-hub poison clear, hardware defaults, CL registry properties, dump callbacks, recovery action |

`gpuCreateObject` (0x5d3250) skips a class absent from the children-present table and deletes an object whose
ConstructEngine fails [S]; register accesses made by the 60 non-default ConstructEngine bodies are outside this
dossier. [T] cannot show them: every lost-event marker at the head of the transcript precedes line 198.

### 3.4 GV100 engine sequences

Static lists from the tables (81 engines) and the runtime lists after removals (78) are in the JSON. Runtime
init order (ordinal): 0 OBJVBIOS, 1 OBJBIF, 2 KernelBif, 3 NvDebugDump, 4 ClockManager, 5 Pmgr, 6 OBJVOLT,
7 OBJMC, 8 KernelMc, 9 PrivRing, 10 SwIntr, 11 Intr, 12 OBJTMR, 13 Therm, 14 OBJHSHUBMANAGER, 15 Hshub,
16 MemorySystem, 17 KernelMemorySystem, 18 MemoryManager, 19 Nvlink, 20 KernelNvlink, 21 OBJHDACODEC,
22 OBJGMMU, 23 KernelGmmu, 24 OBJBUS, 25 KernelBus, 26 OBJFBFLCN, 27 VirtMemAllocator, 28 Fan,
29 GraphicsManager, 30 MIGManager, 31 KernelMIGManager, 32 KernelGraphicsManager, 33 Graphics,
34 KernelGraphics, 35 OBJLSFM, 36 OBJACR, 37 OBJINFOROM, 38 Pmu, 39 KernelPmu, 40 Lpwr, 41 GCX, 42 Perf,
43 KernelPerf, 44 OBJBSP, 45 OBJCIPHER, 46–54 OBJCE[0..8], 55–63 KernelCE[0..8], 64–66 OBJMSENC[0..2],
67 OBJSEC2, 68 KernelFifo, 69 OBJFIFO, 70 OBJDPAUX, 71 OBJUVM, 72 OBJGPULOG, 73 OBJGPUMON, 74 KernelHwpm,
75 OBJHWPM, 76 OBJSWENG, 77 OBJGRIDDISPLAYLESS.
Load order differs only in the block after KernelBus: … 25 KernelBus, **26 OBJLSFM, 27 OBJACR, 28 Pmu,
29 KernelPmu, 30 OBJFBFLCN, 31 Lpwr, 32 GCX, 33 Perf, 34 KernelPerf, 35 VirtMemAllocator, 36–41 GraphicsManager
… KernelGraphics, 42 OBJINFOROM, 43 OBJBSP, 44 OBJCIPHER, 45 Fan**, 46.. as init. Unload and destroy are the
reverse walks of the flag-4 and flag-8 entries.

Removed on this board (present statically, absent from the 78-engine capture [E]): OBJDISP (IsPresent
`_nv004127rm`→`_nv023911rm`, InitMissing `_nv004126rm`→`_nv023752rm`), OBJHDA (IsPresent `_nv034638rm` =
"GPU+1f70 != NULL" [A]), KernelDisplay (PreInitLocked `_nv040175rm` returns 0x56 when `(GPU+0x368)` is false
[A]; the pass then destroys the engine [S]). Order of removal: OBJDISP and OBJHDA in the missing-engine sweep
at the start of PreInit, KernelDisplay inside the PreInit loop [I from the slot kinds].

### 3.5 Stage passes: which engine, which callback, in what order

Wrappers [A]: `_nv031503rm` (0x3a0c0): GPU locks, gate (`_nv030927rm`, GPU+915 == 1, +917 == 0, +918 == 0,
+91d == 0, `_nv030214rm`), `(GPU+0xb0)` = `_nv031221rm`, unlock, `_nv031486rm(gpuId, status)`; gate failure =
0xf. `_nv031221rm` [D, REA Ghidra]: `(GPU+0x688)` (`_nv030841rm`, 4 insns), `_nv030826rm` when GPU+6d2a (1 on
GV100 [A-emu]; registry `RmGc6CompactionOverride`, `RMGC6Stats`, `RunOnlyNVSR`), `_nv031055rm`, OBJVBIOS+58c →
GPU+984/+985, then base pass `_nv031220rm`. `_nv031501rm`: locks, base Init `_nv031215rm`, unlock, status.
`_nv031502rm` (0x3a1d0): locks, `(GPU+0xb8)(pGpu, flags)` = `_nv031218rm` (hooks on GPU+0x6a8, +0x8b8, …, then
base Load `_nv031217rm`, which calls PostLoad `_nv031219rm`), unlock; then, GPU locks **released**: if GPU+e01
== 0 and `_nv038618rm(pGpu)`: `_nv033863rm`, `_nv026825rm`; if GPU+4de7 and GPU+52f9: `_nv060518rm`; nvlink
encryption consistency (GpuMgr+0x95c/+0x3f448 vs KernelNvlink+0x298); status.

Per-engine dispatch (`_nv026850rm` PreInit, `_nv026844rm` Init) [A]: if the Unlocked slot differs from the
default (`_nv026849rm` / `_nv026843rm`): release GPU locks, call Unlocked, re-acquire (0x400000); then call
Locked. Tables below list only non-default slots: wrapper → class body (→ GV100 HAL body where the class body
is a HAL trampoline [E]). Complete data: JSON `passes`.

**PreInit** (`_nv031220rm`; init order; IsPresent sweep first):

| ord | engine | callback |
|---|---|---|
| 0 | OBJVBIOS | IsPresent `_nv060121rm` (returns 1); PreInitLocked `_nv004494rm`→`_nv060193rm` |
| 1 | OBJBIF | PreInitLocked `_nv004045rm`→`_nv017796rm` |
| 5 | Pmgr | PreInitLocked `_nv004559rm`→`_nv051784rm` |
| 7 | OBJMC | PreInitUnlocked `_nv004310rm`→`_nv043631rm` |
| 11 | Intr | PreInitLocked `_nv003739rm`→`_nv037777rm` |
| 12 | OBJTMR | PreInitLocked `_nv004480rm`→`_nv059666rm` |
| 15 | Hshub | IsPresent `_nv035775rm` |
| 16 | MemorySystem | PreInitUnlocked `_nv003982rm`→`_nv045897rm`; PreInitLocked `_nv003981rm`→HAL +0x10d0 `_nv045895rm` |
| 17 | KernelMemorySystem | PreInitLocked `_nv003878rm`→`_nv041691rm` |
| 18 | MemoryManager | PreInitLocked `_nv003956rm`→`_nv044123rm` |
| 19 | Nvlink | IsPresent `_nv047433rm`; PreInitLocked `_nv004028rm`→`_nv047702rm` |
| 20 | KernelNvlink | IsPresent HAL +0x100 `_nv042034rm`; PreInitLocked `_nv003887rm`→`_nv042087rm` |
| 24 | OBJBUS | PreInitLocked `_nv004083rm`→`_nv018656rm` |
| 25 | KernelBus | PreInitLocked `_nv003768rm`→`_nv039599rm` |
| (28) | OBJDISP | IsPresent / InitMissing → removed; (29) KernelDisplay PreInitLocked `_nv040175rm` → 0x56 → removed; (30) OBJHDA IsPresent → removed |
| 33 | Graphics | PreInitLocked `_nv003645rm`→`_nv033667rm` |
| 34 | KernelGraphics | IsPresent `_nv041039rm` |
| 35 | OBJLSFM | PreInitLocked `_nv004304rm`→`_nv043239rm` |
| 36 | OBJACR | PreInitLocked `_nv004038rm`→`_nv016961rm` |
| 37 | OBJINFOROM | PreInitLocked `_nv004289rm`→`_nv037356rm` |
| 38 | Pmu | PreInitLocked `_nv004671rm`→`_nv004595rm` |
| 40 | Lpwr | PreInitLocked `_nv003924rm`→`_nv043154rm` |
| 45 | OBJCIPHER | PreInitUnlocked `_nv004106rm`→`_nv019420rm` |
| 46–54 | OBJCE[0..8] | PreInitLocked `_nv004094rm`→`_nv019109rm` |
| 55–63 | KernelCE[0..8] | IsPresent `_nv039788rm` |

Against the segment map: its PreInit attribution (segments 6–17) is consistent with this order — MemorySystem
group (11), KernelGmmu-related (12), bus (13), Graphics (14), ACR (15), INFOROM (16), CE×9 (17) — with two
remarks: KernelGmmu has **no** PreInit slot, so segment 12 (`_nv040937rm`) is a callee of another engine's
PreInit (MemoryManager or OBJBUS/KernelBus by position) [I]; and Pmu and Lpwr PreInitLocked have no segment of
their own between INFOROM and CE (either no BAR0 access, or inside the 63,020-event loss before line 47931).

**Init** (`_nv031215rm`; `(GPU+0xc8)` pre-hook, then per engine InitUnlocked → InitLocked; after the loop
`(GPU+0x630)`, `(GPU+0x8c8)`, registry `RMBug3007008EmulateVfMmuTlbInvalidate`, `RmEnableVgpu64kPageSize`):

| ord | engine | InitUnlocked | InitLocked |
|---|---|---|---|
| 1 | OBJBIF | | `_nv004042rm`→`_nv017792rm` |
| 2 | KernelBif | | `_nv003758rm`→`_nv039251rm` |
| 3 | NvDebugDump | | `_nv004022rm`→`_nv046909rm` |
| 4 | ClockManager | `_nv003460rm`→`_nv021153rm` | `_nv003459rm`→`_nv021152rm` |
| 5 | Pmgr | | `_nv004557rm`→`_nv051782rm` |
| 6 | OBJVOLT | | `_nv004501rm`→`_nv060807rm` |
| 7 | OBJMC | `_nv004308rm`→`_nv043629rm` | `_nv004307rm`→`_nv043628rm` |
| 8 | KernelMc | | `_nv003871rm`→`_nv041564rm` |
| 11 | Intr | `_nv003737rm`→`_nv037773rm` | `_nv003736rm`→`_nv037772rm` |
| 12 | OBJTMR | `_nv004478rm`→`_nv059664rm` | `_nv004477rm`→`_nv059663rm` |
| 13 | Therm | | `_nv004785rm`→`_nv059396rm` |
| 14 | OBJHSHUBMANAGER | | `_nv004281rm`→`_nv035792rm` |
| 15 | Hshub | | `_nv003726rm`→`_nv035860rm` |
| 16 | MemorySystem | `_nv003978rm`→`_nv045883rm` | `_nv003977rm`→`_nv045882rm` |
| 17 | KernelMemorySystem | | `_nv003875rm`→`_nv041688rm` |
| 18 | MemoryManager | | `_nv003953rm`→`_nv044120rm` |
| 21 | OBJHDACODEC | | `_nv004259rm`→`_nv034705rm` |
| 22 | OBJGMMU | | `_nv004209rm`→`_nv029562rm` |
| 23 | KernelGmmu | | `_nv003828rm`→`_nv040957rm` |
| 24 | OBJBUS | | `_nv004080rm`→`_nv018653rm` |
| 25 | KernelBus | | `_nv003764rm`→`_nv039595rm` |
| 26 | OBJFBFLCN | `_nv004176rm`→`_nv027308rm` | `_nv004175rm`→`_nv027306rm` |
| 27 | VirtMemAllocator | | `_nv004805rm`→`_nv026118rm` |
| 28 | Fan | | `_nv003565rm`→`_nv027162rm` |
| 29 | GraphicsManager | | `_nv003637rm`→`_nv034082rm` |
| 30 | MIGManager | | `_nv003933rm`→`_nv046207rm` |
| 31 | KernelMIGManager | | `_nv003869rm`→`_nv041881rm` |
| 33 | Graphics | | `_nv003642rm`→`_nv033663rm` |
| 34 | KernelGraphics | | `_nv003845rm`→`_nv041066rm` |
| 35 | OBJLSFM | | `_nv004302rm`→`_nv043236rm` |
| 36 | OBJACR | | `_nv004036rm`→`_nv016955rm` |
| 38 | Pmu | | `_nv004585rm`→`_nv051858rm` |
| 39 | KernelPmu | | `_nv003896rm`→`_nv042134rm` |
| 40 | Lpwr | | `_nv003920rm`→`_nv043150rm` |
| 41 | GCX | | `_nv003576rm`→`_nv029250rm` |
| 42 | Perf | | `_nv004536rm`→`_nv050986rm` |
| 43 | KernelPerf | | `_nv003891rm`→`_nv042120rm` |
| 44 | OBJBSP | `_nv004058rm`→`_nv018407rm` | `_nv004057rm`→`_nv018405rm` |
| 46–54 | OBJCE[0..8] | `_nv004092rm`→`_nv019107rm` | |
| 55–63 | KernelCE[0..8] | | `_nv003775rm`→`_nv039835rm` |
| 64–66 | OBJMSENC[0..2] | `_nv004318rm`→`_nv046438rm` | `_nv004317rm`→`_nv046437rm` |
| 67 | OBJSEC2 | `_nv004436rm`→`_nv055926rm` | |
| 68 | KernelFifo | | `_nv003818rm`→`_nv040424rm` |
| 69 | OBJFIFO | | `_nv004196rm`→`_nv028307rm` |
| 70 | OBJDPAUX | | `_nv004146rm`→HAL +0x320 `_nv026426rm` |
| 71 | OBJUVM | `_nv004489rm`→`_nv059806rm` | |
| 74 | KernelHwpm | `_nv003866rm`→`_nv041551rm` | |
| 75 | OBJHWPM | `_nv004283rm`→`_nv036573rm` | |

23 unlocked + 43 distinct locked wrappers, as captured live [E]. Segment-map remarks: segment 23 (OBJTMR
InitLocked) sits between Pmgr segments 22 and 24 although OBJTMR is ordinal 12 and Pmgr ordinal 5: either
Pmgr InitLocked itself reaches the timer body, or segments 24–28 (GPIO table, PMGR mutexes, I2C probing) belong
to engines at or after ordinal 13 (Therm first) rather than to Pmgr [I]; reading `_nv051782rm` and `_nv059396rm`
for the 0xd6xx/0xdf0x constants settles it. Segment 42 ("late Init engine", InfoROM
object `OCT`) lies after KernelBus and before BSP/MSENC/FIFO: candidates by order are Fan, Perf or Pmu/Lpwr.

**Between Init and Load** (inside `_nv000790rm`): `_nv039091rm`, `_nv037755rm(pIntr, 0)` — segment 44.

**PreLoad** (all engines in load order, before any Load): 17 KernelMemorySystem `_nv003879rm`→`_nv041692rm`;
25 KernelBus `_nv003769rm`→`_nv039600rm`; 31 Lpwr `_nv003925rm`→`_nv043155rm`; 32 GCX
`_nv003578rm`→`_nv029252rm`; 46–54 OBJCE `_nv004095rm`→`_nv019113rm`. Matches segment 45.

**Load** (load position):

| pos | engine | Load | pos | engine | Load |
|---|---|---|---|---|---|
| 1 | OBJBIF | `_nv004043rm`→`_nv017793rm` | 26 | OBJLSFM | `_nv004303rm`→`_nv043238rm` |
| 2 | KernelBif | `_nv003759rm`→`_nv039252rm` | 27 | OBJACR | `_nv004037rm`→`_nv016956rm` |
| 4 | ClockManager | `_nv003461rm`→`_nv021154rm` | 28 | Pmu | `_nv004586rm`→`_nv051860rm` |
| 5 | Pmgr | `_nv004558rm`→`_nv051783rm` | 30 | OBJFBFLCN | `_nv004177rm`→HAL +0x1b0 `_nv027311rm` |
| 6 | OBJVOLT | `_nv004502rm`→`_nv060810rm` | 31 | Lpwr | `_nv003921rm`→`_nv043151rm` |
| 7 | OBJMC | `_nv004309rm`→`_nv043630rm` | 33 | Perf | `_nv004537rm`→`_nv050987rm` |
| 8 | KernelMc | `_nv003872rm`→`_nv041565rm` | 34 | KernelPerf | `_nv003892rm`→`_nv042121rm` |
| 11 | Intr | `_nv003738rm`→HAL +0x2f8 `_nv037775rm` | 40 | Graphics | `_nv003643rm`→`_nv033665rm` |
| 12 | OBJTMR | `_nv004479rm`→`_nv059665rm` | 41 | KernelGraphics | `_nv003846rm`→`_nv041067rm` |
| 13 | Therm | `_nv004786rm`→`_nv059397rm` | 42 | OBJINFOROM | `_nv004287rm`→HAL +0x5f8 `_nv037346rm` |
| 15 | Hshub | `_nv003727rm`→`_nv035861rm` | 43 | OBJBSP | `_nv004059rm`→HAL +0x3a8 `_nv018410rm` |
| 16 | MemorySystem | `_nv003979rm`→`_nv045893rm` | 45 | Fan | `_nv003566rm`→`_nv027165rm` |
| 17 | KernelMemorySystem | `_nv003876rm`→`_nv041689rm` | 55–63 | KernelCE | `_nv003776rm`→HAL +0x120 `_nv039837rm` |
| 18 | MemoryManager | `_nv003954rm`→`_nv044121rm` | 64–66 | OBJMSENC | `_nv004319rm`→HAL +0x290 `_nv046443rm` |
| 19 | Nvlink | `_nv004025rm`→`_nv047699rm` | 67 | OBJSEC2 | `_nv004437rm`→HAL +0x3f0 `_nv055933rm` |
| 20 | KernelNvlink | `_nv003884rm`→`_nv042082rm` | 68 | KernelFifo | `_nv003819rm`→HAL +0x100 `_nv040425rm` |
| 21 | OBJHDACODEC | `_nv004260rm`→HAL +0x1f0 `_nv034708rm` | 69 | OBJFIFO | `_nv004197rm`→`_nv028309rm` |
| 22 | OBJGMMU | `_nv004210rm`→`_nv029563rm` | 70 | OBJDPAUX | `_nv004147rm`→HAL +0x328 `_nv026431rm` |
| 23 | KernelGmmu | `_nv003829rm`→`_nv040958rm` | 75 | OBJHWPM | `_nv004284rm`→`_nv036574rm` |
| 24 | OBJBUS | `_nv004081rm`→`_nv018654rm` | | | |
| 25 | KernelBus | `_nv003765rm`→`_nv039596rm` | | | |

Segment-map reconciliation for Load (segments 46–73): the order BIF (46), KernelBif (47), MC (48), KernelMc
(49), TMR (50), Therm/MemorySystem (51–53), Nvlink (54), KernelGmmu (55), OBJBUS (56), KernelBus/LSFM/ACR
(57–62), PMU (63), FBFLCN (64), PMU clients (65), Graphics (66), BSP (68), CE (69), MSENC (70), SEC2 (71), FIFO
(72) equals the table. Refinements from the table: (a) segment 63 "PMU Load (LS PMU start)" is position 28 =
class **Pmu** at GPU+2120, body `_nv051860rm`; (b) segment 65's "Lpwr, Perf and other PMU clients" are positions
31–34 (Lpwr, GCX has no Load, Perf, KernelPerf) and segment 67 falls between Graphics/KernelGraphics (40/41)
and OBJBSP (43), i.e. it is OBJINFOROM Load (42) or work inside KernelGraphics Load [I]; (c) OBJCE has **no**
Load slot — segment 69 is KernelCE Load ×9 (HAL `_nv039837rm`); (d) Fan Load (45) sits between OBJBSP and CE.

**PostLoad** (`_nv031219rm`, load order): 1 OBJBIF HAL +0x828 `_nv017795rm`; 2 KernelBif HAL +0x100
`_nv039254rm`; 16 MemorySystem `_nv045894rm`; 17 KernelMemorySystem `_nv041690rm`; 18 MemoryManager
`_nv044122rm`; 19 Nvlink `_nv047700rm`; 20 KernelNvlink `_nv042085rm`; 22 OBJGMMU `_nv029564rm`; 23 KernelGmmu
`_nv040959rm`; 24 OBJBUS `_nv018655rm`; 25 KernelBus `_nv039597rm`; 28 Pmu `_nv051861rm`; 30 OBJFBFLCN
`_nv027312rm`; 31 Lpwr `_nv043152rm`; 32 GCX `_nv029251rm`; 33 Perf `_nv050988rm`; 35 VirtMemAllocator
`_nv026119rm`; 36 GraphicsManager `_nv034083rm`; 41 KernelGraphics `_nv041068rm`; 42 OBJINFOROM `_nv037348rm`;
67 OBJSEC2 `_nv055934rm`; 68 KernelFifo `_nv040427rm`; 69 OBJFIFO `_nv028310rm`. Segment 74 (BAR1 bind) =
KernelBus PostLoad, 75 = KernelGraphics PostLoad; segment 76 ("kernel channels, owner not established") lies
after KernelGraphics: candidates by order are OBJSEC2, KernelFifo, OBJFIFO PostLoad.

**Tail** (segments 77–80): after `_nv031502rm` returns the candidates in call order are its unlocked epilogue
(`_nv038618rm`/`_nv026825rm`, `_nv060518rm`), `_nv000797rm`, then `_nv049854rm` (self-test, segment 80 [A]
by the 0x1a0 software interrupt), krcWatchdogInit and the RM API allocations. Attribution of 77–79 (nvlink
training, four CE/MSENC repetitions, fuse poll) to one of these is not established (Q6).

### 3.6 Shutdown: `rm_shutdown_adapter` → `_nv000842rm` (RmShutdownAdapter) [D, call sites A][S]

`rm_shutdown_adapter`: threadStateInit, rmapiLockAcquire(0, 0x400000), `_nv000842rm`, release, free.

| # | Step | Condition |
|---|---|---|
| 1 | if `nvp`/`pGpu` missing or `nvp->flags & 0x40` clear: `_nv000728rm` RmClearPrivateState only | |
| 2 | `_nv000847rm` RmUnixFreeRmApi; `nv->ud = 0` | |
| 3 | `_nv056349rm` serverLockAllClients | external GPU only |
| 4 | `_nv054115rm(0, 0x800001)` rmGpuLocksAcquire(NONE, RM_LOCK_MODULES_DESTROY) | |
| 5 | `_nv031506rm`; `_nv000753rm` RmDestroyPowerManagement; `_nv028865rm` freeNbsiTable | |
| 6 | `_nv019485rm` clTeardown if flags & 0x20, else `_nv019484rm` clTeardownPcie if flags & 0x100 | pCl ≠ NULL |
| 7 | `_nv054269rm(1<<inst)`, `_nv054222rm(1<<inst)` pending client resources / devices; `os_disable_console_access` | |
| 8 | **`_nv031223rm(pGpu, 0)` gpuStateUnload** | flags & 0x8 |
| 9 | **`(GPU+0xc0)(pGpu)` = `_nv031210rm` gpuStateDestroy** (`_nv031209rm`, `_nv000076rm`) | flags & 0x4 |
| 10 | `_nv021866rm(…, 0)` | GPU+e02 |
| 11 | `os_enable_console_access`; Tegra clocks off if GPU+924 | |
| 12 | `_nv031475rm(1<<inst)`; `_nv000766rm` RmFreeX86EmuState; `_nv031382rm` gpumgrDetachGpu; `_nv031378rm` gpumgrDestroyDevice; `_nv031505rm` | |
| 13 | `_nv060603rm`/`_nv060602rm` destroy IO VA space | flags & 0x200 and iovaspace id |
| 14 | `_nv000728rm`; `_nv000846rm`; `_nv054117rm(0,0)`; `_nv054108rm(devInst)` rmGpuLockFree; `_nv056373rm` | |
| 15 | unmap BAR0 (`_nv049845rm`), `_nv000845rm`, hdacodec unmap | always |

`_nv031223rm` (gpuStateUnload) [A call order]: `_nv017895rm` + `_nv037737rm` (interrupt disable list), loop
over the unload list calling engstate +0x80 (Unload), second loop +0x88 (PostUnload), GPU slots +0x360, +0x300,
`_nv031222rm`; PreUnload (+0x78) is dispatched from `_nv031222rm` or the first loop's callee (not separated).
Engine order = reverse of the flag-4 list (JSON). `rm_disable_adapter` (flushes work queues, `_nv000757rm`,
`_nv000814rm`) precedes shutdown in `nv_stop_device` [S].

## 4. Interfaces to other subsystems

| Direction | Interface | Symbols |
|---|---|---|
| OS layer → spine | `rm_init_adapter`, `rm_shutdown_adapter`, `rm_disable_adapter`, `rm_init_private_state` | exported |
| spine → OS layer | `nv_get_firmware`, `nv_set_primary_vga_status`, `nv_get_disp_smmu_stream_ids`, `os_disable/enable_console_access`, `nv_acpi_methods_init`, `nv_start_rc_timer`, `nv_acpi_get_powersource`, `os_is_vgx_hyper` | imports |
| spine → GPU manager | `_nv031359rm`, `_nv054107rm`, `_nv031377rm`, `_nv031364rm`, `_nv031398rm`, `_nv031492rm`, `_nv031506rm`/`_nv031505rm`, `_nv031486rm`, `_nv031382rm`, `_nv031378rm` | |
| spine → locks | API `_nv054246rm`/`_nv054250rm`; GPU `_nv054115rm`/`_nv054117rm`; owner check `_nv054113rm`; alloc/free `_nv054107rm`/`_nv054108rm` | |
| spine → OBJVBIOS | `_nv060180rm`, `_nv059933rm`, `_nv060116rm`, `_nv059940rm`, `_nv000283rm`, `_nv060115rm` | VBIOS dossier |
| spine → OBJMC | slot +0x130 `_nv043609rm` (list from `_nv017895rm(&l, 0xb3)`, delay 0) | [E] `gpu/mc_reset.rs` |
| spine → OBJTMR | metadata slot 0x168 `_nv059663rm` → HAL +0x190 `_nv059661rm` | [E] timer init |
| spine → KernelBif / Intr / KernelRc / KernelFifo | `_nv039091rm`; `_nv037755rm`; `_nv042168rm`, `_nv042164rm`; `_nv040345rm` | |
| spine → chipset (CL) | `_nv019457rm`, `_nv019487rm`, `_nv019458rm`, `_nv019485rm`, `_nv019484rm` | |
| spine → registry | `_nv049786rm` (read dword), `_nv049859rm` (write) | |
| stage passes → engines | engstate slots through `_nv026850rm`, `_nv026844rm`, direct +0x60/+0x68/+0x70/+0x80/+0x88 | §3.5 |
| engines → GPU object | 269 HAL slots (+0xa0..+0x900), children by the offsets of §2.3 | |

## 5. What the Rust driver reproduces, and what it lacks

| Piece | Original | Rust | Oracle |
|---|---|---|---|
| Entry wrapper, API lock, thread state | `rm_init_adapter` | `kernel/adapter_start.rs` | `reports/gv100-first-open-validation.json` |
| Stage wrappers | `_nv031503rm`, `_nv031501rm`, `_nv031502rm` | `gpu/stage.rs` | `reports/gpu-stage-validation.json` |
| PF PreInit + base PreInit | `_nv031221rm`, `_nv031220rm` | `gpu/pf.rs`, `gpu/base_pre_init.rs` | `reports/gpu-base-pre-init-validation.json` |
| Base Init / Load / PostLoad | `_nv031215rm`, `_nv031217rm`, `_nv031219rm` | `gpu/bringup.rs`, `gpu/base_load.rs`, `gpu/base_post_load.rs` | per-module reports |
| First-open reset | `_nv043609rm` | `gpu/mc_reset.rs` (bring-up level 3, ran on hardware) | `reports/gpu-mc-reset-validation.json` |
| Timer InitLocked | `_nv059663rm` | `gpu/timer/` (level 2) | `reports/timer-init-validation.json` |
| VBIOS acquisition parts | `_nv059933rm` | `gpu/rom*.rs` | `reports/physical-rom-validation.json` |

Missing, in spine order: GPU-manager instance/device/lock allocation and attach (`_nv031364rm`); OBJGPU
construction with the four binders, the property initializer and the 75-class child creation (the CPU factory
constructs no engine children); registry overrides of step 5c/5d; `clInitPcie`; the VBIOS query `_nv060180rm`;
`_nv060116rm` and `_nv059940rm` of arm A; the pre-stage call of timer InitLocked and GPU+96f (the direct
bring-up runs reset and timer init as separate levels, in the right order, but outside the spine); vendor
registry and NBSI; the POST gate (GPU+0x608 = `_nv031121rm`); `kbifCheckAndRearmMSI`; `intrSetIntrEn`;
`RmInitScalability`; `osVerifySystemEnvironment`; `krcWatchdogInit`; the internal RM API client/device/
subdevice; `kfifoGetUserdBar1MapInfo`; the whole shutdown path (`_nv031223rm`, `_nv031210rm`, detach). Tables
missing from repo reports and supplied here: GPU slots +0x850..+0x900, GPU property bytes, the child table,
the PreInit/PostLoad/IsPresent callback lists, identities of the ten unlabelled engines.

## 6. What a minimal compute bring-up needs from this subsystem (ordered)

| # | Step | Inputs | Success criterion |
|---|---|---|---|
| 1 | Map BAR0; build the GPU image with HAL indices 0x23/2, the property bytes of §2.2 and the 269 slots | PMC_BOOT_42 from probe | property bytes equal the JSON; slot table equals repo report + §2.5 |
| 2 | Construct the engine set in §2.3 order (early: FUSE, BIF, KernelBif, TMR; then MC first). For a subset, record every omitted class as not constructed and keep the offsets | children-present table | each kept child at its §2.3 offset; engine lists equal JSON `gv100_init_runtime` minus omissions |
| 3 | Pre-stage reads: 0x21c04 (display fuse), VBIOS query | — | 0x21c04 bit 0 = 1 on V100 → display engines will be removed |
| 4 | Arm A: VBIOS image (ROM read), devinit policy `_nv060116rm`, **engine reset `_nv043609rm` (all engines, delay 0)**, **timer InitLocked `_nv059663rm`**, GPU+96f = 1, `_nv059940rm` | OBJVBIOS, OBJMC, OBJTMR | PMC_ENABLE reads 0x1fecdff1, 0x1140 = 0x8c0001fe, 0x9410/0x9400 written (trace 37279–37295) |
| 5 | PCI subsystem read; POST gate: read 0x2240c, bit 1 set → skip POST | — | no POST on an already-posted board; refuse (do not guess) if bit 1 is clear |
| 6 | PreInit under GPU locks: gate bytes (915 = 1; 917, 918, 91d = 0), missing-engine sweep (IsPresent), then §3.5 PreInit list; Unlocked callbacks with GPU locks dropped | engine set | removed set = {OBJDISP, KernelDisplay, OBJHDA}; status 0 |
| 7 | Init: §3.5 list, Unlocked before Locked per engine; `nvp` GPU_STATE flag | — | status 0; BAR2 bound (0x1714 = 0xc07fffa1 on b3) |
| 8 | `kbifCheckAndRearmMSI`, `intrSetIntrEn(DISABLED)` | KernelBif, Intr | trace segment 44 |
| 9 | Load: all PreLoad, then Load in load order, then PostLoad; GPU_STATE_LOAD flag | — | status 0; FECS/GPCCS started in KernelGraphics PostLoad |
| 10 | Interrupt self-test, `intrSetIntrEn(HARDWARE)`, watchdog init+disable, internal RM client/device/subdevice, USERD BAR1 info | working IRQ | `nvp->status = 0`; `nv->ud` set |
| 11 | Shutdown mirror: unload (reverse flag-4 list), destroy, detach, lock free, unmap | flags at nvp+0x48 | idle PMC_ENABLE; original driver baseline passes after rebind |

## 7. Open questions

| # | Question | Reading or experiment that settles it |
|---|---|---|
| Q1 | Does anything outside `_nv005825rm` write GPU+9a0 before step 15 (registry or VBIOS-driven)? Writers found by pattern are other object types, but indexed stores (`_nv000221rm`: `0x9a0(%r14,%rcx,1)`) were not resolved. | REA `xrefs`/`procedure_assembly` on `_nv000221rm`; or a kprobe on d6eeda reading the byte under the original. |
| Q2 | What do `_nv060180rm` (sets GPU+929) and the two 0x1580 reads test, and is GPU+929 = 1 on a posted V100? Decides whether the POST gate is closed twice (929 and 0x2240c) or once. | Read OBJVBIOS HAL +0x238 `_nv060173rm` and +0x518 at assembly level. |
| Q3 | Which function performs the PMU IRQSTAT wait and DMEM reads of trace lines 24754–37278 (inside `_nv059933rm` or `_nv060116rm`), and through which slot? Readers of 0x10a100 found: `_nv052255rm`, `_nv052256rm`, `_nv052476rm`. | REA `procedure_callers` chains from those three up to the arm-A callees; compare with `reports/gv100-pmu-boot-wait-rea`. |
| Q4 | Register accesses of ConstructEngine bodies and of `gpuPostConstruct` (PMC_BOOT_1 read is certain at 5da830) — invisible in the trace because of losses before line 198. | Emulate the 60 non-default ConstructEngine bodies with the register hook used by `tools/check_gpu_mc_load_binary.py`; or a short mmiotrace limited to this GPU's mapping (needs user confirmation). |
| Q5 | Exact removal points of OBJDISP/OBJHDA/KernelDisplay and whether `_nv023911rm` returns false on V100 (it reads a registry key and DISP HAL +0x1d0). | Emulate `_nv023911rm` with GV100 DISP bindings; read the sweep in `_nv031220rm`. |
| Q6 | Attribution of tail segments 77–79 to `_nv031502rm`'s unlocked epilogue, `_nv000797rm` or `_nv049854rm`. | Read `_nv038618rm`, `_nv026825rm`, `_nv060518rm`, `_nv000797rm` for IOCTRL (0xa00000) and fuse 0x21204 constants. |
| Q7 | Purpose of `_nv026019rm(pSys+0x250)` (step 5c) and of `_nv000797rm` beyond the public one-line RmInitScalability. | REA pseudocode of both (31 and 503 instructions). |
| Q8 | The 0xb3-entry list built by `_nv017895rm` for the reset: content semantics (engine id set vs. bit vector). | `procedure_assembly` of `_nv017895rm` (38 insns) and the list reader in `_nv043609rm`; `gpu/mc_reset.rs` already encodes the consumed form. |
| Q9 | Class names for ids 0x4a89e4, 0x76a297, 0x4f32fd, 0x38e80e, 0x78baa3 (not in the public id list; none present on GV100). | Not needed for GV100; class-def name strings if a debug build exists. |
| Q10 | PreUnload dispatch site and GPU slots +0x360/+0x300 in `_nv031223rm`. | `procedure_assembly` of `_nv031223rm` and `_nv031222rm` when shutdown is implemented. |

## HAL bindings correction (2026-11-19)

Appended; nothing above was edited. Machine-readable: `reports/gv100-engine-hal-bindings-correction.json`
(diff, per-routine conventions, impact audit), tool `tools/gpu_engine_hal_bindings_correction.py`; the
earlier report is kept as `reports/gv100-engine-hal-bindings-before-2026-11-19.json`.

**Defect.** `tools/gpu_engine_hal_bindings.py` ran every binder and property initializer as
(object, chip owner, RM owner) on the object itself. Three things were wrong with that: 21 routines
take (object, RM owner, chip owner); parent-class binders receive a sub-object; and routines that
call sibling binders (`_nv005883rm`, `_nv005936rm`) or sit in a constructor were not run at all.

**How the convention is now established.** No order is assumed. Each object-creation routine runs
from its entry. It obtains the two owners from its parent with the cast routine `_nv005245rm`; the
harness stubs that routine, reads the class id at +4 of the class definition passed in rsi, and
returns a distinct tagged owner. Register values are read at each call instruction.

| Fact | Evidence |
|---|---|
| Class id 0x34a6d6 is RmHalspecOwner {+0x10 RM variant index, +0x12 display IP index}; 0x74bc71 is GpuHalspecOwner {+0x10 chip index, +0x12 Tegra chip index} | [S] `generated/g_gpu_halspec_nvoc.h`; [A] `_nv005685rm` calls `_nv006052rm` on +0x10 and `_nv006056rm` on +0x12, `_nv005758rm` calls `_nv006055rm` on +0x10 and `_nv006053rm` on +0x12 |
| GPU+38 is the GpuHalspecOwner, GPU+50 the RmHalspecOwner; `_nv005722rm` stores their addresses at GPU+80 and GPU+88 and runs `_nv005978rm`, `_nv005980rm`, `_nv005982rm`, `_nv005984rm` with the object only | [A] `_nv005722rm` read at 0xbfd6c0..0xbfd7b6 |
| Indices of a V100: chip 0x23 (architecture 0x14, implementation 0), Tegra 0, RM 2 (variant 3), display IP 20 (version 0 at creation) | [A] the four index routines executed; `_nv031364rm` pushes a literal 0 as the display IP version (call at 0x3c26f). `_nv030825rm` re-binds only the display objects later |
| Graphics: `_nv006512rm` casts RmHalspecOwner first (r12) and GpuHalspecOwner second, and passes (object, RM, chip) to `_nv005687rm` and `_nv003325rm`, which pass them on unchanged to `_nv005883rm` and `_nv005782rm` | [A] read at 0xc180f0..0xc181b9, 0xc123d0..0xc124cc, 0xc17fd0..0xc180e7; `_nv005883rm` loads the chip index from `[rdx+0x10]` (0xc124e6) |
| OBJBUS: `_nv006625rm` passes (object, RM in r12, chip in r15) to `_nv003357rm`, which passes them unchanged to `_nv005812rm` (call at 0xb2d749). OBJGMMU: same shape, `_nv003366rm` → `_nv005822rm` (0xbf1f19) | [A] |
| Every other routine | [A] by execution of its creation routine with tagged owners; listed per routine under `argument_conventions` in the report |

**Conventions found (149 routine-class pairs in 51 engine classes and OBJVBIOS, plus the GPU object; two creation routines, `_nv006567rm` KernelMc and `_nv006570rm` KernelPerf, store one slot themselves).**

| Order at the call | Routines |
|---|---|
| (object, RM, chip): 21 | `_nv005812rm` OBJBUS, `_nv005813rm` OBJCE, `_nv005822rm` OBJGMMU, `_nv005782rm` and `_nv005883rm` Graphics, `_nv005832rm` OBJHWPM, `_nv005835rm` OBJLSFM, `_nv003374rm` OBJMC, `_nv005808rm` and `_nv005946rm` Nvlink, `_nv005801rm` and `_nv005926rm` KernelNvlink, `_nv003372rm` and `_nv005725rm` OBJHSHUBMANAGER, `_nv005851rm` Pmgr, `_nv003362rm` and `_nv005967rm` OBJDPAUX, `_nv005847rm` OBJVOLT, `_nv005852rm` PMU class, `_nv005780rm` GCX, `_nv005859rm` Therm |
| (object, chip, RM): 87 | all other three-argument binders and property initializers, among them `_nv005936rm` MemorySystem and `_nv005997rm` |
| (object, chip): 39 | binders that take only the chip owner |
| object only | the five GPU routines `_nv005978rm`, `_nv005980rm`, `_nv005982rm`, `_nv005984rm`, `_nv005825rm` |
| Sub-object in rdi | `_nv005997rm` (caller `_nv005726rm`): +e8 in OBJBUS, OBJGMMU, Nvlink, OBJDPAUX, OBJHDACODEC, OBJTMR; +100 in OBJBIF, OBJCE, MemorySystem, Graphics; +118 in Pmgr; +120 in OBJBSP, OBJMSENC, OBJSEC2; +180 in the PMU class. `_nv006034rm`: PMU+108. `_nv003365rm`: +e8 of OBJBSP, OBJFBFLCN, OBJMSENC, OBJSEC2, PMU. `_nv003371rm`: +e8 of OBJCE and Graphics, +108 of OBJBSP, OBJMSENC, OBJSEC2 |

The PMU class (engine ordinal 38) is allocated by `_nv006725rm` as a derived object; the engine
object that stage wrappers and HAL bodies receive starts at allocation+8. The report keeps offsets
relative to that engine object (`engine_object_offset_in_allocation: 0x8`), so existing PMU+xxx
offsets stay valid.

**What changed in the report** (property bytes compared one by one): 36 property bytes and 51 slots
changed value, 163 property bytes and 531 slots are new, 80 slots were recorded at a wrong offset.
Totals now: 4,487 class slots (was 4,059), 269 GPU slots (was 246), 55 OBJVBIOS slots.

| Class | Changed | Cause |
|---|---|---|
| Graphics | +158f, +159b, +15c0, +15c1, +15c9, +15cc: 0 → 1; +1590 = 1 new (+15df was already 1). 213 new slots +1c0..+860 from `_nv005883rm` | argument order; binder not run before |
| OBJCE | +45b, +45d, +45e: 0 → 1 | argument order |
| Nvlink | +7f8, +7f9, +803, +812: 0 → 1; slots +7d0 `_nv047390rm` (was `_nv047388rm`), +7d8 `_nv047361rm` (was `_nv047356rm`) | argument order |
| KernelNvlink | +288, +28c, +28e: 0 → 1; 11 slots (+110, +138, +148..+178, +188, +260) | argument order |
| Pmgr | +2c8: 0 → 1 | argument order |
| OBJVOLT | +149, +14b: 0 → 1; +14c, +14d, +150 = 1 new | argument order |
| GCX | +1d5, +1d6, +1db, +1df: 0 → 1; +1e1, +1ea = 1 new | argument order |
| Therm | +34e, +34f, +353, +354, +359..+361: 0 → 1; +357, +358 = 1 new | argument order |
| OBJDPAUX | 38 slots +1a8..+330, among them InitLocked +320 `_nv026428rm` (not `_nv026426rm`) and StateDestroy +330 `_nv026423rm` | argument order. This corrects row 70 of the engine table in section 3 |
| MemorySystem | 192 new slots +4a8..+d90 from `_nv005936rm` | binder not run before |
| OBJGPU | 23 new slots +850..+900 (`_nv005984rm`), 120 property bytes (`_nv005825rm`) | routines not run before |
| 15 classes with `_nv005997rm` | its five slots move from +10..+30 to sub-object+10..+30 | sub-object |
| PMU class | `_nv006034rm` slots move from +38..+58 to +140..+160, +138 new; 18 slots +1838..+18c0 from `_nv005744rm`; +42b = 1 new | sub-object; routine not run before |
| OBJBUS, OBJGMMU | no value changed (+460, +461, +467, +469 = 0; +3f8..+3fa = 0, +3fb = 1); +50 = 0 new | argument order, same result |

**Impact.** No Rust source changed. Every harness that reads the report regenerates its oracle
byte-identically against the corrected report (clock gating, clock-gating providers, FIFO load,
BAR2 setup, MC reset, NVDEC HS inputs). Six harnesses passed wrong arguments themselves and were
corrected, all with byte-identical oracles: LSFM mask and WPR image (`_nv005852rm`, `_nv005835rm`
order), clock-gating providers (`_nv005782rm` order), BAR2 setup (`_nv005997rm` on OBJBUS+e8),
NVDEC HS run (`_nv005997rm` on OBJBSP+120, `_nv006034rm` on PMU+108), and the PROM and ACPI-history
vector generators (`_nv005901rm` is (chip, RM)). Left for their owners:
`tools/check_gpu_memory_placement_binary.py` runs `_nv005813rm` and `_nv005822rm` chip-first (a
scratch copy with the right order gives an identical oracle), and
`tools/check_gpu_graphics_load_binary.py` runs `_nv005997rm` on the object instead of the sub-object
(not tested).

**Hardware runs.** None of the six runs on 0000:b3:00.0 used a value that changes: the classes
behind levels 1 to 6 (OBJMC, OBJTMR, OBJBUS slot +220, KernelBus, KernelGmmu, MemoryManager,
KernelMemorySystem, OBJBSP, OBJSEC2, OBJACR, OBJLSFM, the PMU class, KernelFifo, OBJFIFO) have no
changed slot or property byte, and the oracles of levels 3 to 6 are byte-identical after the
corrections.

**Open.** The OBJDPAUX binder reads the display IP index; isolated runs give the same stores for
index 0, 8, 9, 10 and 20, so the value at creation does not matter for this report. Stores made by
constructor implementation bodies (the callees stubbed here) are still not captured.
