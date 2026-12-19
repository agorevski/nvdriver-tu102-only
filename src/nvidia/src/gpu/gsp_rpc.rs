//! GSP-RM RPC message header (`_nv054965rm` / `_nv054967rm`) and message queue
//! element framing (`GSP_MSG_QUEUE_ELEMENT`) for Turing/Ampere/Ada/Hopper/Blackwell.
//!
//! Zero-allocation, `no_std`, bounds-checked wire encoding/decoding matching
//! `nv-kernel.o_binary` (580.178.04).
use crate::le::idx;
use nv_rs_abi::NvStatus;

/// `rpc_message_header_v` byte size (`0x20`).
pub const RPC_HEADER_BYTES: usize = 0x20;
/// `header_version` written by `_nv054965rm` (`3 << 24`).
pub const RPC_HEADER_VERSION: u32 = 0x0300_0000;
/// `signature` written by `_nv054965rm` (`"VRPC"` little-endian).
pub const RPC_SIGNATURE: u32 = 0x4350_5256;
/// Sentinel stored in `rpc_result` and `rpc_result_private` before dispatch.
pub const RPC_RESULT_SENTINEL: u32 = 0xffff_ffff;

/// `GSP_MSG_QUEUE_ELEMENT` header size (`0x30` bytes: 16B `authTagBuffer`, 16B `aadBuffer`,
/// 4B `checkSum`, 4B `seqNum`, 4B `elemCount`, 4B `reserved`; verified in `_nv000343rm`
/// and `_nv000342rm` `[A]`).
pub const MSG_ELEM_HEADER_BYTES: usize = 0x30;
/// Maximum `rpc_message_header_v.length` accepted by `_nv000343rm` / `_nv000342rm` (`0xffd0`,
/// so `MSG_ELEM_HEADER_BYTES + rpc.length <= 0x10000` = 64 KiB = 16 pages `[A]`).
pub const RPC_MAX_LENGTH: usize = 0xffd0;
/// GSP-RM queue element page stride (`4 KiB`).
pub const MSG_PAGE_BYTES: usize = 0x1000;

/// GSP-RM wire protocol ABI version (`R580` = 580.178.04 legacy 0x30 XOR-checksum framing;
/// `R620` = 620.70.06 MCTP + NVDM + GMCAPI framing from `message_queue_priv.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GspAbiVersion {
    /// NVIDIA 580.178.04 (`0x30`-byte `GSP_MSG_QUEUE_ELEMENT` with XOR-fold checksum).
    R580,
    /// NVIDIA 620.70.06 (MCTP + NVDM transport header, optional 16B CC AEAD tag, GMCAPI + vGPU RPC).
    R620,
}

/// Default GSP-RM ABI for Turing–Blackwell–Rubin (`620.70.06`).
pub const DEFAULT_GSP_ABI: GspAbiVersion = GspAbiVersion::R620;

impl GspAbiVersion {
    /// Parses the `gsp_abi` module parameter, which takes only `580` or `620`.
    ///
    /// Anything else is rejected rather than coerced: the value selects how bytes
    /// are framed on the GSP queues, so a typo must not silently switch protocols.
    pub const fn from_module_param(value: u32) -> Option<Self> {
        match value {
            580 => Some(Self::R580),
            620 => Some(Self::R620),
            _ => None,
        }
    }
}

/// 620.70.06 MCTP/NVDM framing constants (`mctp_format.h`, `nvdm_format.h`, `message_queue_priv.h`).
pub const MCTP_MAGIC: u32 = 0x4d43_5450; // "MCTP"
pub const MCTP_MAGIC_SEEN: u32 = 0x5345_454e; // "SEEN"
pub const MCTP_HEADER_VERSION_1: u32 = 0x1;
pub const MCTP_MSG_HEADER_TYPE_VENDOR_PCI: u32 = 0x7e;
pub const MCTP_MSG_HEADER_VENDOR_ID_NV: u32 = 0x10de;
pub const NVDM_TYPE_RM_RPC: u8 = 0x25;
pub const NVDM_TYPE_GMCAPI: u8 = 0x26;
/// `GSP_MSG_QUEUE_ELEMENT_SIZE_NO_ENCRYPTION` (`16B MCTP/NVDM + 8B nvdmPayloadSize/reserved = 24B`).
pub const MSG_ELEM_HDR_620_NO_ENC: usize = 0x18;
/// `GSP_MSG_QUEUE_ELEMENT_SIZE_WITH_ENCRYPTION` (`24B + 16B authTag = 40B`).
pub const MSG_ELEM_HDR_620_WITH_ENC: usize = 0x28;
/// `GSP_MSG_QUEUE_ELEMENT_ENCRYPTION_OFFSET` (`+0x20`, start of encrypted region).
pub const MSG_ELEM_620_ENC_OFFSET: usize = 0x20;
/// `queueElementSizeMax` (`RM_PAGE_SIZE * 16`, `gspMsgQueueInit` in `message_queue_cpu.c`): one queue
/// element is at most 64 KiB.
pub const MSG_ELEM_MAX_BYTES: usize = 0x1_0000;
/// Largest `rpc_message_header_v.length` a plaintext 620 element carries: `gspMsgQueueGetMaxRpcSize`
/// with `GSP_MSG_QUEUE_ELEMENT_SIZE_NO_ENCRYPTION` (`0x10000 - 0x18 = 0xffe8`).
pub const RPC_MAX_LENGTH_620: usize = MSG_ELEM_MAX_BYTES - MSG_ELEM_HDR_620_NO_ENC;
/// Largest RPC an encrypted 620 element carries (`0x10000 - 0x28 = 0xffd8`): `GspMsgQueueSendCommand`
/// compares `queueElementHdrSize + size` against `queueElementSizeMax` for the header size in use.
pub const RPC_MAX_LENGTH_620_ENCRYPTED: usize = MSG_ELEM_MAX_BYTES - MSG_ELEM_HDR_620_WITH_ENC;
/// `sizeof(GMCAPI_HEADER)` (`0x28` = 40 bytes: `command`, `size`, `sequence`, `union`, `reserved[5]`).
pub const GMCAPI_HEADER_BYTES: usize = 0x28;
pub const GMCAPI_HEADER_COMMAND_ID_MASK: u32 = 0x00ff_ffff;
pub const GMCAPI_HEADER_COMMAND_FLAGS_RESPONSE: u32 = 0x0100_0000;

