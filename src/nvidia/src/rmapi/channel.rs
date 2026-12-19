//! What the RM API node keeps of the channel classes on a GSP-RM GPU.
//!
//! On TU102 every channel group (0xa06c), context share (0x9067), channel (0xc46f) and engine
//! object lives in GSP-RM (`kernel/gsp_route.rs`); the RM server only keeps a placeholder for
//! the handle. What stays here is the memory side the node dispatches through [`Engine`]
//! (scrub-on-free, BAR1 pins, page-table maps), the page directory of an externally owned
//! address space, and the parameter checks of the device and subdevice channel controls
//! that reach the node when GSP-RM does not answer them.
use crate::rmapi::memory::{self, Backing};
use crate::rmapi::slab::RmAlloc;
use crate::rmapi::status;
use nv_rs_abi::NvStatus;

/// Compute classes from Pascal (`0xc0c0`/`0xc1c0`) through Blackwell (`0xc3c0..=0xcfc0`):
/// the MMU-v2 compute classes stock 580.196.07 `_nv041217rm` (`kgrobjSetComputeMmio`) ->
/// `_nv041180rm` (`kgrobjGetClassType == 3`) gives a DMA-mappable 4 KiB `SMSKED_MESSAGE`
/// MMIO page.
#[inline]
pub const fn is_compute_mmio_class(class: u32) -> bool {
    matches!(class, 0xc0c0 | 0xc1c0) || (class & 0xff == 0xc0 && class >= 0xc3c0 && class <= 0xcfc0)
}

/// Channel-group and channel controls GSP-RM answers (`gsp_route`).
pub const CMD_SCHEDULE: u32 = 0xa06c_0101;
pub const CMD_SET_TIMESLICE: u32 = 0xa06c_0103;
pub const CMD_PREEMPT: u32 = 0xa06c_0105;
pub const CMD_CLASS_ENGINE_ID: u32 = 0x906f_0101;
pub const CMD_WORK_SUBMIT_TOKEN: u32 = 0xc36f_0108;
/// Device and subdevice channel controls; [`channel_list`] and friends answer the ones that
/// reach the node.
pub const CMD_CHANNEL_LIST: u32 = 0x80_170d;
pub const CMD_CTX_BUFFER_SIZE: u32 = 0x2080_1218;
pub const CMD_PROMOTE_CTX: u32 = 0x2080_012b;
pub const CMD_EVICT_CTX: u32 = 0x2080_012c;

/// `NV2080_CTRL_GPU_PROMOTE_CONTEXT_MAX_ENTRIES`.
pub const PROMOTE_MAX_ENTRIES: usize = 16;

/// `NV0080_CTRL_FIFO_GET_CHANNELLIST_INVALID_CHANNEL`.
pub const INVALID_CHANNEL: u32 = 0xffff_ffff;

pub const CLASS_FAULT_BUFFER_MAXWELL: u32 = 0xb069;

/// The memory-side hardware effects the RM API node asks for: scrub-on-free, dynamic BAR1
/// pins, P2P mailboxes and the page-table maps of the default and explicit address spaces.
/// [`NoEngine`] is the stand-in without a GPU behind it.
pub trait Engine {
    /// Hardware-scrubs (zeroes) a newly allocated user VRAM range (`NV01_MEMORY_LOCAL_USER` `0x40`)
    /// matching stock 580.178.04 scrub-on-free/alloc guarantees (CE `0xC3B5` `LOCAL_FB` memset).
    fn scrub_video_memory(&mut self, _gpu: u32, _offset: u64, _bytes: u64) -> NvStatus {
        status::OK
    }

    /// Kind-aware variant of [`Self::scrub_video_memory`]: on Turing+/Ampere, compressible
    /// surfaces (`0x08..=0x0e`) scrub through `GENERIC_MEMORY_COMPRESSIBLE_DISABLE_PLC` (`0x09`)
    /// so both VRAM and hardware CBC compression metadata are cleared (`memmgrGetPteKindForScrubber_TU102`).
    ///
    /// Engines that do not override this hook cannot perform compression-aware scrubbing, so
    /// compressible kinds (`0x08..=0x0e`) fail closed with `NOT_SUPPORTED` instead of silently
    /// dropping `pte_kind`.
    fn scrub_video_memory_for_kind(
        &mut self,
        gpu: u32,
        offset: u64,
        bytes: u64,
        pte_kind: u8,
    ) -> NvStatus {
        if matches!(pte_kind, 0x08..=0x0e) {
            return status::NOT_SUPPORTED;
        }
        self.scrub_video_memory(gpu, offset, bytes)
    }

    /// Background scrub when a VRAM extent is freed (`pmaFreePages` -> `scrubSubmitPages`).
    ///
    /// The default is a no-op. A GSP-RM GPU with an active CE scrubber does not use this:
    /// the free path calls [`Self::video_scrub_submit`] and marks the frames SCRUBBING.
    /// Pre-GSP chips stay on this no-op, and their alloc path still zeroes synchronously.
    fn async_scrub_video_memory(&mut self, _gpu: u32, _offset: u64, _bytes: u64) {}

    /// True when frees of `gpu` must be marked SCRUBBING instead of zeroed at the next alloc.
    fn video_scrub_active(&mut self, _gpu: u32) -> bool {
        false
    }

