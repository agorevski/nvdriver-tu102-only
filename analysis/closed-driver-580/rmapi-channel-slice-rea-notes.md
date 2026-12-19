# Channel slice: REA assembly-level notes (580.178.04, GV100)

Owner: REA study agent for slice 6. Read-only static analysis of `nv-kernel.o_binary`. Evidence labels as in
BRIEF.md ([A] instructions read, [D] decompiler only, [S] public source, [T] transcript, [E] oracle, [I] inference).
Sections are appended as each question is answered; a missing section was not done.

## Q1. The golden context: who creates it (answered 2026-11-20)

Method: local `objdump -dr` of single symbols of the target object (relocations give call targets) = [A]; on-disk
pseudocode = [D]; offsets are `symbol+0x..` of the object file (`.text` VMA 0).

### Q1.0 Conclusion

**Neither the user's 0xc3c0 allocation nor "the bind as such". Golden creation is done by whichever GR context is
*initialised* first, and it always executes in an RM-internal kernel channel with an RM-managed VA space.**

| Link | Statement | Evidence |
|---|---|---|
| 1 | Only one function creates the golden image: `_nv031604rm` (context init; calls `_nv033275rm` and `_nv033210rm`). It has exactly two callers: `_nv031578rm` (physical GR object init) and `_nv033820rm` (physical PROMOTE_CTX for GR) | [D] corpus-wide caller search; [A] both call sites |
| 2 | `_nv031578rm` calls `_nv031604rm` **only when the channel VA space is NOT externally owned**: `+0x239: mov 0x1a0(vtbl),%rax; call; test %al,%al; je +0x428` and `+0x436: call _nv031604rm` | **[A]** |
| 3 | `_nv033820rm` calls `_nv031604rm` **only when** (a) the request carried bufferId 0 (MAIN) with `bNonmapped == 0` (flag byte `0x44(%rbp)`, set solely at `+0xc06` in the id-0 branch of the VA-record loop), then `_nv033775rm` returned 0, and (b) the VA space **is** externally owned (`+0x9fc: mov 0x1a0(%rax),%rax; call; test %al,%al; jne +0xdbf` -> `+0xdcd: call _nv031604rm`) | **[A]** |
| 4 | The user's 0xc3c0 allocation never sends MAIN: GV100 (RM variant 2) binds `kgrobjGetPromoteIds` = `_nv041204rm` (PHYSICAL): ids `{2 PATCH, 0xa PRIV_ACCESS_MAP, 0xb UNRESTRICTED_PRIV_ACCESS_MAP}` (legacy-mode group or 2D/3D: `{2, 8, 0xa, 0xb}`), `*pbPromote = 0` (`+0x70: movb $0x0,(%r14)`). Entries are built only by `_nv041136rm` with `bInitialize = bNonmapped = 1` (`+0x394: mov $0x101,%eax; mov %ax,0x1e(%r12)`), VA 0 | **[A]** constants and stores; slot binding [D] `_nv005918rm` |
| 5 | UVM's bind `_nv046776rm` sends every retained resource as `{bufferId = resourceId (u16 at +0x4c), gpuVirtAddr (+0x38)}`, all flags 0, so MAIN arrives with `bNonmapped = 0` | [D] |
| 6 | Inside `_nv031604rm`, when no golden image exists (`GRinfo+0x12c == 0 && GRinfo+4 == 0`) **and the channel VA space is externally owned**, RM first calls `_nv041008rm` = `kgraphicsCreateGoldenImageChannel_IMPL` (`+0x1ce: mov 0x1a0(%rax),%rax; call; test; jne +0x620`; `+0x626: call _nv041008rm`). That function allocates an internal kernel client, VA space 0xbaba0042, channel 0xbaba0045 and a GR object 0xbaba0046, whose own allocation runs links 2 -> golden creation in *that* channel; the client is then freed. Back in the outer call the golden image is valid and the client context is initialised from it (`_nv033774rm(..,1)`, `_nv033190rm`) | **[A]** branch and call; [A] handle constants in `_nv041008rm`; name from the lock string [D] |
| 7 | In the traced run the golden context was created by **RM's own RC watchdog channel** (`krcWatchdogInit`, closed `_nv042168rm`, handles 0x31415900..), not by a client: channel 2 has GP_BASE words `0x400 / 0x20001` (GPFIFO at pushbuffer+0x400, 4 entries = `WATCHDOG_GPFIFO_ENTRIES`), client USERD in video memory written by the kernel through BAR1 (`0xa008c`), a kernel doorbell, then a 1 Hz cadence of `0x810080/0x810084` reads | [T] BAR2 extract events 35854453.. (t 217525.553) and BAR0 177785-177799; [S] `kernel_rc_watchdog.c:81,87,997-1003,1088`; [A] constants `0x31415900/03/0c/0e/0f` in `_nv042168rm` |

So for the question as asked ("0xc3c0 allocation, or UVM's bind?"):

* If a golden image already exists when libcuda starts (the normal case on the original: the RC watchdog's 2D object,
  allocated from first open / the first 1 Hz tick, made it), **neither** creates it. The 0xc3c0 allocation only
  allocates buffers and initialises PATCH and the two priv-access maps; the **bind** installs the engine context
  pointer and copies the golden image into the client's main buffer.
* If no golden image exists yet (a driver without the watchdog channel), it is created **at the first UVM bind**
  (first `rm_gpu_ops_bind_channel_resources` of a GR channel), but in an RM-created golden-image channel, not in
  the client's channel. It is never created by the 0xc3c0 allocation of a channel in an externally owned space.

### Q1.1 Chain from the 0xc3c0 allocation (closed, monolithic)

`_nv041197rm` (kgrobjConstruct_IMPL, `_kgrAlloc` inlined), call order [A] (relocation order + branches):

| # | Offset | Call | Condition | Public name |
|---|---|---|---|---|
| 1 | +0x2f5 | `_nv041209rm(gpu, obj)` | always | kgrobjSetComputeMmio |
| 2 | +0x31a, after `cmpb $0,0x4de3(gpu)` at +0x302 | `_nv041031rm(gpu, kgr, 0, 0)` | `GPU+0x4de3 == 0` | kgraphicsInitializeDeferredStaticData |
| 3 | `mov 0x138(kgrctx vtbl-less slot),%rax; call` | slot `kgrctx+0x138` (kgrctxShouldManageCtxBuffers) | | |
| 4 | +0x14d | `_nv041001rm(gpu, kgr, kgrctx, channel)` | slot true, or `GPU+0x4de7 != 0` | kgraphicsAllocKgraphicsBuffers |
| 5 | +0x189, +0x1a7 | `_nv041075rm` then `_nv041132rm` | slot true (second call of the slot) | kgrctxAllocCtxBuffers, kgrctxMapCtxBuffers |
| 6 | +0x1c2 | `_nv041126rm(gpu, kgrctx, classNum)` | | kgrctxIncObjectCount |
| 7 | +0x1d0 | `_nv041207rm(gpu, obj, kgr)` | | kgrobjPromoteContext: control 0x2080012b with the link-4 entries (only those not yet initialised: `unicast+0x3d9` for PATCH, global-buffer byte `+0x51+id` for the maps) |
| 8 | +0x549 (`mov 0x200(%r12),%rax`), after the lock release `_nv031478rm(..,0)` | slot `obj+0x200` = `_nv041195rm` on GV100 | always, last | closed only: internal `Alloc` of class **0x91** with `{classNum}`; handle kept at `obj+0x228` |

Step 8 reaches the physical side for **every** GR object, whoever owns the VA space:
`_nv041195rm` -> class 0x91 ctor `_nv034089rm` (lock string "grobjConstruct_IMPL") -> `_nv031578rm` [D for the first two
links, A for `_nv031578rm`]. `_nv031578rm` in order [A]:

| Offset | Action | Condition |
|---|---|---|
| +0x10b | `_nv033633rm(gpu, gr)` (FECS/GPCCS start + size discovery if not yet done; graphics.md 3.4) | always |
| +0x11a | first-object block: only when the per-channel GR state byte `+4` is 0 | |
| +0x188 | slot `gr+0xdf8(gpu, gr, 2, hClient, hDevice-or-parent, 1, 0, 0)` | `gr+0x15ac && gr+0x160c` |
| +0x1af | runlist-owner vtable `+0x120`; if true `_nv033497rm(gpu, gr, channel, 0)` | |
| +0x1dd..+0x203 | `cmpb $0,0x3a0(kchannel)` (bSkipCtxBufferAlloc); `cmpb $0,0x478(physchannel)`; VA space vtable `+0x1a0` | all three false -> `+0x5fd: _nv033775rm` (engine context commit, 0x210/0x214) |
| +0x229 | `cmpb $0,0x1af(kgr)`: non-zero takes the preemption-buffer branch (`_nv033673rm`, slot `gr+0x11f8`) | not followed here |
| +0x239 | VA space vtable `+0x1a0`; **false** -> `+0x436: _nv031604rm` | link 2 |
| +0x24d | `cmpl $3, objtype`: type 3 -> slot `gr+0x1288` and the counter at `gr+0x1648` | |

For the workload's channel (externally owned): step 8 runs `_nv033633rm` and returns without touching the context;
no engine context commit, no `_nv031604rm`.

### Q1.2 Chain from UVM's bind

