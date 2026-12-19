//! GSP-RM WPR2 metadata (`GspFwWprMeta`) and LIBOS memory region boot arguments
//! (`LibosMemoryRegionInitArgument`) for Turing (TU10x).
//!
//! Layout and top-down WPR2 address math are verified directly against
//! `nv-kernel.o_binary` (580.178.04): `_nv041392rm` = `kgspPopulateWprMeta_TU102`
//! (`arch/turing/kernel_gsp_tu102.c`).

use nv_rs_abi::NvStatus;

pub const GSP_FW_WPR_META_MAGIC: u64 = 0xdc3a_ae21_371a_60b3;
pub const GSP_FW_WPR_META_REVISION: u64 = 1;
pub const GSP_FW_WPR_META_VERIFIED: u64 = 0xa0a0_a0a0_a0a0_a0a0;

pub const GSP_FW_WPR_META_FLAG_BOOST_CLOCKS: u8 = 1 << 0;
pub const GSP_FW_WPR_META_FLAG_SRIOV_ENABLED: u8 = 1 << 2;

/// Default VGA workspace reservation (1 MiB) when display is absent or unmapped (`_nv041392rm`).
pub const DEFAULT_VGA_WORKSPACE_SIZE: u64 = 0x10_0000;
/// Fixed 1 MiB WPR2 metadata / alignment guard below `gsp_fw_heap_offset` (`_nv041392rm`).
pub const WPR2_META_GUARD_SIZE: u64 = 0x10_0000;

/// 256-byte `GspFwWprMeta` handoff structure shared between CPU-RM, Booter/FSP, and GSP-RM.
///
/// Field offsets match `puVar1[0..32]` in `_nv041392rm` and `_nv041391rm`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GspFwWprMeta {
    pub magic: u64,                         // +0x00
    pub revision: u64,                      // +0x08
    pub sysmem_addr_of_radix3_elf: u64,     // +0x10
    pub size_of_radix3_elf: u64,            // +0x18
    pub sysmem_addr_of_bootloader: u64,     // +0x20
    pub size_of_bootloader: u64,            // +0x28
    pub bootloader_code_offset: u64,        // +0x30
    pub bootloader_data_offset: u64,        // +0x38
    pub bootloader_manifest_offset: u64,    // +0x40
    pub sysmem_addr_of_signature: u64,      // +0x48
    pub size_of_signature: u64,             // +0x50
    pub gsp_fw_rsvd_start: u64,             // +0x58
    pub non_wpr_heap_offset: u64,           // +0x60
    pub non_wpr_heap_size: u64,             // +0x68
    pub gsp_fw_wpr_start: u64,              // +0x70
    pub gsp_fw_heap_offset: u64,            // +0x78
    pub gsp_fw_heap_size: u64,              // +0x80
    pub gsp_fw_offset: u64,                 // +0x88
    pub boot_bin_offset: u64,               // +0x90
    pub frts_offset: u64,                   // +0x98
    pub frts_size: u64,                     // +0xa0
    pub gsp_fw_wpr_end: u64,                // +0xa8
    pub fb_size: u64,                       // +0xb0
    pub vga_workspace_offset: u64,          // +0xb8
    pub vga_workspace_size: u64,            // +0xc0
    pub boot_count: u64,                    // +0xc8
    pub partition_rpc_padding: [u32; 4],    // +0xd0
    pub sysmem_addr_of_crash_report: u64,   // +0xe0
    pub size_of_crash_report: u32,          // +0xe8
    pub ls_ucode_version: u32,              // +0xec
    pub gsp_fw_heap_vf_partition_count: u8, // +0xf0
    pub flags: u8,                          // +0xf1
    pub paging_config: u16,                 // +0xf2 pagingConfig
    pub pmu_reserved_size: u32,             // +0xf4
    pub verified: u64,                      // +0xf8
}

const _: () = assert!(core::mem::size_of::<GspFwWprMeta>() == 256);

impl GspFwWprMeta {
    pub const fn zeroed() -> Self {
        Self {
            magic: 0,
            revision: 0,
            sysmem_addr_of_radix3_elf: 0,
            size_of_radix3_elf: 0,
            sysmem_addr_of_bootloader: 0,
            size_of_bootloader: 0,
            bootloader_code_offset: 0,
            bootloader_data_offset: 0,
            bootloader_manifest_offset: 0,
            sysmem_addr_of_signature: 0,
            size_of_signature: 0,
            gsp_fw_rsvd_start: 0,
            non_wpr_heap_offset: 0,
            non_wpr_heap_size: 0,
            gsp_fw_wpr_start: 0,
            gsp_fw_heap_offset: 0,
            gsp_fw_heap_size: 0,
            gsp_fw_offset: 0,
            boot_bin_offset: 0,
            frts_offset: 0,
            frts_size: 0,
            gsp_fw_wpr_end: 0,
            fb_size: 0,
            vga_workspace_offset: 0,
            vga_workspace_size: 0,
            boot_count: 0,
            partition_rpc_padding: [0; 4],
            sysmem_addr_of_crash_report: 0,
            size_of_crash_report: 0,
            ls_ucode_version: 0,
            gsp_fw_heap_vf_partition_count: 0,
            flags: 0,
            paging_config: 0,
            pmu_reserved_size: 0,
            verified: 0,
        }
    }