    /// Submits an async zero of `[offset, offset + bytes)` and records one chunk per push.
    /// False: nothing was submitted.
    fn video_scrub_submit(&mut self, _gpu: u32, _offset: u64, _bytes: u64) -> bool {
        false
    }

    fn video_scrub_chunks(&mut self, _gpu: u32) -> usize {
        0
    }

    fn video_scrub_chunk(&mut self, _gpu: u32, _index: usize) -> (u64, u64, u32) {
        (0, 0, 0)
    }

    /// Waits until `seq` has completed. `INSUFFICIENT_RESOURCES` when the wait fails
    /// (PMA spec 5.1 step 17, line 691). A timeout leaves the scrubber running, as stock
    /// `_waitForPayload` does; a fault is left for [`Self::video_scrub_take_fault`].
    fn video_scrub_wait(&mut self, _gpu: u32, _seq: u32) -> NvStatus {
        status::OK
    }

    /// Retires the scrubber so a later alloc cannot see a live channel and a cleared
    /// SCRUBBING map at the same time.
    fn video_scrub_retire(&mut self, _gpu: u32) {}

    /// Completed seq, or `None` when the read failed, the channel has faulted, the
    /// channel is not active, or this engine has no semaphore. `None` is not seq 0:
    /// `scrub_seq_reached(0, seq)` is true for a finished fence, so a missing read
    /// must not look like completion.
    fn video_scrub_sample(&mut self, _gpu: u32) -> Option<u32> {
        None
    }

    /// `Some(true)`: the scrub client stopped; drop SCRUBBING spans.
    /// `Some(false)`: the client may still be writing; fail every video alloc closed.
    /// `None`: no fault to consume.
    fn video_scrub_take_fault(&mut self, _gpu: u32) -> Option<bool> {
        None
    }

    /// True when the last retire stopped the scrub client.
    fn video_scrub_retired_clean(&mut self, _gpu: u32) -> bool {
        true
    }

    /// CPU-zero `[offset, offset + bytes)` without waiting on the copy engine.
    /// `NOT_SUPPORTED` when this engine cannot zero VRAM.
    fn video_scrub_sync_zero(&mut self, _gpu: u32, _offset: u64, _bytes: u64) -> NvStatus {
        status::NOT_SUPPORTED
    }

    /// Build a new scrub channel after a clean stop. False: the caller leaves the gpu
    /// on the synchronous alloc path. An engine whose client is still live returns false.
    fn video_scrub_rearm(&mut self, _gpu: u32) -> bool {
        false
    }

    /// Retries any deferred dynamic BAR1 hardware unmaps on `gpu` so recovered hardware
    /// can retire both BAR1 aperture reservations and their retained VRAM backing extents.
    fn retry_bar1_pending_unmaps(&mut self, _gpu: u32) {}

    /// True when `gpu` holds any live or unretired-quarantined dynamic BAR1 hardware
    /// translation whose VRAM backing must remain pinned against reallocation and scrubbing.
    fn has_bar1_pinned_vram(&self, _gpu: u32) -> bool {
        false
    }

    /// Visits every VRAM physical range `(base, bytes)` currently referenced by a live or
    /// unretired-quarantined dynamic BAR1 hardware translation on `gpu`. Returns `false`
    /// if `visit` stops early (callers must fail closed rather than ignore pinned ranges).
    fn visit_bar1_pinned_vram(&self, _gpu: u32, _visit: &mut dyn FnMut(u64, u64) -> bool) -> bool {
        true
    }

    /// True when any live or unretired-quarantined dynamic BAR1 translation on `gpu` overlaps
    /// the inclusive VRAM extent `[base, last]`.
    fn bar1_pins_overlap_vram(&self, gpu: u32, base: u64, last: u64) -> bool {
        if !self.has_bar1_pinned_vram(gpu) || base > last {
            return false;
        }
        let mut overlaps = false;
        let _ = self.visit_bar1_pinned_vram(gpu, &mut |pin_base, pin_bytes| {
            if pin_bytes != 0 {
                let pin_last = pin_base.saturating_add(pin_bytes - 1);
                if pin_base <= last && pin_last >= base {
                    overlaps = true;
                    return false;
                }
            }
            true
        });
        overlaps
    }

    /// Programs the GV100 hardware PCIe P2P Mailbox (`NV50_P2P` `_nv049876rm` ->
    /// `kbusCreateP2PMappingForMailbox` `_nv039348rm` -> `_nv039581rm` ->
    /// `_nv018646rm` / `_nv018649rm` / `_nv039666rm`) between `gpu_a` and `gpu_b`.
    /// Returns `Some((peer_id_a, peer_id_b))` when hardware mailbox setup succeeded.
    fn p2p_mailbox_setup(
        &mut self,
        _gpu_a: u32,
        _bar0_a: u64,
        _bar1_a: u64,
        _gpu_b: u32,
        _bar0_b: u64,
        _bar1_b: u64,
    ) -> Option<(u8, u8)> {
        None
    }

    /// Releases one reference on the GV100 hardware PCIe P2P Mailbox between `gpu_a`
    /// and `gpu_b`, clearing `0x139048..0x13905c`, `0x1392fc..0x139300`, and writing
    /// `0x139064 = 0x7ffff` (`_nv018452rm`) when the refcount reaches 0.
    fn p2p_mailbox_teardown(&mut self, _gpu_a: u32, _gpu_b: u32) {}