/// Exact 615/620 `GMCAPI_COMMANDS` IDs (`gmcapi_table.h`).
pub mod gmcapi_cmd {
    // Category 0x01: GSP_MGMT
    pub const GSP_INIT: u32 = 0x0001_0001;
    pub const EXEC_GENERIC_BOOTLOADER: u32 = 0x0001_0002;
    pub const EXEC_HS_BINARY: u32 = 0x0001_0003;
    pub const GSP_SUSPEND: u32 = 0x0001_0004;
    pub const GSP_RESUME_DONE: u32 = 0x0001_0005;
    // Category 0x03: SCHED
    pub const SCHED_CONTROL: u32 = 0x0003_0001;
    pub const SCHED_RC_DONE: u32 = 0x0003_0002;
    pub const SCHED_RC_RECOVER_RUNLIST: u32 = 0x0003_0003;
    // Category 0x04: MEMORY_MGMT
    pub const MMU_FAULT_QUEUED: u32 = 0x0004_0001;
    // Category 0x05: GR (620+)
    pub const GR_GET_GOLDEN_CTX_IMAGE_INFO: u32 = 0x0005_0001;
    pub const GR_COPY_GOLDEN_CTX_IMAGE: u32 = 0x0005_0002;
}

/// Exact `mctpCreateTransportHeader(som, eom, seid, deid, seq)` (`mctp_format.h:82`).
#[inline]
pub const fn mctp_create_transport_header(som: u8, eom: u8, seid: u8, deid: u8, seq: u8) -> u32 {
    (MCTP_HEADER_VERSION_1 & 0xf)
        | (((deid as u32) & 0xff) << 8)
        | (((seid as u32) & 0xff) << 16)
        | (((seq as u32) & 0x3) << 28)
        | (((eom as u32) & 0x1) << 30)
        | (((som as u32) & 0x1) << 31)
}

/// Exact `mctpCreateNvdmHeader(nvdmType)` (`mctp_format.h:112`).
#[inline]
pub const fn mctp_create_nvdm_header(nvdm_type: u8) -> u32 {
    (MCTP_MSG_HEADER_TYPE_VENDOR_PCI & 0x7f)
        | ((MCTP_MSG_HEADER_VENDOR_ID_NV & 0xffff) << 8)
        | ((nvdm_type as u32) << 24)
}

/// Extracts `MCTP_HEADER_VERSION` (bits `3:0`).
#[inline]
pub const fn mctp_header_version(hdr: u32) -> u8 {
    (hdr & 0xf) as u8
}

/// Extracts `MCTP_MSG_HEADER_VENDOR_ID` (bits `23:8`).
#[inline]
pub const fn nvdm_header_vendor_id(hdr: u32) -> u16 {
    ((hdr >> 8) & 0xffff) as u16
}

/// Extracts `MCTP_MSG_HEADER_NVDM_TYPE` (bits `31:24`).
#[inline]
pub const fn nvdm_header_type(hdr: u32) -> u8 {
    ((hdr >> 24) & 0xff) as u8
}

/// Exact 580.178.04 & 620.70.06 `NV_VGPU_MSG_FUNCTION_*` IDs (`rpc_global_enums.h`).
pub mod func {
    pub const NOP: u32 = 0x00;
    pub const SET_GUEST_SYSTEM_INFO: u32 = 0x01;
    pub const ALLOC_ROOT: u32 = 0x02;
    pub const ALLOC_DEVICE: u32 = 0x03;
    pub const ALLOC_MEMORY: u32 = 0x04;
    pub const ALLOC_CTX_DMA: u32 = 0x05;
    pub const ALLOC_CHANNEL_DMA: u32 = 0x06;
    pub const MAP_MEMORY: u32 = 0x07;
    pub const BIND_CTX_DMA: u32 = 0x08;
    pub const ALLOC_OBJECT: u32 = 0x09;
    pub const FREE: u32 = 0x0a;
    pub const LOG: u32 = 0x0b;
    pub const ALLOC_VIDMEM: u32 = 0x0c;
    pub const UNMAP_MEMORY: u32 = 0x0d;
    pub const MAP_MEMORY_DMA: u32 = 0x0e;
    pub const UNMAP_MEMORY_DMA: u32 = 0x0f;
    pub const ALLOC_SUBDEVICE: u32 = 0x13;
    pub const DUP_OBJECT: u32 = 0x15;
    pub const IDLE_CHANNELS: u32 = 0x16;
    pub const UNLOADING_GUEST_DRIVER: u32 = 0x2f;
    pub const GET_GSP_STATIC_INFO: u32 = 0x41;
    pub const UPDATE_BAR_PDE: u32 = 0x46;
    pub const CONTINUATION_RECORD: u32 = 0x47;
    pub const GSP_SET_SYSTEM_INFO: u32 = 0x48;
    pub const SET_REGISTRY: u32 = 0x49;
    pub const GSP_INIT_POST_OBJGPU: u32 = 0x4a;
    pub const SUBDEV_EVENT_SET_NOTIFICATION: u32 = 0x4b;
    pub const GSP_RM_CONTROL: u32 = 0x4c;
    pub const GSP_RM_ALLOC: u32 = 0x67;
    // 620.70.06 additions (`rpc_global_enums.h`):
    pub const INIT_GSP_TRACE_CRASH_BUFFER: u32 = 228;
    pub const CTRL_GPU_SET_MIGRATION_BLOCK: u32 = 229;
    pub const CTRL_FIFO_VGPU_SWRUNLIST_SUBMIT: u32 = 230;
    pub const CTRL_FIFO_VGPU_SWRUNLIST_CHANNEL_UPDATE: u32 = 231;
    pub const SEND_GUEST_STUN_COMPLETION: u32 = 232;
    pub const NUM_FUNCTIONS_620: u32 = 233;
}