    pub const fn is_verified(&self) -> bool {
        self.magic == GSP_FW_WPR_META_MAGIC
            && self.revision == GSP_FW_WPR_META_REVISION
            && self.verified == GSP_FW_WPR_META_VERIFIED
    }

    /// Serializes this 256-byte `GspFwWprMeta` in little-endian wire layout into `out`.
    pub fn write_le_bytes(&self, out: &mut [u8]) -> Option<usize> {
        if out.len() < 256 {
            return None;
        }
        let put64 = |buf: &mut [u8], off: usize, v: u64| {
            buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
        };
        let put32 = |buf: &mut [u8], off: usize, v: u32| {
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        };
        put64(out, 0x00, self.magic);
        put64(out, 0x08, self.revision);
        put64(out, 0x10, self.sysmem_addr_of_radix3_elf);
        put64(out, 0x18, self.size_of_radix3_elf);
        put64(out, 0x20, self.sysmem_addr_of_bootloader);
        put64(out, 0x28, self.size_of_bootloader);
        put64(out, 0x30, self.bootloader_code_offset);
        put64(out, 0x38, self.bootloader_data_offset);
        put64(out, 0x40, self.bootloader_manifest_offset);
        put64(out, 0x48, self.sysmem_addr_of_signature);
        put64(out, 0x50, self.size_of_signature);
        put64(out, 0x58, self.gsp_fw_rsvd_start);
        put64(out, 0x60, self.non_wpr_heap_offset);
        put64(out, 0x68, self.non_wpr_heap_size);
        put64(out, 0x70, self.gsp_fw_wpr_start);
        put64(out, 0x78, self.gsp_fw_heap_offset);
        put64(out, 0x80, self.gsp_fw_heap_size);
        put64(out, 0x88, self.gsp_fw_offset);
        put64(out, 0x90, self.boot_bin_offset);
        put64(out, 0x98, self.frts_offset);
        put64(out, 0xa0, self.frts_size);
        put64(out, 0xa8, self.gsp_fw_wpr_end);
        put64(out, 0xb0, self.fb_size);
        put64(out, 0xb8, self.vga_workspace_offset);
        put64(out, 0xc0, self.vga_workspace_size);
        put64(out, 0xc8, self.boot_count);
        put32(out, 0xd0, self.partition_rpc_padding[0]);
        put32(out, 0xd4, self.partition_rpc_padding[1]);
        put32(out, 0xd8, self.partition_rpc_padding[2]);
        put32(out, 0xdc, self.partition_rpc_padding[3]);
        put64(out, 0xe0, self.sysmem_addr_of_crash_report);
        put32(out, 0xe8, self.size_of_crash_report);
        put32(out, 0xec, self.ls_ucode_version);
        out[0xf0] = self.gsp_fw_heap_vf_partition_count;
        out[0xf1] = self.flags;
        out[0xf2..0xf4].copy_from_slice(&self.paging_config.to_le_bytes());
        put32(out, 0xf4, self.pmu_reserved_size);
        put64(out, 0xf8, self.verified);
        Some(256)
    }
}

/// Exact GSP-RM WPR heap size calculation matching `_nv041332rm` (`kgspCalculateWprHeapSize`).
///
/// When `override_mb != 0`, clamps `override_mb` into `[min_mb, min(max_mb, cap_mb)]` and returns
/// bytes (`<< 20`). Otherwise computes:
/// `fb_scale = (((fb_size + 0x3fff_ffff) >> 30) * 0x18000 + 0xf_ffff) & !0xf_ffff`,
/// adds `0x600_0000 + extra_bytes + vgpu_extra_bytes`, and clamps to `[min_mb << 20, cap_mb << 20]`.
pub const fn calculate_wpr_heap_size(
    fb_size: u64,
    override_mb: u32,
    min_mb: u32,
    max_mb: u32,
    cap_mb: u32,
    extra_bytes: u32,
    vgpu_extra_bytes: u32,
) -> u64 {
    if override_mb != 0 {
        let upper = if (max_mb as u64) < (cap_mb as u64) {
            max_mb
        } else {
            cap_mb
        };
        let clamped = if override_mb > upper {
            upper
        } else if override_mb < min_mb {
            min_mb
        } else {
            override_mb
        };
        return (clamped as u64) << 20;
    }
    let gb_ceil = (fb_size.wrapping_add(0x3fff_ffff) >> 30) as u32;
    let fb_scale = (gb_ceil.wrapping_mul(0x1_8000).wrapping_add(0xf_ffff)) & 0xfff0_0000;
    let raw = (fb_scale
        .wrapping_add(0x0600_0000)
        .wrapping_add(extra_bytes)
        .wrapping_add(vgpu_extra_bytes)) as u64;
    let min_bytes = (min_mb as u64) << 20;
    let mut size = if raw <= min_bytes { min_bytes } else { raw };
    let cap_bytes = (cap_mb as u64) * 0x10_0000;
    if cap_bytes <= size {
        size = cap_bytes;
    }
    size
}

/// Exact GSP-RM WPR2 carveout size calculation matching `_nv041361rm` (`kgspGetWprEndMargin`).
///
/// Returns `(carveout_bytes, carveout_flag_set)` where `carveout_flag_set` corresponds to bit 1
/// (`0x02`) of `GspFwWprMeta.flags` (`+0xf1`).
pub const fn calculate_wpr_carveout_size(
    cfg_word: u32,
    multiplier: u32,
    wpr_component_sum: u64,
) -> (u64, bool) {
    let override_mb = (cfg_word & 0x7fff_ffff) as u64;
    let forced = (cfg_word as i32) < 0;
    if override_mb != 0 {
        if !forced && multiplier == 0 {
            return (0, false);
        }
        return (override_mb << 20, true);
    }
    if multiplier == 0 && !forced {
        return (0, false);
    }
    let total = if multiplier != 0 {
        wpr_component_sum.wrapping_mul(multiplier as u64)
    } else {
        wpr_component_sum
    };
    (total, true)
}

