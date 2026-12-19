//! RM events from the engines' non-stall interrupts, for GA10x GPUs.
//!
//! libcuda waits for GPU work on RM events: an OS-event file it registered for a subdevice notifier (GR0, a copy
//! engine) gets a dataless event when the engine's non-stall interrupt fires (NVIDIA: `kgraphicsServiceNotification
//! Interrupt`, `kceNonstallIntrService` -> `engineNonStallIntrNotify` -> `nv_post_event`). Without it, blocking-sync
//! waits end only at libcuda's 100 ms fallback.
//!
//! GA10x: NVIDIA's kernel side clears the engine's LEAF bit (`intrClearLeafVector`:
//! `NV_VIRTUAL_FUNCTION_PRIV_CPU_INTR_LEAF(v / 32)` = bit v % 32, write 1 to clear), re-arms the top level
//! (`intrRetriggerTopLevel`: the subtree's TOP_EN cleared and set again, so whatever is still pending re-asserts),
//! and on Turing–Ada single-MSI writes `NV_PCFG + NV_XVE_CYA_2` (`0x0008_8704 = 0`, `kbifRearmMSI_GM107` /
//! `unix_intr.c:586-596`) to release the XVE MSI latch. The handler uses up to eight MSI-X vectors, falling back
//! to MSI and then INTx. The GR0 / CE non-stall vectors come from GSP-RM's kernel interrupt table.
//!
//! The top halves only read and clear interrupt registers; the posting runs in the IRQ thread, where it tries the
//! RM API node's lock (rmapi_node.c `nv_rs_rmapi_engine_events`) and never waits for it. A try that finds the lock
//! held leaves the slots pending and has the lock's next release queue a deferred work item that posts them
//! ([`retry`], rmapi_node.c `nv_rs_rmapi_engine_events_on_unlock`), so a busy node delays them only until it frees.
//! When the node stays busy past the thread's tries, the same work item (rmapi_node.c
//! `nv_rs_rmapi_engine_events_later`) posts what is still pending once the lock is free, so delivery never waits for
//! another interrupt.
#[cfg_attr(any(test, feature = "host"), allow(unused_imports))]
use core::ffi::{c_ulong, c_void};
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering};

use crate::ga10x::Ga10xGpu;
use crate::ga10x_gsp::{self, EINVAL, ENODEV};
use crate::irq::{IrqCallbacks, INTX, MSI, MSIX, NONE};
use nv_rs_core::gpu::chip_arch::{
    execute_ga10x_top, BootId, Ga10xTopBus, Ga10xTopConfig, GspSingleMsiPolicy, Leaf0Masks,
    PDISP_HEAD_TIMING_EN_BASE,
};
use nv_rs_core::gpu::display::display_channels::DispIrqEventKind;
use nv_rs_core::gpu::ga10x_gsp as fw;

