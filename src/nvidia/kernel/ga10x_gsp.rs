//! GA10x (GA102) GSP-RM 580.178.04 on real hardware: the boot and the RPC transport.
//!
//! Boot order (nouveau `ga102_gsp` / `r535_gsp_oneinit`, checked call by call against NVIDIA's open 580.178.04 kernel
//! modules on an RTX 3090): the VBIOS is read through the PROM window and FWSEC located in it; the bootloader, the
//! GSP-RM image (`.fwimage` of `gsp_ga10x.bin`, page by page under a radix3 table), the LibOS arguments and the two
//! message queues go to system memory; `GSP_SET_SYSTEM_INFO` and `SET_REGISTRY` are queued; FWSEC-FRTS runs on the
//! GSP falcon and carves WPR2; the GSP core is reset into RISC-V and Booter Load runs on SEC2 with the WPR metadata;
//! GSP-RM then runs the CPU sequencer through us and sends `GSP_INIT_DONE`. Unload: `UNLOADING_GUEST_DRIVER`,
//! FWSEC-SB, Booter Unload, then both falcons are reset before any system memory GSP-RM or the falcons used is freed.
//!
//! Turing (TU102..TU117) takes the same path with the TU102 HALs of 580.178.04 (`kgspBootstrap_TU102` is shared):
//! the falcons reset through their ENGINE register (`kflcnReset_TU102`), FWSEC (`FALCON_UCODE_DESC_V2`) runs on the
//! GSP falcon through the generic bootloader and Booter on SEC2 is written into IMEM / DMEM by the CPU
//! (`kgspExecuteHsFalcon_TU102`), and GSP-RM gets the LibOS2 heap and logs.
//!
//! The parsing and layouts are in `nv_rs_core::gpu::ga10x_gsp`; this file holds the register sequences and the
//! memory. Every caller after boot holds the RM API node's lock (rmapi_node.c), which serializes the RPCs.
use core::cell::Cell;
use core::ffi::c_void;
use core::ptr::{self, NonNull};

use crate::dma::LinuxDma;
use crate::kernel_vec::AutoKernelVec;
use crate::pci::{boot_dma_invalidated_for, BootBusMaster, ESTALE};
use nv_rs_core::dma::{Backend, Backing, DeviceMapping};
use nv_rs_core::gpu::ga10x_gsp::{self as fw, function, GSP_PAGE};
use nv_rs_core::gpu::gsp_image::GspFirmware;
use nv_rs_core::gpu::gsp_sequencer::Command;
use nv_rs_core::gpu::gsp_xid;

unsafe extern "C" {
    fn nv_rs_registry_msi_options(global: *mut *const u8, per_device: *mut *const u8) -> u32;
    fn nv_rs_pci_read32_irq(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_write32_irq(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_pci_write32_unless_suspend_revoked(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_pci_widen_dma(pci: *mut c_void, bits: u32) -> i32;
    fn nv_rs_os_busy_us(microseconds: u32);
    fn nv_rs_os_sleep_us(microseconds: u32);
    fn nv_rs_clock_monotonic_ns() -> u64;
    fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void;
    fn nv_rs_clock_store_free(pointer: *mut c_void) -> i32;
    fn nv_rs_firmware_release(handle: *mut c_void);
    fn nv_rs_provenance_begin(pci: *mut c_void, generation: u64) -> u64;
    fn nv_rs_provenance_aux(pci: *mut c_void, attempt: u64, role: u32,
                            source: u32, data: *const u8, size: usize);
    fn nv_rs_provenance_staged(pci: *mut c_void, attempt: u64, role: u32,
                               handle: *const c_void, version: *const u8, version_len: u32);
    fn nv_rs_gsp_radix3_alloc(
        pci: *mut c_void,
        fw: *const u8,
        len: usize,
        out_lvl0: *mut u64,
        out_handle: *mut *mut c_void,
    ) -> i32;
    fn nv_rs_gsp_radix3_free(handle: *mut c_void);
    fn nv_rs_gsp_radix3_abandon_pci(handle: *mut c_void);
    fn nv_rs_ga10x_note(pci: *mut c_void, what: *const u8, a: u64, b: u64, c: u64, d: u64);
    fn nv_rs_ga10x_error(pci: *mut c_void, what: *const u8, a: u64, b: u64, c: u64, d: u64);
    fn nv_rs_ga10x_text(
        pci: *mut c_void,
        what: *const u8,
        a: u32,
        b: u32,
        c: u32,
        text: *const u8,
        len: u32,
    );
    fn nv_rs_ga10x_xid(line: *const u8, len: u32);
    fn nv_rs_ga10x_cfg_read32(pci: *mut c_void, offset: u32, value: *mut u32) -> i32;
    fn nv_rs_ga10x_cfg_write32(pci: *mut c_void, offset: u32, value: u32) -> i32;
    fn nv_rs_ga10x_pci_info(pci: *mut c_void, info: *mut PciInfo) -> i32;
    fn nv_rs_ga10x_fill_acpi_sysinfo(pci: *mut c_void, sysinfo: *mut u8, len: u32);
    fn nv_rs_unlock_ada_tensor() -> bool;
    fn nv_rs_ada_tensor_unlock_log(gpu_id: u32, status: u8, plm: u32, ss0: u32, ss1: u32);
    fn nv_rs_pci_gpu_id(pci: *mut c_void) -> u32;
    fn nv_rs_rmapi_set_tensor_fp32_rate(gpu_id: u32, rate: u8);
    fn nv_rs_dyn_bar1_p2p() -> bool;
    fn nv_rs_unpriv_profiling() -> bool;
    fn nv_rs_disable_ecc() -> bool;
    fn nv_rs_pci_relaxed_ordering_mode() -> u32;
    fn nv_rs_pci_relaxed_ordering_active(pci: *mut c_void) -> bool;
    fn nv_rs_rmapi_engine_events_later();
    fn nv_rs_rmapi_lock_is_contended() -> bool;
}

/// The read-only module parameters `NVreg_RegistryDwords` and `NVreg_RegistryDwordsPerDevice`,
/// borrowed for the lifetime of the loaded module (empty when unset).
fn module_registry_dwords() -> (&'static [u8], &'static [u8]) {
    let mut global = core::ptr::null();
    let mut per_device = core::ptr::null();
    // SAFETY: `nv_rs_registry_msi_options` reads read-only module parameters and writes pointers
    // to static NUL-terminated strings (or NULL) valid while the module is loaded.
    unsafe { nv_rs_registry_msi_options(&mut global, &mut per_device) };
    let borrow = |p: *const u8| -> &'static [u8] {
        if p.is_null() {
            &[]
        } else {
            // SAFETY: a non-null pointer from `nv_rs_registry_msi_options` is a NUL-terminated
            // module parameter string valid for the lifetime of the loaded module.
            unsafe { core::ffi::CStr::from_ptr(p.cast()).to_bytes() }
        }
    };
    (borrow(global), borrow(per_device))
}

/// Thin `RegisterIo` adapter over the PCI IRQ-safe MMIO helpers for core `gsp_boot` routines.
struct PciRegIo<'a>(*mut c_void, Option<&'a Cell<bool>>);

impl PciRegIo<'_> {
    fn write(&self, offset: u32, value: u32) -> i32 {
        let offset = u64::from(offset);
        if let Some(failed) = self.1 {
            let rc = unsafe { nv_rs_pci_write32_unless_suspend_revoked(self.0, offset, value) };
            if rc != 0 {
                failed.set(true);
            }
            rc
        } else {
            unsafe { nv_rs_pci_write32_irq(self.0, offset, value) }
        }
    }
}

impl nv_rs_core::gpu::registers::RegisterIo for PciRegIo<'_> {
    fn read32(&mut self, offset: u32) -> Result<u32, nv_rs_abi::NvStatus> {
        let mut v = 0u32;
        if unsafe { nv_rs_pci_read32_irq(self.0, u64::from(offset), &mut v) } != 0 {
            return Err(nv_rs_abi::NvStatus(0x40));
        }
        Ok(v)
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), nv_rs_abi::NvStatus> {
        if self.write(offset, value) != 0 {
            return Err(nv_rs_abi::NvStatus(0x40));
        }
        Ok(())
    }
}

pub(crate) const EIO: i32 = -5;
pub(crate) const E2BIG: i32 = -7;
pub(crate) const ENOMEM: i32 = -12;
pub(crate) const EBUSY: i32 = -16;
pub(crate) const ENODEV: i32 = -19;
pub(crate) const EINVAL: i32 = -22;
pub(crate) const ENOSPC: i32 = -28;
pub(crate) const EOPNOTSUPP: i32 = -95;
pub(crate) const ETIMEDOUT: i32 = -110;
pub(crate) const EREMOTEIO: i32 = -121;

const GSP: u32 = 0x11_0000;
const SEC2: u32 = 0x84_0000;
/// falcon2 / RISC-V registers: falcon base + 0x1000.
const RV: u32 = 0x1000;
/// The element and RPC headers at the start of a MSGQ message.
const MSGQ_HEAD_BYTES: usize = fw::ELEMENT_HEADER_BYTES + fw::RPC_HEADER_BYTES;
type MsgqHead = [u8; MSGQ_HEAD_BYTES];
const QUEUE_BYTES: u64 = 0x4_0000;
/// GSP pages per radix3 level-2 table page.
const RADIX3_L2_PAGES: u64 = 512;
const VBIOS_BYTES: usize = 0x10_0000;
const RPC_TIMEOUT_MS: u64 = 10_000;
const INIT_DONE_TIMEOUT_MS: u64 = 15_000;


fn fw_errno(e: fw::Error) -> i32 {
    match e {
        fw::Error::Unsupported => EOPNOTSUPP,
        fw::Error::NotFound => -2,
        _ => EINVAL,
    }
}

/// The facts `GSP_SET_SYSTEM_INFO` and the kernel side need from Linux's PCI device.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct PciInfo {
    pub bar: [u64; 6],
    pub bar_len: [u64; 6],
    pub io_bars: u32,
    pub vendor: u16,
    pub device: u16,
    pub subsystem_vendor: u16,
    pub subsystem_device: u16,
    pub revision: u8,
    pub flr_supported: u8,
    pub bar0_64b: u8,
    pub behind_bridge: u8,
    pub dev_id: u32,
    pub max_user_va: u64,
    pub page_size: u64,
    pub domain: u32,
    pub link_cap: u32,
    pub hypervisor_type: u32,
    pub is_passthru: u8,
    pub oor_arch: u8,
    pub upstream_l0s_unsupported: u8,
    pub upstream_l1_unsupported: u8,
    pub upstream_address_valid: u8,
    pub fhb_revision_id: u8,
    pub fhb_device_id: u16,
    pub fhb_vendor_id: u16,
    pub fhb_subdevice_id: u16,
    pub fhb_subvendor_id: u16,
    /// `nv->primary_vga` (nv-pci.c): the ROM resource is the shadowed boot VGA ROM.
    pub primary_vga: u8,
    pub pad2: [u8; 5],
    /// `nv_get_screen_info`'s size of a firmware framebuffer console mapped on this GPU, 0 without one.
    pub console_fb_size: u64,
    pub pf0_device_control2: u32,
    pub chipset_l1ss_enable: u32,
    pub pcie_atomics_cpl_dev_cap_mask: u32,
    pub pad3: u32,
    pub pcie_atomics_op_mask: u64,
}
const _: () = assert!(core::mem::size_of::<PciInfo>() == 200);

// ---- logging: a static message and up to four values ----

pub(crate) fn note(pci: *mut c_void, what: &'static [u8], a: u64, b: u64, c: u64, d: u64) {
    unsafe { nv_rs_ga10x_note(pci, what.as_ptr(), a, b, c, d) };
}

pub(crate) fn error(pci: *mut c_void, what: &'static [u8], a: u64, b: u64, c: u64, d: u64) {
    unsafe { nv_rs_ga10x_error(pci, what.as_ptr(), a, b, c, d) };
}

/// Prints one `NVRM: Xid` line ([`gsp_xid::format_line`]); the caller rate-limits per GPU ([`gsp_xid::XidQueue::admit`]).
pub(crate) fn xid_line(line: &[u8]) {
    unsafe { nv_rs_ga10x_xid(line.as_ptr(), line.len() as u32) };
}

pub(crate) fn now_ns() -> u64 {
    unsafe { nv_rs_clock_monotonic_ns() }
}

pub(crate) fn sleep_us(us: u32) {
    unsafe { nv_rs_os_sleep_us(us) };
}

pub(crate) fn busy_us(us: u32) {
    unsafe { nv_rs_os_busy_us(us) };
}

/// Busy-polls `cond` for up to `us` microseconds (short waits).
pub(crate) fn poll_busy(us: u64, mut cond: impl FnMut() -> bool) -> bool {
    let end = now_ns() + us * 1000;
    loop {
        if cond() {
            return true;
        }
        if now_ns() > end {
            return cond();
        }
        busy_us(1);
    }
}

/// Uncontended busy-spin ceiling for GSP-RM RPC polling (200 us).
const RPC_SPIN_NS: u64 = 200_000;
/// Contended busy-spin ceiling when another thread is waiting on `nv_rs_rmapi_lock` (50 us).
/// Yielding to `sleep_us(20)` past 50 us under contention stops Linux `mutex_spin_on_owner`
/// and `osq_lock` from burning multiple cores while the lock owner spins on-CPU.
const RPC_CONTENDED_SPIN_NS: u64 = 50_000;

#[inline]
const fn rpc_spin_should_continue(elapsed_ns: u64, lock_contended: bool) -> bool {
    if elapsed_ns < RPC_CONTENDED_SPIN_NS {
        true
    } else if elapsed_ns < RPC_SPIN_NS {
        !lock_contended
    } else {
        false
    }
}

#[inline]
fn keep_rpc_spinning(now: u64, start: u64) -> bool {
    let elapsed = now.saturating_sub(start);
    if elapsed < RPC_CONTENDED_SPIN_NS {
        return true;
    }
    if elapsed >= RPC_SPIN_NS {
        return false;
    }
    rpc_spin_should_continue(elapsed, unsafe { nv_rs_rmapi_lock_is_contended() })
}

/// Sleeping poll for up to `us` microseconds (process context): brief spin for up to 200 us
/// (capped at 50 us when `nv_rs_rmapi_lock` is contended) so fast GSP-RM RPCs complete without
/// scheduler sleep latency while contended stalls fall back to `sleep_us(20)`.
pub(crate) fn poll_sleep(us: u64, mut cond: impl FnMut() -> bool) -> bool {
    let start = now_ns();
    let end = start + us * 1000;
    loop {
        if cond() {
            return true;
        }
        let now = now_ns();
        if now > end {
            return cond();
        }
        if keep_rpc_spinning(now, start) {
            for _ in 0..16 {
                core::hint::spin_loop();
                if cond() {
                    return true;
                }
            }
        } else {
            sleep_us(20);
        }
    }
}

// ---- BAR0 ----

/// BAR0 of a GA10x GPU. The lock-free accessors: every user is serialized by the boot (before the GPU is published)
/// or by the RM API node's lock; the interrupt handler touches only its own interrupt registers.
#[derive(Clone, Copy)]
pub(crate) struct Regs(pub *mut c_void);

impl Regs {
    pub fn rd(&self, a: u32) -> u32 {
        let mut v = u32::MAX;
        unsafe { nv_rs_pci_read32_irq(self.0, u64::from(a), &mut v) };
        v
    }

    pub fn try_rd(&self, a: u32) -> Result<u32, i32> {
        let mut v = u32::MAX;
        let rc = unsafe { nv_rs_pci_read32_irq(self.0, u64::from(a), &mut v) };
        if rc == 0 { Ok(v) } else { Err(rc) }
    }

    pub fn wr(&self, a: u32, v: u32) {
        unsafe { nv_rs_pci_write32_irq(self.0, u64::from(a), v) };
    }

    pub fn try_wr(&self, a: u32, v: u32) -> Result<(), i32> {
        let rc = unsafe { nv_rs_pci_write32_irq(self.0, u64::from(a), v) };
        if rc == 0 { Ok(()) } else { Err(rc) }
    }
}

// ---- heap ----

/// `bytes` of zeroed kernel memory (kvzalloc), or null.
pub(crate) fn alloc_zeroed(bytes: usize) -> *mut u8 {
    unsafe { nv_rs_clock_store_alloc(bytes) }.cast()
}

pub(crate) fn free(p: *mut u8) {
    if !p.is_null() {
        let _ = unsafe { nv_rs_clock_store_free(p.cast()) };
    }
}

/// Zeroed heap memory for `T` (kvzalloc): kept off the 1 KiB kernel stack frames. `T` must be valid all-zero.
pub(crate) struct Heap<T>(NonNull<T>);

impl<T> Heap<T> {
    /// # Safety
    /// The all-zero bit pattern must be a valid `T`.
    pub unsafe fn zeroed() -> Option<Self> {
        unsafe {
            NonNull::new(nv_rs_clock_store_alloc(core::mem::size_of::<T>()).cast::<T>()).map(Self)
        }
    }

    pub fn get(&mut self) -> &mut T {
        // SAFETY: `self.0` is an exclusively owned, non-null, properly aligned `T` allocation.
        unsafe { self.0.as_mut() }
    }

    pub fn as_ref(&self) -> &T {
        // SAFETY: `self.0` is an owned, non-null, properly aligned `T` allocation live for `&self`.
        unsafe { self.0.as_ref() }
    }

    pub fn into_raw(self) -> *mut T {
        let p = self.0.as_ptr();
        core::mem::forget(self);
        p
    }

    /// # Safety
    /// `p` came from [`Heap::into_raw`] and is not used again.
    pub unsafe fn from_raw(p: *mut T) -> Option<Self> {
        NonNull::new(p).map(Self)
    }
}

impl<T> Drop for Heap<T> {
    fn drop(&mut self) {
        unsafe {
            ptr::drop_in_place(self.0.as_ptr());
            let _ = nv_rs_clock_store_free(self.0.as_ptr().cast());
        }
    }
}

/// A heap byte buffer.
pub(crate) struct Bytes {
    p: NonNull<u8>,
    len: usize,
}

impl Bytes {
    pub fn zeroed(len: usize) -> Result<Self, i32> {
        let p = unsafe { nv_rs_clock_store_alloc(len) }.cast::<u8>();
        Ok(Self {
            p: NonNull::new(p).ok_or(ENOMEM)?,
            len,
        })
    }

    pub fn get(&mut self) -> &mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(self.p.as_ptr(), self.len) }
    }
}

impl Drop for Bytes {
    fn drop(&mut self) {
        let _ = unsafe { nv_rs_clock_store_free(self.p.as_ptr().cast()) };
    }
}

// ---- radix3 tables ----

/// The GSP-RM image under a LibOS radix3 table (`kgspCreateRadix3`): the table pages and one host page
/// per data page, allocated page by page by `kernel-open/nvidia/gsp_dma_adapter.c`. No contiguous run of
/// any size is needed, so a fragmented ZONE_DMA32 cannot fail the boot (#1193); stock falls back the same
/// way when its `RM_PAGE_SIZE_HUGE` request fails.
#[derive(Clone, Copy)]
pub(crate) struct Radix3 {
    addr: u64,
    bytes: u64,
    handle: *mut c_void,
}