/// Exact 580.178.04 & 620.70.06 `NV_VGPU_MSG_EVENT_*` IDs (`rpc_global_enums.h`).
pub mod event {
    pub const FIRST_EVENT: u32 = 0x1000;
    pub const GSP_INIT_DONE: u32 = 0x1001;
    pub const GSP_RUN_CPU_SEQUENCER: u32 = 0x1002;
    pub const POST_EVENT: u32 = 0x1003;
    pub const RC_TRIGGERED: u32 = 0x1004;
    pub const MMU_FAULT_QUEUED: u32 = 0x1005;
    pub const OS_ERROR_LOG: u32 = 0x1006;
    pub const UCODE_LIBOS_PRINT: u32 = 0x100c;
    pub const GSP_LOCKDOWN_NOTICE: u32 = 0x101c;
    pub const GSP_POST_NOCAT_RECORD: u32 = 0x1020;
    pub const FECS_ERROR: u32 = 0x1021;
    pub const RECOVERY_ACTION: u32 = 0x1022;
    pub const TRIGGER_BUGCHECK: u32 = 0x1023;
    pub const NUM_EVENTS: u32 = 0x1024;
    // 620.70.06 additions (`rpc_global_enums.h`):
    pub const BIND_BAR2: u32 = 0x1024;
    pub const FORCED_DRIVER_SHUTDOWN: u32 = 0x1025;
    pub const GSP_LOAD_EXEC_GENERIC_BOOTLOADER: u32 = 0x1026;
    pub const GSP_LOAD_EXEC_HS_BINARY: u32 = 0x1027;
    pub const UPDATE_GRID_DISPLAYLESS_PARAMS: u32 = 0x1028;
    pub const PMU_HALTED: u32 = 0x1029;
    pub const ECC_POSSIBLE_ERR_FAST_PATH: u32 = 0x102a;
    pub const NVLINK_TRAFFIC_QUIESCE_NOTIFY: u32 = 0x102b;
    pub const GPU_GFM_STATE_CHANGE: u32 = 0x102c;
    pub const NVLINK_ABM_FABRIC_HEALTH_MASK_UPDATE: u32 = 0x102d;
    pub const NUM_EVENTS_620: u32 = 0x102e;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    BufferTooSmall,
    BadVersion,
    BadSignature,
    BadLength,
    BadChecksum,
    QueueFull,
    StaleMessage,
}

/// Exact 32-byte `rpc_message_header_v` initialized by `_nv054965rm` / `_nv054967rm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RpcHeader {
    pub header_version: u32,
    pub signature: u32,
    pub length: u32,
    pub function: u32,
    pub rpc_result: u32,
    pub rpc_result_private: u32,
    pub sequence: u32,
    pub cpu_rm_gfid: u32,
}

impl RpcHeader {
    /// Constructs a new outbound RPC header matching `_nv054965rm`.
    pub const fn request(function: u32, payload_bytes: u32, sequence: u32, gfid: u32) -> Self {
        Self {
            header_version: RPC_HEADER_VERSION,
            signature: RPC_SIGNATURE,
            length: payload_bytes.saturating_add(RPC_HEADER_BYTES as u32),
            function,
            rpc_result: RPC_RESULT_SENTINEL,
            rpc_result_private: RPC_RESULT_SENTINEL,
            sequence,
            cpu_rm_gfid: gfid,
        }
    }

    /// Constructs an outbound `CONTINUATION_RECORD` (`0x47`) header matching stock `rpc.c`
    /// `_issueRpcLarge` (`portMemSet(pVgpuRpcHeader, 0, sizeof(rpc_message_header_v))` followed
    /// by `header_version`, `signature`, `length`, `function = CONTINUATION_RECORD`, `sequence`).
    pub const fn continuation(payload_bytes: u32, sequence: u32) -> Self {
        Self {
            header_version: RPC_HEADER_VERSION,
            signature: RPC_SIGNATURE,
            length: payload_bytes.saturating_add(RPC_HEADER_BYTES as u32),
            function: func::CONTINUATION_RECORD,
            rpc_result: 0,
            rpc_result_private: 0,
            sequence,
            cpu_rm_gfid: 0,
        }
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<(), Error> {
        if out.len() < RPC_HEADER_BYTES {
            return Err(Error::BufferTooSmall);
        }
        out[0..4].copy_from_slice(&self.header_version.to_le_bytes());
        out[4..8].copy_from_slice(&self.signature.to_le_bytes());
        out[8..12].copy_from_slice(&self.length.to_le_bytes());
        out[12..16].copy_from_slice(&self.function.to_le_bytes());
        out[16..20].copy_from_slice(&self.rpc_result.to_le_bytes());
        out[20..24].copy_from_slice(&self.rpc_result_private.to_le_bytes());
        out[24..28].copy_from_slice(&self.sequence.to_le_bytes());
        out[28..32].copy_from_slice(&self.cpu_rm_gfid.to_le_bytes());
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < RPC_HEADER_BYTES {
            return Err(Error::BufferTooSmall);
        }
        let rd =
            |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
        let hdr = Self {
            header_version: rd(0),
            signature: rd(4),
            length: rd(8),
            function: rd(12),
            rpc_result: rd(16),
            rpc_result_private: rd(20),
            sequence: rd(24),
            cpu_rm_gfid: rd(28),
        };
        if hdr.header_version != RPC_HEADER_VERSION {
            return Err(Error::BadVersion);
        }
        if hdr.signature != RPC_SIGNATURE {
            return Err(Error::BadSignature);
        }
        if (hdr.length as usize) < RPC_HEADER_BYTES {
            return Err(Error::BadLength);
        }
        Ok(hdr)
    }

    pub const fn status(&self) -> NvStatus {
        NvStatus(self.rpc_result)
    }
}

/// 40-byte `GMCAPI_HEADER` (`gmcapi_base.h`, 620.70.06).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GmcApiHeader {
    pub command: u32,
    pub size: u32,
    pub sequence: u64,
    /// `max_response_size` on requests; `NV_STATUS` on responses.
    pub param: u32,
}