unsafe extern "C" {
    fn nv_rs_irq_prepare(
        pci: *mut c_void,
        allowed: u32,
        max_vectors: u32,
        ops: *const IrqCallbacks,
        ctx: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn nv_rs_irq_arm(irq: *mut c_void) -> i32;
    fn nv_rs_irq_close(irq: *mut c_void) -> i32;
    fn nv_rs_irq_close_lost(irq: *mut c_void) -> i32;
    fn nv_rs_irq_mode(irq: *const c_void) -> u32;
    fn nv_rs_pci_read32_irq(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_write32_irq(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_rmapi_engine_events(gpu: u32, mask: u32) -> i32;
    fn nv_rs_rmapi_engine_events_later();
    fn nv_rs_rmapi_engine_events_on_unlock();
    fn nv_rs_ga10x_events_enabled() -> bool;
    #[cfg(not(any(test, feature = "host")))]
    fn nv_rs_kcb_lock_acquire() -> c_ulong;
    #[cfg(not(any(test, feature = "host")))]
    fn nv_rs_kcb_lock_release(flags: c_ulong);
}

#[inline]
pub(crate) fn spin_then_sleep_pause(spins: &mut u32) {
    if *spins < 64 {
        *spins += 1;
        core::hint::spin_loop();
    } else {
        #[cfg(not(any(test, feature = "host", nv_rs_edu_guest)))]
        crate::ga10x_gsp::sleep_us(20);
        #[cfg(any(test, feature = "host", nv_rs_edu_guest))]
        core::hint::spin_loop();
    }
}

#[cfg(not(nv_rs_edu_guest))]
pub(crate) fn fast_post_nonstall(gpu: u32, mask: u32) -> u32 {
    unsafe extern "C" {
        fn nv_rs_rmapi_fast_post_nonstall(gpu: u32, mask: u32) -> u32;
    }
    unsafe { nv_rs_rmapi_fast_post_nonstall(gpu, mask) }
}

#[cfg(nv_rs_edu_guest)]
pub(crate) fn fast_post_nonstall(_gpu: u32, mask: u32) -> u32 {
    mask
}

/// Event slots (fit in `u32` pending bitmask; REA-verified against 580.196.07 `nv-kernel.o_binary`
/// `gkflcnServiceNotificationInterrupt_IMPL` `0x1be430`, `ksec2ServiceNotificationInterrupt_IMPL` `0x2bd2d0`,
/// and `eventGetEngineTypeFromSubNotifyIndex` `0x329820`):
/// - `0` = GR0 (`MC_ENGINE_IDX_GR0` `0x54` / `NV2080_NOTIFIERS_GR0` `0x0c`)
/// - `1..=10` = CE0..9 (`MC_ENGINE_IDX_CE0..9` `0x0f..=0x18` / `NV2080_NOTIFIERS_CE0..9` `0x17..=0x20`)
/// - `11` = GSP stall (`MC_ENGINE_IDX_GSP` `0x32`, MSGQ async events)
/// - `12` = Display stall (`MC_ENGINE_IDX_DISP` `0x02` / `DISP_LOW` `0xb1` on R580, head VBLANK timing)
/// - `13..=20` = NVDEC0..7 (`MC_ENGINE_IDX_NVDEC0..7` `0x41..=0x48` / `NV2080_NOTIFIERS_NVDEC0..7` `0x0e..=0x15`)
/// - `21..=24` = NVENC0..3 (`MC_ENGINE_IDX_MSENC0..3` `0x26..=0x29` / `NV2080_NOTIFIERS_MSENC0..2` `0x26..=0x28`, `MSENC3` `0xb7`)
/// - `25` = NVJPG0 (`MC_ENGINE_IDX_NVJPG0` `0x33` / `NV2080_NOTIFIERS_NVJPG0` `0x7e`)
/// - `26` = OFA0 (`MC_ENGINE_IDX_OFA0` `0x51` / `NV2080_NOTIFIERS_OFA0` `0x99`)
/// - `27` = SEC2 (`MC_ENGINE_IDX_SEC2` `0x2f` / `NV2080_NOTIFIERS_SEC2` `0x73`)
/// - `28` = FIFO/HOST (`MC_ENGINE_IDX_FIFO` `0x04` / `NV2080_NOTIFIERS_FIFO_EVENT_MTHD` `0x23`)
pub(crate) const SLOTS: usize = 29;
pub(crate) const SLOT_GSP: usize = 11;
pub(crate) const SLOT_DISP: usize = 12;
const SLOT_NVDEC0: usize = 13;
const SLOT_NVENC0: usize = 21;
const SLOT_NVJPG0: usize = 25;
const SLOT_OFA0: usize = 26;
const SLOT_SEC2: usize = 27;
const SLOT_FIFO: usize = 28;

/// Snapshot of deferred modeset IRQ work (vblank heads + hotplug masks) for one GPU,
/// collected under `nv_rs_rmapi_lock` and dispatched outside it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct PendingModeset {
    pub gpu_id: u32,
    pub vblank_heads: u32,
    pub plug_mask: u32,
    pub unplug_mask: u32,
}

/// Deferred `NV01_EVENT_KERNEL_CALLBACK` (`0x78`) / `EX` (`0x7e`) invocation decoded from
/// GSP `EVENT_POST_EVENT` (`0x1003`) or GA10x display `AWAKEN`/`WIN_SEM`/`RG_SEM` interrupts
/// under `nv_rs_rmapi_lock` and invoked after lock release.
#[derive(Clone, Copy, Default)]
pub(crate) struct PendingKernelCb {
    pub gpu: u32,
    pub client: u32,
    pub class: u32,
    pub h_event: u32,
    pub data: u32,
    pub status: u32,
    pub callback_fn: u64,
    pub callback_arg: u64,
    pub ev_data: [u32; 2],
    pub ev_data_words: u8,
}

const KERNEL_CB_RING: usize = 512;
const SEMSURF_CB_RING: usize = 1024;

fn rd(pci: *mut c_void, a: u32) -> u32 {
    let mut v = u32::MAX;
    unsafe { nv_rs_pci_read32_irq(pci, u64::from(a), &mut v) };
    v
}

fn wr(pci: *mut c_void, a: u32, v: u32) {
    unsafe { nv_rs_pci_write32_irq(pci, u64::from(a), v) };
}

/// Posts the event slots in `pending` of GPU `gpu` from the IRQ thread: the RM API node's lock is only tried, about
/// every 50-100 us while `on`, for up to about 200 ms; slots not posted stay pending, and the deferred retry
/// ([`retry`]) is scheduled for them. Each failed try also asks the lock's next release to queue that retry at once
/// (rmapi_node.c `nv_rs_rmapi_engine_events_on_unlock`), so the slots are usually posted as soon as the holder lets
/// go rather than at the next try. `on_before_sleep` runs before each sleep between tries.
fn post_with_hook(
    gpu: u32,
    pending: &AtomicU32,
    on: &AtomicBool,
    posts: &AtomicU64,
    busy: &AtomicU64,
    on_before_sleep: impl FnMut(),
) {
    post_pending(&mut IrqThreadPost { gpu }, pending, on, posts, busy, on_before_sleep);
}

/// What [`post_pending`] does at each step, split out so host tests can model the lock holder.
trait PostOps {
    /// Posts `slots` if the RM API node's lock is free (it is only tried); false while it is held.
    fn try_post(&mut self, slots: u32) -> bool;
    /// The lock was held and the slots are back in `pending`: the lock's next release queues the deferred retry.
    fn post_on_unlock(&mut self);
    /// Waits before the next try.
    fn pause(&mut self);
    /// Out of tries: the deferred retry posts what is still pending.
    fn defer(&mut self);
}

struct IrqThreadPost {
    gpu: u32,
}

impl PostOps for IrqThreadPost {
    fn try_post(&mut self, slots: u32) -> bool {
        let gpu = self.gpu;
        // Pump lock-decoupled `0x00da` SemaphoreSurface waiters immediately BEFORE trying
        // `nv_rs_rmapi_lock` so GPU-signaled fences fire in <20 us even during RM lock storms.
        crate::gsp_route::pump_fast_semsurf_waiters(gpu);
        // SAFETY: a C function taking two integers; it only tries `nv_rs_rmapi_lock` and returns -EBUSY when held.
        unsafe { nv_rs_rmapi_engine_events(gpu, slots) >= 0 }
    }

    fn post_on_unlock(&mut self) {
        // SAFETY: a C function without arguments; it sets an atomic flag and may queue a delayed work item, both
        // allowed in the IRQ thread.
        unsafe { nv_rs_rmapi_engine_events_on_unlock() };
    }

    fn pause(&mut self) {
        ga10x_gsp::sleep_us(75);
    }

    fn defer(&mut self) {
        // SAFETY: a C function without arguments that only schedules a delayed work item.
        unsafe { nv_rs_rmapi_engine_events_later() };
    }
}

/// The loop of [`post_with_hook`]. Slots a failed try took from `pending` are put back before
/// [`PostOps::post_on_unlock`], so the retry that release queues finds them; whichever side (this loop or that retry)
/// swaps them out of `pending` first posts them, and the other finds nothing, so each slot is posted once.
fn post_pending(
    ops: &mut impl PostOps,
    pending: &AtomicU32,
    on: &AtomicBool,
    posts: &AtomicU64,
    busy: &AtomicU64,
    mut on_before_sleep: impl FnMut(),
) {
    let mut tries = 0u32;
    loop {
        let p = pending.swap(0, Ordering::AcqRel);
        if p == 0 {
            return;
        }
        if ops.try_post(p) {
            posts.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        pending.fetch_or(p, Ordering::AcqRel);
        ops.post_on_unlock();
        busy.fetch_add(1, Ordering::Relaxed);
        tries += 1;
        if !on.load(Ordering::Acquire) {
            return;
        }
        // Service lock-free VBLANK/modeset events before sleeping so display flip completions
        // are never starved behind `-EBUSY` RM-lock retries.
        on_before_sleep();
        if tries > 2000 {
            ops.defer();
            return;
        }
        ops.pause();
    }
}

/// Runs the GA10x IRQ thread body in strict VBLANK-first order: lock-free modeset VBLANK/hotplug
/// dispatch runs BEFORE RM-lock-acquiring `post()` work (and again on `-EBUSY` retries and after
/// `post()` returns so GSP-decoded hotplug/KCB events are delivered immediately).
#[inline]
fn run_ga10x_thread_dispatch(
    mut dispatch_modeset: impl FnMut(),
    mut post_events: impl FnMut(&mut dyn FnMut()),
) {
    dispatch_modeset();
    post_events(&mut dispatch_modeset);
    dispatch_modeset();
}

// ---- GA10x ----

/// A GA10x GPU's events. Valid all-zero.
pub(crate) struct Events {
    pci: *mut c_void,
    irq: AtomicPtr<c_void>,
    /// Interrupt vector of each slot (non-stall for 0..11, stall for GSP/DISP), `u32::MAX` = none.
    vec: [u32; SLOTS],
    leaf: [u32; SLOTS],
    nleaf: usize,
    /// TOP_EN bits of the subtrees holding our leaves.
    top: u32,
    /// Precomputed leaf-0 (`INTR_LEAF(0)`) masks for the hardirq fast path.
    leaf0: Leaf0Masks,
    /// Architecture-gated single-MSI XVE rearm (`0x0008_8704 = 0`) and GA100+ GSP retrigger policy.
    msi_policy: GspSingleMsiPolicy,
    gpu: AtomicU32,
    on: AtomicBool,
    armed: AtomicBool,
    pending: AtomicU32,
    /// Bit `head` (0..4) set in hard IRQ when `NV_PDISP_FE_RM_INTR_STAT_HEAD_TIMING(head)` VBLANK fires.
    vblank_pending: AtomicU32,
    /// Bit `i` (0..32) set in hard IRQ from `NV_PDISP_FE_EVT_STAT_AWAKEN_WIN` (`0x611858`).
    awaken_win_pending: AtomicU32,
    /// Bit 0 set in hard IRQ from `NV_PDISP_FE_EVT_STAT_AWAKEN_OTHER` (`0x61185c`, Core channel).
    awaken_core_pending: AtomicU32,
    /// Bitmask set in hard IRQ from `NV_PDISP_FE_EVT_STAT_WIN_SEM` (`0x611868`).
    win_sem_pending: AtomicU32,
    /// Per-head RG_SEM[0..5] bitmask set in hard IRQ from `0x611c00 + 4*head` bits 16..21.
    rg_sem_pending: [AtomicU32; 4],
    /// Hotplug/unplug displayId masks queued from GSP `EVENT_POST_EVENT` (`0x1003`) under `nv_rs_rmapi_lock`.
    hotplug_plug_pending: AtomicU32,
    hotplug_unplug_pending: AtomicU32,
    /// Serialized ring of deferred `0x78`/`0x7e` kernel event callbacks (producer: `nv_rs_gpu_events`
    /// under `nv_rs_rmapi_lock`; consumer: `ga10x_thread` / deferred retry outside all RM locks).
    kcb: KcbQueue<KERNEL_CB_RING>,
    irqs: AtomicU64,
    seen: [AtomicU64; SLOTS],
    posts: AtomicU64,
    busy: AtomicU64,
    /// Consecutive level-triggered stall fires without hardware source ack; masks slot at 8 to prevent IRQ storms.
    unhandled_gsp: AtomicU32,
    unhandled_disp: AtomicU32,
}

const INTR: u32 = 0xb8_0000;
/// `DEVICE_BASE(NV_PCFG) + NV_XVE_CYA_2` (`0x88000 + 0x704 = 0x0008_8704`).
/// Single-MSI EOI/rearm register on Maxwell–Ada (`ogkm-580.178.04` `kernel_bif_gm107.c:136-151`,
/// `g_kernel_bif_nvoc.c:261-271, 597-599`, `unix_intr.c:586-596`).
const MSI_REARM: u32 = 0x0008_8704;
/// `NV_PGSP_FALCON_IRQSCLR` (`0x110004`), `IRQSTAT` (`0x110008`). TU102 has no GSP `INTR_RETRIGGER`
/// (`ogkm-580.178.04` `g_kernel_falcon_nvoc.c:645-649`: no-op stub `kflcnIntrRetrigger_b3696a` on `TU102..TU117`).
const GSP_IRQSCLR: u32 = 0x11_0004;
const GSP_IRQSTAT: u32 = 0x11_0008;
/// NVDisplay low-latency interrupt registers (verified in `ogkm-620.85.02`
/// `v03_00`/`v04_01`/`v05_01`/`v05_02` `dev_disp.h` and `kern_disp*.c`/`kernel_head*.c`):
/// - `0x611800 + 4*head`: `NV_PDISP_FE_EVT_STAT_HEAD_TIMING(head)` (W1C clear; `kheadResetPendingLastData_v03_00`,
///   `kheadResetRgLineIntrMask_v03_00`, `kheadHandleRgSemIntr_v04_01`).
/// - `0x611858`: `NV_PDISP_FE_EVT_STAT_AWAKEN_WIN` (read + W1C; `kdispReadAwakenChannelNumMask_v03_00`).
/// - `0x61185c`: `NV_PDISP_FE_EVT_STAT_AWAKEN_OTHER` bit 0 = Core (read + W1C; `_kdispHandleAwakenChnMask`).
/// - `0x611868`: `NV_PDISP_FE_EVT_STAT_SEM_WIN` (read + W1C; `kdispHandleWinSemEvt_v04_01`).
/// - `0x611a00`: `NV_PDISP_FE_EVT_DISPATCH` bit 26 (`0x0400_0000`) = `SEM_WIN` pending.
/// - `0x611c00 + 4*head`: `NV_PDISP_FE_RM_INTR_STAT_HEAD_TIMING(head)` (read-only masked status;
///   bit 1 = `LAST_DATA` VBLANK, bit 2 = `RG_VBLANK`, bits 5..6 = `RG_LINE_A/B`, bits 16..21 = `RG_SEM[0..5]`).
/// - `0x611c30`: `NV_PDISP_FE_RM_INTR_STAT_CTRL_DISP` (bit 8 = `AWAKEN`, bit 9 = `WIN_SEM`).
/// - `0x611d80 + 4*head`: `NV_PDISP_FE_RM_INTR_EN_HEAD_TIMING(head)` (`v04_00`,
///   `kheadWriteVblankIntrEnable_KERNEL_v04_00`).
const PDISP_HEAD_TIMING_EVT_STAT_BASE: u32 = 0x61_1800;
const PDISP_EVT_STAT_AWAKEN_WIN: u32 = 0x61_1858;
const PDISP_EVT_STAT_AWAKEN_OTHER: u32 = 0x61_185c;
const PDISP_EVT_STAT_WIN_SEM: u32 = 0x61_1868;
const PDISP_EVT_EN_OTHER: u32 = 0x61_1a00;
const PDISP_EVT_EN_OTHER_WIN_SEM_BIT: u32 = 0x0400_0000;
const PDISP_HEAD_TIMING_STAT_BASE: u32 = 0x61_1c00;
const PDISP_EVT_DISPATCH: u32 = 0x61_1c30;
const PDISP_EVT_DISPATCH_AWAKEN_BIT: u32 = 1 << 8;
const PDISP_EVT_DISPATCH_WIN_SEM_BIT: u32 = 1 << 9;
const PDISP_HEAD_TIMING_VBLANK_BIT: u32 = 0x2;
const PDISP_HEAD_TIMING_RG_VBLANK_BIT: u32 = 0x4;
const PDISP_HEAD_TIMING_RG_LINE_MASK: u32 = 0x60;
const PDISP_HEAD_TIMING_RG_SEM_MASK: u32 = 0x003f_0000;
const MAX_DISP_HEADS: u32 = 4;

impl Events {
    fn leaf_bits(&self, leaf: u32) -> u32 {
        let mut en = 0u32;
        for &v in self.vec.iter() {
            if v != u32::MAX && v / 32 == leaf {
                en |= 1 << (v % 32);
            }
        }
        en
    }

    fn mask_slot(&self, slot: usize) {
        let v = self.vec[slot];
        if v != u32::MAX {
            wr(self.pci, INTR + 0x1400 + 4 * (v / 32), 1 << (v % 32));
        }
    }

    fn unmask_slot(&self, slot: usize) {
        let v = self.vec[slot];
        if v != u32::MAX {
            wr(self.pci, INTR + 0x1000 + 4 * (v / 32), 1 << (v % 32));
            wr(self.pci, INTR + 0x1200 + 4 * (v / 32), 1 << (v % 32));
        }
    }

    /// Recomputes unique `leaf[..nleaf]`, `top` subtree mask, and `leaf0` fast-path masks from `vec`.
    fn recompute_leaves(&mut self) {
        self.nleaf = 0;
        for &v in self.vec.iter() {
            if v == u32::MAX {
                continue;
            }
            if !self.leaf[..self.nleaf].contains(&(v / 32)) {
                self.leaf[self.nleaf] = v / 32;
                self.nleaf += 1;
            }
        }
        self.top = 0;
        for &leaf in self.leaf[..self.nleaf].iter() {
            self.top |= 1 << (leaf / 2);
        }
        self.leaf0 = Leaf0Masks::from_vecs(&self.vec, SLOT_GSP, SLOT_DISP);
    }

    /// Queues display hotplug/unplug masks decoded from GSP `EVENT_POST_EVENT` (`0x1003`)
    /// so they are dispatched outside `nv_rs_rmapi_lock`.
    pub(crate) fn queue_hotplug(&self, plug_mask: u32, unplug_mask: u32) {
        if plug_mask != 0 {
            self.hotplug_plug_pending
                .fetch_or(plug_mask, Ordering::AcqRel);
        }
        if unplug_mask != 0 {
            self.hotplug_unplug_pending
                .fetch_or(unplug_mask, Ordering::AcqRel);
        }
    }

    /// Atomically steals pending modeset IRQ state for this GPU.
    pub(crate) fn take_pending_modeset(&self) -> PendingModeset {
        PendingModeset {
            gpu_id: self.gpu.load(Ordering::Relaxed),
            vblank_heads: self.vblank_pending.swap(0, Ordering::AcqRel),
            plug_mask: self.hotplug_plug_pending.swap(0, Ordering::AcqRel),
            unplug_mask: self.hotplug_unplug_pending.swap(0, Ordering::AcqRel),
        }
    }

    pub(crate) fn take_awaken_win(&self) -> u32 {
        self.awaken_win_pending.swap(0, Ordering::AcqRel)
    }

    pub(crate) fn requeue_awaken_win(&self, bits: u32) {
        if bits != 0 {
            self.awaken_win_pending.fetch_or(bits, Ordering::AcqRel);
        }
    }

    pub(crate) fn take_awaken_core(&self) -> u32 {
        self.awaken_core_pending.swap(0, Ordering::AcqRel)
    }

    pub(crate) fn requeue_awaken_core(&self, bits: u32) {
        if bits != 0 {
            self.awaken_core_pending.fetch_or(bits, Ordering::AcqRel);
        }
    }

    pub(crate) fn take_win_sem(&self) -> u32 {
        self.win_sem_pending.swap(0, Ordering::AcqRel)
    }

    pub(crate) fn requeue_win_sem(&self, bits: u32) {
        if bits != 0 {
            self.win_sem_pending.fetch_or(bits, Ordering::AcqRel);
        }
    }

    pub(crate) fn take_rg_sem(&self, head: usize) -> u32 {
        if head < self.rg_sem_pending.len() {
            self.rg_sem_pending[head].swap(0, Ordering::AcqRel)
        } else {
            0
        }
    }

    pub(crate) fn requeue_rg_sem(&self, head: usize, bits: u32) {
        if head < self.rg_sem_pending.len() && bits != 0 {
            self.rg_sem_pending[head].fetch_or(bits, Ordering::AcqRel);
        }
    }

    pub(crate) fn requeue_pending(&self, mask: u32) {
        if mask != 0 {
            self.pending.fetch_or(mask, Ordering::AcqRel);
        }
    }
}

/// Serialized ring of deferred `0x78`/`0x7e` kernel callbacks.
///
/// Reused both per-GPU inside [`Events`] (for GSP hardware event callbacks) and in the
/// GPU-independent [`SEMSURF_KCB`] queue (for host-side `0x00da` semaphore surface waiters across
/// all GPUs, and immune to per-GPU teardown drops).
pub(crate) struct KcbQueue<const N: usize> {
    ring: [core::cell::UnsafeCell<PendingKernelCb>; N],
    head: AtomicU32,
    tail: AtomicU32,
    reserved: AtomicU32,
    #[cfg(any(test, feature = "host"))]
    lock: AtomicBool,
    draining: AtomicBool,
    stopped: AtomicBool,
    exec_active: AtomicBool,
    exec_gpu: AtomicU32,
    exec_client: AtomicU32,
    exec_handle: AtomicU32,
}

unsafe impl<const N: usize> Sync for KcbQueue<N> {}

pub(crate) static SEMSURF_KCB: KcbQueue<SEMSURF_CB_RING> = KcbQueue::new();

struct KcbLockGuard<'a> {
    #[cfg(not(any(test, feature = "host")))]
    flags: c_ulong,
    #[cfg(any(test, feature = "host"))]
    lock: &'a AtomicBool,
    _marker: core::marker::PhantomData<&'a ()>,
}

impl Drop for KcbLockGuard<'_> {
    #[inline(always)]
    fn drop(&mut self) {
        #[cfg(not(any(test, feature = "host")))]
        unsafe {
            nv_rs_kcb_lock_release(self.flags);
        }
        #[cfg(any(test, feature = "host"))]
        self.lock.store(false, Ordering::Release);
    }
}

impl<const N: usize> KcbQueue<N> {
    pub(crate) const fn new() -> Self {
        Self {
            ring: [const {
                core::cell::UnsafeCell::new(PendingKernelCb {
                    gpu: 0,
                    client: 0,
                    class: 0,
                    h_event: 0,
                    data: 0,
                    status: 0,
                    callback_fn: 0,
                    callback_arg: 0,
                    ev_data: [0; 2],
                    ev_data_words: 0,
                })
            }; N],
            head: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            reserved: AtomicU32::new(0),
            #[cfg(any(test, feature = "host"))]
            lock: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            exec_active: AtomicBool::new(false),
            exec_gpu: AtomicU32::new(0),
            exec_client: AtomicU32::new(0),
            exec_handle: AtomicU32::new(0),
        }
    }

    #[inline(always)]
    fn lock_kcb(&self) -> KcbLockGuard<'_> {
        #[cfg(not(any(test, feature = "host")))]
        {
            let flags = unsafe { nv_rs_kcb_lock_acquire() };
            KcbLockGuard {
                flags,
                _marker: core::marker::PhantomData,
            }
        }
        #[cfg(any(test, feature = "host"))]
        {
            while self
                .lock
                .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
                .is_err()
            {
                core::hint::spin_loop();
            }
            KcbLockGuard {
                lock: &self.lock,
                _marker: core::marker::PhantomData,
            }
        }
    }

    /// Remaining unreserved free slots in the deferred `0x78`/`0x7e` kernel callback ring.
    pub(crate) fn free_slots(&self) -> usize {
        if self.stopped.load(Ordering::Acquire) {
            return 0;
        }
        let guard = self.lock_kcb();
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Relaxed);
        let used = tail.wrapping_sub(head) as usize;
        let reserved = self.reserved.load(Ordering::Relaxed) as usize;
        drop(guard);
        N.saturating_sub(used.saturating_add(reserved))
    }

    /// True once kernel-callback delivery has been stopped for GPU teardown.
    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Reserves one slot for an armed callback waiter while leaving at least `headroom`
    /// unreserved slots for RM-serialized producers. Guarantees that [`Self::queue_reserved`]
    /// can never fail on normal completion or GPU teardown, even across repeated slot reuses.
    pub(crate) fn try_reserve(&self, headroom: usize) -> bool {
        let _guard = self.lock_kcb();
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Relaxed);
        let used = tail.wrapping_sub(head) as usize;
        let reserved = self.reserved.load(Ordering::Relaxed) as usize;
        if used
            .saturating_add(reserved)
            .saturating_add(1)
            .saturating_add(headroom)
            > N
        {
            return false;
        }
        self.reserved.store((reserved + 1) as u32, Ordering::Relaxed);
        true
    }

    /// Releases a previously reserved slot when a waiter retires without queueing to this ring.
    pub(crate) fn release_reserve(&self) {
        let _guard = self.lock_kcb();
        let reserved = self.reserved.load(Ordering::Relaxed);
        if reserved > 0 {
            self.reserved.store(reserved - 1, Ordering::Relaxed);
        }
    }

    /// Consumes a previously reserved slot and queues `cb` atomically (`reserved -= 1`, `used += 1`),
    /// preserving `used + reserved <= N` so delivery cannot fail on a full ring.
    pub(crate) fn queue_reserved(&self, cb: PendingKernelCb) -> bool {
        let _guard = self.lock_kcb();
        let reserved = self.reserved.load(Ordering::Relaxed);
        if reserved > 0 {
            self.reserved.store(reserved - 1, Ordering::Relaxed);
        }
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Relaxed);
        if tail.wrapping_sub(head) as usize >= N {
            return false;
        }
        unsafe {
            *self.ring[(tail as usize) % N].get() = cb;
        }
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    /// Queues a `0x78`/`0x7e` kernel callback for post-lock delivery into unreserved capacity.
    pub(crate) fn queue(&self, cb: PendingKernelCb) -> bool {
        self.queue_with_reserve(cb, 0)
    }

    /// Queues `cb` into unreserved capacity while leaving at least `reserve` unreserved slots.
    pub(crate) fn queue_with_reserve(&self, cb: PendingKernelCb, reserve: usize) -> bool {
        let _guard = self.lock_kcb();
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Relaxed);
        let used = tail.wrapping_sub(head) as usize;
        let reserved = self.reserved.load(Ordering::Relaxed) as usize;
        if used.saturating_add(reserved).saturating_add(reserve) >= N {
            return false;
        }
        unsafe {
            *self.ring[(tail as usize) % N].get() = cb;
        }
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    /// Cancels all queued `0x78`/`0x7e` callbacks for `(client, h_event)` (or all callbacks for
    /// `client` when `h_event == 0`) and waits until any currently executing matching callback
    /// returns so the caller can safely free callback state.
    pub(crate) fn cancel(&self, client: u32, h_event: u32) {
        self.cancel_scoped(client, h_event, None);
    }

    /// Like [`Self::cancel`], but when `gpus` is `Some(authorized)` only cancels and synchronizes
    /// entries whose `gpu` is in `authorized`, preventing cross-owner cancellation on client-ID reuse.
    #[inline(never)]
    pub(crate) fn cancel_scoped(&self, client: u32, h_event: u32, gpus: Option<&[u32]>) {
        let gpu_matches = |gpu: u32| -> bool {
            match gpus {
                None => true,
                Some(list) => list.iter().any(|&g| g == gpu),
            }
        };
        let guard = self.lock_kcb();
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Relaxed);
        let mut idx = head;
        while idx != tail {
            let entry = unsafe { &mut *self.ring[(idx as usize) % N].get() };
            if entry.client == client
                && (h_event == 0 || entry.h_event == h_event)
                && gpu_matches(entry.gpu)
            {
                entry.callback_fn = 0;
            }
            idx = idx.wrapping_add(1);
        }
        let mut wait = self.exec_active.load(Ordering::Acquire)
            && self.exec_client.load(Ordering::Relaxed) == client
            && (h_event == 0 || self.exec_handle.load(Ordering::Relaxed) == h_event)
            && gpu_matches(self.exec_gpu.load(Ordering::Relaxed));
        drop(guard);
        let mut spins = 0u32;
        while wait {
            spin_then_sleep_pause(&mut spins);
            let guard = self.lock_kcb();
            wait = self.exec_active.load(Ordering::Acquire)
                && self.exec_client.load(Ordering::Relaxed) == client
                && (h_event == 0 || self.exec_handle.load(Ordering::Relaxed) == h_event)
                && gpu_matches(self.exec_gpu.load(Ordering::Relaxed));
            drop(guard);
        }
    }

    pub(crate) fn has_pending(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
            && self.head.load(Ordering::Acquire) != self.tail.load(Ordering::Acquire)
    }

    /// Invokes any queued `0x78`/`0x7e` kernel callbacks strictly outside RM locks.
    /// Matches `osEventNotificationWithInfo` (`0x10d130`) in 580.178.04 `nv-kernel.o_binary`.
    #[inline(never)]
    pub(crate) fn dispatch(&self) {
        loop {
            if self.stopped.load(Ordering::Acquire) {
                return;
            }
            if self.draining.swap(true, Ordering::AcqRel) {
                return;
            }
            loop {
                let guard = self.lock_kcb();
                if self.stopped.load(Ordering::Acquire) {
                    let tail = self.tail.load(Ordering::Relaxed);
                    self.head.store(tail, Ordering::Release);
                    drop(guard);
                    break;
                }
                let head = self.head.load(Ordering::Relaxed);
                let tail = self.tail.load(Ordering::Relaxed);
                if head == tail {
                    drop(guard);
                    break;
                }
                let cb = unsafe { *self.ring[(head as usize) % N].get() };
                self.head.store(head.wrapping_add(1), Ordering::Release);
                if cb.callback_fn == 0 {
                    drop(guard);
                    continue;
                }
                self.exec_gpu.store(cb.gpu, Ordering::Relaxed);
                self.exec_client.store(cb.client, Ordering::Relaxed);
                self.exec_handle.store(cb.h_event, Ordering::Relaxed);
                self.exec_active.store(true, Ordering::Release);
                drop(guard);
                unsafe {
                    if cb.class == nv_rs_core::rmapi::event::CLASS_KERNEL_CALLBACK {
                        let f: extern "C" fn(*mut c_void) =
                            core::mem::transmute(cb.callback_fn as usize);
                        f(cb.callback_arg as usize as *mut c_void);
                    } else if cb.class == nv_rs_core::rmapi::event::CLASS_KERNEL_CALLBACK_EX {
                        let f: extern "C" fn(*mut c_void, *mut c_void, u32, u32, u32) =
                            core::mem::transmute(cb.callback_fn as usize);
                        let mut ev_buf = cb.ev_data;
                        let ev_ptr = if cb.ev_data_words != 0 {
                            ev_buf.as_mut_ptr().cast::<c_void>()
                        } else {
                            core::ptr::null_mut()
                        };
                        f(
                            cb.callback_arg as usize as *mut c_void,
                            ev_ptr,
                            cb.h_event,
                            cb.data,
                            cb.status,
                        );
                    }
                }
                self.exec_active.store(false, Ordering::Release);
            }
            self.draining.store(false, Ordering::Release);
            // Re-check after releasing `draining` to eliminate the 2-CPU lost-wakeup race
            // when a producer queues into `ring` right before `draining` clears.
            if !self.has_pending() {
                return;
            }
        }
    }

    pub(crate) fn start(&self) {
        self.stopped.store(false, Ordering::Release);
    }

    pub(crate) fn stop_begin(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub(crate) fn stop_drain(&self) {
        let guard = self.lock_kcb();
        let tail = self.tail.load(Ordering::Relaxed);
        self.head.store(tail, Ordering::Release);
        self.reserved.store(0, Ordering::Relaxed);
        drop(guard);
        let mut spins = 0u32;
        while self.draining.load(Ordering::Acquire) || self.exec_active.load(Ordering::Acquire) {
            spin_then_sleep_pause(&mut spins);
        }
    }
}

