//! Turing–Blackwell GSP-RM first-open entry and the PM/AER DMA-quarantine hooks.
//!
//! Pre-GSP architectures (Maxwell, Pascal, Volta) remain on the pre-GSP first-open
//! path in `adapter_start.rs`. A GSP-RM architecture, selected by
//! `BootId::from_pmc_boot(pmc_boot_0, pmc_boot_42)`, boots through the split-RM runtime
//! (`ga10x*.rs` + `gsp_route.rs`), which owns its GSP-RM session and DMA.

use core::{ffi::c_void, ptr};
use nv_rs_core::gpu::{
    chip_arch::BootId,
    gsp_boot::GspFirmwareChipFamily,
    gsp_rpc::{GspAbiVersion, DEFAULT_GSP_ABI},
};

/// PM/AER DMA quarantine levels shared with `kernel-open/nvidia/pci_driver.c`.
pub(crate) const PM_QUARANTINE_NONE: u32 = 0;
#[cfg(not(nv_rs_edu_guest))]
pub(crate) const PM_QUARANTINE_PERMANENT: u32 = 2;
#[cfg(not(nv_rs_edu_guest))]
pub(crate) const PM_QUARANTINE_BOOT_IN_PROGRESS: u32 = 3;

const NOTE_GSP_STAGE: u32 = 0x4753_0001;
const NOTE_GSP_FAMILY: u32 = 0x4753_0002;

static mut GSP_ABI: GspAbiVersion = DEFAULT_GSP_ABI;

/// Sets the `gsp_abi` module parameter's GSP-RM wire protocol ABI (`620` or `580`).
pub fn set_gsp_abi(abi: GspAbiVersion) {
    // SAFETY: written once from module init (`nv_rs_rmapi_set_gsp_abi`) before any GPU open reads it.
    unsafe {
        *ptr::addr_of_mut!(GSP_ABI) = abi;
    }
}

/// Returns the `gsp_abi` module parameter's GSP-RM wire protocol ABI.
pub fn gsp_abi() -> GspAbiVersion {
    // SAFETY: plain `Copy` read of a value only written during module init.
    unsafe { *ptr::addr_of!(GSP_ABI) }
}

unsafe extern "C" {
    fn nv_rs_bringup_note(pci: *mut c_void, code: u32, value: u32);
    #[cfg(not(test))]
    fn nv_rs_rmapi_node_lock();
    #[cfg(not(test))]
    fn nv_rs_rmapi_node_unlock();
}

#[cfg(not(test))]
pub(crate) struct NodeLockGuard;

#[cfg(not(test))]
impl NodeLockGuard {
    #[inline]
    pub(crate) fn acquire() -> Self {
        // SAFETY: takes the RM API node mutex; the guard's `Drop` releases it exactly once.
        unsafe { nv_rs_rmapi_node_lock() };
        Self
    }
}

#[cfg(not(test))]
impl Drop for NodeLockGuard {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: this guard took the node mutex in `acquire` and still holds it.
        unsafe { nv_rs_rmapi_node_unlock() };
    }
}

fn retry_dma_leases(gpu_id: u32) -> bool {
    #[cfg(not(nv_rs_edu_guest))]
    {
        let drained = crate::ga10x::retry_retained_dma(gpu_id);
        crate::rmapi_node::retire_removed_pci_engine(gpu_id) && drained
    }
    #[cfg(nv_rs_edu_guest)]
    {
        let _ = gpu_id;
        true
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn nv_rs_gpu_pm_retry_dma_leases(gpu_id: u32) -> bool {
    #[cfg(not(test))]
    let _node_guard = NodeLockGuard::acquire();
    retry_dma_leases(gpu_id)
}

/// Reports the PM/AER DMA-quarantine state for `gpu_id`:
/// - `PM_QUARANTINE_PERMANENT` (`2`) when GA10x split-RM has unresolved DMA quarantine (failed
///   teardown or skipped lost-GPU suspend teardown).
/// - `PM_QUARANTINE_BOOT_IN_PROGRESS` (`3`) while a boot frozen by a lost-GPU suspend is pending.
/// - `PM_QUARANTINE_NONE` (`0`) otherwise.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn nv_rs_gpu_pm_quarantine_state(gpu_id: u32) -> u32 {
    #[cfg(not(nv_rs_edu_guest))]
    {
        crate::ga10x::quarantine_state(gpu_id)
    }
    #[cfg(nv_rs_edu_guest)]
    {
        let _ = gpu_id;
        PM_QUARANTINE_NONE
    }
}

/// Hook invoked on lost-GPU PM suspend after PCI Bus Master revocation when hardware teardown is
/// skipped. Freezes in-progress GA10x boots until the boot owner reports whether it exposed DMA.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn nv_rs_gpu_pm_mark_suspend_teardown_skipped(gpu_id: u32) {
    #[cfg(not(test))]
    let _node_guard = NodeLockGuard::acquire();
    #[cfg(not(nv_rs_edu_guest))]
    {
        crate::ga10x::mark_suspend_teardown_skipped(gpu_id);
        // Release dynamic BAR1 VMAs/ioremap mappings and memory-table records AFTER
        // quarantining the slot (zero MMIO on a lost/AER GPU; covers AER and timeout paths
        // where `revoke_runtime_userd` or `ga10x::open` teardown did not run).
        // SAFETY: `_node_guard` holds `nv_rs_rmapi_node_lock` for this call.
        unsafe { crate::rmapi_node::release_bar1_mappings_locked(gpu_id) };
        // Lost-GPU suspend skips `nv_rs_gpu_pm_suspend_cleanup`; forget this load's
        // heap-zero record here under the node lock so a later boot zeros VRAM again.
        // SAFETY: `_node_guard` holds `nv_rs_rmapi_node_lock` for this call.
        unsafe { crate::rmapi_node::ga10x_forget_heap_zeroed(gpu_id) };
    }
    #[cfg(nv_rs_edu_guest)]
    let _ = gpu_id;
}

