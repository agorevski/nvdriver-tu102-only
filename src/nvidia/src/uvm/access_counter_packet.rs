//! Exact 32-byte `NVC365_NOTIFY_BUF_ENTRY` hardware Access Counter Notification Buffer packet
//! decoder for Volta, Turing, Ampere, Ada, Hopper, and Blackwell (`clc365.h` in NVIDIA 580.178.04).
use super::fault_packet::FaultPacket;
use crate::gpu::chip_arch::ArchFamily;

/// Hardware access counter notification entry size (`NVC365_NOTIFY_BUF_SIZE` = 32 bytes = 8 dwords).
pub const ENTRY_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterType {
    Cpu,
    Gpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddressType {
    Gva,
    Gpa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aperture {
    Video,
    Peer,
    SystemCoherent,
    SystemNonCoherent,
}

/// Decoded 32-byte `NVC365_NOTIFY_BUF_ENTRY` hardware access counter notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessCounterPacket {
    pub counter_type: CounterType,
    pub address_type: AddressType,
    pub bank: u8,
    pub aperture: Aperture,
    pub inst_aperture: u8,
    pub inst_ptr: u64,
    pub address: u64,
    pub sub_granularity: u32,
    pub notify_tag: u32,
    pub counter_value: u16,
    pub peer_id: u8,
    pub mmu_engine_id: u16,
    pub valid: bool,
}

impl AccessCounterPacket {
    /// Returns true if the hardware VALID bit (dword 7, bit 31) is set.
    #[inline]
    pub const fn is_valid_raw(words: &[u32; 8]) -> bool {
        (words[7] >> 31) != 0
    }

    /// Clears the hardware VALID bit (dword 7, bit 31) after consuming the entry.
    #[inline]
    pub fn clear_valid_raw(words: &mut [u32; 8]) {
        words[7] &= !(1u32 << 31);
    }

    /// Decodes an 8-dword (32-byte) `NVC365_NOTIFY_BUF_ENTRY` packet.
    pub const fn decode(words: &[u32; 8]) -> Self {
        let w0 = words[0];
        let counter_type = if (w0 & 1) != 0 {
            CounterType::Gpu
        } else {
            CounterType::Cpu
        };
        let address_type = if ((w0 >> 1) & 1) != 0 {
            AddressType::Gpa
        } else {
            AddressType::Gva
        };
        let bank = ((w0 >> 2) & 0xf) as u8;
        let aperture = match (w0 >> 8) & 0x3 {
            0 => Aperture::Video,
            1 => Aperture::Peer,
            2 => Aperture::SystemCoherent,
            _ => Aperture::SystemNonCoherent,
        };
        let inst_aperture = ((w0 >> 10) & 0x3) as u8;
        let inst_ptr = ((words[1] as u64) << 32) | ((w0 & !0xfff) as u64);
        let address = ((words[3] as u64) << 32) | (words[2] as u64);
        let sub_granularity = words[4];
        let notify_tag = words[5] & 0x000f_ffff;
        let counter_value = (words[6] & 0xffff) as u16;
        let w7 = words[7];
        let peer_id = (w7 & 0x7) as u8;
        let mmu_engine_id = ((w7 >> 20) & 0x1ff) as u16;
        let valid = (w7 >> 31) != 0;

        Self {
            counter_type,
            address_type,
            bank,
            aperture,
            inst_aperture,
            inst_ptr,
            address,
            sub_granularity,
            notify_tag,
            counter_value,
            peer_id,
            mmu_engine_id,
            valid,
        }
    }

    /// Computes the graphics subcontext `ve_id` for `family` from `mmu_engine_id`, matching
    /// `uvm_hal_turing_access_counter_buffer_parse_entry` (`uvm_turing_access_counter_buffer.c:191-196`).
    #[inline]
    pub const fn graphics_ve_id(&self, family: ArchFamily) -> Option<u8> {
        FaultPacket::graphics_ve_id_from_engine(self.mmu_engine_id, family)
    }
}