impl Radix3 {
    fn alloc(pci: *mut c_void, bytes: &[u8]) -> Result<Self, i32> {
        let mut addr = 0u64;
        let mut handle: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            nv_rs_gsp_radix3_alloc(pci, bytes.as_ptr(), bytes.len(), &mut addr, &mut handle)
        };
        if rc != 0 {
            return Err(rc);
        }
        Ok(Self {
            addr,
            bytes: bytes.len() as u64,
            handle,
        })
    }

    fn addr(&self) -> u64 {
        self.addr
    }

    fn pages(&self) -> u64 {
        self.bytes.div_ceil(GSP_PAGE)
    }

    /// Level-2 table pages (the `.fwimage`'s page count over 512 entries per table page).
    fn table_pages(&self) -> u64 {
        self.pages().div_ceil(RADIX3_L2_PAGES)
    }

    fn free(&mut self) {
        if !self.handle.is_null() {
            unsafe { nv_rs_gsp_radix3_free(self.handle) };
            self.handle = ptr::null_mut();
            self.addr = 0;
            self.bytes = 0;
        }
    }

    /// Drops the image's PCI lease without freeing it, for a teardown that could not prove the falcons
    /// stopped: firmware may still read the pages, so they stay mapped, but BAR0 must not stay claimed
    /// or the slot cannot be rebound. The caller has already verified PCIe DMA quiescence.
    fn abandon_pci(&mut self) {
        if self.handle.is_null() {
            return;
        }
        unsafe { nv_rs_gsp_radix3_abandon_pci(self.handle) };
        self.handle = ptr::null_mut();
        self.addr = 0;
        self.bytes = 0;
    }
}

// ---- DMA buffers ----

/// One coherent system-memory buffer of a [`LinuxDma`] context; `live` false = none (valid all-zero).
#[derive(Clone, Copy)]
pub(crate) struct DmaBuf {
    pub backing: Backing,
    pub mapping: DeviceMapping,
    pub live: bool,
}

impl DmaBuf {
    /// Allocates into `self` (no move of the descriptor: large moves lower to `memcpy`).
    #[inline(never)]
    pub fn alloc_into(&mut self, dma: &mut LinuxDma, bytes: u64) -> Result<(), i32> {
        let backing = dma
            .allocate(fw::align_up(bytes, GSP_PAGE), GSP_PAGE)
            .map_err(|e| e.0)?;
        match dma.map(&backing) {
            Ok(mapping) => {
                self.backing = backing;
                self.mapping = mapping;
                self.live = true;
                Ok(())
            }
            Err(e) => {
                let _ = dma.release(&backing);
                Err(e.0)
            }
        }
    }

    pub fn addr(&self) -> u64 {
        self.mapping.address
    }

    pub fn free(&mut self, dma: &mut LinuxDma) {
        if self.live {
            let _ = dma.unmap(&self.backing, &self.mapping);
            let _ = dma.release(&self.backing);
            self.live = false;
        }
    }

    pub fn write(&self, dma: &mut LinuxDma, off: u64, src: &[u8]) -> Result<(), i32> {
        unsafe { dma.write_backing(&self.backing, off, src) }.map_err(|e| e.0)
    }

    pub fn read(&self, dma: &mut LinuxDma, off: u64, dst: &mut [u8]) -> Result<(), i32> {
        unsafe { dma.read_backing(&self.backing, off, dst) }.map_err(|e| e.0)
    }

    pub fn rd32(&self, dma: &LinuxDma, off: u64) -> u32 {
        self.try_rd32(dma, off).unwrap_or(0)
    }

    /// DMA read of one word. `Err` is a failed read, not the value 0.
    pub fn try_rd32(&self, dma: &LinuxDma, off: u64) -> Result<u32, i32> {
        unsafe { dma.read_shared_word(&self.backing, &self.mapping, off) }.map_err(|e| e.0)
    }

    pub fn wr32(&self, dma: &LinuxDma, off: u64, v: u32) -> Result<(), i32> {
        unsafe { dma.write_shared_word(&self.backing, &self.mapping, off, v) }.map_err(|e| e.0)
    }
}


use nv_rs_core::gpu::gsp_ucode::{
    booters_for, FALCON_BL_CODE_SIZE, FALCON_BL_START_TAG, FALCON_BL_TU102,
};

const HS_NAMES: [&[u8]; 4] = [
    b"booter-load (halted, mbox0, mbox1, falcon)\0",
    b"booter-unload (halted, mbox0, mbox1, falcon)\0",
    b"fwsec-sb (halted, mbox0, mbox1, falcon)\0",
    b"fwsec-frts (halted, mbox0, mbox1, falcon)\0",
];

/// The VBIOS copy as a slice (not tied to a borrow of the state, so DMA writes can follow while it is in use).
fn rom_slice(p: *mut u8) -> &'static [u8] {
    if p.is_null() {
        return &[];
    }
    unsafe { core::slice::from_raw_parts(p, VBIOS_BYTES) }
}

/// Decoded `NV_VGPU_MSG_EVENT_POST_EVENT` (`0x1003`, `rpc_post_event_v17_00`) payload
/// verified against `_kgspRpcDrainEvents` (`0x21c760`) in 580.178.04 `nv-kernel.o_binary`.
///
/// Valid all-zero so it embeds directly inside zero-initialized `Ga10xGsp`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PostedEvent {
    pub client: u32,
    pub event: u32,
    pub notify_index: u32,
    pub data: u32,
    pub info16: u16,
    pub status: u32,
    pub notify_list: bool,
    pub plug_mask: u32,
    pub unplug_mask: u32,
}

const POSTED_EVENT_RING: usize = 256;

/// One GA10x GPU's GSP-RM: boot state, system memory, queues.
pub(crate) struct Ga10xGsp {
    pub pci: *mut c_void,
    pub regs: Regs,
    /// The GSP-RM release booted: the firmware file, its `.fwversion` and the Booters (all-zero = 580.178.04).
    release: nv_rs_core::gpu::gsp_image::GspFwRelease,
    fwsec2: fw::FwsecV2,
    /// The boot has started FWSEC-FRTS: from here on the falcons may hold our addresses and WPR2 may be ours.
    frts_started: bool,
    dma: LinuxDma,
    dma_open: bool,
    bus_master: BootBusMaster,
    suspend_gen: u64,
    provenance_id: u64,
    tearing_down: bool,
    teardown_write_failed: Cell<bool>,
    /// Set right before the boot's first step that can start firmware on a falcon, once that step's fallible
    /// preparation has succeeded: the FWSEC-FRTS run, or the GSP reset into RISC-V before booter-load. A failure before it (a firmware file missing or refused,
    /// an image that does not build, LibOS / WPR2 / WPR-meta setup) started nothing on the GPU's falcons, so it is no
    /// boot attempt.
    launch_reached: bool,
    pub layout: fw::FbLayout,
    wpr: nv_rs_core::gpu::gsp_boot::GspFwWprMeta,
    queues: fw::Queues,
    vb: fw::VbiosFwsec,
    vbios: *mut u8,
    /// FWSEC-SB (run at unload) and FWSEC-FRTS (run at boot), each built from the VBIOS into system memory.
    fwsec_sb: DmaBuf,
    frts: DmaBuf,
    boot: DmaBuf,
    boot_code: u32,
    boot_data: u32,
    boot_manifest: u32,
    sig: DmaBuf,
    sig_len: u64,
    radix3: Radix3,
    image_len: u64,
    wpr_meta: DmaBuf,
    libos: DmaBuf,
    logs: [DmaBuf; 8],
    rmargs: DmaBuf,
    shm: DmaBuf,
    /// Direct coherent CPU mapping of `shm` for lockless CMDQ/MSGQ polling and element copies.
    /// Cleared in `free_all()` before `self.shm.free(...)`.
    shm_cpu: *mut u8,
    shm_bytes: usize,
    /// Persistent 4 KiB coherent DMA page programmed into `NV_PFB_NISO_FLUSH_SYSMEM_ADDR(_HI)`
    /// (`0x100c10`/`0x100c40`) before GSP launch to prevent strict-IOMMU `IO_PAGE_FAULT`.
    sysmem_flush: DmaBuf,
    sysmem_flush_programmed: bool,
    /// One element's worth of scratch, for building and for receiving.
    elem: *mut u8,
    cmdq_seq: u32,
    rpc_seq: u32,
    seq_save: [u32; 8],
    /// (function, sequence) of requests whose replies were not waited for or timed out: dropped when they come.
    stale: [(u32, u32); fw::RPC_STALE_SLOTS],
    stale_next: usize,
    pub running: bool,
    pub in_lockdown: bool,
    pub last_os_error: u32,
    seq_mismatch: u32,
    pub boot_id: nv_rs_core::gpu::chip_arch::BootId,
    /// True when `NV_FUSE_STATUS_OPT_DISPLAY` (`0x21c04` on Turing) reports display fused off.
    pub display_fused_off: bool,
    /// Decoded `EVENT_POST_EVENT` (`0x1003`) FIFO drained by `ga10x_events` / `gsp_route`.
    posted_events: [PostedEvent; POSTED_EVENT_RING],
    posted_head: u16,
    posted_count: u16,
    /// Xids from `EVENT_OS_ERROR_LOG` / `EVENT_RC_TRIGGERED`, printed by `Ga10xGpu::log_gsp_xids`.
    pub(crate) xid: gsp_xid::XidQueue,
    /// Records read while `posted_events` was full (only an RPC `wait()` reads past a full ring), oldest at
    /// `posted_spill_head`. They come after every ring record, and the overflow is empty whenever the ring has room.
    /// The records already taken are dropped from the front before it grows ([`Self::reserve_spill_slot`]).
    posted_spill: AutoKernelVec<PostedEvent>,
    posted_spill_head: usize,
    /// Channel id the CE scrubber is watching. `0` means none. An `EVENT_RC_TRIGGERED`
    /// for this id sets `scrub_rc`. The scrubber consumes the flag; this struct only records it.
    pub scrub_watch_chid: u32,
    pub scrub_rc: bool,
}

impl Ga10xGsp {
    fn new_into(g: &mut Self, pci: *mut c_void) {
        g.pci = pci;
        g.regs = Regs(pci);
    }

    fn note(&self, what: &'static [u8], a: u64, b: u64, c: u64, d: u64) {
        note(self.pci, what, a, b, c, d);
    }

    fn error(&self, what: &'static [u8], a: u64, b: u64, c: u64, d: u64) {
        error(self.pci, what, a, b, c, d);
    }

    fn rd(&self, a: u32) -> u32 {
        self.regs.rd(a)
    }

    fn teardown_writes(&self) -> Option<&Cell<bool>> {
        self.tearing_down.then_some(&self.teardown_write_failed)
    }

    fn wr(&self, a: u32, v: u32) {
        PciRegIo(self.pci, self.teardown_writes()).write(a, v);
    }

    fn mask(&self, a: u32, m: u32, v: u32) {
        self.wr(a, (self.rd(a) & !m) | v);
    }

    fn fwr(&self, b: u32, o: u32, v: u32) {
        self.wr(b + o, v)
    }

    fn frd(&self, b: u32, o: u32) -> u32 {
        self.regs.rd(b + o)
    }

    fn fmask(&self, b: u32, o: u32, m: u32, v: u32) {
        self.mask(b + o, m, v);
    }

    // ---- Turing falcons (580.178.04 kernel_falcon_tu102.c, kernel_gsp_falcon_tu102.c, kernel_gsp_booter_tu102.c) ----

    /// `kflcnReset_TU102`: `k{gsp,sec2}ResetHw_TU102` sets and clears `NV_P{GSP,SEC}_FALCON_ENGINE_RESET` with 10 reads
    /// after each write, `kflcnWaitForResetToFinish_TU102` waits for DMACTL's DMEM / IMEM scrubbing, and
    /// `FALCON_RM` gets `PMC_BOOT_0`. Turing has no core select: this is also `kflcnResetIntoRiscv_TU102`.
    #[inline(never)]
    fn tu_reset(&self, b: u32) -> Result<(), i32> {
        for v in [1, 0] {
            self.fmask(b, 0x3c0, 1, v);
            for _ in 0..10 {
                let _ = self.frd(b, 0x3c0);
            }
        }
        if !poll_busy(20_000, || self.frd(b, 0x10c) & 6 == 0) {
            return Err(ETIMEDOUT);
        }
        self.fwr(b, 0x084, self.rd(0));
        Ok(())
    }

    /// `kflcnDisableCtxReq_TU102`: `FBIF_CTL.ALLOW_PHYS_NO_CTX`, `DMACTL` 0.
    fn disable_ctx_req(&self, b: u32) {
        self.fmask(b, 0x624, 0x80, 0x80);
        self.fwr(b, 0x10c, 0);
    }

