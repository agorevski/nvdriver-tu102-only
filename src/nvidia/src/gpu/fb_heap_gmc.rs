//! The heap the 580 CPU-RM reports for a Turing GPU run by GSP-RM (Linux): `NV2080_CTRL_FB_INFO_INDEX_HEAP_SIZE`,
//! which CUDA reports as the device's total memory, is GSP-RM's usable heap less the CPU-RM reserved memory and the
//! CPU-RM reserved heap ([`turing_total_from_usable`]).
//!
//! [`reserved_heap`] holds the parts of `memmgrCalcReservedFbSpaceHal_GM107` that apply to a GSP client on Linux:
//! the circular buffer (1 MiB, fast), USERD (2 MiB, `memmgrGetUserdReservedFbSpace_GM107`), runlist entries
//! (4096 * 8 * 7 * 2, `_GM107`), small and big page PTEs for the whole usable FB (`!RMCFG_FEATURE_PLATFORM_GSP`;
//! 4 KiB pages, 64 KiB big pages: `kgmmuGetMaxBigPageSize_GM107` returns 128 KiB only with per-VA-space big pages,
//! which kern_gmmu.c `_kgmmuInitRegistryOverrides` leaves off without `RmDisableBigPagePerAddressSpace`, so it returns
//! `defaultBigPageSize`), the maximum context size (32 MiB with PMA plus 7 MiB for CeUtils, plus the chip's extra),
//! 1 MiB for UVM (`memmgrCalcReservedFbSpaceForUVM_GM107`), and the MMU fault buffers (0: both are in system memory
//! without confidential compute, `kgmmuFaultBufferGetAddressSpace`); no registry increase, no attribute buffer
//! (`memmgrGetGrHeapReservationSize_b2b553`), no fault method buffers (GSP-RM's). The sum is rounded up to 64 KiB.
//! It also takes the user register access map (`pGpu->userRegisterAccessMapSize`, [`TURING_ACCESS_MAP`]).
//! The formula is checked against stock's reservation table of an RTX 4090 [O], whose HAL is the same.
//!
//! [`cpu_rm_reserved`] is the CPU-RM reserved memory (`memmgrPreInitReservedMemory_GM107`, sized for a GSP client):
//! display instance memory (0x10000 with a KernelDisplay), the BAR1 and BAR2 instance blocks
//! (`GF100_BUS_INSTANCEBLOCK_SIZE` each) and the BAR2 page directories and tables (`memmgrReserveBar2BackingStore`)
//! for the CPU-visible BAR2 aperture alone (`kbusSetBarsApertureSize_GM107`: `BUS_BAR2_APERTURE_MB`, 32 MiB without
//! `RMBar2ApertureSizeMB`; a FWCLIENT has no CPU-invisible part, `kbusGetVaLimitForBar2_FWCLIENT`), rounded up to
//! 64 KiB by `memmgrInitReservedMemory_GM107`, which takes it off the top of the last usable region before
//! `memmgrCalcReservedFbSpace` runs (`memmgrStateInitLocked_IMPL`).

const MIB: u64 = 1 << 20;
const PAGE_64K: u64 = 0x1_0000;
/// `kgmmuGetMaxBigPageSize_GM107` -> `defaultBigPageSize` (AD10x, per-VA-space big pages off).
const BIG_PAGE: u64 = 0x1_0000;

const fn round_up(x: u64, a: u64) -> u64 {
    x.div_ceil(a) * a
}

