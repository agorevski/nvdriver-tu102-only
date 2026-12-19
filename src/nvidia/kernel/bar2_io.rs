//! BAR2 word access through the PCI adapter. A failed adapter access is `NvStatus(0xffff)`.

use core::ffi::c_void;
use nv_rs_abi::NvStatus;

unsafe extern "C" {
    fn nv_rs_pci_bar2_read32(pci: *mut c_void, offset: u64, value: *mut u32) -> i32;
    fn nv_rs_pci_bar2_write32(pci: *mut c_void, offset: u64, value: u32) -> i32;
}

/// One 32-bit read at `offset` in BAR2.
pub(crate) fn read32(pci: *mut c_void, offset: u32) -> Result<u32, NvStatus> {
    let mut value = 0;
    match unsafe { nv_rs_pci_bar2_read32(pci, u64::from(offset), &mut value) } {
        0 => Ok(value),
        _ => Err(NvStatus(0xffff)),
    }
}

/// One 32-bit write at `offset` in BAR2.
pub(crate) fn write32(pci: *mut c_void, offset: u32, value: u32) -> Result<(), NvStatus> {
    match unsafe { nv_rs_pci_bar2_write32(pci, u64::from(offset), value) } {
        0 => Ok(()),
        _ => Err(NvStatus(0xffff)),
    }
}