    /// `s_imemCopyTo_TU102`: `src` into IMEM at `dst` through port 0 (auto-increment), each 256-byte block tagged from
    /// `tag >> 8` on.
    fn pio_imem(&self, b: u32, dst: u32, src: &[u8], secure: bool, tag: u32) -> Result<(), i32> {
        if dst & 0xff != 0 || src.len() & 3 != 0 {
            return Err(EINVAL);
        }
        self.fwr(b, 0x180, (dst & 0xfffc) | 1 << 24 | u32::from(secure) << 28);
        let mut tag = tag >> 8;
        for (i, w) in src.chunks_exact(4).enumerate() {
            if i & 63 == 0 {
                self.fwr(b, 0x188, tag & 0xffff);
                tag += 1;
            }
            self.fwr(b, 0x184, u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
        }
        Ok(())
    }

    /// `s_dmemCopyTo_TU102`: `src` into DMEM at `dst` through port 0 (auto-increment).
    fn pio_dmem(&self, b: u32, dst: u32, src: &[u8]) -> Result<(), i32> {
        if dst & 3 != 0 || src.len() & 3 != 0 {
            return Err(EINVAL);
        }
        self.fwr(b, 0x1c0, (dst & 0xfffc) | 1 << 24);
        for w in src.chunks_exact(4) {
            self.fwr(b, 0x1c4, u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
        }
        Ok(())
    }

    /// The end of `kgspExecuteHsFalcon_TU102`: the mailboxes if given, `kflcnStartCpu_TU102`, then wait for HALTED.
    #[inline(never)]
    fn tu_start(&self, b: u32, which: u8, mbox: Option<(u32, u32)>) -> Result<(u32, u32), i32> {
        if let Some((m0, m1)) = mbox {
            self.fwr(b, 0x040, m0);
            self.fwr(b, 0x044, m1);
        }
        if self.frd(b, 0x100) & 0x40 != 0 {
            self.fwr(b, 0x130, 2);
        } else {
            self.fwr(b, 0x100, 2);
        }
        let halted = poll_sleep(2_000_000, || self.frd(b, 0x100) & 0x10 != 0);
        let (m0, m1) = (self.frd(b, 0x040), self.frd(b, 0x044));
        self.note(
            HS_NAMES[usize::from(which.min(3))],
            u64::from(halted),
            u64::from(m0),
            u64::from(m1),
            u64::from(b),
        );
        if !halted {
            return Err(ETIMEDOUT);
        }
        Ok((m0, m1))
    }

    /// Booter Load (`which` 0) or Unload (1) on SEC2 (`kgspExecuteBooterLoad_TU102`,
    /// `kgspExecuteBooterUnloadIfNeeded_TU102`): SEC2 reset, the image with its signature in place
    /// (`s_patchBooterUcodeSignature`; the SEC2 fuse version reads 0 on Turing), then `s_prepareHsFalconDirect`:
    /// non-secure code at IMEM 0, secure code after it, data at DMEM 0, BOOTVEC 0.
    #[inline(never)]
    fn tu_booter(&mut self, which: u8, mbox0: u32, mbox1: u32) -> Result<(u32, u32), i32> {
        let (load, unload) = booters_for(self.release).ok_or(EOPNOTSUPP)?;
        let blob = if which == 1 { unload } else { load };
        let bt = fw::parse_booter(blob).map_err(fw_errno)?;
        let u = bt.ucode;
        let len = u.image_len as usize;
        if len > fw::MAX_ELEMENT_BYTES {
            return Err(E2BIG);
        }
        let img = unsafe { core::slice::from_raw_parts_mut(self.elem, len) };
        fw::copy(
            img,
            fw::span(blob, bt.data_off as usize, len).map_err(fw_errno)?,
        );
        // `ksec2ReadUcodeFuseVersion_HAL`: 0 on Turing
        let idx = bt.signature_index(|| Ok(0)).map_err(fw_errno)?;
        let sig = fw::span(
            blob,
            (bt.sigs_off + idx * u.sig_size) as usize,
            u.sig_size as usize,
        )
        .map_err(fw_errno)?;
        fw::copy(
            fw::span_mut(img, u.sig_base_img as usize, sig.len()).map_err(fw_errno)?,
            sig,
        );
        let part = |o: u32, n: u32| fw::span(img, o as usize, n as usize).map_err(fw_errno);
        self.tu_reset(SEC2)?;
        self.disable_ctx_req(SEC2);
        self.pio_imem(SEC2, 0, part(bt.ns_off, bt.ns_size)?, false, bt.ns_off)?;
        let sec_at = fw::align_up(u64::from(bt.ns_size), 256) as u32;
        let sec = part(u.imem_base_img, u.imem_size)?;
        self.pio_imem(SEC2, sec_at, sec, true, u.imem_base_img)?;
        self.pio_dmem(SEC2, 0, part(u.dmem_base_img, u.dmem_size)?)?;
        self.fwr(SEC2, 0x104, 0);
        self.tu_start(SEC2, which, Some((mbox0, mbox1)))
    }

    /// FWSEC (`which` 2 SB, 3 FRTS) on the GSP falcon through the generic bootloader (`kgspExecuteFwsec_TU102`,
    /// `s_prepareHsFalconWithLoader`): GSP reset, its DMEM descriptor at DMEM 0, FBIF aperture `ctxDma` on coherent
    /// system memory, the bootloader's code at the top of IMEM, BOOTVEC at its start tag; no mailboxes.
    #[inline(never)]
    fn tu_fwsec(&mut self, which: u8) -> Result<(u32, u32), i32> {
        let f = self.fwsec2;
        let code = self.hs(which).addr();
        let mut desc = [0u8; fw::BL_DMEM_DESC_BYTES];
        fw::write_bl_dmem_desc(&mut desc, code, code + u64::from(f.code_bytes()), &f)
            .map_err(fw_errno)?;
        self.tu_reset(GSP)?;
        self.disable_ctx_req(GSP);
        // FBIF_TRANSCFG(ctxDma): TARGET COHERENT_SYSMEM, MEM_TYPE PHYSICAL
        self.fmask(GSP, 0x600 + 4 * fw::BL_CTX_DMA, 0x7, 0x5);
        self.pio_dmem(GSP, 0, &desc)?;
        let blocks = self.frd(GSP, 0x108) & 0x1ff;
        let dst = blocks
            .checked_sub(FALCON_BL_CODE_SIZE / 256)
            .ok_or(EINVAL)?
            << 8;
        let tag = FALCON_BL_START_TAG << 8;
        let bl = &FALCON_BL_TU102[..FALCON_BL_CODE_SIZE as usize];
        self.pio_imem(GSP, dst, bl, false, tag)?;
        self.fwr(GSP, 0x104, tag);
        self.tu_start(GSP, which, None)
    }

    /// The FWSEC image of slot `which` (2 SB, 3 FRTS).
    fn hs(&mut self, which: u8) -> &mut DmaBuf {
        match which {
            2 => &mut self.fwsec_sb,
            _ => &mut self.frts,
        }
    }

    /// Runs Booter Load / Unload (`which` 0 / 1) on SEC2 with the mailboxes, or FWSEC-SB / FWSEC-FRTS (2 / 3) on the
    /// GSP falcon.
    #[inline(never)]
    fn run(&mut self, which: u8, mbox0: u32, mbox1: u32) -> Result<(u32, u32), i32> {
        if which < 2 {
            self.tu_booter(which, mbox0, mbox1)
        } else {
            self.tu_fwsec(which)
        }
    }

    // ---- VBIOS and FWSEC ----
    #[inline(never)]
    fn vbios_load(&mut self) -> Result<(), i32> {
        let p = unsafe { nv_rs_clock_store_alloc(VBIOS_BYTES) }.cast::<u8>();
        if p.is_null() {
            return Err(ENOMEM);
        }
        self.vbios = p;
        let mut c50 = 0u32;
        unsafe { nv_rs_ga10x_cfg_read32(self.pci, 0x50, &mut c50) };
        if c50 & 1 != 0 {
            unsafe { nv_rs_ga10x_cfg_write32(self.pci, 0x50, c50 & !1) }; // PROM readable (ROM shadow off)
        }
        let rom = unsafe { core::slice::from_raw_parts_mut(p, VBIOS_BYTES) };
        // An "NVGI"-wrapped PROM (A100 PCIe) has its PCI ROM image later: copy from there, zero the tail, and never
        // read past the PROM window.
        let base = fw::pci_rom_offset(|o| self.rd(0x30_0000 + o as u32), VBIOS_BYTES);
        for b in &mut rom[VBIOS_BYTES - base..] {
            unsafe { ptr::write_volatile(b, 0) }; // volatile: no memset call in the module
        }
        let mut i = 0usize;
        while i < VBIOS_BYTES - base {
            let v = self.rd(0x30_0000 + (base + i) as u32).to_le_bytes();
            rom[i] = v[0];
            rom[i + 1] = v[1];
            rom[i + 2] = v[2];
            rom[i + 3] = v[3];
            i += 4;
        }
        if c50 & 1 != 0 {
            unsafe { nv_rs_ga10x_cfg_write32(self.pci, 0x50, c50) };
        }
        let rom: &[u8] = rom;
        let vb = fw::find_fwsec_v2(rom).map_err(|e| {
            self.error(
                b"VBIOS: no FWSEC (error)\0",
                e as u64,
                u64::from(fw::rd16(rom, 0).unwrap_or(0)),
                0,
                0,
            );
            fw_errno(e)
        })?;
        self.vb = vb;
        self.fwsec2 = fw::parse_fwsec_v2(rom, &self.vb).map_err(|e| {
            self.error(
                b"VBIOS: FWSEC V2 descriptor refused (error, desc)\0",
                e as u64,
                u64::from(self.vb.desc),
                0,
                0,
            );
            fw_errno(e)
        })?;
        self.note(
            b"VBIOS: image0, image 0xe0 at, FWSEC V2 desc, IMEM bytes\0",
            u64::from(self.vb.image0_size),
            u64::from(self.vb.imaged_addr),
            u64::from(self.vb.desc),
            u64::from(self.fwsec2.imem_size),
        );
        Ok(())
    }

    /// Turing FWSEC from the VBIOS in a new system-memory buffer for slot `which` (2 SB, 3 FRTS): the code
    /// (`codeSizeAligned` bytes, image at `imemNsPa`), then the data (`dataSizeAligned`, image at `dmemPa`) with its DMEM
    /// mapper patched for `cmd` (`s_vbiosFillFlcnUcodeFromDescV2`, `s_prepareForFwsec_TU102`).
    #[inline(never)]
    fn fwsec2_build(&mut self, cmd: u32, which: u8) -> Result<(), i32> {
        let f = self.fwsec2;
        let (code_len, data_len) = (f.code_bytes() as usize, f.data_bytes() as usize);
        if data_len > fw::MAX_ELEMENT_BYTES {
            return Err(E2BIG);
        }
        {
            let (h, dma) = self.hs_and_dma(which);
            h.alloc_into(dma, (code_len + data_len) as u64)?;
        }
        let r = (|| -> Result<(), i32> {
            let rom = rom_slice(self.vbios);
            let code =
                fw::span(rom, f.rom_code as usize, f.imem_size as usize).map_err(fw_errno)?;
            let data =
                fw::span(rom, f.rom_data as usize, f.dmem_size as usize).map_err(fw_errno)?;
            let dbuf = unsafe { core::slice::from_raw_parts_mut(self.elem, data_len) };
            fw::zero(dbuf);
            fw::copy(&mut dbuf[f.dmem_pa as usize..], data);
            let frts_addr = self.layout.frts_addr;
            let dmem_start = f.dmem_pa as usize;
            let dmem = &mut dbuf[dmem_start..dmem_start + f.dmem_size as usize];
            let cmd_off = fw::patch_fwsec_dmem(dmem, f.interface, cmd, frts_addr).map_err(|e| {
                self.error(
                    b"FWSEC: DMEM mapper refused (error, command)\0",
                    e as u64,
                    u64::from(cmd),
                    0,
                    0,
                );
                fw_errno(e)
            })?;
            let (h, dma) = self.hs_and_dma(which);
            h.write(dma, u64::from(f.imem_ns_pa), code)?;
            h.write(dma, code_len as u64, dbuf)?;
            self.note(
                b"FWSEC built (command, cmd buffer at DMEM, IMEM, DMEM)\0",
                u64::from(cmd),
                u64::from(cmd_off),
                u64::from(f.imem_size),
                u64::from(f.dmem_size),
            );
            Ok(())
        })();
        if r.is_err() {
            let (h, dma) = self.hs_and_dma(which);
            h.free(dma);
        }
        r
    }

    /// A FWSEC slot (2 SB, 3 FRTS) and the DMA context, borrowed together.
    fn hs_and_dma(&mut self, which: u8) -> (&mut DmaBuf, &mut LinuxDma) {
        let h = match which {
            2 => &mut self.fwsec_sb,
            _ => &mut self.frts,
        };
        (h, &mut self.dma)
    }

    // ---- GSP-RM image, bootloader, LibOS, queues ----
    #[inline(never)]
    fn bootloader_load(&mut self) -> Result<(), i32> {
        let u = nv_rs_core::gpu::gsp_ucode::BOOTLOADER_TU10X;
        self.boot.alloc_into(&mut self.dma, u.image.len() as u64)?;
        self.boot.write(&mut self.dma, 0, u.image)?;
        self.boot_code = u.code_offset;
        self.boot_data = u.data_offset;
        self.boot_manifest = u.manifest_offset;
        self.observe_aux(0, 0, u.image);
        Ok(())
    }
    pub(crate) fn booted_driver_version(&self) -> &'static [u8] {
        match self.release {
            nv_rs_core::gpu::gsp_image::GspFwRelease::V580_196_07 => b"580.196.07",
            _ => b"580.178.04",
        }
    }

    pub(crate) fn provenance_enabled(&self) -> bool {
        self.provenance_id != 0
    }

    fn observe_aux(&self, role: u32, source: u32, bytes: &[u8]) {
        if self.provenance_id == 0 { return; }
        // Observation only; never change the existing preparation result.
        unsafe { nv_rs_provenance_aux(self.pci, self.provenance_id, role, source,
                                      bytes.as_ptr(), bytes.len()) };
    }

    fn begin_provenance(&mut self) {
        self.provenance_id = unsafe { nv_rs_provenance_begin(self.pci, self.suspend_gen) };
    }

    fn observe_staged(&self, role: u32, handle: *mut c_void) {
        if self.provenance_id == 0 { return; }
        let version = self.booted_driver_version();
        // This handle remains owned by the caller until release_firmware.
        unsafe { nv_rs_provenance_staged(self.pci, self.provenance_id, role, handle,
                                        version.as_ptr(), version.len() as u32) };
    }

    /// Facts already read by the existing owner. These partial observations
    /// do not constitute a complete topology or board-limit digest.
    pub(crate) fn observe_startup(&self, pci: &PciInfo, info: &fw::StaticInfo) {
        let id = self.provenance_id;
        if id == 0 { return; }
        let chip = self.boot_id;
        let product = u64::from(pci.vendor) << 16 | u64::from(pci.device);
        let subsystem = u64::from(pci.subsystem_vendor) << 16 | u64::from(pci.subsystem_device);
        self.note(b"provenance v2 identity (attempt, chip, product, subsystem)\0",
                  id, u64::from(chip.chip_id), product, subsystem);
        self.note(b"provenance v2 revisions (attempt, boot42 revisions, pci rev, gmc)\0",
                  id, u64::from(chip.major_rev << 8 | chip.minor_rev << 4 | chip.minor_ext_rev),
                  u64::from(pci.revision), 0); // `gmc`: kept for tools/parse_startup_provenance.py
        self.note(b"provenance v2 engine report (attempt, caps0, caps1, caps2)\0",
                  id, u64::from(info.engine_caps[0]), u64::from(info.engine_caps[1]), u64::from(info.engine_caps[2]));
        self.note(b"provenance v2 memory (attempt, fb bytes, heap base, heap limit)\0",
                  id, info.fb_length, info.heap_base, info.heap_limit);
        self.note(b"provenance v2 bars (attempt, bar0 bytes, bar1 bytes, bar2 bytes)\0",
                  id, pci.bar_len[0], pci.bar_len[1], pci.bar_len[2]);
        // `pma bytes`: kept for tools/parse_startup_provenance.py; the 580 path decodes no PMA region table
        self.note(b"provenance v2 limits (attempt, pma bytes, max user va, split vas)\0",
                  id, 0, pci.max_user_va, u64::from(info.split_vas));
    }

    #[inline(never)]
    fn gsprm_load(&mut self) -> Result<(), i32> {
        use nv_rs_core::gpu::gsp_image::{self, GspFwRelease};
        let auto = {
            let _ver_guard = crate::rmapi_node::VersionLockGuard::acquire();
            nv_rs_core::rmapi::client::is_auto_driver_version()
        };
        let fallback = auto.then_some(match self.release {
            GspFwRelease::V580_178_04 => GspFwRelease::V580_196_07,
            GspFwRelease::V580_196_07 => GspFwRelease::V580_178_04,
        });
        let (active_release, fw) = match gsp_image::probe_firmware(
            core::iter::once(self.release).chain(fallback),
            gsp_image::FirmwareRetryPolicy::MissingOnly,
            |name| unsafe { crate::firmware_pack::request_cstr(self.pci, name.as_ptr()) },
        ) {
            Ok(result) => result,
            Err(gsp_image::FirmwareProbeError::NoImage) => {
                self.error(
                    b"gsp firmware: no image of this release for the family\0",
                    0,
                    0,
                    0,
                    0,
                );
                return Err(EOPNOTSUPP);
            }
            Err(gsp_image::FirmwareProbeError::Request(failure)) => {
                let err = failure.errno();
                self.error(b"gsp firmware: request_firmware\0", err as u64, 0, 0, 0);
                return Err(err);
            }
        };
        let (data, size, handle) = (fw.data.as_ptr().cast_const(), fw.size, fw.handle.as_ptr());
        self.release = active_release;
        let r = self.gsprm_copy(unsafe { core::slice::from_raw_parts(data, size) });
        if r.is_ok() {
            self.observe_staged(0, handle);
        }
        unsafe { nv_rs_firmware_release(handle) };
        r
    }
    #[inline(never)]
    fn gsprm_copy(&mut self, file: &[u8]) -> Result<(), i32> {
        let version = self.release.fw_version();
        let elf = GspFirmware::parse(file).map_err(|_| EINVAL)?;
        if !elf.validate_version(version) {
            self.error(
                b"gsp firmware: .fwversion is not the release booted\0",
                0,
                0,
                0,
                0,
            );
            return Err(EINVAL);
        }
        let image = elf.fwimage().ok_or(EINVAL)?;
        let profile = self.boot_id.profile().ok_or(EOPNOTSUPP)?;
        let sig = elf.signature_for(&profile, false).ok_or(EINVAL)?;
        self.radix3.free();
        let radix3 = Radix3::alloc(self.pci, image)?;
        self.radix3 = radix3;
        self.image_len = image.len() as u64;
        self.sig_len = fw::align_up(sig.len() as u64, 256);
        self.sig.alloc_into(&mut self.dma, self.sig_len)?;
        self.sig.write(&mut self.dma, 0, sig)?;
        self.note(
            b"gsp_ga10x.bin: .fwimage bytes, pages, table pages, signature bytes\0",
            self.image_len,
            radix3.pages(),
            radix3.table_pages(),
            sig.len() as u64,
        );
        Ok(())
    }
    #[inline(never)]
    fn libos_init(&mut self) -> Result<(), i32> {
        self.libos.alloc_into(&mut self.dma, GSP_PAGE)?;
        // kgspSetupLibosInitArgs: the logs of the LibOS version (`nv_firmware_get_task_log_infos`: LOGINTR is
        // LibOS3 only), then RMARGS
        let names: &[&[u8]] = &[b"LOGINIT", b"LOGRM"];
        let elem = unsafe { core::slice::from_raw_parts_mut(self.elem, fw::MAX_ELEMENT_BYTES) };
        let args = &mut elem[..GSP_PAGE as usize];
        fw::zero(args);
        for (i, name) in names.iter().enumerate() {
            self.logs[i].alloc_into(&mut self.dma, fw::LIBOS_LOG_BYTES)?;
            let log_dma = self.logs[i].addr();
            fw::write_libos_arg(args, i, fw::libos_id8(name), log_dma, fw::LIBOS_LOG_BYTES)
                .map_err(fw_errno)?;
            let ptes = unsafe {
                core::slice::from_raw_parts_mut(
                    self.elem.add(GSP_PAGE as usize),
                    (fw::LIBOS_LOG_BYTES / GSP_PAGE * 8 + 8) as usize,
                )
            };
            fw::zero(ptes);
            fw::write_log_ptes(ptes, log_dma, fw::LIBOS_LOG_BYTES).map_err(fw_errno)?;
            self.logs[i].write(&mut self.dma, 0, ptes)?;
        }
        self.queues = fw::Queues::new(QUEUE_BYTES);
        let shm_bytes = self.queues.total_bytes();
        self.shm.alloc_into(&mut self.dma, shm_bytes)?;
        if let Ok((cpu, bytes)) = unsafe {
            self.dma
                .shared_cpu_ptr(&self.shm.backing, &self.shm.mapping)
        } {
            self.shm_cpu = cpu;
            self.shm_bytes = bytes;
        }
        self.rmargs.alloc_into(&mut self.dma, GSP_PAGE)?;
        fw::write_libos_arg(
            args,
            names.len(),
            fw::libos_id8(b"RMARGS"),
            self.rmargs.addr(),
            GSP_PAGE,
        )
        .map_err(fw_errno)?;
        self.libos.write(&mut self.dma, 0, args)?;
        // the PTE array and the command queue header (the first 2 pages of the shared memory)
        let q = self.queues;
        let head = &mut elem[..(q.cmdq + GSP_PAGE) as usize];
        fw::zero(head);
        let shm_dma = self.shm.addr();
        q.write_headers(head, shm_dma).map_err(fw_errno)?;
        self.shm.write(&mut self.dma, 0, head)?;
        let rm = &mut elem[..GSP_PAGE as usize];
        fw::zero(rm);
        q.write_rm_args(rm, shm_dma).map_err(fw_errno)?;
        self.rmargs.write(&mut self.dma, 0, rm)?;
        self.note(
            b"LibOS args, queues (dma, PTEs, entries)\0",
            self.libos.addr(),
            shm_dma,
            q.ptes,
            u64::from(q.count),
        );
        Ok(())
    }

    // ---- RPC transport (nouveau r535/rpc.c) ----

    #[inline]
    fn shm_rd32(&self, off: u64) -> u32 {
        if !self.shm_cpu.is_null() && (off & 3) == 0 && (off as usize) + 4 <= self.shm_bytes {
            let v = unsafe { ptr::read_volatile(self.shm_cpu.add(off as usize).cast::<u32>()) };
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            return v;
        }
        self.shm.rd32(&self.dma, off)
    }

    #[inline]
    fn shm_wr32(&self, off: u64, val: u32) -> Result<(), i32> {
        if !self.shm_cpu.is_null() && (off & 3) == 0 && (off as usize) + 4 <= self.shm_bytes {
            core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
            unsafe {
                ptr::write_volatile(self.shm_cpu.add(off as usize).cast::<u32>(), val);
            }
            return Ok(());
        }
        self.shm.wr32(&self.dma, off, val)
    }

    #[inline(never)]
    fn shm_copy_fast(dst: *mut u8, src: *const u8, len: usize) {
        let mut i = 0usize;
        while i + 8 <= len {
            unsafe {
                let v = core::hint::black_box(ptr::read_unaligned(src.add(i).cast::<u64>()));
                ptr::write_unaligned(dst.add(i).cast::<u64>(), v);
            }
            i += 8;
        }
        while i < len {
            unsafe {
                let v = core::hint::black_box(ptr::read(src.add(i)));
                ptr::write(dst.add(i), v);
            }
            i += 1;
        }
    }

    fn shm_write(&mut self, off: u64, src: &[u8]) -> Result<(), i32> {
        if !self.shm_cpu.is_null()
            && (off as usize)
                .checked_add(src.len())
                .is_some_and(|end| end <= self.shm_bytes)
        {
            if !src.is_empty() {
                Self::shm_copy_fast(
                    unsafe { self.shm_cpu.add(off as usize) },
                    src.as_ptr(),
                    src.len(),
                );
                core::sync::atomic::fence(core::sync::atomic::Ordering::Release);
            }
            return Ok(());
        }
        self.shm.write(&mut self.dma, off, src)
    }

    fn shm_read(&mut self, off: u64, dst: &mut [u8]) -> Result<(), i32> {
        if !self.shm_cpu.is_null()
            && (off as usize)
                .checked_add(dst.len())
                .is_some_and(|end| end <= self.shm_bytes)
        {
            if !dst.is_empty() {
                core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
                Self::shm_copy_fast(
                    dst.as_mut_ptr(),
                    unsafe { self.shm_cpu.add(off as usize) },
                    dst.len(),
                );
            }
            return Ok(());
        }
        self.shm.read(&mut self.dma, off, dst)
    }

    #[inline(never)]
    fn push(&mut self, function: u32, payload: &[u8], rpc_seq: u32) -> Result<(), i32> {
        if payload.len() > fw::MAX_RPC_PAYLOAD {
            return Err(E2BIG);
        }
        let elem = unsafe { core::slice::from_raw_parts_mut(self.elem, fw::MAX_ELEMENT_BYTES) };
        let len = fw::frame_request(elem, function, payload, rpc_seq, self.cmdq_seq)
            .map_err(fw_errno)?;
        let q = self.queues;
        let cnt = q.count;
        let mut wptr = self.shm_rd32(q.cmdq_write_ptr());
        if wptr >= cnt {
            return Err(EIO);
        }
        let (mut off, mut left) = (0usize, len);
        while left > 0 {
            let end = now_ns() + 1_000_000_000;
            let free = loop {
                let rptr = self.shm_rd32(q.cmdq_read_ptr()) % cnt;
                let mut free = rptr + cnt - wptr - 1;
                if free >= cnt {
                    free -= cnt;
                }
                if free >= 1 {
                    break free;
                }
                if now_ns() > end {
                    return Err(ETIMEDOUT);
                }
                sleep_us(10);
            };
            let step = free.min(cnt - wptr);
            let size = left.min(step as usize * GSP_PAGE as usize);
            let elem = unsafe { core::slice::from_raw_parts(self.elem, fw::MAX_ELEMENT_BYTES) };
            self.shm_write(q.cmdq_entry(wptr), &elem[off..off + size])?;
            wptr += (size as u64).div_ceil(GSP_PAGE) as u32;
            if wptr == cnt {
                wptr = 0;
            }
            off += size;
            left -= size;
        }
        self.shm_wr32(q.cmdq_write_ptr(), wptr)?;
        self.cmdq_seq = self.cmdq_seq.wrapping_add(1);
        self.wr(GSP + 0xc00, 0); // NV_PGSP_QUEUE_HEAD(0): the doorbell
        Ok(())
    }

    fn msgq_used(&self) -> u32 {
        let q = self.queues;
        let w = self.shm_rd32(q.msgq_write_ptr()) % q.count;
        let r = self.shm_rd32(q.msgq_read_ptr()) % q.count;
        fw::queue_used_normalized(w, r, q.count)
    }

    #[inline]
    fn msgq_used_from(&self, rptr: u32) -> u32 {
        let q = self.queues;
        let w = self.shm_rd32(q.msgq_write_ptr()) % q.count;
        fw::queue_used_normalized(w, rptr, q.count)
    }

    /// The element and RPC headers of the next message into `head`, read without consuming it, and the read pointer
    /// it is at. `Ok(None)`: none within `timeout_us`.
    #[inline]
    fn msgq_head(&mut self, timeout_us: u64, head: &mut MsgqHead) -> Result<Option<u32>, i32> {
        // The serialized host consumer owns the read cursor. Sample it
        // once per receive; continue to acquire-read producer availability.
        let q = self.queues;
        let rptr = self.shm_rd32(q.msgq_read_ptr()) % q.count;
        if timeout_us == 0 {
            if self.msgq_used_from(rptr) < 1 {
                return Ok(None);
            }
        } else if !poll_sleep(timeout_us, || self.msgq_used_from(rptr) >= 1) {
            return Ok(None);
        }
        self.shm_read(q.msgq_entry(rptr), head)?;
        Ok(Some(rptr))
    }

    /// One message into the element scratch (its RPC header and payload from offset 0). `Ok(None)`: none within
    /// `timeout_us`, or a malformed one was dropped. A message that cannot be dropped either (its element header's
    /// page count is no good) stops the transport: every later RPC fails with ENODEV until the GPU is torn down.
    #[inline(never)]
    fn recv(&mut self, timeout_us: u64) -> Result<Option<fw::RpcReply>, i32> {
        let mut head = [0u8; MSGQ_HEAD_BYTES];
        let Some(rptr) = self.msgq_head(timeout_us, &mut head)? else {
            return Ok(None);
        };
        let q = self.queues;
        let hdr = fw::ELEMENT_HEADER_BYTES;
        let rpc = match fw::parse_reply(&head) {
            Ok(r) if (r.length as usize) <= fw::MAX_ELEMENT_BYTES - hdr => r,
            _ => return self.drop_message(rptr, &head),
        };
        // GSP-RM moves its write pointer once the whole element is in place; a message longer than that is no good
        let pages = match fw::element_pages(&head) {
            Ok(p) if (p as usize) * GSP_PAGE as usize >= hdr + rpc.length as usize => p,
            _ => (hdr + rpc.length as usize).div_ceil(GSP_PAGE as usize) as u32,
        };
        if timeout_us == 0 {
            let max_pages = (fw::MAX_ELEMENT_BYTES / GSP_PAGE as usize) as u32;
            if self.msgq_used_from(rptr) < pages {
                if pages == 0 || pages > max_pages || pages >= q.count {
                    return self.drop_message(rptr, &head);
                }
                return Ok(None);
            }
        } else if !poll_sleep(1_000_000, || self.msgq_used_from(rptr) >= pages) {
            return self.drop_message(rptr, &head);
        }
        let len = rpc.length as usize;
        let total = (q.count - rptr) as usize * GSP_PAGE as usize - hdr;
        let first = len.min(total);
        let elem = unsafe { core::slice::from_raw_parts_mut(self.elem, fw::MAX_ELEMENT_BYTES) };
        self.shm_read(q.msgq_entry(rptr) + hdr as u64, &mut elem[..first])?;
        if first < len {
            self.shm_read(q.msgq_entry(0), &mut elem[first..len])?;
        }
        self.shm_wr32(q.msgq_read_ptr(), (rptr + pages) % q.count)?;
        Ok(Some(rpc))
    }

    /// A message whose RPC header is no good (length out of range, or longer than what GSP-RM wrote): skipped by the
    /// page count of its element header when that fits what is in the queue, so the queue keeps moving; otherwise the
    /// transport stops (`running` off), since the read pointer cannot be placed again.
    #[inline(never)]
    fn drop_message(&mut self, rptr: u32, head: &[u8]) -> Result<Option<fw::RpcReply>, i32> {
        let q = self.queues;
        let elem_pages = fw::element_pages(head).unwrap_or(0);
        let (length, function) = match fw::parse_reply(head) {
            Ok(r) => (r.length, r.function),
            Err(_) => (0, 0),
        };
        let max_pages = (fw::MAX_ELEMENT_BYTES / GSP_PAGE as usize) as u32;
        if elem_pages == 0 || elem_pages > max_pages || elem_pages > self.msgq_used() {
            self.error(
                b"msgq: bad message, cannot skip it: GSP-RM transport stopped (length, function, pages, rptr)\0",
                u64::from(length),
                u64::from(function),
                u64::from(elem_pages),
                u64::from(rptr),
            );
            self.running = false;
            return Err(ENODEV);
        }
        self.error(
            b"msgq: bad message dropped (length, function, pages, rptr)\0",
            u64::from(length),
            u64::from(function),
            u64::from(elem_pages),
            u64::from(rptr),
        );
        self.shm_wr32(q.msgq_read_ptr(), (rptr + elem_pages) % q.count)?;
        Ok(None)
    }

    fn mark_stale(&mut self, function: u32, seq: u32) {
        self.stale[self.stale_next % self.stale.len()] = (function, seq);
        self.stale_next = self.stale_next.wrapping_add(1);
    }

    fn take_stale(&mut self, function: u32, seq: u32) -> bool {
        for s in self.stale.iter_mut() {
            if s.0 == function && s.0 != 0 && s.1 == seq {
                *s = (0, 0);
                return true;
            }
        }
        false
    }

    /// Waits for the reply to `function` (sequence `seq`), handling the events GSP-RM sends meanwhile. Replies left
    /// by requests that timed out or were sent without waiting are recognized by their sequence and dropped.
    #[inline(never)]
    fn wait(
        &mut self,
        function: u32,
        seq: u32,
        rx: &mut [u8],
        timeout_ms: u64,
    ) -> Result<(u32, usize), i32> {
        let end = now_ns() + timeout_ms * 1_000_000;
        loop {
            let left = end.saturating_sub(now_ns()) / 1000;
            if left == 0 {
                // which side stalled: GSP-RM not consuming commands, or replies not arriving
                let q = self.queues;
                let cmd_r = u64::from(self.shm_rd32(q.cmdq_read_ptr()));
                let cmd_w = u64::from(self.shm_rd32(q.cmdq_write_ptr()));
                let msg_r = u64::from(self.shm_rd32(q.msgq_read_ptr()));
                let msg_w = u64::from(self.shm_rd32(q.msgq_write_ptr()));
                self.error(
                    b"rpc timeout (fn, seq, cmdq r|w, msgq r|w)\0",
                    u64::from(function),
                    u64::from(seq),
                    (cmd_r << 32) | cmd_w,
                    (msg_r << 32) | msg_w,
                );
                self.dump(b"rpc timeout regs\0");
                self.mark_stale(function, seq);
                return Err(ETIMEDOUT);
            }
            // whatever ends the wait early, the request stays known: its reply, if it still comes, is dropped
            match self.posted_room_for_read(function, seq, left) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => {
                    self.mark_stale(function, seq);
                    return Err(e);
                }
            }
            let m = match self.recv(left) {
                Ok(Some(m)) => m,
                Ok(None) => continue,
                Err(e) => {
                    self.mark_stale(function, seq);
                    return Err(e);
                }
            };
            let n = m.payload_len();
            if m.function == function {
                let event = function >= 0x1000;
                // a reply with another sequence answers another request (one given up on, or sent without
                // waiting): never this one's
                if !event && m.sequence != seq {
                    let known = self.take_stale(m.function, m.sequence);
                    if !known && self.seq_mismatch < 4 {
                        self.seq_mismatch += 1;
                        self.note(
                            b"rpc: reply to another request dropped (function, got, sent)\0",
                            u64::from(function),
                            u64::from(m.sequence),
                            u64::from(seq),
                            0,
                        );
                    }
                    continue;
                }
                let elem = unsafe { core::slice::from_raw_parts(self.elem, fw::MAX_ELEMENT_BYTES) };
                let c = n.min(rx.len());
                fw::copy(
                    &mut rx[..c],
                    &elem[fw::RPC_HEADER_BYTES..fw::RPC_HEADER_BYTES + c],
                );
                return Ok((m.result, n));
            }
            if self.take_stale(m.function, m.sequence) {
                // a reply to a request sent without waiting (GSP_SET_SYSTEM_INFO, SET_REGISTRY) or given up on:
                // dropped, but an error in it is worth seeing
                if m.result != 0 {
                    self.error(
                        b"rpc: dropped reply carried an error (function, result, private, seq)\0",
                        u64::from(m.function),
                        u64::from(m.result),
                        u64::from(m.result_private),
                        u64::from(m.sequence),
                    );
                }
                continue;
            }
            if let Err(e) = self.event(&m) {
                self.mark_stale(function, seq);
                return Err(e);
            }
        }
    }
}

