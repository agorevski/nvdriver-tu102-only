//! GV100 graphics engine and FECS registers, the GR idle wait, and the RC check whether
//! the faulting context may reset GR, as the runtime engine uses them (580.178.04
//! `nv-kernel.o_binary`).
use nv_rs_abi::NvStatus;

pub const GR_STATUS: u32 = 0x40_0700;
pub const GR_ACTIVITY_PENDING: u32 = 0x40_060c;
pub const GR_CUR_CTX: u32 = 0x40_9b00;
pub const PMC_ENABLE: u32 = 0x200;
pub const PMC_ENABLE_GR: u32 = 1 << 12;

pub const FE_CTXSW_HALT_REG: u32 = 0x40_4154;
pub const GR_CLK_GATE_CTRL: u32 = 0x40_0088;

pub const FECS_METHOD_PUSH: u32 = 0x40_9504;
pub const FECS_MAILBOX0: u32 = 0x40_9800;

pub const FECS_METHOD_SAVE: u32 = 0x01;
pub const FECS_METHOD_BIND: u32 = 0x03;
pub const FECS_METHOD_GOLDEN_SAVE: u32 = 0x09;

pub const TIMEOUT: NvStatus = NvStatus(0x65);

pub(crate) const MAX_POLLS: u32 = 200_000;

/// Register and delay provider for golden context creation.
pub trait Io {
    fn read32(&mut self, offset: u32) -> u32;
    /// Non-latching diagnostic register read (defaults to [`Self::read32`]).
    /// Implementations that latch operational I/O errors override this so post-step
    /// diagnostic sampling does not reject an otherwise successful golden save.
    fn read32_diag(&mut self, offset: u32) -> u32 {
        self.read32(offset)
    }
    fn write32(&mut self, offset: u32, value: u32);
    fn delay_us(&mut self, microseconds: u32);
}

/// Whether RC may reset GR, given `fecs_cur_ctx` (0x409b00, laid out as
/// [`inst_block_word`]: valid bit 31, pointer 27:0). `is_faulting_context` says whether an
/// instance address belongs to the faulting TSG (any member channel can be the one FECS
/// loaded). When another group's valid context is resident, the faulting one was already
/// switched out; a reset would drop the resident context of another client without a save.
pub fn rc_may_reset_gr(fecs_cur_ctx: u32, is_faulting_context: impl Fn(u64) -> bool) -> bool {
    fecs_cur_ctx & 0x8000_0000 == 0
        || is_faulting_context(u64::from(fecs_cur_ctx & 0x0fff_ffff) << 12)
}

pub use super::bar0_poll::is_pri_fault_word as is_pri_error;

/// Polls GR until idle (`_nv033729rm` core check: `0x400700`, `0x409b00`, `0x200`, `0x40060c`).
pub fn wait_gr_idle<I: Io>(io: &mut I) -> NvStatus {
    for _ in 0..MAX_POLLS {
        // Check PMC_ENABLE_GR before reading PGRAPH registers: when GR is held in
        // reset (e.g. Maxwell GM108 teardown/suspend), GR_STATUS and GR_CUR_CTX
        // return 0xbadf_1100 (PRI_ERROR) and would falsely report TIMEOUT.
        let pmc = io.read32(PMC_ENABLE);
        if is_pri_error(pmc) {
            return TIMEOUT;
        }
        if (pmc & PMC_ENABLE_GR) == 0 {
            return NvStatus::OK;
        }
        let status = io.read32(GR_STATUS);
        let cur = io.read32(GR_CUR_CTX);
        if is_pri_error(status) || is_pri_error(cur) {
            return TIMEOUT;
        }
        if (cur & 0x8000_0000) == 0 {
            return NvStatus::OK;
        }
        let pending = io.read32(GR_ACTIVITY_PENDING);
        if is_pri_error(pending) {
            return TIMEOUT;
        }
        if (pending & 1) == 0 {
            return NvStatus::OK;
        }
        io.delay_us(1);
    }
    TIMEOUT
}
