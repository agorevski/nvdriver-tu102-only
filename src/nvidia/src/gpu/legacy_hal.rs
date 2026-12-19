//! Actual selected OBJHAL metadata and 030179 BOOT/HAL binding, ported from REA of
//! `nv-kernel.o_binary` (580.178.04).

use core::num::NonZeroU64;
use nv_rs_abi::NvStatus;

include!("legacy_hal_data.rs");

pub trait Io {
    fn store_gpu(&mut self, offset: u16, width: u8, value: u64) -> Result<(), NvStatus>;
}

pub struct LegacyHal {
    base: NonZeroU64,
    index: u32,
    image: [u8; 0x50],
}

impl LegacyHal {
    /// Original 006656 root-form object; typed shared Rust registry owns parent
    /// links and lifetime instead of a fabricated native C++ parent.
    pub fn gv100(base: NonZeroU64) -> Result<Self, NvStatus> {
        Self::selected(base, 0x23)
    }
    /// Shared original006656 root metadata, with an actually registered HAL.
    pub fn selected(base: NonZeroU64, index: u32) -> Result<Self, NvStatus> {
        if !matches!(index, 0x20 | 0x23) {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        base.get().checked_add(0x50).ok_or(NvStatus(0x40))?;
        let mut object = Self {
            base,
            index,
            image: [0; 0x50],
        };
        for (offset, value) in [
            (0, 0x05ea39a0),
            (8, 0x05ea39b8),
            (0x10, base.get() + 8),
            (0x38, base.get() + 8),
            (0x40, base.get()),
            (0x48, SETUP_IDENTITY),
        ] {
            object.image[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        Ok(object)
    }

    pub fn logical_base(&self) -> NonZeroU64 {
        self.base
    }

    pub fn image(&self) -> &[u8; 0x50] {
        &self.image
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn setup_labels(&self) -> &'static [u64; 2] {
        &SETUP
    }

    pub fn interface_labels(&self) -> &'static [u64; 205] {
        &INTERFACES
    }

    /// Exact 030179 store/order with 034616/034617 selection. Only this actual
    /// registered HAL exists in the supplied selected owner; no other factory
    /// slot is invented. Missing match is executed original 56, not unavailable.
    pub fn bind_boot<B: Io>(
        &self,
        io: &mut B,
        boot0: u32,
        boot42: u32,
        soc_chip_id: u32,
    ) -> Result<NvStatus, NvStatus> {
        let key = if soc_chip_id == 0 { boot0 } else { soc_chip_id };
        io.store_gpu(0xde0, 32, u64::from(boot0))?;
        io.store_gpu(0xde4, 32, u64::from(boot42))?;
        let mut slots = [false; 113];
        slots[self.index as usize] = true;
        let Some(index) = crate::hardware::chip_dispatch(key, boot42, &slots) else {
            return Ok(NvStatus(0x56));
        };
        if index != self.index as usize {
            return Err(NvStatus(0x40));
        }
        io.store_gpu(0x9e8, 32, index as u64)?;
        io.store_gpu(0x1e68, 64, self.base.get())?;
        Ok(NvStatus::OK)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{vec, vec::Vec};
    include!("legacy_hal_original.rs");

    struct Backend {
        bytes: Vec<u8>,
        offsets: Vec<u16>,
    }

    impl Io for Backend {
        fn store_gpu(&mut self, offset: u16, width: u8, value: u64) -> Result<(), NvStatus> {
            self.offsets.push(offset);
            let start = usize::from(offset);
            let length = usize::from(width / 8);
            self.bytes[start..start + length].copy_from_slice(&value.to_le_bytes()[..length]);
            Ok(())
        }
    }

    #[test]
    fn actual_original_hal_object_initializer_and_boot_bindings_match() {
        let hal = LegacyHal::gv100(NonZeroU64::new(0x24070000).unwrap()).unwrap();
        assert_eq!(hal.image(), &ORIGINAL_HAL);
        assert_eq!(hal.interface_labels(), &ORIGINAL_INTERFACES);
        for &(boot0, boot42, soc, pattern, status, index, pointer) in ORIGINAL_BOOT_ROWS {
            let mut backend = Backend {
                bytes: vec![pattern; 0x6e70],
                offsets: Vec::new(),
            };
            assert_eq!(
                hal.bind_boot(&mut backend, boot0, boot42, soc),
                Ok(NvStatus(status))
            );
            assert_eq!(
                u32::from_le_bytes(backend.bytes[0xde0..0xde4].try_into().unwrap()),
                boot0
            );
            assert_eq!(
                u32::from_le_bytes(backend.bytes[0xde4..0xde8].try_into().unwrap()),
                boot42
            );
            assert_eq!(
                u32::from_le_bytes(backend.bytes[0x9e8..0x9ec].try_into().unwrap()),
                index
            );
            assert_eq!(
                u64::from_le_bytes(backend.bytes[0x1e68..0x1e70].try_into().unwrap()),
                pointer
            );
            assert_eq!(
                backend.offsets,
                if status == 0 {
                    vec![0xde0, 0xde4, 0x9e8, 0x1e68]
                } else {
                    vec![0xde0, 0xde4]
                }
            );
        }
    }
}
