//! TU102 Display (`OBJDISP` / `NVDISP`) class hierarchy and fuse detection for
//! NVIDIA 580.178.04.
//!
//! Headless SKUs report `display_present() == false` via `NV_FUSE_STATUS_OPT_DISPLAY`
//! (`0x21c04`) and `0x1373a0`, while display-enabled SKUs instantiate the `NVC570`
//! display class and channel classes below.
use crate::gpu::chip_arch::ArchFamily;

#[path = "display_channels.rs"]
pub mod display_channels;
#[path = "nvdisp_pushbuf.rs"]
pub mod nvdisp_pushbuf;

/// BAR0 register offsets used by attach-time display fuse probing (`class_db::DisplayFuse`).
pub const REG_PDISP_FUSE_1373A0: u32 = 0x0013_73a0;
/// `NV_FUSE_STATUS_OPT_DISPLAY` on Turing (`_nv030374rm`, `0x21c04`).
pub const REG_FUSE_STATUS_OPT_DISPLAY: u32 = 0x0002_1c04;

/// Per-architecture display engine class IDs and topology limits recovered
/// from the 580.178.04 and 470.256.02 oracles.
///
/// This is class metadata.  A profile value does not admit a GPU or select
/// a local allocation path; those gates remain separate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisplayProfile {
    pub family: ArchFamily,
    /// Primary `OBJDISP` RM class (`0xc570` = `NVC570_DISPLAY`).
    pub disp_class: u32,
    /// `DispSfUser` RM class.
    pub sf_user_class: u32,
    /// `DispCapabilities` RM class.
    pub capabilities_class: u32,
    /// Core display channel class (`0xc57d`).
    pub core_channel_class: u32,
    /// Window channel class (`0xc57e`).
    pub window_channel_class: u32,
    /// WindowImm channel class (`0xc57b`).
    pub window_imm_channel_class: u32,
    /// Cursor immediate channel class (`0xc57a`).
    pub cursor_channel_class: u32,
    /// Maximum hardware heads supported by this display architecture.
    pub max_heads: u8,
    /// Maximum Serial Output Resources (SORs).
    pub max_sors: u8,
    /// Maximum composition windows.
    pub max_windows: u8,
}

impl DisplayProfile {
    /// TU102 `NVC570_DISPLAY` (`NvDisplay` v04) class layout.
    pub const fn for_family(family: ArchFamily) -> Self {
        Self {
            family,
            disp_class: 0xc570,
            sf_user_class: 0xc371,
            capabilities_class: 0xc573,
            core_channel_class: 0xc57d,
            window_channel_class: 0xc57e,
            window_imm_channel_class: 0xc57b,
            cursor_channel_class: 0xc57a,
            max_heads: 4,
            max_sors: 4,
            max_windows: 8,
        }
    }

    /// The class layout of the chip `(boot42_arch, boot42_impl)` of `family`.
    pub const fn for_chip(family: ArchFamily, _boot42_arch: u32, _boot42_impl: u32) -> Self {
        Self::for_family(family)
    }

    /// Evaluates whether the display engine is fused-enabled from `NV_FUSE_STATUS_OPT_DISPLAY`
    /// (`0x21c04`, `_nv030374rm`: `~val & 1`).
    pub const fn is_fused_enabled(opt_display: u32) -> bool {
        (opt_display & 1) == 0
    }

    /// Evaluates `NV_PTOP` JTAG/display fuse readiness (`0x1373a0`, `_nv039060rm`: `((val >> 3) ^ 1) & 1`).
    pub const fn is_ptop_display_enabled(reg_1373a0: u32) -> bool {
        (((reg_1373a0 >> 3) ^ 1) & 1) != 0
    }