/// 3-level Radix3 page-table geometry matching `_nv041234rm` (`kgspCreateRadix3` `[A]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GspRadix3Layout {
    pub num_pages: u64,
    pub lvl0_pages: u64,
    pub lvl1_pages: u64,
    pub lvl2_pages: u64,
    pub pt_bytes: u64,
}

impl GspRadix3Layout {
    /// Computes the exact 3-level Radix3 page-table counts and byte size from `_nv041234rm`.
    /// Returns `None` if `size_bytes == 0` or `lvl0_pages != 1` (`NV_ERR_INVALID_LIMIT = 0x5b`).
    pub const fn compute(size_bytes: u64) -> Option<Self> {
        if size_bytes == 0 {
            return None;
        }
        let num_pages = match size_bytes.checked_add(0xfff) {
            Some(n) => n >> 12,
            None => return None,
        };
        let last = num_pages - 1;
        let lvl0_pages = (last >> 27) + 1;
        if lvl0_pages != 1 {
            return None;
        }
        let lvl1_pages = (last >> 18) + 1;
        let lvl2_pages = (last >> 9) + 1;
        let pt_bytes = (lvl0_pages + lvl1_pages + lvl2_pages) * 0x1000;
        Some(Self {
            num_pages,
            lvl0_pages,
            lvl1_pages,
            lvl2_pages,
            pt_bytes,
        })
    }

    /// Offset of the level-1 page directory inside the radix3 buffer (`radix3[1].offset`).
    pub const fn lvl1_offset(&self) -> u64 {
        self.lvl0_pages * 0x1000
    }

    /// Offset of the level-2 page directory (`radix3[2].offset`).
    pub const fn lvl2_offset(&self) -> u64 {
        (self.lvl0_pages + self.lvl1_pages) * 0x1000
    }

    /// Offset of the first data page (`radix3[3].offset`), equal to `pt_bytes`.
    pub const fn data_offset(&self) -> u64 {
        self.pt_bytes
    }

