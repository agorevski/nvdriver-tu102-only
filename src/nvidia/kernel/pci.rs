//! Owning Linux PCI/BAR0 bridge. Constructed only from the PCI core's probe.
use core::{ffi::c_void, ptr::NonNull};
use nv_rs_abi::NvStatus;
use nv_rs_core::{
    fifo::{context, lpwr, preempt},
    gpu::{
        bringup::ExecutedStatus,
        gv100::load::access::PciAddress,
        registers::RegisterIo,
        timer::interrupt,
    },
    hardware::RegisterReader,
};
unsafe extern "C" {
    fn nv_rs_pci_open(pdev: *mut c_void, result: *mut *mut c_void) -> i32;
    fn nv_rs_pci_read_config32(
        pci: *mut c_void,
        domain: u32,
        bus: u32,
        slot: u32,
        function: u32,
        offset: u32,
        value: *mut u32,
    ) -> i32;
    fn nv_rs_pci_get(pci: *mut c_void) -> bool;
    fn nv_rs_pci_put(pci: *mut c_void);
    fn nv_rs_pci_mark_removed(pci: *mut c_void);
    fn nv_rs_pci_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_read32_irq(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_write32_irq(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_pci_timer_irq_lock(pci: *mut c_void) -> usize;
    fn nv_rs_pci_timer_irq_unlock(pci: *mut c_void, flags: usize);
    fn nv_rs_pci_context_wc_flush();
    fn nv_rs_pci_context_irq_lock(pci: *mut c_void) -> usize;
    fn nv_rs_pci_context_irq_unlock(pci: *mut c_void, flags: usize);
    fn nv_rs_pci_pmu_mutex_lock(pci: *mut c_void) -> usize;
    fn nv_rs_pci_pmu_mutex_unlock(pci: *mut c_void, flags: usize);
    fn nv_rs_pci_write32(pci: *mut c_void, offset: u64, value: u32) -> i32;
    fn nv_rs_pci_negotiate_dma(pci: *mut c_void, bits: u32) -> i32;
    fn nv_rs_pci_bus_master(pci: *mut c_void, enabled: bool) -> i32;
    fn nv_rs_pci_bus_master_disable_for_gen(pci: *mut c_void, expected_gen: u64) -> i32;
    pub(crate) fn nv_rs_pci_suspend_dma_gen(pci: *mut c_void) -> u64;
    pub(crate) fn nv_rs_pci_store_u32_release_for_gen(
        pci: *mut c_void,
        dst: *mut u32,
        value: u32,
        generation: u64,
    ) -> i32;
    pub(crate) fn nv_rs_pci_is_suspend_dma_revoked(pci: *mut c_void) -> bool;
    fn nv_rs_pci_function_present(
        pci: *mut c_void,
        domain: u32,
        bus: u32,
        slot: u32,
        function: u32,
        present: *mut bool,
    ) -> i32;
}
fn status(value: i32) -> Result<(), i32> {
    if value == 0 {
        Ok(())
    } else {
        Err(value)
    }
}
/// A resource lease, not a hardware-readiness token. DMA contexts hold additional
/// leases. PCI remove must quiesce engines/interrupts and mark_removed first.
/// This type is not Send/Sync; adapters must explicitly serialize ownership.
pub struct LinuxPci {
    raw: NonNull<c_void>,
}

/// Borrowed BAR0 access that never takes the process-context register mutex.
pub(crate) struct IrqRegisters<'a>(&'a LinuxPci);

impl RegisterIo for IrqRegisters<'_> {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        unsafe { self.0.read_in_irq(offset.into()) }.map_err(|_| NvStatus(0xffff))
    }

    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        unsafe { self.0.write_in_irq(offset.into(), value) }.map_err(|_| NvStatus(0xffff))
    }
}

struct IrqGuard<'a> {
    pci: &'a LinuxPci,
    flags: usize,
    unlock: unsafe extern "C" fn(*mut c_void, usize),
}

