//! `rmapi::channel::Engine` provider for the RM API node.
//!
//! TU102 runs every channel, context and video-memory operation through GSP-RM
//! (`gsp_route`), so no native FIFO/PGRAPH runtime sits behind this provider: the
//! channel-side hooks report the GPU absent, and the memory-side hooks forward to the
//! GSP route's VAS roots, scrubber and BAR1 pinning.
use nv_rs_abi::NvStatus;
use nv_rs_core::rmapi::channel::{
    ContextBuffer, Engine, GrObject, Instance, KernelIds, Phase, PromoteEntry, RamfcPolicy,
    RunlistOwner, CONTEXT_BUFFERS, RUNQUEUES,
};
use nv_rs_core::rmapi::status;

/// Stateless `Engine` the RM API node dispatches into.
pub struct RmapiEngine;

impl RmapiEngine {
    pub const fn new() -> Self {
        Self
    }
}

/// Whether `pdb_phys` names a page directory the GSP route can map into: the default
/// address space (`0`) or a VAS root GSP-RM allocated on `gpu`.
fn gsp_pdb_ok(gpu: u32, pdb_phys: u64) -> bool {
    #[cfg(not(nv_rs_edu_guest))]
    {
        pdb_phys == 0 || crate::gsp_route::ga10x_has_vas_root(gpu, pdb_phys)
    }
    #[cfg(nv_rs_edu_guest)]
    {
        let _ = gpu;
        pdb_phys == 0
    }
}

impl Engine for RmapiEngine {
    fn present(&self, _gpu: u32) -> bool {
        false
    }

    fn kernel_ids(&mut self, _gpu: u32) -> KernelIds {
        KernelIds {
            channel_blocks: 0,
            groups: 0,
            channels: 0,
        }
    }

    fn engine_runlist(&mut self, _gpu: u32, _engine: u32) -> Option<u32> {
        None
    }

    fn ramfc_policy(&mut self, _gpu: u32) -> RamfcPolicy {
        RamfcPolicy {
            flag_3f9: false,
            engine_mode_84c: Some(2),
            subdevice: 0,
        }
    }

    fn timestamp(&mut self, _gpu: u32) -> [u32; 2] {
        [0, 0]
    }

    fn dummy_page(&mut self, _gpu: u32) -> Option<u64> {
        None
    }

    fn method_buffers_alloc(
        &mut self,
        _gpu: u32,
        _group: u32,
    ) -> Result<[u64; RUNQUEUES], NvStatus> {
        Err(status::INVALID_STATE)
    }

    fn method_buffers_free(&mut self, _gpu: u32, _group: u32) {}

    fn method_buffers_reuse(&mut self, _gpu: u32, _buffers: [u64; RUNQUEUES]) {}

    fn instance_alloc(&mut self, _gpu: u32, _channel: u32) -> Result<Instance, NvStatus> {
        Err(status::INVALID_STATE)
    }

    fn instance_free(&mut self, _gpu: u32, _channel: u32, _instance: Instance) {}

    fn channel_retired(&mut self, _gpu: u32) {
        #[cfg(all(not(nv_rs_edu_guest), not(feature = "host")))]
        crate::uvm_interface_ffi::notify_backing_retirement();
    }

    fn instance_begin(&mut self, _gpu: u32, _instance: Instance, _phase: Phase) -> NvStatus {
        status::INVALID_STATE
    }

    fn instance_end(&mut self, _gpu: u32, _instance: Instance, _phase: Phase) {}