    /// Total sysmem this layout needs: page tables plus the firmware data pages.
    pub const fn total_bytes(&self) -> u64 {
        self.pt_bytes + self.num_pages * 0x1000
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibosMemoryRegionKind {
    None = 0,
    Contiguous = 1,
    Radix3 = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibosMemoryRegionLoc {
    None = 0,
    Sysmem = 1,
    Fb = 2,
}

/// 32-byte `LibosMemoryRegionInitArgument` passed to GSP LIBOS at boot.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibosMemoryRegionInitArgument {
    pub id8: u64,
    pub pa: u64,
    pub size: u64,
    pub kind: u8,
    pub loc: u8,
    pub reserved: [u8; 6],
}

const _: () = assert!(core::mem::size_of::<LibosMemoryRegionInitArgument>() == 32);

/// Encodes a NUL-terminated ASCII tag (up to 8 bytes) into `LibosMemoryRegionInitArgument::id8`
/// matching `_nv016049rm` / `_nv016050rm` (shifts in non-NUL bytes big-endian and stops at NUL).
pub const fn encode_libos_id8(tag: &[u8]) -> u64 {
    let mut id8 = 0u64;
    let mut i = 0usize;
    let limit = if tag.len() < 8 { tag.len() } else { 8 };
    while i < limit {
        let b = tag[i];
        if b == 0 {
            break;
        }
        id8 = (id8 << 8) | (b as u64);
        i += 1;
    }
    id8
}

impl LibosMemoryRegionInitArgument {
    pub const fn new(
        tag: [u8; 8],
        pa: u64,
        size: u64,
        kind: LibosMemoryRegionKind,
        loc: LibosMemoryRegionLoc,
    ) -> Self {
        Self {
            id8: encode_libos_id8(&tag),
            pa,
            size,
            kind: kind as u8,
            loc: loc as u8,
            reserved: [0; 6],
        }
    }
}

/// SEC2 Falcon register base (`NV_PSEC_BASE`) for Turing (`TU10x`/`TU11x`),
/// Ampere (`GA100`/`GA10x`), and Ada (`AD10x`) HS Booter Load/Unload.
pub const NV_PSEC_BASE: u32 = 0x0084_0000;
pub const NV_PSEC_FALCON_MAILBOX0: u32 = NV_PSEC_BASE + 0x0040;
pub const NV_PSEC_FALCON_MAILBOX1: u32 = NV_PSEC_BASE + 0x0044;
pub const NV_PSEC_FALCON_CPUCTL: u32 = NV_PSEC_BASE + 0x0100;
pub const NV_PSEC_FALCON_BOOTVEC: u32 = NV_PSEC_BASE + 0x0104;
pub const NV_PSEC_FALCON_DMACTL: u32 = NV_PSEC_BASE + 0x010c;
pub const NV_PSEC_FALCON_DMATRFBASE: u32 = NV_PSEC_BASE + 0x0110;
pub const NV_PSEC_FALCON_DMATRFMOFFS: u32 = NV_PSEC_BASE + 0x0114;
pub const NV_PSEC_FALCON_DMATRFCMD: u32 = NV_PSEC_BASE + 0x0118;
pub const NV_PSEC_FALCON_DMATRFFBOFFS: u32 = NV_PSEC_BASE + 0x011c;
pub const NV_PSEC_FALCON_DMATRFBASE1: u32 = NV_PSEC_BASE + 0x0128;
pub const NV_PSEC_FBIF_TRANSCFG0: u32 = NV_PSEC_BASE + 0x0600;
pub const NV_PSEC_FBIF_CTL: u32 = NV_PSEC_BASE + 0x0624;

/// SEC2 HS Booter Load descriptor (matches `ga10x_gsp.rs` + 580.178.04 `kgspExecuteBooterLoad`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sec2BooterLoadDesc {
    /// Sysmem DMA address of the patched HS booter image (256-byte aligned).
    pub image_dma: u64,
    /// Byte length of the non-secure/secure IMEM code segment (256-byte aligned).
    pub imem_size: u32,
    /// Offset in `image_dma` of the IMEM code segment.
    pub imem_offset: u32,
    /// Byte offset inside IMEM where secure code starts (`sec_imem_offset`).
    pub sec_imem_offset: u32,
    /// Byte length of the DMEM data segment (256-byte aligned).
    pub dmem_size: u32,
    /// Offset in `image_dma` of the DMEM data segment.
    pub dmem_offset: u32,
    /// Sysmem DMA address of the `GspFwWprMeta` structure passed in `MAILBOX0/1`.
    pub wpr_meta_dma: u64,
    /// Maximum poll iterations for DMA transfers and Falcon halt.
    pub max_poll_iters: u32,
}

/// Executes SEC2 HS Booter Load on Turing (`TU10x`/`TU11x`), Ampere (`GA10x`), and
/// Ada (`AD10x`) GPUs so SEC2 builds WPR2 and hands off to the GSP RISC-V bootloader.
/// Returns `Ok(mailbox0)` on halt with `MAILBOX0 == 0`, or `Err(NvStatus)` on failure.
pub fn execute_sec2_booter_load<R: crate::gpu::registers::RegisterIo>(
    regs: &mut R,
    desc: &Sec2BooterLoadDesc,
) -> Result<u32, NvStatus> {
    const ERR_GENERIC: NvStatus = NvStatus(0xffff);
    const ERR_TIMEOUT: NvStatus = NvStatus(0x65);
    if (desc.image_dma & 0xff) != 0 || desc.imem_size == 0 || desc.dmem_size == 0 {
        return Err(NvStatus::INVALID_ARGUMENT);
    }
    let limit = desc.max_poll_iters.max(1);
    // 1. Configure SEC2 FBIF aperture 0 for coherent sysmem physical DMA.
    regs.write32(NV_PSEC_FBIF_CTL, 0x80)
        .map_err(|_| ERR_GENERIC)?;
    regs.write32(NV_PSEC_FBIF_TRANSCFG0, 0x0000_0006)
        .map_err(|_| ERR_GENERIC)?;
    regs.write32(NV_PSEC_FALCON_DMACTL, 0)
        .map_err(|_| ERR_GENERIC)?;

    // 2. Program DMATRFBASE / DMATRFBASE1 (shifted right by 8 bits).
    let base_shifted = desc.image_dma >> 8;
    regs.write32(NV_PSEC_FALCON_DMATRFBASE, base_shifted as u32)
        .map_err(|_| ERR_GENERIC)?;
    regs.write32(NV_PSEC_FALCON_DMATRFBASE1, (base_shifted >> 32) as u32)
        .map_err(|_| ERR_GENERIC)?;

    // 3. DMA-load IMEM in 256-byte chunks (marking secure pages >= sec_imem_offset).
    let mut off = 0u32;
    while off < desc.imem_size {
        regs.write32(NV_PSEC_FALCON_DMATRFMOFFS, off)
            .map_err(|_| ERR_GENERIC)?;
        regs.write32(NV_PSEC_FALCON_DMATRFFBOFFS, desc.imem_offset + off)
            .map_err(|_| ERR_GENERIC)?;
        let mut cmd = (0x6 << 8) | (1 << 4); // 256B + IMEM
        if off >= desc.sec_imem_offset {
            cmd |= 1 << 2; // SECURE
        }
        regs.write32(NV_PSEC_FALCON_DMATRFCMD, cmd)
            .map_err(|_| ERR_GENERIC)?;
        let mut ok = false;
        for _ in 0..limit {
            if (regs
                .read32(NV_PSEC_FALCON_DMATRFCMD)
                .map_err(|_| ERR_GENERIC)?
                & 0x2)
                != 0
            {
                ok = true;
                break;
            }
        }
        if !ok {
            return Err(ERR_TIMEOUT);
        }
        off += 256;
    }

    // 4. DMA-load DMEM in 256-byte chunks.
    let mut doff = 0u32;
    while doff < desc.dmem_size {
        regs.write32(NV_PSEC_FALCON_DMATRFMOFFS, doff)
            .map_err(|_| ERR_GENERIC)?;
        regs.write32(NV_PSEC_FALCON_DMATRFFBOFFS, desc.dmem_offset + doff)
            .map_err(|_| ERR_GENERIC)?;
        regs.write32(NV_PSEC_FALCON_DMATRFCMD, 0x6 << 8)
            .map_err(|_| ERR_GENERIC)?;
        let mut ok = false;
        for _ in 0..limit {
            if (regs
                .read32(NV_PSEC_FALCON_DMATRFCMD)
                .map_err(|_| ERR_GENERIC)?
                & 0x2)
                != 0
            {
                ok = true;
                break;
            }
        }
        if !ok {
            return Err(ERR_TIMEOUT);
        }
        doff += 256;
    }

    // 5. Pass WPR2 metadata DMA address in MAILBOX0/1, set BOOTVEC = 0, and start SEC2.
    regs.write32(NV_PSEC_FALCON_MAILBOX0, desc.wpr_meta_dma as u32)
        .map_err(|_| ERR_GENERIC)?;
    regs.write32(NV_PSEC_FALCON_MAILBOX1, (desc.wpr_meta_dma >> 32) as u32)
        .map_err(|_| ERR_GENERIC)?;
    regs.write32(NV_PSEC_FALCON_BOOTVEC, 0)
        .map_err(|_| ERR_GENERIC)?;
    regs.write32(NV_PSEC_FALCON_CPUCTL, 0x2)
        .map_err(|_| ERR_GENERIC)?;

    // 6. Poll CPUCTL.HALTED (bit 4) and verify MAILBOX0 == 0.
    for _ in 0..limit {
        let cpuctl = regs
            .read32(NV_PSEC_FALCON_CPUCTL)
            .map_err(|_| ERR_GENERIC)?;
        if (cpuctl & 0x10) != 0 {
            let mbox0 = regs
                .read32(NV_PSEC_FALCON_MAILBOX0)
                .map_err(|_| ERR_GENERIC)?;
            return if mbox0 == 0 { Ok(0) } else { Err(ERR_GENERIC) };
        }
    }
    Err(ERR_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;

    #[test]
    fn radix3_layout_matches_580() {
        // 48 MiB ELF -> 12288 pages -> lvl0=1, lvl1=1, lvl2=24 -> 26 * 4 KiB
        let r3 = GspRadix3Layout::compute(0x300_0000).unwrap();
        assert_eq!(r3.num_pages, 12288);
        assert_eq!(r3.lvl0_pages, 1);
        assert_eq!(r3.lvl1_pages, 1);
        assert_eq!(r3.lvl2_pages, 24);
        assert_eq!(r3.pt_bytes, 26 * 0x1000);
        assert!(GspRadix3Layout::compute(0).is_none());
    }

    #[test]
    fn libos_init_arg_encodes_tag_and_fields() {
        let arg = LibosMemoryRegionInitArgument::new(
            *b"LOGINIT\0",
            0x8000_0000,
            0x1_0000,
            LibosMemoryRegionKind::Radix3,
            LibosMemoryRegionLoc::Sysmem,
        );
        // `_nv016049rm` / `_nv016050rm` stops at NUL: 7 bytes shifted, NOT 8.
        assert_eq!(arg.id8, 0x004c_4f47_494e_4954);
        assert_eq!(encode_libos_id8(b"LOGRM\0\0\0"), 0x0000_004c_4f47_524d);
        assert_eq!(arg.kind, 2);
        assert_eq!(arg.loc, 1);
    }

    #[test]
    fn gsp_firmware_chip_family_matches_580_header() {
        assert_eq!(GspFirmwareChipFamily::Tu10x as u32, 1);
        assert_eq!(GspFirmwareChipFamily::Tu10x.as_str(), "tu10x");
        assert_eq!(GspFirmwareChipFamily::Gb20y as u32, 12);
    }

    #[test]
    fn gsp_wpr_heap_and_carveout_match_nv041332_and_nv041361() {
        // 16 GiB FB -> 16 * 0x18000 = 0x180000 -> aligned 0x200000 + 0x6000000 = 0x6200000
        assert_eq!(
            calculate_wpr_heap_size(16 << 30, 0, 64, 512, u32::MAX, 0, 0),
            0x0620_0000
        );
        // 80 GiB FB -> 80 * 0x18000 = 0x780000 -> aligned 0x800000 + 0x6000000 = 0x6800000
        assert_eq!(
            calculate_wpr_heap_size(80 << 30, 0, 64, 512, u32::MAX, 0, 0),
            0x0680_0000
        );
        // Override clamped to [min_mb, max_mb]
        assert_eq!(
            calculate_wpr_heap_size(80 << 30, 32, 64, 512, u32::MAX, 0, 0),
            64 << 20
        );
        assert_eq!(
            calculate_wpr_heap_size(80 << 30, 1024, 64, 512, u32::MAX, 0, 0),
            512 << 20
        );
        // Carveout disabled vs forced vs explicit override
        assert_eq!(calculate_wpr_carveout_size(0, 0, 0x0b00_0000), (0, false));
        assert_eq!(
            calculate_wpr_carveout_size(0x8000_0000, 0, 0x0b00_0000),
            (0x0b00_0000, true)
        );
        assert_eq!(
            calculate_wpr_carveout_size(0, 2, 0x0b00_0000),
            (0x1600_0000, true)
        );
        assert_eq!(
            calculate_wpr_carveout_size(0x8000_0040, 0, 0),
            (0x0400_0000, true)
        );
    }

    #[test]
    fn libos_log_ring_decode_and_format_match_nv042398_and_nv042399() {
        // 8-qword ring (put + 7 data slots = 64 bytes).
        let mut buf = [0u8; 64];
        let wr_q = |b: &mut [u8], idx: usize, v: u64| {
            b[idx * 8..idx * 8 + 8].copy_from_slice(&v.to_le_bytes());
        };
        // Record 0: 1 arg (0x1234), meta_offset=0x100, task=3, entry_qwords=3, ts=1000
        wr_q(&mut buf, 1, 0x1234);
        wr_q(&mut buf, 2, (3u64 << 56) | (3u64 << 48) | 0x100);
        wr_q(&mut buf, 3, 1000);
        // Record 1: 0 args, meta_offset=0x200, task=5, entry_qwords=2, ts=2000
        wr_q(&mut buf, 4, (5u64 << 56) | (2u64 << 48) | 0x200);
        wr_q(&mut buf, 5, 2000);
        wr_q(&mut buf, 0, 5); // put = 5 qwords

        let mut cursor = LibosLogCursor::new();
        let mut recs = [LibosLogRecord {
            timestamp: 0,
            meta_offset: 0,
            task_id: 0,
            arg_count: 0,
            args: [0; LIBOS_LOG_MAX_ARGS],
        }; 4];
        let n = cursor.drain(&buf, &mut recs);
        assert_eq!(n, 2);
        assert_eq!(recs[0].timestamp, 1000);
        assert_eq!(recs[0].task_id, 3);
        assert_eq!(recs[0].meta_offset, 0x100);
        assert_eq!(recs[0].arg_count, 1);
        assert_eq!(recs[0].args[0], 0x1234);
        assert_eq!(recs[1].timestamp, 2000);
        assert_eq!(recs[1].task_id, 5);
        assert_eq!(cursor.last_put, 5);

        let mut line = [0u8; 64];
        let len = format_libos_record(
            b"rc=%d addr=%p hex=0x%X",
            &[(-5i64) as u64, 0x1000, 0xab],
            &mut line,
        );
        assert_eq!(&line[..len], b"rc=-5 addr=0x1000 hex=0xAB");
    }
}

/// Exact 580.178.04 `nv_firmware_chip_family_t` enum from `common/inc/nv-firmware.h`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GspFirmwareChipFamily {
    Null = 0,
    Tu10x = 1,
    Tu11x = 2,
    Ga100 = 3,
    Ga10x = 4,
    Ad10x = 5,
    Gh100 = 6,
    Gb10x = 8,
    Gb20x = 9,
    Gb10y = 11,
    Gb20y = 12,
}

impl GspFirmwareChipFamily {
    /// Resolves the 580.178.04 `nv_firmware_chip_family_t` from a decoded [`super::chip_arch::BootId`].
    pub const fn from_boot_id(boot: &super::chip_arch::BootId) -> Self {
        use super::chip_arch::ArchFamily;
        let Some(family) = boot.arch_family() else {
            return Self::Null;
        };
        match (family, boot.implementation) {
            (ArchFamily::Turing, 7 | 8) => Self::Tu11x,
            (ArchFamily::Turing, _) => Self::Tu10x,
            (ArchFamily::Ampere, 0) => Self::Ga100,
            (ArchFamily::Ampere, _) => Self::Ga10x,
            (ArchFamily::Ada, _) => Self::Ad10x,
            (ArchFamily::Hopper, _) => Self::Gh100,
            (ArchFamily::Blackwell1, 0xb) => Self::Gb10y,
            (ArchFamily::Blackwell1, _) => Self::Gb10x,
            (ArchFamily::Blackwell2, 0xb | 0xc) => Self::Gb20y,
            (ArchFamily::Blackwell2 | ArchFamily::Rubin, _) => Self::Gb20x,
            _ => Self::Null,
        }
    }