/// `memmgrCalcReservedFbSpaceHal_GM107` for an AD10x GSP client on Linux: the CPU-RM reserved heap (fast + slow)
/// for `usable` bytes of non-reserved video memory and a user register access map of `access_map` bytes
/// (`pGpu->userRegisterAccessMapSize`, 0 when GSP-RM reports none), capped at half of `usable`.
pub const fn reserved_heap(usable: u64, access_map: u64, extra_context: u64) -> u64 {
    let fast = MIB; // circular buffer & fudge
    let small_pte = round_up(usable / 0x1000 * 8, 0x1000);
    let big_pte = round_up(usable / BIG_PAGE * 8, 0x1000);
    let userd = 2 * MIB;
    let runlist = 4096 * 8 * 7 * 2;
    let max_context = 32 * MIB + 7 * MIB + extra_context;
    let uvm = MIB;
    let fault_buffers = 0;
    // the access map is added last, before the capping (`kgraphicsDoesUcodeSupportPrivAccessMap`: true on every GSP
    // chip, g_kernel_graphics_nvoc.c)
    let slow =
        userd + runlist + small_pte + big_pte + max_context + uvm + fault_buffers + access_map;
    let (fast, slow) = if fast + slow > usable / 2 {
        // `*rsvdFastSize * fbUsableMemSize / 2 / (*rsvdFastSize + *rsvdSlowSize)`, left to right
        let f = fast.saturating_mul(usable) / 2 / (fast + slow);
        (f, usable / 2 - f)
    } else {
        (fast, slow)
    };
    // !bPreferSlowRegion: everything in the fast region, rounded to 64 KiB
    round_up(fast + slow, PAGE_64K)
}

/// `userRegisterAccessMapSize` on Turing (`kgraphicsDoesUcodeSupportPrivAccessMap` is true for TU102..TU117 in
/// g_kernel_graphics_nvoc.c; the map is the 512 KiB size `memmgrCalcReservedFbSpaceHal_GM107` calls "fairly large").
pub const TURING_ACCESS_MAP: u64 = 0x8_0000;

/// `memmgrCalcReservedFbSpaceHal_GM107` on the 580 GSP client (CPU-RM, Linux) for a Turing GPU:
/// `memmgrGetMaxContextSize_TU102` reserves 120 MiB for GR contexts on top of PMA 32 MiB + CeUtils 7 MiB
/// (there is no context-buffer pool on this client).
pub const fn reserved_heap_turing(usable: u64, access_map: u64) -> u64 {
    reserved_heap(usable, access_map, 120 * MIB)
}

/// The heap size the 580 CPU-RM reports for a Turing GPU whose GSP-RM region table gives `usable` bytes
/// `[heap_base, heap_limit]`: `memmgrInitReservedMemory_GM107` first takes the CPU-RM reserved memory off
/// `fbUsableMemSize` (the 64 KiB-aligned carve from the top of the last usable region, at most 64 KiB larger than
/// the reservation), then `memmgrCalcReservedFbSpace` books [`reserved_heap_turing`] on the region that holds it.
/// Returns 0 for a usable range too small for the CPU-RM reserved memory; `display` gives a KernelDisplay and its
/// 64 KiB display instance memory in that reservation.
pub const fn turing_total_from_usable(usable: u64, display: bool) -> u64 {
    let cpu = cpu_rm_reserved(display);
    if usable <= cpu {
        return 0;
    }
    // cpu_rm_reserved is 64 KiB rounded, so the top-of-region carve is exactly that many bytes
    let usable = usable - cpu;
    let reserve = reserved_heap_turing(usable, TURING_ACCESS_MAP);
    if usable >= reserve {
        usable - reserve
    } else {
        usable
    }
}

/// Caps the client heap extent `[client_base, client_last]` to `total` bytes when its extent is larger, keeping the
/// stock CPU-RM's heap size (what CUDA calls total memory and `NV2080_CTRL_CMD_FB_GET_INFO_V2` reports as
/// `HEAP_SIZE`): the stock reserved heap is unavailable to clients, so the kernel-side pool and the unused part of
/// the reservation sit outside the client range instead of enlarging it. Returns `client_last` unchanged when there
/// is no stock total (`0`) or the client extent is already within it.
pub const fn cap_client_extent(client_base: u64, client_last: u64, total: u64) -> u64 {
    if total == 0 || client_last < client_base {
        return client_last;
    }
    let extent = client_last - client_base + 1;
    if extent > total {
        client_base + total - 1
    } else {
        client_last
    }
}