impl Drop for IrqGuard<'_> {
    fn drop(&mut self) {
        unsafe { (self.unlock)(self.pci.raw.as_ptr(), self.flags) }
    }
}

impl<'a> interrupt::IrqLock for IrqRegisters<'a> {
    type Registers = Self;

    fn with_lock<T>(&mut self, operation: impl FnOnce(&mut Self::Registers) -> T) -> T {
        let pci = self.0;
        let _guard = IrqGuard {
            pci,
            flags: unsafe { nv_rs_pci_timer_irq_lock(pci.raw.as_ptr()) },
            unlock: nv_rs_pci_timer_irq_unlock,
        };
        operation(self)
    }
}

impl LinuxPci {
    pub(crate) fn token(&self) -> *mut c_void {
        self.raw.as_ptr()
    }

    /// # Safety
    /// The caller pins the actual initialized GV100 PMU and D0/BAR0 lease,
    /// admits direct register routing, and retains the unique mutex state
    /// for this device across acquire, release and recovery.
    pub(crate) unsafe fn try_pmu_lpwr_mutex(
        &self,
        state: &mut lpwr::mutex::Mutex,
        incoming: u32,
    ) -> Result<lpwr::Attempt, NvStatus> {
        unsafe {
            let _guard = self.pmu_mutex_guard();
            state.try_acquire(&mut self.irq_registers(), incoming)
        }
    }

    /// # Safety
    /// Same live owner, lease and retained state as try_pmu_lpwr_mutex.
    pub(crate) unsafe fn release_pmu_lpwr_mutex(
        &self,
        state: &mut lpwr::mutex::Mutex,
        incoming: u32,
    ) -> Result<(), NvStatus> {
        unsafe {
            let _guard = self.pmu_mutex_guard();
            state.release(&mut self.irq_registers(), incoming)
        }
    }