    /// Matches `nv_firmware_chip_family_to_string()` in 580.178.04 `nv-firmware.h`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Null => "",
            Self::Tu10x => "tu10x",
            Self::Tu11x => "tu11x",
            Self::Ga100 => "ga100",
            Self::Ga10x => "ga10x",
            Self::Ad10x => "ad10x",
            Self::Gh100 => "gh100",
            Self::Gb10x => "gb10x",
            Self::Gb20x => "gb20x",
            Self::Gb10y => "gb10y",
            Self::Gb20y => "gb20y",
        }
    }
}

/// Maximum argument count in one `LIBOS_LOG` record (`0x14` = 20 args, `_nv042398rm`/`_nv042399rm` `[A]`).
pub const LIBOS_LOG_MAX_ARGS: usize = 20;

/// One decoded `LIBOS_LOG` ring record matching `_nv042398rm` / `_nv042399rm` `[A]`.
///
/// Ring buffer layout:
/// - `+0x00`: `put: u64` (monotonic qword write counter)
/// - `+0x08..`: circular `data: [u64; capacity]` where `capacity = (buf_bytes >> 3) - 1`
/// - Each record ends at `(cursor - 1) % capacity` with `timestamp: u64`, preceded by
///   `meta_word: u64` (`[63:56] = task_id`, `[55:48] = entry_qwords` in `2..=22`,
///   `[47:0] = meta_offset`), preceded by `arg_count = entry_qwords - 2` `u64` arguments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibosLogRecord {
    pub timestamp: u64,
    pub meta_offset: u64,
    pub task_id: u8,
    pub arg_count: u8,
    pub args: [u64; LIBOS_LOG_MAX_ARGS],
}

