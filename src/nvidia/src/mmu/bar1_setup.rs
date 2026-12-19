//! GV100 MMU v2 BAR1 constants, the `PDE0` dual-entry encoding, and the BAR1 window
//! the modeset and memory paths resolve against the runtime identity map.
use super::bar2_setup;

/// NV_PBUS_BAR1_BLOCK and the bind status.
pub const BAR1_BLOCK: u32 = 0x1704;
pub const BIND_STATUS: u32 = 0x1710;
/// NV_PFIFO_BAR1_BASE: the BAR1 address of the USERD region.
pub const BAR1_USERD_BASE: u32 = 0x2254;
/// The invalidate after entries changed (transcript line 167132).
pub const INVALIDATE_ENTRIES: u32 = 0x8000_00c5;
/// The peer mailbox reservation of _nv039280rm.
pub const MAILBOX_BYTES: u64 = 0x8_0000;

/// Encodes a GV100 MMU v2 `PDE0` dual entry `(lo, hi)` pointing to optional 64 KiB (`pieces`,
/// 256-byte aligned) and 4 KiB (`table`, 4 KiB aligned) page tables in `VID_MEM`.
#[inline]
pub const fn dual_entry_words(pieces: Option<u64>, table: Option<u64>) -> (u64, u64) {
    let low = match pieces {
        Some(address) => ((address >> 8) << 4) | 2,
        None => 0,
    };
    let high = match table {
        Some(address) => bar2_setup::directory_pointer(address),
        None => 0,
    };
    (low, high)
}

/// Result of inspecting a GPU's runtime BAR1 identity map before resolving the
/// physical BAR1 aperture exposed to `nvidia_rs_modeset` (`modeset_bar1_window`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeBar1Window {
    /// Verified runtime BAR1 identity window: VRAM `[0, bytes)` is mapped at
    /// `pci_bar1 + base`.
    Mapped { base: u64, bytes: u64 },
    /// Runtime manages the BAR1 page tables for this GPU (e.g. Volta GV100 / GSP-RM),
    /// but no identity window was established (failed map or not yet brought up).
    /// Must not fall back to the raw PCI BAR1 aperture.
    Unmapped,
    /// Legacy pre-Volta aperture with no runtime-managed BAR1 identity table:
    /// uses the raw PCI BAR1 base and size.
    LegacyAperture,
}

/// Resolves the physical `(bar1_phys_base, bar1_mapped_bytes)` window for the
/// modeset VRAM allocator and BAR1 query paths.
///
/// Keeps a failed or unestablished runtime identity map (`RuntimeBar1Window::Unmapped`)
/// distinct from a valid legacy aperture (`RuntimeBar1Window::LegacyAperture`) so
/// BAR1-mappable allocations and queries fail closed (`bar1_mapped == 0`) until a
/// runtime BAR1 window is verified.
pub const fn resolve_modeset_bar1_window(
    pci_bar1: u64,
    pci_bar1_size: u64,
    runtime: RuntimeBar1Window,
) -> (u64, u64) {
    match runtime {
        RuntimeBar1Window::Mapped { base, bytes } => {
            if pci_bar1 == 0 || bytes == 0 {
                return (pci_bar1, 0);
            }
            match pci_bar1.checked_add(base) {
                Some(phys) => (phys, bytes),
                None => (0, 0),
            }
        }
        RuntimeBar1Window::Unmapped => (pci_bar1, 0),
        RuntimeBar1Window::LegacyAperture => {
            if pci_bar1 == 0 {
                (0, 0)
            } else {
                (pci_bar1, pci_bar1_size)
            }
        }
    }
}

/// Validates a video-memory BAR1 mapping range `[offset, offset + length)` against a
/// runtime-managed BAR1 identity window (when `identity_bytes != 0`) and returns the
/// BAR1 aperture offset `identity_base + offset`.
///
/// When `identity_bytes == 0` (legacy pre-Volta or GSP-RM path that does not use the
/// Volta `bar1_identity_*` window), only overflow is checked so those paths preserve
/// their existing aperture and doorbell checks unchanged.
pub const fn bar1_identity_offset_checked(
    offset: u64,
    length: u64,
    identity_base: u64,
    identity_bytes: u64,
) -> Option<u64> {
    let Some(vram_end) = offset.checked_add(length) else {
        return None;
    };
    if identity_bytes != 0 && vram_end > identity_bytes {
        return None;
    }
    let Some(bar1_offset) = offset.checked_add(identity_base) else {
        return None;
    };
    if bar1_offset.checked_add(length).is_none() {
        return None;
    }
    Some(bar1_offset)
}

#[cfg(test)]
#[path = "bar1_setup_tests.rs"]
mod tests;