impl fw::LargeRpcIo for Ga10xGsp {
    fn take_seq(&mut self) -> u32 {
        let s = self.rpc_seq;
        self.rpc_seq = self.rpc_seq.wrapping_add(1);
        s
    }

    fn push_record(
        &mut self,
        function: u32,
        payload: &[u8],
        seq: u32,
    ) -> core::result::Result<(), i32> {
        Ga10xGsp::push(self, function, payload, seq)
    }

    fn wait_record(
        &mut self,
        function: u32,
        seq: u32,
        rx: &mut [u8],
    ) -> core::result::Result<(u32, usize), i32> {
        Ga10xGsp::wait(self, function, seq, rx, RPC_TIMEOUT_MS)
    }

    fn mark_stale_record(&mut self, function: u32, seq: u32) {
        Ga10xGsp::mark_stale(self, function, seq);
    }

    fn note_early_end(&mut self, function: u32, joined: usize, tx_len: usize) {
        self.error(
            b"rpc: large reply ended early (fn, len, tx_len)\0",
            u64::from(function),
            joined as u64,
            tx_len as u64,
            0,
        );
    }
}

impl Ga10xGsp {
    #[inline(never)]
    fn event(&mut self, m: &fw::RpcReply) -> Result<(), i32> {
        let n = m.payload_len();
        let elem = unsafe { core::slice::from_raw_parts(self.elem, fw::MAX_ELEMENT_BYTES) };
        let p = &elem[fw::RPC_HEADER_BYTES..fw::RPC_HEADER_BYTES + n];
        match m.function {
            function::EVENT_RUN_CPU_SEQUENCER => {
                if let Err(e) = self.run_sequencer(n) {
                    self.error(b"sequencer failed\0", e as u64, 0, 0, 0);
                }
            }
            function::EVENT_OS_ERROR_LOG => {
                // rpc_os_error_log_v17_00: exceptType, prevXid, runlistId, chid, errString
                if let Some(e) = gsp_xid::OsErrorLog::parse(p) {
                    self.os_error_log(&e);
                }
            }
            function::EVENT_RC_TRIGGERED => {
                // rpc_rc_triggered_v17_02: engine, chid, gfid, exceptLevel, exceptType, scope, ..., mmuFaultAddrLo / Hi
                if let Some(rc) = gsp_xid::RcTriggered::parse(p).filter(|_| n >= 0x2c) {
                    self.error(
                        b"GSP-RM: RC triggered (engine, chid, type, fault address)\0",
                        u64::from(rc.engine),
                        u64::from(rc.chid),
                        u64::from(rc.xid),
                        rc.fault_va,
                    );
                    if self.xid.push_rc_triggered(&rc) {
                        self.xids_later();
                    }
                    if rc.chid != 0 && rc.chid == self.scrub_watch_chid {
                        self.scrub_rc = true;
                    }
                }
            }
            function::EVENT_MMU_FAULT_QUEUED => {
                self.error(b"GSP-RM: MMU fault queued\0", 0, 0, 0, 0)
            }
            function::EVENT_POST_EVENT => {
                // Exact `rpc_post_event_v17_00` (`_kgspRpcDrainEvents` 0x21c760, 580.178.04):
                // +0x00 hClient, +0x04 hEvent, +0x08 notifyIndex, +0x0c data,
                // +0x10 info16 (u16), +0x14 status, +0x18 eventDataSize,
                // +0x1c bNotifyList (u8), +0x1d eventData[].
                if n >= 0x1d {
                    let notify_index = fw::rd32(p, 0x08).unwrap_or(0);
                    let mut plug_mask = 0u32;
                    let mut unplug_mask = 0u32;
                    if n >= 0x1d + 8 {
                        plug_mask = fw::rd32(p, 0x1d).unwrap_or(0);
                        unplug_mask = fw::rd32(p, 0x21).unwrap_or(0);
                    }
                    let ev = PostedEvent {
                        client: fw::rd32(p, 0x00).unwrap_or(0),
                        event: fw::rd32(p, 0x04).unwrap_or(0),
                        notify_index,
                        data: fw::rd32(p, 0x0c).unwrap_or(0),
                        info16: fw::rd16(p, 0x10).unwrap_or(0),
                        status: fw::rd32(p, 0x14).unwrap_or(0),
                        notify_list: p[0x1c] != 0,
                        plug_mask,
                        unplug_mask,
                    };
                    if !self.push_posted_event(ev) {
                        self.error(
                            b"msgq: posted_events FIFO full and its overflow not grown: post lost (client, event, notify_index, overflow)\0",
                            u64::from(ev.client),
                            u64::from(ev.event),
                            u64::from(ev.notify_index),
                            (self.posted_spill.0.len() - self.posted_spill_head) as u64,
                        );
                    }
                    unsafe { nv_rs_rmapi_engine_events_later() };
                }
            }
            function::EVENT_GSP_LOCKDOWN_NOTICE => {
                if n >= 4 {
                    self.in_lockdown = fw::rd32(p, 0).unwrap_or(0) != 0;
                    self.note(
                        b"GSP-RM: lockdown notice (lockdown)\0",
                        u64::from(self.in_lockdown),
                        0,
                        0,
                        0,
                    );
                }
            }
            function::EVENT_GSP_POST_NOCAT_RECORD | function::EVENT_UCODE_LIBOS_PRINT => {
                self.note(b"boot msg (function, length, w0, w1)\0", u64::from(m.function), n as u64,
                    u64::from(fw::rd32(p, 0).unwrap_or(0)), u64::from(fw::rd32(p, 4).unwrap_or(0)));
            }
            function::EVENT_PERF_BRIDGELESS_INFO_UPDATE
            | function::GSP_SET_SYSTEM_INFO
            | function::SET_REGISTRY => {}
            f => self.note(
                b"msg ignored (function, length, result)\0",
                u64::from(f),
                n as u64,
                u64::from(m.result),
                0,
            ),
        }
        Ok(())
    }

    /// Queues an `EVENT_OS_ERROR_LOG` for its `NVRM: Xid` line. A log that gets no such line keeps GSP-RM's text in a
    /// `ga10x:` line, which Xid parsers do not count: the log of an RC whose fallback line already printed (that line
    /// has none of the text), and a log a full ring drops.
    fn os_error_log(&mut self, e: &gsp_xid::OsErrorLog<'_>) {
        self.last_os_error = e.xid;
        let (what, b): (&[u8], u32) = match self.xid.push_os_error_log(e) {
            gsp_xid::LogPush::Queued => {
                self.xids_later();
                return;
            }
            gsp_xid::LogPush::RcPrinted if e.text.is_empty() && e.prev_xid == 0 => return,
            gsp_xid::LogPush::RcPrinted => (
                b"GSP-RM error log of a printed Xid: Xid, previous Xid, chid\0",
                e.prev_xid,
            ),
            // a full ring holds one rate-limit burst (`gsp_xid::RING`): the limit would suppress this line
            gsp_xid::LogPush::Full => (b"GSP-RM error log: Xid, runlist, chid\0", e.runlist),
        };
        unsafe {
            nv_rs_ga10x_text(
                self.pci,
                what.as_ptr(),
                e.xid,
                b,
                e.chid,
                e.text.as_ptr(),
                e.text.len() as u32,
            )
        };
    }

    /// A queued Xid is printed by the deferred event retry (`nv_rs_gpu_events_retry`) even when an RPC wait read it
    /// from MSGQ, with or without the GPU's event IRQs (`ga10x_events=0`). Called again once the GPU is published, for
    /// the Xids its boot queued while the retry skipped it. The reports are already decoded, so the retry prints them
    /// whether or not the transport still runs (a failed optional control can stop it without failing the boot).
    pub(crate) fn xids_later(&self) {
        if self.xid.front().is_some() {
            unsafe { nv_rs_rmapi_engine_events_later() };
        }
    }