/// Zero-allocation reader over a `LIBOS_LOG` DMA ring buffer (`LOGINIT` / `LOGINTR` / `LOGRM` / `LOGKRNL`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibosLogCursor {
    pub last_put: u64,
    pub lost_qwords: u64,
}

impl LibosLogCursor {
    pub const fn new() -> Self {
        Self {
            last_put: 0,
            lost_qwords: 0,
        }
    }

    fn rd_qword(buf: &[u8], qidx: usize) -> u64 {
        crate::le::idx::u64(buf, qidx * 8)
    }

    /// Reads the monotonic `put` qword pointer at `+0x00` of a `LIBOS_LOG` buffer.
    pub fn read_put(buf: &[u8]) -> Option<u64> {
        if buf.len() < 16 {
            return None;
        }
        Some(Self::rd_qword(buf, 0))
    }

    /// Drains new records between `self.last_put` and `put` (walking backwards from `put` exactly
    /// like `_nv042398rm`, then reversing into chronological order into `out`), updating `self.last_put`.
    pub fn drain(&mut self, buf: &[u8], out: &mut [LibosLogRecord]) -> usize {
        if buf.len() < 24 || out.is_empty() {
            return 0;
        }
        let capacity = ((buf.len() >> 3) - 1) as u64;
        let put = Self::rd_qword(buf, 0);
        if put <= self.last_put {
            return 0;
        }
        let mut floor = self.last_put;
        if floor + capacity < put {
            let new_floor = put - capacity;
            self.lost_qwords = self.lost_qwords.saturating_add(new_floor - floor);
            floor = new_floor;
        }
        let mut cursor = put;
        let mut count = 0usize;
        while cursor >= floor + 2 && count < out.len() {
            let ts = Self::rd_qword(buf, 1 + ((cursor - 1) % capacity) as usize);
            let meta = Self::rd_qword(buf, 1 + ((cursor - 2) % capacity) as usize);
            let entry_qwords = (meta >> 48) & 0xff;
            if !(2..=22).contains(&entry_qwords) || cursor < floor + entry_qwords {
                break;
            }
            let arg_count = (entry_qwords - 2) as usize;
            let base = cursor - entry_qwords;
            let mut args = [0u64; LIBOS_LOG_MAX_ARGS];
            for (i, slot) in args.iter_mut().take(arg_count).enumerate() {
                *slot = Self::rd_qword(buf, 1 + ((base + i as u64) % capacity) as usize);
            }
            out[count] = LibosLogRecord {
                timestamp: ts,
                meta_offset: meta & 0x0000_ffff_ffff_ffff,
                task_id: (meta >> 56) as u8,
                arg_count: arg_count as u8,
                args,
            };
            count += 1;
            cursor = base;
        }
        // Reverse into chronological order (oldest first).
        let mut lo = 0usize;
        let mut hi = count;
        while lo + 1 < hi {
            hi -= 1;
            out.swap(lo, hi);
            lo += 1;
        }
        self.last_put = put;
        count
    }
}

