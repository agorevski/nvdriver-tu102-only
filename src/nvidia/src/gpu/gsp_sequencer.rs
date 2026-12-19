//! GSP-RM CPU Sequencer (`GSP_RUN_CPU_SEQUENCER`, event `0x1002`) opcode stream
//! decoder and `RegisterIo` executor for Turing, Ampere, Ada, Hopper, and Blackwell.
//!
//! During GSP-RM boot (`BootPhase::RegistrySent`), GSP-RM sends a packed stream of
//! `GSP_SEQ_BUF_OPCODE_*` commands for the CPU host to execute privileged BAR0
//! register writes, read-modify-writes, polls, delays, and Falcon/RISC-V core
//! reset/start/halt/resume operations. The GA10x path (`kernel/ga10x_gsp.rs`) executes them.
use nv_rs_abi::NvStatus;

/// `GSP_SEQ_BUF_OPCODE` discriminants (`580.178.04` GSP-RM sequencer protocol, `_nv041260rm`).
pub mod opcode {
    pub const REG_WRITE: u32 = 0;
    pub const REG_MODIFY: u32 = 1;
    pub const REG_POLL: u32 = 2;
    pub const DELAY_US: u32 = 3;
    pub const REG_STORE: u32 = 4;
    pub const CORE_RESET: u32 = 5;
    pub const CORE_START: u32 = 6;
    pub const CORE_WAIT_FOR_HALT: u32 = 7;
    pub const CORE_RESUME: u32 = 8;
}

/// Decoded GSP CPU sequencer command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    RegWrite {
        addr: u32,
        val: u32,
    },
    RegModify {
        addr: u32,
        mask: u32,
        val: u32,
    },
    RegPoll {
        addr: u32,
        mask: u32,
        val: u32,
        timeout_us: u32,
        error: u32,
    },
    DelayUs {
        val: u32,
    },
    RegStore {
        addr: u32,
        index: u32,
    },
    CoreReset,
    CoreStart,
    CoreWaitForHalt,
    CoreResume,
}

impl Command {
    /// Returns the payload size in bytes (excluding the 4-byte opcode word).
    pub const fn payload_bytes(op: u32) -> Option<usize> {
        match op {
            opcode::REG_WRITE | opcode::REG_STORE => Some(8),
            opcode::REG_MODIFY => Some(12),
            opcode::REG_POLL => Some(20),
            opcode::DELAY_US => Some(4),
            opcode::CORE_RESET
            | opcode::CORE_START
            | opcode::CORE_WAIT_FOR_HALT
            | opcode::CORE_RESUME => Some(0),
            _ => None,
        }
    }

    /// Decodes one command from `bytes`, returning `(Command, bytes_consumed)`.
    ///
    /// Returns `NvStatus(0x25)` (`NV_ERR_INVALID_DATA`) on truncated streams matching `_nv041260rm`.
    pub fn decode(bytes: &[u8]) -> Result<(Self, usize), NvStatus> {
        if bytes.len() < 4 {
            return Err(NvStatus(0x25)); // NV_ERR_INVALID_DATA
        }
        let rd =
            |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let op = rd(0);
        let payload = Self::payload_bytes(op).ok_or(NvStatus::INVALID_ARGUMENT)?;
        let total = 4 + payload;
        if bytes.len() < total {
            return Err(NvStatus(0x25)); // NV_ERR_INVALID_DATA
        }
        let cmd = match op {
            opcode::REG_WRITE => Self::RegWrite {
                addr: rd(4),
                val: rd(8),
            },
            opcode::REG_MODIFY => Self::RegModify {
                addr: rd(4),
                mask: rd(8),
                val: rd(12),
            },
            opcode::REG_POLL => Self::RegPoll {
                addr: rd(4),
                mask: rd(8),
                val: rd(12),
                timeout_us: rd(16),
                error: rd(20),
            },
            opcode::DELAY_US => Self::DelayUs { val: rd(4) },
            opcode::REG_STORE => Self::RegStore {
                addr: rd(4),
                index: rd(8),
            },
            opcode::CORE_RESET => Self::CoreReset,
            opcode::CORE_START => Self::CoreStart,
            opcode::CORE_WAIT_FOR_HALT => Self::CoreWaitForHalt,
            opcode::CORE_RESUME => Self::CoreResume,
            _ => return Err(NvStatus::INVALID_ARGUMENT),
        };
        Ok((cmd, total))
    }
}
