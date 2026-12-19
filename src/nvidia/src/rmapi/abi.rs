//! The userspace RM API the driver presents: 580.178.04's build identity, control tables and size limits.

use crate::resources::{self, ResourceDescriptor};
use crate::rmapi::control_table::{ControlMethod, ANCESTORS, METHODS};

/// The build identity `0x101` and `0x13e` report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub driver_version: &'static [u8],
    pub driver_version_z: &'static [u8],
    pub version: &'static [u8],
    pub version_z: &'static [u8],
    pub branch: &'static [u8],
    pub title: &'static [u8],
    pub title_z: &'static [u8],
    /// `changelistNumber` and `officialChangelistNumber`.
    pub changelist: u32,
    pub official_changelist: u32,
}

pub const IDENTITY_580: Identity = Identity {
    driver_version: crate::rmapi::client::DRIVER_VERSION,
    driver_version_z: crate::rmapi::client::DRIVER_VERSION_Z,
    version: crate::rmapi::client::VERSION,
    version_z: crate::rmapi::client::VERSION_Z,
    branch: crate::rmapi::client::DRIVER_BRANCH,
    title: crate::rmapi::client::TITLE,
    title_z: crate::rmapi::client::TITLE_Z,
    changelist: crate::rmapi::client::CHANGELIST,
    official_changelist: crate::rmapi::client::CHANGELIST,
};

/// The control tables of the interface.
pub struct Tables {
    pub methods: &'static [ControlMethod],
    /// Methods the RM has outside `methods`: the open-RM `DispObject` / `DispCommon` controls that only the open
    /// flavor exports (`server::OPEN_RM_DISP_METHODS`).
    pub extra: &'static [ControlMethod],
    pub ancestors: &'static [(u32, &'static [u32])],
    pub resources: &'static [ResourceDescriptor],
}

pub fn tables() -> Tables {
    Tables {
        methods: &METHODS,
        extra: crate::rmapi::server::OPEN_RM_DISP_METHODS,
        ancestors: &ANCESTORS,
        resources: &resources::RESOURCES,
    }
}

/// The resource descriptor of an external class.
pub fn resource(class: u32) -> Option<&'static ResourceDescriptor> {
    tables().resources.iter().find(|r| r.class == class)
}

/// `NV2080_CTRL_GR_INFO_MAX_SIZE` (= `NV0080_CTRL_GR_INFO_MAX_SIZE`): the longest GR_GET_INFO list the
/// interface's own handler takes, 0x3a in 580.178.04. The nested copy-in plan takes 0x3f: for R620 userspace,
/// whose list `gsp_route` batches to GSP-RM.
pub const fn gr_info_max_size() -> usize {
    0x3a
}

/// `NV2080_CTRL_GPU_INFO_MAX_LIST_SIZE`: the longest GPU_GET_INFO list, 0x46 in 580.178.04.
pub const fn gpu_info_max_list_size() -> usize {
    0x46
}

/// Parameter-block size of `NV0073_CTRL_CMD_SYSTEM_GET_ACTIVE` (`0x0073_010c`): `16` B on R580
/// (`580.178.04` `ctrl0073system.h:650-655`).
pub const SYSTEM_GET_ACTIVE_PARAM_SIZE: u32 = 16;

/// `RM_GSS_LEGACY_MASK` / `RM_GSS_LEGACY_MASK_PRIVILEGED` (interface/deprecated/rmapi_deprecated.h).
pub const GSS_LEGACY_MASK: u32 = 0x8000;
pub const GSS_LEGACY_MASK_PRIVILEGED: u32 = 0xc000;
/// `RMAPI_PARAM_COPY_MAX_PARAMS_SIZE` and its privileged variant (inc/kernel/rmapi/param_copy.h).
pub const PARAM_COPY_MAX: u32 = 2 * 1024 * 1024;
pub const PARAM_COPY_MAX_PRIVILEGED: u32 = 32 * 1024 * 1024;

/// True when `cmd` has both bits of `RM_GSS_LEGACY_MASK_PRIVILEGED` (`0xc000`) set.
/// Stock RM (`RmGssLegacyRpcCmd`, 580.178.04 & 620.73.04) refuses every such command to
/// non-admin callers with `INSUFFICIENT_PERMISSIONS` before export-table lookup.
#[inline]
pub const fn gss_legacy_privileged(cmd: u32) -> bool {
    (cmd & GSS_LEGACY_MASK_PRIVILEGED) == GSS_LEGACY_MASK_PRIVILEGED
}

#[cfg(test)]
#[path = "abi_tests.rs"]
mod tests;