    /// Maps a `0x3e` system-memory allocation (`os_token`, `page_count` 4 KiB pages) at GPU
    /// virtual address `va` in the GPU's RM-managed default VA space and flushes the MMU TLB.
    /// `read_only`: the PTEs get READ_ONLY (MMU v2 bit 6).
    fn map_default_sysmem(
        &mut self,
        _gpu: u32,
        _va: u64,
        _os_token: u64,
        _start_page: u64,
        _page_count: u64,
        _read_only: bool,
    ) -> NvStatus {
        status::NOT_SUPPORTED
    }

    /// Maps a `0x40` VRAM allocation (`vram_phys`, `size` bytes) at GPU virtual address `va`
    /// in the GPU's RM-managed default VA space and flushes the MMU TLB.
    fn map_default_vram(
        &mut self,
        _gpu: u32,
        _va: u64,
        _vram_phys: u64,
        _size: u64,
        _pte_kind: u8,
    ) -> NvStatus {
        status::NOT_SUPPORTED
    }

    /// Unmaps `[va, va + size)` from the GPU's RM-managed default VA space and flushes the MMU TLB
    /// (used to roll back partial scatter DMA mappings when a later segment fails).
    fn unmap_default_vram(&mut self, _gpu: u32, _va: u64, _size: u64) {}

    /// Unmaps `[va, va + size)` from the GPU's RM-managed default VA space and propagates TLB flush errors.
    /// When `restore_sparse` is true, restores `SPARSE_PTE` instead of `0` so live sparse virtual
    /// reservations do not fault on subsequent accesses.
    fn unmap_default_vram_checked(
        &mut self,
        _gpu: u32,
        _va: u64,
        _size: u64,
        _restore_sparse: bool,
    ) -> NvStatus {
        status::NOT_SUPPORTED
    }

    /// Returns `true` when DMA page-table installation for `gpu` is deferred to a post-hook
    /// (GA10x GSP-RM) so core must not commit a live `DmaMapRecord` until the post-hook confirms.
    fn defers_dma_map_commit(&self, _gpu: u32) -> bool {
        false
    }

    /// Pre-allocates intermediate page tables covering `[va, va + size)` in `pdb_phys`
    /// without modifying existing leaf PTEs.
    fn prepare_space_map(&mut self, _gpu: u32, _pdb_phys: u64, _va: u64, _size: u64) -> NvStatus {
        status::OK
    }

    /// Finalizes a scatter-map preparation started by [`Self::prepare_space_map`].
    /// When `commit` is `true`, keeps prepared page tables for the committed mapping.
    /// When `commit` is `false`, reclaims (or quarantines) newly prepared tables that contain
    /// no live or sparse translations, leaving pre-existing tables and sparse branches intact.
    fn finish_space_map(&mut self, _gpu: u32, _pdb_phys: u64, _commit: bool) {}

    /// Maps a `0x3e` / `0x71` system-memory allocation into the explicit page directory `pdb_phys`.
    fn map_space_sysmem(
        &mut self,
        _gpu: u32,
        _pdb_phys: u64,
        _va: u64,
        _os_token: u64,
        _start_page: u64,
        _page_count: u64,
    ) -> NvStatus {
        status::NOT_SUPPORTED
    }

    /// Maps a `0x3e` / `0x71` system-memory allocation with explicit `NV_MMU_VER2_PTE` attributes
    /// (`pte_kind`, `read_only`, `volatile`) into `pdb_phys` (or default VA space when `pdb_phys == 0`).
    /// When `restore_sparse` is true, any confirmed partial-map prefix rollback restores
    /// `SPARSE_PTE` instead of invalid `0`.
    #[allow(clippy::too_many_arguments)]
    fn map_space_sysmem_with_flags(
        &mut self,
        gpu: u32,
        pdb_phys: u64,
        va: u64,
        os_token: u64,
        start_page: u64,
        page_count: u64,
        pte_kind: u8,
        read_only: bool,
        volatile: bool,
        _restore_sparse: bool,
    ) -> NvStatus {
        let kind_ok = pte_kind == 0 || (pdb_phys == 0 && pte_kind == 0x06);
        // The default mapper can install read-only PTEs for native kind 0.
        let read_only_ok = pdb_phys == 0 && pte_kind == 0;
        if !kind_ok || (read_only && !read_only_ok) || !volatile {
            return status::NOT_SUPPORTED;
        }
        if pdb_phys == 0 {
            self.map_default_sysmem(gpu, va, os_token, start_page, page_count, read_only)
        } else {
            self.map_space_sysmem(gpu, pdb_phys, va, os_token, start_page, page_count)
        }
    }

    /// Maps a `0x40` VRAM allocation into the explicit page directory `pdb_phys`.
    fn map_space_vram(
        &mut self,
        _gpu: u32,
        _pdb_phys: u64,
        _va: u64,
        _vram_phys: u64,
        _size: u64,
        _pte_kind: u8,
    ) -> NvStatus {
        status::NOT_SUPPORTED
    }