    /// Computes `NV0073_CTRL_CMD_SYSTEM_GET_NUM_HEADS` (`_nv025644rm`) head count:
    /// when `active_only` (`flags & 1 != 0`) is false, returns `total_heads`;
    /// otherwise counts heads in `0..total_heads` whose active bit is set in `active_head_mask`.
    pub const fn count_heads(total_heads: u32, active_head_mask: u32, active_only: bool) -> u32 {
        if !active_only {
            return total_heads;
        }
        let mut count = 0u32;
        let mut i = 0u32;
        while i < total_heads && i < 32 {
            if ((active_head_mask >> i) & 1) != 0 {
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// Validates a display head index against `num_heads` matching `_nv025622rm`
    /// (`NV_ERR_INVALID_ARGUMENT = 0x1f` when `head >= num_heads`).
    pub const fn validate_head_index(head: u32, num_heads: u32) -> Result<u32, u32> {
        if head < num_heads {
            Ok(head)
        } else {
            Err(0x1f)
        }
    }

    /// Returns true if `rm_class` is a display object or channel class of TU102: `NV04_DISPLAY_COMMON`,
    /// `NVC372_DISPLAY_SW`, the NvDisplay classes the class database lists (`0xc370`/`0xc371`/`0xc373`) and the
    /// Turing ones (`0xc570`/`0xc573`), and the display channel classes.
    pub const fn is_display_rm_class(rm_class: u32) -> bool {
        if matches!(
            rm_class,
            0x0073 | 0xc372 | 0xc370 | 0xc371 | 0xc373 | 0xc570 | 0xc573
        ) {
            return true;
        }
        display_channels::DispChannelClass::from_rm_class(rm_class).is_ok()
    }

    /// Returns true if `rm_class` is supported by this GPU's display profile
    /// (`NV04_DISPLAY_COMMON`, `NVC372_DISPLAY_SW`, or one of this profile's
    /// display/channel classes).
    pub const fn supports_rm_class(&self, rm_class: u32) -> bool {
        if rm_class == 0 {
            return false;
        }
        rm_class == 0x0073
            || rm_class == 0xc372
            || rm_class == self.disp_class
            || rm_class == self.sf_user_class
            || rm_class == self.capabilities_class
            || rm_class == self.core_channel_class
            || rm_class == self.window_channel_class
            || rm_class == self.window_imm_channel_class
            || rm_class == self.cursor_channel_class
    }

    const fn low_bits_mask(count: u8) -> u32 {
        if count >= 32 {
            u32::MAX
        } else {
            (1u32 << count) - 1
        }
    }

    /// Bitmask of valid display head indices (`0..max_heads`).
    pub const fn head_mask(&self) -> u32 {
        Self::low_bits_mask(self.max_heads)
    }

    /// Bitmask of valid NvDisplay window indices (`0..max_windows`).
    pub const fn window_mask(&self) -> u32 {
        Self::low_bits_mask(self.max_windows)
    }
}

/// Multi-architecture Media Engine (`NVDEC` / `NVENC` / `NVJPG` / `OFA`) class IDs in 580.178.04,
/// verified against `nv-kernel.o_binary` `.rodata` engine tags:
/// - `ENGINE_NVDEC` = `0x8f99e100`
/// - `ENGINE_NVENC` = `0xe97b6c00`
/// - `ENGINE_NVJPG` = `0x2b3a5400`
/// - `ENGINE_OFA`   = `0xdd7bab00`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaEngineProfile {
    pub family: ArchFamily,
    pub nvdec_class: u32,
    pub nvenc_class: Option<u32>,
    pub nvjpg_class: Option<u32>,
    pub ofa_class: Option<u32>,
}

impl MediaEngineProfile {
    /// TU10x media classes: NVDEC `0xc4b0`, NVENC `0xc4b7`, NVJPG `0xc4d1`, OFA `0xc6fa`.
    /// Class metadata only; presence and firmware qualification remain with the existing
    /// engine-admission path.
    pub const fn for_chip(family: ArchFamily, _boot42_impl: u32) -> Self {
        Self {
            family,
            nvdec_class: 0xc4b0,
            nvenc_class: Some(0xc4b7),
            nvjpg_class: Some(0xc4d1),
            ofa_class: Some(0xc6fa),
        }
    }
}

/// `NV_MAX_GPUS` from 580.178.04 `common/inc/nv-gpu-info.h`.
pub const NV_MAX_GPUS: usize = 32;

/// Expected NVIDIA 580.178.04 driver version string checked by `nvidia_get_rm_ops()`.
pub const NV_MODESET_VERSION_STRING: &str = "580.178.04";

/// Nested `pci_info` field of `nv_gpu_info_t` (`common/inc/nv-gpu-info.h`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvGpuPciInfo {
    pub domain: u32,
    pub bus: u8,
    pub slot: u8,
    pub function: u8,
}

/// Exact 580.178.04 C-ABI layout of `nv_gpu_info_t` (`common/inc/nv-gpu-info.h`, 24 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NvGpuInfo {
    pub gpu_id: u32,
    pub pci_info: NvGpuPciInfo,
    pub needs_numa_setup: u8,
    pub os_device_ptr: usize,
}