    unsafe fn pmu_mutex_guard(&self) -> IrqGuard<'_> {
        unsafe {
            IrqGuard {
                pci: self,
                flags: nv_rs_pci_pmu_mutex_lock(self.raw.as_ptr()),
                unlock: nv_rs_pci_pmu_mutex_unlock,
            }
        }
    }

    /// # Safety
    /// The caller pins this admitted physical GV100 FIFO, BAR and D0. The
    /// resolved command descriptor belongs to this GPU, and its backing
    /// remains live until confirmed quiescent. The restriction provider
    /// must be IRQ-safe and must never reacquire the context lock.
    pub(crate) unsafe fn submit_fifo_context(
        &self,
        command: &mut context::Command,
        policy: &preempt::Policy,
        restricted: impl FnMut(u8) -> Result<bool, NvStatus>,
    ) -> Result<ExecutedStatus, NvStatus> {
        unsafe {
            if command.phase() != context::Phase::New {
                return Err(NvStatus(0x40));
            }
            self.with_fifo_context_registers(|io| command.submit_locked(io, policy, restricted))
        }
    }

    unsafe fn with_fifo_context_registers<R>(
        &self,
        operation: impl FnOnce(&mut IrqRegisters<'_>) -> R,
    ) -> R {
        unsafe {
            nv_rs_pci_context_wc_flush();
            let _guard = IrqGuard {
                pci: self,
                flags: nv_rs_pci_context_irq_lock(self.raw.as_ptr()),
                unlock: nv_rs_pci_context_irq_unlock,
            };
            operation(&mut self.irq_registers())
        }
    }

    /// # Safety
    /// Same direct GV100 route and retained descriptor as submit_fifo_context.
    /// The live restriction and power owner must be safe in the caller context.
    pub(crate) unsafe fn dispatch_fifo_context(
        &self,
        transaction: &mut context::Dispatch,
        input: context::DispatchInput<'_>,
        owner: &mut dyn context::DispatchServices,
    ) -> Result<ExecutedStatus, NvStatus> {
        unsafe {
            transaction.run(input, owner, |command, owner| {
                self.with_fifo_context_registers(|registers| {
                    let policy = owner.restriction_policy();
                    command.submit_locked(registers, &policy, |runlist| owner.restricted(runlist))
                })
            })
        }
    }

    /// # Safety
    /// The owner pins D0 and the BAR for the full borrow, owns the required
    /// interrupt/source serialization and drains this handler before removal.
    /// Only admitted ISR-safe offsets and operations may use this transport.
    pub(crate) unsafe fn irq_registers(&self) -> IrqRegisters<'_> {
        IrqRegisters(self)
    }

    /// # Safety
    /// pdev must point to the currently probing device owned by nvidia_rs. The
    /// caller is responsible for matching chip/HAL admission and PCI remove.
    pub unsafe fn from_probe(pdev: *mut c_void) -> Result<Self, i32> {
        unsafe {
            let mut raw = core::ptr::null_mut();
            status(nv_rs_pci_open(pdev, &mut raw))?;
            Ok(Self {
                raw: NonNull::new(raw).ok_or(-5)?,
            })
        }
    }
    /// # Safety
    /// The IRQ owner retains this lease, masks/quiesces/synchronizes handlers
    /// before removal, and serializes chip-specific RMW registers itself.
    /// Unlike process-context read(), this path never takes a sleeping mutex.
    pub unsafe fn read_in_irq(&self, offset: u64) -> Result<u32, i32> {
        unsafe {
            let mut value = 0;
            status(nv_rs_pci_read32_irq(self.raw.as_ptr(), offset, &mut value))?;
            Ok(value)
        }
    }
    /// # Safety
    /// Same lifetime/serialization requirements as read_in_irq, plus the HAL
    /// must establish that this register write is valid for its IRQ state.
    pub unsafe fn write_in_irq(&self, offset: u64, value: u32) -> Result<(), i32> {
        unsafe { status(nv_rs_pci_write32_irq(self.raw.as_ptr(), offset, value)) }
    }
    pub fn try_lease(&self) -> Result<Self, i32> {
        if unsafe { nv_rs_pci_get(self.raw.as_ptr()) } {
            Ok(Self { raw: self.raw })
        } else {
            Err(-19)
        }
    }
    pub fn read(&mut self, offset: u64) -> Result<u32, i32> {
        let mut value = 0;
        status(unsafe { nv_rs_pci_read32(self.raw.as_ptr(), offset, &mut value) })?;
        Ok(value)
    }
    pub fn write(&mut self, offset: u64, value: u32) -> Result<(), i32> {
        status(unsafe { nv_rs_pci_write32(self.raw.as_ptr(), offset, value) })
    }
    /// Read-only process-context lookup for an existing Linux PCI function.
    /// Target references are released before return; no target BAR/config/DMA
    /// access or driver ownership change occurs. Removal of this lease fails.
    pub fn pci_function_present(&mut self, address: PciAddress) -> Result<bool, i32> {
        if address.domain > i32::MAX as u32 || address.slot > 31 || address.function > 7 {
            return Err(-22);
        }
        let mut present = false;
        status(unsafe {
            nv_rs_pci_function_present(
                self.raw.as_ptr(),
                address.domain,
                u32::from(address.bus),
                u32::from(address.slot),
                u32::from(address.function),
                &mut present,
            )
        })?;
        Ok(present)
    }
    /// Read an existing target's config dword without changing its ownership.
    /// None means no target; disconnected device and failed reads remain errors.
    pub fn read_function_config32(
        &mut self,
        address: PciAddress,
        offset: u32,
    ) -> Result<Option<u32>, i32> {
        if address.domain > i32::MAX as u32
            || address.slot > 31
            || address.function > 7
            || offset & 3 != 0
        {
            return Err(-22);
        }
        if offset > 0xffc {
            return Err(-34);
        }
        let mut value = 0;
        let result = unsafe {
            nv_rs_pci_read_config32(
                self.raw.as_ptr(),
                address.domain,
                u32::from(address.bus),
                u32::from(address.slot),
                u32::from(address.function),
                offset,
                &mut value,
            )
        };
        if result == -2 {
            return Ok(None);
        }
        status(result)?;
        Ok(Some(value))
    }
    /// Requires the caller to establish a chip/platform-supported width; the C
    /// domain refuses incompatible changes while any DMA context is alive.
    pub fn negotiate_dma(&mut self, bits: u32) -> Result<(), i32> {
        status(unsafe { nv_rs_pci_negotiate_dma(self.raw.as_ptr(), bits) })
    }
    /// # Safety
    /// Engine/IRQ ownership, DMA mappings and shutdown ordering must be valid
    /// before enabling bus mastering or disabling a device with pending work.
    pub unsafe fn bus_master(&mut self, enabled: bool) -> Result<(), i32> {
        unsafe { status(nv_rs_pci_bus_master(self.raw.as_ptr(), enabled)) }
    }
    /// # Safety
    /// Caller has quiesced all hardware work and interrupts. Existing DMA leases
    /// may perform cleanup, but subsequent MMIO/new DMA operations must fail.
    pub unsafe fn mark_removed(&mut self) {
        unsafe { nv_rs_pci_mark_removed(self.raw.as_ptr()) }
    }
    pub fn lease_pointer(&self) -> *mut c_void {
        self.raw.as_ptr()
    }
}
pub(crate) const ESTALE: i32 = -116;