`rm_gpu_ops_bind_channel_resources` -> `_nv046776rm` [D] -> control 0x2080012b -> `_nv057863rm` (engine types 1..8;
takes the GR lock `_nv033951rm`, resolves the physical channel) -> `_nv033820rm(gpu, grctxphys, params, 0)` [D for the
dispatcher]. `_nv033820rm` [A where offsets are given]:

| Phase | Behaviour |
|---|---|
| validation loop (+0x4c..) | per entry: `bInitialize` (+0x4e), `bNonmapped` (+0x4f), id (+0x4c, < 0xd); an entry with neither flag and... any inconsistency -> 0x1f (log id 0x9f1) |
| init loop | entries with `bInitialize`: id 2 -> describe the patch memdesc if `unicast+0x18 == 0` (slot `gpu+0x100`), `_nv033766rm`; ids 3..12 -> `_nv033813rm` (global buffer init); id 0 -> describe + `_nv040021rm(gpu, channel, 0xd334df00|inst, memdesc)`; id 1 -> describe PM |
| VA loop (+0x939..+0x9b8) | entries with `bNonmapped == 0`: VA list selected by id (`unicast+0x20` PATCH, `unicast+0xb0` PM and flag `0x38(%rbp)`, group engine context `+8` for MAIN and flag `0x44(%rbp)`, `unicast+0x158+0x40*idx` for globals), `_nv059837rm(list, 0)`, `_nv059827rm(list, vas, entry.gpuVirtAddr)` |
| +0x9be | `cmpb $0,0x44(%rbp); je` skip. Else `_nv033775rm(gpu, grctx, gr, channel)` (commit: `_nv019334rm`, instance block 0x210/0x214, RAMFC 0xac bit 16) |
| +0x9f0..+0xa0a | VA space object non-NULL and vtable `+0x1a0` true -> `_nv031604rm(gpu, gr, channel)`; afterwards, if `kgr+0x1a8`, slot `gr+0x1338(gpu, gr, mainMemDesc, channel)` |
| +0xa10 | PM promoted (`0x38(%rbp)`) -> `_nv033673rm(gpu, gr, channel, subctxId, 1)` |

`_nv031604rm(gpu, gr, channel)` [A for the branches quoted]:

| Offset | Test | Result |
|---|---|---|
| +0x1a1 | `cmpb $0,0x12c(GRinfo)` / `mov 0x4(GRinfo)` both 0 = no golden image | continue below; else skip to +0x1f8 |
| +0x1ce | VA space vtable `+0x1a0` true | `+0x626: _nv041008rm(gpu, kgr)` (golden-image channel) |
| +0x1ed | not external: `_nv033644rm(gpu, gr)` true -> skip. `_nv033644rm` = `(gr+0x15c4 == 0 && gr+0x160c != 0) ? gr+0x160d == 0 : 1` [D] | |
| +0x5e3..+0x615 | else needs `KernelFifo+0x44d != 0` and (`kchannel+0x3a4` (subctxId) != 0, or `unicast+8 == 0 && unicast+4 == 0`) | golden-image channel as well |
| +0x1fc | per-channel state word `== 1` (already initialised) | +0x668: refresh only: `_nv033774rm(..,1)` under subcontext conditions, `_nv019334rm(gpu, channel, 0xd334df00|inst)`, patch VA into main image +0x14/+0x18 (graphics.md 3.7) |
| +0x205 | set state word 1; golden valid (`0x12c`, `GRinfo[0] != 0`, `GRinfo[4] == 0`) | `_nv033774rm(..,1)`; `_nv033190rm(gpu, gr, channel, mainMemDesc, 0)` = initialise from golden |
| else | create: `_nv040209rm`, `_nv033275rm`, slot `gr+0x1130`, `_nv031570rm`, `_nv033210rm`, `movb $1,0x12c(GRinfo)`, slot `gr+0xe68`, `_nv033702rm` | graphics.md 3.6 |

### Q1.3 Does golden creation need the buffers mapped in the channel VA space?

Yes, but never in a UVM-owned one. The creating context is always a channel in an RM-managed space (watchdog
channel, or the golden-image channel `_nv041008rm`), for which `_nv041132rm` (kgrctxMapCtxBuffers) maps MAIN, PATCH
and the global buffers and the VA lists are filled by RM; the golden sequence then binds that channel's instance
block to FECS (method 3) and FECS saves through the engine-context VA (method 9). For the client's context after
that, `_nv033190rm` uses `_nv043739rm`/`_nv043773rm` (memdesc kernel map/unmap), `_nv044027rm` (memory copy) and the
VA lists `_nv059830rm`; no FECS call was seen among its direct callees [D, callee list only; body not read].

### Q1.4 Transcript cross-check [T]

| Time / line | Event | Reading |
|---|---|---|
| t 217525.553 (BAR2 ev 35854453..) | channel 2 RAMFC: `0x48 = 0x400`, `0x4c = 0x20001`, `0x94 = 0x30000001`, `0xe8 = 2`, `0x220 = 0x2051000`, `0xac = 0x20000`, USERD `0x7eee40000`; PDB 0x7fdb95c00 in SC0 and SC1 | watchdog channel allocated (legacy-mode group, kernel isolation block) |
| 217526.60 -> 217533.83 | BAR0 silent | the watchdog init drops and re-takes the GPUs lock around its allocations [S] `kernel_rc_watchdog.c:1009-1024`; other GPUs' first opens hold it [I] |
| 169469-169483, BAR2 `0x210 = 0x132004`, `0x214 = 1`, `0xac: 0x20000 -> 0x30000` | `_nv033775rm` -> `_nv019334rm` with the disable/preempt bracket (`0x2630`, `0x2634 = 0x1000002`) | object-allocation path, link 2 |
| 169484-177784 | golden creation in channel 2's context; ends with `_nv033702rm` (`0x409b00 = 0x7fdb90`) | `_nv031604rm` create branch |
| 217534.014, 217534.0886 | engine context words rewritten twice | `_nv033210rm` step 7 and `_nv031604rm` |
| 177785-177799 | bind `0x800010`, enable, runlist 0 = `{TSG 2, len 1, ch 2}`, GP_PUT 1 then 2, doorbell 2 twice | watchdog schedule (control 0xa06f0103) and its first pushes |

Consequence for the capture: kernel channels = RM 0, 1, watchdog 2, UVM 12 (two per usable CE, CE2..CE7) = 15, two
isolation blocks, so the first user ChID is 0x10 [I], matching the requirements file 3.2.

### Q1.5 What the hardware provider must supply, by path

| Path | When | Needs |
|---|---|---|
| A. 0xc3c0 allocation, externally owned space, FECS sizes already known | every compute object | no register access. CPU/memory work only: context buffers allocated (MAIN, PATCH, PM per group; BUNDLE_CB, PAGEPOOL, ATTRIBUTE_CB, RTV_CB global, PRIV_ACCESS_MAP, UNRESTRICTED_PRIV_ACCESS_MAP per device), PROMOTE with `{PATCH, PRIV_ACCESS_MAP, UNRESTRICTED_PRIV_ACCESS_MAP}` initialise-only: `_nv033766rm` (patch buffer state, heap only [D callee list]) and `_nv033813rm` per map (slots `gr+0x1208`, `gr+0x1220`, `gpu+0x100`, `_nv033215rm`: writes the access-map contents through a kernel mapping; body not read) |
| A'. same, FECS sizes not yet known | first GR object on the GPU | `_nv033633rm`: FECS/GPCCS running and the size methods 0x10, 0x16, 0x25, 0x1a (graphics.md 3.4/3.5) |
| B. bind (PROMOTE with MAIN VA), golden exists | each `UVM_REGISTER_CHANNEL` of a GR channel | instance block 0x210/0x214 = `(va & ~0xfff) | 4`, `va >> 32`; RAMFC 0xac `|= 0x10000`; no bracket if the channel is not yet scheduled (`_nv028292rm` init flag; fifo.md 3.6); copy of the golden image (0x111800 bytes) into the client's MAIN buffer and header fixups (patch VA +0x14/+0x18, count +0x10) through a kernel mapping or memory transfer; global buffer VAs into the patch buffer (`_nv033774rm(..,1)`) |
| C. golden creation (first initialised GR context in an RM-managed space: watchdog object, or the golden-image channel made by path B when none exists) | once per GPU | everything in graphics.md 3.6: a kernel channel with instance block and RM-mapped buffers; `0x2630`/`0x2634` bracket when the group is scheduled; FECS method 3 (bind, `0x409840 = 0x30`, operand `0x80000000 | inst >> 12`, mailbox ends 0x10), sw_ctx_load, bundles via `0x400200/0x400204`, methods via `0x404488/0x40448c`, FECS method 9 (`0x409840 = 3`, golden save, completes with mailbox0 = 1), copy of MAIN into the golden buffer (`_nv044027rm`, flag 0x40 PREFER_CE unless `GPU+0x4de2`; in the trace 274 kicks of kernel CE channel 1), then method 3 + method 1 and `0x409b00 &= 0x7fffffff` |

Not established: values of `GPU+0x53fb`, `GPU+0x52f8`, `kgr+0x1af`, `kgr+0x1a8`, `gr+0x15c4`, `gr+0x160d` on the V100 (they
select sub-branches above; none changes the main conclusion, because MAIN is in neither id list of `_nv041204rm`).

## Q2. Hardware-effect leaves for the provider trait (answered 2026-11-20; owner internals not done)