    /// Maps a `0x40` VRAM allocation with explicit `NV_MMU_VER2_PTE` attributes
    /// (`pte_kind`, `read_only`, `volatile`) into `pdb_phys` (or default VA space when `pdb_phys == 0`).
    /// When `restore_sparse` is true, any confirmed partial-map prefix rollback restores
    /// `SPARSE_PTE` instead of invalid `0`.
    #[allow(clippy::too_many_arguments)]
    fn map_space_vram_with_flags(
        &mut self,
        gpu: u32,
        pdb_phys: u64,
        va: u64,
        vram_phys: u64,
        size: u64,
        pte_kind: u8,
        read_only: bool,
        volatile: bool,
        _restore_sparse: bool,
    ) -> NvStatus {
        if read_only || volatile {
            return status::NOT_SUPPORTED;
        }
        if pdb_phys == 0 {
            self.map_default_vram(gpu, va, vram_phys, size, pte_kind)
        } else {
            self.map_space_vram(gpu, pdb_phys, va, vram_phys, size, pte_kind)
        }
    }

    /// Unmaps `[va, va + size)` from the explicit page directory `pdb_phys` and invalidates TLB.
    fn unmap_space(&mut self, _gpu: u32, _pdb_phys: u64, _va: u64, _size: u64) -> NvStatus {
        status::NOT_SUPPORTED
    }

    /// Unmaps `[va, va + size)` from `pdb_phys` bound to monotonic `space_id` (`0` when untracked),
    /// optionally restoring sparse PTEs when `restore_sparse` is true.
    fn unmap_space_checked(
        &mut self,
        gpu: u32,
        pdb_phys: u64,
        _space_id: u64,
        va: u64,
        size: u64,
        _restore_sparse: bool,
    ) -> NvStatus {
        self.unmap_space(gpu, pdb_phys, va, size)
    }

    /// Returns `true` if the specific address space `(gpu, pdb_phys, space_id)` may still have
    /// active hardware/GSP PTEs or cached TLB entries.
    fn space_active(&self, gpu: u32, _pdb_phys: u64, _space_id: u64) -> bool {
        self.address_space_active(gpu)
    }

    /// Confirms retirement of this exact address-space instance.
    fn space_retired(&self, _gpu: u32, _pdb_phys: u64, _space_id: u64) -> bool {
        false
    }

    /// Clears any stale unconfirmed-rollback and touched-PTE markers for `gpu` before starting a
    /// new map attempt.
    fn clear_last_map_unconfirmed(&mut self, _gpu: u32) {}

    /// Consumes and returns `true` if the most recent mapping failure on `gpu` left newly written
    /// PTEs installed in an active address space because rollback TLB invalidation could not be
    /// confirmed.
    fn take_last_map_unconfirmed(&mut self, _gpu: u32) -> bool {
        self.last_map_unconfirmed()
    }

    /// Consumes and returns `true` if the most recent mapping failure on `gpu` wrote at least one
    /// PTE before failing (even when prefix rollback succeeded and cleared/sparsified those PTEs
    /// instead of restoring a prior live mapping).
    fn take_last_map_touched_ptes(&mut self, _gpu: u32) -> bool {
        false
    }

    /// Returns `true` if the most recent mapping failure left newly written PTEs installed in an
    /// active address space because rollback TLB invalidation could not be confirmed.
    fn last_map_unconfirmed(&self) -> bool {
        false
    }

    /// Returns the shared OS page-allocation token backing GSP-RM's `RM_USER_SHARED_DATA`
    /// (`0x00de`) telemetry buffer on `gpu`, if a live GSP session owns one.
    fn user_shared_data_backing(&self, _gpu: u32) -> Option<u64> {
        None
    }

    /// Returns `true` if `gpu` may still have an active hardware/GSP address space whose PTEs are
    /// live. Conservative by default (`true`) so failed unmaps keep backing pinned unless an engine
    /// explicitly confirms page tables are torn down.
    fn address_space_active(&self, _gpu: u32) -> bool {
        true
    }

    /// Returns `true` when this `Engine` implementation represents a real hardware/pool engine
    /// capable of verifying GPU address-space liveness (false for `NoEngine`).
    fn has_engine(&self) -> bool {
        true
    }

    /// Binds a display `NV01_CONTEXT_DMA` (`0x0002`) onto a display channel / NvDisplay
    /// object (`NV_ESC_RM_BIND_CONTEXT_DMA`, `0x59`) in the GPU's hardware display runtime.
    ///
    /// Defaults to `status::NOT_SUPPORTED` when no display-bind writer is active for `gpu`
    /// so RMAPI never reports `OK` without completing the hardware bind.
    fn bind_display_context_dma(
        &mut self,
        _gpu: u32,
        _client: u32,
        _channel: u32,
        _ctx_dma: u32,
    ) -> NvStatus {
        status::NOT_SUPPORTED
    }
}

/// What a teardown does with scrub-on-free. Stock waits in `scrubberDestruct`,
/// then `scrubberConstruct` runs again on the next scheduling enable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrubRelease {
    /// The client may still be writing. Leave the spans and fail allocs closed.
    Hold,
    /// The wait finished and the client stopped. The next boot may arm.
    Rearm,
    /// A free was not confirmed scrubbed. Stay on the synchronous path this load.
    Close,
}

/// `waited` is the destruct wait, not merely "retire returned". A client that is
/// still live is a hold even when the wait itself returned.
pub fn scrub_release(waited: bool, client_stopped: bool) -> ScrubRelease {
    if !client_stopped {
        ScrubRelease::Hold
    } else if waited {
        ScrubRelease::Rearm
    } else {
        ScrubRelease::Close
    }
}