pub(crate) fn boot_dma_invalidated(expected: u64, current: u64, revoked: bool) -> bool {
    revoked || current != expected
}

pub(crate) unsafe fn boot_dma_invalidated_for(pci: *mut c_void, generation: u64) -> bool {
    unsafe {
        let revoked = nv_rs_pci_is_suspend_dma_revoked(pci);
        boot_dma_invalidated(generation, nv_rs_pci_suspend_dma_gen(pci), revoked)
    }
}

#[derive(Default)]
pub(crate) struct BootBusMaster(bool);

impl BootBusMaster {
    pub(crate) fn may_be_enabled(&self) -> bool {
        self.0
    }

    fn record_enable(&mut self, rc: i32) -> Result<(), i32> {
        self.0 |= rc == 0 || rc == -5;
        status(rc)
    }

    pub(crate) unsafe fn enable(&mut self, pci: *mut c_void) -> Result<(), i32> {
        self.record_enable(unsafe { nv_rs_pci_bus_master(pci, true) })
    }

    pub(crate) unsafe fn confirm_disabled_for_gen(&mut self, pci: *mut c_void, suspend_gen: u64) -> Result<(), i32> {
        if self.0 {
            status(unsafe { nv_rs_pci_bus_master_disable_for_gen(pci, suspend_gen) })?;
            self.0 = false;
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn boot_bus_master_tracks_an_enable_with_failed_readback() {
    let mut bus_master = BootBusMaster::default();
    assert_eq!(bus_master.record_enable(-13), Err(-13));
    assert!(!bus_master.may_be_enabled());
    assert_eq!(bus_master.record_enable(-5), Err(-5));
    assert!(bus_master.may_be_enabled());
}

impl Drop for LinuxPci {
    fn drop(&mut self) {
        unsafe { nv_rs_pci_put(self.raw.as_ptr()) }
    }
}
impl RegisterReader for LinuxPci {
    type Error = i32;
    fn read32(&mut self, offset: u32) -> Result<u32, i32> {
        self.read(u64::from(offset))
    }
}
impl RegisterIo for LinuxPci {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.read(u64::from(offset)).map_err(|_| NvStatus(0xffff))
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.write(u64::from(offset), value)
            .map_err(|_| NvStatus(0xffff))
    }
}