All register accesses go through `_nv053907rm(gpu+0x4120, 0, 0, reg, 0)` (read) and
`_nv053912rm(gpu+0x4120, 0, 0, reg, value, ctx)` (write). `chid = KernelChannel+0x274`; `phys` = physical channel
(class 0x781dc9, `KernelChannel+0x260`), `phys+0x470` = KernelChannel, `phys+0x398` = group; `sd` = subdevice
index (`_nv031448rm`). HAL slots from `reports/gv100-engine-hal-bindings.json` [E]. Leaf bodies are **[A]**.

### Q2.1 Leaves

| Leaf | Symbol / slot | Checks (status) | Register accesses in order | CPU state |
|---|---|---|---|---|
| Bind | `_nv027684rm(gpu, fifo, phys)` = OBJFIFO+0x360 | phys NULL 0x21 (id 0x1f33); KernelChannel NULL 0x21; broadcast (`_nv031390rm`) 0x40; `_nv040209rm(gpu, kfifo, kchannel, 1, &memdesc)` status | W `0x800000 + 8*chid` = `0x80000000 | ((target << 28) & 0x30000000) | ((instPhys >> 12) & 0x0fffffff)`; `instPhys = _nv043721rm(memdesc, 1, 0)` (AT_GPU), `target = _nv040815rm(GPU+0x1f90, memdesc)` | `phys+0x378[sd] |= 1` |
| Enable | `_nv027689rm(gpu, fifo, phys)` -> KernelFifo+0x2d0 `_nv040207rm(gpu, kfifo, kchannel)` | group invalid (`_nv039864rm`) 0x40; broadcast 0x40. Unless `phys+0x4c1`: disable count `phys+0x3d8[sd]` is decremented if non-zero and the function returns without touching hardware while it stays non-zero. `_nv040002rm(gpu, kchannel)` true -> return | R `0x800004 + 8*chid`; W same = `value | 0x400` (`or $0x4,%ah`) | `phys+0x36d[sd] = 0`; `phys+0x378[sd] |= 2`; RM-allocated group (`group+0x190`): `_nv039875rm(group, sd, 0)`. Then slot OBJFIFO+0x390 `_nv027717rm(gpu, fifo, phys, 0x1c, 0)`: **R `0x800004 + 8*chid`** again and decodes status (bits 27:24: 3 or 8 -> flag 4; 2, 4, 10..14 -> flag 8; 1 -> 0x10; 5 -> 0x40; bit 28 -> 2; bit 0 -> 1; bit 1 -> 0x20); if any of mask 0x1c is set, slot +0x588 `_nv027821rm` (returns 0 on GV100) |
| Disable | `_nv027688rm(gpu, fifo, phys)` -> KernelFifo+0x2c8 `_nv040204rm` | group invalid 0x40 path returns 0x40 as a "true" byte [sic]; broadcast likewise; count `phys+0x3d8[sd] == 0xffffffff` -> log 0x84d, return 0 | count += 1; R `0x800004 + 8*chid`; W same = `value | 0x800` (`or $0x8,%ah`). **Every call writes**, also when already disabled | `phys+0x378[sd] &= ~2`; RM-allocated group: `_nv039852rm(group, sd, 0)`; returns 1 |
| Unbind | `_nv027719rm(gpu, fifo, phys)` = OBJFIFO+0x368 | phys NULL 0x21 (id 0x4ff); KernelChannel NULL 0x21; broadcast 0x40 | W `0x800000 + 8*chid` = 0 | `phys+0x378[sd] &= ~1`; returns 0 |
| Status snapshot (op 2) | `_nv028206rm` = OBJFIFO+0x5e8 | NULL 0x21 | R `0x800004 + 8*chid` | stored at `phys+0x3c8` [D] |
| Doorbell | `_nv040437rm(gpu, kfifo, token)` = KernelFifo+0x1d8 | none | W `0x810090` = token | returns 0 |
| Runlist submit | `_nv028203rm(gpu, fifo, addr, target, runlist, length, _, ctx)` = OBJFIFO+0x3b8, called by `_nv028190rm` (`addr = memdescPhys(AT_GPU) >> KernelFifo+0x200()`, after `_nv049631rm()`), wrapped by `_nv028192rm` = +0x3b0 | `_nv040361rm(gpu, kfifo, runlist)` true -> 0x40 (id 0x107) | under the spinlock `OBJFIFO+0x7e8` (`_nv052743rm`/`_nv052747rm`): W `0x2270` = `(addr & 0x0fffffff) | ((target << 28) & 0x30000000)`; W `0x2274` = `(length & 0xffff) | ((runlist << 20) & 0x00f00000)`. No read, no wait | - |
| TSG preempt trigger | OBJFIFO+0x370 `_nv027712rm(gpu, fifo, phys, timeout)` -> KernelFifo+0x278 `_nv040364rm(gpu, kfifo, group)` | see Q2.2 | W `0x2634` = `0x01000000 | (group+0x128 & 0xfff)` | - |
| Runlist event service | OBJFIFO+0x688 `_nv028258rm(gpu, fifo)` (from the stall service on `0x2100` bit 30) | - | R `0x2a00` -> v; for each set bit i ascending `_nv028263rm(gpu, fifo, i)`; W `0x2a00` = v. If a callee fails the write is skipped and its status returned | `_nv028263rm` [D]: per-runlist record (0x28 bytes): deferred channel list -> slot +0x358 per channel, list freed, event 0x8b, slot +0x3d8(runlist); then owner vtable `+0xb8(owner, gpu, 0)` |

### Q2.2 TSG preempt in full

`_nv027712rm(gpu, fifo, phys, timeout)` [A]:

1. `_nv039864rm(gpu, group)` true -> 0x40 (id 0x1c12).
2. Returns 0 **without any hardware access** when `GPU+0x917`, or `GPU+0x918` (u16), or `GPU+0x926`, or
   (`*(GPU+0x2100)+0x164 == 0x2b && +0x168 != 0`).
3. `_nv027655rm(gpu, fifo, &ref)` (LPWR reference).
4. KernelFifo+0x278 `_nv040364rm(gpu, kfifo, group)`:
   * client TSG (`group+0x190 == 0`) and `OBJFIFO+0x7c5 == 0`: KernelFifo+0x1b8(gpu, kfifo, 0, 0xd334df00, 3, &rl),
     OBJFIFO+0x5d8(gpu, fifo, rl) `_nv027676rm` and +0x5c0(gpu, fifo, rl, group) `_nv027678rm` (both `xor eax,eax; ret`
     on GV100), then W `0x2634 = 0x01000000 | tsgid`.
   * RM-allocated group (`group+0x190`): requires `group+0x130 == 1` (else log 0x587 and **no write**), takes the
     single channel, KernelFifo+0x1f0(runlist) (`_nv040410rm`, returns 1 on GV100) -> same TSG write; a false
     result would write `0x2634 = chid & 0xfff` (channel type).