impl GmcApiHeader {
    pub const fn request(command: u32, size: u32, sequence: u64, max_response_size: u32) -> Self {
        Self {
            command: command & GMCAPI_HEADER_COMMAND_ID_MASK,
            size,
            sequence,
            param: max_response_size,
        }
    }

    pub const fn response(command: u32, size: u32, sequence: u64, status: u32) -> Self {
        Self {
            command: (command & GMCAPI_HEADER_COMMAND_ID_MASK)
                | GMCAPI_HEADER_COMMAND_FLAGS_RESPONSE,
            size,
            sequence,
            param: status,
        }
    }

    pub const fn is_response(&self) -> bool {
        (self.command & GMCAPI_HEADER_COMMAND_FLAGS_RESPONSE) != 0
    }

    pub const fn command_id(&self) -> u32 {
        self.command & GMCAPI_HEADER_COMMAND_ID_MASK
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<(), Error> {
        if out.len() < GMCAPI_HEADER_BYTES {
            return Err(Error::BufferTooSmall);
        }
        out[0x00..0x04].copy_from_slice(&self.command.to_le_bytes());
        out[0x04..0x08].copy_from_slice(&self.size.to_le_bytes());
        out[0x08..0x10].copy_from_slice(&self.sequence.to_le_bytes());
        out[0x10..0x14].copy_from_slice(&self.param.to_le_bytes());
        for b in &mut out[0x14..GMCAPI_HEADER_BYTES] {
            *b = core::hint::black_box(0);
        }
        Ok(())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < GMCAPI_HEADER_BYTES {
            return Err(Error::BufferTooSmall);
        }
        Ok(Self {
            command: u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            size: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            sequence: u64::from_le_bytes([
                bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14],
                bytes[15],
            ]),
            param: u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
        })
    }
}

/// Packs a 620.70.06 MCTP+NVDM `GSP_MSG_QUEUE_ELEMENT` frame carrying a vGPU RPC
/// (`NVDM_TYPE_RM_RPC = 0x25`), matching `GspMsgQueueSendCommand` (`message_queue_cpu.c:483`).
pub fn pack_message_620(
    frame: &mut [u8],
    nvdm_type: u8,
    rpc: &RpcHeader,
    payload: &[u8],
    encrypted: bool,
    auth_tag: Option<&[u8; 16]>,
) -> Result<(usize, u32), Error> {
    let hdr_bytes = if encrypted {
        MSG_ELEM_HDR_620_WITH_ENC
    } else {
        MSG_ELEM_HDR_620_NO_ENC
    };
    let rpc_len = rpc.length as usize;
    let rpc_max = if encrypted {
        RPC_MAX_LENGTH_620_ENCRYPTED
    } else {
        RPC_MAX_LENGTH_620
    };
    if !(RPC_HEADER_BYTES..=rpc_max).contains(&rpc_len) {
        return Err(Error::BadLength);
    }
    if rpc_len != RPC_HEADER_BYTES + payload.len() {
        return Err(Error::BufferTooSmall);
    }
    let total = hdr_bytes.checked_add(rpc_len).ok_or(Error::BadLength)?;
    let elem_count = total.div_ceil(MSG_PAGE_BYTES) as u32;
    let mctp_payload_size = if encrypted {
        (elem_count as usize) * MSG_PAGE_BYTES
    } else {
        total
    };
    if frame.len() < total {
        return Err(Error::BufferTooSmall);
    }
    for b in &mut frame[..hdr_bytes] {
        *b = core::hint::black_box(0);
    }
    frame[0x00..0x04].copy_from_slice(&MCTP_MAGIC.to_le_bytes());
    frame[0x04..0x08].copy_from_slice(&(mctp_payload_size as u32).to_le_bytes());
    frame[0x08..0x0c].copy_from_slice(&mctp_create_transport_header(1, 1, 0, 0, 0).to_le_bytes());
    frame[0x0c..0x10].copy_from_slice(&mctp_create_nvdm_header(nvdm_type).to_le_bytes());
    if encrypted {
        if let Some(tag) = auth_tag {
            for (dst, &src) in frame[0x10..0x20].iter_mut().zip(tag.iter()) {
                *dst = core::hint::black_box(src);
            }
        }
        frame[0x20..0x24].copy_from_slice(&(rpc_len as u32).to_le_bytes());
        frame[0x24..0x28].copy_from_slice(&0u32.to_le_bytes());
    } else {
        frame[0x10..0x14].copy_from_slice(&(rpc_len as u32).to_le_bytes());
        frame[0x14..0x18].copy_from_slice(&0u32.to_le_bytes());
    }
    rpc.encode(&mut frame[hdr_bytes..hdr_bytes + RPC_HEADER_BYTES])?;
    for (dst, &src) in frame[hdr_bytes + RPC_HEADER_BYTES..total]
        .iter_mut()
        .zip(payload.iter())
    {
        *dst = core::hint::black_box(src);
    }
    Ok((total, elem_count))
}

