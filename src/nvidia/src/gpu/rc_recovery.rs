//! Robust Channel (RC) Xid codes, watchdog and PCIe AER constants, and the MIG
//! instance bookkeeping, matching NVIDIA 580.178.04 (`KernelRc` / `krcErrorSetNotifier`).

/// Standard NVIDIA Xid / `ROBUST_CHANNEL_*` error codes verified in 580.178.04
/// (`_nv036978rm`, `_nv037111rm`, `_nv041422rm`).
pub mod xid {
    pub const FIFO_METHOD_ERROR: u32 = 1;
    pub const FIFO_SW_METHOD_ERROR: u32 = 2;
    pub const GR_EXCEPTION: u32 = 13;
    pub const FIFO_MMU_FAULT: u32 = 31;
    pub const PBDMA_ERROR: u32 = 32;
    pub const RESET_CHANNEL_VERIF_ERROR: u32 = 43;
    pub const PREEMPTIVE_REMOVAL: u32 = 45;
    pub const DOUBLE_BIT_ECC: u32 = 48;
    /// `_nv036978rm`: `0x3f` ("Row Remapper: New row ... marked for remapping, reset gpu to activate.")
    pub const ROW_REMAPPER_EVENT: u32 = 63;
    /// `_nv037111rm`: `0x40` ("Row Remapper Error: Unable to remap row - No available reserved rows.")
    pub const ROW_REMAPPER_FAILURE: u32 = 64;
    pub const GR_CLASS_ERROR: u32 = 69;
    pub const NVLINK_ERROR: u32 = 74;
    pub const GPU_FALLEN_OFF_BUS: u32 = 79;
    pub const HIGH_SINGLE_BIT_ECC: u32 = 92;
    /// `_nv041422rm`: `0x5e` (Contained ECC / GSP-RISCV fatal containment error).
    pub const CONTAINED_ERROR: u32 = 94;
    pub const UNCONTAINED_ERROR: u32 = 95;
}

/// Watchdog state-transition operations accepted by `_nv042163rm` (`param_3 = 10..=14`).
pub mod watchdog_op {}

// ============================================================================
// ECC Row-Remapping & InfoROM State Machine (580.178.04 `_nv036978rm`, `_nv037111rm`)
// ============================================================================

// ============================================================================
// PCIe AER Error Recovery (580.178.04 `_nv057411rm` `0x20801813` + PCIe AER)
// ============================================================================

/// Standard PCIe AER Uncorrectable Error Status bits (PCIe Cap `0x04`).
pub mod aer_uncorr {}

/// Standard PCIe AER Correctable Error Status bits (PCIe Cap `0x10`).
pub mod aer_corr {}

// ============================================================================
// MIG / SMC (`KMIGMGR`) Partitioning & Swizzle IDs (Ampere–Blackwell, GV100-faithful)
// ============================================================================

/// Standard NVIDIA MIG GPU Instance (GI) partition profiles (Ampere A100 / Hopper H100 / Blackwell B200).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MigGiProfile {
    /// Full GPU (`7g`, 1x span of 8 memory slices, swizzle ID 0).
    Profile7g = 0,
    /// Half GPU (`4g`, 4 memory slices, swizzle ID 1).
    Profile4g = 1,
    /// Half GPU (`3g`, 4 memory slices, swizzle IDs 1..=2).
    Profile3g = 2,
    /// Quarter GPU (`2g`, 2 memory slices, swizzle IDs 3..=6).
    Profile2g = 3,
    /// Eighth GPU (`1g`, 1 memory slice, swizzle IDs 7..=14).
    Profile1g = 4,
}

/// GPU Instance descriptor matching `KMIGMGR` `_nv041774rm` (`0x48`-byte table entry core fields).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MigGpuInstance {
    pub swizzle_id: u32,
    pub gi_id: u32,
    pub profile: u8,
    pub gpc_mask: u32,
    pub mem_slice_mask: u8,
    pub compute_instance_mask: u8,
    pub valid: bool,
}

/// Compute Instance (CI) descriptor inside a GPU Instance (`_nv057791rm` `0x208001a0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MigComputeInstance {
    pub ci_id: u32,
    pub gi_swizzle_id: u32,
    pub gpc_count: u8,
    pub gpc_mask: u32,
    pub valid: bool,
}

/// `KMIGMGR` state machine matching 580.178.04 `_nv041838rm` / `_nv041774rm` / `_nv057844rm`.
#[derive(Clone, Copy, Debug)]
pub struct KernelMigManager {
    /// Hardware MIG capability (`gpu + 0x92d`): `false` on GV100, `true` on Ampere+.
    pub hw_supported: bool,
    /// MIG mode enabled (`kmigmgr + 0x3eb0`).
    pub mig_enabled: bool,
    /// Static info initialized (`kmigmgr + 0x1e8 != NULL`).
    pub static_info_ready: bool,
    /// Active partition mask (`kmigmgr + 0x3eb8 != 0`).
    pub active_swizzle_mask: u64,
    /// Allocated memory-slice bitmask (bits 0..7 = 8 memory slices).
    pub used_mem_slices: u8,
    /// Up to 8 GPU Instances (matching `8 < uVar6` in `_nv057791rm`).
    pub instances: [MigGpuInstance; 8],
    pub instance_count: usize,
    /// Up to 8 Compute Instances.
    pub compute_instances: [MigComputeInstance; 8],
    pub ci_count: usize,
}