/// `GF100_BUS_INSTANCEBLOCK_SIZE`
const INSTANCE_BLOCK: u64 = 0x1000;
/// `RM_PAGE_SIZE`
const RM_PAGE: u64 = 0x1000;
/// `BUS_BAR2_APERTURE_MB`: a GSP client's CPU-visible BAR2 VA range, the whole BAR2 VA range of a FWCLIENT
const BAR2_APERTURE: u64 = 32 * MIB;
/// `kbusGetSizeOfBar2PageDirs_GM107` walks the directory levels from the root down to PD0, each entry's VA span
/// (`mmuFmtEntryVirtAddrMask + 1`) and size: MMU format version 2 (`kgmmuFmtInitLevels_GP10X`: PD3 [48:47],
/// PD2 [46:38], PD1 [37:29], PD0 [28:21] with dual 16-byte PDEs).
const BAR2_DIRS_V2: [(u32, u64); 4] = [(47, 8), (38, 8), (29, 8), (21, 16)];
/// The 4 KiB page table level (`mmuFmtFindLevelWithPageShift(.., 12)`): [20:12], 8-byte PTEs.
const PT_SPAN_SHIFT: u32 = 21;
const PT_ENTRY: u64 = 8;

/// `_kbusGetSizeOfBar2PageDir_GM107` for the CPU-visible aperture `[0, BAR2_APERTURE - 1]`: the entries the range
/// needs (`NV_CEIL(vaLimit - vaBase, vaPerEntry)`, `vaLimit` inclusive), 4 KiB rounded.
const fn bar2_dir(span_shift: u32, entry: u64) -> u64 {
    round_up(
        (BAR2_APERTURE - 1).div_ceil(1 << span_shift) * entry,
        RM_PAGE,
    )
}

/// `kbusGetSizeOfBar2PageDirs_GM107` for a FWCLIENT (contiguous: no CPU-invisible part).
pub const fn bar2_page_dirs() -> u64 {
    let mut size = 0;
    let mut i = 0;
    while i < BAR2_DIRS_V2.len() {
        size += bar2_dir(BAR2_DIRS_V2[i].0, BAR2_DIRS_V2[i].1);
        i += 1;
    }
    size
}

/// `kbusGetSizeOfBar2PageTables_GM107` for a FWCLIENT: `vaLimit` is the aperture size; whole 4 KiB-page tables
/// (`mmuFmtLevelSize`) when it spans at least one, else only the entries it needs.
pub const fn bar2_page_tables() -> u64 {
    let span = 1u64 << PT_SPAN_SHIFT;
    let floor = BAR2_APERTURE / span;
    if floor == 0 {
        BAR2_APERTURE.div_ceil(RM_PAGE) * PT_ENTRY
    } else {
        BAR2_APERTURE.div_ceil(span) * ((span / RM_PAGE) * PT_ENTRY)
    }
}

/// The CPU-RM reserved memory of a GSP client (`memmgrPreInitReservedMemory_GM107` with BAR instance blocks and
/// BAR2 page tables in video memory, the defaults without `RMInstLoc` overrides), rounded up to 64 KiB as
/// `memmgrInitReservedMemory_GM107` does. `display`: the GPU has a KernelDisplay.
pub const fn cpu_rm_reserved(display: bool) -> u64 {
    let mut a = if display { 0x1_0000 } else { 0 };
    // BAR1, then BAR2 instance block
    a = round_up(a, INSTANCE_BLOCK) + INSTANCE_BLOCK;
    a = round_up(a, INSTANCE_BLOCK) + INSTANCE_BLOCK;
    // memmgrReserveBar2BackingStore: page directories, then page tables, each 4 KiB aligned
    a = round_up(a, RM_PAGE) + bar2_page_dirs();
    a = round_up(a, RM_PAGE) + bar2_page_tables();
    a = round_up(a, RM_PAGE);
    round_up(a, PAGE_64K)
}

#[cfg(test)]
#[path = "fb_heap_gmc_tests.rs"]
mod tests;
