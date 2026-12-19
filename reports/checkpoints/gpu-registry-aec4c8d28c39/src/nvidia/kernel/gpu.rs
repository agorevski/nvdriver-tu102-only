//! PCI probe's Rust-owned preparation state. This is not engine readiness.
use crate::dma::LinuxDma;
use core::{
    ffi::c_void,
    mem,
    ptr::{self, NonNull},
    sync::atomic::{AtomicU32, Ordering},
};
use nv_rs_core::hardware::{self, BootRegisters};
extern "C" {
    fn nv_rs_gpu_module_get() -> bool;
    fn nv_rs_gpu_module_put();
    fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32;
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProbeInfo {
    pub vendor: u16,
    pub device: u16,
    pub subvendor: u16,
    pub subdevice: u16,
    pub boot0: u32,
    pub boot1: u32,
    pub boot42: u32,
}
pub struct KernelGpu {
    // One base reference belongs to the PCI driver until removal's last action.
    lifetime: AtomicU32,
    cleanup: Option<Cleanup>,
    pci: NonNull<c_void>,
    dma: Option<LinuxDma>,
    boot: BootRegisters,
    device: u16,
    architecture: u32,
    implementation: u32,
}
const REMOVED: u32 = 1 << 30;
const CLOSED: u32 = 1 << 31;
const REFERENCES: u32 = REMOVED - 1;
#[derive(Clone, Copy)]
struct Cleanup {
    owner: *mut c_void,
    destroy: unsafe extern "C" fn(*mut c_void),
    retry: unsafe extern "C" fn(*mut c_void),
    operation: Option<Operation>,
}
#[derive(Clone, Copy)]
struct Operation {
    lock: unsafe extern "C" fn(*mut c_void) -> i32,
    unlock: unsafe extern "C" fn(*mut c_void),
}
/// Owns GPU storage lifetime, not hardware readiness or an operational GPU lock.
/// It intentionally is not Send/Sync. Leaking it retains storage/resources.
/// Final Drop runs in a live module context: active VFS/probe/removal callback
/// or a worker joined by module exit. !Send alone does not establish that rule.
pub struct GpuLease {
    raw: NonNull<KernelGpu>,
}
impl GpuLease {
    /// # Safety
    /// storage is pinned until its installed cleanup callback destroys it.
    /// Caller serializes first lookup with PCI removal/close, or holds another
    /// lease. No whole-object &mut reference may coexist with active leases.
    /// Caller executes in an active module context (file/probe/removal, or an
    /// exit-joined worker); release of the final module reference occurs there.
    pub unsafe fn acquire_pinned(storage: *mut KernelGpu) -> Result<Self, i32> {
        if !valid(storage) {
            return Err(-22);
        }
        if !nv_rs_gpu_module_get() {
            return Err(-19);
        }
        let counter = &*ptr::addr_of!((*storage).lifetime);
        let acquired = counter.try_update(Ordering::AcqRel, Ordering::Acquire, |state| {
            if state & (REMOVED | CLOSED) != 0
                || state & REFERENCES == 0
                || state & REFERENCES == REFERENCES
            {
                None
            } else {
                Some(state + 1)
            }
        });
        if let Err(state) = acquired {
            nv_rs_gpu_module_put();
            return Err(
                if state & (REMOVED | CLOSED) != 0 || state & REFERENCES == 0 {
                    -19
                } else {
                    -75
                },
            );
        }
        if (*storage).cleanup.is_none() {
            release(storage);
            nv_rs_gpu_module_put();
            return Err(-95);
        }
        Ok(Self {
            raw: NonNull::new_unchecked(storage),
        })
    }
    pub fn try_clone(&self) -> Result<Self, i32> {
        unsafe { Self::acquire_pinned(self.raw.as_ptr()) }
    }
    pub fn hardware_ready(&self) -> bool {
        unsafe {
            let p = self.raw.as_ptr();
            (&*ptr::addr_of!((*p).lifetime)).load(Ordering::Acquire) & (REMOVED | CLOSED) == 0
                && (*p).hardware_ready()
        }
    }
    pub fn matches_pci(&self, pci: *mut c_void) -> bool {
        unsafe { (*self.raw.as_ptr()).pci.as_ptr() == pci }
    }
    pub(crate) fn matches_storage(&self, storage: *mut KernelGpu) -> bool {
        self.raw.as_ptr() == storage
    }
    /// Immutable boot-derived architecture/implementation admitted at probe.
    /// GV100 uses raw0x14, not RM control-architecture0x140. This does not prove
    /// PF/VF runtime selection, actual HAL factory construction, or readiness.
    pub fn identity(&self) -> Result<(u32, u32), i32> {
        if self.removed() {
            return Err(-19);
        }
        unsafe {
            let gpu = self.raw.as_ptr();
            Ok(((*gpu).architecture, (*gpu).implementation))
        }
    }
    fn removed(&self) -> bool {
        unsafe {
            (&*ptr::addr_of!((*self.raw.as_ptr()).lifetime)).load(Ordering::Acquire)
                & (REMOVED | CLOSED)
                != 0
        }
    }
    /// Acquire an owned process-context register backend. The GPU cleanup
    /// owner retains its PCI lease until this cloned GPU/module lease drains.
    /// This does not establish engine readiness or acquire a HAL operation lock.
    ///
    /// # Safety
    /// Caller selects the actual physical HAL and holds its operation/access
    /// policy lock for subsequent register sequences. Register writes must be
    /// valid for actual GPU initialization/mapping/IRQ state; this guard grants
    /// lifetime only. Removal must quiesce engines/IRQs before owner teardown.
    /// Preserve an active module execution context through final guard Drop,
    /// exactly as required for the underlying GpuLease.
    pub unsafe fn register_io(&self) -> Result<GpuRegisters, i32> {
        let gpu = self.try_clone()?;
        Ok(GpuRegisters { gpu })
    }
    /// Acquire this owner's process-context sequence mutex and an owned GPU
    /// lease. Removal blocks new acquisitions, then drains this mutex before
    /// marking PCI removed. Recursive acquisition on the same task is forbidden.
    ///
    /// # Safety
    /// Same actual HAL/access-policy and module-context requirements as
    /// register_io. The mutex serializes this owner's operations only; it is
    /// not the original RM global/multi-GPU lock hierarchy or a readiness token.
    /// Must run in sleepable context, with no spinlock or RCU read-side section.
    /// Drop must occur on the acquiring task. Registry/operation/PCI lock order
    /// must be consistent; do not acquire a removal-held registry lock inside.
    pub unsafe fn lock_register_io(&self) -> Result<LockedGpuRegisters, i32> {
        let registers = self.register_io()?;
        let cleanup = (*registers.gpu.raw.as_ptr()).cleanup.ok_or(-95)?;
        let operation = cleanup.operation.ok_or(-95)?;
        let status = (operation.lock)(cleanup.owner);
        if status != 0 {
            return Err(status);
        }
        // Acquisition may have slept while removal marked GPU removed.
        if registers.gpu.removed() {
            (operation.unlock)(cleanup.owner);
            return Err(-19);
        }
        Ok(LockedGpuRegisters {
            registers,
            owner: cleanup.owner,
            unlock: operation.unlock,
        })
    }
}

pub struct LockedGpuRegisters {
    registers: GpuRegisters,
    owner: *mut c_void,
    unlock: unsafe extern "C" fn(*mut c_void),
}
impl LockedGpuRegisters {
    pub fn read(&mut self, offset: u32) -> Result<u32, i32> {
        self.registers.read(offset)
    }
    pub fn write(&mut self, offset: u32, value: u32) -> Result<(), i32> {
        self.registers.write(offset, value)
    }
}
impl Drop for LockedGpuRegisters {
    fn drop(&mut self) {
        // Rust drops registers afterwards: release the embedded C mutex before
        // the final GPU lease can destroy its containing owner/storage.
        unsafe { (self.unlock)(self.owner) }
    }
}
impl nv_rs_core::gpu::registers::RegisterIo for LockedGpuRegisters {
    fn read32(&mut self, offset: u32) -> Result<u32, nv_rs_abi::NvStatus> {
        self.read(offset).map_err(|_| nv_rs_abi::NvStatus(0xffff))
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), nv_rs_abi::NvStatus> {
        self.write(offset, value)
            .map_err(|_| nv_rs_abi::NvStatus(0xffff))
    }
}

/// Owns GPU storage, the transitive PCI lease and module code through every
/// process-context MMIO call. No raw PCI pointer or escaping LinuxPci lease is
/// exposed. Non-Send/non-Sync, like its GpuLease. Same final module-context
/// contract as GpuLease applies to Drop. HAL/RMW serialization stays required.
pub struct GpuRegisters {
    gpu: GpuLease,
}
impl GpuRegisters {
    pub fn read(&mut self, offset: u32) -> Result<u32, i32> {
        if self.gpu.removed() {
            return Err(-19);
        }
        let pci = unsafe { (*self.gpu.raw.as_ptr()).pci.as_ptr() };
        let mut value = 0;
        let status = unsafe { nv_rs_pci_read32(pci, u64::from(offset), &mut value) };
        if status == 0 {
            Ok(value)
        } else {
            Err(status)
        }
    }
    pub fn write(&mut self, offset: u32, value: u32) -> Result<(), i32> {
        if self.gpu.removed() {
            return Err(-19);
        }
        let pci = unsafe { (*self.gpu.raw.as_ptr()).pci.as_ptr() };
        match unsafe { nv_rs_pci_write32(pci, u64::from(offset), value) } {
            0 => Ok(()),
            error => Err(error),
        }
    }
}
impl nv_rs_core::gpu::registers::RegisterIo for GpuRegisters {
    fn read32(&mut self, offset: u32) -> Result<u32, nv_rs_abi::NvStatus> {
        self.read(offset).map_err(|_| nv_rs_abi::NvStatus(0xffff))
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), nv_rs_abi::NvStatus> {
        self.write(offset, value)
            .map_err(|_| nv_rs_abi::NvStatus(0xffff))
    }
}
impl Drop for GpuLease {
    fn drop(&mut self) {
        unsafe {
            release(self.raw.as_ptr());
            nv_rs_gpu_module_put();
        }
    }
}
/// Caller consumes exactly one live reference and makes no further storage access.
unsafe fn release(storage: *mut KernelGpu) {
    let previous = (&*ptr::addr_of!((*storage).lifetime)).fetch_sub(1, Ordering::AcqRel);
    if previous & REFERENCES == 1 && previous & REMOVED != 0 {
        finish_removed(storage);
    }
}
unsafe fn finish_removed(storage: *mut KernelGpu) {
    if (&*ptr::addr_of!((*storage).lifetime))
        .compare_exchange(
            REMOVED,
            REMOVED | CLOSED,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_err()
    {
        return;
    }
    // No live lease or driver reference exists now. Only here may &mut form.
    let result = (&mut *storage).close_dma();
    let cleanup = (*storage).cleanup;
    if result.is_ok() {
        ptr::drop_in_place(storage);
        if let Some(c) = cleanup {
            (c.destroy)(c.owner);
        }
    } else {
        // Transfer a reference to the cleanup worker before scheduling it.
        (&*ptr::addr_of!((*storage).lifetime)).store(REMOVED | 1, Ordering::Release);
        if let Some(c) = cleanup {
            (c.retry)(c.owner);
        }
    }
}
impl KernelGpu {
    /// # Safety
    /// pci is an owning Linux nv_rs_pci lease for the device described by info.
    /// The caller serializes probe/remove and has not enabled engine DMA/IRQs.
    pub unsafe fn prepare(pci: *mut c_void, info: ProbeInfo) -> Result<Self, i32> {
        if pci.is_null()
            || info.vendor != 0x10de
            || hardware::product(info.device, info.subvendor, info.subdevice).is_none()
        {
            return Err(-19);
        }
        if info.boot0 & info.boot42 == u32::MAX {
            return Err(-19);
        }
        let architecture = (info.boot42 >> 24) & 63;
        let implementation = (info.boot42 >> 20) & 15;
        let soc = hardware::soc_key(info.boot0);
        // Tuple admission does not establish a live HAL factory or hardware
        // state. Never fabricate factory slots/readiness from this match.
        if !hardware::CHIPS.iter().any(|t| {
            if t.soc == 0 {
                info.boot42 != 0
                    && t.architecture != 0
                    && t.architecture == architecture
                    && t.implementation == implementation
            } else {
                t.soc == soc
            }
        }) {
            return Err(-95);
        }
        // Original PCI probe begins with a conservative 32-bit DMA mask. A
        // verified chip/platform capability must widen it before wider use.
        let dma = LinuxDma::from_owned_pci(pci, 32).map_err(|e| e.0)?;
        Ok(Self {
            lifetime: AtomicU32::new(1),
            cleanup: None,
            pci: NonNull::new_unchecked(pci),
            dma: Some(dma),
            boot: BootRegisters {
                boot0: info.boot0,
                boot1: info.boot1,
                boot42: info.boot42,
            },
            device: info.device,
            architecture,
            implementation,
        })
    }
    pub fn close(&mut self) -> Result<(), i32> {
        // For ordinary exclusively-owned Rust values only. Pinned C storage
        // uses nv_rs_gpu_close, which checks references BEFORE forming &mut.
        if self.cleanup.is_some() {
            return Err(-16);
        }
        claim_base_close(&self.lifetime)?;
        let result = self.close_dma();
        if result.is_err() {
            self.lifetime.store(1, Ordering::Release);
        }
        result
    }
    fn close_dma(&mut self) -> Result<(), i32> {
        let Some(dma) = self.dma.take() else {
            return Err(-22);
        };
        match dma.close() {
            Ok(()) => Ok(()),
            Err(failure) => {
                self.dma = Some(failure.backend);
                Err(failure.error.0)
            }
        }
    }
    pub const fn hardware_ready(&self) -> bool {
        false
    }
    pub const fn boot(&self) -> BootRegisters {
        self.boot
    }
    pub const fn device(&self) -> u16 {
        self.device
    }
    pub const fn architecture(&self) -> (u32, u32) {
        (self.architecture, self.implementation)
    }
}
fn claim_base_close(counter: &AtomicU32) -> Result<(), i32> {
    counter
        .compare_exchange(1, CLOSED, Ordering::AcqRel, Ordering::Acquire)
        .map(|_| ())
        .map_err(|state| if state & CLOSED != 0 { -22 } else { -16 })
}
fn valid<T>(p: *const T) -> bool {
    !p.is_null() && (p as usize).is_multiple_of(mem::align_of::<T>())
}
#[no_mangle]
pub extern "C" fn nv_rs_gpu_state_size() -> usize {
    mem::size_of::<KernelGpu>()
}
#[no_mangle]
pub extern "C" fn nv_rs_gpu_state_align() -> usize {
    mem::align_of::<KernelGpu>()
}
/// # Safety
/// Pointers refer to correctly sized kernel allocations; storage is uninitialized.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_gpu_prepare(
    pci: *mut c_void,
    info: *const ProbeInfo,
    storage: *mut KernelGpu,
) -> i32 {
    if !valid(info) || !valid(storage) {
        return -22;
    }
    match KernelGpu::prepare(pci, ptr::read(info)) {
        Ok(gpu) => {
            ptr::write(storage, gpu);
            0
        }
        Err(error) => error,
    }
}
/// # Safety
/// Same storage/PCI contract as prepare; owner callbacks remain live until the
/// final GPU reference is destroyed, and destroy frees this pinned storage.
/// Optional lock/unlock are supplied as a pair. A nonzero lock result must not
/// retain its mutex; success must remain locked until the matching unlock.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_gpu_prepare_owned(
    pci: *mut c_void,
    info: *const ProbeInfo,
    storage: *mut KernelGpu,
    owner: *mut c_void,
    destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    retry: Option<unsafe extern "C" fn(*mut c_void)>,
    lock: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    unlock: Option<unsafe extern "C" fn(*mut c_void)>,
) -> i32 {
    if !valid(info) || !valid(storage) || owner.is_null() {
        return -22;
    }
    let (Some(destroy), Some(retry)) = (destroy, retry) else {
        return -22;
    };
    let operation = match (lock, unlock) {
        (Some(lock), Some(unlock)) => Some(Operation { lock, unlock }),
        (None, None) => None,
        _ => return -22,
    };
    match KernelGpu::prepare(pci, ptr::read(info)) {
        Ok(mut gpu) => {
            gpu.cleanup = Some(Cleanup {
                owner,
                destroy,
                retry,
                operation,
            });
            ptr::write(storage, gpu);
            0
        }
        Err(error) => error,
    }
}
/// # Safety
/// Storage is live through a base reference or lease; caller serializes legacy
/// base close with first lookup. Managed owner storage always returns Busy and
/// must use owner_remove/final-reference cleanup. Unmanaged quiescent storage
/// may be destroyed on success. No &mut is formed on the Busy path.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_gpu_close(storage: *mut KernelGpu) -> i32 {
    if !valid(storage) {
        return -22;
    }
    if (*storage).cleanup.is_some() {
        return -16;
    }
    if let Err(e) = claim_base_close(&*ptr::addr_of!((*storage).lifetime)) {
        return e;
    }
    match (&mut *storage).close_dma() {
        Ok(()) => {
            ptr::drop_in_place(storage);
            0
        }
        Err(e) => {
            (&*ptr::addr_of!((*storage).lifetime)).store(1, Ordering::Release);
            e
        }
    }
}
/// # Safety
/// Called only during exclusive probe setup before publishing storage/leases.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_gpu_set_cleanup(
    storage: *mut KernelGpu,
    owner: *mut c_void,
    destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    retry: Option<unsafe extern "C" fn(*mut c_void)>,
) -> i32 {
    if !valid(storage) || owner.is_null() {
        return -22;
    }
    let (Some(destroy), Some(retry)) = (destroy, retry) else {
        return -22;
    };
    if (&*ptr::addr_of!((*storage).lifetime)).load(Ordering::Acquire) != 1 {
        return -16;
    }
    if (*storage).cleanup.is_some() {
        return -16;
    }
    ptr::write(
        ptr::addr_of_mut!((*storage).cleanup),
        Some(Cleanup {
            owner,
            destroy,
            retry,
            operation: None,
        }),
    );
    0
}
/// # Safety
/// Driver still owns its base reference. Blocks new acquisitions/readiness.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_gpu_mark_removed(storage: *mut KernelGpu) {
    (&*ptr::addr_of!((*storage).lifetime)).fetch_or(REMOVED, Ordering::AcqRel);
}
/// # Safety
/// PCI/IRQ access has been quiesced/marked removed. Consume the driver base
/// reference exactly once, as the caller's LAST access to its cleanup context.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_gpu_release_driver(storage: *mut KernelGpu) {
    nv_rs_gpu_mark_removed(storage);
    release(storage);
}
/// # Safety
/// Called by the serialized cleanup worker holding the retained retry reference.
#[no_mangle]
pub unsafe extern "C" fn nv_rs_gpu_retry_cleanup(storage: *mut KernelGpu) {
    release(storage);
}
const _: () = assert!(mem::size_of::<ProbeInfo>() == 20);