impl Events {
    /// Remaining free slots in the deferred `0x78`/`0x7e` kernel callback ring.
    #[allow(dead_code)]
    pub(crate) fn kcb_free_slots(&self) -> usize {
        self.kcb.free_slots()
    }

    /// True once kernel-callback delivery has been stopped for GPU teardown.
    pub(crate) fn kcb_is_stopped(&self) -> bool {
        self.kcb.is_stopped()
    }

    #[cfg(test)]
    pub(crate) fn new_stopped_for_test() -> Self {
        let ev = GSP_EVENT_EMPTY.into_inner();
        ev.kcb.stop_begin();
        ev
    }

    /// Queues a `0x78`/`0x7e` kernel callback from GSP `EVENT_POST_EVENT` for post-lock delivery.
    pub(crate) fn queue_kernel_cb(&self, cb: PendingKernelCb) -> bool {
        self.kcb.queue(cb)
    }

    /// Cancels all queued `0x78`/`0x7e` callbacks for `(client, h_event)` (or all callbacks for
    /// `client` when `h_event == 0`) and waits until any currently executing matching callback
    /// returns so the caller can safely free callback state.
    pub(crate) fn cancel_kernel_cb(&self, client: u32, h_event: u32) {
        self.kcb.cancel(client, h_event);
    }

