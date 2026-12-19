//! GSP-RM boot ucode for Turing (TU102 / TU104 / TU106): the RISC-V bootloader image and its
//! `RM_RISCV_UCODE_DESC`, the SEC2 Booters and the generic falcon bootloader.
//!
//! 580.178.04 does not take the bootloader from `gsp_tu10x.bin`. `kgspPrepareBootBinaryImage`
//! copies a separate bindata resource (`kgspGetBinArchiveGspRmBoot_*`,
//! `g_gsprm_tu1xx_riscv_image.bin`) into its own sysmem buffer and hands
//! `pGspRmBootUcodeMemdesc` to `sysmemAddrOfBootloader`, with the code, data and
//! manifest offsets taken from `RM_RISCV_UCODE_DESC`.
//!
//! The Turing image below was extracted from that resource at tag 580.178.04
//! (MIT, `Copyright (c) 2016-2022 NVIDIA CORPORATION & AFFILIATES`): the generated
//! `g_bindata_kgspGetBinArchiveGspRmBoot_TU102.c` stores 4096 bytes of ucode
//! deflate-compressed, and the matching descriptor reports version 4 with
//! `monitorCodeOffset`, `monitorDataOffset` and `manifestOffset` all zero. The
//! copyright and permission notice that must accompany this image is kept with it in
//! `licenses/gsp-rm-boot-tu10x-mit.txt`.

use crate::gpu::gsp_image::GspFwRelease;

/// One bootloader ucode image plus the descriptor fields the WPR metadata needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GspBootUcode {
    pub image: &'static [u8],
    /// `RM_RISCV_UCODE_DESC.monitorCodeOffset` -> `GspFwWprMeta.bootloader_code_offset`.
    pub code_offset: u32,
    /// `RM_RISCV_UCODE_DESC.monitorDataOffset` -> `GspFwWprMeta.bootloader_data_offset`.
    pub data_offset: u32,
    /// `RM_RISCV_UCODE_DESC.manifestOffset` -> `GspFwWprMeta.bootloader_manifest_offset`.
    pub manifest_offset: u32,
    /// `RM_RISCV_UCODE_DESC.version`.
    pub version: u32,
}

/// The TU10x RISC-V bootloader (`kgspGetBinArchiveGspRmBoot_TU102`). The bootloaders of 580.196.07 are
/// byte-identical to 580.178.04's.
pub const BOOTLOADER_TU10X: GspBootUcode = GspBootUcode {
    image: include_bytes!("ucode/gsp_rm_boot_tu10x.bin"),
    code_offset: 0,
    data_offset: 0,
    manifest_offset: 0,
    version: 4,
};

/// Turing Booter Load / Unload (SEC2 heavy-secure ucode), as `nvfw_bin_hdr` + `nvfw_hs_header_v2` +
/// `nvfw_hs_load_header_v2` with the production signatures, rebuilt by `tools/extract_gsp_bindata.py` from
/// `g_bindata_kgspGetBinArchiveBooter{Load,Unload}Ucode_TU102.c` at tag 580.178.04 (MIT, the notice in
/// `licenses/gsp-booter-tu10x-mit.txt`). `kgspGetBinArchiveBooterLoadUcode_HAL` picks TU102 for TU102/TU104/TU106
/// (`g_kernel_gsp_nvoc.c`). Parsed by `ga10x_gsp::parse_booter`.
pub const BOOTER_LOAD_TU102: &[u8] = include_bytes!("ucode/booter_load_tu102.bin");
pub const BOOTER_UNLOAD_TU102: &[u8] = include_bytes!("ucode/booter_unload_tu102.bin");

/// The generic falcon bootloader (`ksec2GetBinArchiveBlUcode_TU102`, `g_sec2_bl_gp10x.h`) that loads a FWSEC with a
/// `FALCON_UCODE_DESC_V2` on the GSP falcon (`s_prepareHsFalconWithLoader`, `kernel_gsp_falcon_tu102.c`). Its
/// `RM_FLCN_BL_DESC`: `blStartTag` 0xfd, `blDmemDescLoadOff` 0, code at 0 of size 0x200.
pub const FALCON_BL_TU102: &[u8] = include_bytes!("ucode/falcon_bl_tu102.bin");
pub const FALCON_BL_START_TAG: u32 = 0xfd;
pub const FALCON_BL_CODE_SIZE: u32 = 0x200;

/// The TU102 Booters of tag 580.196.07 (`tools/extract_gsp_bindata.py --release 580.196.07`; the notice in
/// `licenses/gsp-booter-tu10x-mit.txt`): new ucode, same layout.
const BOOTERS_TU102_580_196: (&[u8], &[u8]) = (
    include_bytes!("ucode/580.196.07/booter_load_tu102.bin"),
    include_bytes!("ucode/580.196.07/booter_unload_tu102.bin"),
);

/// TU102 Booter Load and Unload for a GSP-RM release.
pub const fn booters_for(release: GspFwRelease) -> Option<(&'static [u8], &'static [u8])> {
    match release {
        GspFwRelease::V580_178_04 => Some((BOOTER_LOAD_TU102, BOOTER_UNLOAD_TU102)),
        GspFwRelease::V580_196_07 => Some(BOOTERS_TU102_580_196),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turing_bootloader_matches_580_bindata() {
        let u = BOOTLOADER_TU10X;
        assert_eq!(u.image.len(), 4096);
        assert_eq!(u.version, 4);
        assert_eq!((u.code_offset, u.data_offset, u.manifest_offset), (0, 0, 0));
        // First bytes of the decoded `g_gsprm_tu10x_riscv_image.bin`.
        assert_eq!(
            &u.image[..8],
            &[0x1b, 0x01, 0x10, 0x00, 0x13, 0x11, 0x01, 0x02]
        );
    }

    #[test]
    fn turing_booters_follow_the_gsp_release() {
        let (l, u) = booters_for(GspFwRelease::V580_178_04).unwrap();
        assert_eq!((l.len(), u.len()), (59272, 39304));
        assert_eq!(FALCON_BL_TU102.len(), 768);
        let (nl, nu) = booters_for(GspFwRelease::V580_196_07).unwrap();
        assert_eq!((nl.len(), nu.len()), (59784, 40328));
        assert_ne!(nl, l);
    }
}