impl KernelMigManager {
    /// Hardware-faithful GV100 default: MIG unsupported & disabled.
    pub const fn gv100_disabled() -> Self {
        Self::new(false)
    }

    /// Creates a `KernelMigManager` for the given architecture capability.
    pub const fn new(hw_supported: bool) -> Self {
        Self {
            hw_supported,
            mig_enabled: false,
            static_info_ready: hw_supported,
            active_swizzle_mask: 0,
            used_mem_slices: 0,
            instances: [MigGpuInstance {
                swizzle_id: 0,
                gi_id: 0,
                profile: 0,
                gpc_mask: 0,
                mem_slice_mask: 0,
                compute_instance_mask: 0,
                valid: false,
            }; 8],
            instance_count: 0,
            compute_instances: [MigComputeInstance {
                ci_id: 0,
                gi_swizzle_id: 0,
                gpc_count: 0,
                gpc_mask: 0,
                valid: false,
            }; 8],
            ci_count: 0,
        }
    }

    /// Exact `_nv041838rm` (`kmigmgrIsMIGEnabled` / active check):
    /// returns `true` iff `hw_supported && mig_enabled && active_swizzle_mask != 0`.
    pub const fn is_mig_active(&self) -> bool {
        self.hw_supported && self.mig_enabled && self.active_swizzle_mask != 0
    }

    /// Returns `(mem_slice_mask, gpc_mask)` for a standard Ampere/Hopper swizzle ID (`0..=14`).
    pub const fn swizzle_id_resources(swizzle_id: u32) -> Option<(u8, u32)> {
        match swizzle_id {
            0 => Some((0xff, 0x7f)), // 7g: all 8 slices, 7 GPCs
            1 => Some((0x0f, 0x0f)), // 4g/3g lower half: slices 0..3, GPCs 0..3
            2 => Some((0xf0, 0x70)), // 3g upper half: slices 4..7, GPCs 4..6
            3 => Some((0x03, 0x03)), // 2g slot 0: slices 0..1, GPCs 0..1
            4 => Some((0x0c, 0x0c)), // 2g slot 1: slices 2..3, GPCs 2..3
            5 => Some((0x30, 0x30)), // 2g slot 2: slices 4..5, GPCs 4..5
            6 => Some((0xc0, 0x40)), // 2g slot 3: slices 6..7, GPC 6
            7..=14 => {
                let idx = swizzle_id - 7;
                let slice_bit = 1u8 << idx;
                let gpc_bit = if idx < 7 { 1u32 << idx } else { 0 };
                Some((slice_bit, gpc_bit))
            }
            _ => None,
        }
    }

    /// Enables MIG mode (returns `NV_ERR_NOT_SUPPORTED` `0x56` on GV100).
    pub fn set_mig_mode(&mut self, enable: bool) -> Result<(), u32> {
        if !self.hw_supported {
            return Err(0x56);
        }
        if !enable && self.instance_count != 0 {
            return Err(0x63); // NV_ERR_STATE_IN_USE
        }
        self.mig_enabled = enable;
        Ok(())
    }

    /// Creates a GPU Instance at `swizzle_id` with non-overlapping memory slices.
    pub fn create_gpu_instance(
        &mut self,
        swizzle_id: u32,
        profile: MigGiProfile,
    ) -> Result<MigGpuInstance, u32> {
        if !self.hw_supported || !self.mig_enabled {
            return Err(0x56);
        }
        if !self.static_info_ready {
            return Err(0x40);
        }
        if self.instance_count >= 8 {
            return Err(0x1a);
        }
        let Some((slice_mask, gpc_mask)) = Self::swizzle_id_resources(swizzle_id) else {
            return Err(0x1f);
        };
        if (self.used_mem_slices & slice_mask) != 0 {
            return Err(0x63); // NV_ERR_STATE_IN_USE (overlapping slice)
        }
        let mut slot_idx = None;
        let mut i = 0usize;
        while i < self.instances.len() {
            if !self.instances[i].valid {
                slot_idx = Some(i);
                break;
            }
            i += 1;
        }
        let Some(idx) = slot_idx else {
            return Err(0x1a);
        };
        let gi = MigGpuInstance {
            swizzle_id,
            gi_id: idx as u32,
            profile: profile as u8,
            gpc_mask,
            mem_slice_mask: slice_mask,
            compute_instance_mask: 0,
            valid: true,
        };
        self.instances[idx] = gi;
        self.instance_count += 1;
        self.used_mem_slices |= slice_mask;
        self.active_swizzle_mask |= 1u64 << swizzle_id;
        Ok(gi)
    }