5. OBJFIFO+0x388 **`_nv028339rm`**(gpu, fifo, timeout, group) = the wait. (`_nv028338rm`, the `0x2634` bit-20
   poll named in fifo.md, is the other chip's variant; it is not bound on GV100 [E].)
6. LPWR release `_nv031522rm(GPU+0x1f50, 6, &ref)`, `fifo+0x838 = 0` when a reference was taken.
7. wait status != 0 -> returned (log id 0x1c2d); else returns `(GPU+0x1f78)->slot +0x268(gpu, obj)`.

Wait `_nv028339rm` [D for the control flow, A for the two predicates]:

| Phase | Loop condition (busy) | Register | Exit |
|---|---|---|---|
| a | group NULL -> 0x1f; `_nv027856rm(gpu, fifo, 3, group+0x12c, &ids, &n)` = PBDMA ids of the group's runlist | - | - |
| b, per PBDMA id | OBJFIFO+0x410 `_nv028059rm(gpu, fifo, id, group)` true | R `0x3080 + 4*id` -> v. Not busy if `v & 0xe000 == 0`. Busy if `(v & 0xfff) == tsgid` (logs if bit 12 is clear), or `(v & 0x10008000) == 0x10008000 && ((v >> 16) & 0xfff) == tsgid` | each iteration: `_nv037739rm(gpu, GPU+0x2110, 0, 0)` (interrupt service), `_nv049819rm()` (yield), `_nv059505rm(gpu+0x1e08, timeout, 0x4b6)`; 0x65 -> return **0x65** |
| c, per engine row whose runlist equals the group's (`_nv027890rm` rows; KernelFifo+0x1b8 selector 0x10) | `group+0x130 != 0` and OBJFIFO+0x408 `_nv028037rm(gpu, fifo, engDesc, firstPhys)` true | R `0x2640 + 8*engineIndex` -> v; `ctx = (v >> 13) & 7`; 0 -> idle. ctx 1, 6, 7: busy if `(v & 0xfff)` equals the tsgid with bit 12 set, or the chid with bit 12 clear; ctx 5, 7 (and 5 alone): same test on `(v >> 16) & 0xfff` | same service/yield/timeout (line 0x4f7). On timeout for a GR engine: `_nv034063rm`, Graphics slot +0x530, `_nv032687rm`, `_nv034062rm`; then OBJFIFO+0x4c0(gpu, fifo, engDesc); returns the timeout status |
| d | fault-buffer quiesce on `GPU+0x1f90` (KernelGmmu): slots +0x228, +0x238, +0x228 (get, put, get) and `_nv040793rm` twice; loop until both gets equal each other and put, and the counter is unchanged | [T] fifo.md 3.8: R 0x100e2c, 0x100e30, 0x100e2c | otherwise slot +0x2e0 (service), yield, timeout line 0x53d -> **0x65**; success returns 0 |

Timeout object: built by the caller (`_nv028267rm`: `_nv059509rm(gpu+0x1e08, &to, *(OBJFIFO+0x810), 0)`).
Transcript [T] 169471-169472: W 0x2634, then R 0x3080.

### Q2.3 `_nv028267rm(gpu, fifo, KernelChannel **list, count, bEnable, a6, a7, a8)` [A for the items marked]

| Step | Behaviour |
|---|---|
| entry | `a7 && a8 && bEnable` -> 0x1f [A +0x55..+0x76]; broadcast -> 0x40; list NULL or count 0 -> 0x1f; `_nv040218rm` (work list); timeout init |
| collect | per channel: `phys = kchannel+0x260` (NULL -> 0x21). Unless `phys+0x3b0`: enable -> `phys+0x3a0[sd] = 0`; disable -> first time `phys+0x3a0[sd] = 1`, pending-op mask `phys+0x3a8[sd] = 0x3f` (`a6` set: 0x3e, i.e. everything except unbind), a channel already in state 1 only gets `|= 1`; `_nv040217rm` appends to the work list [D] |
| **enable** [A +0x723..+0x83b] | per channel in list order: slot +0x360 **bind**; `a8 == 0` -> `_nv027689rm` **enable** (`a8` = bSkipEnable); `_nv055502rm(mgr, kchannel+0x270) != 4` -> `_nv028159rm` (**runlist add**: `_nv040004rm(gpu, kchannel)` false -> 0x40, else manager `_nv055489rm`); `phys+0x378[sd] |= 4`; RM-allocated group `_nv039875rm(group, sd, 1)`. After the last channel, unless the GPU-lost tests of Q2.2 step 2 hold: `_nv028337rm(gpu, fifo, 0)` then `_nv027747rm(gpu, fifo, 0, 0, &timeout)` = **one flush for the whole call** |
| **disable/teardown** [A table] | op table `.rodata+0x4c5a930` = `{0x20, 0x10, 8, 4, 2, 1}`. Outer loop over ops in that order, inner loop over the work list; an op runs for a channel only if its bit is set in `phys+0x3a8[sd]` and is cleared on success. 0x20: `_nv027688rm` (false -> 0x38); 0x10: slot +0x370 preempt(gpu, fifo, phys, &timeout); 8: if `phys+0x378[sd] & 4` `_nv028180rm` (remove; 0x21 tolerated), clear bit 4, RM-allocated group `_nv039852rm(group, sd, 1)`; 4: unless GPU lost: `_nv028337rm(gpu, fifo, 0)`, `_nv027747rm(.., &timeout)` (flush), slot +0x280(gpu, fifo, 1); 2: slot +0x5e8 (status snapshot); 1: slot +0x368 unbind. So all channels are disabled, then all preempted, then all removed, then **one flush per channel**, then snapshots, then unbinds. A failing op records the status; unless `_nv036619rm()` the function then leaves the remaining ops |
| exit | `_nv040219rm` (free list), `_nv039553rm(gpu, GPU+0x1f80)` |

`_nv028268rm` (lock string "fifoSetChannelInUse_GM107") is the SLI/lock wrapper: one `_nv028267rm` call per GPU with
the same arguments. `_nv028266rm(gpu, fifo, group, bEnable, a5, a6, a7)` ("fifoSetChannelGroupInUse_GM107") copies
the group's channel list (`group+0x178`, list order, `group+0x130` entries; allocation failure 0x51) and makes **one**
`_nv028268rm` call for the whole group, then updates group state: disable -> `_nv039852rm(group, sd, 1)` and
`(group, sd, 0)`; enable -> `_nv039875rm(group, sd, 1)` and, if the group is empty or any channel has
`phys+0x378 & 2`, `_nv039875rm(group, sd, 0)` [D].

Flush path: `_nv028337rm` -> manager `_nv055524rm`: for every bit of the valid mask (`mgr+0x58`, ascending) owner
vtable `+0x68(owner, gpu, fifo, 0, arg)`; `_nv027747rm` -> `_nv055491rm`: same walk with `+0x70(owner, gpu, fifo, timeout)`
[D]. The owner's secondary vtable is `.rodata+0x4da68c0` (object vptr = table+0x18); its entries are thunks that
subtract 8 from `this` and jump through the primary vtable (`_nv004405rm`: `mov -0x8(%rdi),%rax; jmp *0x160(%rax)`) [A].
**Not done**: the primary-vtable bodies (entry writers, which of the two buffers a submit takes, ordering of
several TSGs). fifo.md "FIFO load verification" and the `gv100-fifo-*` oracles cover the submit sequence.

TLB invalidate on schedule: none of the leaves above issues it. In the transcript it sits between the enable
read-back and the first runlist entry write (t 217534.116682-.116691: R 0x100c80, W 0x100cb8 = 0x7fffa20, W 0x100cec
= 0, W 0x100cbc = 0x80000005, R 0x100c80; entries at BAR2 0x506000 follow at .116694) and its PDB operand
0x7fffa20 is the **BAR2** page directory, so it is the invalidate of a BAR2 mapping change (the runlist buffer
being mapped for the entry write) inside the owner's flush, not a channel-VA invalidate [T]+[I]; the exact call
site was not read.

## Q3. Physical channel construction and destruction (answered 2026-11-20)

### Q3.1 `_nv019338rm` (physical channel ctor, lock string "channelConstruct_IMPL")

Parameter block (`*(allocParams+0x40)`, the 0x178-byte copy made by `_nv039910rm`) is held in `%rbx`; **all** accesses
[A]: `+0x08` gpFifoOffset (u64), `+0x10` gpFifoEntries, `+0x14` flags, `+0x88` subDeviceId, `+0x130/+0x13c/+0x148`
(IVs and nonce, copied only when flags bit 2), `+0x168` tpcConfigID, `+0x170` (KernelChannel handle appended by
`_nv039910rm`, stored at `phys+0x468`). **`+0x04` (hObjectBuffer) is never read** (open question 10: answered for
`_nv019338rm`; `_nv019368rm` receives only gpFifoOffset, gpFifoEntries and the flag below, not the block) [A].

Order [D unless marked]:

| # | Step |
|---|---|
| 1 | client cast (0x57 if not an RM client); KernelChannel by handle `+0x170` and class 0x5d8d70 (`_nv019540rm`); `kchannel+0x260 = phys` [A +0xed..+0x11d] |
| 2 | refusals: `GPU+0x97e && GPU+0x6901` -> 0x62; `fifo+0x7d3 == 0` (0 on GV100 [E]) and `_nv039917rm(kchannel)` and GPU slot +0x1b0 says so -> 0x62; `_nv039916rm` false and `(GPU+9000)->slot +0x490` -> 0x03 |
| 3 | state from flags: `phys+0x3f8 = !(flags >> 7 & 1)` and `phys+0x3f9 = !(flags >> 22 & 1)` only when `_nv039915rm(kchannel)`; `phys+0x479 = flags bit 25` for engine types 9..0x1c; `phys+0x36c = flags bit 27`; **`phys+0x3b0 = flags bit 6`**; `phys+0x160 = subDeviceId` (must be 0 or a single bit below 0x1000, else 0x1f); `phys+0x398 = group`; `phys+0x478 = 1` when `group+0x140 != 0 && GPU+0x53fb` |
| 4 | per GPU: `_nv028132rm(gpu, fifo, phys)`; `phys+0x3a0[sd] = 0`, `phys+0x3a8[sd] = 0`, `phys+0x378[sd] = 0`, 8 qwords zeroed |
| 5 | per GPU, **schedule-at-allocation flag** [A +0xa24..+0xa5c]: `flag = (channel class == 0x906f)` (`cmpl $0x906f; sete`). If `_nv039865rm(group, sd, 1)` (group state word `*(group+0x1b0)[sd]` bit 1, set by the enable path of `_nv028266rm`/`_nv028267rm`): when bit 0 is clear `_nv027962rm(gpu, fifo, phys)` (aligns the new channel's disable count `phys+0x3d8` with its siblings); then `flag = 1` unless `phys+0x3b0` |
| 6 | per GPU: `_nv019368rm(gpu, phys, gpFifoOffset, gpFifoEntries, flag)` [A +0xbb8..+0xbc9] |
| 7 | `fifo+0x7f4 += 1`; `phys+0x408[inst] = gpFifoOffset`, `phys+0x448[inst] = gpFifoEntries` |
| 8 | only when `_nv039864rm(gpu, group)` (= `_nv040361rm(gpu, kfifo, group+0x12c)`: needs `GPU+0x52f3 != 0 && GPU+0x52f2 == 0` and a per-runlist byte at `kfifo+0x428`): `_nv021390rm(OBJFIFO+0x860, phys)`. **Correction to requirements 1.3 (a): the registration with `OBJFIFO+0x860` is the last step and is conditional, not the first** |
| fail | `_nv027825rm(gpu, fifo, hClient, phys, &timeout)` (the same routine the destructor uses), `kchannel+0x260 = 0` |

**Open question 5 answered:** the fifth argument is 1 exactly when the channel is added to a group that is
already in use (scheduled) and the channel was not allocated with flags bit 6; then `_nv019368rm` ends with
`_nv028267rm(gpu, fifo, &kchannel, 1, 1, 0, 0, 0)` = bind, enable, runlist add, flush for this one channel
(Q2.3). For the workload (all channels allocated before the schedule) it is 0.

### Q3.2 `_nv019368rm(gpu, phys, gpFifoOffset, gpFifoEntries, bSchedule)` order **[A]** (relocation order + branches)

| # | Offset | Call | Notes |
|---|---|---|---|
| 0 | +0x? | `_nv000114rm` (KernelChannel by handle; NULL -> 0x36); `_nv019350rm(phys)` -> gfid; entries must be a power of two (0x1f); broadcast -> 0x40; `GPU+0x916 && subdevices >= 2` -> 0x56 | |
| a | | `_nv019335rm(gpu, phys)` | instance block PDB words (requirements 1.3 b) |
| b | | `_nv040209rm(gpu, kfifo, kchannel, 1, &memdesc)`; `_nv043739rm` (map; NULL -> 0x1a); `_nv028300rm(gpu, fifo, phys, ptr, gpFifoOffset, gpFifoEntries)`; `_nv043773rm` | RAMFC |
| c | +0x15e..+0x196, +0x318..+0x35e | USERD descriptor `kchannel+0x310[sd]`. **Clear condition**: if `gfid != 0` or `_nv036619rm()`: skip when `_nv043709rm(userd, 0x100) == 1 && _nv043705rm(userd) == 1` (flag 0x100 and system memory). Otherwise (and when that test fails): clear iff `GPU+0x52f8 == 0 || GPU+0x52f9 != 0`. Clear = `_nv040419rm(gpu, kfifo, userd)` | for gfid 0 and framebuffer USERD: always cleared unless `GPU+0x52f8 && !GPU+0x52f9` |
| d | +0x19c | map instance block; slot OBJFIFO+0x3a0 `_nv027749rm(.., ptr, userd)`; unmap | RAMFC 0x08/0x0c |
| e | +0x226..+0x29c | engine context entry `*(group+0x188)[sd]` with non-NULL memdesc: `_nv059830rm(entry+8, kchannel+0x250 (VA space), &va)`; commit when a VA is found, **or** when none is found and the space is not externally owned (`vtable +0x1a0` false) and `phys+0x478 == 0`. Commit = `_nv040013rm(gpu, kchannel, entry+0x48)`, `_nv019334rm(gpu, phys, entry+0x48)` | for the workload: nothing at allocation (no VA until the bind) |
| f | +0x368 | `cmpb $0,bSchedule`; `_nv028267rm(gpu, fifo, &kchannel, 1, 1, 0, 0, 0)` | Q3.1 |

**Open question 2 answered (USERD access path)** [A for the quoted instructions, D for the selector's second
half]: `_nv040419rm` = `_nv044036rm(GPU+0x1ed0, &{userdMemDesc, 0, 0, 0}, value 0, size 0x200, flags 0)`
(`mov $0x200,%ecx; xor %edx,%edx; xor %r8d,%r8d`). `_nv044036rm` -> `_nv043946rm` (transfer type): destination not
system memory, `test $0x40,flags` clear -> type 0 (PROCESSOR) when `KernelBus+0xacbc == 0` [D]. Type 0 in
`_nv044035rm`: `or $0x800,flags` (ALLOW_MAPPING_REUSE), `_nv044025rm` (begin transfer), fill, `_nv044031rm` (end
transfer). `_nv044025rm`: with flag 0x800 and an existing kernel mapping on the descriptor (`_nv043713rm`) it writes
through that mapping; otherwise, flag 0x20 (USE_BAR1) being clear, `_nv043739rm(gpu, memdesc, flags)` = the same
internal map used for instance blocks, i.e. a **BAR2 CPU mapping** of the USERD page(s) (PTE write + BAR2 TLB
invalidate), 512 zero bytes, unmap. Not BAR1, not PRAMIN, not CE. (CE would need flag 0x40; BAR1 flag 0x20.)

### Q3.3 Free path

Resource tree: the physical channel (class 0xc572, object class 0x781dc9) is an internal **child** of the
KernelChannel (`_nv039910rm`: Alloc with hParent = the channel, handle slot `kchannel+0x258`) [D], so the resource
server destroys it, like the engine objects, before `kchannelDestruct` runs.

| Order | Function | Content | Evidence |
|---|---|---|---|
| 1 | engine objects (children). 0xc3b5: `_nv039845rm` -> slot `chandes+0x178` = `_nv019330rm` on GV100 (**chandesIsolateOnDestruct**) -> `_nv019352rm(phys, .., 0)` -> `_nv000782rm(hClient, hDevice, hChannel, 1, 0, 0, 0, .., timeout = *(GPU+0x1e18) * 1000000, 0)` = idle-channels wait on the parent channel. 0xc3c0: `_nv041198rm` -> `_nv013962rm(obj, 1)` ("_kgrobjDestruct"): slot `obj+0x208` first (frees the class 0x91 object), then object count / buffers; no isolate call | [D]; the body of `_nv000782rm` was not read |
| 2 | physical channel pre-destruct `_nv019356rm` -> `_nv019370rm(phys, 0)` = the stop-channel core (also the handler of 0xa06f0301 via `_nv019341rm`) | [D] |
| 2a | per GPU: slot +0x600 `_nv027687rm`: R `0x800004 + 8*chid`, bit 23 -> "loaded" mask. If the group is normal, `OBJFIFO+0x7c6` (1 on GV100 [E]) and `group+0x130 > 1`: slot +0x650 `_nv027698rm` ("fifoChannelGroupDisable_GV100": `_nv027688rm` for every channel of the group in list order, then group state bit 0 cleared), slot +0x370 preempt(gpu, fifo, phys, &timeout), `_nv027710rm`. If "loaded": slot +0x5f8 `_nv027708rm` (maps the group's fault method buffer for the channel's runqueue and zeroes word 0 when word 1 equals the ChID) | [D] |
| 2b | per GPU: `_nv028268rm(gpu, fifo, &kchannel, 1, 0, 0, 0, 0)` = teardown op table for this channel: disable, TSG preempt + wait, runlist remove, flush (resubmit), status snapshot, unbind (Q2.3) | [D] call; [A] table |
| 2c | if 2a disabled the group: slot +0x658 `_nv027700rm`: re-enable every sibling (`_nv027689rm`) around a second KernelFifo+0x278 preempt trigger | [D] |
| 3 | physical channel destructor `_nv019343rm`: GR context hook (`_nv033790rm`, `_nv033816rm`, `_nv056632rm`); `_nv027825rm(gpu, fifo, hClient, phys, &timeout)` = `_nv028129rm` ("fifoReleaseChannel_GM107": slot +0x390 status check with a log, `_nv028180rm` if `phys+0x378 & 4`) + `_nv027824rm` (if `phys+0x480`: map instance block, slot +0x728 `_nv027986rm`, unmap) + `fifo+0x7f4 -= 1`; `kchannel+0x260 = 0` | [D] |
| 4 | `kchannelDestruct_IMPL` = **`_nv039971rm`** (class destructor chain `_nv004939rm`): confidential-compute block (skipped); `kchannel+0x208 = 0`, `+0x228 = 0` (notifier descriptors); GSP/vGPU free RPC only when `GPU+0xe00`; `_nv041110rm` + `_nv041128rm` -> `_nv056639rm` (**graphics context detach**, shrkgrctxDetach); `_nv013934rm` (**HAL data / instance memory / USERD descriptor free**); `_nv039868rm(gpu, group, kchannel)` (**group removal**); free of the RM-allocated TSG when `group+0x190`; `_nv039976rm(gpu, kchannel)` (**ChID free**); refcount check `kchannel+0x288 == 1` | [D] |

So the hardware order for one channel free is: [idle wait if a CE object is freed first] -> (multi-channel
group: disable all, preempt, re-enable later) -> disable -> preempt + wait -> runlist remove -> runlist
resubmit -> unbind -> (siblings re-enabled) -> CPU-side frees. Matches the transcript shape fifo.md 3.8.

## Q4. Identifier allocation (answered 2026-11-20)

### Q4.1 ChID: `_nv039911rm` (kchannelAllocHwID) -> `_nv040226rm` (kfifoChidMgrAllocChid)

The closed bodies match the public ones statement for statement [D, read in full for the non-VF branch]:

| Item | Closed | Public |
|---|---|---|
| mode | not virtual (`GPU+0xe00 == 0` or `GPU+0x4de7`): mode 1 = GROW_UP -> heap flag 2; flags bit 21 set -> forced USERD page (`page = flags >> 12 & 0x1ff`, index `flags >> 8 & 7`; with bit 11 also set -> 0x40); flags bit 11 alone -> forced internal index (heap flag `|= 0x100000`, offset alignment = index) | `kchannelAllocHwID_IMPL` |
| client | `_nv056384rm(hClient)` (NULL -> 0x23) | `serverutilGetClientUnderLock` |
| isolation record | 0x18 bytes `{u32 domain, u64 processID @8, u64 subProcessID @0x10}`. `processID = RmClient+0x118` (u32), `subProcessID = RmClient+0x11c` (u32), "sub-process disabled" byte `RmClient+0x184`. `_nv039916rm(kchannel)` (kernel-privileged channel): domain 4 (HOST_KERNEL), processID 0xffffffff. Else subProcessID 0: domain 3 (HOST_USER); non-zero: domain 1 if it is 0xffffffff else 0. Non-zero subProcessID with the disabled byte: domain 2, subProcessID 0xffffffff | same (`HOST_KERNEL`/`KERNEL_PID`, `HOST_USER`, `GUEST_*`) |
| range | whole heap; `GPU+0x543e == 0`: a GSP-owned channel (`kchannel+0x28c`) gets `[base, base]`, otherwise `lo = base + 1 - (GPU+0xe01 == 0)`, i.e. the full range on GV100 | `KFIFO_NUM_GSP_RESERVED_CHANNELS` |
| allocation | `eheapAlloc(chidMgr+0x10, 'fifo' 0x6669666f, &flag, &chid, &size = 1, offsetAlign, 1, NULL, isolation, comparator _nv013943rm)`, then the same id FIXED (flag 0x10) in the data heap `chidMgr+0x8`; result must be `< numChannels` | same |

A user client therefore gets `(HOST_USER, pid of the process that created the RM client, 0)`; kernel clients (RM's
own, UVM, the watchdog) share `(HOST_KERNEL, 0xffffffff, 0)`. Rule: lowest free id whose 8-id block is free or
owned by the same triple. The granularity (heap `+0x94`, 8 = 4096/512) and the comparator body were not read
([S] only).

### Q4.2 TSG id: `_nv040225rm` (kfifoChidMgrAllocChannelGroupHwID) **[A]**

`max = chidMgr+0x20` (filled on first use from KernelFifo slot +0x118, clamped by `kfifo+0x458` when `kfifo+0x456`;
0 -> 0x1f). `id = _nv046748rm(chidMgr+0x28, chidMgr+0x30)` = index of the **lowest clear bit** of the bitmap;
`id < max` -> `_nv046749rm(bitmap, size, id, 1)`, return 0; else `*out = max`, return **0x4f**. NULL out -> 0x1f.
One bitmap per CHID manager (one manager on GV100), shared by kernel and user groups, no isolation. In the
trace: RM groups 0, 1, watchdog 2 [T]; under the capture UVM's six groups would hold 3..8 and the compute TSG
get 9 [I].

### Q4.3 VEID: `_nv040055rm` (kctxshareInitCommon) [D]

Heap `group+0x148`, owner 'nvrm' 0x6e76726d, size 1:

| flags | Heap flag / offset | Notes |
|---|---|---|
| 0 SYNC | 0x10 (fixed), offset 0 | VEID 0 |
| 1 ASYNC | 4 (grows down) | highest free: 0x3f first |
| 2 SPECIFIED | 0x10, offset = input `subctxId` | |
| 3 ASYNC_PREFER_LOWER | 2 (grows up) inside the range `[1, hi]`: needs the heap's range low (`heap+0x80`) to be 0 else 0x40; `eheapSetAllocRange(1, hi)`, alloc, range restored; if that alloc fails, a second alloc with the same flag over the full range | reply: `subctxId | 0x80000000` when `subctxId <` KernelFifo slot +0x188(gpu) (`_nv040317rm` -> slot +0x170 with arg 0), else bit 31 cleared |
| other | - | 0x1f |

Then the VA-space id: map `group+0x150` keyed by the VA space pointer; absent -> alloc from heap `group+0x170`
(flag 2, grows up), insert `{id, refcount 1}`; present -> refcount + 1. KernelCtxShare fields: `+0xa8` pVAS, `+0xb0`
group, `+0xb8` subctxId, `+0xbc` vaSpaceId, `+0xc0` flags; heap block `+0x80` = the KernelCtxShare. On failure of
the HAL step the VEID is returned to the heap.

### Q4.4 `kctxshareInit_HAL` on GV100 (open question 3) [D]

Slot `KernelCtxShare+0x98`; `_nv005697rm` binds `_nv040058rm` for RM variant 2 (GV100) and the empty `_nv040056rm`
otherwise; destroy counterpart `+0xa0` = `_nv040053rm`. It is **not** a no-op:

| Step | Effect | Hardware |
|---|---|---|
| 1 | group slots `+0xc0(gpu, group, veid)` (previous zombie state), `+0xb8(gpu, group, veid, 0)`, `+0xb0(gpu, group, veid, 1)` (GV100: `_nv039862rm`, `_nv039876rm`, `_nv039880rm`) | none (per-group VEID masks) |
| 2 | if the TSG has a KernelGraphicsContext (`api+0x148`): `_nv033765rm(gpu, grctx, veid, vas)` adds a 0x60-byte per-VEID record to the GR context's map (0x40 if it exists) | none |
| 3a | `KernelFifo+0x44d` (1 on GV100) and the group has **no channels** (`group+0x130 == 0`, the workload's order): `_nv034590rm(gvas, group)` (records the group in the VA space's map); then only if the TSG's GR context exists, the group is not in legacy mode, the context state byte `+0x9c` is 0 and `_nv027682rm(gpu, fifo, group)` holds: Graphics slot `+0x1168(gpu, gr, grctx, kctxshare, 0, 1)` under the GR lock | none for a fresh TSG [I: `_nv027682rm` was not read] |
| 3b | group already has channels: the group is taken off the hardware (OBJFIFO+0x860 path for special groups, otherwise a disable/preempt bracket ending in OBJFIFO slot +0x648) and every channel's instance block gets the new subcontext entry | instance-block writes and a preempt; not reached by the workload |
| 4 | without subcontext support (`KernelFifo+0x44d == 0`): every existing share must use the same VA space, else 0x56 | n/a on GV100 |

## Q6. KernelChannelGroup constructor `_nv039884rm` and `kchangrpInit` `_nv039863rm` (answered 2026-11-20)

| Item | Finding | Evidence |
|---|---|---|
| engineType store | `_nv030692rm(params+0xc)`; `cmpb $0x0,0x44a(kfifo); je` skip; else `type-1 > 0x52` -> 0x1f, `mov %eax,0x134(group)`. Then in every case `type-2 <= 6` (GR1..GR7 without MIG) -> 0x1f. `KernelFifo+0x44a` is 0 on GV100 [E], so `group+0x134` stays 0 | **[A]** +0x7a4..+0x7cc |
| runlist recorded by kchangrpInit | `group+0x12c = _nv040293rm(gpu, kfifo, group+0x134)`. `_nv040293rm`: type in 1..0x53 -> its engine descriptor; **otherwise descriptor 0xd334df00 (GR0)**; then KernelFifo+0x1b8 (descriptor -> runlist). So with engineType 0 every TSG, copy groups included, starts on the **GR0 runlist** (0 on this board); the first engine object / the schedule corrects it | [D] both bodies |
| TSG id | `_nv040275rm(gpu, kfifo, 0)` (CHID manager), `_nv040225rm` -> `group+0x128` | Q4.2 |
| timeslice | KernelFifo slot +0x128 = `_nv040211rm` = **0x400 us** (`mov $0x400,%eax; ret`) -> `group+0x180`; `_nv040216rm(gpu, kfifo, group, 0x400, 1)` | [A] leaf; [D] call |
| heaps | `group+0x148` subcontext heap and `group+0x170` VA-space-id heap, both `_nv021627rm(heap, 0, maxSubctx, 0, 0)` with `maxSubctx` = KernelFifo slot +0x180(gpu, kfifo, group, 0); `group+0x191 = 0` (legacy mode), `group+0x138 = pVAS`, `group+0x140 = gfid` | [D] |
| fault method buffers | count = KernelFifo slot +0x190 = `_nv040337rm` = **2** (`mov $0x2,%eax; ret`); array `group+0x198`, 16 bytes per runqueue `{bar2Addr, memdesc}`. Alloc slot `group+0xc8` = `_nv039848rm`: size from GPU slot +0x488 `_nv030432rm` -> first OBJCE (`_nv018874rm`) slot +0x378 `_nv018898rm` = `ALIGN_UP((13*n + 2) * 0x87, 0x1000)`, n = OBJCE slot +0x320(); `_nv043694rm(&memdesc, gpu, size, 0, 1 (contiguous), addrSpace, attr)` with address space 1 (system memory) unless the instance-location override `GPU+0x5308 >> 28 & 3` says otherwise (`_nv043742rm(.., "fault method buffer", ..)`), tag 0x43, `_nv043691rm` (retry in address space 2 only when `GPU+0x980`), name "rm_ce_fault_method_buffer_surface", zero fill by `_nv044036rm`. Map slot `group+0xd8` = `_nv039866rm(gpu, group, rq)`, once per runqueue: MemoryManager slot +0x358 `_nv044111rm(gpu, mm, memdesc, 1, 1)`, then **KernelBus slot +0x1b0 `_nv039500rm`(gpu, kbus, memdesc, &bar2Addr, memdesc size, 0, gfid)** = the CPU-invisible BAR2 mapping. Skipped for gfid != 0 without `GPU+0x52f9`, and under the GSP flags | [A] the three leaves; [D] the two slot bodies; binding from `_nv005906rm` for chip selector 0x23 [D]. Transcript spacing 0x2041000 / 0x2049000 / 0x2051000 per group fits two 0x4000-byte buffers (n = 9) [I] |
| context-buffer pools | `_nv021730rm(gpu, heap, &group+0x1c8)` and `(.., &group+0x1d0)` unless the client is flagged internal (`RmClient+0x188 & 1`) | [A] calls at +0x336/+0x.. (relocation order); [D] condition |
| **pool reservation (open question 11)** | after the GPU lock is dropped: `cmpb $0,bReserve; je` skip; `_nv021734rm(gpu, group+0x1c8, list, count)`. `bReserve` is computed from `group+0x134`: 1..8 -> the GR buffer list (`_nv041011rm`, ten `_nv041017rm` entries); other types without GSP -> `_nv030550rm(gpu, type, &engine)`, which walks a 0x39-entry table whose type column has **no 0 entry** (read from `.rodata`) and returns 0x1f -> `bReserve = 0`. With `group+0x134 == 0` on GV100 **no reservation runs for any TSG**, compute or copy | [A] +0x440..+0x45c, +0x5db..+0x5fb, +0xa1d..+0xa37; table bytes read |
| KernelGraphicsContext child | without MIG always (with MIG only for GR types): `Alloc(hClient, hParent = the TSG, &api+0x148, class **0x90**, params NULL, size 0)` through the internal RM API slot +0x10 (`mov $0x90,%r8d` at +0x4fe). Its constructor was not read here; it needs KernelGraphics to exist ([S] `kgrctxConstruct`) | [A] constant; [D] call shape |
| zombie-subcontext state | `KernelFifo+0x44e` (1 on GV100): `(group+0xb8)(gpu, group, 0, 1)`, `(group+0xb0)(gpu, group, 0, 1)` | [A] test at +0x54f; [D] calls |
| lock | `_nv054100rm(gpu, 0, 0x80003)` at entry; `_nv054101rm(gpu, 0, 0)` before the reservation | [A] relocations |

## Q2 addendum. Per-runlist owner: membership, build, buffer choice, submit (2026-11-20, after the reboot)

Vtable resolution **[A]** (relocations of `.rodata+0x4da68c0`, thunk bodies): the manager holds the owner's
sub-object at `obj+8` (vptr `table+0x18`); each entry there is a thunk `mov -0x8(%rdi),%rax; lea -0x8(%rdi),%rdi;
jmp *N(%rax)` into the primary table. Used slots: `+0x50` add -> `_nv055533rm`; `+0x58` remove -> `_nv055534rm`;
`+0x68` build -> `_nv055575rm`; `+0x70` submit -> `_nv055536rm`; `+0x88` -> `_nv055557rm`; `+0xb8` -> `_nv055551rm`;
`+0x120` -> `_nv055532rm`. Bodies below are **[D]** except where an offset is quoted.

Owner fields: `+0x90` scheduler state S (`S+0x48` runlist id, `S+0x50` "submit length 0" byte, `S+0x51` TSG-header
byte, `S+0x54` mode, `S+0x78` channel/group database); `+0xc4` number of buffer records, `+0xe8` record array
(0x68 bytes each, `[0]` = record R); `+0xb4` index of the active record; `+0xa0` spinlock (used when `GPU+0x93b`).
Record R: `+0x48`/`+0x50` entry writers (channel / TSG header) — these are the "methods +0x48/+0x50" fifo.md
attributed to `OBJFIFO+0x858`; `+0x80[2]` the two buffer descriptors; `+0x490` index of the current buffer;
`+0x498` ordered ChID list; `+0x4f8` entry count of the current buffer; `+0x4fc` running count; `+0x500` dirty byte;
`+0x504/+0x508/+0x50c` first-entry bookkeeping; `+0x510` ordering mode.

| Operation | Behaviour |
|---|---|
| add `_nv055533rm(owner, gpu, fifo, kchannel)` | NULL -> 0x1f; no physical channel or group -> 0x40; collects ChID, TSG id, gfid, runqueue, instance address/target (`_nv040209rm`, `_nv043721rm(.,1,0)`, `_nv040815rm`) and USERD address/target (`kchannel+0x310[sd]`) into the database (`_nv015963rm`). Record chosen by mode (`S+0x54`; one record on GV100 [I]). If the ChID is not yet in `R+0x498`: ordered insert `_nv055453rm(S, list, chid, _nv015964rm)` and **`R+0x500 = 1`** |
| order (`_nv015964rm`, `_nv055453rm`) | key = (TSG id, or the ChID itself when the channel's TSG id is 0xffff), then ChID; ascending. New element greater than the last -> append; else inserted before the first greater element; equal -> 0x19. So entries are grouped by TSG in **ascending TSG id, channels ascending by ChID inside a TSG**, regardless of allocation or schedule order |
| remove `_nv055534rm` | no KernelChannel -> 0x21; database remove `_nv015968rm`; for every record whose bit is set in the channel's record mask: delete from the list, `R+0x500 = 1` |
| build `_nv055575rm(owner, gpu, fifo, bForce, arg)` -> `_nv015979rm(S, gpu, fifo, R, arg)` per record | `bForce` sets `R+0x500` first. Not dirty -> nothing. Mode `R+0x510 == 1`: the list is re-ordered into a temporary list by interleave level 2, 1, 0 (`_nv015965rm`); mode 2 with `KernelFifo+0x452`: `_nv055452rm`; otherwise the sorted list is used as is. **Target buffer = the other one**: `new = (R+0x490 == 0) ? 1 : 0`, descriptor `R+0x80[new]` [A: `mov 0x490(%r15),%esi` ... `mov 0x80(%r15,%rax,8),%rax` at +0x.. 53e96a/53e980]; mapped with `_nv043739rm` (BAR2). Walk: when the TSG changes and `S+0x51`: count the consecutive channels of that TSG (capped by the group record's byte `+0x14`), bounds check against the buffer size (0x40), TSG header writer `R+0x50(gpu, R, ptr, tsgid, count, timeslice, groupRecord+8)`; then channel writer `R+0x48(gpu, R, ptr, chid, ...)`; `ptr` advances by the entry size (KernelFifo slot +0x1f8). At the end, also on error: **`R+0x490 = new`** [A: `mov %eax,0x490(%r15)` at 53ed3d], `R+0x4f8 = R+0x4fc`, `R+0x504 = R+0x508`, unmap |
| submit `_nv055536rm(owner, gpu, fifo, timeout)` -> `_nv015973rm(S, gpu, fifo, R, timeout)` | only for the record whose index equals `owner+0xb4`; every record's dirty byte is cleared afterwards. `_nv015973rm`: not dirty -> 0; entry count must fit (`_nv040234rm`); buffer = `R+0x80[R+0x490]` (the one just built; NULL -> 0x40); `fifo slot +0x3b0` (`_nv028192rm`)(gpu, fifo, timeout, runlist `S+0x48`, memdesc, .., length = `S+0x50 ? 0 : R+0x4f8`, 0, 0); success clears `R+0x500` |

Consequences: (1) every change of membership rebuilds the **whole** list into the alternate buffer and submits it
with one `0x2270/0x2274` pair; the two buffers strictly alternate per rebuild (matches fifo.md 3.4 [T]). (2) A
flush without a membership change does nothing, unless forced (`_nv028182rm`: build with `bForce = 1`, then
submit; used by the timeslice path, Q5). (3) The TLB invalidate seen before the entry writes is the BAR2 map of
the target buffer in `_nv015979rm` [I].

Not read: the two entry-writer bodies (word layout is in fifo.md 3.4 [T]), `_nv015963rm`, `_nv055557rm`,
`_nv055551rm`.

## Q5. Control bodies (2026-11-20). All [D] unless marked

| Control | Handler | Findings |
|---|---|---|
| 0xa06c0105 PREEMPT | `_nv039895rm` (direct physical body, no internal control) | (1) `bWait && bManualTimeout && timeoutUs > 1000000` (`cmp $0xf4240` [A]) -> **0x1f**; (2) group NULL -> 0x31; (3) special group (`_nv039864rm`): `_nv021457rm`/`_nv021443rm` on `OBJFIFO+0x860`; (4) class descriptor lookup `_nv030461rm` (failure status; NULL -> 0x31); (5) if `bWait` and `OBJFIFO+0x7ca` (1 on GV100 [E]): slot +0x650 `_nv027698rm` = **disable every channel of the group** (`0x800004 |= 0x800` each); (6) per GPU: KernelFifo+0x278 `_nv040364rm` (W `0x2634 = 0x01000000 | tsgid`); if `bWait`: timeout = `timeoutUs` when `bManualTimeout` else `*(OBJFIFO+0x810)`, wait slot +0x388 `_nv028339rm` (Q2.2; 0x65 on timeout); (7) if step 5 ran: slot +0x648 `_nv027702rm` = **re-enable every channel** (`_nv027689rm`, `0x800004 |= 0x400`) and group state bit. `bWait = 0`: trigger only, no disable, no wait. Lock string "kchangrpapiCtrlCmdPreempt_IMPL" |
| 0xa06c0103 SET_TIMESLICE | `_nv039899rm` -> internal 0xa06c0202 `_nv039893rm` | outer: group NULL -> 0x31; class descriptor NULL -> **0x56**; non-virtual: internal control through `GPU+0x4298`. Inner: under MIG (`_nv060460rm` non-NULL and neither mode word == 1) a value above the current one is clamped down and written back to the params; then `_nv040216rm(gpu, kfifo, group, us, 0)`: `us <` KernelFifo slot +0x130 -> 0x56 — on GV100 that slot is `_nv040408rm` = `xor eax,eax; ret` [A], so **the minimum is 0 and nothing is rejected**; `group+0x180 = us`; slot +0x110 `_nv040215rm` -> `_nv027706rm(gpu, fifo, group, us, 0)`: manager `_nv055521rm(mgr, runlist group+0x12c, tsgid group+0x128, us)` (database update), then, **if the group is in use** (`_nv039865rm(group, sd, 1)`), `_nv028182rm(gpu, fifo, runlist)` = owner build with force + submit. **Open question 6: yes, the runlist is rebuilt into the alternate buffer and resubmitted immediately when the TSG is scheduled; nothing is submitted for an unscheduled TSG.** The header word encoding for 0x800 us is in the TSG-header writer (not read; `fifo/timeslice.rs` [E]) |
| 0xa06c0106 GET_INFO | `_nv039888rm` | group NULL -> 0x31; `params[0] (u32) = group+0x128` (TSG id). Nothing else |
| 0xa06c0102 BIND | `_nv039887rm` | params NULL -> 0x1f; `type = _nv030692rm(params[0])`; engine lookup `_nv031277rm(gpu, type, &desc)`; `group+0x12c` = runlist of `desc` (KernelFifo+0x1b8 sel 0 -> 3); then for every channel in list order `_nv039913rm(kchannel, type, desc)`; first channel error is returned (lookup error takes precedence) |
| 0xa06f0104 BIND | `_nv039927rm` -> `_nv039913rm` | params NULL -> 0x1f; engine lookup; `_nv039913rm`: descriptors 0x95a6f500 and 0xcc4c3100 -> 0 without action; non-virtual: `_nv040414rm(gpu, kfifo, kchannel, desc)` per GPU |
| `kfifoRunlistSetIdByEngine` | `_nv040414rm` | slot +0x1c0, checks slots +0x140/+0x148 (engine valid for the channel's runqueue); the two software descriptors -> 0; runlist = KernelFifo+0x1b8(desc); `_nv040415rm` |
| `kfifoRunlistSetId` | `_nv040415rm(gpu, kfifo, kchannel, runlist)` | NULL -> 0x1f; **different runlist while `_nv040004rm(gpu, kchannel)` (already set) -> 0x40**; KernelFifo+0x1f0(runlist) false and the group is not RM-allocated -> 0x40; group: if `chanCount == 1` or `group+0x1c0 == 0` (bRunlistAssigned): `group+0x12c = runlist`, `group+0x1c0 = 1`; else `group+0x12c != runlist` -> **0x40**; `kchannel+0x270 = runlist`; `_nv040024rm(gpu, kchannel, 1)` |
| chandesConstruct | `_nv019323rm` | order: parent must be a KernelChannel (0x36, twice); `GPU slot +0x3a8()` true -> **0x03**; class descriptor: `_nv030461rm(gpu, externalClass)` or, when the class supplies an engine callback, that callback + `_nv030462rm`; failure -> **0x22**; a GR descriptor is mapped to `0xea3fa900 | inst` for the engine-object lookup (`_nv030522rm`, else `_nv040472rm`; NULL -> 0x22); stores `chandes+0x188 = kchannel`, `+0x190 = externalClass`, `+0x194 = engDesc`; per GPU `_nv040414rm(gpu, kfifo, kchannel, engDesc)` (status returned, e.g. 0x40); `_nv040018rm(kchannel, chandes)` (register child). With per-runlist CHRAM (`KernelFifo+0x448`, off on GV100) the channel's engine type is used instead |
| 0x906f0101 | `_nv039929rm` | `hObject == 0` -> 0x57; `hObject == hClient` -> 0x1f (log 0xcab); `_nv039983rm(gpu, kchannel, hObject, &classEngineID, &classID, &engDesc)`; `engineID = _nv030672rm(engDesc)`; MIG remap only with MIG |
| 0x80170d | `_nv022183rm` | `numChannels == 0` -> 0x1f; per handle `_nv000114rm`: found -> `kchannel+0x274`, **OR'ed with `runlist << 16` only when `GPU+0x4de3`**; not found -> 0xffffffff; writes to the (already copied-in) list at params+0x10; returns 0 |
| 0x20801210 | `_nv058205rm` -> internal **0x20800a08** (`*this+0x318` forwarder [A table: record at `.rodata+0x4dacbd0`, handler `_nv057949rm`]) | `_nv057949rm`: API+GPU lock else 0x2f; route by `hChannel`; Graphics slot +0xdf8 `_nv033514rm(gpu, gr, flags, client, hChannel, gfxp, cilp, 0)`. Body: resolves the handle (`_nv000103rm`) to the channel/context, runs `_nv033633rm` + `_nv041031rm` (FECS up, static data); `flags & 1` with `cilp > 2` -> 0x1f; `flags & 2` needs the 3D byte `gr+0x160c` and `gfxp <= 1` else 0x1f; `cilp == 2` needs slot +0x11d8 true else **0x3f**; stores per-context `+0x20` (gfxp) and `+0x24` (cilp). Then, **only if the context's MAIN buffer exists** (`_nv039860rm` non-NULL): `_nv027707rm` = group disable (slot +0x650), preempt trigger, wait (slot +0x388), then slot +0x10a0 `_nv031749rm` = kernel map of the main buffer (`_nv043739rm`) + slot +0xe08 header write + unmap, then `_nv027705rm` = group re-enable (slot +0x648). So: **a context-image write under a disable/preempt bracket when the buffer exists (the capture's case, after the schedule); CPU state only otherwise.** The header words written by slot +0xe08 and how a TSG handle resolves in `_nv000103rm` were not read |
| 0x20801218 | `_nv058163rm` | API lock + GPU lock (`_nv054098rm(gpu+0xc9c)`) else 0x2f; route; channel by handle; KernelGraphicsContext; count `_nv041111rm` = present global buffers (10 slots of `_nv041022rm(gpu, kgr, gfid)`) + 3; list `_nv041114rm`: `[0]` MAIN (engine-context memdesc, id 0), `[1]` PATCH (`unicast+0x18`, id 2; NULL -> 0x40), `[2]` PM (`unicast+0xa8`, id 1) **only if allocated**, then each non-NULL global buffer in index order 0..9 (external id via `_nv041117rm`). Per buffer `_nv041099rm`: `alignment = ALIGN_UP(memdesc+0x28, pageSize)` if `memdesc+0x28 != 0` else `pageSize` (`_nv043720rm(memdesc, AT_GPU)`), `size = memdesc+0x38`. `_nv041112rm` then **sorts descending by alignment** (bubble sort, swap when next > current). Sum: `prev = 0; for each: if (align != prev) total += align; total += ALIGN_UP(size, align); prev = align` |
| class 0x79 | `_nv026867rm` | order: `hParentClient == 0` -> own client; classes 0x78/0x7e with caller privilege < 2 -> **0x16**; source GPU lookup (`_nv013231rm`, `_nv056387rm`), own client ref (`_nv019541rm` status); `_nv026870rm` (eventInit: source must be a notifier); class 0x79 and privilege < 2: `_nv049852rm(hClient, data, &data)` (fd -> record; status returned; **`data` in the params is overwritten with the kernel pointer**), then `_nv053988rm(notifShare, client, hEvent, hSrc, notifyIndex, class, data, 1)`; on failure `_nv049600rm` releases the record. vGPU/GSP branches not followed |
| 0x83de0309 | `_nv042297rm` | forwarder to internal **0x83de0405** (`*this+0x310`, 4 bytes); the physical handler was not read |
| class 0x83de | `_nv042280rm` | call order only: params NULL 0x1f; app client lookup; `hClass3dObject` in the app client else 0x36; security check (0x1b) or token match; cast to KernelGraphicsObject else 0x31; subdevice lookup; `_nv041139rm` (register with the GR context, false -> 0x1a); internal client/handles (`_nv056383rm`) for the physical session. Not read further |

### 0xea7000 decomposition (requested)

Rule above is [D]. Known terms (hardware values supplied by the caller, 4 KiB pages): MAIN `ALIGN_UP(0x111800)
= 0x112000`, PATCH `0x5000`, PM `ALIGN_UP(0xb300) = 0xc000`, PAGEPOOL `0x20000`, BUNDLE_CB `0x3000` (graphics.md
[T]) and one 4 KiB alignment term `0x1000`: together `0x147000`. Remainder `0xea7000 - 0x147000 = 0xd60000` must be
ATTRIBUTE_CB + PRIV_ACCESS_MAP + UNRESTRICTED_PRIV_ACCESS_MAP plus any further alignment-change terms. With every
buffer at 4 KiB the two access maps would not be page multiples (for either 0x942c80 or 0x982c00), so at least
one buffer has a larger alignment. One candidate that closes exactly: ATTRIBUTE_CB size 0x942c80 with a 64 KiB
alignment (`0x950000` + alignment term `0x10000`) and two access maps of `0x200000` each:
`0x10000 + 0x950000 + 0x1000 + 0x112000 + 0x5000 + 0xc000 + 0x3000 + 0x20000 + 2 * 0x200000 = 0xea7000`. This is
**[I]**: the attribute-CB alignment and the access-map size were not read. To settle: the static-info producer
of the context-buffer `size`/`alignment` table (graphics.md open question 1), or the four retained-resource
sizes of control 0x20801219 in the oracle.