    pub(crate) fn has_pending_kcb(&self) -> bool {
        self.kcb.has_pending()
    }

    /// Invokes any queued `0x78`/`0x7e` kernel callbacks strictly outside RM locks.
    pub(crate) fn dispatch_kernel_cbs(&self) {
        self.kcb.dispatch();
    }

    /// Dispatches pending display and kernel callbacks from the IRQ thread.
    ///
    /// # Safety
    /// Caller MUST NOT hold `nv_rs_rmapi_lock` or `nv_rs_rm_api_lock` (strict lock order).
    #[inline(never)]
    pub(crate) fn dispatch_modeset_pending(&self) {
        let pending = self.take_pending_modeset();
        let gpu_id = pending.gpu_id;
        let retry = dispatch_modeset_masks(pending, |kind, head_or_dpy, unplug_mask| {
            crate::modeset_ffi::try_dispatch_irq(kind, gpu_id, head_or_dpy, unplug_mask)
        });
        if retry.vblank_heads != 0 || retry.plug_mask != 0 || retry.unplug_mask != 0 {
            self.vblank_pending.fetch_or(retry.vblank_heads, Ordering::AcqRel);
            self.queue_hotplug(retry.plug_mask, retry.unplug_mask);
            // The acknowledged IRQ may be the last one, so kick the RM event worker.
            unsafe { nv_rs_rmapi_engine_events_later() };
        }
        self.dispatch_kernel_cbs();
        if SEMSURF_KCB.has_pending() {
            SEMSURF_KCB.dispatch();
        }
    }
}

/// Returns the undelivered portion of the snapshot after the first busy event.
fn dispatch_modeset_masks(
    mut pm: PendingModeset,
    mut dispatch: impl FnMut(DispIrqEventKind, u32, u32) -> bool,
) -> PendingModeset {
    for head in 0..MAX_DISP_HEADS {
        let bit = 1 << head;
        if pm.vblank_heads & bit == 0 {
            continue;
        }
        if !dispatch(DispIrqEventKind::Vblank, head, 0) {
            return pm;
        }
        pm.vblank_heads &= !bit;
    }
    if (pm.plug_mask != 0 || pm.unplug_mask != 0)
        && dispatch(DispIrqEventKind::Hotplug, pm.plug_mask, pm.unplug_mask)
    {
        pm.plug_mask = 0;
        pm.unplug_mask = 0;
    }
    pm
}

/// Delivers a snapshot from the RM event worker, which has released the node mutex.
/// IRQ teardown joins the IRQ thread only, so the worker can wait on `rm_api`.
#[inline(never)]
pub(crate) fn dispatch_one_modeset(pm: PendingModeset) {
    dispatch_modeset_masks(pm, |kind, head_or_dpy, unplug_mask| {
        unsafe {
            crate::modeset_ffi::nv_rs_modeset_dispatch_irq(
                kind as u32,
                pm.gpu_id,
                head_or_dpy,
                unplug_mask,
            );
        }
        true
    });
    if let Some(g) = crate::ga10x::get(pm.gpu_id) {
        g.ev.dispatch_kernel_cbs();
    }
    if SEMSURF_KCB.has_pending() {
        SEMSURF_KCB.dispatch();
    }
}

struct EventsTopBus<'a> {
    e: &'a Events,
}

