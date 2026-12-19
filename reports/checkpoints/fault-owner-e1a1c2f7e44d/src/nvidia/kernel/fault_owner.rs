//! Same-GPU/module-retained selected GV100 fault-buffer factory.
//! Preparation is real DMA allocation, not fault-producer or IRQ activation.
use crate::{
    dma::LinuxDma,
    fault_ring::{self, FaultRegisters, LinuxFaultRing},
    gpu::GpuLease,
};
use core::{ffi::c_void, mem::ManuallyDrop};
use nv_rs_abi::NvStatus;
use nv_rs_core::mmu::fault_ring::{Backing, Packet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Gpu(i32),
    ForeignDevice,
    Unsupported,
    Backing(fault_ring::Error),
    State,
}
/// Pins the GPU storage, PCI cleanup dependency and module before constructing
/// DMA state. No Drop frees backing or releases this lease: explicit close must
/// succeed first. Losing an unclosed owner deliberately retains all resources.
pub struct FaultOwner<R> {
    gpu: Option<ManuallyDrop<GpuLease>>,
    backing: Option<LinuxFaultRing<R>>,
}
impl<R> FaultOwner<R> {
    /// # Safety
    /// `pci` is the same live driver-owned PCI lease as `gpu`, and caller holds
    /// the real process-context GPU operation/removal/configuration serialization.
    /// This module is executing in a context allowing final GpuLease release.
    /// `gpu` transfers ownership (use try_clone if the caller needs its lease).
    /// No original-driver-owned device is admitted. DMA-mask negotiation must
    /// agree with all existing DMA contexts on this PCI lease.
    /// Every error returns the owner, including the original GPU/module lease;
    /// call close_unpublished to release it after partial DMA cleanup succeeds.
    #[allow(clippy::result_large_err)] // no allocator; retain partial DMA + lease
    pub unsafe fn prepare(
        gpu: GpuLease,
        pci: *mut c_void,
        bits: u32,
        entries: u32,
    ) -> Result<Self, (Error, Self)> {
        let mut owner = Self {
            gpu: Some(ManuallyDrop::new(gpu)),
            backing: None,
        };
        match owner.prepare_backing(pci, bits, entries) {
            Ok(()) => Ok(owner),
            Err(error) => Err((error, owner)),
        }
    }
    unsafe fn prepare_backing(
        &mut self,
        pci: *mut c_void,
        bits: u32,
        entries: u32,
    ) -> Result<(), Error> {
        let gpu = self.gpu.as_ref().ok_or(Error::State)?;
        // Pointer identity is checked before the C bridge can dereference pci.
        if !gpu.matches_pci(pci) {
            return Err(Error::ForeignDevice);
        }
        if gpu.identity().map_err(Error::Gpu)? != (0x14, 0) {
            return Err(Error::Unsupported);
        }
        let backend = LinuxDma::from_owned_pci(pci, bits)
            .map_err(|e| Error::Backing(fault_ring::Error::Dma(e)))?;
        match LinuxFaultRing::prepare(backend, entries) {
            Ok(backing) => {
                self.backing = Some(backing);
            }
            Err((error, backing)) => {
                self.backing = Some(backing);
                return Err(Error::Backing(error));
            }
        }
        // If removal began during allocation, expose no successful prepared owner.
        // The complete backing/lease stays in the returned failure for cleanup.
        self.available()?;
        Ok(())
    }
    fn available(&self) -> Result<(), Error> {
        self.gpu
            .as_ref()
            .ok_or(Error::State)?
            .identity()
            .map_err(Error::Gpu)?;
        Ok(())
    }
    pub fn dma_address(&self) -> Result<u64, Error> {
        self.available()?;
        self.backing
            .as_ref()
            .ok_or(Error::State)?
            .dma_address()
            .map_err(Error::Backing)
    }
    /// # Safety
    /// All LinuxFaultRing::activate hardware/protocol/IRQ/serialization conditions
    /// apply. The supplied register authority belongs to this exact GPU. This
    /// wrapper's GPU lease does not replace the operation lock, register ownership
    /// or interrupt-source lifetime. Activation cannot race removal.
    pub unsafe fn activate(&mut self, registers: R) -> Result<(), (Error, R)> {
        if let Err(error) = self.available() {
            return Err((error, registers));
        }
        let Some(backing) = self.backing.as_mut() else {
            return Err((Error::State, registers));
        };
        backing
            .activate(registers)
            .map_err(|(e, r)| (Error::Backing(e), r))
    }
    /// Only for an owner whose backing has never been activated. No live GPU or
    /// IRQ quiescence is inferred. A partial failure keeps GPU/module lease held.
    pub fn close_unpublished(&mut self) -> Result<(), Error> {
        if self.gpu.is_none() {
            return Err(Error::State);
        }
        if let Some(backing) = self.backing.as_mut() {
            backing.close_unpublished().map_err(Error::Backing)?;
        }
        self.backing = None;
        self.release_gpu();
        Ok(())
    }
    /// # Safety
    /// Prove producer disable, removal of hardware references and completion of
    /// all DMA writes, plus IRQ/thread/deferred synchronization as required by
    /// LinuxFaultRing::close_after_quiescence. Removal flags do not prove this.
    /// Caller retains copied/failed packets from Ring::into_retained_parts.
    /// Final lease release executes in a live module context. Failed cleanup
    /// retains backing/register owner/GPU lease and may be explicitly retried.
    pub unsafe fn close_after_quiescence(&mut self) -> Result<Option<R>, Error> {
        if self.gpu.is_none() {
            return Err(Error::State);
        }
        let registers = match self.backing.as_mut() {
            Some(backing) => backing.close_after_quiescence().map_err(Error::Backing)?,
            None => None,
        };
        self.backing = None;
        self.release_gpu();
        Ok(registers)
    }
    fn release_gpu(&mut self) {
        if let Some(gpu) = self.gpu.take() {
            drop(ManuallyDrop::into_inner(gpu));
        }
    }
    fn live_backing(&mut self) -> Result<&mut LinuxFaultRing<R>, NvStatus> {
        self.available().map_err(|_| NvStatus(0x40))?;
        self.backing.as_mut().ok_or(NvStatus(0x40))
    }
}
impl<R: FaultRegisters> Backing for FaultOwner<R> {
    fn entries(&self) -> u32 {
        self.backing.as_ref().map_or(0, Backing::entries)
    }
    fn clear_nonreplayable_interrupt(&mut self) -> Result<(), NvStatus> {
        self.live_backing()?.clear_nonreplayable_interrupt()
    }
    fn header(&mut self, index: u32) -> Result<u32, NvStatus> {
        self.live_backing()?.header(index)
    }
    fn acquire_payload(&mut self) -> Result<(), NvStatus> {
        self.live_backing()?.acquire_payload()
    }
    fn packet(&mut self, index: u32) -> Result<Packet, NvStatus> {
        self.live_backing()?.packet(index)
    }
    fn clear_packet(&mut self, index: u32) -> Result<(), NvStatus> {
        self.live_backing()?.clear_packet(index)
    }
    fn release_writes(&mut self) -> Result<(), NvStatus> {
        self.live_backing()?.release_writes()
    }
    fn publish_get(&mut self, index: u32) -> Result<(), NvStatus> {
        self.live_backing()?.publish_get(index)
    }
}