    /// Prints the stock `NVRM: Xid` line of each queued Xid (`krcReportXid_IMPL`), rate-limited per GPU
    /// ([`gsp_xid::XidQueue::admit`]). `owner_process` gives the process that allocated a report's channel, with the
    /// name captured then; the line names it only when both its pid and its name were captured.
    ///
    /// Without `drain`, an empty error log still waiting for its RC ([`gsp_xid::XidQueue::hold_front`]) ends the
    /// pass, keeping the lines in order, and a later pass is scheduled for it. `drain` (teardown) prints every report.
    pub(crate) fn log_xids(
        &mut self,
        gpu: u32,
        drain: bool,
        owner_process: impl Fn(&gsp_xid::XidReport) -> Option<gsp_xid::ChannelProcess>,
    ) {
        while self.xid.front().is_some() {
            if !drain && self.xid.hold_front(now_ns()) {
                unsafe { nv_rs_rmapi_engine_events_later() };
                break;
            }
            let (print, missed) = self.xid.admit(now_ns());
            if missed != 0 {
                self.error(
                    b"GSP-RM: Xid lines suppressed by the per-GPU rate limit (count)\0",
                    u64::from(missed),
                    0,
                    0,
                    0,
                );
            }
            if print {
                let process = self.xid.front().and_then(&owner_process);
                let owner = process.as_ref().and_then(gsp_xid::ChannelProcess::owner);
                if let Some(line) = self.xid.format_front(gpu, owner) {
                    xid_line(line);
                }
            }
            self.xid.pop();
        }
    }

    /// Queues `ev` behind every queued record. `false` only when the ring is full, no queued record is identical
    /// and the overflow could not grow: the post is lost. A reader that goes on past a full ring checks
    /// [`Self::posted_room_for_read`] before it takes a record, so it never
    /// gets here without a free slot.
    fn push_posted_event(&mut self, ev: PostedEvent) -> bool {
        if self.push_posted_ring(ev) {
            return true;
        }
        // Full (can only happen while an RPC `wait()` must keep reading MSGQ to reach its reply). The read pointer
        // has already moved past this record, and stock handles each post as it reads it (`_kgspRpcDrainEvents`),
        // so a distinct one is never dropped: an identical queued record absorbs it, else it goes to the overflow.
        let (wrapped, from_head) = self
            .posted_events
            .split_at_mut(usize::from(self.posted_head));
        let spilled = &mut self.posted_spill.0.as_mut_slice()[self.posted_spill_head..];
        for cur in from_head.iter_mut().chain(wrapped).chain(spilled) {
            if cur.client == ev.client
                && cur.event == ev.event
                && cur.notify_index == ev.notify_index
                && cur.data == ev.data
                && cur.info16 == ev.info16
                && cur.status == ev.status
                && cur.notify_list == ev.notify_list
            {
                cur.plug_mask |= ev.plug_mask;
                cur.unplug_mask |= ev.unplug_mask;
                return true;
            }
        }
        self.reserve_spill_slot() && self.posted_spill.0.push(ev).is_some()
    }

    /// A free overflow slot for one more record. When the allocation is full, the records already taken are dropped
    /// from its front first (the others keep their order), so it grows with the records not yet taken, not with all
    /// those that passed through it while the event pass took only some of them each time. `false` when every slot
    /// holds such a record and the allocation cannot grow.
    fn reserve_spill_slot(&mut self) -> bool {
        if self.posted_spill.0.len() == self.posted_spill.0.cap() && self.posted_spill_head > 0 {
            self.retain_spilled(|_| true);
        }
        self.posted_spill.0.reserve_one()
    }

    /// Keeps the overflow records not yet taken that `keep` accepts, in order, from the overflow's front.
    fn retain_spilled(&mut self, mut keep: impl FnMut(&PostedEvent) -> bool) {
        let taken = self.posted_spill_head;
        let mut idx = 0usize;
        self.posted_spill.0.retain(|ev| {
            idx += 1;
            idx > taken && keep(ev)
        });
        self.posted_spill_head = 0;
    }

    /// Room for one more `EVENT_POST_EVENT` record: a free ring slot, or else a free overflow slot.
    fn posted_room(&mut self) -> bool {
        usize::from(self.posted_count) < POSTED_EVENT_RING || self.reserve_spill_slot()
    }

    /// Before a reader that goes on past a full ring (an RPC wait for `function` / `seq` reaching its reply) takes the
    /// next message off GSP-RM's queue, waiting up to `timeout_us` for one: `Ok(true)` to read it, `Ok(false)` when
    /// none came. An `EVENT_POST_EVENT` read needs a free overflow slot, and the queue's read pointer moves past a
    /// message when it is read. Without one, the next message is looked at in place: any other message (the reply
    /// itself) is read, but a post (`ENOMEM`) is left in the queue for the event pass, which reads only while the
    /// ring has room, and the reader ends as when an event it handles fails: the post is delivered later, not read
    /// and lost with whatever waits for it (an OS event, a kernel callback).
    #[inline(never)]
    fn posted_room_for_read(&mut self, function: u32, seq: u32, timeout_us: u64) -> Result<bool, i32> {
        if self.posted_room() {
            return Ok(true);
        }
        let mut head = [0u8; MSGQ_HEAD_BYTES];
        if self.msgq_head(timeout_us, &mut head)?.is_none() {
            return Ok(false);
        }
        // a header that does not parse is no post: `recv` drops the message
        if fw::parse_reply(&head).is_ok_and(|r| r.function == function::EVENT_POST_EVENT) {
            return Err(self.no_posted_room(function, seq));
        }
        Ok(true)
    }

    /// A reader past a full ring stops before a post it has no room for: logged, `ENOMEM`.
    #[cold]
    fn no_posted_room(&mut self, function: u32, seq: u32) -> i32 {
        self.error(
            b"msgq: posted_events FIFO full and its overflow not grown: wait ended before a post (function, seq, overflow)\0",
            u64::from(function),
            u64::from(seq),
            (self.posted_spill.0.len() - self.posted_spill_head) as u64,
            0,
        );
        ENOMEM
    }

    /// Appends `ev` at the ring's tail; `false` when the ring is full.
    fn push_posted_ring(&mut self, ev: PostedEvent) -> bool {
        let cap = POSTED_EVENT_RING;
        if usize::from(self.posted_count) >= cap {
            return false;
        }
        let tail = (usize::from(self.posted_head) + usize::from(self.posted_count)) % cap;
        self.posted_events[tail] = ev;
        self.posted_count += 1;
        true
    }

    /// Takes the oldest overflow record, if any.
    fn pop_spilled(&mut self) -> Option<PostedEvent> {
        let ev = *self.posted_spill.0.as_slice().get(self.posted_spill_head)?;
        self.posted_spill_head += 1;
        if self.posted_spill_head == self.posted_spill.0.len() {
            // all taken: the allocation stays for the next burst
            self.posted_spill.0.clear_len();
            self.posted_spill_head = 0;
        }
        Some(ev)
    }

    /// True if any decoded `EVENT_POST_EVENT` records are queued in `posted_events`.
    pub(crate) fn has_posted_events(&self) -> bool {
        self.posted_count > 0
    }

    /// True if the GSP-RM message queue currently has unread pages.
    pub(crate) fn has_pending_msgq(&self) -> bool {
        if !self.running {
            return false;
        }
        self.msgq_used() >= 1
    }

    /// Pops the next queued `EVENT_POST_EVENT` (`0x1003`) record, if any.
    pub(crate) fn take_posted_event(&mut self) -> Option<PostedEvent> {
        if self.posted_count == 0 {
            return None;
        }
        let cap = POSTED_EVENT_RING;
        let ev = self.posted_events[usize::from(self.posted_head)];
        self.posted_head = ((usize::from(self.posted_head) + 1) % cap) as u16;
        self.posted_count -= 1;
        // the oldest overflow record takes the freed slot, so the ring stays ahead of the overflow
        if let Some(next) = self.pop_spilled() {
            self.push_posted_ring(next);
        }
        if self.has_pending_msgq() && (self.posted_count as usize) < cap {
            unsafe { nv_rs_rmapi_engine_events_later() };
        }
        Some(ev)
    }

    /// Drops the queued `EVENT_POST_EVENT` records of `client` (with `Some(event)`, only those for its event `event`)
    /// and keeps the rest in order. Called once GSP-RM confirmed the free: records it posted before the free (read by
    /// that free's own `wait()` at the latest) would otherwise wait here for the next drain and wake whatever the
    /// client allocates next under the same handle. Stock resolves each record by handle as it reads it
    /// (`_kgspRpcPostEvent`), so none outlives the object. Returns the number dropped.
    pub(crate) fn purge_posted_events(&mut self, client: u32, event: Option<u32>) -> usize {
        let cap = POSTED_EVENT_RING;
        let head = usize::from(self.posted_head);
        let count = usize::from(self.posted_count);
        let purged = |ev: &PostedEvent| ev.client == client && event.is_none_or(|h| ev.event == h);
        let mut kept = 0usize;
        for off in 0..count {
            let ev = self.posted_events[(head + off) % cap];
            if purged(&ev) {
                continue;
            }
            self.posted_events[(head + kept) % cap] = ev;
            kept += 1;
        }
        self.posted_count = kept as u16;
        // the overflow likewise (and without the records already taken), then it tops the ring up in order
        let spilled = self.posted_spill.0.len() - self.posted_spill_head;
        self.retain_spilled(|ev| !purged(ev));
        let dropped = count - kept + spilled - self.posted_spill.0.len();
        while usize::from(self.posted_count) < cap {
            let Some(ev) = self.pop_spilled() else {
                break;
            };
            self.push_posted_ring(ev);
        }
        dropped
    }

    /// Non-blocking drain of unsolicited async events in GSP-RM's message queue
    /// (called under `nv_rs_rmapi_lock` when the GSP stall interrupt fires).
    /// Stops before `posted_events` fills so distinct completions are never dropped.
    /// Returns the number of events processed.
    #[inline(never)]
    pub(crate) fn drain_events(&mut self) -> usize {
        if !self.running {
            return 0;
        }
        let mut drained = 0usize;
        while drained < 64
            && (self.posted_count as usize) < POSTED_EVENT_RING
            && self.msgq_used() >= 1
        {
            let m = match self.recv(0) {
                Ok(Some(m)) => m,
                Ok(None) | Err(_) => break,
            };
            if self.take_stale(m.function, m.sequence) {
                continue;
            }
            if m.function >= 0x1000 {
                let _ = self.event(&m);
                drained += 1;
            }
        }
        if self.running && self.msgq_used() >= 1 {
            unsafe { nv_rs_rmapi_engine_events_later() };
        }
        drained
    }

    /// One RPC: the request, then its reply (`(rpc_result, reply payload bytes)`; up to `rx.len()` copied).
    #[inline(never)]
    pub fn rpc(&mut self, function: u32, tx: &[u8], rx: &mut [u8]) -> Result<(u32, usize), i32> {
        if !self.running {
            return Err(ENODEV);
        }
        let seq = self.rpc_seq;
        self.rpc_seq = self.rpc_seq.wrapping_add(1);
        self.push(function, tx, seq)?;
        self.wait(function, seq, rx, RPC_TIMEOUT_MS)
    }

    /// One RPC with the request in `buf[..tx_len]`; the reply payload replaces it (`(rpc_result, reply bytes)`).
    #[allow(dead_code)]
    #[inline(never)]
    pub fn rpc_inplace(
        &mut self,
        function: u32,
        buf: &mut [u8],
        tx_len: usize,
    ) -> Result<(u32, usize), i32> {
        self.rpc_inplace_staged(function, buf, tx_len)
            .map_err(|(e, _)| e)
    }

    /// One RPC with the request in `buf[..tx_len]`, carrying `Err((errno, published))` so callers
    /// distinguish pre-publication rejections (e.g. transport already stopped) from post-publication
    /// receive/reply failures (including `ENODEV` if a malformed reply stops the transport).
    #[inline(never)]
    pub fn rpc_inplace_staged(
        &mut self,
        function: u32,
        buf: &mut [u8],
        tx_len: usize,
    ) -> Result<(u32, usize), (i32, bool)> {
        if !self.running {
            return Err((ENODEV, false));
        }
        let tx_len = tx_len.min(buf.len());
        if tx_len > fw::MAX_RPC_PAYLOAD {
            return self.rpc_large(function, buf, tx_len);
        }
        let seq = self.rpc_seq;
        self.rpc_seq = self.rpc_seq.wrapping_add(1);
        self.push(function, &buf[..tx_len], seq)
            .map_err(|e| (e, false))?;
        self.wait(function, seq, buf, RPC_TIMEOUT_MS)
            .map_err(|e| (e, true))
    }

    /// A request longer than one element, sent as stock rpc.c `_issueRpcLarge` sends it: the first record
    /// carries `function`, the rest are `CONTINUATION_RECORD`s, and each record takes its own sequence.
    #[inline(never)]
    fn rpc_large(
        &mut self,
        function: u32,
        buf: &mut [u8],
        tx_len: usize,
    ) -> Result<(u32, usize), (i32, bool)> {
        let buf_len = buf.len();
        fw::rpc_large(self, function, buf, tx_len).map_err(|e| match e {
            fw::LargeRpcErr::TooLarge => (E2BIG, false),
            fw::LargeRpcErr::Push(e, pushed) => (e, pushed),
            fw::LargeRpcErr::Wait(e) => (e, true),
            fw::LargeRpcErr::Overflow(len) => {
                self.error(
                    b"rpc: large reply does not fit the buffer (fn, len, buf)\0",
                    u64::from(function),
                    len as u64,
                    buf_len as u64,
                    0,
                );
                (EIO, true)
            }
        })
    }

    /// Whether the DMA context is closed: GSP-RM and the falcons are stopped and their system memory freed.
    #[allow(dead_code)]
    pub fn dma_closed(&self) -> bool {
        !self.dma_open
    }

    /// A request whose reply is not waited for (it is dropped when it comes).
    #[inline(never)]
    fn send(&mut self, function: u32, tx: &[u8]) -> Result<(), i32> {
        let seq = self.rpc_seq;
        self.rpc_seq = self.rpc_seq.wrapping_add(1);
        self.push(function, tx, seq)?;
        self.mark_stale(function, seq);
        Ok(())
    }

    // ---- the CPU sequencer (nouveau r535_gsp_msg_run_cpu_sequencer) ----

    /// `kgspExecuteCoreResume_TU102` (sequencer op `CORE_RESUME`): GSP reset
    /// into RISC-V, LibOS arguments in its mailboxes, SEC2 started to reload GSP-RM, wait for
    /// `NV_PGC6_BSI_SECURE_SCRATCH_14_BOOT_STAGE_3_HANDOFF`, SEC2 mailbox0 must be 0, `FALCON_OS` = the bootloader's
    /// `appVersion` (0), RISC-V active.
    #[inline(never)]
    fn core_resume(&mut self, timeout_us: u64) -> Result<(), i32> {
        self.reset_riscv()?;
        self.fwr(GSP, 0x040, self.libos.addr() as u32);
        self.fwr(GSP, 0x044, (self.libos.addr() >> 32) as u32);
        if self.frd(SEC2, 0x100) & 0x40 != 0 {
            self.fwr(SEC2, 0x130, 2);
        } else {
            self.fwr(SEC2, 0x100, 2);
        }
        if !poll_sleep(timeout_us, || self.rd(0x11_80f8) & 0x0400_0000 != 0) {
            return Err(ETIMEDOUT);
        }
        if self.frd(SEC2, 0x040) != 0 {
            self.error(
                b"core resume: SEC2 mailbox0\0",
                u64::from(self.frd(SEC2, 0x040)),
                0,
                0,
                0,
            );
            return Err(EIO);
        }
        if !self.riscv_active() {
            return Err(EIO);
        }
        Ok(())
    }

    /// `kflcnResetIntoRiscv_TU102`: the Turing falcon reset (no core select).
    fn reset_riscv(&self) -> Result<(), i32> {
        self.tu_reset(GSP)
    }
    #[inline(never)]
    fn run_sequencer(&mut self, n: usize) -> Result<(), i32> {
        let elem = unsafe { core::slice::from_raw_parts(self.elem, fw::MAX_ELEMENT_BYTES) };
        let p = &elem[fw::RPC_HEADER_BYTES..fw::RPC_HEADER_BYTES + n];
        let used = fw::rd32(p, 4).map_err(|_| EINVAL)? as usize;
        let stream = fw::span(p, 0x28, used * 4).map_err(|_| {
            self.error(
                b"sequencer: stream longer than the message (dwords, bytes)\0",
                used as u64,
                n as u64,
                0,
                0,
            );
            EINVAL
        })?;
        let (mut off, mut counts) = (0usize, [0u64; 4]);
        while off < stream.len() {
            let (cmd, len) = Command::decode(&stream[off..]).map_err(|_| {
                self.error(b"sequencer: bad command (offset)\0", off as u64, 0, 0, 0);
                EINVAL
            })?;
            off += len;
            match cmd {
                Command::RegWrite { addr, val } => {
                    self.wr(addr, val);
                    counts[0] += 1;
                }
                Command::RegModify { addr, mask, val } => {
                    self.mask(addr, mask, val);
                    counts[1] += 1;
                }
                Command::RegPoll {
                    addr,
                    mask,
                    val,
                    timeout_us,
                    ..
                } => {
                    let us = if timeout_us != 0 {
                        u64::from(timeout_us)
                    } else {
                        4_000_000
                    };
                    let _ = self.rd(addr);
                    if !poll_sleep(us, || self.rd(addr) & mask == val) {
                        self.error(
                            b"sequencer: poll timed out (register, mask, value, now)\0",
                            u64::from(addr),
                            u64::from(mask),
                            u64::from(val),
                            u64::from(self.rd(addr)),
                        );
                    }
                    counts[2] += 1;
                }
                Command::DelayUs { val } => {
                    busy_us(val.min(10_000));
                    counts[3] += 1;
                }
                Command::RegStore { addr, index } => {
                    if let Some(s) = self.seq_save.get_mut(index as usize) {
                        *s = self.regs.rd(addr);
                    }
                    counts[3] += 1;
                }
                Command::CoreReset => {
                    self.tu_reset(GSP)?;
                    self.fmask(GSP, 0x624, 0x80, 0x80);
                    self.fwr(GSP, 0x10c, 0);
                    counts[3] += 1;
                }
                Command::CoreStart => {
                    if self.frd(GSP, 0x100) & 0x40 != 0 {
                        self.fwr(GSP, 0x130, 2);
                    } else {
                        self.fwr(GSP, 0x100, 2);
                    }
                    counts[3] += 1;
                }
                Command::CoreWaitForHalt => {
                    if !poll_sleep(2_000_000, || self.frd(GSP, 0x100) & 0x10 != 0) {
                        return Err(ETIMEDOUT);
                    }
                    counts[3] += 1;
                }
                Command::CoreResume => {
                    self.core_resume(2_000_000)?;
                    counts[3] += 1;
                }
            }
        }
        self.note(
            b"sequencer: writes, modifies, polls, other\0",
            counts[0],
            counts[1],
            counts[2],
            counts[3],
        );
        Ok(())
    }

    /// `kflcnIsRiscvActive_TU102`: `NV_PRISCV_RISCV_CORE_SWITCH_RISCV_STATUS.ACTIVE_STAT`.
    fn riscv_active(&self) -> bool {
        self.frd(GSP, RV + 0x240) & 1 != 0
    }

