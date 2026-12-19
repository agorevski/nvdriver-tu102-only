//! Linux PCI bus-master and suspend-DMA generation helpers used by the GA10x/TU102 boot path.
use core::ffi::c_void;
unsafe extern "C" {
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
}
fn status(value: i32) -> Result<(), i32> {
    if value == 0 {
        Ok(())
    } else {
        Err(value)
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