/// Validates and unpacks a 620.70.06 MCTP+NVDM `GSP_MSG_QUEUE_ELEMENT` frame carrying
/// a vGPU RPC (`NVDM_TYPE_RM_RPC`), matching `GspMsgQueueReceiveStatus` (`message_queue_cpu.c:634`).
pub fn unpack_message_620(frame: &[u8], encrypted: bool) -> Result<(u8, RpcHeader, &[u8]), Error> {
    let hdr_bytes = if encrypted {
        MSG_ELEM_HDR_620_WITH_ENC
    } else {
        MSG_ELEM_HDR_620_NO_ENC
    };
    if frame.len() < hdr_bytes + RPC_HEADER_BYTES {
        return Err(Error::BufferTooSmall);
    }
    let magic = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
    if magic == MCTP_MAGIC_SEEN {
        return Err(Error::StaleMessage);
    }
    if magic != MCTP_MAGIC {
        return Err(Error::BadSignature);
    }
    let mctp_payload_size = u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]) as usize;
    let mctp_hdr = u32::from_le_bytes([frame[8], frame[9], frame[10], frame[11]]);
    let nvdm_hdr = u32::from_le_bytes([frame[12], frame[13], frame[14], frame[15]]);
    if mctp_header_version(mctp_hdr) != MCTP_HEADER_VERSION_1 as u8 {
        return Err(Error::BadVersion);
    }
    if nvdm_header_vendor_id(nvdm_hdr) != MCTP_MSG_HEADER_VENDOR_ID_NV as u16 {
        return Err(Error::BadSignature);
    }
    if mctp_payload_size < hdr_bytes || mctp_payload_size > frame.len() {
        return Err(Error::BadLength);
    }
    let nvdm_size_off = if encrypted { 0x20 } else { 0x10 };
    let nvdm_size = u32::from_le_bytes([
        frame[nvdm_size_off],
        frame[nvdm_size_off + 1],
        frame[nvdm_size_off + 2],
        frame[nvdm_size_off + 3],
    ]) as usize;
    let rpc = RpcHeader::decode(&frame[hdr_bytes..])?;
    let rpc_len = rpc.length as usize;
    let rpc_max = if encrypted {
        RPC_MAX_LENGTH_620_ENCRYPTED
    } else {
        RPC_MAX_LENGTH_620
    };
    if !(RPC_HEADER_BYTES..=rpc_max).contains(&rpc_len) || rpc_len > nvdm_size {
        return Err(Error::BadLength);
    }
    let total = hdr_bytes.checked_add(rpc_len).ok_or(Error::BadLength)?;
    if total > frame.len() {
        return Err(Error::BadLength);
    }
    Ok((
        nvdm_header_type(nvdm_hdr),
        rpc,
        &frame[hdr_bytes + RPC_HEADER_BYTES..total],
    ))
}

/// Fixed header byte size of `GSP_RM_CONTROL` (`func::GSP_RM_CONTROL = 0x4c`, `_nv054869rm`).
pub const RM_CONTROL_HEADER_BYTES: usize = 0x28;
/// Fixed header byte size of `GSP_RM_ALLOC` (`func::GSP_RM_ALLOC = 0x67`, `_nv054866rm`).
pub const RM_ALLOC_HEADER_BYTES: usize = 0x20;
/// Fixed payload byte size of `FREE` (`func::FREE = 0x0a`, `_nv054889rm`).
pub const FREE_PAYLOAD_BYTES: usize = 0x10;
/// Fixed payload byte size of `DUP_OBJECT` (`func::DUP_OBJECT = 0x15`, `_nv054887rm`).
pub const DUP_OBJECT_PAYLOAD_BYTES: usize = 0x1c;

/// Encodes a fixed header of little-endian `u32` fields followed by `params`.
/// The last field is the header's `params_size`. Byte loops keep the kernel
/// object free of `memcpy`/`memset`.
fn encode_header(
    fields: &[u32],
    params: &[u8],
    out: &mut [u8],
    header_bytes: usize,
) -> Result<usize, Error> {
    let total = header_bytes
        .checked_add(params.len())
        .ok_or(Error::BadLength)?;
    if out.len() < total || fields.last().copied().unwrap_or(0) as usize != params.len() {
        return Err(Error::BufferTooSmall);
    }
    idx::zero(&mut out[..header_bytes]);
    for (i, &field) in fields.iter().enumerate() {
        idx::put_u32(out, i * 4, field);
    }
    idx::copy(&mut out[header_bytes..total], params);
    Ok(total)
}

/// Decodes a fixed header and returns its fields and the bounded body. The last
/// field is the header's `params_size`.
fn decode_header<'a, const N: usize>(
    bytes: &'a [u8],
    header_bytes: usize,
    fields: &mut [u32; N],
) -> Result<&'a [u8], Error> {
    if bytes.len() < header_bytes {
        return Err(Error::BufferTooSmall);
    }
    for (i, field) in fields.iter_mut().enumerate() {
        let o = i * 4;
        *field = u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    }
    let total = header_bytes
        .checked_add(fields[N - 1] as usize)
        .ok_or(Error::BadLength)?;
    if total > bytes.len() {
        return Err(Error::BadLength);
    }
    Ok(&bytes[header_bytes..total])
}

/// Exact 40-byte `rpc_gsp_rm_control_v03_00` header (`_nv054869rm` `[A]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RmControlHeader {
    pub client: u32,      // +0x00 (RPC +0x20)
    pub object: u32,      // +0x04 (RPC +0x24)
    pub cmd: u32,         // +0x08 (RPC +0x28)
    pub status: u32,      // +0x0c (RPC +0x2c)
    pub params_size: u32, // +0x10 (RPC +0x30)
}

impl RmControlHeader {
    pub fn encode(&self, params: &[u8], out: &mut [u8]) -> Result<usize, Error> {
        encode_header(
            &[
                self.client,
                self.object,
                self.cmd,
                self.status,
                self.params_size,
            ],
            params,
            out,
            RM_CONTROL_HEADER_BYTES,
        )
    }

    pub fn decode(bytes: &[u8]) -> Result<(Self, &[u8]), Error> {
        let mut f = [0u32; 5];
        let body = decode_header(bytes, RM_CONTROL_HEADER_BYTES, &mut f)?;
        Ok((
            Self {
                client: f[0],
                object: f[1],
                cmd: f[2],
                status: f[3],
                params_size: f[4],
            },
            body,
        ))
    }
}