    // ---- boot ----
    #[inline(never)]
    fn fwsec_frts(&mut self) -> Result<(), i32> {
        // A WPR2 that is up at entry is not from this attempt. Stop before `frts_started` is set, so the unload path
        // runs no FWSEC-SB and no Booter Unload against it.
        if (self.rd(0x1f_a828) >> 4) != 0 {
            self.error(
                b"WPR2 already up: not running FWSEC-FRTS or Booter Load (lo, hi)\0",
                u64::from(self.rd(0x1f_a824)),
                u64::from(self.rd(0x1f_a828)),
                0,
                0,
            );
            return Err(EBUSY);
        }
        self.fwsec2_build(fw::FWSEC_CMD_FRTS, 3)?;
        self.setup_sysmem_flush()?;
        self.frts_started = true;
        self.launch_reached = true;
        // the Turing FWSEC gets and returns no mailbox (kgspExecuteFwsec_TU102)
        let r = self.run(3, 0, 0).map(|_| ());
        // a falcon that did not halt may still read the image: on failure it goes in free_all, after the reset
        if r.is_ok() {
            let (h, dma) = self.hs_and_dma(3);
            h.free(dma);
        }
        let err = self.rd(0x1438) >> 16;
        let wpr2_lo = self.rd(0x1f_a824);
        let wpr2_hi = self.rd(0x1f_a828);
        self.note(
            b"fwsec-frts: result, error, WPR2 lo, hi\0",
            r.err().unwrap_or(0) as u64,
            u64::from(err),
            u64::from(wpr2_lo),
            u64::from(wpr2_hi),
        );
        r?;
        // kgspExecuteFwsec_TU102: FRTS error code 0, WPR2 up, and WPR2 starting at the FRTS region
        if err != 0 || (wpr2_hi >> 4) == 0 || u64::from(wpr2_lo >> 4) != self.layout.frts_addr >> 12
        {
            return Err(EIO);
        }
        Ok(())
    }

    /// Everything up to the boot that needs no change on the card: the VBIOS, FWSEC, the FB layout, the Booters.
    #[inline(never)]
    fn init(&mut self) -> Result<(), i32> {
        use nv_rs_core::gpu::chip_arch::BootId;
        use nv_rs_core::gpu::gsp_boot::GspFirmwareChipFamily;
        let boot0 = self.rd(0);
        let boot42 = self.rd(0xa00);
        self.boot_id = BootId::from_pmc_boot(boot0, boot42);
        let mut ver = [0u8; 64];
        let n = {
            let _ver_guard = crate::rmapi_node::VersionLockGuard::acquire();
            nv_rs_core::rmapi::client::copy_configured_driver_version(&mut ver)
        };
        self.release = nv_rs_core::gpu::gsp_image::GspFwRelease::for_driver_version(&ver[..n]);
        self.note(
            b"GSP-RM release (580.196.07 = 1, else 580.178.04)\0",
            u64::from(self.release == nv_rs_core::gpu::gsp_image::GspFwRelease::V580_196_07),
            0,
            0,
            0,
        );
        // TU102 / TU104 / TU106: FWSEC-FRTS + SEC2 Booter with the TU102 HALs and Booters
        if GspFirmwareChipFamily::from_boot_id(&self.boot_id) != GspFirmwareChipFamily::Tu10x {
            self.error(
                b"PMC_BOOT_0: not a TU10x GSP-RM chip\0",
                u64::from(boot0),
                u64::from(boot42),
                0,
                0,
            );
            return Err(EOPNOTSUPP);
        }
        // kgspIsDebugModeEnabled_TU102: debug mode needs the debug-signed Booter and FWSEC, and only the
        // production ones are bundled
        let (debug_fuse, debug) = fw::gsp_debug_mode(|r| self.rd(r));
        if debug {
            self.error(
                b"GSP debug mode fused on: no debug Booter here\0",
                0,
                0,
                0,
                0,
            );
            return Err(EOPNOTSUPP);
        }
        self.note(
            b"PMC_BOOT_0, GFW boot, WPR2 hi, GSP debug fuse\0",
            u64::from(boot0),
            u64::from(self.rd(0x11_8234)),
            u64::from(self.rd(0x1f_a828)),
            u64::from(debug_fuse),
        );
        let e = unsafe { nv_rs_clock_store_alloc(fw::MAX_ELEMENT_BYTES) }.cast::<u8>();
        if e.is_null() {
            return Err(ENOMEM);
        }
        self.elem = e;
        self.vbios_load()?;
        // Turing takes kmemsysReadUsableFbSize_GP102: NV_PFB_PRI_MMU_LOCAL_MEMORY_RANGE (0x100ce0). WPR2 / FRTS / VGA
        // workspace stay anchored at the real physical top of VRAM; any opt-in `vram_limit_mb` / `vram_limit_mb_map`
        // ceiling is applied strictly to the client heap (`Ga10xMem::init::client_last`, #174) so GSP-RM's
        // top-of-VRAM layout stays intact.
        let raw_fb_mb = fw::local_memory_range_mb(self.rd(0x10_0ce0));
        // `NV_FUSE_STATUS_OPT_DISPLAY` (`0x21c04`, `_nv030374rm`): bit 0 set (and not a PRI error word
        // `0xbadf****`) is display fused off, so `0x625f04` is not read (it would return a PRI error word).
        let disp_fused_off = fw::display_fused_off(|r| self.rd(r));
        self.display_fused_off = disp_fused_off;
        let vga = if disp_fused_off {
            0
        } else {
            self.rd(0x62_5f04)
        };
        self.layout = fw::fb_layout(raw_fb_mb, vga).map_err(|e| {
            self.error(
                b"FB layout (FB MiB, VGA workspace)\0",
                u64::from(raw_fb_mb),
                u64::from(vga),
                0,
                0,
            );
            fw_errno(e)
        })?;
        // the Booters go into SEC2 from the bundled images at each run: only their layout is checked now
        let (load, unload) = booters_for(self.release).ok_or(EOPNOTSUPP)?;
        fw::parse_booter(load)
            .and(fw::parse_booter(unload))
            .map_err(fw_errno)?;
        self.fwsec2_build(fw::FWSEC_CMD_SB, 2)
    }

    #[inline(never)]
    fn system_info(&mut self) -> Result<(), i32> {
        let mut info = PciInfo::default();
        if unsafe { nv_rs_ga10x_pci_info(self.pci, &mut info) } != 0 {
            return Err(ENODEV);
        }
        let (mirror_base, mirror_size) = fw::PCI_CONFIG_MIRROR_TU10X;
        let bdf = (u64::from(info.domain) << 32)
            | u64::from(info.dev_id & 0xff00)
            | u64::from((info.dev_id >> 3) & 0x1f);
        let fhb = fw::BusInfo {
            device_id: info.fhb_device_id,
            vendor_id: info.fhb_vendor_id,
            subdevice_id: info.fhb_subdevice_id,
            subvendor_id: info.fhb_subvendor_id,
            revision_id: info.fhb_revision_id,
        };
        let s = fw::SystemInfo {
            bar0: info.bar[0],
            bar1: info.bar[1],
            bar3: info.bar[3],
            // `gpuPhysIoAddr` = `GPUATTACHARG.ioPhysAddr`, which the Linux open RM never sets (osinit.c zeroes the
            // attach arguments): 0, as for 615's GPU_PHYS_IO_ADDR
            io: 0,
            bdf,
            console_mem_size: if self.display_fused_off {
                0
            } else {
                fw::reserved_console_size(info.console_fb_size, info.primary_vga != 0)
            },
            max_user_va: info.max_user_va,
            pci_config_mirror_base: mirror_base,
            pci_config_mirror_size: mirror_size,
            vendor: info.vendor,
            device: info.device,
            subsystem_vendor: info.subsystem_vendor,
            subsystem_device: info.subsystem_device,
            revision: info.revision,
            oor_arch: info.oor_arch,
            behind_bridge: info.behind_bridge != 0,
            flr_supported: info.flr_supported != 0,
            bar0_64b: info.bar0_64b != 0,
            upstream_l0s_unsupported: info.upstream_l0s_unsupported != 0,
            upstream_l1_unsupported: info.upstream_l1_unsupported != 0,
            upstream_address_valid: info.upstream_address_valid != 0,
            fhb_bus_info: fhb,
            chipset_id_info: fw::BusInfo::default(),
            hypervisor_type: info.hypervisor_type,
            is_passthru: info.is_passthru != 0,
            link_cap: info.link_cap,
            host_page_size: info.page_size,
        };
        note(
            self.pci,
            b"sysinfo (hypervisor, passthru, fhb vid:did, up_aspm_dis)\0",
            u64::from(info.hypervisor_type),
            u64::from(info.is_passthru),
            (u64::from(info.fhb_vendor_id) << 16) | u64::from(info.fhb_device_id),
            (u64::from(info.upstream_l1_unsupported) << 1)
                | u64::from(info.upstream_l0s_unsupported),
        );
        let mut b = Bytes::zeroed(fw::SYSTEM_INFO_BYTES)?;
        fw::write_system_info(b.get(), &s).map_err(fw_errno)?;
        // acpiMethodData (_DOD, JT and Optimus _DSM) and bIsPrimary, as nouveau and OpenRM fill them on Optimus
        unsafe {
            nv_rs_ga10x_fill_acpi_sysinfo(
                self.pci,
                b.get().as_mut_ptr(),
                fw::SYSTEM_INFO_BYTES as u32,
            );
        }
        self.send(function::GSP_SET_SYSTEM_INFO, b.get())?;
        // SAFETY: `self.pci` is a live `struct nv_rs_pci` owned for the duration of GSP boot;
        // only send firmware relaxed-ordering keys when this specific device was authorized.
        let ro_active = unsafe { nv_rs_pci_relaxed_ordering_active(self.pci) };
        // SAFETY: read-only module parameter accessor returning `NVreg_EnablePCIERelaxedOrderingMode`.
        let ro_mode = unsafe { nv_rs_pci_relaxed_ordering_mode() };
        let reg_opts = fw::BootRegistryOptions {
            enable_resizable_bar: true,
            enable_dyn_bar1_p2p: unsafe { nv_rs_dyn_bar1_p2p() },
            unpriv_profiling: unsafe { nv_rs_unpriv_profiling() },
            disable_ecc: unsafe { nv_rs_disable_ecc() },
            enable_pcie_relaxed_ordering: ro_active,
        };
        if reg_opts.disable_ecc {
            self.note(
                b"SET_REGISTRY: RMEnableEcc=0 requested (disable_ecc=1)\0",
                1,
                0,
                0,
                0,
            );
        }
        if ro_active {
            self.note(
                b"SET_REGISTRY: RmSetPCIERelaxedOrdering=1 enabled for device (mode)\0",
                u64::from(ro_mode),
                0,
                0,
                0,
            );
        }
        let table = self.build_merged_registry(&info, &reg_opts)?;
        let mut r = Bytes::zeroed(table.as_ref().packed_size())?;
        let n = fw::write_registry_from_table(r.get(), table.as_ref()).map_err(fw_errno)?;
        self.send(function::SET_REGISTRY, &r.get()[..n])
    }

    /// The 580 `SET_REGISTRY` table: the automatic boot DWORDs, then this GPU's entries from
    /// `NVreg_RegistryDwords` / `NVreg_RegistryDwordsPerDevice`; `disable_ecc=1` stays
    /// authoritative over a user `RMEnableEcc`.
    #[inline(never)]
    fn build_merged_registry(
        &self,
        info: &PciInfo,
        boot_opts: &fw::BootRegistryOptions,
    ) -> Result<Heap<nv_rs_core::gpu::registry_options::MergedDwordTable>, i32> {
        use nv_rs_core::gpu::registry_options::{MergedDwordTable, PciAddress};

        // SAFETY: `MergedDwordTable` consists solely of integer primitives and byte arrays,
        // so the all-zero bit pattern is a valid empty table.
        let mut table = unsafe { Heap::<MergedDwordTable>::zeroed() }.ok_or(ENOMEM)?;
        fw::populate_boot_registry(table.get(), boot_opts);
        let (global, per_device) = module_registry_dwords();
        if !global.is_empty() || !per_device.is_empty() {
            let device = PciAddress {
                domain: info.domain,
                bus: ((info.dev_id >> 8) & 0xff) as u8,
                slot: ((info.dev_id >> 3) & 0x1f) as u8,
                function: (info.dev_id & 0x7) as u8,
            };
            table.get().apply_user_options(global, per_device, device);
            if boot_opts.disable_ecc {
                if let Some(requested) = table.get().enforce_builtin(b"RMEnableEcc\0", 0) {
                    self.note(
                        b"GSP registry (580): disable_ecc=1 overrides user RMEnableEcc (requested)\0",
                        u64::from(requested),
                        0,
                        0,
                        0,
                    );
                }
            }
            let user_count = table.as_ref().user_entries();
            let skipped = table.as_ref().skipped();
            if user_count > 0 || skipped > 0 {
                self.note(
                    b"GSP registry (580): user DWORDs merged (forwarded, skipped, total, packed_bytes)\0",
                    user_count as u64,
                    skipped as u64,
                    table.as_ref().len() as u64,
                    table.as_ref().packed_size() as u64,
                );
            }
        }
        Ok(table)
    }

    /// Allocates and programs a persistent 4 KiB coherent DMA page into `NV_PFB_NISO_FLUSH_SYSMEM_ADDR`
    /// (`0x100c10`; Turing's `kmemsysProgramSysmemFlushBuffer_GM107` uses it only and requires a 40-bit DMA
    /// address) so `SYS_MEMBAR` and GSP boot flushes never trigger strict-IOMMU `IO_PAGE_FAULT`.
    #[inline(never)]
    fn setup_sysmem_flush(&mut self) -> Result<(), i32> {
        self.sysmem_flush.alloc_into(&mut self.dma, GSP_PAGE)?;
        let addr = self.sysmem_flush.addr();
        if addr >> 40 != 0 {
            self.error(
                b"Turing sysmem flush DMA address exceeds 40 bits (dma)\0",
                addr,
                0,
                0,
                0,
            );
            return Err(EINVAL);
        }
        if let Err(error) = unsafe { self.bus_master.enable(self.pci) } {
            self.sysmem_flush.free(&mut self.dma);
            return Err(error);
        }
        self.sysmem_flush_programmed = true;
        self.wr(0x10_0c10, (addr >> 8) as u32);
        self.note(
            b"sysmem flush buffer programmed (dma, hi, lo)\0",
            addr,
            (addr >> 40) & 0xffff_ffff,
            (addr >> 8) & 0xffff_ffff,
            0,
        );
        Ok(())
    }

    #[inline(never)]
    fn boot(&mut self) -> Result<(), i32> {
        self.bootloader_load()?;
        self.gsprm_load()?;
        if self.provenance_id != 0 {
            // Final release chosen, including any successful fallback. No stale pair is logged.
            self.observe_aux(3, 2, rom_slice(self.vbios));
            if let Some((load, unload)) = booters_for(self.release) {
                self.observe_aux(1, 0, load);
                self.observe_aux(2, 0, unload);
            }
            self.note(b"provenance v2 auxiliary set (attempt, required roles, reserved, reserved)\0",
                      self.provenance_id, 15, 0, 0);
        }
        self.libos_init()?;
        self.system_info()?;
        let boot_len = self.boot.backing.bytes;
        self.layout
            .place_wpr2(boot_len, self.image_len)
            .map_err(fw_errno)?;
        self.note(
            b"WPR2: start, heap, ELF, FRTS\0",
            self.layout.wpr2_addr,
            self.layout.heap_addr,
            self.layout.elf_addr,
            self.layout.frts_addr,
        );
        let (radix3, boot, sig) = (self.radix3.addr(), self.boot.addr(), self.sig.addr());
        let (image_len, sig_len) = (self.image_len, self.sig_len);
        let (code, data, manifest) = (
            u64::from(self.boot_code),
            u64::from(self.boot_data),
            u64::from(self.boot_manifest),
        );
        self.layout.fill_wpr_meta(
            &mut self.wpr,
            radix3,
            image_len,
            boot,
            boot_len,
            code,
            data,
            manifest,
            sig,
            sig_len,
        );
        let elem = unsafe { core::slice::from_raw_parts_mut(self.elem, fw::MAX_ELEMENT_BYTES) };
        let bytes = &mut elem[..256];
        fw::zero(bytes);
        self.wpr.write_le_bytes(bytes).ok_or(EINVAL)?;
        self.wpr_meta.alloc_into(&mut self.dma, GSP_PAGE)?;
        self.wpr_meta.write(&mut self.dma, 0, bytes)?;

        let t0 = now_ns();
        let meta_dma = self.wpr_meta.addr();
        // Read-only SM Speed-Select probe (detects workstation SKUs and pre-boot external unlockers)
        // plus the opt-in pre-GSP FP32-accumulate Tensor unlock (#173).
        {
            use nv_rs_core::gpu::ada_tensor_unlock::{
                probe_tensor_speed_select, try_unlock_tensor_fp32_acc, AdaUnlockStatus,
                TensorFp32Rate,
            };
            let mut io = PciRegIo(self.pci, None);
            let gpu_id = unsafe { nv_rs_pci_gpu_id(self.pci) };
            let probe = probe_tensor_speed_select(&mut io);
            let mut final_rate = probe.rate;
            if probe.rate != TensorFp32Rate::Unknown {
                self.note(
                    b"pre-GSP tensor speed-select probe (rate, plm, ss0, readout)\0",
                    u64::from(probe.rate as u8),
                    u64::from(probe.plm),
                    u64::from(probe.ss0),
                    u64::from(probe.readout),
                );
            }
            if unsafe { nv_rs_unlock_ada_tensor() } {
                let st = try_unlock_tensor_fp32_acc(&mut io);
                let (tag, plm, ss0, ss1) = match st {
                    AdaUnlockStatus::Unlocked {
                        ss0_after,
                        ss1_after,
                        ..
                    } => {
                        final_rate = TensorFp32Rate::Full;
                        (1u8, probe.plm, ss0_after, ss1_after)
                    }
                    AdaUnlockStatus::AlreadyUnlocked => {
                        final_rate = TensorFp32Rate::Full;
                        (2u8, probe.plm, probe.ss0, probe.ss1)
                    }
                    AdaUnlockStatus::PlmLocked { plm } => (3u8, plm, probe.ss0, probe.ss1),
                    AdaUnlockStatus::UnsupportedArch { arch } => (4u8, arch, 0, 0),
                    AdaUnlockStatus::BusError => {
                        final_rate = TensorFp32Rate::Unknown;
                        (5u8, 0, 0, 0)
                    }
                };
                unsafe {
                    nv_rs_ada_tensor_unlock_log(gpu_id, tag, plm, ss0, ss1);
                }
                self.note(
                    b"pre-GSP tensor speed-select (status, plm, ss0, ss1)\0",
                    u64::from(tag),
                    u64::from(plm),
                    u64::from(ss0),
                    u64::from(ss1),
                );
            }
            unsafe {
                nv_rs_rmapi_set_tensor_fp32_rate(gpu_id, final_rate as u8);
            }
        }
        // Opt-in PCIe link-speed override (Gen1->Gen2/Gen3/Gen4 for CMP/legacy hosts, #168).
        {
            let mut io = PciRegIo(self.pci, None);
            if let Some((before, target, after)) =
                crate::adapter_start::apply_opt_in_pcie_gen_override(
                    self.pci,
                    &mut io,
                    nv_rs_core::gpu::pcie_bif::PcieSpeed::Gen4,
                    sleep_us,
                )
            {
                self.note(
                    b"PCIe link speed override (before, target, after)\0",
                    before as u64,
                    target as u64,
                    after as u64,
                    0,
                );
            }
        }
        // `fwsec_frts` sets launch_reached at its first step that can start firmware on a falcon
        {
            self.fwsec_frts()?;
            self.launch_reached = true;
            self.reset_riscv().map_err(|e| {
                self.error(b"GSP reset into RISC-V\0", e as u64, 0, 0, 0);
                e
            })?;
            self.fwr(GSP, 0x040, self.libos.addr() as u32);
            self.fwr(GSP, 0x044, (self.libos.addr() >> 32) as u32);
            let (m0, m1) = self.run(0, meta_dma as u32, (meta_dma >> 32) as u32)?;
            if m0 != 0 {
                self.error(
                    b"booter-load: mailbox (mbox0, mbox1)\0",
                    u64::from(m0),
                    u64::from(m1),
                    0,
                    0,
                );
                self.dump(b"booter-load failed\0");
                return Err(EIO);
            }
            self.fwr(GSP, 0x080, 0); // the bootloader's appVersion
                                     // kgspBootstrap_TU102: running, or already suspended waiting for us (LIBOS_INTERRUPT_PROCESSOR_SUSPENDED)
            let suspended = self.frd(GSP, 0x040) == 0x8000_0000;
            if !self.riscv_active() && !suspended {
                self.dump(b"RISC-V not active after booter-load\0");
                return Err(EIO);
            }
        }
        self.running = true;
        let seq = u32::MAX; // GSP_INIT_DONE is an event; it carries no sequence of ours
        let mut none = [0u8; 0];
        match self.wait(
            function::EVENT_GSP_INIT_DONE,
            seq,
            &mut none,
            INIT_DONE_TIMEOUT_MS,
        ) {
            Ok((res, _)) => {
                self.note(
                    b"GSP-RM up: ms after booter-load, result\0",
                    (now_ns() - t0) / 1_000_000,
                    u64::from(res),
                    0,
                    0,
                );
                // GSP_INIT_DONE carries GSP-RM's init status: a failed init (e.g. NV_ERR_INVALID_STATE 0x40) answers
                // no RPC afterwards, so the first one would only time out
                if res != 0 {
                    self.running = false;
                    self.dump(b"GSP_INIT_DONE reported an error\0");
                    return Err(EIO);
                }
            }
            Err(e) => {
                self.running = false;
                self.dump(b"no GSP_INIT_DONE\0");
                self.dump_libos_logs();
                return Err(e);
            }
        }
        // the VBIOS copy is no longer needed (FWSEC-SB is built)
        if !self.vbios.is_null() {
            unsafe { nv_rs_clock_store_free(self.vbios.cast()) };
            self.vbios = ptr::null_mut();
        }
        Ok(())
    }
    /// Raw tail of each LibOS log ring (`put`, then qwords), for decoding against the firmware ELF offline.
    #[inline(never)]
    fn dump_libos_logs(&self) {
        let cap = fw::LIBOS_LOG_BYTES / 8 - 1;
        for (li, buf) in self.logs.iter().enumerate() {
            if !buf.live {
                continue;
            }
            let q = |i: u64| {
                u64::from(buf.rd32(&self.dma, i * 8)) | u64::from(buf.rd32(&self.dma, i * 8 + 4)) << 32
            };
            let put = q(0);
            self.note(b"libos log (index, put)\0", li as u64, put, 0, 0);
            let n = put.min(768);
            let mut j = 0;
            while j < n {
                let at = |k: u64| if k < n { q(1 + (put - n + k) % cap) } else { 0 };
                self.note(
                    b"libos q (log<<32|pos, q0, q1, q2)\0",
                    (li as u64) << 32 | j,
                    at(j),
                    at(j + 1),
                    at(j + 2),
                );
                j += 3;
            }
            let put_after = q(0);
            if put_after != put {
                self.note(
                    b"libos log advanced during dump (index, put_before, put_after)\0",
                    li as u64,
                    put,
                    put_after,
                    0,
                );
            }
        }
    }

