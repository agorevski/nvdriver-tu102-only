//! RM User Shared Data (RUSD, `RM_USER_SHARED_DATA`) buffer of a GPU run by GSP-RM 580, as the stock kernel-side RM
//! keeps it (`src/kernel/gpu/gpu_user_shared_data.c` of 580.178.04).
//!
//! One read-only system-memory buffer per GPU (`gpuCreateRusdMemory_IMPL`, from `memmgrStateInitLocked`):
//! `sizeof(NV00DE_SHARED_DATA)` bytes, cached, zeroed, handed to GSP-RM with
//! `NV2080_CTRL_CMD_INTERNAL_INIT_USER_SHARED_DATA` (`{ bInit = TRUE, physAddr }`), followed by
//! `NV2080_CTRL_CMD_INTERNAL_USER_SHARED_DATA_SET_DATA_POLL` with an empty mask and the default interval
//! (`_gpushareddataInitPollingFrequency`). GSP-RM then writes the polled data into it.
//! `gpuDestroyRusdMemory_IMPL` sends the init control with `bInit = FALSE` before GSP-RM unloads.
//!
//! nvdriver's `0xde` objects do not map this buffer (580 userspace keeps nvdriver's own `0xde` path), so no
//! object poll state is kept here: the table holds the per-GPU buffers and the retired ones GSP-RM may still write.

use crate::rmapi::memory::OsToken;
use crate::rmapi::slab::{DefaultAlloc, RmAlloc, Slab};
use crate::rmapi::status;
use nv_rs_abi::NvStatus;

/// `NV2080_CTRL_CMD_INTERNAL_INIT_USER_SHARED_DATA` (0x2080_0afe).
pub const fn cmd_init_user_shared_data() -> u32 {
    0x2080_0afe
}
/// `NV2080_CTRL_CMD_INTERNAL_USER_SHARED_DATA_SET_DATA_POLL` (0x2080_0aff).
pub const fn cmd_set_data_poll() -> u32 {
    0x2080_0aff
}
/// `sizeof(NV00DE_SHARED_DATA)` in 580.178.04 (and 580.196.07) (`cl00de.h`, `[A]`).
pub const SHARED_DATA_BYTES_580: usize = 2608;
/// The pages behind a buffer.
pub const fn buffer_pages() -> u64 {
    (SHARED_DATA_BYTES_580 as u64).div_ceil(0x1000)
}

/// `NV_REG_STR_RM_RUSD_POLLING_INTERVAL_DEFAULT` (Linux) and `_TESLA` (`nvrm_registry.h`: 500, 100).
pub const fn poll_interval_default_ms() -> u32 {
    500
}
pub const fn poll_interval_tesla_ms() -> u32 {
    100
}

/// Both internal parameter blocks are 16 bytes (`NvBool` + `NV_DECLARE_ALIGNED(NvU64)`, and `NvU64` + `NvU32`
/// padded to 8).
pub const INTERNAL_PARAMS_BYTES: usize = 16;

/// `NV2080_CTRL_INTERNAL_INIT_USER_SHARED_DATA_PARAMS`: `bInit` at 0, `physAddr` at 8.
pub fn init_params(init: bool, phys_addr: u64) -> [u8; INTERNAL_PARAMS_BYTES] {
    let mut p = [0u8; INTERNAL_PARAMS_BYTES];
    p[0] = u8::from(init);
    p[8..16].copy_from_slice(&phys_addr.to_le_bytes());
    p
}

/// `NV2080_CTRL_INTERNAL_USER_SHARED_DATA_SET_DATA_POLL_PARAMS`: `polledDataMask` at 0, `pollIntervalMs` at 8.
pub fn set_data_poll_params(req: PollRequest) -> [u8; INTERNAL_PARAMS_BYTES] {
    let mut p = [0u8; INTERNAL_PARAMS_BYTES];
    p[0..8].copy_from_slice(&req.mask.to_le_bytes());
    p[8..12].copy_from_slice(&req.interval_ms.to_le_bytes());
    p
}

/// What GSP-RM is asked to poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PollRequest {
    pub mask: u64,
    pub interval_ms: u32,
}

/// A GPU's buffer (`pGpu->userSharedData`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Buffer {
    pub gpu: u32,
    pub pages: OsToken,
    /// `defaultPollingIntervalMs`: what the first poll request after a link asks for.
    pub default_interval_ms: u32,
}

pub struct Table<A: RmAlloc = DefaultAlloc> {
    buffers: Slab<Buffer, 0, A>,
    /// `(gpu, pages)` of buffers whose GPU went while GSP-RM could still write them: never released (a leaked
    /// page set is safe, a reused one is not), so no memory object or export that maps them frees them either.
    retired: Slab<(u32, OsToken), 0, A>,
}

impl<A: RmAlloc> Default for Table<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: RmAlloc> Table<A> {
    pub const fn new() -> Self {
        Self {
            buffers: Slab::new(),
            retired: Slab::new(),
        }
    }

    pub fn buffer(&self, gpu: u32) -> Option<Buffer> {
        self.buffers
            .iter()
            .flatten()
            .find(|b| b.gpu == gpu)
            .copied()
    }

    /// Whether `pages` is `gpu`'s buffer, live or retired (objects that map it never release it).
    pub fn is_buffer(&self, gpu: u32, pages: OsToken) -> bool {
        self.buffers
            .iter()
            .flatten()
            .any(|b| b.gpu == gpu && b.pages == pages)
            || self
                .retired
                .iter()
                .flatten()
                .any(|&(g, p)| g == gpu && p == pages)
    }

    /// A buffer taken with [`Self::take_buffer`] that GSP-RM may still write: kept out of every release path.
    /// `false` when there is no room to remember it (the caller then must not free it either).
    pub fn retire(&mut self, gpu: u32, pages: OsToken) -> bool {
        self.retired.insert((gpu, pages)).is_some()
    }

    /// The GPU's buffer leaves the live table while GSP-RM may still write it: it is retired first and only then
    /// taken, so it is never in neither table. Without room to retire it the live record stays (still the buffer
    /// for every release path; a new buffer for the GPU is then refused). `true` when it was retired.
    pub fn retire_buffer(&mut self, gpu: u32) -> bool {
        let Some(b) = self.buffer(gpu) else {
            return false;
        };
        if !self.retire(gpu, b.pages) {
            return false;
        }
        let _ = self.take_buffer(gpu);
        true
    }

    /// The buffer `gpuCreateRusdMemory_IMPL` made for `gpu`; `tesla` is the GPU's `bIsTesla` branding
    /// (`_gpushareddataInitPollingFrequency`: 100 ms for Tesla boards, otherwise the 500 ms default).
    pub fn add_buffer(&mut self, gpu: u32, pages: OsToken, tesla: bool) -> Result<(), NvStatus> {
        if self.buffer(gpu).is_some() {
            return Err(status::INVALID_STATE);
        }
        let interval = if tesla {
            poll_interval_tesla_ms()
        } else {
            poll_interval_default_ms()
        };
        self.buffers
            .insert(Buffer {
                gpu,
                pages,
                default_interval_ms: interval,
            })
            .map(|_| ())
            .ok_or(status::INSUFFICIENT_RESOURCES)
    }

    /// The GPU went: its buffer leaves the table, the caller releases the pages once nothing maps them.
    pub fn take_buffer(&mut self, gpu: u32) -> Option<Buffer> {
        let slot = self
            .buffers
            .iter()
            .position(|b| b.is_some_and(|b| b.gpu == gpu))?;
        self.buffers.clear_slot(slot)
    }
}

#[cfg(test)]
#[path = "rusd_tests.rs"]
mod tests;