impl Ga10xTopBus for EventsTopBus<'_> {
    #[inline(always)]
    fn rd32(&mut self, addr: u32) -> u32 {
        rd(self.e.pci, addr)
    }

    #[inline(always)]
    fn wr32(&mut self, addr: u32, val: u32) {
        wr(self.e.pci, addr, val);
    }

    #[inline(always)]
    fn record_seen(&mut self, slot: usize) {
        self.e.seen[slot].fetch_add(1, Ordering::Relaxed);
    }

    #[inline(always)]
    fn fast_post_nonstall(&mut self, engine_slots: u32) -> u32 {
        let rem = fast_post_nonstall(self.e.gpu.load(Ordering::Acquire), engine_slots);
        if rem != engine_slots {
            self.e.posts.fetch_add(1, Ordering::Relaxed);
        }
        rem
    }

    #[inline(always)]
    fn queue_pending(&mut self, rm_slots: u32) {
        self.e.pending.fetch_or(rm_slots, Ordering::AcqRel);
    }

    #[inline(always)]
    fn service_fault(&mut self) -> u32 {
        NONE
    }

    #[inline(always)]
    fn ack_gsp(&mut self) {
        // Acknowledge GSP Falcon SWGEN0/HALT stall interrupt (`kgspService_TU102`;
        // `kflcnIntrRetrigger_GA100` on Ampere+, no-op on Turing per `g_kernel_falcon_nvoc.c:645-649`).
        let stat = rd(self.e.pci, GSP_IRQSTAT);
        if stat != u32::MAX {
            let ack = stat & 0x50; // SWGEN0 (0x40) | HALT (0x10)
            if ack != 0 {
                self.e.unhandled_gsp.store(0, Ordering::Relaxed);
                wr(self.e.pci, GSP_IRQSCLR, ack);
            } else if self.e.unhandled_gsp.fetch_add(1, Ordering::Relaxed) >= 7 {
                self.e.mask_slot(SLOT_GSP);
            }
        }
    }

    #[inline(always)]
    fn ack_disp(&mut self) -> (bool, bool) {
        // Acknowledge NVDisplay low-latency interrupts (`kdispServiceLowLatencyIntrs_KERNEL`):
        // AWAKEN (flip completion), WIN_SEM, RG_LINE, RG_SEM, and HEAD_TIMING VBLANK.
        // Note: read masked status from `0x611c00 + 4*head`, W1C clear in `0x611800 + 4*head`.
        let mut vblank_heads = 0u32;
        let mut disp_rm_events = false;
        let mut handled_disp = false;
        let disp_evt = rd(self.e.pci, PDISP_EVT_DISPATCH);
        if disp_evt != u32::MAX {
            if (disp_evt & PDISP_EVT_DISPATCH_AWAKEN_BIT) != 0 {
                let win = rd(self.e.pci, PDISP_EVT_STAT_AWAKEN_WIN);
                if win != 0 && win != u32::MAX {
                    wr(self.e.pci, PDISP_EVT_STAT_AWAKEN_WIN, win);
                    self.e.awaken_win_pending.fetch_or(win, Ordering::AcqRel);
                    handled_disp = true;
                    disp_rm_events = true;
                }
                let other = rd(self.e.pci, PDISP_EVT_STAT_AWAKEN_OTHER);
                if other != u32::MAX && (other & 1) != 0 {
                    wr(self.e.pci, PDISP_EVT_STAT_AWAKEN_OTHER, 1);
                    self.e.awaken_core_pending.fetch_or(1, Ordering::AcqRel);
                    handled_disp = true;
                    disp_rm_events = true;
                }
            }
            if (disp_evt & PDISP_EVT_DISPATCH_WIN_SEM_BIT) != 0 {
                let en_other = rd(self.e.pci, PDISP_EVT_EN_OTHER);
                if en_other != u32::MAX && (en_other & PDISP_EVT_EN_OTHER_WIN_SEM_BIT) != 0 {
                    let wsem = rd(self.e.pci, PDISP_EVT_STAT_WIN_SEM);
                    if wsem != 0 && wsem != u32::MAX {
                        wr(self.e.pci, PDISP_EVT_STAT_WIN_SEM, wsem);
                        self.e.win_sem_pending.fetch_or(wsem, Ordering::AcqRel);
                        handled_disp = true;
                        disp_rm_events = true;
                    }
                }
            }
        }
        for head in 0..MAX_DISP_HEADS {
            let s = rd(self.e.pci, PDISP_HEAD_TIMING_STAT_BASE + 4 * head);
            if s == 0 || s == u32::MAX {
                continue;
            }
            let mut clr = 0u32;
            let vb_last = s & PDISP_HEAD_TIMING_VBLANK_BIT;
            if vb_last != 0 {
                clr |= vb_last;
                vblank_heads |= 1 << head;
            }
            let vb_rg = s & PDISP_HEAD_TIMING_RG_VBLANK_BIT;
            if vb_rg != 0 {
                clr |= vb_rg;
            }
            let rgl = s & PDISP_HEAD_TIMING_RG_LINE_MASK;
            if rgl != 0 {
                clr |= rgl;
            }
            let rgs = s & PDISP_HEAD_TIMING_RG_SEM_MASK;
            if rgs != 0 {
                clr |= rgs;
                self.e.rg_sem_pending[head as usize]
                    .fetch_or((rgs >> 16) & 0x3f, Ordering::AcqRel);
                disp_rm_events = true;
            }
            if clr != 0 {
                wr(self.e.pci, PDISP_HEAD_TIMING_EVT_STAT_BASE + 4 * head, clr);
                handled_disp = true;
            }
        }
        if vblank_heads != 0 {
            self.e.vblank_pending.fetch_or(vblank_heads, Ordering::AcqRel);
        }
        if handled_disp {
            self.e.unhandled_disp.store(0, Ordering::Relaxed);
        } else if self.e.unhandled_disp.fetch_add(1, Ordering::Relaxed) >= 7 {
            // Unacknowledged display vector: mask its leaf bit so it cannot storm.
            self.e.mask_slot(SLOT_DISP);
        }
        (vblank_heads != 0, disp_rm_events)
    }
}

unsafe extern "C" fn ga10x_top(ctx: *mut c_void, _vector: u32) -> u32 {
    let e = unsafe { &*ctx.cast::<Events>() };
    e.irqs.fetch_add(1, Ordering::Relaxed);
    // First few interrupts only: how many deliveries the single MSI really carried. A session that
    // never sees a display interrupt then differs from one whose MSI stopped after N deliveries.
    let n = e.irqs.load(Ordering::Relaxed);
    if n <= 8 {
        ga10x_gsp::note(
            e.pci,
            b"events: msi#, top, nleaf\0",
            n,
            u64::from(e.top),
            e.nleaf as u64,
            0,
        );
    }
    let cfg = Ga10xTopConfig {
        vecs: &e.vec,
        leaves: &e.leaf[..e.nleaf],
        top_mask: e.top,
        leaf0: e.leaf0,
        msi_policy: e.msi_policy,
        fault_attached: false,
        fault_top_bit: 0,
        slot_gsp: SLOT_GSP,
        slot_disp: SLOT_DISP,
    };
    let mut bus = EventsTopBus { e };
    execute_ga10x_top(&mut bus, &cfg)
}

unsafe extern "C" fn ga10x_thread(ctx: *mut c_void, _vector: u32) {
    unsafe {
        let e = &*ctx.cast::<Events>();
        if e.on.load(Ordering::Acquire) {
            let gpu = e.gpu.load(Ordering::Relaxed);
            run_ga10x_thread_dispatch(
                || e.dispatch_modeset_pending(),
                |on_retry| post_with_hook(gpu, &e.pending, &e.on, &e.posts, &e.busy, on_retry),
            );
        }
    }
}

unsafe extern "C" fn ga10x_mask(ctx: *mut c_void) -> i32 {
    unsafe {
        let e = &*ctx.cast::<Events>();
        wr(e.pci, INTR + 0x1610, e.top); // TOP_EN_CLEAR
        for &leaf in e.leaf[..e.nleaf].iter() {
            wr(e.pci, INTR + 0x1400 + 4 * leaf, e.leaf_bits(leaf)); // LEAF_EN_CLEAR
        }
        0
    }
}

unsafe extern "C" fn ga10x_unmask(ctx: *mut c_void) -> i32 {
    unsafe {
        let e = &*ctx.cast::<Events>();
        for &leaf in e.leaf[..e.nleaf].iter() {
            let en = e.leaf_bits(leaf);
            wr(e.pci, INTR + 0x1000 + 4 * leaf, en); // stale ones cleared
            wr(e.pci, INTR + 0x1200 + 4 * leaf, en); // LEAF_EN_SET
        }
        wr(e.pci, INTR + 0x1608, e.top); // TOP_EN_SET
        if e.msi_policy.should_rearm_msi_on_unmask() {
            wr(e.pci, MSI_REARM, 0);
        }
        0
    }
}

static GA10X_OPS: IrqCallbacks = IrqCallbacks {
    mask: ga10x_mask,
    unmask: ga10x_unmask,
    top: ga10x_top,
    thread: ga10x_thread,
};

/// At boot: GSP-RM's kernel interrupt table (`NV2080_CTRL_CMD_INTERNAL_INTR_GET_KERNEL_TABLE` 0x20800a5c, 0x840
/// bytes on R580: tableLen, table[128] of { u16 engineIdx; u32 pmcIntrMask,
/// vectorStall, vectorNonStall }), the GR0 (`MC_ENGINE_IDX_GR0` 84) and CE0..9 (15..24) non-stall vectors,
/// then prepare the PCI IRQs for our handler. The IRQs are armed when the first event is registered ([`arm`]).
#[inline(never)]
pub(crate) fn setup(g: &mut Ga10xGpu) -> Result<(), i32> {
    let msi_policy = GspSingleMsiPolicy::for_boot_id(&g.boot_id());
    let e = &mut g.ev;
    e.pci = g.pci;
    e.msi_policy = GspSingleMsiPolicy::default();
    e.gpu.store(g.gpu_id, Ordering::Relaxed);
    e.pending.store(0, Ordering::Release);
    for v in e.vec.iter_mut() {
        *v = u32::MAX;
    }
    if !unsafe { nv_rs_ga10x_events_enabled() } {
        return Ok(());
    }
    let table_bytes = fw::intr_kernel_table_param_size();
    let mut p = crate::ga10x_mem::params(table_bytes)?;
    let (c, s) = (g.mem.info.client, g.mem.info.subdevice);
    let st = g.rm_control(
        c,
        s,
        fw::CMD_INTERNAL_INTR_GET_KERNEL_TABLE,
        &mut p.get()[..table_bytes],
    )?;
    if st != 0 {
        return Err(crate::ga10x::status_to_errno(st));
    }
    let b = &p.get()[..table_bytes];
    let e = &mut g.ev;
    let n = fw::rd32(b, 0).unwrap_or(0).min(128) as usize;
    for i in 0..n {
        let r = 4 + 16 * i;
        let idx = fw::rd16(b, r).unwrap_or(0);
        let stall = fw::rd32(b, r + 8).unwrap_or(u32::MAX);
        let nonstall = fw::rd32(b, r + 12).unwrap_or(u32::MAX);
        match idx {
            // GR0 & CE0..9 use non-stall vectors (+12).
            84 => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[0] = nonstall;
                }
            }
            15..=24 => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[1 + usize::from(idx - 15)] = nonstall;
                }
            }
            // NVDEC0..7 (`MC_ENGINE_IDX_NVDEC0..7` 0x41..=0x48), NVENC0..3 (0x26..=0x29),
            // NVJPG0 (0x33), OFA0 (0x51), SEC2 (0x2f) use non-stall vectors (+12).
            0x41..=0x48 => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[SLOT_NVDEC0 + usize::from(idx - 0x41)] = nonstall;
                }
            }
            0x26..=0x29 => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[SLOT_NVENC0 + usize::from(idx - 0x26)] = nonstall;
                }
            }
            0x33 => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[SLOT_NVJPG0] = nonstall;
                }
            }
            0x51 => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[SLOT_OFA0] = nonstall;
                }
            }
            0x2f => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[SLOT_SEC2] = nonstall;
                }
            }
            // MC_ENGINE_IDX_FIFO (0x04) non-stall vector (`intrServiceNonStall_TU102` 0x22996c).
            0x04 => {
                if nonstall != u32::MAX && nonstall < 32 * 64 {
                    e.vec[SLOT_FIFO] = nonstall;
                }
            }
            // MC_ENGINE_IDX_GSP (0x32) uses stall vector (+8) for async MSGQ events.
            0x32 => {
                if stall != u32::MAX && stall < 32 * 64 {
                    e.vec[SLOT_GSP] = stall;
                }
            }
            _ => {}
        }
    }
    // MC_ENGINE_IDX_DISP (0x02) on Ampere/Turing and MC_ENGINE_IDX_DISP_LOW (0xb1 on R580,
    // engine_idx.h:163) on Ada/Hopper+.
    e.vec[SLOT_DISP] = fw::resolve_disp_stall_vector(b);
    e.recompute_leaves();
    ga10x_gsp::note(
        g.pci,
        b"events: GR0, CE2, CE3 non-stall vectors, leaf registers\0",
        u64::from(e.vec[0]),
        u64::from(e.vec[3]),
        u64::from(e.vec[4]),
        e.nleaf as u64,
    );
    ga10x_gsp::note(
        g.pci,
        b"events: GSP, DISP_LOW stall vectors\0",
        u64::from(e.vec[SLOT_GSP]),
        u64::from(e.vec[SLOT_DISP]),
        0,
        0,
    );
    if e.nleaf == 0 {
        return Err(ENODEV);
    }
    let mut irq = core::ptr::null_mut();
    let ctx = (e as *mut Events).cast::<c_void>();
    let rc = unsafe { nv_rs_irq_prepare(g.pci, MSIX | MSI | INTX, 8, &GA10X_OPS, ctx, &mut irq) };
    if rc != 0 {
        return Err(rc);
    }
    e.msi_policy = msi_policy.with_single_msi(unsafe { nv_rs_irq_mode(irq) } == MSI);
    e.irq.store(irq, Ordering::Release);
    Ok(())
}