/// Retries releasing PCI leases from retained DMA contexts without freeing backing pages.
/// A quarantined GPU still returns `-EIO` and must keep Bus Master disabled.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn nv_rs_gpu_pm_retry_retained_cleanup(gpu_id: u32) -> i32 {
    nv_rs_gpu_pm_retry_dma_leases(gpu_id);
    if nv_rs_gpu_pm_quarantine_state(gpu_id) == PM_QUARANTINE_NONE {
        0
    } else {
        -5
    }
}

/// Forgets this load's heap zero under the node lock, for a Nested suspend that skips
/// `nv_rs_gpu_pm_suspend_cleanup`. The next boot zeros the heap again.
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn nv_rs_gpu_pm_forget_heap_zero(gpu_id: u32) {
    #[cfg(not(test))]
    let _node_guard = NodeLockGuard::acquire();
    #[cfg(not(nv_rs_edu_guest))]
    // SAFETY: `_node_guard` holds `nv_rs_rmapi_node_lock` for this call.
    unsafe {
        crate::rmapi_node::ga10x_forget_heap_zeroed(gpu_id)
    };
    #[cfg(nv_rs_edu_guest)]
    let _ = gpu_id;
}

/// Tears down any remaining GA10x GSP-RM session for `gpu_id` under `nv_rs_rmapi_node_lock`
/// during PM suspend / runtime suspend / PCI remove.
/// Returns `0` when the session stopped cleanly, or the GA10x teardown error (leaving `gpu_id`
/// quarantined for PM/AER resume).
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn nv_rs_gpu_pm_suspend_cleanup(gpu_id: u32, removing: bool) -> i32 {
    #[cfg(not(test))]
    let _node_guard = NodeLockGuard::acquire();
    #[cfg(not(nv_rs_edu_guest))]
    let ga10x_err = {
        // Release user/kernel dynamic BAR1 mappings while GSP-RM is still live (covers
        // non-parked `level < 9` opens and bounded runtime-stop timeouts) before `end()`.
        // SAFETY: `_node_guard` holds `nv_rs_rmapi_node_lock` for this call.
        unsafe { crate::rmapi_node::release_bar1_mappings_locked(gpu_id) };
        let r = crate::ga10x::end(gpu_id, removing);
        // A hibernated card may come back from another OS, a D3cold one with VRAM lost.
        // SAFETY: `_node_guard` holds `nv_rs_rmapi_node_lock` for this call.
        unsafe { crate::rmapi_node::ga10x_forget_heap_zeroed(gpu_id) };
        crate::gsp_route::forget_gpu(gpu_id, None);
        r.err().unwrap_or(0)
    };
    #[cfg(nv_rs_edu_guest)]
    let ga10x_err = 0i32;
    if removing {
        retry_dma_leases(gpu_id);
    }
    ga10x_err
}

/// Returns `true` when `boot_id` identifies a Turing–Blackwell GSP-RM architecture.
pub const fn is_gsp_rm_arch(boot_id: &BootId) -> bool {
    match boot_id.arch_family() {
        Some(family) => family.uses_gsp_rm(),
        None => false,
    }
}

/// First open of a Turing–Blackwell GSP-RM GPU: every GSP-RM family boots through the unified
/// split-RM runtime (`ga10x*.rs` + `gsp_route.rs`), which selects FWSEC+SEC2 Booter or
/// Hopper/Blackwell FMC from `fw_family.boot_mode()`.
#[inline(never)]
pub fn boot_gsp_rm(lease: &crate::gpu::GpuLease, boot_id: BootId, level: u32) -> Result<(), i32> {
    let family = boot_id.arch_family().ok_or(-95)?;
    if !family.uses_gsp_rm() {
        return Err(-95);
    }
    let fw_family = GspFirmwareChipFamily::from_boot_id(&boot_id);
    if fw_family.boot_mode().is_none() {
        return Err(-95);
    }
    let pci = lease.pci_token();
    // SAFETY: `pci` is the leased device's live adapter token.
    unsafe {
        nv_rs_bringup_note(pci, NOTE_GSP_FAMILY, fw_family as u32);
        nv_rs_bringup_note(pci, NOTE_GSP_STAGE, 1);
    }
    // Preserve software-only no-write gate when bringup=0.
    if level == 0 {
        return Err(-95);
    }
    #[cfg(not(nv_rs_edu_guest))]
    {
        crate::ga10x::open(pci, level)
    }
    #[cfg(nv_rs_edu_guest)]
    {
        Err(-95)
    }
}

#[cfg(test)]
pub(crate) fn test_quarantine_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}