/// `failed`: the channel is already dead, so this teardown did not wait on it.
/// `can_wait`: it was active, the ring was live, and a push had been submitted.
/// `wait_ok`: that wait reached the last submit. Otherwise nothing was submitted.
#[inline]
pub fn scrub_destruct_waited(failed: bool, can_wait: bool, wait_ok: bool) -> bool {
    if failed {
        false
    } else if can_wait {
        wait_ok
    } else {
        true
    }
}

/// Applies [`scrub_release`] to the span table. `reached` is the semaphore sampled
/// before retire. `None` means the channel was not running, so no span is reached.
#[inline(never)]
pub fn apply_scrub_release_table<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    gpu: u32,
    waited: bool,
    client_stopped: bool,
    reached: Option<u32>,
    zero: &mut dyn FnMut(u64, u64) -> bool,
) {
    match scrub_release(waited, client_stopped) {
        ScrubRelease::Hold => {
            let _ = memory.hold_video(gpu);
        }
        ScrubRelease::Rearm => {
            let zeroed = memory.sync_zero_unreached(gpu, reached, zero);
            if zeroed {
                memory.drop_scrub_channel(gpu);
            } else {
                let _ = memory.hold_video(gpu);
            }
        }
        ScrubRelease::Close => {
            // Teardown: no later call on this channel would finish a partial zero.
            let zeroed = memory.sync_zero_pending(gpu, u64::MAX, zero);
            memory.disarm_scrub(gpu);
            if !zeroed {
                let _ = memory.hold_video(gpu);
            }
        }
    }
}

/// Zeros spans parked after a drop. False: the zero failed and the gpu is closed,
/// so the next boot must not arm.
#[inline(never)]
pub fn prepare_dropped_boot<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    gpu: u32,
    zero: &mut dyn FnMut(u64, u64) -> bool,
) -> bool {
    if !memory.scrub_dropped(gpu) {
        return true;
    }
    if !memory.sync_zero_parked(gpu, zero) {
        memory.disarm_scrub(gpu);
        return false;
    }
    memory.clear_scrub_dropped(gpu);
    true
}

/// Zeros every free frame of `gpu`'s client heap once per load, and again after the gpu
/// is removed and bound again or suspended and resumed, before the first Clean grant. A
/// new table has no record of what an earlier load, another driver, or a never-armed gpu
/// left in VRAM, and a rebound or resumed card may have been written while away. Stock
/// does not zero at load; this does, so a reload, a rebind or a resume cannot hand that
/// data out as Clean.
///
/// Each free gap goes to `submit`, which queues it on the copy engine and passes each
/// chunk to `note`. A noted chunk is a SCRUBBING span, so an alloc waits only for the
/// seq that zeros its frames. Live objects are skipped. False: the gpu is closed and
/// stays on the Fallback path for this load. The caller stops the copy engine.
#[inline(never)]
pub fn zero_client_heap<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    gpu: u32,
    heap: memory::VideoRegion,
    submit: &mut dyn FnMut(u64, u64, &mut dyn FnMut(u64, u64, u32) -> bool) -> bool,
) -> bool {
    if memory.heap_zeroed(gpu) {
        return true;
    }
    let mut from = heap.base;
    let queued = loop {
        let gap = match memory.free_video_gap(gpu, heap, from) {
            Ok(Some(gap)) => gap,
            Ok(None) => break true,
            Err(_) => break false,
        };
        // A frame a dynamic BAR1 translation still reaches is left for its own release.
        let run = match memory.clip_pinned(gpu, gap) {
            Some(run) => run,
            None => match gap.last.checked_add(1) {
                Some(next) if gap.last < heap.last => {
                    from = next;
                    continue;
                }
                _ => break true,
            },
        };
        let len = run.last - run.base + 1;
        if !submit(run.base, len, &mut |base, len, seq| {
            memory.mark_scrubbing(gpu, base, len, seq)
        }) {
            break false;
        }
        match run.last.checked_add(1) {
            Some(next) if run.last < heap.last => from = next,
            _ => break true,
        }
    };
    if queued && memory.note_heap_zeroed(gpu) {
        return true;
    }
    memory.disarm_scrub(gpu);
    false
}

/// What [`settle_scrub_fault`] did with a stopped scrubber.
pub(crate) enum ScrubSettle {
    /// No fault. The caller keeps the current scrub state.
    Clear,
    /// The client may still be writing, or a pending span could not be zeroed.
    Held,
    /// Pending spans were zeroed. The gpu is re-armed, or on the synchronous path.
    Ready,
}

/// Consumes one scrub fault. A clean stop is CPU-zeroed and re-armed. An unclean
/// client is held and not zeroed: the CE may still be writing those frames.
#[inline(never)]
pub(crate) fn settle_scrub_fault<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
) -> ScrubSettle {
    match engine.video_scrub_take_fault(gpu) {
        Some(false) => {
            let _ = memory.hold_video(gpu);
            ScrubSettle::Held
        }
        Some(true) => finish_stopped_scrubber(memory, engine, gpu),
        None => release_held_or_parked(memory, engine, gpu),
    }
}