    fn instance_zero(
        &mut self,
        _gpu: u32,
        _instance: Instance,
        _offset: u32,
        _bytes: u32,
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn instance_write(
        &mut self,
        _gpu: u32,
        _instance: Instance,
        _words: &[(u32, u32)],
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn instance_write64(
        &mut self,
        _gpu: u32,
        _instance: Instance,
        _offset: u32,
        _value: u64,
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn instance_flush(&mut self, _gpu: u32, _instance: Instance) {}

    fn instance_modify(
        &mut self,
        _gpu: u32,
        _instance: Instance,
        _offset: u32,
        _clear: u32,
        _set: u32,
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn userd_clear(&mut self, _gpu: u32, _address: u64, _bytes: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn bind(&mut self, _gpu: u32, _channel: u32, _word: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn enable(&mut self, _gpu: u32, _channel: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn disable(&mut self, _gpu: u32, _channel: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn channel_idle(&mut self, _gpu: u32, _channel: u32) {}

    fn unbind(&mut self, _gpu: u32, _channel: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn channel_status(&mut self, _gpu: u32, _channel: u32) -> u32 {
        0
    }

    fn bus_flush(&mut self, _gpu: u32) {}

    fn runlist_flush(&mut self, _gpu: u32) {}

    fn runlist_begin(&mut self, _gpu: u32, _runlist: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn runlist_wait(&mut self, _gpu: u32, _runlist: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn runlist_prefix_entries(&self, _gpu: u32, _runlist: u32) -> usize {
        0
    }

    fn runlist_max_entries(&self, _gpu: u32) -> usize {
        0x2_0000 / 16
    }

    fn runlist_group(&mut self, _gpu: u32, _header: [u32; 4]) -> NvStatus {
        status::INVALID_STATE
    }

    fn runlist_channel(&mut self, _gpu: u32, _entry: [u32; 4]) -> NvStatus {
        status::INVALID_STATE
    }

    fn runlist_submit(&mut self, _gpu: u32, _runlist: u32) -> NvStatus {
        status::INVALID_STATE
    }

    fn timeslice_fields(&mut self, _gpu: u32, _microseconds: u64) -> Result<(u8, u8), NvStatus> {
        Err(status::INVALID_STATE)
    }

    fn set_timeslice(
        &mut self,
        _gpu: u32,
        _runlist: Option<u32>,
        _group: u32,
        _microseconds: u64,
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn preempt_group(
        &mut self,
        _gpu: u32,
        _group: u32,
        _wait: bool,
        _timeout_us: Option<u32>,
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn rc_recover_preempt_timeout(
        &mut self,
        _gpu: u32,
        _runlist: u32,
        _allow_shared_gr_reset: bool,
    ) -> bool {
        false
    }

    fn gr_reset_in_flight(&self, _gpu: u32) -> bool {
        false
    }

    fn video_notify_begin(&mut self, _gpu: u32, _address: u64, _size: u64) -> NvStatus {
        status::INVALID_STATE
    }

    fn video_notify_write(
        &mut self,
        _gpu: u32,
        _address: u64,
        _offset: u64,
        _bytes: &[u8],
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn video_notify_end(&mut self, _gpu: u32, _address: u64) {}

    fn video_object_alloc(
        &mut self,
        _gpu: u32,
        _channel: u32,
        _runlist: u32,
        _instance: Instance,
        _class: u32,
    ) -> NvStatus {
        status::OK
    }
    fn gr_object_alloc(&mut self, _gpu: u32, _object: &GrObject) -> NvStatus {
        status::INVALID_STATE
    }

    fn gr_object_free(&mut self, _gpu: u32, _object: &GrObject) {}

    fn gr_context_buffers(
        &mut self,
        _gpu: u32,
        _group: u32,
        _buffers: &mut [ContextBuffer; CONTEXT_BUFFERS],
    ) -> Result<usize, NvStatus> {
        Err(status::INVALID_STATE)
    }

    fn promote_ctx(
        &mut self,
        _gpu: u32,
        _group: u32,
        _channel: u32,
        _instance: Instance,
        _entries: &[PromoteEntry],
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn evict_ctx(
        &mut self,
        _gpu: u32,
        _group: u32,
        _channel: u32,
        _instance: Instance,
    ) -> NvStatus {
        status::INVALID_STATE
    }

    fn scrub_video_memory(
        &mut self,
        gpu: u32,
        offset: u64,
        bytes: u64,
        runlists: &dyn RunlistOwner,
    ) -> NvStatus {
        self.scrub_video_memory_for_kind(gpu, offset, bytes, 0, runlists)
    }

    fn scrub_video_memory_for_kind(
        &mut self,
        gpu: u32,
        offset: u64,
        bytes: u64,
        pte_kind: u8,
        _runlists: &dyn RunlistOwner,
    ) -> NvStatus {
        if bytes == 0 {
            return status::OK;
        }
        let clear_cbc = nv_rs_core::rmapi::memory::is_turing_compressible_kind(pte_kind);
        #[cfg(not(nv_rs_edu_guest))]
        if !clear_cbc {
            match crate::gsp_route::zero_video(gpu, offset, bytes) {
                Some(true) => return status::OK,
                Some(false) => return NvStatus(0x65), // NV_ERR_TIMEOUT
                None => {}
            }
        }
        if clear_cbc {
            return status::NOT_SUPPORTED;
        }
        #[cfg(nv_rs_edu_guest)]
        {
            status::OK
        }
        #[cfg(not(nv_rs_edu_guest))]
        {
            status::INVALID_STATE
        }
    }

    /// Background scrub-on-free hook: no runtime engine has a background scrubber.
    fn async_scrub_video_memory(&mut self, gpu: u32, offset: u64, bytes: u64) {
        let _ = (gpu, offset, bytes);
    }

    fn video_scrub_active(&mut self, gpu: u32) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return crate::gsp_route::scrub_active(gpu);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = gpu;
            false
        }
    }

    fn video_scrub_submit(&mut self, gpu: u32, offset: u64, bytes: u64) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return crate::gsp_route::scrub_submit(gpu, offset, bytes);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = (gpu, offset, bytes);
            false
        }
    }

    fn video_scrub_chunks(&mut self, gpu: u32) -> usize {
        #[cfg(not(nv_rs_edu_guest))]
        {
            let _ = gpu;
            return crate::gsp_route::scrub_chunks();
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = gpu;
            0
        }
    }

    fn video_scrub_chunk(&mut self, gpu: u32, index: usize) -> (u64, u64, u32) {
        #[cfg(not(nv_rs_edu_guest))]
        {
            let _ = gpu;
            return crate::gsp_route::scrub_chunk(index);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = (gpu, index);
            (0, 0, 0)
        }
    }

    fn video_scrub_wait(&mut self, gpu: u32, seq: u32) -> NvStatus {
        #[cfg(not(nv_rs_edu_guest))]
        {
            if crate::gsp_route::scrub_wait(gpu, seq) {
                return status::OK;
            }
            return status::INSUFFICIENT_RESOURCES;
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = (gpu, seq);
            status::OK
        }
    }

    fn video_scrub_retire(&mut self, gpu: u32) {
        #[cfg(not(nv_rs_edu_guest))]
        {
            crate::gsp_route::scrub_retire(gpu);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = gpu;
        }
    }

    fn video_scrub_sample(&mut self, gpu: u32) -> Option<u32> {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return crate::gsp_route::scrub_sample(gpu);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = gpu;
            Some(0)
        }
    }

    fn video_scrub_take_fault(&mut self, gpu: u32) -> Option<bool> {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return crate::gsp_route::scrub_take_fault(gpu);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = gpu;
            None
        }
    }

    fn video_scrub_retired_clean(&mut self, gpu: u32) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return crate::gsp_route::scrub_retired_clean(gpu);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = gpu;
            true
        }
    }

    fn video_scrub_sync_zero(&mut self, gpu: u32, offset: u64, bytes: u64) -> NvStatus {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return match crate::gsp_route::scrub_sync_zero(gpu, offset, bytes) {
                Some(true) => status::OK,
                Some(false) => NvStatus(0x65),
                None => status::NOT_SUPPORTED,
            };
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = (gpu, offset, bytes);
            status::NOT_SUPPORTED
        }
    }

    fn video_scrub_rearm(&mut self, gpu: u32) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return crate::gsp_route::scrub_rearm(gpu);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = gpu;
            false
        }
    }

    fn retry_bar1_pending_unmaps(&mut self, gpu: u32) {
        #[cfg(not(nv_rs_edu_guest))]
        crate::ga10x::retry_bar1_pending_unmaps(gpu);
    }

    fn has_bar1_pinned_vram(&self, gpu: u32) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        if crate::ga10x::has_bar1_pinned_vram(gpu) {
            return true;
        }
        false
    }

    fn visit_bar1_pinned_vram(&self, gpu: u32, visit: &mut dyn FnMut(u64, u64) -> bool) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        if !crate::ga10x::visit_bar1_pinned_vram(gpu, visit) {
            return false;
        }
        true
    }

    fn p2p_mailbox_setup(
        &mut self,
        gpu_a: u32,
        bar0_a: u64,
        bar1_a: u64,
        gpu_b: u32,
        bar0_b: u64,
        bar1_b: u64,
    ) -> Option<(u8, u8)> {
        let _ = (gpu_a, bar0_a, bar1_a, gpu_b, bar0_b, bar1_b);
        None
    }

    fn p2p_mailbox_teardown(&mut self, gpu_a: u32, gpu_b: u32) {
        let _ = (gpu_a, gpu_b);
    }

    fn default_page_dir(&mut self, _gpu: u32) -> Option<u64> {
        None
    }

    fn map_default_sysmem(
        &mut self,
        _gpu: u32,
        _va: u64,
        _os_token: u64,
        _start_page: u64,
        _page_count: u64,
        _read_only: bool,
    ) -> NvStatus {
        status::OK
    }

    fn map_default_vram(
        &mut self,
        _gpu: u32,
        _va: u64,
        _vram_phys: u64,
        _size: u64,
        _pte_kind: u8,
    ) -> NvStatus {
        status::OK
    }

    fn unmap_default_vram(&mut self, _gpu: u32, _va: u64, _size: u64) {}

    fn unmap_default_vram_checked(
        &mut self,
        gpu: u32,
        va: u64,
        size: u64,
        restore_sparse: bool,
    ) -> NvStatus {
        if size == 0 {
            return status::OK;
        }
        #[cfg(not(nv_rs_edu_guest))]
        {
            if crate::gsp_route::take_pre_unmapped_dma(gpu, 0, 0, va, size) {
                return status::OK;
            }
            if let Some(st) =
                crate::gsp_route::ga10x_unmap_default_root(gpu, va, size, restore_sparse)
            {
                return st;
            }
        }
        // Fail closed when GSP-RM did not retire these PTEs.
        status::NOT_SUPPORTED
    }

    fn defers_dma_map_commit(&self, gpu: u32) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        {
            crate::gsp_route::ga10x_gpu(gpu)
        }
        #[cfg(nv_rs_edu_guest)]
        {
            false
        }
    }

    fn prepare_space_map(&mut self, gpu: u32, pdb_phys: u64, va: u64, size: u64) -> NvStatus {
        let _ = (va, size);
        if !gsp_pdb_ok(gpu, pdb_phys) {
            return status::NOT_SUPPORTED;
        }
        status::OK
    }

    fn finish_space_map(&mut self, _gpu: u32, _pdb_phys: u64, _commit: bool) {}

    fn unmap_space(&mut self, gpu: u32, pdb_phys: u64, va: u64, size: u64) -> NvStatus {
        self.unmap_space_checked(gpu, pdb_phys, 0, va, size, false)
    }

    fn unmap_space_checked(
        &mut self,
        gpu: u32,
        pdb_phys: u64,
        space_id: u64,
        va: u64,
        size: u64,
        restore_sparse: bool,
    ) -> NvStatus {
        if size == 0 {
            return status::OK;
        }
        #[cfg(not(nv_rs_edu_guest))]
        {
            if crate::gsp_route::take_pre_unmapped_dma(gpu, pdb_phys, space_id, va, size) {
                return status::OK;
            }
            if let Some(st) = crate::gsp_route::ga10x_unmap_root(
                gpu,
                pdb_phys,
                space_id,
                va,
                size,
                restore_sparse,
            ) {
                return st;
            }
        }
        status::NOT_SUPPORTED
    }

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
        restore_sparse: bool,
    ) -> NvStatus {
        let _ = (
            va,
            os_token,
            start_page,
            page_count,
            read_only,
            volatile,
            restore_sparse,
        );
        if !gsp_pdb_ok(gpu, pdb_phys) || !nv_rs_core::rmapi::memory::sysmem_map_kind_ok(pte_kind) {
            return status::NOT_SUPPORTED;
        }
        status::OK
    }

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
        restore_sparse: bool,
    ) -> NvStatus {
        let _ = (
            va,
            vram_phys,
            size,
            pte_kind,
            read_only,
            volatile,
            restore_sparse,
        );
        if !gsp_pdb_ok(gpu, pdb_phys) {
            return status::NOT_SUPPORTED;
        }
        status::OK
    }

    fn clear_last_map_unconfirmed(&mut self, _gpu: u32) {}

    fn take_last_map_unconfirmed(&mut self, _gpu: u32) -> bool {
        false
    }

    fn take_last_map_touched_ptes(&mut self, _gpu: u32) -> bool {
        false
    }

    fn last_map_unconfirmed(&self) -> bool {
        false
    }

    fn address_space_active(&self, gpu: u32) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        if crate::gsp_route::ga10x_gpu(gpu) {
            return true;
        }
        false
    }

    fn space_active(&self, gpu: u32, pdb_phys: u64, space_id: u64) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        {
            return crate::gsp_route::ga10x_space_active(gpu, pdb_phys, space_id);
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = (pdb_phys, space_id);
            false
        }
    }

    fn space_retired(&self, gpu: u32, pdb_phys: u64, space_id: u64) -> bool {
        #[cfg(not(nv_rs_edu_guest))]
        {
            crate::gsp_route::ga10x_space_retired(gpu, pdb_phys, space_id)
        }
        #[cfg(nv_rs_edu_guest)]
        {
            let _ = (gpu, pdb_phys, space_id);
            false
        }
    }
}