    #[inline(never)]
    fn dump(&self, when: &'static [u8]) {
        self.error(
            when,
            u64::from(self.rd(GSP + RV + 0x240)),
            u64::from(self.rd(GSP + RV + 0x268)),
            u64::from(self.rd(GSP + 0x040)),
            u64::from(self.rd(SEC2 + 0x040)),
        );
        self.error(
            b"  WPR2 lo, hi; FRTS error; 0x1180f8\0",
            u64::from(self.rd(0x1f_a824)),
            u64::from(self.rd(0x1f_a828)),
            u64::from(self.rd(0x1438)),
            u64::from(self.rd(0x11_80f8)),
        );
    }

    // ---- unload ----

    /// GSP-RM unload, FWSEC-SB, Booter Unload; then both falcons are reset. Returns whether the falcons are known
    /// to be stopped (only then may the system memory they used be freed).
    #[inline(never)]
    fn unload(&mut self) -> bool {
        if self.rd(0) == u32::MAX {
            self.error(b"unload: BAR0 reads all-ones (device gone)\0", 0, 0, 0, 0);
            self.running = false;
            return true;
        }
        if self.running {
            let un = [0u8; 8]; // rpc_unloading_guest_driver_v1F_07: bInPMTransition 0, bGc6Entering 0, newLevel 0
            let mut none = [0u8; 0];
            let r = self.rpc(function::UNLOADING_GUEST_DRIVER, &un, &mut none);
            if !poll_sleep(2_000_000, || self.frd(GSP, 0x040) == 0x8000_0000) {
                self.error(
                    b"unload: GSP mailbox0 after UNLOADING_GUEST_DRIVER (want 80000000)\0",
                    u64::from(self.frd(GSP, 0x040)),
                    r.err().unwrap_or(0) as u64,
                    0,
                    0,
                );
            }
            self.running = false;
        }
        // A boot that stopped before FWSEC-FRTS (for example, Bus Master enable rejected by suspend revocation) gave
        // no falcon an address and set up no WPR2.
        if !self.frts_started {
            return true;
        }
        let mut booter_unload_ok = true;
        if (self.rd(0x1f_a828) >> 4) != 0 {
            let _ = self.tu_reset(GSP);
            if self.fwsec_sb.live {
                let r = self.run(2, 0, 0);
                self.note(
                    b"fwsec-sb: result, status\0",
                    r.err().unwrap_or(0) as u64,
                    u64::from(self.rd(0x1400 + 0x15 * 4) & 0xffff),
                    0,
                    0,
                );
            }
            let r = self.run(1, 0xff, 0xff);
            let wpr2_lo = self.rd(0x1f_a824);
            let wpr2_hi = self.rd(0x1f_a828);
            // kgspExecuteBooterUnloadIfNeeded_TU102: mailbox 0 is 0 and WPR2 is down.
            match r {
                Err(e) => {
                    booter_unload_ok = false;
                    self.error(
                        b"booter-unload: transport failed (errno, WPR2 lo, hi)\0",
                        e as u64,
                        u64::from(wpr2_lo),
                        u64::from(wpr2_hi),
                        0,
                    );
                }
                Ok((m0, m1)) => match fw::classify_booter_unload(m0, wpr2_lo, wpr2_hi) {
                    fw::BooterUnloadOutcome::Clean => {
                        self.note(
                            b"booter-unload: result, WPR2 lo, hi\0",
                            0,
                            u64::from(wpr2_lo),
                            u64::from(wpr2_hi),
                            0,
                        );
                    }
                    fw::BooterUnloadOutcome::MailboxError(code) => {
                        booter_unload_ok = false;
                        self.error(
                            b"booter-unload: failed (mbox0, mbox1, WPR2 lo, hi)\0",
                            u64::from(code),
                            u64::from(m1),
                            u64::from(wpr2_lo),
                            u64::from(wpr2_hi),
                        );
                    }
                    fw::BooterUnloadOutcome::Wpr2StillUp { lo, hi } => {
                        booter_unload_ok = false;
                        self.error(
                            b"booter-unload: WPR2 still up after unload (lo, hi)\0",
                            u64::from(lo),
                            u64::from(hi),
                            0,
                            0,
                        );
                    }
                },
            }
        }
        // the falcons must not touch system memory any more: both reset and their state checked
        let gsp = self.tu_reset(GSP);
        let sec2 = self.tu_reset(SEC2);
        if gsp.is_err() || sec2.is_err() {
            self.error(
                b"unload: falcon reset failed (GSP, SEC2): system memory kept\0",
                gsp.err().unwrap_or(0) as u64,
                sec2.err().unwrap_or(0) as u64,
                0,
                0,
            );
            return false;
        }
        booter_unload_ok
    }
    #[inline(never)]
    fn free_all(&mut self) {
        self.shm_cpu = ptr::null_mut();
        self.shm_bytes = 0;
        let dma = &mut self.dma;
        self.radix3.free();
        for b in [
            &mut self.fwsec_sb,
            &mut self.frts,
            &mut self.boot,
            &mut self.sig,
            &mut self.wpr_meta,
            &mut self.libos,
            &mut self.rmargs,
            &mut self.shm,
            &mut self.sysmem_flush,
        ] {
            b.free(dma);
        }
        for b in self.logs.iter_mut() {
            b.free(dma);
        }
    }

    pub(crate) fn release_os(&mut self) {
        // the Xids still queued: a failed boot or kernel-side RM setup never published the GPU, so the event retry never
        // printed them, and the RPC waits of a teardown may have queued more. No process is named: the RM clients are
        // gone or were never made
        if self.xid.front().is_some() {
            self.log_xids(unsafe { nv_rs_pci_gpu_id(self.pci) }, true, |_| None);
        }
        if !self.vbios.is_null() {
            unsafe { nv_rs_clock_store_free(self.vbios.cast()) };
            self.vbios = ptr::null_mut();
        }
        if !self.elem.is_null() {
            unsafe { nv_rs_clock_store_free(self.elem.cast()) };
            self.elem = ptr::null_mut();
        }
    }

    /// Ends GSP-RM and frees what can be freed: system memory only once the falcons are stopped and
    /// PCI bus-master shutdown is verified (otherwise `bus_master` and DMA backing are preserved: a
    /// leak rather than a device writing into reused pages), then the flush register and DMA context.
    #[inline(never)]
    pub fn fini(&mut self) -> FiniStatus {
        let firmware_exposed = self.launch_reached || self.running || self.frts_started;
        let flush_exposed = self.sysmem_flush.live && self.sysmem_flush_programmed;
        let dma_exposed = firmware_exposed || flush_exposed;
        let mut quiesced = true;
        self.tearing_down = true;
        if dma_exposed || self.bus_master.may_be_enabled() {
            let invalidated = unsafe { boot_dma_invalidated_for(self.pci, self.suspend_gen) };
            if firmware_exposed {
                quiesced = !invalidated && self.unload();
            }
            let disabled = unsafe { self.bus_master.confirm_disabled_for_gen(self.pci, self.suspend_gen) };
            if let Err(rc) = disabled {
                if rc != ESTALE || dma_exposed {
                    quiesced = false;
                    self.error(
                        b"fini: PCI bus-master disable failed (errno): system memory kept\0",
                        rc as u64,
                        0,
                        0,
                        0,
                    );
                }
            }
            if quiesced && !invalidated && disabled.is_ok() && flush_exposed && self.rd(0) != u32::MAX {
                self.wr(0x10_0c10, 0);
            }
            quiesced &= !self.teardown_write_failed.get()
                && (!dma_exposed || !unsafe { boot_dma_invalidated_for(self.pci, self.suspend_gen) });
        }
        self.tearing_down = false;
        if quiesced {
            self.free_all();
            if self.dma_open && self.dma.close_in_place().is_ok() {
                self.dma_open = false;
            }
        }
        self.release_os();
        FiniStatus {
            dma_closed: quiesced && !self.dma_open,
        }
    }

    /// Abandons the DMA context and the radix3 images after PCIe DMA quiescence was verified: their
    /// PCI leases are dropped, the memory stays (a leaked image, not a freed one). The radix3 handover
    /// cannot fail; `false` means the DMA context could not be abandoned, so BAR0 may stay claimed.
    pub(crate) fn abandon_dma_pci(&mut self) -> bool {
        if self.dma_open {
            if self.dma.abandon_pci().is_err() {
                return false;
            }
            self.dma_open = false;
        }
        self.radix3.abandon_pci();
        true
    }
}

/// Outcome of `Ga10xGsp::fini()` returned to teardown/boot error paths.
#[derive(Clone, Copy)]
pub(crate) struct FiniStatus {
    pub dma_closed: bool,
}

/// The zeroed state [`boot`] runs on, or `None` when the allocation fails (nothing touched).
pub(crate) fn alloc_state() -> Option<Heap<Ga10xGsp>> {
    // Safety: every field of Ga10xGsp is valid all-zero (integers, bools, raw pointers, `LinuxDma` = no context, an
    // empty `AutoKernelVec`).
    unsafe { Heap::<Ga10xGsp>::zeroed() }
}

#[cfg(test)]
fn with_test_transport_inner<T>(
    running: bool,
    msgq_writes: u32,
    expect_cmdq_writes: u32,
    expect_running_after: bool,
    run: impl FnOnce(&mut Ga10xGsp) -> T,
) -> T {
    let queues    = fw::Queues::new(3 * GSP_PAGE);
    let mut shm   = std::vec![0u32; queues.total_bytes() as usize / 4];
    let mut elem  = std::vec![0; fw::MAX_ELEMENT_BYTES];
    let mut state = alloc_state().unwrap();
    let gsp       = state.get();
    gsp.queues    = queues;
    gsp.shm_cpu   = shm.as_mut_ptr().cast();
    gsp.shm_bytes = queues.total_bytes() as usize;
    gsp.elem      = elem.as_mut_ptr();
    gsp.running   = running;
    // A queued zeroed record has no valid RPC header or page count.
    gsp.shm_wr32(queues.msgq_write_ptr(), msgq_writes).unwrap();

    let result = run(gsp);
    assert_eq!(gsp.shm_rd32(queues.cmdq_write_ptr()), expect_cmdq_writes);
    assert_eq!(gsp.running, expect_running_after);
    result
}

#[cfg(test)]
pub(crate) fn with_test_rm_replies<T>(
    replies: &[(u32, &[u8])],
    run: impl FnOnce(&mut Ga10xGsp) -> T,
) -> T {
    let total_pages = 32u64;
    let queues = fw::Queues::new(total_pages * GSP_PAGE);
    let mut shm = std::vec![0u32; queues.total_bytes() as usize / 4];
    let mut elem = std::vec![0u8; fw::MAX_ELEMENT_BYTES];
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    gsp.queues = queues;
    gsp.shm_cpu = shm.as_mut_ptr().cast();
    gsp.shm_bytes = queues.total_bytes() as usize;
    gsp.elem = elem.as_mut_ptr();
    gsp.running = true;

    let mut wptr = 0u32;
    for (idx, &(function, payload)) in replies.iter().enumerate() {
        let mut framed = std::vec![0u8; fw::MAX_ELEMENT_BYTES];
        let len = fw::frame_request(&mut framed, function, payload, idx as u32, idx as u32)
            .unwrap();
        let hdr = fw::ELEMENT_HEADER_BYTES;
        fw::wr32(&mut framed, hdr + 16, 0).unwrap(); // rpc_result = 0 (reply)
        fw::wr32(&mut framed, hdr + 20, 0).unwrap(); // rpc_result_private = 0
        fw::wr32(&mut framed, 32, 0).unwrap();
        let mut sum = 0u64;
        for w in 0..len / 8 {
            sum ^= fw::rd64(&framed, w * 8).unwrap();
        }
        fw::wr32(&mut framed, 32, ((sum >> 32) ^ sum) as u32).unwrap();
        let pages = (len as u64).div_ceil(GSP_PAGE) as u32;
        assert!(wptr + pages < queues.count);
        gsp.shm_write(queues.msgq_entry(wptr), &framed[..len]).unwrap();
        wptr += pages;
    }
    gsp.shm_wr32(queues.msgq_write_ptr(), wptr).unwrap();

    let result = run(gsp);
    assert_eq!(gsp.shm_rd32(queues.msgq_read_ptr()), wptr);
    result
}

#[cfg(test)]
pub(crate) fn with_test_enodev_transport<T>(published: bool, run: impl FnOnce(&mut Ga10xGsp) -> T) -> T {
    with_test_transport_inner(
        published,
        u32::from(published),
        u32::from(published),
        false,
        run,
    )
}

#[cfg(test)]
pub(crate) fn with_test_running_no_send_transport<T>(run: impl FnOnce(&mut Ga10xGsp) -> T) -> T {
    with_test_transport_inner(true, 0, 0, true, run)
}

#[cfg(test)]
impl Ga10xGsp {
    /// The first `len` payload bytes (after the element and RPC headers) of the RPC element at CMDQ page `page`.
    pub(crate) fn test_cmdq_payload(&mut self, page: u32, len: usize) -> std::vec::Vec<u8> {
        let off = fw::ELEMENT_HEADER_BYTES + fw::RPC_HEADER_BYTES;
        let mut b = std::vec![0u8; off + len];
        self.shm_read(self.queues.cmdq_entry(page), &mut b).unwrap();
        b.split_off(off)
    }

    /// Queues an `EVENT_POST_EVENT` record for `(client, event)` as a drain or an RPC `wait()` does.
    pub(crate) fn test_post_event(&mut self, client: u32, event: u32) {
        assert!(self.push_posted_event(PostedEvent {
            client,
            event,
            ..PostedEvent::default()
        }));
    }
}

#[cfg(test)]
#[test]
fn purge_posted_events_keeps_the_order_of_other_records_across_the_wrap() {
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    // start two slots before the end of the ring so the queued records wrap
    gsp.posted_head = (POSTED_EVENT_RING - 2) as u16;
    for (client, event) in [(1, 0xa), (2, 0xa), (1, 0xb), (1, 0xa), (3, 0xa)] {
        gsp.test_post_event(client, event);
    }
    // one event of client 1
    assert_eq!(gsp.purge_posted_events(1, Some(0xa)), 2);
    // all of client 3
    assert_eq!(gsp.purge_posted_events(3, None), 1);
    // nothing of a client without records
    assert_eq!(gsp.purge_posted_events(4, None), 0);
    let mut left = std::vec::Vec::new();
    while let Some(ev) = gsp.take_posted_event() {
        left.push((ev.client, ev.event));
    }
    assert_eq!(left, [(2, 0xa), (1, 0xb)]);
    assert!(!gsp.has_posted_events());
}

/// An `EVENT_POST_EVENT` payload (`rpc_post_event_v17_00`, no event data) for `(client, event)`.
#[cfg(test)]
fn test_post_event_payload(client: u32, event: u32) -> [u8; 0x1d] {
    let mut p = [0u8; 0x1d];
    fw::wr32(&mut p, 0x00, client).unwrap();
    fw::wr32(&mut p, 0x04, event).unwrap();
    p
}