/// A failed recovery zero stays held with its spans. The next alloc or free tries
/// the zero again. When the CE channel is still active, only parked spans are
/// CPU-zeroed here so live in-flight `SCRUBBING` spans are never dropped under the CE.
#[inline(never)]
fn release_held_or_parked<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
) -> ScrubSettle {
    let held = memory.video_held(gpu);
    if held && !engine.video_scrub_active(gpu) {
        return finish_stopped_scrubber(memory, engine, gpu);
    }
    if !held && !memory.has_parked(gpu) {
        return ScrubSettle::Clear;
    }
    let zeroed = memory.sync_zero_parked(gpu, &mut |base, len| {
        engine.video_scrub_sync_zero(gpu, base, len) == status::OK
    });
    if !zeroed {
        let _ = memory.hold_video(gpu);
        return ScrubSettle::Held;
    }
    if held {
        memory.clear_video_hold(gpu);
    }
    ScrubSettle::Clear
}

/// CPU-zero work [`finish_stopped_scrubber`] does per call, under the RM node lock.
/// Right after a load the pending spans can be the whole client heap.
// ponytail: a fixed byte budget, not a time budget. 256 MiB is about a second through
// the PRAMIN window; a dead CE then fails allocs for heap/256 MiB calls before re-arm.
// Upgrade path: re-arm first and resubmit the spans to the new channel.
pub const RECOVERY_ZERO_BYTES: u64 = 256 << 20;

/// CPU-zero the pending spans, then bring the copy channel back. Each call zeros at
/// most [`RECOVERY_ZERO_BYTES`] and holds the gpu until every span is zeroed; the next
/// alloc or free goes on. A failed zero leaves the span and holds the gpu. A failed
/// re-arm drops the gpu onto the synchronous path and does not hold a stopped client.
#[inline(never)]
fn finish_stopped_scrubber<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
) -> ScrubSettle {
    let zeroed = memory.sync_zero_pending(gpu, RECOVERY_ZERO_BYTES, &mut |base, len| {
        engine.video_scrub_sync_zero(gpu, base, len) == status::OK
    });
    if !zeroed {
        let _ = memory.hold_video(gpu);
        return ScrubSettle::Held;
    }
    if !memory.scrub_closed(gpu) && engine.video_scrub_rearm(gpu) {
        let _ = memory.arm_scrub(gpu);
        memory.clear_video_hold(gpu);
    } else {
        memory.disarm_scrub(gpu);
        memory.clear_video_hold(gpu);
    }
    ScrubSettle::Ready
}

/// Submits one freed VRAM span. When the CE scrubber is active, `note` records each
/// chunk as SCRUBBING. False: the channel is down, or a note failed after one retire.
/// A submit the channel refused while staying up is sync-zeroed here.
#[inline(never)]
pub fn release_video_scrub(
    engine: &mut dyn Engine,
    gpu: u32,
    base: u64,
    len: u64,
    note: &mut dyn FnMut(u64, u64, u32) -> bool,
) -> bool {
    if len == 0 {
        return true;
    }
    if !engine.video_scrub_active(gpu) {
        engine.async_scrub_video_memory(gpu, base, len);
        return true;
    }
    if !engine.video_scrub_submit(gpu, base, len) {
        if engine.video_scrub_active(gpu) {
            return engine.video_scrub_sync_zero(gpu, base, len) == status::OK;
        }
        return false;
    }
    let n = engine.video_scrub_chunks(gpu);
    let mut i = 0;
    while i < n {
        let (chunk_base, chunk_len, seq) = engine.video_scrub_chunk(gpu, i);
        if chunk_len != 0 && !note(chunk_base, chunk_len, seq) {
            if engine.video_scrub_active(gpu) {
                engine.video_scrub_retire(gpu);
            }
            return false;
        }
        i += 1;
    }
    true
}

/// A free that cannot be zeroed now: the client may still be writing, or a zero
/// failed. Hold the gpu and park every piece, so recovery zeros them before the
/// next grant. A piece a dynamic BAR1 translation still reaches is pinned, not
/// parked: recovery must not zero it while the translation is live (R2 MED-2).
/// A record that does not land closes the gpu, so a later arm cannot grant those
/// frames Clean.
#[inline(never)]
fn note_blocked_free<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &dyn Engine,
    gpu: u32,
    offset: u64,
    bytes: u64,
    scatter_id: u32,
) {
    let _ = memory.hold_video(gpu);
    let Ok(n) = memory.stage_video_extents(offset, bytes, scatter_id) else {
        memory.disarm_scrub(gpu);
        return;
    };
    // The client may still be writing, so this is not zeroed now. Park every
    // piece. A live semaphore must not retire it: that seq is a push this free
    // did not submit, and a later Rearm would drop a non-parked span.
    let mut i = 0;
    while i < n {
        let ext = memory.staged_video_extent(i);
        let len = ext.last.saturating_sub(ext.base).saturating_add(1);
        let landed = if engine.bar1_pins_overlap_vram(gpu, ext.base, ext.last) {
            memory.mark_pinned(gpu, ext.base, len)
        } else {
            memory.mark_parked(gpu, ext.base, len)
        };
        if !landed {
            memory.disarm_scrub(gpu);
            return;
        }
        i += 1;
    }
}