/// A non-stall event was registered on a subdevice of the GPU: the interrupts go on (once).
#[inline(never)]
pub(crate) fn arm(g: &mut Ga10xGpu) {
    let e = &g.ev;
    let irq = e.irq.load(Ordering::Acquire);
    if irq.is_null() || e.armed.load(Ordering::Acquire) {
        return;
    }
    e.gpu.store(g.gpu_id, Ordering::Relaxed);
    e.kcb.start();
    e.on.store(true, Ordering::Release);
    let rc = unsafe { nv_rs_irq_arm(irq) };
    if rc == 0 {
        e.armed.store(true, Ordering::Release);
    } else {
        e.on.store(false, Ordering::Release);
    }
    ga10x_gsp::note(
        g.pci,
        b"events: on (rc, GPU, TOP_EN)\0",
        rc as u64,
        u64::from(g.gpu_id),
        u64::from(rd(g.pci, INTR + 0x1608)),
        0,
    );
}

/// At teardown: the enables off, the handler and the vector freed.
#[inline(never)]
pub(crate) fn stop(g: &mut Ga10xGpu, hardware_live: bool) {
    let e = &g.ev;
    e.on.store(false, Ordering::Release);
    e.kcb.stop_begin();
    e.pending.store(0, Ordering::Release);
    let mut closed = true;
    let irq = e.irq.swap(core::ptr::null_mut(), Ordering::AcqRel);
    if !irq.is_null() {
        let close_rc = unsafe {
            if hardware_live {
                nv_rs_irq_close(irq)
            } else {
                nv_rs_irq_close_lost(irq)
            }
        };
        if close_rc != 0 {
            // Preserve the handle so a subsequent stop/teardown can retry instead of leaking
            // a registered IRQ owner.
            e.irq.store(irq, Ordering::Release);
            closed = false;
            ga10x_gsp::note(
                g.pci,
                b"events: irq close failed (rc, GPU)\0",
                close_rc as u64,
                u64::from(g.gpu_id),
                0,
                0,
            );
        } else {
            ga10x_gsp::note(
                g.pci,
                b"events: stopped (interrupts, GR0 seen, posts, busy retries)\0",
                e.irqs.load(Ordering::Relaxed),
                e.seen[0].load(Ordering::Relaxed),
                e.posts.load(Ordering::Relaxed),
                e.busy.load(Ordering::Relaxed),
            );
            ga10x_gsp::note(
                g.pci,
                b"events: stopped (GSP seen, DISP seen, unhandled GSP, unhandled DISP)\0",
                e.seen[SLOT_GSP].load(Ordering::Relaxed),
                e.seen[SLOT_DISP].load(Ordering::Relaxed),
                u64::from(e.unhandled_gsp.load(Ordering::Relaxed)),
                u64::from(e.unhandled_disp.load(Ordering::Relaxed)),
            );
        }
    }
    e.kcb.stop_drain();
    if closed {
        // The IRQ thread can no longer restore undelivered modeset events.
        e.vblank_pending.store(0, Ordering::Release);
        e.hotplug_plug_pending.store(0, Ordering::Release);
        e.hotplug_unplug_pending.store(0, Ordering::Release);
        e.armed.store(false, Ordering::Release);
    }
}

/// Enables or disables hardware head VBLANK timing interrupts for `head` (0..4):
/// `NV_PDISP_FE_RM_INTR_EN_HEAD_TIMING(head)` (`0x611d80 + 4*head`, `v04_00`).
#[inline(never)]
pub(crate) fn set_vblank_intr(g: &mut Ga10xGpu, head: u32, enable: bool) {
    if head >= MAX_DISP_HEADS || g.ev.pci.is_null() {
        return;
    }
    let en_reg = PDISP_HEAD_TIMING_EN_BASE + 4 * head;
    let cur = rd(g.ev.pci, en_reg);
    if cur == u32::MAX {
        return;
    }
    if enable {
        // Clear stale VBLANK status in W1C `NV_PDISP_FE_EVT_STAT_HEAD_TIMING(head)` (`0x611800 + 4*head`,
        // matching `kheadWriteVblankIntrEnable_KERNEL_{v04_00,v05_02}` -> `kheadResetPendingLastData_v03_00`).
        wr(
            g.ev.pci,
            PDISP_HEAD_TIMING_EVT_STAT_BASE + 4 * head,
            PDISP_HEAD_TIMING_VBLANK_BIT,
        );
        wr(g.ev.pci, en_reg, cur | PDISP_HEAD_TIMING_VBLANK_BIT);
        g.ev.unhandled_disp.store(0, Ordering::Relaxed);
        if g.ev.armed.load(Ordering::Acquire) {
            g.ev.unmask_slot(SLOT_DISP);
        }
    } else {
        wr(g.ev.pci, en_reg, cur & !PDISP_HEAD_TIMING_VBLANK_BIT);
    }
}

/// The deferred retry (rmapi_node.c's work item, under the RM API node's lock): every slot still pending on a GA10x
/// GPU whose events are on is posted through `post_now(gpu, slots)`. Returns the number of GA10x GPUs
/// with snapshotted modeset IRQ work written into `modeset_out` for dispatch after `nv_rs_rmapi_lock` is released.
pub(crate) fn retry(
    mut post_now: impl FnMut(u32, u32),
    modeset_out: &mut [PendingModeset],
) -> usize {
    let mut modeset_n = 0usize;
    crate::ga10x::each_active(|g| {
        let e = &g.ev;
        if e.on.load(Ordering::Acquire) {
            let mut p = e.pending.swap(0, Ordering::AcqRel);
            if g.has_posted_events()
                || g.has_pending_gsp_msgq()
                || crate::gsp_route::has_deferred_kcbs(g.gpu_id)
            {
                p |= 1 << SLOT_GSP;
            }
            if p != 0 {
                post_now(e.gpu.load(Ordering::Relaxed), p);
                e.posts.fetch_add(1, Ordering::Relaxed);
            }
            let pm = e.take_pending_modeset();
            if (pm.vblank_heads != 0
                || pm.plug_mask != 0
                || pm.unplug_mask != 0
                || e.has_pending_kcb())
                && modeset_n < modeset_out.len()
            {
                modeset_out[modeset_n] = pm;
                modeset_n += 1;
            }
        } else {
            if crate::gsp_route::has_deferred_kcbs(g.gpu_id)
                && !crate::gsp_route::flush_deferred_kcbs(g, g.gpu_id)
            {
                unsafe { nv_rs_rmapi_engine_events_later() };
            }
            if e.has_pending_kcb() && modeset_n < modeset_out.len() {
                modeset_out[modeset_n] = PendingModeset {
                    gpu_id: g.gpu_id,
                    vblank_heads: 0,
                    plug_mask: 0,
                    unplug_mask: 0,
                };
                modeset_n += 1;
            }
        }
    });
    for (idx, cell) in GSP_EVENTS.0.iter().enumerate() {
        let mut cur = GSP_EVENT_STATE[idx].load(Ordering::Acquire);
        let entered = loop {
            if (cur >> GSP_SLOT_STATE_SHIFT) != GSP_SLOT_ACTIVE {
                break false;
            }
            if (cur & GSP_SLOT_READER_MASK) == GSP_SLOT_READER_MASK {
                break false;
            }
            match GSP_EVENT_STATE[idx].compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::Acquire,
                Ordering::Acquire,
            ) {
                Ok(_) => break true,
                Err(next) => cur = next,
            }
        };
        if !entered {
            continue;
        }
        let (gpu, p) = {
            let e = unsafe { &*cell.get() };
            if e.on.load(Ordering::Acquire) {
                let gpu = e.gpu.load(Ordering::Relaxed);
                let p = e.pending.swap(0, Ordering::AcqRel);
                if p != 0 {
                    e.posts.fetch_add(1, Ordering::Relaxed);
                }
                (gpu, p)
            } else {
                (0, 0)
            }
        };
        // Release the reader refcount before `post_now` so `stop_gsp_slot` never blocks
        // waiting on a callback while the caller may hold RMAPI locks. If `stop_gsp_slot`
        // already closed the IRQ and handed off reclamation (`GSP_SLOT_STOPPING_IRQ_CLOSED`),
        // the last exiting reader owns resetting slot storage and freeing the slot.
        let prev = GSP_EVENT_STATE[idx].fetch_sub(1, Ordering::AcqRel);
        if (prev >> GSP_SLOT_STATE_SHIFT) == GSP_SLOT_STOPPING_IRQ_CLOSED
            && (prev & GSP_SLOT_READER_MASK) == 1
        {
            core::sync::atomic::fence(Ordering::Acquire);
            unsafe { clear_gsp_slot_storage(idx) };
            GSP_EVENT_STATE[idx].store(GSP_SLOT_FREE << GSP_SLOT_STATE_SHIFT, Ordering::Release);
        }
        if p != 0 {
            post_now(gpu, p);
        }
    }
    modeset_n
}