#[cfg(test)]
#[test]
fn rpc_wait_keeps_distinct_posts_read_while_the_posted_ring_is_full() {
    let first = test_post_event_payload(2, 0x100);
    let second = test_post_event_payload(2, 0x101);
    // GSP-RM posts two events, then answers the request sent with sequence 2
    let replies: [(u32, &[u8]); 3] = [
        (function::EVENT_POST_EVENT, &first),
        (function::EVENT_POST_EVENT, &second),
        (function::GSP_RM_CONTROL, &[]),
    ];
    with_test_rm_replies(&replies, |gsp| {
        // 255 records queued across the ring's end: the first post fills the ring, the second finds it full
        gsp.posted_head = (POSTED_EVENT_RING - 2) as u16;
        for event in 0..(POSTED_EVENT_RING - 1) as u32 {
            gsp.test_post_event(1, event);
        }
        let mut rx = [0u8; 4];
        assert_eq!(
            gsp.wait(function::GSP_RM_CONTROL, 2, &mut rx, 1000),
            Ok((0, 0))
        );
        assert_eq!(usize::from(gsp.posted_count), POSTED_EVENT_RING);
        assert_eq!(gsp.posted_spill.0.len(), 1);
        let mut got = std::vec::Vec::new();
        while let Some(ev) = gsp.take_posted_event() {
            got.push((ev.client, ev.event));
        }
        let mut want: std::vec::Vec<_> = (0..(POSTED_EVENT_RING - 1) as u32)
            .map(|e| (1, e))
            .collect();
        want.extend([(2, 0x100), (2, 0x101)]);
        assert_eq!(got, want);
        assert!(!gsp.has_posted_events());
    });
}

#[cfg(test)]
#[test]
fn posted_overflow_refills_the_ring_in_order_through_takes_and_purges() {
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    gsp.posted_head = 5;
    for event in 0..POSTED_EVENT_RING as u32 {
        gsp.test_post_event(1, event);
    }
    // the ring is full: the distinct posts go to the overflow, the one identical to a queued record is absorbed
    for (client, event) in [(2, 0xa), (3, 0xa), (2, 0xb), (1, 7)] {
        gsp.test_post_event(client, event);
    }
    assert_eq!(gsp.posted_spill.0.len(), 3);
    // a take moves the oldest overflow record into the ring
    assert_eq!(
        gsp.take_posted_event().map(|ev| (ev.client, ev.event)),
        Some((1, 0))
    );
    assert_eq!(usize::from(gsp.posted_count), POSTED_EVENT_RING);
    // a purge drops from the ring and the overflow, then tops the ring up
    assert_eq!(gsp.purge_posted_events(1, Some(7)), 1);
    assert_eq!(gsp.purge_posted_events(2, None), 2);
    let mut left = std::vec::Vec::new();
    while let Some(ev) = gsp.take_posted_event() {
        left.push((ev.client, ev.event));
    }
    let mut want: std::vec::Vec<_> = (1..POSTED_EVENT_RING as u32)
        .filter(|&e| e != 7)
        .map(|e| (1, e))
        .collect();
    want.push((3, 0xa));
    assert_eq!(left, want);
    assert_eq!(gsp.posted_spill.0.len(), 0);
}

#[cfg(test)]
#[test]
fn posted_overflow_stays_within_its_live_records_through_partial_takes() {
    use crate::kernel_vec::{Heap as _, UvmHeap};
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    for event in 0..POSTED_EVENT_RING as u32 {
        gsp.test_post_event(1, event);
    }
    // three overflow records stay queued: each pass reads two more posts, and the event pass takes only two
    let mut next = 0u32;
    let mut post = |gsp: &mut Ga10xGsp, n: u32| {
        for _ in 0..n {
            gsp.test_post_event(2, next);
            next += 1;
        }
    };
    post(gsp, 3);
    let mut got = std::vec::Vec::new();
    for _ in 0..1000 {
        post(gsp, 2);
        for _ in 0..2 {
            let ev = gsp.take_posted_event().unwrap();
            got.push((ev.client, ev.event));
        }
        assert_eq!(gsp.posted_spill.0.len() - gsp.posted_spill_head, 3);
        // at most five live records: the first allocation holds them all, whatever has passed through it
        assert_eq!(gsp.posted_spill.0.cap(), UvmHeap::INITIAL_CAP);
    }
    while let Some(ev) = gsp.take_posted_event() {
        got.push((ev.client, ev.event));
    }
    let want: std::vec::Vec<_> = (0..POSTED_EVENT_RING as u32)
        .map(|e| (1, e))
        .chain((0..2003).map(|e| (2, e)))
        .collect();
    assert_eq!(got, want);
    assert_eq!(gsp.posted_spill.0.len(), 0);
}

#[cfg(test)]
#[test]
fn rpc_wait_leaves_a_post_queued_when_the_full_ring_has_no_overflow_slot() {
    let first = test_post_event_payload(2, 0x100);
    let second = test_post_event_payload(2, 0x101);
    // GSP-RM posts two events, then answers the request sent with sequence 2
    let replies: [(u32, &[u8]); 3] = [
        (function::EVENT_POST_EVENT, &first),
        (function::EVENT_POST_EVENT, &second),
        (function::GSP_RM_CONTROL, &[]),
    ];
    with_test_rm_replies(&replies, |gsp| {
        // 255 records queued: the first post fills the ring, and the overflow cannot be allocated for the second
        for event in 0..(POSTED_EVENT_RING - 1) as u32 {
            gsp.test_post_event(1, event);
        }
        let mut rx = [0u8; 4];
        {
            let _oom = crate::kernel_vec::test_oom::FailAfterGuard::fail_after(0);
            assert_eq!(
                gsp.wait(function::GSP_RM_CONTROL, 2, &mut rx, 1000),
                Err(ENOMEM)
            );
        }
        // the second post and the reply are still in GSP-RM's queue, nothing was dropped
        assert_eq!(usize::from(gsp.posted_count), POSTED_EVENT_RING);
        assert_eq!(gsp.posted_spill.0.len(), 0);
        assert!(gsp.has_pending_msgq());
        // once the event pass has taken records, the next drain reads the post and drops the stale reply
        let mut got = std::vec::Vec::new();
        for _ in 0..2 {
            let ev = gsp.take_posted_event().unwrap();
            got.push((ev.client, ev.event));
        }
        assert_eq!(gsp.drain_events(), 1);
        assert!(!gsp.has_pending_msgq());
        while let Some(ev) = gsp.take_posted_event() {
            got.push((ev.client, ev.event));
        }
        let mut want: std::vec::Vec<_> = (0..(POSTED_EVENT_RING - 1) as u32)
            .map(|e| (1, e))
            .collect();
        want.extend([(2, 0x100), (2, 0x101)]);
        assert_eq!(got, want);
    });
}

#[cfg(test)]
#[test]
fn rpc_wait_reads_its_reply_when_the_full_ring_has_no_overflow_slot() {
    let post = test_post_event_payload(2, 0x100);
    // GSP-RM answers the request sent with sequence 0, then posts an event
    let replies: [(u32, &[u8]); 2] = [
        (function::GSP_RM_CONTROL, &[]),
        (function::EVENT_POST_EVENT, &post),
    ];
    with_test_rm_replies(&replies, |gsp| {
        for event in 0..POSTED_EVENT_RING as u32 {
            gsp.test_post_event(1, event);
        }
        let mut rx = [0u8; 4];
        {
            // no room for a post: the reply is read all the same, the post behind it is not
            let _oom = crate::kernel_vec::test_oom::FailAfterGuard::fail_after(0);
            assert_eq!(
                gsp.wait(function::GSP_RM_CONTROL, 0, &mut rx, 1000),
                Ok((0, 0))
            );
        }
        assert!(!gsp.take_stale(function::GSP_RM_CONTROL, 0));
        assert_eq!(usize::from(gsp.posted_count), POSTED_EVENT_RING);
        assert_eq!(gsp.posted_spill.0.len(), 0);
        assert!(gsp.has_pending_msgq());
        // the event pass reads the post once it has taken a record
        let mut got = std::vec::Vec::new();
        let ev = gsp.take_posted_event().unwrap();
        got.push((ev.client, ev.event));
        assert_eq!(gsp.drain_events(), 1);
        assert!(!gsp.has_pending_msgq());
        while let Some(ev) = gsp.take_posted_event() {
            got.push((ev.client, ev.event));
        }
        let mut want: std::vec::Vec<_> = (0..POSTED_EVENT_RING as u32).map(|e| (1, e)).collect();
        want.push((2, 0x100));
        assert_eq!(got, want);
    });
}

#[cfg(test)]
#[test]
fn fini_prints_the_xids_a_failed_boot_queued() {
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    gsp.suspend_gen = 1;
    // rpc_os_error_log_v17_00 of Xid 79 without a channel, as an init RPC wait reads it while the slot is BOOTING
    let mut p = [0u8; 0x20];
    fw::wr32(&mut p, 0x00, 79).unwrap();
    fw::wr32(&mut p, 0x0c, u32::MAX).unwrap();
    p[0x10..0x15].copy_from_slice(b"boot\0");
    let log = gsp_xid::OsErrorLog::parse(&p).unwrap();
    assert_eq!(gsp.xid.push_os_error_log(&log), gsp_xid::LogPush::Queued);
    assert!(gsp.fini().dma_closed);
    assert!(gsp.xid.front().is_none());
}

#[cfg(test)]
#[test]
fn teardown_prints_an_empty_error_log_still_waiting_for_its_rc() {
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    gsp.suspend_gen = 1;
    let last_xid_line = || {
        let mut line = [0u8; gsp_xid::LINE_BYTES];
        let n = unsafe { nv_rs_test_last_xid_line(line.as_mut_ptr(), line.len() as u32) };
        std::vec::Vec::from(&line[..n as usize])
    };
    // rpc_os_error_log_v17_00 of Xid 31 on ChID 8 with an empty errString
    let mut p = [0u8; 0x20];
    fw::wr32(&mut p, 0x00, 31).unwrap();
    fw::wr32(&mut p, 0x08, 1).unwrap();
    fw::wr32(&mut p, 0x0c, 8).unwrap();
    let empty = gsp_xid::OsErrorLog::parse(&p).unwrap();
    let _ = last_xid_line();
    // a print pass leaves it queued for its RC, a draining pass prints it as it is
    assert_eq!(gsp.xid.push_os_error_log(&empty), gsp_xid::LogPush::Queued);
    gsp.log_xids(0x0000_0100, false, |_| None);
    assert!(gsp.xid.front().is_some());
    assert_eq!(last_xid_line(), b"");
    gsp.log_xids(0x0000_0100, true, |_| None);
    assert!(gsp.xid.front().is_none());
    assert_eq!(last_xid_line(), b"NVRM: Xid (PCI:0000:01:00): 31, ");
    // its RC, after the line printed, adds none
    let mut rc = [0u8; 0x30];
    fw::wr32(&mut rc, 0x04, 8).unwrap();
    fw::wr32(&mut rc, 0x10, 31).unwrap();
    assert!(!gsp.xid.push_rc_triggered(&gsp_xid::RcTriggered::parse(&rc).unwrap()));
    // the teardown prints one that a pass held
    assert_eq!(gsp.xid.push_os_error_log(&empty), gsp_xid::LogPush::Queued);
    gsp.log_xids(0x0000_0100, false, |_| None);
    assert_eq!(last_xid_line(), b"");
    assert!(gsp.fini().dma_closed);
    assert!(gsp.xid.front().is_none());
    assert_eq!(last_xid_line(), b"NVRM: Xid (PCI:ffff:ff:ff): 31, ");
}

#[cfg(test)]
unsafe extern "C" {
    /// The last line `nv_rs_ga10x_text` printed since the previous call (tests/kernel-unit/ffi.c), 0 bytes for none.
    fn nv_rs_test_last_text_line(out: *mut u8, len: u32) -> u32;
    /// The last line `nv_rs_ga10x_xid` printed since the previous call (tests/kernel-unit/ffi.c), 0 bytes for none.
    fn nv_rs_test_last_xid_line(out: *mut u8, len: u32) -> u32;
}

#[cfg(test)]
#[test]
fn late_error_log_of_a_printed_rc_keeps_its_text_off_the_xid_lines() {
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    let last_text = || {
        let mut line = [0u8; 512];
        let n = unsafe { nv_rs_test_last_text_line(line.as_mut_ptr(), line.len() as u32) };
        std::vec::Vec::from(&line[..n as usize])
    };
    let last_xid_line = || {
        let mut line = [0u8; gsp_xid::LINE_BYTES];
        let n = unsafe { nv_rs_test_last_xid_line(line.as_mut_ptr(), line.len() as u32) };
        std::vec::Vec::from(&line[..n as usize])
    };
    let fallback = b"NVRM: Xid (PCI:0000:01:00): 31, channel 0x00000008, engine 0x00000000";
    let mut rc = [0u8; 0x30];
    fw::wr32(&mut rc, 0x04, 8).unwrap();
    fw::wr32(&mut rc, 0x10, 31).unwrap();
    let rc = gsp_xid::RcTriggered::parse(&rc).unwrap();
    // rpc_os_error_log_v17_00 of the same (Xid, ChID), runlist 1
    let mut p = [0u8; 0x20];
    fw::wr32(&mut p, 0x00, 31).unwrap();
    fw::wr32(&mut p, 0x08, 1).unwrap();
    fw::wr32(&mut p, 0x0c, 8).unwrap();
    let empty = p;
    p[0x10..0x15].copy_from_slice(b"late\0");
    let log = gsp_xid::OsErrorLog::parse(&p).unwrap();
    let empty = gsp_xid::OsErrorLog::parse(&empty).unwrap();
    let _ = last_text();
    let _ = last_xid_line();

    // the RC printed its fallback line before its log came: the log adds no Xid line and its text is kept
    assert!(gsp.xid.push_rc_triggered(&rc));
    gsp.log_xids(0x0000_0100, false, |_| None);
    assert_eq!(last_xid_line(), fallback);
    gsp.os_error_log(&log);
    assert!(gsp.xid.front().is_none());
    assert_eq!(last_xid_line(), b"");
    assert_eq!(
        last_text(),
        b"ga10x: GSP-RM error log of a printed Xid: Xid, previous Xid, chid 31 0 8: late"
    );
    // an empty late log has nothing to keep
    assert!(gsp.xid.push_rc_triggered(&rc));
    gsp.log_xids(0x0000_0100, false, |_| None);
    assert_eq!(last_xid_line(), fallback);
    gsp.os_error_log(&empty);
    assert!(gsp.xid.front().is_none());
    assert_eq!(last_xid_line(), b"");
    assert_eq!(last_text(), b"");
    // a log whose RC is still queued gives that report its Xid line, not a text line
    assert!(gsp.xid.push_rc_triggered(&rc));
    gsp.os_error_log(&log);
    assert!(gsp.xid.front().is_some());
    assert_eq!(last_xid_line(), b"");
    assert_eq!(last_text(), b"");
}

#[cfg(test)]
#[test]
fn stale_prelaunch_cleanup_retains_programmed_flush_dma() {
    let mut state = alloc_state().unwrap();
    let gsp = state.get();
    gsp.suspend_gen = 1;
    assert!(gsp.fini().dma_closed);

    gsp.sysmem_flush.live = true;
    gsp.sysmem_flush_programmed = true;
    assert!(!gsp.fini().dma_closed);
    assert!(gsp.sysmem_flush.live);
}

pub(crate) struct BootFailure {
    pub error: i32,
    pub dma_leaked: bool,
    pub retained: Option<Heap<Ga10xGsp>>,
}

/// Boots GSP-RM using the zeroed state from [`alloc_state`]. On failure the caller
/// retains any DMA owner still holding the PCI lease.
pub(crate) fn boot(
    mut h: Heap<Ga10xGsp>,
    pci: *mut c_void,
    suspend_gen: u64,
) -> Result<Heap<Ga10xGsp>, BootFailure> {
    let g = h.get();
    Ga10xGsp::new_into(g, pci);
    g.suspend_gen = suspend_gen;
    // refused before the DMA context and bus mastering, so the refusal leaves the device as it was
    if (g.rd(0x1f_a828) >> 4) != 0 {
        error(
            pci,
            b"WPR2 already up at attach: refusing before DMA setup (lo, hi)\0",
            u64::from(g.rd(0x1f_a824)),
            u64::from(g.rd(0x1f_a828)),
            0,
            0,
        );
        return Err(BootFailure {
            error: EBUSY,
            dma_leaked: false,
            retained: None,
        });
    }
    // GA10x addresses 47 bits. nvdriver's probe holds the device at 32 bits for its lifetime: widen the streaming
    // mask first, or the system memory of every client (mapped per page with the DMA API) would be bounced through
    // swiotlb. The coherent mask stays at the probe's width, so our own buffers come from below 4 GiB (a 47-bit context
    // is refused while the probe's 32-bit lease holds: the 32-bit one is taken then).
    let widen = unsafe { nv_rs_pci_widen_dma(pci, 47) };
    if widen != 0 {
        error(
            pci,
            b"DMA mask not widened to 47 bits (error): staying at the probe's\0",
            widen as u64,
            0,
            0,
            0,
        );
    }
    let dma = match unsafe { LinuxDma::from_owned_pci(pci, 47) } {
        Ok(d) => Ok(d),
        Err(e) if e.0 == EBUSY => unsafe { LinuxDma::from_owned_pci(pci, 32) },
        Err(e) => Err(e),
    };
    g.dma = dma.map_err(|e| {
        error(pci, b"DMA context\0", e.0 as u64, 0, 0, 0);
        BootFailure {
            error: e.0,
            dma_leaked: false,
            retained: None,
        }
    })?;
    g.dma_open = true;
    g.begin_provenance();
    // Turing turns bus mastering on only once FWSEC-FRTS is about to run (`fwsec_frts`), so a refusal before it
    // leaves the device as it was
    let r = g.init().and_then(|()| g.boot());
    if let Err(e) = r {
        error(pci, b"boot failed\0", e as u64, 0, 0, 0);
        #[cfg(not(test))]
        let _node_guard = crate::gsp_bringup::NodeLockGuard::acquire();
        let fini = g.fini();
        let dma_leaked = !fini.dma_closed;
        let retained = (dma_leaked && !g.abandon_dma_pci()).then_some(h);
        return Err(BootFailure {
            error: e,
            dma_leaked,
            retained,
        });
    }
    Ok(h)
}

#[cfg(test)]
mod tests {
    use super::rpc_spin_should_continue;

    #[test]
    fn rpc_spin_policy_respects_50us_contended_and_200us_uncontended_ceilings() {
        assert!(rpc_spin_should_continue(0, false));
        assert!(rpc_spin_should_continue(0, true));
        assert!(rpc_spin_should_continue(49_999, true));
        assert!(!rpc_spin_should_continue(50_000, true));
        assert!(rpc_spin_should_continue(50_000, false));
        assert!(rpc_spin_should_continue(199_999, false));
        assert!(!rpc_spin_should_continue(199_999, true));
        assert!(!rpc_spin_should_continue(200_000, false));
        assert!(!rpc_spin_should_continue(200_000, true));
    }
}