/// Scrub-on-free for every physical piece of a freed video backing.
#[inline(never)]
pub fn scrub_freed_video<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
    offset: u64,
    bytes: u64,
    scatter_id: u32,
) {
    if bytes == 0 {
        return;
    }
    // Settle before collect. A free during a hold is parked, not named by the
    // live semaphore. Collecting first would drop a span this free did not submit.
    if matches!(settle_scrub_fault(memory, engine, gpu), ScrubSettle::Held) {
        note_blocked_free(memory, engine, gpu, offset, bytes, scatter_id);
        return;
    }
    if let Some(done) = engine.video_scrub_sample(gpu) {
        memory.collect_scrubbed(gpu, done);
    }
    let staged = memory.stage_video_extents(offset, bytes, scatter_id);
    let Ok(n) = staged else {
        // The pieces have no names. Do not re-arm: a Clean grant would skip the zero.
        if engine.video_scrub_active(gpu) {
            engine.video_scrub_retire(gpu);
        }
        match engine.video_scrub_take_fault(gpu) {
            Some(false) => {
                // Keep scrubbing permanently closed so a later recovery cannot re-arm
                // and grant unrecorded freed frames as Clean (CWE-226).
                memory.close_scrub_permanently(gpu);
                let _ = memory.hold_video(gpu);
            }
            _ => {
                memory.disarm_scrub(gpu);
                memory.clear_video_hold(gpu);
            }
        }
        return;
    };
    let mut i = 0;
    let mut channel_down = false;
    while i < n {
        let ext = memory.staged_video_extent(i);
        let len = ext.last.saturating_sub(ext.base).saturating_add(1);
        if len != 0 && engine.bar1_pins_overlap_vram(gpu, ext.base, ext.last) {
            // A dynamic BAR1 translation still reaches this piece (#1272). It is not
            // zeroed now and not granted: the span occupies until `release_unpinned`
            // sees the pin gone. A mark that does not land closes the gpu.
            if !memory.mark_pinned(gpu, ext.base, len) {
                memory.disarm_scrub(gpu);
                return;
            }
            i += 1;
            continue;
        }
        // Closed: the CE must not be submitted, retired, and rebuilt on this free.
        // A Fallback zero may already have brought that channel up.
        if engine.video_scrub_active(gpu) && !memory.scrub_closed(gpu) {
            if !release_video_scrub(engine, gpu, ext.base, len, &mut |base, len, seq| {
                memory.mark_scrubbing(gpu, base, len, seq)
            }) {
                if engine.video_scrub_sync_zero(gpu, ext.base, len) != status::OK {
                    // One piece failed. Park the whole free. A mark that does not
                    // land closes the gpu, so a later piece cannot come back Clean.
                    note_blocked_free(memory, engine, gpu, offset, bytes, scatter_id);
                    return;
                }
                channel_down = true;
            }
        } else if memory.scrub_armed(gpu) || memory.scrub_closed(gpu) {
            // Armed and down: the inactive submit path is a no-op, so this piece
            // is CPU-zeroed. Closed: same zero, and no channel rebuild. A failed
            // zero on a closed gpu is not recorded (the gpu is not armed); the
            // alloc path still zeros that frame. A failed zero while armed parks
            // every piece. A mark that does not land closes the gpu.
            if len != 0 && engine.video_scrub_sync_zero(gpu, ext.base, len) != status::OK {
                if memory.scrub_armed(gpu) {
                    note_blocked_free(memory, engine, gpu, offset, bytes, scatter_id);
                }
                return;
            }
            channel_down = memory.scrub_armed(gpu);
        } else if memory.scrub_dropped(gpu) {
            // Dropped this load, and the GPU object is gone, so this free cannot
            // be zeroed yet. Park it for the next boot. A never-armed pre-GSP gpu
            // is not dropped and keeps the async path below.
            if len != 0 && !memory.mark_parked(gpu, ext.base, len) {
                memory.disarm_scrub(gpu);
                return;
            }
        } else {
            engine.async_scrub_video_memory(gpu, ext.base, len);
        }
        i += 1;
    }
    if channel_down {
        let _ = settle_scrub_fault(memory, engine, gpu);
    }
}

/// Retries the deferred dynamic BAR1 unmaps of `gpu`, then frees every pinned span whose
/// translation is gone through the same path as a fresh free (#1272): a CE scrub when
/// armed, a CPU zero when the channel is down, the async hook on the synchronous path.
/// A span still pinned stays. Runs before a grant, where stock retries the unmaps.
#[inline(never)]
pub fn release_unpinned<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
) {
    engine.retry_bar1_pending_unmaps(gpu);
    let mut from = 0;
    while let Some((slot, ext)) = memory.next_pinned_span(gpu, from) {
        from = slot + 1;
        if engine.bar1_pins_overlap_vram(gpu, ext.base, ext.last) {
            continue;
        }
        memory.clear_scrub_span(slot);
        let len = ext.last.saturating_sub(ext.base).saturating_add(1);
        scrub_freed_video(memory, engine, gpu, ext.base, len, 0);
    }
}

/// Final release of a video backing: scrub, then drop its scatter chain.
/// Other backings are left to the caller.
pub fn release_video_final<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
    backing: Backing,
) {
    let Backing::Video {
        offset,
        bytes,
        scatter_id,
        ..
    } = backing
    else {
        return;
    };
    scrub_freed_video(memory, engine, gpu, offset, bytes, scatter_id);
    memory.release_video_scatter(backing);
}