impl Default for LibosLogCursor {
    fn default() -> Self {
        Self::new()
    }
}

/// Formats a `LIBOS_LOG` `printf`-style format string (`%d`, `%i`, `%u`, `%x`, `%X`, `%p`, `%%`,
/// with optional `l`/`ll` length modifiers) with `args` into `out` (`no_std`, zero-alloc,
/// matching `_nv042399rm`). Returns the number of bytes written.
pub fn format_libos_record(fmt: &[u8], args: &[u64], out: &mut [u8]) -> usize {
    let mut w = 0usize;
    let mut i = 0usize;
    let mut arg_idx = 0usize;
    let push_byte = |buf: &mut [u8], pos: &mut usize, b: u8| {
        if *pos < buf.len() {
            buf[*pos] = b;
            *pos += 1;
        }
    };
    while i < fmt.len() && fmt[i] != 0 {
        if fmt[i] != b'%' {
            push_byte(out, &mut w, fmt[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i >= fmt.len() || fmt[i] == 0 {
            break;
        }
        if fmt[i] == b'%' {
            push_byte(out, &mut w, b'%');
            i += 1;
            continue;
        }
        // Skip flags, width, precision, and length modifiers (0-9, ., #, -, +, l, z).
        while i < fmt.len()
            && matches!(
                fmt[i],
                b'0'..=b'9' | b'.' | b'#' | b'-' | b'+' | b' ' | b'l' | b'z' | b'h'
            )
        {
            i += 1;
        }
        if i >= fmt.len() || fmt[i] == 0 {
            break;
        }
        let spec = fmt[i];
        i += 1;
        let val = if arg_idx < args.len() {
            let v = args[arg_idx];
            arg_idx += 1;
            v
        } else {
            0
        };
        let mut tmp = [0u8; 24];
        let mut n = 0usize;
        match spec {
            b'd' | b'i' => {
                let s = val as i64;
                let mut u = if s < 0 {
                    push_byte(out, &mut w, b'-');
                    s.wrapping_neg() as u64
                } else {
                    s as u64
                };
                if u == 0 {
                    tmp[0] = b'0';
                    n = 1;
                } else {
                    while u != 0 {
                        tmp[n] = b'0' + (u % 10) as u8;
                        u /= 10;
                        n += 1;
                    }
                }
                while n > 0 {
                    n -= 1;
                    push_byte(out, &mut w, tmp[n]);
                }
            }
            b'u' => {
                let mut u = val;
                if u == 0 {
                    tmp[0] = b'0';
                    n = 1;
                } else {
                    while u != 0 {
                        tmp[n] = b'0' + (u % 10) as u8;
                        u /= 10;
                        n += 1;
                    }
                }
                while n > 0 {
                    n -= 1;
                    push_byte(out, &mut w, tmp[n]);
                }
            }
            b'x' | b'X' | b'p' => {
                if spec == b'p' {
                    push_byte(out, &mut w, b'0');
                    push_byte(out, &mut w, b'x');
                }
                let upper = spec == b'X';
                let mut u = val;
                if u == 0 {
                    tmp[0] = b'0';
                    n = 1;
                } else {
                    while u != 0 {
                        let d = (u & 0xf) as u8;
                        tmp[n] = if d < 10 {
                            b'0' + d
                        } else if upper {
                            b'A' + (d - 10)
                        } else {
                            b'a' + (d - 10)
                        };
                        u >>= 4;
                        n += 1;
                    }
                }
                while n > 0 {
                    n -= 1;
                    push_byte(out, &mut w, tmp[n]);
                }
            }
            b'c' => push_byte(out, &mut w, val as u8),
            _ => {
                push_byte(out, &mut w, b'%');
                push_byte(out, &mut w, spec);
            }
        }
    }
    w
}

/// GSP Suspend/Resume (`SR`) metadata (`GspFwSRMeta`, REA `_nv041438rm` `param_3 == 1` and
/// `_nv041223rm`). Preserves WPR2 state across S3/RTD3 suspend/resume so Booter Reload
/// restores the existing WPR2 image instead of cold-booting GSP-RM.
pub const GSP_FW_SR_META_MAGIC: u64 = 0x8a3b_b9e6_c6c3_9d93;
pub const GSP_FW_SR_META_REVISION: u64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GspSrMeta {
    pub magic: u64,
    pub revision: u64,
    pub sysmem_addr_of_suspend_resume_data: u64,
    pub size_of_suspend_resume_data: u64,
    pub hmac: [u32; 8],
    pub flags: u32,
    pub is_suspend_resume: bool,
}

impl GspSrMeta {
    /// Builds a `GspFwSRMeta` record for S3/RTD3 suspend/resume (`_nv041438rm`).
    pub const fn new(sr_data_dma: u64, sr_data_bytes: u64) -> Self {
        Self {
            magic: GSP_FW_SR_META_MAGIC,
            revision: GSP_FW_SR_META_REVISION,
            sysmem_addr_of_suspend_resume_data: sr_data_dma,
            size_of_suspend_resume_data: sr_data_bytes,
            hmac: [0; 8],
            flags: 0,
            is_suspend_resume: true,
        }
    }

    /// Serializes the leading 32-byte `GspFwSRMeta` header in little-endian wire order.
    pub fn write_header_le(&self, out: &mut [u8]) -> Option<usize> {
        if out.len() < 32 {
            return None;
        }
        out[0..8].copy_from_slice(&self.magic.to_le_bytes());
        out[8..16].copy_from_slice(&self.revision.to_le_bytes());
        out[16..24].copy_from_slice(&self.sysmem_addr_of_suspend_resume_data.to_le_bytes());
        out[24..32].copy_from_slice(&self.size_of_suspend_resume_data.to_le_bytes());
        Some(32)
    }
}

#[cfg(test)]
mod turing_family_tests {
    use super::*;

    #[test]
    fn turing_tuples_select_tu10x_or_tu11x_assets_and_booters() {
        use crate::gpu::chip_arch::{profile_for, BootId};
        use crate::gpu::gsp_image::{signature_section_name, GspFwRelease};
        use crate::gpu::gsp_ucode::{booters_for, BOOTER_LOAD_TU102, BOOTER_UNLOAD_TU102};
        let boot = |implementation: u32| BootId::decode(0, ((0x16 << 4) | implementation) << 20);
        // TU102 (2), TU104 (4), TU106 (6): Tu10x gsp_tu10x.bin + tu10x signature + TU102 booters.
        for implementation in [2u32, 4, 6] {
            assert_eq!(
                GspFirmwareChipFamily::from_boot_id(&boot(implementation)),
                GspFirmwareChipFamily::Tu10x,
                "TU10x implementation {implementation}"
            );
            let profile = profile_for(0x16, implementation).expect("Turing profile");
            assert_eq!(profile.gsp_firmware, Some("gsp_tu10x.bin"));
            assert_eq!(
                signature_section_name(&profile, false),
                Some(".fwsignature_tu10x")
            );
        }
        let (load, unload) = booters_for(GspFwRelease::V580_178_04).expect("TU102 booters");
        assert_eq!(load, BOOTER_LOAD_TU102);
        assert_eq!(unload, BOOTER_UNLOAD_TU102);
        assert!(booters_for(GspFwRelease::V580_196_07).is_some());
        // TU117 (7) and TU116 (8) are Tu11x, which this driver does not boot.
        for implementation in [7u32, 8] {
            assert_eq!(
                GspFirmwareChipFamily::from_boot_id(&boot(implementation)),
                GspFirmwareChipFamily::Tu11x,
                "TU11x implementation {implementation}"
            );
        }
        // pre-GSP architectures stay Null
        for arch in [0x11u32, 0x12, 0x13, 0x14, 0x15] {
            assert_eq!(
                GspFirmwareChipFamily::from_boot_id(&BootId::decode(0, (arch << 4) << 20)),
                GspFirmwareChipFamily::Null,
                "pre-GSP arch {arch:#x}"
            );
        }
    }
}