    /// Exact `_nv041774rm` (`kmigmgrGetPartitionBySwizzleId`):
    /// returns `Err(0x40)` if static info not ready, `Ok(gi)` if found, `Err(0x57)` if not found.
    pub const fn get_partition_by_swizzle_id(
        &self,
        swizzle_id: u32,
    ) -> Result<MigGpuInstance, u32> {
        if !self.static_info_ready {
            return Err(0x40);
        }
        let mut i = 0usize;
        while i < self.instances.len() {
            if self.instances[i].valid && self.instances[i].swizzle_id == swizzle_id {
                return Ok(self.instances[i]);
            }
            i += 1;
        }
        Err(0x57) // NV_ERR_OBJECT_NOT_FOUND
    }

    /// Creates a Compute Instance inside an existing GPU Instance.
    pub fn create_compute_instance(
        &mut self,
        gi_swizzle_id: u32,
        gpc_count: u8,
    ) -> Result<MigComputeInstance, u32> {
        if !self.static_info_ready {
            return Err(0x40);
        }
        let mut gi_idx = None;
        let mut i = 0usize;
        while i < self.instances.len() {
            if self.instances[i].valid && self.instances[i].swizzle_id == gi_swizzle_id {
                gi_idx = Some(i);
                break;
            }
            i += 1;
        }
        let Some(gi_idx) = gi_idx else {
            return Err(0x57);
        };
        if self.ci_count >= self.compute_instances.len() || gpc_count == 0 {
            return Err(0x1f);
        }
        let gi = self.instances[gi_idx];
        let available_gpcs = gi.gpc_mask.count_ones() as u8;
        let mut used_gpcs = 0u8;
        let mut slot_idx = None;
        let mut j = 0usize;
        while j < self.compute_instances.len() {
            let c = self.compute_instances[j];
            if c.valid && c.gi_swizzle_id == gi_swizzle_id {
                used_gpcs = used_gpcs.saturating_add(c.gpc_count);
            } else if !c.valid && slot_idx.is_none() {
                slot_idx = Some(j);
            }
            j += 1;
        }
        if used_gpcs.saturating_add(gpc_count) > available_gpcs {
            return Err(0x1a);
        }
        let Some(ci_slot) = slot_idx else {
            return Err(0x1a);
        };
        let ci = MigComputeInstance {
            ci_id: ci_slot as u32,
            gi_swizzle_id,
            gpc_count,
            gpc_mask: gi.gpc_mask,
            valid: true,
        };
        self.compute_instances[ci_slot] = ci;
        self.ci_count += 1;
        self.instances[gi_idx].compute_instance_mask |= 1u8 << ci_slot;
        Ok(ci)
    }

    /// Destroys a Compute Instance belonging to `gi_swizzle_id`.
    pub fn destroy_compute_instance(&mut self, gi_swizzle_id: u32, ci_id: u32) -> Result<(), u32> {
        let mut found = None;
        let mut i = 0usize;
        while i < self.compute_instances.len() {
            let c = self.compute_instances[i];
            if c.valid && c.gi_swizzle_id == gi_swizzle_id && c.ci_id == ci_id {
                found = Some(i);
                break;
            }
            i += 1;
        }
        let Some(ci_slot) = found else {
            return Err(0x57);
        };
        self.compute_instances[ci_slot].valid = false;
        self.ci_count = self.ci_count.saturating_sub(1);
        let mut g = 0usize;
        while g < self.instances.len() {
            if self.instances[g].valid && self.instances[g].swizzle_id == gi_swizzle_id {
                self.instances[g].compute_instance_mask &= !(1u8 << ci_slot);
                break;
            }
            g += 1;
        }
        Ok(())
    }

    /// Destroys a GPU Instance by `swizzle_id` once all of its Compute Instances are gone.
    pub fn destroy_gpu_instance(&mut self, swizzle_id: u32) -> Result<(), u32> {
        let mut gi_idx = None;
        let mut i = 0usize;
        while i < self.instances.len() {
            if self.instances[i].valid && self.instances[i].swizzle_id == swizzle_id {
                gi_idx = Some(i);
                break;
            }
            i += 1;
        }
        let Some(idx) = gi_idx else {
            return Err(0x57);
        };
        if self.instances[idx].compute_instance_mask != 0 {
            return Err(0x63); // NV_ERR_STATE_IN_USE
        }
        let slice_mask = self.instances[idx].mem_slice_mask;
        self.instances[idx].valid = false;
        self.instance_count = self.instance_count.saturating_sub(1);
        self.used_mem_slices &= !slice_mask;
        self.active_swizzle_mask &= !(1u64 << swizzle_id);
        Ok(())
    }
}

// ============================================================================
// GPUDirect RDMA (`rm_p2p_get_pages` / `put_pages` / `dma_map_pages`) — UNLOCKED
// ============================================================================