/// Exact 32-byte `rpc_gsp_rm_alloc_v03_00` header (`_nv054866rm` `[A]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RmAllocHeader {
    pub client: u32,      // +0x00 (RPC +0x20)
    pub parent: u32,      // +0x04 (RPC +0x24)
    pub object: u32,      // +0x08 (RPC +0x28)
    pub class: u32,       // +0x0c (RPC +0x2c)
    pub status: u32,      // +0x10 (RPC +0x30)
    pub params_size: u32, // +0x14 (RPC +0x34)
}

impl RmAllocHeader {
    pub fn encode(&self, params: &[u8], out: &mut [u8]) -> Result<usize, Error> {
        encode_header(
            &[
                self.client,
                self.parent,
                self.object,
                self.class,
                self.status,
                self.params_size,
            ],
            params,
            out,
            RM_ALLOC_HEADER_BYTES,
        )
    }

    pub fn decode(bytes: &[u8]) -> Result<(Self, &[u8]), Error> {
        let mut f = [0u32; 6];
        let body = decode_header(bytes, RM_ALLOC_HEADER_BYTES, &mut f)?;
        Ok((
            Self {
                client: f[0],
                parent: f[1],
                object: f[2],
                class: f[3],
                status: f[4],
                params_size: f[5],
            },
            body,
        ))
    }
}

/// Fixed header byte size of `ALLOC_MEMORY` (`func::ALLOC_MEMORY = 0x04`, `_nv054409rm`).
pub const ALLOC_MEMORY_HEADER_BYTES: usize = 0x38;

/// Exact `ALLOC_MEMORY` (`func::ALLOC_MEMORY = 0x04`) header matching `_nv054409rm` + `_nv013889rm` `[A]`.
///
/// Wire layout (payload after `0x20` RPC header):
/// - `+0x00`: `client`, `+0x04`: `device`, `+0x08`: `memory`, `+0x0c`: `class`
/// - `+0x10`: `flags`, `+0x14`: `pte_adjust`, `+0x18`: `format`, `+0x20`: `length` (u64)
/// - `+0x28`: `page_count` (u32)
/// - `+0x30`: `pte_desc` (`+0x30`: `idr_flags & 0xfc`, `+0x32`: `num_ptes: u16`, `+0x38..`: `[u64; page_count]` PFNs `pa >> 12`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocMemoryHeader {
    pub client: u32,
    pub device: u32,
    pub memory: u32,
    pub class: u32,
    pub flags: u32,
    pub pte_adjust: u32,
    pub format: u32,
    pub length: u64,
    pub page_count: u32,
}

impl AllocMemoryHeader {
    /// Encodes header + PTE descriptor + `page_addrs` (physical addresses shifted right by 12,
    /// matching `_nv013889rm` `*(u64*)(pbVar5 + i*8 + 8) = pa[i] >> 12`).
    pub fn encode(&self, page_addrs: &[u64], out: &mut [u8]) -> Result<usize, Error> {
        if self.page_count as usize != page_addrs.len() || page_addrs.len() > u16::MAX as usize {
            return Err(Error::BadLength);
        }
        let pte_bytes = page_addrs.len().checked_mul(8).ok_or(Error::BadLength)?;
        let total = ALLOC_MEMORY_HEADER_BYTES
            .checked_add(pte_bytes)
            .ok_or(Error::BadLength)?;
        if out.len() < total {
            return Err(Error::BufferTooSmall);
        }
        idx::zero(&mut out[..ALLOC_MEMORY_HEADER_BYTES]);
        idx::put_u32(out, 0x00, self.client);
        idx::put_u32(out, 0x04, self.device);
        idx::put_u32(out, 0x08, self.memory);
        idx::put_u32(out, 0x0c, self.class);
        idx::put_u32(out, 0x10, self.flags);
        idx::put_u32(out, 0x14, self.pte_adjust);
        idx::put_u32(out, 0x18, self.format);
        idx::put_u64(out, 0x20, self.length);
        idx::put_u32(out, 0x28, self.page_count);
        // PTE descriptor at +0x30 (RPC +0x50): idr=0 (& 0xfc), numPtes at +0x32 (u16).
        let num_ptes = (page_addrs.len() as u16).to_le_bytes();
        out[0x32] = num_ptes[0];
        out[0x33] = num_ptes[1];
        for (i, &pa) in page_addrs.iter().enumerate() {
            idx::put_u64(out, ALLOC_MEMORY_HEADER_BYTES + i * 8, pa >> 12);
        }
        Ok(total)
    }