const MAX_GSP_EVENT_SLOTS: usize = 8;

struct GspEventsTable([core::cell::UnsafeCell<Events>; MAX_GSP_EVENT_SLOTS]);
unsafe impl Sync for GspEventsTable {}

#[allow(clippy::declare_interior_mutable_const)]
const GSP_EVENT_EMPTY: core::cell::UnsafeCell<Events> = core::cell::UnsafeCell::new(Events {
    pci: core::ptr::null_mut(),
    irq: AtomicPtr::new(core::ptr::null_mut()),
    vec: [u32::MAX; SLOTS],
    leaf: [0; SLOTS],
    nleaf: 0,
    top: 0,
    leaf0: Leaf0Masks {
        nonstall_bits: 0,
        other_bits: 0,
    },
    msi_policy: GspSingleMsiPolicy::ZERO,
    gpu: AtomicU32::new(0),
    on: AtomicBool::new(false),
    armed: AtomicBool::new(false),
    pending: AtomicU32::new(0),
    vblank_pending: AtomicU32::new(0),
    awaken_win_pending: AtomicU32::new(0),
    awaken_core_pending: AtomicU32::new(0),
    win_sem_pending: AtomicU32::new(0),
    rg_sem_pending: [const { AtomicU32::new(0) }; 4],
    hotplug_plug_pending: AtomicU32::new(0),
    hotplug_unplug_pending: AtomicU32::new(0),
    kcb: KcbQueue::new(),
    irqs: AtomicU64::new(0),
    seen: [const { AtomicU64::new(0) }; SLOTS],
    posts: AtomicU64::new(0),
    busy: AtomicU64::new(0),
    unhandled_gsp: AtomicU32::new(0),
    unhandled_disp: AtomicU32::new(0),
});
const GSP_SLOT_FREE: u32 = 0;
const GSP_SLOT_INIT: u32 = 1;
const GSP_SLOT_ACTIVE: u32 = 2;
const GSP_SLOT_STOPPING: u32 = 3;
const GSP_SLOT_STOPPING_IRQ_CLOSED: u32 = 4;
const GSP_SLOT_STATE_SHIFT: u32 = 28;
const GSP_SLOT_READER_MASK: u32 = (1u32 << GSP_SLOT_STATE_SHIFT) - 1;

static GSP_EVENTS: GspEventsTable = GspEventsTable([GSP_EVENT_EMPTY; MAX_GSP_EVENT_SLOTS]);
/// Packed `(state << GSP_SLOT_STATE_SHIFT) | retry_reader_count` per GSP event slot.
static GSP_EVENT_STATE: [AtomicU32; MAX_GSP_EVENT_SLOTS] =
    [const { AtomicU32::new(GSP_SLOT_FREE << GSP_SLOT_STATE_SHIFT) }; MAX_GSP_EVENT_SLOTS];

/// Clears a closed, reader-free GSP event slot's fields before transitioning it back to
/// `GSP_SLOT_FREE`.
///
/// # Safety
/// Caller must hold exclusive ownership of `slot_idx`: its IRQ handler is closed, its
/// state prevents concurrent `retry()` / `setup_and_arm_gsp()` / `stop_gsp_slot()` access,
/// and all prior `retry()` readers have exited with Acquire visibility.
unsafe fn clear_gsp_slot_storage(slot_idx: usize) {
    let e = unsafe { &mut *GSP_EVENTS.0[slot_idx].get() };
    e.armed.store(false, Ordering::Release);
    e.msi_policy = GspSingleMsiPolicy::default();
    e.pci = core::ptr::null_mut();
}

/// Prepares and arms non-stall GR0/CE interrupt delivery for a live `gsp_bringup` session
/// using the `NV2080_CTRL_CMD_INTERNAL_INTR_GET_KERNEL_TABLE` (`0x2080_0a5c`) reply.
/// Returns the allocated static slot index on success.
#[allow(dead_code)]
#[inline(never)]
pub(crate) fn setup_and_arm_gsp(
    pci: *mut c_void,
    gpu_id: u32,
    table_bytes: &[u8],
) -> Result<usize, i32> {
    if !unsafe { nv_rs_ga10x_events_enabled() } || pci.is_null() {
        return Err(ENODEV);
    }
    let mut slot_idx = None;
    for (idx, state) in GSP_EVENT_STATE.iter().enumerate() {
        if state
            .compare_exchange(
                GSP_SLOT_FREE << GSP_SLOT_STATE_SHIFT,
                GSP_SLOT_INIT << GSP_SLOT_STATE_SHIFT,
                Ordering::AcqRel,
                Ordering::Relaxed,
            )
            .is_ok()
        {
            slot_idx = Some(idx);
            break;
        }
    }
    let Some(idx) = slot_idx else {
        return Err(EINVAL);
    };
    let ptr = GSP_EVENTS.0[idx].get();
    let boot_id = BootId::from_pmc_boot(rd(pci, 0), rd(pci, 0xa00));
    let msi_policy = GspSingleMsiPolicy::for_boot_id(&boot_id);
    let nleaf = {
        // Exclusive access while slot is in `GSP_SLOT_INIT` (`FREE` guarantees 0 readers,
        // `retry` and `stop_gsp_slot` ignore non-ACTIVE slots, and no IRQ handler exists yet).
        let e = unsafe { &mut *ptr };
        e.pci = pci;
        e.msi_policy = GspSingleMsiPolicy::default();
        e.on.store(false, Ordering::Release);
        e.armed.store(false, Ordering::Release);
        e.pending.store(0, Ordering::Release);
        e.irqs.store(0, Ordering::Relaxed);
        e.posts.store(0, Ordering::Relaxed);
        e.busy.store(0, Ordering::Relaxed);
        for s in e.seen.iter() {
            s.store(0, Ordering::Relaxed);
        }
        for v in e.vec.iter_mut() {
            *v = u32::MAX;
        }
        let n = fw::rd32(table_bytes, 0).unwrap_or(0).min(128) as usize;
        for i in 0..n {
            let r = 4 + 16 * i;
            if r + 16 > table_bytes.len() {
                break;
            }
            let idx_eng = fw::rd16(table_bytes, r).unwrap_or(0);
            let nonstall = fw::rd32(table_bytes, r + 12).unwrap_or(u32::MAX);
            let slot = match idx_eng {
                84 => 0,
                15..=24 => 1 + usize::from(idx_eng - 15),
                _ => continue,
            };
            if nonstall != u32::MAX && nonstall < 32 * 64 {
                e.vec[slot] = nonstall;
            }
        }
        e.nleaf = 0;
        for slot in 0..SLOTS {
            let v = e.vec[slot];
            if v == u32::MAX {
                continue;
            }
            if !e.leaf[..e.nleaf].contains(&(v / 32)) {
                e.leaf[e.nleaf] = v / 32;
                e.nleaf += 1;
            }
        }
        e.top = 0;
        for &leaf in e.leaf[..e.nleaf].iter() {
            e.top |= 1 << (leaf / 2);
        }
        ga10x_gsp::note(
            pci,
            b"events: GR0, CE2, CE3 non-stall vectors, leaf registers\0",
            u64::from(e.vec[0]),
            u64::from(e.vec[3]),
            u64::from(e.vec[4]),
            e.nleaf as u64,
        );
        if e.nleaf == 0 {
            e.pci = core::ptr::null_mut();
        }
        e.nleaf
    };
    if nleaf == 0 {
        GSP_EVENT_STATE[idx].store(GSP_SLOT_FREE << GSP_SLOT_STATE_SHIFT, Ordering::Release);
        return Err(ENODEV);
    }
    let mut irq = core::ptr::null_mut();
    let ctx = ptr.cast::<c_void>();
    let rc = unsafe { nv_rs_irq_prepare(pci, MSIX | MSI | INTX, 8, &GA10X_OPS, ctx, &mut irq) };
    if rc != 0 {
        unsafe { (*ptr).pci = core::ptr::null_mut() };
        GSP_EVENT_STATE[idx].store(GSP_SLOT_FREE << GSP_SLOT_STATE_SHIFT, Ordering::Release);
        return Err(rc);
    }
    {
        let e = unsafe { &mut *ptr };
        e.msi_policy = msi_policy.with_single_msi(unsafe { nv_rs_irq_mode(irq) } == MSI);
        e.irq.store(irq, Ordering::Release);
        e.gpu.store(gpu_id, Ordering::Release);
        e.on.store(true, Ordering::Release);
    }
    let arm_rc = unsafe { nv_rs_irq_arm(irq) };
    if arm_rc != 0 {
        let closed = {
            let e = unsafe { &*ptr };
            e.on.store(false, Ordering::Release);
            e.pending.store(0, Ordering::Release);
            let old = e.irq.swap(core::ptr::null_mut(), Ordering::AcqRel);
            if !old.is_null() && unsafe { nv_rs_irq_close(old) } != 0 {
                e.irq.store(old, Ordering::Release);
                false
            } else {
                true
            }
        };
        if closed {
            unsafe { clear_gsp_slot_storage(idx) };
            GSP_EVENT_STATE[idx].store(GSP_SLOT_FREE << GSP_SLOT_STATE_SHIFT, Ordering::Release);
        } else {
            GSP_EVENT_STATE[idx]
                .store(GSP_SLOT_STOPPING << GSP_SLOT_STATE_SHIFT, Ordering::Release);
        }
        return Err(arm_rc);
    }
    let e = unsafe { &*ptr };
    e.armed.store(true, Ordering::Release);
    GSP_EVENT_STATE[idx].store(GSP_SLOT_ACTIVE << GSP_SLOT_STATE_SHIFT, Ordering::Release);
    core::sync::atomic::fence(Ordering::SeqCst);
    if e.pending.load(Ordering::Relaxed) != 0 {
        unsafe { nv_rs_rmapi_engine_events_later() };
    }
    ga10x_gsp::note(
        pci,
        b"events: on (rc, GPU, TOP_EN)\0",
        arm_rc as u64,
        u64::from(gpu_id),
        u64::from(rd(pci, INTR + 0x1608)),
        0,
    );
    Ok(idx)
}

