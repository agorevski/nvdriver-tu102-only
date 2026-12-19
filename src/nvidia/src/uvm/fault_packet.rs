//! Exact 32-byte `NVC369_BUF_ENTRY` hardware MMU fault buffer packet decoder for
//! Volta, Turing, Ampere, Ada, Hopper, and Blackwell (`clc369.h`, `uvm_volta_fault_buffer.c`,
//! `uvm_hopper_fault_buffer.c`, `uvm_blackwell_fault_buffer.c` in NVIDIA 580.178.04).
use crate::gpu::chip_arch::ArchFamily;

/// Hardware fault buffer entry size (`NVC369_BUF_SIZE` = 32 bytes = 8 dwords).
pub const ENTRY_BYTES: usize = 32;

/// `NVC369_BUF_ENTRY_INST_APERTURE_*` (dword 0, bits 9:8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstAperture {
    Video,
    SystemCoherent,
    SystemNonCoherent,
    Unknown(u8),
}

/// `NV_PFAULT_ACCESS_TYPE_*` decoded to UVM access type (`uvm_volta_fault_buffer.c:105-152`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessType {
    Read,
    Write,
    AtomicStrong,
    AtomicWeak,
    Prefetch,
    Unknown(u8),
}

/// `NV_PFAULT_MMU_CLIENT_TYPE_*` (dword 7, bit 20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientType {
    Gpc,
    Hub,
}

/// Decoded 32-byte `NVC369_BUF_ENTRY` hardware MMU fault packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultPacket {
    pub inst_aperture: InstAperture,
    pub inst_ptr: u64,
    pub addr_phys_aperture: u8,
    pub fault_addr: u64,
    pub timestamp: u64,
    pub engine_id: u16,
    pub fault_type: u8,
    pub replayable: bool,
    pub client_id: u8,
    pub access_type: AccessType,
    pub is_virtual: bool,
    pub client_type: ClientType,
    pub gpc_id: u8,
    pub protected_mode: bool,
    pub replayable_en: bool,
    pub valid: bool,
}

impl FaultPacket {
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

    /// Decodes an 8-dword (32-byte) `NVC369_BUF_ENTRY` packet.
    pub const fn decode(words: &[u32; 8]) -> Self {
        let inst_ap_raw = ((words[0] >> 8) & 0x3) as u8;
        let inst_aperture = match inst_ap_raw {
            0 => InstAperture::Video,
            2 => InstAperture::SystemCoherent,
            3 => InstAperture::SystemNonCoherent,
            other => InstAperture::Unknown(other),
        };
        let inst_ptr = ((words[1] as u64) << 32) | ((words[0] & !0xfff) as u64);
        let addr_phys_aperture = (words[2] & 0x3) as u8;
        let fault_addr = ((words[3] as u64) << 32) | ((words[2] & !0xfff) as u64);
        let timestamp = ((words[5] as u64) << 32) | (words[4] as u64);
        let engine_id = (words[6] & 0x1ff) as u16;
        let w7 = words[7];
        let fault_type = (w7 & 0x1f) as u8;
        let replayable = ((w7 >> 7) & 1) != 0;
        let client_id = ((w7 >> 8) & 0x7f) as u8;
        let raw_access = ((w7 >> 16) & 0xf) as u8;
        let (access_type, is_virtual) = match raw_access {
            0x0 => (AccessType::Read, true),
            0x1 => (AccessType::Write, true),
            0x2 => (AccessType::AtomicStrong, true),
            0x3 => (AccessType::Prefetch, true),
            0x4 => (AccessType::AtomicWeak, true),
            0x8 => (AccessType::Read, false),
            0x9 => (AccessType::Write, false),
            0xa => (AccessType::AtomicStrong, false),
            0xb => (AccessType::Prefetch, false),
            other => (AccessType::Unknown(other), false),
        };
        let client_type = if ((w7 >> 20) & 1) != 0 {
            ClientType::Hub
        } else {
            ClientType::Gpc
        };
        let gpc_id = ((w7 >> 24) & 0x1f) as u8;
        let protected_mode = ((w7 >> 29) & 1) != 0;
        let replayable_en = ((w7 >> 30) & 1) != 0;
        let valid = (w7 >> 31) != 0;

        Self {
            inst_aperture,
            inst_ptr,
            addr_phys_aperture,
            fault_addr,
            timestamp,
            engine_id,
            fault_type,
            replayable,
            client_id,
            access_type,
            is_virtual,
            client_type,
            gpc_id,
            protected_mode,
            replayable_en,
            valid,
        }
    }

    /// Computes the graphics subcontext `ve_id` for `family` from a raw `mmu_engine_id`
    /// (`uvm_hal_*_fault_buffer_get_ve_id`): Turing (`tu102/dev_fault.h`, `uvm_hal.c`)
    /// `NV_PFAULT_MMU_ENG_ID_GRAPHICS = 64 (0x40)`.
    pub const fn graphics_ve_id_from_engine(engine_id: u16, family: ArchFamily) -> Option<u8> {
        let base: u16 = match family {
            ArchFamily::Turing => 64,
        };
        if engine_id >= base && (engine_id - base) < 64 {
            Some((engine_id - base) as u8)
        } else {
            None
        }
    }

    /// Computes the graphics subcontext `ve_id` for `family` (`uvm_hal_*_fault_buffer_get_ve_id`).
    ///
    /// Only GPC clients (`ClientType::Gpc`) can generate graphics subcontext faults; HUB clients
    /// (including Blackwell `HUB_HOST`/`HUB_ESC*`, which may carry `engine_id >= 384`) return `None`.
    pub const fn graphics_ve_id(&self, family: ArchFamily) -> Option<u8> {
        if !matches!(self.client_type, ClientType::Gpc) {
            return None;
        }
        Self::graphics_ve_id_from_engine(self.engine_id, family)
    }
}