impl Default for NvGpuInfo {
    fn default() -> Self {
        Self::zeroed()
    }
}

impl NvGpuInfo {
    pub const fn zeroed() -> Self {
        Self {
            gpu_id: 0,
            pci_info: NvGpuPciInfo {
                domain: 0,
                bus: 0,
                slot: 0,
                function: 0,
            },
            needs_numa_setup: 0,
            os_device_ptr: 0,
        }
    }
}

/// Exact 580.178.04 C-ABI layout of `nvidia_modeset_callbacks_t` (`nv-modeset-interface.h`, 32 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvModesetCallbacks {
    pub suspend: usize,
    pub resume: usize,
    pub remove: usize,
    pub probe: usize,
}

/// Nested `system_info` field of `nvidia_modeset_rm_ops_t`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvModesetSystemInfo {
    pub allow_write_combining: u8,
}

/// Exact 580.178.04 C-ABI layout of `nvidia_modeset_rm_ops_t` (`nv-modeset-interface.h`, 72 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvModesetRmOps {
    pub version_string: usize,
    pub system_info: NvModesetSystemInfo,
    pub alloc_stack: usize,
    pub free_stack: usize,
    pub enumerate_gpus: usize,
    pub open_gpu: usize,
    pub close_gpu: usize,
    pub op: usize,
    pub set_callbacks: usize,
}

const _: () = {
    assert!(core::mem::size_of::<NvGpuInfo>() == 24);
    assert!(core::mem::offset_of!(NvGpuInfo, gpu_id) == 0);
    assert!(core::mem::offset_of!(NvGpuInfo, pci_info) == 4);
    assert!(core::mem::offset_of!(NvGpuInfo, needs_numa_setup) == 12);
    assert!(core::mem::offset_of!(NvGpuInfo, os_device_ptr) == 16);
    assert!(core::mem::size_of::<NvModesetCallbacks>() == 32);
    assert!(core::mem::size_of::<NvModesetRmOps>() == 72);
};

/// Zero-allocation `nvidia-modeset` RM-side GPU registry matching `nv-modeset-interface.c`.
#[derive(Clone, Copy, Debug)]
pub struct ModesetRegistry {
    gpus: [NvGpuInfo; NV_MAX_GPUS],
    open_refs: [u32; NV_MAX_GPUS],
    count: usize,
    callbacks: Option<NvModesetCallbacks>,
}

impl ModesetRegistry {
    pub const fn new() -> Self {
        Self {
            gpus: [NvGpuInfo::zeroed(); NV_MAX_GPUS],
            open_refs: [0; NV_MAX_GPUS],
            count: 0,
            callbacks: None,
        }
    }

