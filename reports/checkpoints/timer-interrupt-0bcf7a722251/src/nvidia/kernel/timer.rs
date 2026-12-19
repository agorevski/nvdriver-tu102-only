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
    /// The kind comes from this same locked timer's actual +248 policy.
    pub fn callback_interrupt_pending(
        &mut self,
        kind: nv_rs_core::gpu::timer::interrupt::Kind,
    ) -> Result<bool, NvStatus> {
        nv_rs_core::gpu::timer::interrupt::pending(self, kind)
    }
    /// Restore only the selected enable bit and actual timer+251d marker.
    /// Scheduling and the rest of StateLoad remain separate required work.
    pub fn enable_callback_interrupt(
        &mut self,
        state: &mut nv_rs_core::gpu::timer::interrupt::State,
        kind: nv_rs_core::gpu::timer::interrupt::Kind,
    ) -> Result<nv_rs_core::gpu::bringup::ExecutedStatus, NvStatus> {
        nv_rs_core::gpu::timer::interrupt::enable(self, state, kind)
    }
    /// # Safety
    /// Same actual selected GV100 physical PF, initialized access routing and
    /// policy locks as GpuLease::lock_register_io. Boot identity does not prove
    /// PF/runtime eligibility. The original register interfaces for all used
    /// offsets must resolve to this PCI BAR; an actual display-owned or
    /// multi-GPU register route requires its own retained provider. Keep this
    /// guard on its acquisition task.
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