/// [`release_video_final`] once no live memory handle or export pin still holds
/// `(gpu, backing)`. True when nothing held it.
pub fn release_video_if_unreferenced<A: RmAlloc>(
    memory: &mut memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
    backing: Backing,
) -> bool {
    if memory.has_backing_ref(gpu, backing) {
        return false;
    }
    release_video_final(memory, engine, gpu, backing);
    true
}

/// Synchronous zero of every physical piece of a granted video range for `pte_kind`.
pub fn zero_granted_video<A: RmAlloc>(
    memory: &memory::Table<A>,
    engine: &mut dyn Engine,
    gpu: u32,
    video: &memory::Video,
    pte_kind: u8,
) -> Result<(), NvStatus> {
    memory.visit_video_extents(video.offset, video.size, video.scatter_id, |ext| {
        let len = ext.last.saturating_sub(ext.base).saturating_add(1);
        let st = engine.scrub_video_memory_for_kind(gpu, ext.base, len, pte_kind);
        if st == status::OK {
            Ok(())
        } else {
            Err(st)
        }
    })
}

/// No GPU side: every hook keeps its default, the scrub and maps succeed without effect.
pub struct NoEngine;
impl Engine for NoEngine {
    fn has_engine(&self) -> bool {
        false
    }
    fn scrub_video_memory_for_kind(&mut self, _: u32, _: u64, _: u64, _: u8) -> NvStatus {
        status::OK
    }
    fn map_default_sysmem(&mut self, _: u32, _: u64, _: u64, _: u64, _: u64, _: bool) -> NvStatus {
        status::OK
    }
    fn map_default_vram(&mut self, _: u32, _: u64, _: u64, _: u64, _: u8) -> NvStatus {
        status::OK
    }
    fn unmap_default_vram_checked(&mut self, _: u32, _: u64, _: u64, _: bool) -> NvStatus {
        status::NOT_SUPPORTED
    }
    fn address_space_active(&self, _: u32) -> bool {
        false
    }
}

/// The page directory the owner of an externally owned address space registered
/// (`gvaspaceExternalRootDirCommit` `_nv034568rm`, reached from 0x801813 and from
/// `rm_gpu_ops_set_page_directory`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageDir {
    /// Physical address of the root directory (4 KiB aligned).
    pub address: u64,
    pub entries: u32,
    /// System memory (coherent) instead of video memory.
    pub sysmem: bool,
}

/// 0x80170d `NV0080_CTRL_CMD_FIFO_GET_CHANNELLIST` (`_nv022183rm`) for handles the node does
/// not hold a channel for: every listed handle reads back as [`INVALID_CHANNEL`].
pub fn channel_list(params: &mut [u8], nested: &mut [u8]) -> NvStatus {
    if params.len() < 4 {
        return status::INVALID_PARAM_STRUCT;
    }
    let count = crate::le::idx::u32(params, 0) as usize;
    if count == 0 {
        // embedded_param_copy.c: rmapiParamsAcquire on paramCopies[0]
        // (pChannelHandleList) zeroes the pointer before returning INVALID_ARGUMENT.
        if params.len() >= 16 {
            crate::le::idx::zero(&mut params[8..16]);
        }
        return status::INVALID_ARGUMENT;
    }
    if count
        .checked_mul(4)
        .is_none_or(|bytes| nested.len() < bytes)
    {
        // The adapter did not provide the nested buffers.
        return status::NOT_SUPPORTED;
    }
    for index in 0..count {
        crate::le::idx::put_u32(nested, 4 * index, INVALID_CHANNEL);
    }
    status::OK
}

/// 0x20801218 `NV2080_CTRL_CMD_GR_GET_CTX_BUFFER_SIZE` (16 bytes: hChannel,
/// totalBufferSize) for a handle that is not a channel the node holds (CliGetKernelChannel):
/// `exists` tells whether the handle names another object of the client.
pub fn context_buffer_size(params: &[u8], exists: bool) -> NvStatus {
    if params.len() < 16 {
        return status::INVALID_PARAM_STRUCT;
    }
    if exists {
        status::INVALID_CHANNEL
    } else {
        status::OBJECT_NOT_FOUND
    }
}

/// 0x2080012b `NV2080_CTRL_CMD_GPU_PROMOTE_CTX` (`_nv057863rm` -> `_nv033820rm`, 560 bytes):
/// the entry checks, then the channel or group lookup, which finds nothing in the node.
pub fn promote_ctx(params: &[u8]) -> NvStatus {
    if params.len() < 560 {
        return status::INVALID_ARGUMENT;
    }
    let entry_count = crate::le::idx::u32(params, 40) as usize;
    if entry_count == 0 || entry_count > PROMOTE_MAX_ENTRIES {
        return status::INVALID_ARGUMENT;
    }
    for i in 0..entry_count {
        let base = 48 + 32 * i;
        let (initialize, nonmapped) = (params[base + 30] != 0, params[base + 31] != 0);
        if nonmapped && !initialize {
            return status::INVALID_ARGUMENT;
        }
    }
    status::OBJECT_NOT_FOUND
}

/// 0x2080012c `NV2080_CTRL_CMD_GPU_EVICT_CTX` (`_nv057781rm` -> `_nv033786rm`, 20 bytes): the
/// channel or group lookup, which finds nothing in the node.
pub fn evict_ctx(params: &[u8]) -> NvStatus {
    if params.len() < 20 {
        return status::INVALID_ARGUMENT;
    }
    status::OBJECT_NOT_FOUND
}