    pub fn register_gpu(&mut self, info: NvGpuInfo) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.gpus[i].gpu_id == info.gpu_id {
                if info.os_device_ptr != 0 || self.gpus[i].os_device_ptr == 0 {
                    self.gpus[i] = info;
                }
                return true;
            }
            i += 1;
        }
        if self.count >= NV_MAX_GPUS {
            return false;
        }
        self.gpus[self.count] = info;
        self.open_refs[self.count] = 0;
        self.count += 1;
        true
    }

    pub fn unregister_gpu(&mut self, gpu_id: u32) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.gpus[i].gpu_id == gpu_id {
                let last = self.count - 1;
                self.gpus[i] = self.gpus[last];
                self.open_refs[i] = self.open_refs[last];
                self.gpus[last] = NvGpuInfo::zeroed();
                self.open_refs[last] = 0;
                self.count = last;
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn enumerate_gpus(&self, out: &mut [NvGpuInfo]) -> u32 {
        let n = self.count.min(out.len());
        let mut i = 0;
        while i < n {
            out[i] = self.gpus[i];
            i += 1;
        }
        n as u32
    }

    /// Copies the GPU ids that currently have at least one open reference.
    /// The display tick polls native event rings for every open GPU, not only
    /// the last opened one.
    pub fn open_gpus(&self, out: &mut [u32]) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < self.count && n < out.len() {
            if self.open_refs[i] != 0 {
                out[n] = self.gpus[i].gpu_id;
                n += 1;
            }
            i += 1;
        }
        n
    }

    pub fn open_gpu(&mut self, gpu_id: u32) -> Result<u32, i32> {
        let mut i = 0;
        while i < self.count {
            if self.gpus[i].gpu_id == gpu_id {
                self.open_refs[i] = self.open_refs[i].saturating_add(1);
                return Ok(self.open_refs[i]);
            }
            i += 1;
        }
        Err(-19) // -ENODEV
    }

    pub fn close_gpu(&mut self, gpu_id: u32) -> Result<u32, i32> {
        let mut i = 0;
        while i < self.count {
            if self.gpus[i].gpu_id == gpu_id {
                self.open_refs[i] = self.open_refs[i].saturating_sub(1);
                return Ok(self.open_refs[i]);
            }
            i += 1;
        }
        Err(-19) // -ENODEV
    }

    pub fn set_callbacks(&mut self, cb: Option<NvModesetCallbacks>) -> i32 {
        if (self.callbacks.is_some() && cb.is_some()) || (self.callbacks.is_none() && cb.is_none())
        {
            return -22; // -EINVAL (matches nv-modeset-interface.c)
        }
        self.callbacks = cb;
        0
    }

    pub const fn callbacks(&self) -> Option<NvModesetCallbacks> {
        self.callbacks
    }

    pub fn gpu_info(&self, gpu_id: u32) -> Option<NvGpuInfo> {
        let mut i = 0;
        while i < self.count {
            if self.gpus[i].gpu_id == gpu_id {
                return Some(self.gpus[i]);
            }
            i += 1;
        }
        None
    }

    pub fn validate_version(version: &str) -> bool {
        version == NV_MODESET_VERSION_STRING
    }
}

impl Default for ModesetRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modeset_registry_enumerates_opens_and_validates_version() {
        assert!(ModesetRegistry::validate_version("580.178.04"));
        assert!(!ModesetRegistry::validate_version("570.00.00"));
        let mut reg = ModesetRegistry::new();
        let gpu = NvGpuInfo {
            gpu_id: 0x0000_b300,
            pci_info: NvGpuPciInfo {
                domain: 0,
                bus: 0xb3,
                slot: 0,
                function: 0,
            },
            needs_numa_setup: 0,
            os_device_ptr: 0x1000,
        };
        assert!(reg.register_gpu(gpu));
        let mut out = [NvGpuInfo::zeroed(); 4];
        assert_eq!(reg.enumerate_gpus(&mut out), 1);
        assert_eq!(out[0], gpu);
        assert_eq!(reg.open_gpu(0x0000_b300), Ok(1));
        assert_eq!(reg.open_gpu(0x0000_b300), Ok(2));
        let mut opens = [0u32; 4];
        assert_eq!(reg.open_gpus(&mut opens), 1);
        assert_eq!(opens[0], 0x0000_b300);
        assert_eq!(reg.close_gpu(0x0000_b300), Ok(1));
        assert_eq!(reg.open_gpu(0xdead_beef), Err(-19));
        assert_eq!(reg.set_callbacks(None), -22);
        assert_eq!(reg.set_callbacks(Some(NvModesetCallbacks::default())), 0);
        assert_eq!(reg.set_callbacks(Some(NvModesetCallbacks::default())), -22);
        assert_eq!(reg.set_callbacks(None), 0);
        assert!(reg.register_gpu(gpu));
        assert_eq!(reg.enumerate_gpus(&mut out), 1);
        assert!(reg.unregister_gpu(0x0000_b300));
        assert_eq!(reg.enumerate_gpus(&mut out), 0);
    }
}
