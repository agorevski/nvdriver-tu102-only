//! Actual locked Linux MMIO and OS wall-clock provider for selected timer init.
//! No initialized timer object or readiness is fabricated by this adapter.
use super::{
    clock::LinuxClock,
    gpu::{GpuLease, LockedGpuRegisters},
};
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::{
    registers::RegisterIo,
    timer::init::{self, Diagnostic, SystemTime},
    RuntimeVariant,
};
pub trait Diagnostics {
    fn timer_control_diagnostic(&mut self, event: Diagnostic) -> Result<(), NvStatus>;
}
pub struct InitBackend<D: Diagnostics> {
    clock: LinuxClock,
    diagnostics: D,
    // Last field: diagnostic destruction must finish before the final GPU/
    // module pin is released. Diagnostics execute/drop under this same lock
    // and must not recursively acquire it.
    registers: LockedGpuRegisters,
}
impl<D: Diagnostics> InitBackend<D> {
    /// # Safety
    /// Same actual selected GV100 physical PF, initialized access routing and
    /// policy locks as GpuLease::lock_register_io. Boot identity does not prove
    /// PF/runtime eligibility. Keep this guard on its acquisition task.
    pub unsafe fn acquire(
        gpu: &GpuLease,
        runtime: RuntimeVariant,
        diagnostics: D,
    ) -> Result<Self, i32> {
        if runtime != RuntimeVariant::PfMonolithic || gpu.identity()? != (0x14, 0) {
            return Err(-95);
        }
        Ok(Self {
            registers: gpu.lock_register_io()?,
            clock: LinuxClock,
            diagnostics,
        })
    }
}
impl<D: Diagnostics> RegisterIo for InitBackend<D> {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.registers.read32(offset)
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.registers.write32(offset, value)
    }
}
impl<D: Diagnostics> init::Io for InitBackend<D> {
    fn system_time(&mut self) -> Result<SystemTime, NvStatus> {
        Ok(self.clock.system_time())
    }
    fn diagnostic(&mut self, event: Diagnostic) -> Result<(), NvStatus> {
        self.diagnostics.timer_control_diagnostic(event)
    }
}