    pub fn decode(bytes: &[u8]) -> Result<(Self, usize), Error> {
        if bytes.len() < ALLOC_MEMORY_HEADER_BYTES {
            return Err(Error::BufferTooSmall);
        }
        let hdr = Self {
            client: idx::u32(bytes, 0x00),
            device: idx::u32(bytes, 0x04),
            memory: idx::u32(bytes, 0x08),
            class: idx::u32(bytes, 0x0c),
            flags: idx::u32(bytes, 0x10),
            pte_adjust: idx::u32(bytes, 0x14),
            format: idx::u32(bytes, 0x18),
            length: idx::u64(bytes, 0x20),
            page_count: idx::u32(bytes, 0x28),
        };
        let num_ptes = u16::from_le_bytes([bytes[0x32], bytes[0x33]]) as usize;
        let total = ALLOC_MEMORY_HEADER_BYTES
            .checked_add(num_ptes.checked_mul(8).ok_or(Error::BadLength)?)
            .ok_or(Error::BadLength)?;
        if total > bytes.len() {
            return Err(Error::BadLength);
        }
        Ok((hdr, num_ptes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_header_matches_nv054965rm_layout() {
        let hdr = RpcHeader::request(0xcc, 0x40, 7, 0);
        let mut buf = [0u8; RPC_HEADER_BYTES];
        hdr.encode(&mut buf).unwrap();
        assert_eq!(
            u32::from_le_bytes(buf[0..4].try_into().unwrap()),
            0x0300_0000
        );
        assert_eq!(
            u32::from_le_bytes(buf[4..8].try_into().unwrap()),
            0x4350_5256
        );
        assert_eq!(u32::from_le_bytes(buf[8..12].try_into().unwrap()), 0x60);
        assert_eq!(u32::from_le_bytes(buf[12..16].try_into().unwrap()), 0xcc);
        assert_eq!(
            u32::from_le_bytes(buf[16..20].try_into().unwrap()),
            0xffff_ffff
        );
        assert_eq!(
            u32::from_le_bytes(buf[20..24].try_into().unwrap()),
            0xffff_ffff
        );
        assert_eq!(RpcHeader::decode(&buf).unwrap(), hdr);
    }

    #[test]
    fn gsp_rm_control_and_alloc_payload_codecs_match_580_offsets() {
        let ctrl = RmControlHeader {
            client: 0xc1d0_0001,
            object: 0x0002_0001,
            cmd: 0x2080_1701,
            status: 0,
            params_size: 4,
        };
        let mut buf = [0u8; 64];
        let n = ctrl.encode(&[0xaa, 0xbb, 0xcc, 0xdd], &mut buf).unwrap();
        assert_eq!(n, RM_CONTROL_HEADER_BYTES + 4);
        let (dec, body) = RmControlHeader::decode(&buf[..n]).unwrap();
        assert_eq!(dec, ctrl);
        assert_eq!(body, &[0xaa, 0xbb, 0xcc, 0xdd]);

        let alloc = RmAllocHeader {
            client: 0xc1d0_0001,
            parent: 0x0001_0001,
            object: 0x0002_0001,
            class: 0x2080,
            status: 0,
            params_size: 4,
        };
        let n2 = alloc.encode(&[1, 2, 3, 4], &mut buf).unwrap();
        assert_eq!(n2, RM_ALLOC_HEADER_BYTES + 4);
        let (dec2, body2) = RmAllocHeader::decode(&buf[..n2]).unwrap();
        assert_eq!(dec2, alloc);
        assert_eq!(body2, &[1, 2, 3, 4]);
    }

    #[test]
    fn alloc_memory_header_codec_matches_580_offsets() {
        let mut buf = [0u8; 1024];

        // ALLOC_MEMORY (0x04, 0x38 + N*8 bytes, _nv054409rm + _nv013889rm)
        let pages = [0x0000_0001_2345_6000u64, 0x0000_0001_2345_7000u64];
        let amem = AllocMemoryHeader {
            client: 0xc1d0_0001,
            device: 0x0001_0001,
            memory: 0x0002_0001,
            class: 0x003e,
            flags: 0x100,
            pte_adjust: 0,
            format: 0,
            length: 0x2000,
            page_count: 2,
        };
        let n = amem.encode(&pages, &mut buf).unwrap();
        assert_eq!(n, ALLOC_MEMORY_HEADER_BYTES + 16);
        let (dec_amem, num_ptes) = AllocMemoryHeader::decode(&buf[..n]).unwrap();
        assert_eq!(dec_amem, amem);
        assert_eq!(num_ptes, 2);
        assert_eq!(idx::u64(&buf, 0x38), 0x0012_3456);
        assert_eq!(idx::u64(&buf, 0x40), 0x0012_3457);
    }

    #[test]
    fn continuation_header_matches_stock_rpc_c() {
        let hdr = RpcHeader::continuation(0x1234, 99);
        let mut raw = [0xffu8; RPC_HEADER_BYTES];
        hdr.encode(&mut raw).unwrap();
        let dec = RpcHeader::decode(&raw).unwrap();
        assert_eq!(dec.header_version, RPC_HEADER_VERSION);
        assert_eq!(dec.signature, RPC_SIGNATURE);
        assert_eq!(dec.length, RPC_HEADER_BYTES as u32 + 0x1234);
        assert_eq!(dec.function, func::CONTINUATION_RECORD);
        assert_eq!(dec.rpc_result, 0);
        assert_eq!(dec.rpc_result_private, 0);
        assert_eq!(dec.sequence, 99);
        assert_eq!(dec.cpu_rm_gfid, 0);
    }

    #[test]
    fn gsp_abi_module_param_accepts_580_and_620_only() {
        assert_eq!(
            GspAbiVersion::from_module_param(580),
            Some(GspAbiVersion::R580)
        );
        assert_eq!(
            GspAbiVersion::from_module_param(620),
            Some(GspAbiVersion::R620)
        );
        // Everything that is not 580 used to select R620 silently.
        assert_eq!(GspAbiVersion::from_module_param(0), None);
        assert_eq!(GspAbiVersion::from_module_param(1), None);
        assert_eq!(GspAbiVersion::from_module_param(62_073), None);
        assert_eq!(GspAbiVersion::from_module_param(u32::MAX), None);
        // The module default stays 620.70.06 framing.
        assert_eq!(DEFAULT_GSP_ABI, GspAbiVersion::R620);
    }

    #[test]
    fn gsp_620_mctp_nvdm_gmcapi_wire_parity() {
        // Exact mctp_format.h + nvdm_format.h + message_queue_priv.h bitfields.
        let mctp_hdr = mctp_create_transport_header(1, 1, 0, 0, 0);
        assert_eq!(mctp_hdr, 0xc000_0001);
        assert_eq!(mctp_header_version(mctp_hdr), 1);

        let nvdm_rpc = mctp_create_nvdm_header(NVDM_TYPE_RM_RPC);
        assert_eq!(nvdm_rpc, 0x2510_de7e);
        assert_eq!(nvdm_header_vendor_id(nvdm_rpc), 0x10de);
        assert_eq!(nvdm_header_type(nvdm_rpc), 0x25);

        let nvdm_gmc = mctp_create_nvdm_header(NVDM_TYPE_GMCAPI);
        assert_eq!(nvdm_gmc, 0x2610_de7e);

        // Plaintext pack/unpack round-trip.
        let rpc = RpcHeader::request(func::GSP_RM_CONTROL, 8, 7, 0);
        let body = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
        let mut frame = [0u8; 4096];
        let (total, elems) =
            pack_message_620(&mut frame, NVDM_TYPE_RM_RPC, &rpc, &body, false, None).unwrap();
        assert_eq!(total, MSG_ELEM_HDR_620_NO_ENC + RPC_HEADER_BYTES + 8);
        assert_eq!(elems, 1);
        let (ty, dec_rpc, dec_body) = unpack_message_620(&frame, false).unwrap();
        assert_eq!(ty, NVDM_TYPE_RM_RPC);
        assert_eq!(dec_rpc, rpc);
        assert_eq!(dec_body, &body);

        // Stale "SEEN" magic detection.
        frame[0..4].copy_from_slice(&MCTP_MAGIC_SEEN.to_le_bytes());
        assert_eq!(unpack_message_620(&frame, false), Err(Error::StaleMessage));

        // Encrypted (CC) pack/unpack round-trip with 16B authTag and 4 KiB mctpPayloadSize.
        let tag = [0xa5u8; 16];
        let mut enc_frame = [0u8; 4096];
        let (enc_total, enc_elems) = pack_message_620(
            &mut enc_frame,
            NVDM_TYPE_RM_RPC,
            &rpc,
            &body,
            true,
            Some(&tag),
        )
        .unwrap();
        assert_eq!(enc_total, MSG_ELEM_HDR_620_WITH_ENC + RPC_HEADER_BYTES + 8);
        assert_eq!(enc_elems, 1);
        assert_eq!(
            u32::from_le_bytes([enc_frame[4], enc_frame[5], enc_frame[6], enc_frame[7]]),
            4096
        );
        assert_eq!(&enc_frame[0x10..0x20], &tag);
        let (ty2, dec_rpc2, dec_body2) = unpack_message_620(&enc_frame, true).unwrap();
        assert_eq!(ty2, NVDM_TYPE_RM_RPC);
        assert_eq!(dec_rpc2, rpc);
        assert_eq!(dec_body2, &body);

        // GMCAPI_HEADER 40-byte encode/decode.
        let gmc_req = GmcApiHeader::request(gmcapi_cmd::GSP_INIT, 128, 0x1234_5678, 512);
        let mut gmc_buf = [0u8; GMCAPI_HEADER_BYTES];
        gmc_req.encode(&mut gmc_buf).unwrap();
        let gmc_dec = GmcApiHeader::decode(&gmc_buf).unwrap();
        assert_eq!(gmc_dec, gmc_req);
        assert!(!gmc_dec.is_response());
        assert_eq!(gmc_dec.command_id(), gmcapi_cmd::GSP_INIT);

        let gmc_rsp = GmcApiHeader::response(gmcapi_cmd::GSP_INIT, 64, 0x1234_5678, 0);
        assert!(gmc_rsp.is_response());
        assert_eq!(gmc_rsp.command_id(), gmcapi_cmd::GSP_INIT);
    }

    #[test]
    fn gsp_620_rpc_limit_fills_one_64k_element() {
        // `gspMsgQueueGetMaxRpcSize`: 0x10000 - 0x18 plaintext (0x10000 - 0x28 encrypted).
        assert_eq!(RPC_MAX_LENGTH_620, 0xffe8);
        assert_eq!(RPC_MAX_LENGTH_620_ENCRYPTED, 0xffd8);

        let payload_len = RPC_MAX_LENGTH_620 - RPC_HEADER_BYTES;
        let body = [0x3cu8; RPC_MAX_LENGTH_620 - RPC_HEADER_BYTES];
        let rpc = RpcHeader::request(func::GSP_RM_CONTROL, payload_len as u32, 1, 0);
        let mut frame = [0u8; MSG_ELEM_MAX_BYTES];
        let (total, elems) =
            pack_message_620(&mut frame, NVDM_TYPE_RM_RPC, &rpc, &body, false, None).unwrap();
        assert_eq!(total, MSG_ELEM_MAX_BYTES);
        assert_eq!(elems, 16);
        assert!(unpack_message_620(&frame, false).is_ok());

        let over = RpcHeader::request(func::GSP_RM_CONTROL, (payload_len + 1) as u32, 1, 0);
        let body = [0x3cu8; RPC_MAX_LENGTH_620 - RPC_HEADER_BYTES + 1];
        let mut frame = [0u8; MSG_ELEM_MAX_BYTES + 1];
        assert_eq!(
            pack_message_620(&mut frame, NVDM_TYPE_RM_RPC, &over, &body, false, None),
            Err(Error::BadLength)
        );
    }

    #[test]
    fn gsp_rm_headers_reject_bad_sizes_and_short_bodies() {
        let ctrl = RmControlHeader {
            client: 1,
            object: 2,
            cmd: 3,
            status: 0,
            params_size: 4,
        };
        let mut buf = [0u8; 64];
        assert_eq!(
            ctrl.encode(&[1, 2, 3], &mut buf),
            Err(Error::BufferTooSmall)
        );
        assert_eq!(
            ctrl.encode(&[1, 2, 3, 4], &mut [0u8; 8]),
            Err(Error::BufferTooSmall)
        );
        assert_eq!(
            RmControlHeader::decode(&[0u8; 8]),
            Err(Error::BufferTooSmall)
        );
        let mut short_body = [0u8; RM_CONTROL_HEADER_BYTES];
        idx::put_u32(&mut short_body, 0x10, 16);
        assert_eq!(RmControlHeader::decode(&short_body), Err(Error::BadLength));

        let alloc = RmAllocHeader {
            client: 1,
            parent: 2,
            object: 3,
            class: 4,
            status: 0,
            params_size: 2,
        };
        assert_eq!(alloc.encode(&[1], &mut buf), Err(Error::BufferTooSmall));
        assert_eq!(RmAllocHeader::decode(&[0u8; 4]), Err(Error::BufferTooSmall));
        let mut short_body = [0u8; RM_ALLOC_HEADER_BYTES];
        idx::put_u32(&mut short_body, 0x14, 16);
        assert_eq!(RmAllocHeader::decode(&short_body), Err(Error::BadLength));
    }
}
