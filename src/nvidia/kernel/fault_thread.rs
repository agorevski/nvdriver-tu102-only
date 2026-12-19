//! Actual ordinary-thread timeout owner for the selected RM flush pipeline.
use crate::thread_state::Entry;
use nv_rs_abi::NvStatus;
use nv_rs_core::{
    gpu::{thread_timeout::Services, timeout::GpuId},
    mmu::rm_tlb::FlushServices,
};
pub struct ThreadFlush<'a, 'r, S> {
    entry: &'a mut Entry<'r>,
    services: &'a mut S,
    gpu: GpuId,
    blocked_91e: bool,
}
impl<'a, 'r, S: Services> ThreadFlush<'a, 'r, S> {
    /// The caller reads blocked_91e from this actual GPU's owned runtime state
    /// under operation serialization. The Entry must be the acquiring task's
    /// live ordinary-process entry; its process/identity checks remain active.
    pub fn new(
        entry: &'a mut Entry<'r>,
        services: &'a mut S,
        gpu: GpuId,
        blocked_91e: bool,
    ) -> Self {
        Self {
            entry,
            services,
            gpu,
            blocked_91e,
        }
    }
}
impl<S: Services> FlushServices for ThreadFlush<'_, '_, S> {
    fn reset_current_thread_timeout(&mut self) -> Result<NvStatus, NvStatus> {
        self.entry.reset_timeout(self.services)
    }
    fn blocked_91e(&mut self, gpu: GpuId) -> Result<bool, NvStatus> {
        if gpu != self.gpu {
            return Err(NvStatus(0x40));
        }
        Ok(self.blocked_91e)
    }
}