/// Stops and releases a `gsp_bringup` non-stall MSI slot during teardown.
#[allow(dead_code)]
#[inline(never)]
pub(crate) fn stop_gsp_slot(slot_idx: usize) {
    if slot_idx >= MAX_GSP_EVENT_SLOTS {
        return;
    }
    let mut cur = GSP_EVENT_STATE[slot_idx].load(Ordering::Acquire);
    loop {
        if (cur >> GSP_SLOT_STATE_SHIFT) != GSP_SLOT_ACTIVE {
            return;
        }
        let stopping = (GSP_SLOT_STOPPING << GSP_SLOT_STATE_SHIFT) | (cur & GSP_SLOT_READER_MASK);
        match GSP_EVENT_STATE[slot_idx].compare_exchange_weak(
            cur,
            stopping,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
    let ptr = GSP_EVENTS.0[slot_idx].get();
    let closed = {
        let e = unsafe { &*ptr };
        e.on.store(false, Ordering::Release);
        e.pending.store(0, Ordering::Release);
        let mut closed = true;
        let irq = e.irq.swap(core::ptr::null_mut(), Ordering::AcqRel);
        if !irq.is_null() {
            let close_rc = unsafe { nv_rs_irq_close(irq) };
            if close_rc != 0 {
                e.irq.store(irq, Ordering::Release);
                closed = false;
                if !e.pci.is_null() {
                    ga10x_gsp::note(
                        e.pci,
                        b"events: irq close failed (rc, GPU)\0",
                        close_rc as u64,
                        u64::from(e.gpu.load(Ordering::Relaxed)),
                        0,
                        0,
                    );
                }
            } else if !e.pci.is_null() {
                ga10x_gsp::note(
                    e.pci,
                    b"events: stopped (interrupts, GR0 seen, posts, busy retries)\0",
                    e.irqs.load(Ordering::Relaxed),
                    e.seen[0].load(Ordering::Relaxed),
                    e.posts.load(Ordering::Relaxed),
                    e.busy.load(Ordering::Relaxed),
                );
            }
        }
        closed
    };
    if !closed {
        // Keep the IRQ-active slot quarantined in `GSP_SLOT_STOPPING` (preserving any
        // reader bits) so neither `retry()` nor `setup_and_arm_gsp()` touches it.
        return;
    }
    let mut cur = GSP_EVENT_STATE[slot_idx].load(Ordering::Acquire);
    for _ in 0..1_000_000u32 {
        if (cur & GSP_SLOT_READER_MASK) == 0 {
            break;
        }
        core::hint::spin_loop();
        cur = GSP_EVENT_STATE[slot_idx].load(Ordering::Acquire);
    }
    loop {
        if (cur & GSP_SLOT_READER_MASK) == 0 {
            // IRQ handler is closed and all `retry()` readers have exited; exclusive access
            // is guaranteed.
            core::sync::atomic::fence(Ordering::Acquire);
            unsafe { clear_gsp_slot_storage(slot_idx) };
            GSP_EVENT_STATE[slot_idx]
                .store(GSP_SLOT_FREE << GSP_SLOT_STATE_SHIFT, Ordering::Release);
            return;
        }
        let handoff =
            (GSP_SLOT_STOPPING_IRQ_CLOSED << GSP_SLOT_STATE_SHIFT) | (cur & GSP_SLOT_READER_MASK);
        match GSP_EVENT_STATE[slot_idx].compare_exchange_weak(
            cur,
            handoff,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                // Readers remain active past the drain budget; the last exiting `retry()`
                // reader will clear slot storage and transition the slot back to `GSP_SLOT_FREE`.
                return;
            }
            Err(next) => cur = next,
        }
    }
}

/// The non-stall notifier index of an event slot's engine (subdevice notifiers), or None.
/// Matches `eventGetEngineTypeFromSubNotifyIndex` (`0x329820`) in 580.196.07 `nv-kernel.o_binary`.
pub(crate) fn slot_of_notifier(index: u32) -> Option<u32> {
    match index {
        0x0c => Some(0),                                        // GR0
        0x17..=0x20 => Some(1 + index - 0x17),                  // CE0..9
        0x0e..=0x15 => Some(SLOT_NVDEC0 as u32 + index - 0x0e), // NVDEC0..7
        0x26..=0x28 => Some(SLOT_NVENC0 as u32 + index - 0x26), // NVENC0..2
        0xb7 => Some(SLOT_NVENC0 as u32 + 3),                   // NVENC3
        0x7e => Some(SLOT_NVJPG0 as u32),                       // NVJPG0
        0x99 => Some(SLOT_OFA0 as u32),                         // OFA0
        0x73 => Some(SLOT_SEC2 as u32),                         // SEC2
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::RefCell;

    #[test]
    fn ga10x_thread_dispatches_modeset_before_on_retry_and_after_post() {
        let order: RefCell<std::vec::Vec<&'static str>> = RefCell::new(std::vec::Vec::new());
        run_ga10x_thread_dispatch(
            || order.borrow_mut().push("modeset"),
            |on_retry| {
                order.borrow_mut().push("post_try_ebusy");
                on_retry();
                order.borrow_mut().push("post_ok");
            },
        );
        assert_eq!(
            order.borrow().as_slice(),
            &["modeset", "post_try_ebusy", "modeset", "post_ok", "modeset"]
        );
    }

    /// Models the RM API node's lock for [`post_pending`]: `busy` failed tries, then free. `release` runs where the
    /// holder's release queues the deferred retry ([`PostOps::post_on_unlock`]) and `irq` where a new interrupt lands
    /// (during the thread's sleep).
    struct Model<'a, R: FnMut(&AtomicU32, &mut std::vec::Vec<u32>), I: FnMut(&AtomicU32)> {
        pending: &'a AtomicU32,
        busy: u32,
        posted: std::vec::Vec<u32>,
        log: std::vec::Vec<&'static str>,
        release: R,
        irq: I,
    }

    impl<R: FnMut(&AtomicU32, &mut std::vec::Vec<u32>), I: FnMut(&AtomicU32)> PostOps for Model<'_, R, I> {
        fn try_post(&mut self, slots: u32) -> bool {
            if self.busy > 0 {
                self.busy -= 1;
                self.log.push("busy");
                return false;
            }
            self.posted.push(slots);
            self.log.push("post");
            true
        }
        fn post_on_unlock(&mut self) {
            self.log.push("on_unlock");
            (self.release)(self.pending, &mut self.posted);
        }
        fn pause(&mut self) {
            self.log.push("pause");
            (self.irq)(self.pending);
        }
        fn defer(&mut self) {
            self.log.push("defer");
        }
    }

    fn run(model: &mut Model<'_, impl FnMut(&AtomicU32, &mut std::vec::Vec<u32>), impl FnMut(&AtomicU32)>) {
        let on = AtomicBool::new(true);
        let (posts, busy) = (AtomicU64::new(0), AtomicU64::new(0));
        let pending = model.pending;
        post_pending(model, pending, &on, &posts, &busy, || {});
    }

    #[test]
    fn busy_post_is_left_pending_for_the_unlock_retry_and_posted_once() {
        let pending = AtomicU32::new(0b101);
        let mut seen = 0;
        let mut model = Model {
            pending: &pending,
            busy: 1,
            posted: std::vec::Vec::new(),
            log: std::vec::Vec::new(),
            // The holder's release queues the retry, which drains under the lock before the thread wakes.
            release: |p: &AtomicU32, posted: &mut std::vec::Vec<u32>| {
                seen = p.load(Ordering::Acquire);
                posted.push(p.swap(0, Ordering::AcqRel));
            },
            irq: |_: &AtomicU32| {},
        };
        run(&mut model);
        assert_eq!(model.posted, [0b101]);
        assert_eq!(model.log, ["busy", "on_unlock", "pause"]);
        drop(model);
        assert_eq!(seen, 0b101, "the slots must be back in pending before the release can queue the retry");
        assert_eq!(pending.load(Ordering::Acquire), 0);
    }

    #[test]
    fn interrupt_during_the_unlock_drain_is_posted_by_the_thread() {
        let pending = AtomicU32::new(0b1);
        let mut model = Model {
            pending: &pending,
            busy: 1,
            posted: std::vec::Vec::new(),
            log: std::vec::Vec::new(),
            // A new slot lands while the retry drains: the retry posts what it swapped, the new slot stays pending.
            release: |p: &AtomicU32, posted: &mut std::vec::Vec<u32>| {
                let taken = p.swap(0, Ordering::AcqRel);
                p.fetch_or(0b10, Ordering::AcqRel);
                posted.push(taken);
            },
            irq: |p: &AtomicU32| {
                p.fetch_or(0b100, Ordering::AcqRel);
            },
        };
        run(&mut model);
        assert_eq!(model.posted, [0b1, 0b110]);
        assert_eq!(model.log, ["busy", "on_unlock", "pause", "post"]);
        drop(model);
        assert_eq!(pending.load(Ordering::Acquire), 0);
    }

    #[test]
    fn unlock_retry_that_cannot_post_leaves_the_thread_to_retry() {
        let pending = AtomicU32::new(0b11);
        let mut model = Model {
            pending: &pending,
            busy: 2,
            posted: std::vec::Vec::new(),
            log: std::vec::Vec::new(),
            // Another holder took the lock first: the retry does not run and the slots stay pending.
            release: |_: &AtomicU32, _: &mut std::vec::Vec<u32>| {},
            irq: |_: &AtomicU32| {},
        };
        run(&mut model);
        assert_eq!(model.posted, [0b11]);
        assert_eq!(
            model.log,
            ["busy", "on_unlock", "pause", "busy", "on_unlock", "pause", "post"]
        );
    }

    #[test]
    fn thread_defers_after_its_tries_with_the_slots_still_pending() {
        let pending = AtomicU32::new(0b1);
        let mut model = Model {
            pending: &pending,
            busy: u32::MAX,
            posted: std::vec::Vec::new(),
            log: std::vec::Vec::new(),
            release: |_: &AtomicU32, _: &mut std::vec::Vec<u32>| {},
            irq: |_: &AtomicU32| {},
        };
        run(&mut model);
        assert!(model.posted.is_empty());
        assert_eq!(model.log.iter().filter(|&&s| s == "on_unlock").count(), 2001);
        assert_eq!(model.log.last(), Some(&"defer"));
        drop(model);
        assert_eq!(pending.load(Ordering::Acquire), 0b1);
    }
}
