//! TU102 (Turing, GSP-client) NVLink 2.2 bring-up: the internal `0x20800aXX` control codecs, the
//! core-library link state machine (OFF -> SAFE, token discovery, SAFE -> HS), peer link masks and
//! peer IDs, and the P2P caps that follow from a trained pair.
//!
//! Layouts come from the 580.95.05 internal NVLink headers and were cross-checked against the
//! stock 580.178.04 disassembly (`tu102-nvlink-rea-bringup.md`, `tu102-nvlink-rea-peer.md`). The
//! sequencer talks to GSP-RM only through [`GspNvlinkIssuer`], so one internal control at a time
//! is issued and the same sequence runs on the kernel GSP path and against a fake GSP in tests.
//!
//! The construct and load stage (device info, sync masks, link-state controls) runs before the
//! OFF -> SAFE sequence. Every value a control returns from GSP is checked; a zero, inconsistent
//! or failed reply keeps the PCIe path. Link discovery tokens are unique per link object, and the
//! local SID is 0.
//!
//! Not verified on silicon: the GSP-side register programming behind each control, the training
//! timing, and the stock ordering of PreInit against GSP boot. The poll bounds are the stock
//! core-library values, not measured ones.

use super::chip_arch::ArchFamily;
use super::nvlink::{NvlinkLiveLinkInfo, NvlinkProfile, NvlinkVersion};
use crate::le;
use core::sync::atomic::{AtomicU64, Ordering};
use nv_rs_abi::NvStatus;

/// `NV_ERR_INVALID_STATE`: the status `_nv042093rm` returns when a connected link is not active.
pub const TRAIN_FAILED: NvStatus = NvStatus(0x40);
/// `NV_ERR_INVALID_STATE`: a GSP reply the sequence cannot use (zero or inconsistent device data).
pub const BAD_REPLY: NvStatus = NvStatus(0x40);

/// Internal NVLink control IDs (`NV2080_CTRL_CMD_INTERNAL_NVLINK_*`).
pub mod cmd {
    pub const ENABLE_NVLINK_PEER: u32 = 0x2080_0a21;
    pub const UPDATE_CURRENT_CONFIG: u32 = 0x2080_0a78;
    pub const LINK_ACTIVE_STATUS: u32 = 0x2080_0a90;
    pub const UPDATE_PEER_LINK_MASK: u32 = 0x2080_0a7d;
    pub const UPDATE_LINK_CONNECTION: u32 = 0x2080_0a82;
    pub const ENABLE_LINKS_POST_TOPOLOGY: u32 = 0x2080_0a83;
    pub const PRE_SETUP_NVLINK_PEER: u32 = 0x2080_0a4e;
    pub const POST_SETUP_NVLINK_PEER: u32 = 0x2080_0a50;
    pub const CORE_CALLBACK: u32 = 0x2080_0a24;
    pub const GET_DEVICE_INFO: u32 = 0x2080_0a87;
    pub const IOCTRL_DEVICE_INFO: u32 = 0x2080_0a8e;
    pub const PROGRAM_LINK_SPEED: u32 = 0x2080_0a8f;
    pub const GET_NUM_ACTIVE_LINK_PER_IOCTRL: u32 = 0x2080_0ac7;
    /// Stock core-device register read sent right after `0x20800ac7`. Its name is not in the
    /// 580.95.05 headers.
    pub const CORE_REG_0AC8: u32 = 0x2080_0ac8;
    pub const PROGRAM_BUFFERREADY: u32 = 0x2080_0a64;
    /// Sent when every enabled link is active. Its name is not in the 580.95.05 headers.
    pub const LINK_STATE_0AAE: u32 = 0x2080_0aae;
    pub const SYNC_LINK_MASKS: u32 = 0x2080_3039;
    pub const ENABLE_LINKS: u32 = 0x2080_303a;
    pub const PROCESS_INIT_DISABLED: u32 = 0x2080_303b;
    /// `NV2080_CTRL_CMD_CE_UPDATE_CLASS_DB` (`stubbedCeMask` u32 out), sent by
    /// `kceUpdateClassDB` (`_nv039841rm`) around the PCE-LCE update.
    pub const CE_UPDATE_CLASS_DB: u32 = 0x2080_2a06;
    /// `NV2080_CTRL_CMD_CE_UPDATE_PCE_LCE_MAPPINGS_V2`, sent by `_nv039840rm`.
    pub const CE_UPDATE_PCE_LCE_MAPPINGS: u32 = 0x2080_2a0d;
    /// `NV2080_CTRL_CMD_CE_GET_CE_PCE_MASK`: stock drops its CPU-side cached reply of this control
    /// (`_nv054207rm(gpuInstance, 0x20802a02)`) right before it sends the PCE-LCE update.
    pub const CE_GET_CE_PCE_MASK: u32 = 0x2080_2a02;
}

/// Most NVLink links one GPU can have (Blackwell's 18 is the largest).
pub const MAX_LINKS: usize = 18;
/// `NV2080_CTRL_CMD_INTERNAL_NVLINK_CORE_CALLBACK` parameter block (`0x40` bytes).
pub const CALLBACK_BYTES: usize = 0x40;
/// `UPDATE_LINK_CONNECTION` parameter block (`0x28` bytes).
pub const LINK_CONNECTION_BYTES: usize = 0x28;
/// `UPDATE_PEER_LINK_MASK` parameter block (`0x10` bytes).
pub const PEER_LINK_MASK_BYTES: usize = 0x10;
/// `LINK_ACTIVE_STATUS` parameter block (`0x48` bytes): one status byte per link at `+5 + linkId`.
pub const LINK_ACTIVE_BYTES: usize = 0x48;
/// `GET_NVLINK_DEVICE_INFO` reply (`0x420` bytes): a `0x20`-byte header and up to 64 link entries
/// of `0x10` bytes. Too large for a stack frame, so the issuer supplies its storage.
pub const DEVICE_INFO_BYTES: usize = 0x420;
const DEVICE_LINK_HEADER: usize = 0x20;
const DEVICE_LINK_ENTRY: usize = 0x10;
const DEVICE_LINK_ENTRIES: usize = 64;
/// `SYNC_LINK_MASKS_AND_VBIOS_INFO` parameter block (`0xb0` bytes). Too large for a stack frame.
pub const SYNC_MASKS_BYTES: usize = 0xb0;
/// Zeroed buffer of the load-stage controls with no input (`issue_zeroed`), the largest of which is 0x20 bytes.
const MAX_ZEROED_BYTES: usize = 0x20;
/// Mask words of the VBIOS-disabled, init-disabled and initialized outputs of
/// `SYNC_LINK_MASKS_AND_VBIOS_INFO`.
const SYNC_OUT_VBIOS_MASK: usize = 0x70;
const SYNC_OUT_INIT_DISABLED_MASK: usize = 0x88;
const SYNC_OUT_INITIALIZED_MASK: usize = 0xa0;
/// Local SID the TU102 pass reports to the peer. Stock sends 0 on TU102 unless GSP reports one.
pub const TU102_LOCAL_SID: u64 = 0;

const SYNC_FLAG: bool = false;
const DL_POLL_ITERS: u32 = 70;
const SUBLINK_POLL_ITERS: u32 = 70;
const HS_POLL_ITERS: u32 = 7000;
const POLL_STEP_US: u32 = 1000;
const MAX_SAFE_RETRIES: u8 = 7;
/// Stock writes a link's token while its write count (`+0x6c`) is at most this.
const MAX_TOKEN_WRITES: u8 = 4;
const DEVICE_TYPE_GPU: u64 = 2;
const CONNECTED_LINK_FLAG: u8 = 1;

/// `NV2080_CTRL_INTERNAL_NVLINK_CALLBACK_TYPE_*`: the `type` byte of a core callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CallbackType {
    GetDlLinkMode = 0x00,
    SetDlLinkMode = 0x01,
    GetTlLinkMode = 0x02,
    SetTlLinkMode = 0x03,
    GetTxSublinkMode = 0x04,
    SetTxSublinkMode = 0x05,
    GetRxSublinkMode = 0x06,
    SetRxSublinkMode = 0x07,
    GetRxSublinkDetect = 0x08,
    SetRxSublinkDetect = 0x09,
    WriteDiscoveryToken = 0x0a,
    ReadDiscoveryToken = 0x0b,
    TrainingComplete = 0x0c,
    GetUphyLoad = 0x0d,
}

/// Data-link modes (`NV2080_CTRL_CMD_INTERNAL_NVLINK_CALLBACK_SET_DL_LINK_MODE`). Names follow
/// the public NVLink enums; the numbers are the stock core-library values.
pub mod dl {
    pub const OFF: u32 = 0;
    pub const HS: u32 = 1;
    pub const SAFE: u32 = 2;
    pub const PRE_HS: u32 = 0x0e;
    pub const ENABLE_PM: u32 = 0x08;
    pub const TRAFFIC_SETUP: u32 = 0x12;
}

/// Sublink (TX and RX) modes. `SAFE` is sublink mode 6 for both directions.
pub mod sublink {
    pub const TX_HS: u32 = 0;
    pub const RX_CAL: u32 = 8;
    pub const RX_INIT_TERM: u32 = 9;
    pub const TX_COMMON_MODE: u32 = 8;
    pub const TX_COMMON_MODE_DISABLE: u32 = 9;
    pub const TX_DATA_READY: u32 = 0x0a;
    pub const TX_PRBS_EN: u32 = 0x0c;
    pub const TX_POST_HS: u32 = 0x0d;
    pub const SAFE: u32 = 6;
    pub const OFF: u32 = 7;
}

/// Checks that `p` holds `n` bytes and zeroes them. Every encoder starts here, so a short buffer
/// is refused the same way everywhere.
fn sized_zeroed(p: &mut [u8], n: usize) -> NvStatus {
    if p.len() < n {
        return NvStatus::INVALID_ARGUMENT;
    }
    le::idx::zero(&mut p[..n]);
    NvStatus::OK
}

/// Writes the common header of a core callback: `linkId` at `+0`, `type` at `+8`, zero elsewhere.
fn put_callback_header(p: &mut [u8], link: u32, kind: CallbackType) -> NvStatus {
    let st = sized_zeroed(p, CALLBACK_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u32(p, 0, link);
    p[8] = kind as u8;
    NvStatus::OK
}

/// Encodes a `SET_*_MODE` callback: `mode` (u64) at `+0x10`, `bSync` at `+0x18`. `SET_DL` also
/// writes the same mode as a u32 at `+0x1c` (`linkMode`).
pub fn encode_set_mode(
    p: &mut [u8],
    link: u32,
    kind: CallbackType,
    mode: u32,
    sync: bool,
) -> NvStatus {
    let st = put_callback_header(p, link, kind);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u64(p, 0x10, u64::from(mode));
    p[0x18] = u8::from(sync);
    if kind == CallbackType::SetDlLinkMode {
        le::idx::put_u32(p, 0x1c, mode);
    }
    NvStatus::OK
}

/// Encodes a `SET_RX_SUBLINK_DETECT` callback (`bSync` at `+0x10`).
pub fn encode_set_rx_detect(p: &mut [u8], link: u32, sync: bool) -> NvStatus {
    let st = put_callback_header(p, link, CallbackType::SetRxSublinkDetect);
    if st == NvStatus::OK {
        p[0x10] = u8::from(sync);
    }
    st
}

/// Encodes `SET_DL_LINK_MODE(PRE_HS)` with the remote device type and DL version in the payload
/// (`+0x20`, `+0x24`).
pub fn encode_pre_hs(p: &mut [u8], link: u32, remote_device_type: u32, ipver: u32) -> NvStatus {
    let st = encode_set_mode(p, link, CallbackType::SetDlLinkMode, dl::PRE_HS, SYNC_FLAG);
    if st == NvStatus::OK {
        le::idx::put_u32(p, 0x20, remote_device_type);
        le::idx::put_u32(p, 0x24, ipver);
    }
    st
}

/// Encodes `WRITE_DISCOVERY_TOKEN` (`ipVerDlPl` at `+0x10`, `token` at `+0x18`) or, when
/// `write` is false, `READ_DISCOVERY_TOKEN` (the same layout; the token is the reply).
pub fn encode_discovery_token(
    p: &mut [u8],
    link: u32,
    write: bool,
    ipver: u32,
    token: u64,
) -> NvStatus {
    let kind = if write {
        CallbackType::WriteDiscoveryToken
    } else {
        CallbackType::ReadDiscoveryToken
    };
    let st = put_callback_header(p, link, kind);
    if st == NvStatus::OK {
        le::idx::put_u32(p, 0x10, ipver);
        le::idx::put_u64(p, 0x18, token);
    }
    st
}

/// Reads the mode reply of a `GET_DL_LINK_MODE` / `GET_TL_LINK_MODE` / `GET_RX_SUBLINK_DETECT`.
/// `None` when the reply is too short to hold it.
pub fn decode_mode_reply(p: &[u8]) -> Option<u32> {
    le::get::u32(p, 0x10)
}

/// Reads the `(sublinkMode, sublinkSubMode)` reply of a `GET_TX/RX_SUBLINK_MODE`. `None` when the
/// reply is too short to hold both.
pub fn decode_sublink_reply(p: &[u8]) -> Option<(u32, u32)> {
    Some((le::get::u32(p, 0x10)?, le::get::u32(p, 0x14)?))
}

/// Reads the token returned by `READ_DISCOVERY_TOKEN` (`+0x18`). `None` when the reply is too short.
pub fn decode_token_reply(p: &[u8]) -> Option<u64> {
    le::get::u64(p, 0x18)
}

/// Encodes `UPDATE_PEER_LINK_MASK` (`gpuInst` u32, `peerLinkMask` u64 at `+8`).
pub fn encode_peer_link_mask(p: &mut [u8], peer_inst: u32, mask: u64) -> NvStatus {
    let st = sized_zeroed(p, PEER_LINK_MASK_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u32(p, 0, peer_inst);
    le::idx::put_u64(p, 8, mask);
    NvStatus::OK
}

/// Encodes `ENABLE_NVLINK_PEER` (`peerMask` u32, `bEnable` u8 at `+4`).
pub fn encode_enable_peer(p: &mut [u8], peer_mask: u32, enable: bool) -> NvStatus {
    let st = sized_zeroed(p, 8);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u32(p, 0, peer_mask);
    p[4] = u8::from(enable);
    NvStatus::OK
}

/// Encodes `PRE_SETUP_NVLINK_PEER` (`peerId` u32, `peerLinkMask` u64, `bEgmPeer` and
/// `bNvswitchConn` u8 at `+0x10` and `+0x11`).
pub fn encode_pre_setup_peer(p: &mut [u8], peer_id: u32, peer_link_mask: u64) -> NvStatus {
    let st = sized_zeroed(p, 0x18);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u32(p, 0, peer_id);
    le::idx::put_u64(p, 8, peer_link_mask);
    NvStatus::OK
}

/// Encodes `POST_SETUP_NVLINK_PEER` (`peerMask` = `BIT(peerId)`).
pub fn encode_post_setup_peer(p: &mut [u8], peer_id: u32) -> NvStatus {
    if p.len() < 4 || peer_id >= 32 {
        return NvStatus::INVALID_ARGUMENT;
    }
    le::idx::put_u32(p, 0, 1u32 << peer_id);
    NvStatus::OK
}

/// Encodes `LINK_ACTIVE_STATUS` (`linkMask` u32 at `+0`, `bActiveOnly` at `+4`).
pub fn encode_link_active_query(p: &mut [u8], link_mask: u32, active_only: bool) -> NvStatus {
    let st = sized_zeroed(p, LINK_ACTIVE_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u32(p, 0, link_mask);
    p[4] = u8::from(active_only);
    NvStatus::OK
}

/// Whether `link` reported active in a `LINK_ACTIVE_STATUS` reply (one byte per link at `+5`).
pub fn decode_link_active(p: &[u8], link: u32) -> bool {
    p.get(5 + link as usize).is_some_and(|b| *b != 0)
}

/// Encodes `ENABLE_LINKS_POST_TOPOLOGY` (`linkMask` in, `initializedLinks` out at `+4`).
pub fn encode_enable_post_topology(p: &mut [u8], link_mask: u32) -> NvStatus {
    let st = sized_zeroed(p, 8);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u32(p, 0, link_mask);
    NvStatus::OK
}

/// Encodes `UPDATE_CURRENT_CONFIG` (no input; one output byte, `bNvlinkSysmemEnabled`).
pub fn encode_update_current_config(p: &mut [u8]) -> NvStatus {
    match p.first_mut() {
        Some(b) => {
            *b = 0;
            NvStatus::OK
        }
        None => NvStatus::INVALID_ARGUMENT,
    }
}

/// The remote end of a link, as the GPU's core library stores it (`remoteEndInfo`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteEnd {
    pub device_type: u64,
    pub chip_sid: u64,
    pub link_number: u32,
    pub pci: GpuPci,
}

/// PCI identity of a GPU. Peers are matched by domain, bus and device (function 0) only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuPci {
    pub domain: u32,
    pub bus: u8,
    pub device: u8,
    pub pci_device_id: u32,
}

impl GpuPci {
    pub fn same_dbdf(&self, other: &GpuPci) -> bool {
        self.domain == other.domain && self.bus == other.bus && self.device == other.device
    }
}

/// Per-link state the sequencer tracks. Field names follow the stock core-library offsets
/// (`+0x58` rx-detected, `+0x59` excluded, `+0x5a` safe timeout, `+0x64` retries, `+0x6c` token
/// writes), which the notes record by offset only, and the KernelNvlink per-link fields
/// (`KN+0x368 + i*0x78`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkCtl {
    pub link_id: u32,
    /// This link's discovery token (the stock core library uses the link's kernel address).
    pub token: u64,
    /// The local SID reported to the peer as `chip_sid` (0 on TU102 unless GSP reports one).
    pub local_sid: u64,
    /// Last DL mode a `GET_DL_LINK_MODE` returned. Stock keeps no such cache, so every decision
    /// stock takes on a DL mode reads it again; this value only feeds the OFF -> SAFE phases.
    pub dl: u32,
    pub tx: u32,
    pub rx: u32,
    pub rx_detected: bool,
    pub excluded: bool,
    /// Written like stock `+0x5a` by the SAFE settle step. Stock never reads it back.
    pub safe_timeout: bool,
    pub failed: bool,
    pub retries: u8,
    pub token_writes: u8,
    pub remote: Option<RemoteEnd>,
    pub active: bool,
    /// `laneRxdetStatusMask` (`KN.link+0x68`): the `+0x10` reply of the last
    /// `GET_RX_SUBLINK_DETECT`, sent back to GSP in `UPDATE_LINK_CONNECTION`.
    pub rxdet_lanes: u32,
    /// The link is in the device info's discovered mask (`KN+0x2f8`).
    pub discovered: bool,
    /// The link is enabled and registered with the core library (`KN+0x328`).
    pub enabled: bool,
    /// The link is in GSP's post-topology initialized mask (`KN+0x358`).
    pub post_topology: bool,
    /// The connection was reported to GSP (`remoteEndInfo.bConnected`, `KN.link+0x38`).
    pub connection_reported: bool,
    /// This link wrote the token its connection was found by, so it is the connection's end 0,
    /// the end that receives `SET_DL(HS)` in training.
    pub end0: bool,
}

impl LinkCtl {
    pub const fn new(link_id: u32, token: u64, local_sid: u64) -> Self {
        Self {
            link_id,
            token,
            local_sid,
            dl: dl::OFF,
            tx: 0,
            rx: 0,
            rx_detected: false,
            excluded: false,
            safe_timeout: false,
            failed: false,
            retries: 0,
            token_writes: 0,
            remote: None,
            active: false,
            rxdet_lanes: 0,
            discovered: false,
            enabled: false,
            post_topology: false,
            connection_reported: false,
            end0: false,
        }
    }

    /// A link takes part in training when it was detected and has not been excluded.
    fn trainable(&self) -> bool {
        self.rx_detected && !self.excluded
    }
}

/// Source of discovery tokens. Each call returns a value no earlier call returned, and the value is
/// never zero, so every link object gets a token unique for the life of the source.
#[derive(Debug, Default)]
pub struct DiscoveryTokens(AtomicU64);

impl DiscoveryTokens {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub fn fresh(&self) -> u64 {
        self.0.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    }
}

/// The link slots of one GPU: slot `i` is link `i`, with its discovery token and the TU102 SID.
pub fn link_slots<const N: usize>(tokens: [u64; N]) -> [LinkCtl; N] {
    let mut out = [LinkCtl::default(); N];
    for (i, (l, token)) in out.iter_mut().zip(tokens).enumerate() {
        *l = LinkCtl::new(i as u32, token, TU102_LOCAL_SID);
    }
    out
}

/// One internal NVLink control issued to this GPU's GSP-RM. `params` is both the input and the
/// reply buffer. `issue_block` covers a block too large for a stack frame: the issuer supplies
/// zeroed storage of `len` bytes, `encode` fills the input, and `decode` reads the reply only when
/// GSP-RM answers OK. `delay_us` bounds the poll loops between reads.
pub trait GspNvlinkIssuer {
    fn issue(&mut self, cmd: u32, params: &mut [u8]) -> NvStatus;
    fn issue_block(
        &mut self,
        cmd: u32,
        len: usize,
        encode: &mut dyn FnMut(&mut [u8]) -> NvStatus,
        decode: &mut dyn FnMut(&[u8]),
    ) -> NvStatus;
    fn delay_us(&mut self, us: u32);
}

/// One GPU's side of a bridged pair: its instance, PCI identity, GSP issuer and link state.
pub struct GpuEnd<'a> {
    pub inst: u32,
    pub pci: GpuPci,
    pub gsp: &'a mut dyn GspNvlinkIssuer,
    pub links: &'a mut [LinkCtl],
}

/// Reads a DL mode through `GET_DL_LINK_MODE` and caches it on the link.
fn get_dl(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = put_callback_header(&mut p, l.link_id, CallbackType::GetDlLinkMode);
    if st != NvStatus::OK {
        return st;
    }
    let st = gsp.issue(cmd::CORE_CALLBACK, &mut p);
    if st != NvStatus::OK {
        return st;
    }
    match decode_mode_reply(&p) {
        Some(mode) => {
            l.dl = mode;
            NvStatus::OK
        }
        None => BAD_REPLY,
    }
}

/// A fresh `GET_DL_LINK_MODE` read: the mode, or `None` when GSP did not answer one. Stock
/// decides on DL modes this way (`handlers+0x30` called at the point of the decision).
fn read_dl(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) -> Option<u32> {
    (get_dl(gsp, l) == NvStatus::OK).then_some(l.dl)
}

/// `SET_DL_LINK_MODE` (`_nv041938rm`). Like stock, nothing is cached on success: a later
/// decision on the DL mode reads it from GSP again.
fn set_dl(gsp: &mut dyn GspNvlinkIssuer, l: &LinkCtl, mode: u32) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = encode_set_mode(
        &mut p,
        l.link_id,
        CallbackType::SetDlLinkMode,
        mode,
        SYNC_FLAG,
    );
    if st != NvStatus::OK {
        return st;
    }
    gsp.issue(cmd::CORE_CALLBACK, &mut p)
}

fn set_tx(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl, mode: u32) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = encode_set_mode(
        &mut p,
        l.link_id,
        CallbackType::SetTxSublinkMode,
        mode,
        SYNC_FLAG,
    );
    if st != NvStatus::OK {
        return st;
    }
    let st = gsp.issue(cmd::CORE_CALLBACK, &mut p);
    if st == NvStatus::OK && matches!(mode, sublink::TX_COMMON_MODE | 0x0a | 0x0b) {
        l.tx = mode;
    }
    st
}

fn set_rx(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl, mode: u32) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = encode_set_mode(
        &mut p,
        l.link_id,
        CallbackType::SetRxSublinkMode,
        mode,
        SYNC_FLAG,
    );
    if st != NvStatus::OK {
        return st;
    }
    let st = gsp.issue(cmd::CORE_CALLBACK, &mut p);
    if st == NvStatus::OK && matches!(mode, sublink::RX_CAL | sublink::RX_INIT_TERM) {
        l.rx = mode;
    }
    st
}

/// `GET_RX_SUBLINK_DETECT` (`_nv041925rm`): the link is rx-detected when GSP answers OK. The
/// reply's `+0x10` word is stored as the lane rxdet mask whatever the status, as stock stores it
/// (`KN.link+0x68`, sent later at `+0x14` of `UPDATE_LINK_CONNECTION`).
fn get_rx_detect(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = put_callback_header(&mut p, l.link_id, CallbackType::GetRxSublinkDetect);
    if st != NvStatus::OK {
        return st;
    }
    let st = gsp.issue(cmd::CORE_CALLBACK, &mut p);
    l.rxdet_lanes = le::idx::u32(&p, 0x10);
    l.rx_detected = st == NvStatus::OK;
    st
}

fn set_rx_detect(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = encode_set_rx_detect(&mut p, l.link_id, SYNC_FLAG);
    if st != NvStatus::OK {
        return st;
    }
    gsp.issue(cmd::CORE_CALLBACK, &mut p)
}

fn get_tx_mode(gsp: &mut dyn GspNvlinkIssuer, l: &LinkCtl) -> Result<(u32, u32), NvStatus> {
    sublink_query(gsp, l, CallbackType::GetTxSublinkMode)
}

fn get_rx_mode(gsp: &mut dyn GspNvlinkIssuer, l: &LinkCtl) -> Result<(u32, u32), NvStatus> {
    sublink_query(gsp, l, CallbackType::GetRxSublinkMode)
}

fn sublink_query(
    gsp: &mut dyn GspNvlinkIssuer,
    l: &LinkCtl,
    kind: CallbackType,
) -> Result<(u32, u32), NvStatus> {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = put_callback_header(&mut p, l.link_id, kind);
    if st != NvStatus::OK {
        return Err(st);
    }
    // Stock presets the reply to (OFF = 7, 0) with one u64 store (`_nv041928rm` /
    // `_nv041926rm`), so a reply GSP leaves untouched never reads as (TX_HS, 0).
    le::idx::put_u64(&mut p, 0x10, u64::from(sublink::OFF));
    let st = gsp.issue(cmd::CORE_CALLBACK, &mut p);
    if st != NvStatus::OK {
        return Err(st);
    }
    decode_sublink_reply(&p).ok_or(BAD_REPLY)
}

/// Polls `GET_DL_LINK_MODE` until the link reaches `want`, at most `iters` reads, one
/// `POLL_STEP_US` after each miss (`_nv047778rm`). A failed read counts as a miss and the poll
/// goes on, as in stock. Returns whether `want` was reached.
fn poll_dl(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl, want: u32, iters: u32) -> bool {
    for _ in 0..iters {
        if read_dl(gsp, l) == Some(want) {
            return true;
        }
        gsp.delay_us(POLL_STEP_US);
    }
    false
}

/// Polls one sublink until it reports `(mode, submode)` (`_nv047781rm` for TX, `_nv047779rm`
/// for RX). A failed read counts as a miss, as in stock.
fn poll_sublink(
    gsp: &mut dyn GspNvlinkIssuer,
    l: &LinkCtl,
    tx: bool,
    want: (u32, u32),
    iters: u32,
) -> bool {
    for _ in 0..iters {
        let got = if tx {
            get_tx_mode(gsp, l)
        } else {
            get_rx_mode(gsp, l)
        };
        if got == Ok(want) {
            return true;
        }
        gsp.delay_us(POLL_STEP_US);
    }
    false
}

/// One end of a link: its GPU's issuer and the link.
struct End<'x> {
    gsp: &'x mut dyn GspNvlinkIssuer,
    l: &'x mut LinkCtl,
}

/// `_nv047780rm`: the TX sublink of `tx_end` must reach `want`, then the RX sublink of `rx_end`
/// (`None`: the same link as `tx_end`). The RX poll runs only after the TX poll succeeded.
fn poll_sublink_pair(
    tx_end: &mut End<'_>,
    rx_end: Option<&mut End<'_>>,
    want: (u32, u32),
    iters: u32,
) -> bool {
    if !poll_sublink(tx_end.gsp, tx_end.l, true, want, iters) {
        return false;
    }
    match rx_end {
        Some(e) => poll_sublink(e.gsp, e.l, false, want, iters),
        None => poll_sublink(tx_end.gsp, tx_end.l, false, want, iters),
    }
}

/// `_nv047738rm` for a DL state: a fresh read that answers OK with `state`.
fn dl_is(e: &mut End<'_>, state: u32) -> bool {
    read_dl(e.gsp, e.l) == Some(state)
}

/// `_nv047740rm` (TX) / `_nv047739rm` (RX): a fresh sublink read that answers OK in `state`.
/// HS (0) also accepts mode 4; any state other than HS, SAFE or OFF is never matched.
fn sublink_is(e: &mut End<'_>, tx: bool, state: u32) -> bool {
    let got = if tx {
        get_tx_mode(e.gsp, e.l)
    } else {
        get_rx_mode(e.gsp, e.l)
    };
    match (got, state) {
        (Ok((m, _)), sublink::TX_HS) => m & !4 == 0,
        (Ok((m, _)), sublink::SAFE | sublink::OFF) => m == state,
        _ => false,
    }
}

/// Result of `_nv047737rm`: the connection is in the state (0), only one end is (8), or neither
/// end is (7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnState {
    In,
    Partial,
    Out,
}

/// `_nv047737rm(conn, HS)`: both DLs HS, then (at version <= 6) both TX and both RX sublinks HS.
fn conn_state_hs(e0: &mut End<'_>, e1: &mut End<'_>) -> ConnState {
    if dl_is(e0, dl::HS) && dl_is(e1, dl::HS) {
        let sublinks = sublink_is(e0, true, sublink::TX_HS)
            && sublink_is(e1, true, sublink::TX_HS)
            && sublink_is(e0, false, sublink::TX_HS)
            && sublink_is(e1, false, sublink::TX_HS);
        return if sublinks {
            ConnState::In
        } else {
            ConnState::Partial
        };
    }
    if dl_is(e0, dl::HS) || dl_is(e1, dl::HS) {
        ConnState::Partial
    } else {
        ConnState::Out
    }
}

/// `_nv047737rm(conn, SAFE)`: both DLs SAFE and every sublink SAFE. Sublinks that are all OFF
/// count as out of SAFE.
fn conn_state_safe(e0: &mut End<'_>, e1: &mut End<'_>) -> ConnState {
    if dl_is(e0, dl::SAFE) && dl_is(e1, dl::SAFE) {
        if sublink_is(e0, true, sublink::OFF)
            && sublink_is(e1, true, sublink::OFF)
            && sublink_is(e0, false, sublink::OFF)
            && sublink_is(e1, false, sublink::OFF)
        {
            return ConnState::Out;
        }
        let safe = sublink_is(e0, true, sublink::SAFE)
            && sublink_is(e1, true, sublink::SAFE)
            && sublink_is(e0, false, sublink::SAFE)
            && sublink_is(e1, false, sublink::SAFE);
        return if safe {
            ConnState::In
        } else {
            ConnState::Partial
        };
    }
    if dl_is(e0, dl::SAFE) || dl_is(e1, dl::SAFE) {
        ConnState::Partial
    } else {
        ConnState::Out
    }
}

/// The SAFE settle step for one link (`_nv047808rm`): one DL read decides. HS or SAFE is done,
/// OFF, reset (7) and DL states 3..=5 are left alone, anything else polls DL -> SAFE and then the
/// TX and RX sublinks to SAFE. A poll that times out sets `safe_timeout`; a failed read changes
/// nothing.
fn settle_safe(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) {
    if l.excluded {
        return;
    }
    let Some(mode) = read_dl(gsp, l) else {
        return;
    };
    if matches!(mode, dl::OFF | dl::HS | dl::SAFE | 3..=5 | 7) {
        return;
    }
    l.safe_timeout = false;
    if !poll_dl(gsp, l, dl::SAFE, DL_POLL_ITERS) {
        l.safe_timeout = true;
        return;
    }
    let mut e = End { gsp, l };
    if !poll_sublink_pair(&mut e, None, (sublink::SAFE, 0), SUBLINK_POLL_ITERS) {
        e.l.safe_timeout = true;
    }
}

/// Whether a link is in the core library's link list: registered at load (`enabled`), or a link
/// the load stage did not exclude (a sequence run without the load stage).
fn in_link_list(l: &LinkCtl) -> bool {
    l.enabled || !l.excluded
}

/// Runs `f` over every listed link of every GPU in `ends`, in core-library order: GPU by GPU in
/// registration order, each GPU's links in registration (ascending link) order.
fn each_link(ends: &mut [View<'_>], mut f: impl FnMut(&mut dyn GspNvlinkIssuer, &mut LinkCtl)) {
    for v in ends.iter_mut() {
        for l in v.links.iter_mut() {
            if in_link_list(l) {
                f(&mut *v.gsp, l);
            }
        }
    }
}

/// OFF -> SAFE for the links of one GPU (see [`off_to_safe_ends`]).
pub fn off_to_safe(
    gsp: &mut dyn GspNvlinkIssuer,
    ver: NvlinkVersion,
    links: &mut [LinkCtl],
) -> NvStatus {
    let mut ends = [View {
        inst: 0,
        pci: GpuPci::default(),
        gsp,
        links,
    }];
    off_to_safe_ends(&mut ends, ver)
}

/// OFF -> SAFE over the core library's whole link list, the TU102 path (`KernelNvlink+0x2bc ==
/// 4`, flags 0): the `_nv047748rm` pre-pass, then `_nv047761rm`. Every step runs over every link
/// of every GPU (`each_link` order) before the next step starts, so the far end is terminated
/// before either end runs RX detect.
///
/// Steps, as in stock: the pre-pass DL read (HS, or SAFE with both sublinks out of OFF, marks
/// the link rx-detected); DL reads; RX INIT_TERM (B); DL reads; RX detect (C); DL reads; RX
/// detect read (D); TX common mode (E, a refusal excludes the link); DL reads; RX calibration
/// (F); TX common-mode disable (G); TX data ready (H); DL reads; DL -> SAFE with bounded retries;
/// the SAFE settle (`_nv047808rm`); one final step. Each phase decides on a DL mode it reads from
/// GSP at that point. Stock ignores every status here (a refused set does not stop the pass), so
/// this always returns `OK`. Phases A and I (NVLink 3.x negotiation) apply only above version 4.
fn off_to_safe_ends(ends: &mut [View<'_>], ver: NvlinkVersion) -> NvStatus {
    let wire = ver.wire_version();
    // `_nv047748rm` pre-pass. A link stock already failed (state 5) is skipped.
    each_link(ends, |g, l| {
        if l.failed {
            return;
        }
        match read_dl(g, l) {
            Some(dl::HS) => l.rx_detected = true,
            Some(dl::SAFE) => {
                let tx = get_tx_mode(g, l);
                let rx = get_rx_mode(g, l);
                if let (Ok((t, _)), Ok((r, _))) = (tx, rx) {
                    if t != sublink::OFF && r != sublink::OFF {
                        l.rx_detected = true;
                    }
                }
            }
            _ => {}
        }
    });
    each_link(ends, |g, l| {
        let _ = get_dl(g, l);
    });
    if wire > 3 {
        // B `_nv047795rm`: DL read preset OFF, so a failed read still terminates.
        each_link(ends, |g, l| {
            if l.rx_detected || (1..=5).contains(&read_dl(g, l).unwrap_or(dl::OFF)) {
                return;
            }
            if l.rx != sublink::RX_CAL {
                let _ = set_rx(g, l, sublink::RX_INIT_TERM);
            }
        });
    }
    each_link(ends, |g, l| {
        if !l.rx_detected {
            let _ = get_dl(g, l);
        }
    });
    if wire > 3 {
        // C `_nv047797rm`.
        each_link(ends, |g, l| {
            if l.rx_detected {
                return;
            }
            match read_dl(g, l).unwrap_or(dl::OFF) {
                dl::HS | dl::SAFE => l.rx_detected = true,
                3..=5 => {}
                _ if l.rx == sublink::RX_CAL => {}
                _ => {
                    let _ = set_rx_detect(g, l);
                    if matches!(wire, 5 | 6) {
                        let _ = get_dl(g, l);
                        let _ = get_rx_detect(g, l);
                    }
                }
            }
        });
    }
    let rxdet_read = !matches!(wire, 5 | 6);
    each_link(ends, |g, l| {
        if rxdet_read && !l.rx_detected {
            let _ = get_dl(g, l);
        }
    });
    // D `_nv047760rm`.
    each_link(ends, |g, l| {
        if !rxdet_read || l.rx_detected {
            return;
        }
        match read_dl(g, l).unwrap_or(dl::OFF) {
            dl::HS | dl::SAFE => l.rx_detected = true,
            3..=5 => {}
            _ if l.rx == sublink::RX_CAL => {}
            _ => {
                let _ = get_rx_detect(g, l);
            }
        }
    });
    // E `_nv047750rm`: rx-detected links, whether or not already excluded.
    each_link(ends, |g, l| {
        if !l.rx_detected || !needs_init(g, l) || (8..=10).contains(&l.tx) {
            return;
        }
        if set_tx(g, l, sublink::TX_COMMON_MODE) != NvStatus::OK {
            l.excluded = true;
        }
    });
    each_link(ends, |g, l| {
        if l.trainable() {
            let _ = get_dl(g, l);
        }
    });
    // F `_nv047736rm`, G `_nv047747rm`, H `_nv047752rm`.
    each_link(ends, |g, l| {
        if l.trainable() && needs_init(g, l) && l.rx != sublink::RX_CAL {
            let _ = set_rx(g, l, sublink::RX_CAL);
        }
    });
    each_link(ends, |g, l| {
        if l.trainable() && needs_init(g, l) && !matches!(l.tx, 9 | 10) {
            let _ = set_tx(g, l, sublink::TX_COMMON_MODE_DISABLE);
        }
    });
    each_link(ends, |g, l| {
        if l.trainable() && needs_init(g, l) && l.tx != sublink::TX_DATA_READY {
            let _ = set_tx(g, l, sublink::TX_DATA_READY);
        }
    });
    each_link(ends, |g, l| {
        if l.trainable() {
            let _ = get_dl(g, l);
        }
    });
    each_link(ends, |g, l| {
        if !l.trainable() {
            return;
        }
        // Stock reads the DL again here (preset OFF, so a failed read asks for SAFE) and ignores
        // the status of the SET_DL it sends.
        let mode = read_dl(g, l).unwrap_or(dl::OFF);
        if matches!(mode, dl::HS | dl::SAFE) || l.failed {
            return;
        }
        if l.retries > MAX_SAFE_RETRIES && wire <= 4 {
            l.failed = true;
        } else {
            let _ = set_dl(g, l, dl::SAFE);
            l.retries = l.retries.saturating_add(1);
        }
    });
    each_link(ends, settle_safe);
    if let Some(v) = ends.first_mut() {
        v.gsp.delay_us(POLL_STEP_US);
    }
    NvStatus::OK
}

/// The DL test of phases E to H: a fresh read that answers OK outside HS..=5. A failed read skips
/// the link.
fn needs_init(g: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) -> bool {
    read_dl(g, l).is_some_and(|m| !(1..=5).contains(&m))
}

/// One GPU of a pair seen through a reborrow, so both GPUs share one lifetime and can sit in one
/// array indexed by core-library device order (registration order: index 0 is `a`).
struct View<'x> {
    inst: u32,
    pci: GpuPci,
    gsp: &'x mut dyn GspNvlinkIssuer,
    links: &'x mut [LinkCtl],
}

fn view<'x>(g: &'x mut GpuEnd<'_>) -> View<'x> {
    View {
        inst: g.inst,
        pci: g.pci,
        gsp: &mut *g.gsp,
        links: &mut *g.links,
    }
}

/// Token exchange over the core library's device list (`_nv047748rm`), `a` registered first.
///
/// Writers are visited in device order, then link order: a link that is rx-detected, not
/// excluded, not yet connected and has written at most `MAX_TOKEN_WRITES` times reads its DL
/// mode from GSP and, in HS or SAFE, writes its token. Every rx-detected, non-excluded link of
/// every device (the writer's own GPU first when it is `a`) then reads; the first read that
/// returns the writer's token makes the connection, with the writer as end 0. Stock presets the
/// DL value once per pass, so a failed DL read reuses the last value read.
pub fn discover(a: &mut GpuEnd<'_>, b: &mut GpuEnd<'_>, ver: NvlinkVersion) -> NvStatus {
    let wire = u32::from(ver.wire_version());
    let mut ends = [view(a), view(b)];
    let mut last_dl = dl::OFF;
    for ws in 0..ends.len() {
        for wi in 0..ends[ws].links.len() {
            let w = &mut ends[ws];
            let writer = w.links[wi];
            if !writer.trainable()
                || writer.remote.is_some()
                || writer.token_writes > MAX_TOKEN_WRITES
            {
                continue;
            }
            if let Some(mode) = read_dl(&mut *w.gsp, &mut w.links[wi]) {
                last_dl = mode;
            }
            if !matches!(last_dl, dl::HS | dl::SAFE) {
                continue;
            }
            let mut p = [0u8; CALLBACK_BYTES];
            let st = encode_discovery_token(&mut p, writer.link_id, true, wire, writer.token);
            if st != NvStatus::OK {
                return st;
            }
            // Stock ignores the status of the token write. A write that did not land leaves no
            // token for the reads below to match, so the pair does not form and the GPU keeps PCIe.
            let _ = w.gsp.issue(cmd::CORE_CALLBACK, &mut p);
            w.links[wi].token_writes = w.links[wi].token_writes.saturating_add(1);
            match read_tokens(&mut ends, wire, writer.token) {
                Err(st) => return st,
                Ok(Some(reader)) => connect(&mut ends, (ws, wi), reader),
                Ok(None) => {}
            }
        }
    }
    NvStatus::OK
}

/// `READ_DISCOVERY_TOKEN` on every eligible link in device order until one returns `token`.
/// A failed read writes no reply, so it never matches a non-zero token.
fn read_tokens(
    ends: &mut [View<'_>; 2],
    wire: u32,
    token: u64,
) -> Result<Option<(usize, usize)>, NvStatus> {
    for (rs, r) in ends.iter_mut().enumerate() {
        for ri in 0..r.links.len() {
            let reader = r.links[ri];
            if !reader.trainable() {
                continue;
            }
            let mut q = [0u8; CALLBACK_BYTES];
            ok(encode_discovery_token(
                &mut q,
                reader.link_id,
                false,
                wire,
                0,
            ))?;
            let read_ok = r.gsp.issue(cmd::CORE_CALLBACK, &mut q) == NvStatus::OK;
            if read_ok && decode_token_reply(&q) == Some(token) {
                return Ok(Some((rs, ri)));
            }
        }
    }
    Ok(None)
}

/// Records a connection (`_nv047734rm`, writer as end 0) on both ends: each end's remote is the
/// other end's link.
fn connect(ends: &mut [View<'_>; 2], (ws, wi): (usize, usize), (rs, ri): (usize, usize)) {
    let (wl, wpci) = (ends[ws].links[wi], ends[ws].pci);
    let (rl, rpci) = (ends[rs].links[ri], ends[rs].pci);
    let remote_of = |l: &LinkCtl, pci: GpuPci| RemoteEnd {
        device_type: DEVICE_TYPE_GPU,
        chip_sid: l.local_sid,
        link_number: l.link_id,
        pci,
    };
    ends[ws].links[wi].remote = Some(remote_of(&rl, rpci));
    ends[ws].links[wi].end0 = true;
    ends[rs].links[ri].remote = Some(remote_of(&wl, wpci));
}

/// The links of `links` whose remote end is the GPU at `peer` (`knvlinkSetLinkMaskToPeer`'s input).
pub fn peer_link_mask(links: &[LinkCtl], peer: &GpuPci) -> u64 {
    links.iter().fold(0u64, |m, l| match l.remote {
        Some(r) if r.pci.same_dbdf(peer) => m | (1u64 << l.link_id),
        _ => m,
    })
}

/// The NVLink peer ID for a peer link mask: the lowest connecting link (`knvlinkGetUniquePeerId_GP100`).
pub fn unique_peer_id(peer_link_mask: u64) -> Option<u32> {
    let m = peer_link_mask as u32;
    (m != 0).then(|| m.trailing_zeros())
}

/// Connected and bridged link mask (`FilterBridgeLinks_TU102`, `_nv041970rm`): the discovered
/// links below 32 that are registered with the core library and were rx-detected.
pub fn bridged_mask(links: &[LinkCtl]) -> u64 {
    links.iter().fold(0u64, |m, l| {
        if l.link_id < 32 && l.discovered && l.enabled && l.rx_detected {
            m | (1u64 << l.link_id)
        } else {
            m
        }
    })
}

/// Caps table for a TU102 pair: the bridge-sensable bit (`0x80`) when any link is discovered and
/// the bridged bit (`0x40`) when any link is bridged, on top of the stock per-version table.
pub fn caps_profile_for_pair(
    profile: NvlinkProfile,
    discovered: u64,
    bridged: u64,
) -> NvlinkProfile {
    let mut lo = profile.caps_tbl & 0xff;
    if discovered != 0 {
        lo |= 0x80;
    }
    if bridged != 0 {
        lo |= 0x40;
    }
    NvlinkProfile {
        caps_tbl: (profile.caps_tbl & !0xff) | lo,
        ..profile
    }
}

/// `NV0000_CTRL_CMD_SYSTEM_GET_P2P_CAPS` answer for an NVLink-connected pair: the caps word and
/// the 9 status bytes (`[READ, WRITE, NVLINK, ATOMICS, ...]`, `NOT_SUPPORTED` = 5 by default).
/// Caller-facing rule: the NVLINK connectivity bit is set only for a trained pair.
pub fn p2p_caps_nvlink(atomics_ok: bool) -> (u32, [u8; 9]) {
    let mut status = [5u8; 9];
    status[0] = 0;
    status[1] = 0;
    status[2] = 0;
    let mut caps = 0x0b;
    if atomics_ok {
        caps |= 0x10;
        status[3] = 0;
    }
    (caps, status)
}

/// Link slots in `GpuFacts::nvlink_links` (one per link id).
pub const PUBLISHED_LINKS: usize = 6;

/// Whether the TU102 pass runs for a GPU: the opt-in parameter, a Turing GPU, and GSP-RM.
/// Off by default, so every other configuration keeps the stock path.
pub const fn pass_enabled(opt_in: bool, family: ArchFamily, gsp: bool) -> bool {
    opt_in && gsp && matches!(family, ArchFamily::Turing)
}

/// The live-link table a trained pair publishes for one GPU, and its active mask. Only a
/// sequence that returned `OK` publishes anything; any other status returns an empty table, so
/// every answer keeps the PCIe path. A link counts only when it is active and its remote end is
/// the peer's identity.
pub fn published_links(
    status: NvStatus,
    links: &[LinkCtl],
    peer_gpu_id: u32,
    peer: &GpuPci,
) -> ([NvlinkLiveLinkInfo; PUBLISHED_LINKS], u32) {
    let mut out = [NvlinkLiveLinkInfo::default(); PUBLISHED_LINKS];
    let mut mask = 0u32;
    if status != NvStatus::OK {
        return (out, mask);
    }
    for l in links {
        let Some(r) = l.remote else { continue };
        let slot = l.link_id as usize;
        if !l.active || slot >= PUBLISHED_LINKS || !r.pci.same_dbdf(peer) {
            continue;
        }
        out[slot] = NvlinkLiveLinkInfo {
            active: true,
            remote_gpu_id: peer_gpu_id,
            remote_link: r.link_number as u8,
        };
        mask |= 1u32 << l.link_id;
    }
    (out, mask)
}

fn ok(st: NvStatus) -> Result<(), NvStatus> {
    if st == NvStatus::OK {
        Ok(())
    } else {
        Err(st)
    }
}

fn issue_checked(g: &mut GpuEnd<'_>, cmd: u32, p: &mut [u8]) -> Result<(), NvStatus> {
    ok(g.gsp.issue(cmd, p))
}

/// Programs the NVLink peer mapping for a trained pair, in stock order
/// (`kbusCreateP2PMappingForNvlink_GP100` and `knvlinkSetupPeerMapping_GP100`): `USE_NVLINK_PEER`
/// on each GPU for its own peer ID, then per GPU pre-setup, current config (with the CE remap)
/// and post-setup. Returns the peer ID of each side. A pair with no connecting link is `NOT_SUPPORTED`.
pub fn p2p_map_pair(a: &mut GpuEnd<'_>, b: &mut GpuEnd<'_>) -> Result<(u32, u32), NvStatus> {
    let ma = peer_link_mask(a.links, &b.pci);
    let mb = peer_link_mask(b.links, &a.pci);
    let (Some(ida), Some(idb)) = (unique_peer_id(ma), unique_peer_id(mb)) else {
        return Err(NvStatus::NOT_SUPPORTED);
    };
    enable_peer(a, ida)?;
    enable_peer(b, idb)?;
    setup_peer(a, ida, ma)?;
    setup_peer(b, idb, mb)?;
    Ok((ida, idb))
}

fn enable_peer(g: &mut GpuEnd<'_>, id: u32) -> Result<(), NvStatus> {
    let mut p = [0u8; 8];
    ok(encode_enable_peer(&mut p, 1u32 << id, true))?;
    issue_checked(g, cmd::ENABLE_NVLINK_PEER, &mut p)
}

/// `knvlinkSetupPeerMapping_GP100` (`_nv042078rm`) for one GPU: pre-setup, current config, then
/// post-setup. Stock ignores the status of `knvlinkUpdateCurrentConfig` here, so a failed
/// `UPDATE_CURRENT_CONFIG` or CE remap does not stop the mapping.
fn setup_peer(g: &mut GpuEnd<'_>, id: u32, mask: u64) -> Result<(), NvStatus> {
    let mut pre = [0u8; 0x18];
    ok(encode_pre_setup_peer(&mut pre, id, mask))?;
    issue_checked(g, cmd::PRE_SETUP_NVLINK_PEER, &mut pre)?;
    let _ = update_current_config(g.gsp, g.links, mask);
    let mut post = [0u8; 4];
    ok(encode_post_setup_peer(&mut post, id))?;
    issue_checked(g, cmd::POST_SETUP_NVLINK_PEER, &mut post)
}

/// `knvlinkUpdateCurrentConfig` (`_nv042101rm`): `FilterBridgeLinks_TU102` re-sends
/// `SYNC_LINK_MASKS_AND_VBIOS_INFO` with the connected and bridged masks taken from the
/// rx-detected links and bridge-sensable = discovered (its status is ignored, as in stock), then
/// `UPDATE_CURRENT_CONFIG`. A failed `UPDATE_CURRENT_CONFIG` returns its status and skips the CE
/// remap; otherwise the shim-head copy engine's PCE-LCE update ([`update_ce_mappings`]) runs for
/// a GPU whose links to its one peer are `peer_link_mask`, and its status is returned.
fn update_current_config(
    gsp: &mut dyn GspNvlinkIssuer,
    links: &mut [LinkCtl],
    peer_link_mask: u64,
) -> NvStatus {
    let discovered = links.iter().fold(0u64, |m, l| {
        if l.discovered && l.link_id < 64 {
            m | (1u64 << l.link_id)
        } else {
            m
        }
    });
    let _ = sync_masks(gsp, links, bridge_sync_input(links, discovered));
    let mut cfg = [0u8; 1];
    encode_update_current_config(&mut cfg);
    let st = gsp.issue(cmd::UPDATE_CURRENT_CONFIG, &mut cfg);
    if st != NvStatus::OK {
        return st;
    }
    update_ce_mappings(gsp, CeTopology::single_peer(peer_link_mask))
}

/// `NV2080_CTRL_CE_UPDATE_PCE_LCE_MAPPINGS_V2_PARAMS` size: `pceLceMap[32]`, `grceConfig[4]` at
/// `+0x80`, `exposeCeMask` at `+0x90`, `bUpdateNvlinkPceLce` at `+0x94`, `shimInstance` at `+0x98`.
pub const PCE_LCE_MAPPINGS_BYTES: usize = 0x9c;
/// `NV2080_CTRL_CE_UPDATE_CLASS_DB_PARAMS` size (`stubbedCeMask`).
pub const CE_CLASS_DB_BYTES: usize = 4;
/// TU102 PCE and GRCE counts (`kceGetPce`/`GrceCount` HAL slots `+0x1a8` = `_nv039761rm` and
/// `+0x1a0` = `_nv039720rm`).
pub const TU102_PCES: usize = 4;
pub const TU102_GRCES: usize = 2;
const PCE_LCE_SLOTS: usize = 32;
const GRCE_SLOTS: usize = 4;
/// The "no LCE" value of a PCE or GRCE slot.
const NO_LCE: u32 = 0xf;
/// `grceConfig` bit 30: the GRCE shares the LCE in bits 3:0 (`_nv039740rm`).
const GRCE_SHARED: u32 = 1 << 30;

/// The NVLink topology one GPU's CE auto-config matches (`NVLINK_TOPOLOGY_PARAMS` as
/// `_nv039740rm` fills it): links to system memory, the most links to one peer, the peer count,
/// whether every peer has that many links, and whether the GPU sits behind an NVSwitch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CeTopology {
    pub sysmem_links: u32,
    pub max_links_per_peer: u32,
    pub num_peers: u32,
    pub symmetric: bool,
    pub switch: bool,
}

impl CeTopology {
    /// A TU102 whose only NVLink peer is reached over `peer_link_mask`. Stock counts every attached
    /// GPU with a nonzero `popcount(peerLinkMasks[inst])` (`_nv041988rm`); a pair has at most
    /// one. `bSymmetric` starts true and the first peer keeps it. TU102 has no NVLink to system
    /// memory or to an NVSwitch, so those stay 0.
    pub fn single_peer(peer_link_mask: u64) -> Self {
        let links = peer_link_mask.count_ones();
        Self {
            sysmem_links: 0,
            max_links_per_peer: links,
            num_peers: u32::from(links != 0),
            symmetric: true,
            switch: false,
        }
    }
}

/// One entry of the TU102 CE auto-config table (`.data+0x11cc0`, stride `0xd4`, used by
/// `_nv039740rm`): topology, the first [`TU102_PCES`] PCE-to-LCE values, the first
/// [`TU102_GRCES`] GRCE shared LCEs (`0xf` = not shared) and `exposeCeMask`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tu102CeAutoConfig {
    pub topo: CeTopology,
    pub pce_lce: [u32; TU102_PCES],
    pub grce_lce: [u32; TU102_GRCES],
    pub expose_ce_mask: u32,
}

const fn tu102_entry(
    max_links_per_peer: u32,
    num_peers: u32,
    pce_lce: [u32; TU102_PCES],
    grce_lce: [u32; TU102_GRCES],
) -> Tu102CeAutoConfig {
    Tu102CeAutoConfig {
        topo: CeTopology {
            sysmem_links: 0,
            max_links_per_peer,
            num_peers,
            symmetric: true,
            switch: false,
        },
        pce_lce,
        grce_lce,
        expose_ce_mask: 0x1f,
    }
}

/// The three TU102 entries, read from the stock 580.178.04 `.data+0x11cc0` (no relocations in
/// the range): no NVLink, one peer over one link, one peer over two links.
pub const TU102_CE_AUTO_CONFIG: [Tu102CeAutoConfig; 3] = [
    tu102_entry(0, 0, [0xf, 4, 2, 3], [4, 3]),
    tu102_entry(1, 1, [0xf, 4, 2, 3], [3, 4]),
    tu102_entry(2, 1, [3, 4, 4, 2], [3, 2]),
];

impl Tu102CeAutoConfig {
    /// The table match of `_nv039709rm`: sysmem links, max links per peer, symmetric and switch
    /// equal, and the peer count equal unless the GPU is behind a switch.
    fn matches(&self, t: &CeTopology) -> bool {
        let e = &self.topo;
        e.sysmem_links == t.sysmem_links
            && e.max_links_per_peer == t.max_links_per_peer
            && e.symmetric == t.symmetric
            && e.switch == t.switch
            && (e.num_peers == t.num_peers || t.switch)
    }
}

/// The TU102 table entry for `topo` (`_nv039740rm` through `kceGetAutoConfigTableEntry`,
/// `_nv039743rm`): the first matching entry, else entry 0.
///
/// Stock also matches the topology cached per GPU in the GPU manager (`_nv031451rm`) and keeps
/// the cached entry when it exposes a CE the current one does not. Every TU102 entry exposes
/// `0x1f`, so that only changes the answer when the current topology matches no entry, which a
/// TU102 pair (at most two links to one peer) never produces. The cache is not modelled.
pub fn tu102_ce_auto_config(topo: &CeTopology) -> &'static Tu102CeAutoConfig {
    TU102_CE_AUTO_CONFIG
        .iter()
        .find(|e| e.matches(topo))
        .unwrap_or(&TU102_CE_AUTO_CONFIG[0])
}

/// Encodes `CE_UPDATE_PCE_LCE_MAPPINGS_V2` as `_nv039840rm` builds it for an auto-config entry:
/// every PCE and GRCE slot starts at `0xf`; the TU102 PCEs take the entry's LCEs; each TU102 GRCE
/// is `SHARED | lce`, or 0 when the entry has no shared LCE; then `exposeCeMask`,
/// `bUpdateNvlinkPceLce = 1` and `shimInstance` (0 on TU102: `_nv039836rm`, which sets it, is not
/// bound for TU102, so the constructor's 0 stays).
pub fn encode_pce_lce_mappings(p: &mut [u8], cfg: &Tu102CeAutoConfig, shim: u32) -> NvStatus {
    let st = sized_zeroed(p, PCE_LCE_MAPPINGS_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    for i in 0..PCE_LCE_SLOTS {
        let lce = cfg.pce_lce.get(i).copied().unwrap_or(NO_LCE);
        le::idx::put_u32(p, 4 * i, lce);
    }
    for i in 0..GRCE_SLOTS {
        let v = match cfg.grce_lce.get(i) {
            Some(&NO_LCE) => 0,
            Some(&lce) => GRCE_SHARED | (lce & 0xf),
            None => NO_LCE,
        };
        le::idx::put_u32(p, 0x80 + 4 * i, v);
    }
    le::idx::put_u32(p, 0x90, cfg.expose_ce_mask);
    p[0x94] = 1;
    le::idx::put_u32(p, 0x98, shim);
    NvStatus::OK
}

/// `kceUpdateClassDB` on a GSP client (`_nv039841rm`): `CE_UPDATE_CLASS_DB`, whose
/// `stubbedCeMask` stock applies to its own class database (CPU-side, not modelled here).
fn update_ce_class_db(gsp: &mut dyn GspNvlinkIssuer) -> NvStatus {
    let mut p = [0u8; CE_CLASS_DB_BYTES];
    gsp.issue(cmd::CE_UPDATE_CLASS_DB, &mut p)
}

/// `kceTopLevelPceLceMappingsUpdate` (`_nv039840rm`) for the TU102 shim-head copy engine, with
/// auto-config on (the `RmCeEnableAutoConfig` default):
///
/// 1. `CE_UPDATE_CLASS_DB`; a failure returns its status and sends nothing else.
/// 2. The auto-config entry for `topo` ([`tu102_ce_auto_config`]).
/// 3. (Stock drops its cached `CE_GET_CE_PCE_MASK` reply here; the issuer's cache is the
///    caller's.)
/// 4. `CE_UPDATE_PCE_LCE_MAPPINGS_V2`; a failure returns its status and skips step 5.
/// 5. `CE_UPDATE_CLASS_DB` again, whose status is returned.
pub fn update_ce_mappings(gsp: &mut dyn GspNvlinkIssuer, topo: CeTopology) -> NvStatus {
    let st = update_ce_class_db(gsp);
    if st != NvStatus::OK {
        return st;
    }
    let cfg = tu102_ce_auto_config(&topo);
    // 0x9c bytes: through the issuer's storage, as a zeroed stack block this size lowers to memset.
    let st = gsp.issue_block(
        cmd::CE_UPDATE_PCE_LCE_MAPPINGS,
        PCE_LCE_MAPPINGS_BYTES,
        &mut |p: &mut [u8]| encode_pce_lce_mappings(p, cfg, 0),
        &mut |_p: &[u8]| {},
    );
    if st != NvStatus::OK {
        return st;
    }
    update_ce_class_db(gsp)
}

/// One trained connection: (GPU index in device order, link index) of end 0 and end 1. Bytes,
/// so a batch of `MAX_LINKS` stays small on the kernel stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Conn {
    e0: (u8, u8),
    e1: (u8, u8),
}

/// The connection of link `li` of GPU `g` (`_nv047756rm`), ends ordered by who wrote the token.
/// Only a connection to the other GPU of the pair is found.
fn conn_of(ends: &[View<'_>; 2], g: usize, li: usize) -> Option<Conn> {
    let r = 1 - g;
    let l = ends[g].links.get(li)?;
    let remote = l.remote?;
    if !remote.pci.same_dbdf(&ends[r].pci) {
        return None;
    }
    let ri = ends[r].links.iter().position(|x| {
        x.link_id == remote.link_number
            && x.remote
                .is_some_and(|y| y.link_number == l.link_id && y.pci.same_dbdf(&ends[g].pci))
    })?;
    let (gl, rl) = (
        (g as u8, u8::try_from(li).ok()?),
        (r as u8, u8::try_from(ri).ok()?),
    );
    Some(if l.end0 {
        Conn { e0: gl, e1: rl }
    } else {
        Conn { e0: rl, e1: gl }
    })
}

/// The two ends of a connection between the two GPUs of `ends`.
fn conn_ends<'s>(ends: &'s mut [View<'_>; 2], c: Conn) -> (End<'s>, End<'s>) {
    let [v0, v1] = ends;
    let (x0, x1) = if c.e0.0 == 0 { (v0, v1) } else { (v1, v0) };
    (
        End {
            gsp: &mut *x0.gsp,
            l: &mut x0.links[usize::from(c.e0.1)],
        },
        End {
            gsp: &mut *x1.gsp,
            l: &mut x1.links[usize::from(c.e1.1)],
        },
    )
}

/// `SET_DL_LINK_MODE(PRE_HS)` with the remote device type and the peer's DL version.
fn set_pre_hs(e: &mut End<'_>, wire: u32) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let remote_type = e.l.remote.map_or(0, |r| r.device_type as u32);
    let st = encode_pre_hs(&mut p, e.l.link_id, remote_type, wire);
    if st != NvStatus::OK {
        return st;
    }
    e.gsp.issue(cmd::CORE_CALLBACK, &mut p)
}

/// `TRAINING_COMPLETE` on one end.
fn training_complete(e: &mut End<'_>) -> NvStatus {
    let mut t = [0u8; CALLBACK_BYTES];
    let st = put_callback_header(&mut t, e.l.link_id, CallbackType::TrainingComplete);
    if st != NvStatus::OK {
        return st;
    }
    e.gsp.issue(cmd::CORE_CALLBACK, &mut t)
}

/// SAFE -> HS for a batch of connections, the legacy path for versions <= 4 (`_nv047805rm`).
/// Every phase runs over every connection before the next phase starts: PRBS-enable on both ends,
/// TX HS on both ends, the TX/RX sublink polls, PRE_HS on both ends and HS on end 0; then per
/// connection the end-1 HS poll and the post-HS steps (training complete, POST_HS, TRAFFIC_SETUP,
/// ENABLE_PM), each on end 0 then end 1. Stock ignores the status of every set and of the polls
/// here; the caller's `LINK_ACTIVE_STATUS` decides.
fn train_conns_legacy(ends: &mut [View<'_>; 2], conns: &[Conn], wire: u32) {
    for &c in conns {
        let (e0, e1) = conn_ends(ends, c);
        let _ = set_tx(e0.gsp, e0.l, sublink::TX_PRBS_EN);
        let _ = set_tx(e1.gsp, e1.l, sublink::TX_PRBS_EN);
    }
    for &c in conns {
        let (e0, e1) = conn_ends(ends, c);
        let _ = set_tx(e0.gsp, e0.l, sublink::TX_HS);
        let _ = set_tx(e1.gsp, e1.l, sublink::TX_HS);
    }
    for &c in conns {
        let (mut e0, mut e1) = conn_ends(ends, c);
        let want = (sublink::TX_HS, 0);
        let _ = poll_sublink_pair(&mut e0, Some(&mut e1), want, HS_POLL_ITERS);
        let _ = poll_sublink_pair(&mut e1, Some(&mut e0), want, HS_POLL_ITERS);
    }
    for &c in conns {
        let (mut e0, mut e1) = conn_ends(ends, c);
        let _ = set_pre_hs(&mut e0, wire);
        let _ = set_pre_hs(&mut e1, wire);
        let _ = set_dl(e0.gsp, e0.l, dl::HS);
    }
    for &c in conns {
        let (mut e0, mut e1) = conn_ends(ends, c);
        let _ = poll_dl(e1.gsp, e1.l, dl::HS, HS_POLL_ITERS);
        let _ = training_complete(&mut e0);
        let _ = training_complete(&mut e1);
        let _ = set_tx(e0.gsp, e0.l, sublink::TX_POST_HS);
        let _ = set_tx(e1.gsp, e1.l, sublink::TX_POST_HS);
        for mode in [dl::TRAFFIC_SETUP, dl::ENABLE_PM] {
            let _ = set_dl(e0.gsp, e0.l, mode);
            let _ = set_dl(e1.gsp, e1.l, mode);
        }
    }
}

/// `_nv047841rm` for the links `idx` of GPU `g`: each link's connection is trained when it is
/// not already HS (neither end HS) and is fully in SAFE, each connection once. A link without
/// a connection stops the whole batch.
fn train_links(ends: &mut [View<'_>; 2], g: usize, idx: &[u8], wire: u32) {
    let mut conns = [Conn {
        e0: (0, 0),
        e1: (0, 0),
    }; MAX_LINKS];
    let mut n = 0;
    for &li in idx {
        let Some(c) = conn_of(ends, g, usize::from(li)) else {
            return;
        };
        let (mut e0, mut e1) = conn_ends(ends, c);
        if conn_state_hs(&mut e0, &mut e1) != ConnState::Out {
            continue;
        }
        if conn_state_safe(&mut e0, &mut e1) != ConnState::In {
            continue;
        }
        if n < MAX_LINKS && !conns[..n].contains(&c) {
            conns[n] = c;
            n += 1;
        }
    }
    if n != 0 {
        train_conns_legacy(ends, &conns[..n], wire);
    }
}

/// Mask of the enabled links (`KN+0x328`, low 32 bits as stock reads it).
fn enabled_mask(links: &[LinkCtl]) -> u32 {
    links.iter().fold(0u32, |m, l| {
        if l.enabled && l.link_id < 32 {
            m | (1u32 << l.link_id)
        } else {
            m
        }
    })
}

/// `knvlinkTrainP2pLinksToActive` (`_nv042093rm`) for GPU `g` towards the other GPU of `ends`:
/// `LINK_ACTIVE_STATUS` (active only) over the enabled links; when any enabled link reported
/// connected to the peer is not active, every such link goes to one batched training call; then
/// `LINK_ACTIVE_STATUS` again, and any such link still not active fails the call with
/// `TRAIN_FAILED` after every link was checked. A failed query returns its status.
fn train_to_active(ends: &mut [View<'_>; 2], g: usize, wire: u32) -> NvStatus {
    let peer = ends[1 - g].pci;
    let to_peer = |l: &LinkCtl, enabled: u32| {
        link_in(u64::from(enabled), l.link_id)
            && l.connection_reported
            && l.remote.is_some_and(|r| r.pci.same_dbdf(&peer))
    };
    let enabled = enabled_mask(ends[g].links);
    let mut q = [0u8; LINK_ACTIVE_BYTES];
    let st = encode_link_active_query(&mut q, enabled, true);
    if st != NvStatus::OK {
        return st;
    }
    let st = ends[g].gsp.issue(cmd::LINK_ACTIVE_STATUS, &mut q);
    if st != NvStatus::OK || enabled == 0 {
        return st;
    }
    let links = &*ends[g].links;
    if links
        .iter()
        .any(|l| to_peer(l, enabled) && !decode_link_active(&q, l.link_id))
    {
        let mut idx = [0u8; MAX_LINKS];
        let mut n = 0;
        for (i, l) in links.iter().enumerate() {
            match u8::try_from(i) {
                Ok(i) if to_peer(l, enabled) && n < MAX_LINKS => {
                    idx[n] = i;
                    n += 1;
                }
                _ => {}
            }
        }
        train_links(ends, g, &idx[..n], wire);
    }
    let st = encode_link_active_query(&mut q, enabled, true);
    if st != NvStatus::OK {
        return st;
    }
    let st = ends[g].gsp.issue(cmd::LINK_ACTIVE_STATUS, &mut q);
    if st != NvStatus::OK {
        return st;
    }
    let mut result = NvStatus::OK;
    for l in ends[g].links.iter_mut() {
        if to_peer(l, enabled) {
            l.active = decode_link_active(&q, l.link_id);
            if !l.active {
                result = TRAIN_FAILED;
            }
        }
    }
    result
}

/// The device info a `GET_NVLINK_DEVICE_INFO` reply gives: the ioctrls GSP found, and the links
/// that are discovered and have a valid entry at the TU102 version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    pub ioctrl_mask: u32,
    pub discovered: u64,
    pub usable: u64,
}

/// Decodes the device info reply (`ioctrlMask` u32 at `+0`, `discoveredLinks` u64 at `+0x10`,
/// `ipVerNvlink` u32 at `+0x18`, the entry count u32 at `+0x1c`, then entries of `0x10` bytes:
/// `bValid` at `+0`, `linkId` at `+1`, `ipVerDlPl` u32 at `+0xc`). Anything GSP reports as zero or
/// inconsistent with the TU102 version is `BAD_REPLY`.
pub fn decode_device_info(p: &[u8], wire: u32) -> Result<DeviceInfo, NvStatus> {
    if p.len() < DEVICE_INFO_BYTES {
        return Err(BAD_REPLY);
    }
    let ioctrl_mask = le::idx::u32(p, 0);
    let discovered = le::idx::u64(p, 0x10);
    let entries = le::idx::u32(p, 0x1c) as usize;
    if le::idx::u32(p, 0x18) != wire
        || ioctrl_mask == 0
        || discovered == 0
        || entries == 0
        || entries > DEVICE_LINK_ENTRIES
    {
        return Err(BAD_REPLY);
    }
    let mut valid = 0u64;
    for i in 0..entries {
        let e = DEVICE_LINK_HEADER + i * DEVICE_LINK_ENTRY;
        if p[e] == 0 {
            continue;
        }
        let link = u32::from(p[e + 1]);
        if link >= 64 || le::idx::u32(p, e + 0xc) != wire {
            return Err(BAD_REPLY);
        }
        valid |= 1u64 << link;
    }
    let usable = discovered & valid;
    if usable == 0 {
        return Err(BAD_REPLY);
    }
    Ok(DeviceInfo {
        ioctrl_mask,
        discovered,
        usable,
    })
}

/// The init-disabled, VBIOS-disabled and initialized link masks of a
/// `SYNC_LINK_MASKS_AND_VBIOS_INFO` reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncMasks {
    pub init_disabled: u64,
    pub vbios_disabled: u64,
    /// The post-topology initialized links (`@0xa0`, copied to `KN+0x358`).
    pub initialized: u64,
}

/// The `SYNC_LINK_MASKS_AND_VBIOS_INFO` input masks (`KN+0x2f8`, `+0x310`, `+0x318`, `+0x320`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncInput {
    pub discovered: u64,
    pub connected: u32,
    pub bridge_sensable: u64,
    pub bridged: u32,
}

/// The input `FilterBridgeLinks_TU102` (`_nv041970rm`) sends: bridge-sensable is the low 32 bits
/// of `discovered`, connected and bridged are both [`bridged_mask`].
pub fn bridge_sync_input(links: &[LinkCtl], discovered: u64) -> SyncInput {
    let bridged = bridged_mask(links) as u32;
    SyncInput {
        discovered,
        connected: bridged,
        bridge_sensable: u64::from(discovered as u32),
        bridged,
    }
}

/// Encodes the `SYNC_LINK_MASKS_AND_VBIOS_INFO` input (`0xb0` bytes): the discovered,
/// connected, bridge-sensable and bridged masks at `+0`, `+0x18`, `+0x30` and `+0x48`. Each mask
/// is a legacy scalar followed by a `{u8 lenMasks = 1; u64 masks[1]}` at `+8`
/// (`NV2080_CTRL_NVLINK_LINK_MASK`). The legacy scalar and the mask word carry the same value
/// (580.95.05 `knvlinkSyncLinkMasksAndVbiosInfo`).
pub fn encode_sync_masks(p: &mut [u8], m: SyncInput) -> NvStatus {
    let st = sized_zeroed(p, SYNC_MASKS_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    put_link_mask(p, 0, true, m.discovered);
    put_link_mask(p, 0x18, false, u64::from(m.connected));
    put_link_mask(p, 0x30, true, m.bridge_sensable);
    put_link_mask(p, 0x48, false, u64::from(m.bridged));
    NvStatus::OK
}

fn put_link_mask(p: &mut [u8], at: usize, wide: bool, mask: u64) {
    if wide {
        le::idx::put_u64(p, at, mask);
    } else {
        le::idx::put_u32(p, at, mask as u32);
    }
    p[at + 8] = 1;
    le::idx::put_u64(p, at + 0x10, mask);
}

/// Reads the init-disabled, VBIOS-disabled and initialized mask words of a
/// `SYNC_LINK_MASKS_AND_VBIOS_INFO` reply. `None` when the reply is too short to hold them.
pub fn decode_sync_masks(p: &[u8]) -> Option<SyncMasks> {
    Some(SyncMasks {
        init_disabled: le::get::u64(p, SYNC_OUT_INIT_DISABLED_MASK)?,
        vbios_disabled: le::get::u64(p, SYNC_OUT_VBIOS_MASK)?,
        initialized: le::get::u64(p, SYNC_OUT_INITIALIZED_MASK)?,
    })
}

/// `IOCTRL_DEVICE_INFO` input: the ioctrl index at `+0`. The reply is not used beyond its status.
fn encode_ioctrl_query(p: &mut [u8], ioctrl: u32) -> NvStatus {
    let st = sized_zeroed(p, 0x20);
    if st == NvStatus::OK {
        le::idx::put_u32(p, 0, ioctrl);
    }
    st
}

/// `PROGRAM_BUFFERREADY` at load: flags 0, `bSysmem` 1 at `+4`, peer link mask 0 at `+8`.
fn encode_program_buffer_ready(p: &mut [u8]) -> NvStatus {
    let st = sized_zeroed(p, 0x10);
    if st == NvStatus::OK {
        p[4] = 1;
    }
    st
}

/// `LINK_STATE_0AAE`: `{u8 @0 = 1, u64 @8 = ~0}`.
fn encode_link_state_0aae(p: &mut [u8]) -> NvStatus {
    let st = sized_zeroed(p, 0x10);
    if st == NvStatus::OK {
        p[0] = 1;
        le::idx::put_u64(p, 8, u64::MAX);
    }
    st
}

fn link_in(mask: u64, id: u32) -> bool {
    id < 64 && mask & (1u64 << id) != 0
}

fn ioctrl_bits(mask: u32) -> impl Iterator<Item = u32> {
    (0..32u32).filter(move |b| mask & (1u32 << b) != 0)
}

fn device_info(gsp: &mut dyn GspNvlinkIssuer, wire: u32) -> Result<DeviceInfo, NvStatus> {
    let mut decoded: Result<DeviceInfo, NvStatus> = Err(BAD_REPLY);
    ok(gsp.issue_block(
        cmd::GET_DEVICE_INFO,
        DEVICE_INFO_BYTES,
        &mut |_p: &mut [u8]| NvStatus::OK,
        &mut |p: &[u8]| decoded = decode_device_info(p, wire),
    ))?;
    decoded
}

/// `knvlinkSyncLinkMasksAndVbiosInfo` (`_nv042090rm`): sends `input` and, on a usable reply,
/// takes GSP's initialized mask as the links' post-topology state (`KN+0x358`).
fn sync_masks(
    gsp: &mut dyn GspNvlinkIssuer,
    links: &mut [LinkCtl],
    input: SyncInput,
) -> Result<SyncMasks, NvStatus> {
    let mut decoded = None;
    ok(gsp.issue_block(
        cmd::SYNC_LINK_MASKS,
        SYNC_MASKS_BYTES,
        &mut |p: &mut [u8]| encode_sync_masks(p, input),
        &mut |p: &[u8]| decoded = decode_sync_masks(p),
    ))?;
    let m = decoded.ok_or(BAD_REPLY)?;
    set_post_topology(links, m.initialized);
    Ok(m)
}

/// Replaces every link's post-topology state with its bit in `initialized` (`KN+0x358`).
fn set_post_topology(links: &mut [LinkCtl], initialized: u64) {
    for l in links.iter_mut() {
        l.post_topology = link_in(initialized, l.link_id);
    }
}

/// Issues a control whose input is zero and whose outputs the sequence does not use.
fn issue_zeroed(gsp: &mut dyn GspNvlinkIssuer, id: u32, len: usize) -> Result<(), NvStatus> {
    let mut buf = [0u8; MAX_ZEROED_BYTES];
    ok(gsp.issue(id, &mut buf[..len]))
}

/// The construct and load stage of one GPU (stock PreInit, IsPresent and StateLoad), in stock order:
/// device info (twice, PreInit and IsPresent), one ioctrl query per ioctrl bit, sync masks, the
/// core-device register reads, init-disabled processing, the second sync, program link speed,
/// the tail sync, then the link-enable, active-status and buffer-ready controls.
///
/// GSP-side outputs are checked, not trusted. Links that GSP does not report as usable, or that it
/// reports as init-disabled or VBIOS-disabled, are marked `excluded` and get no further control.
/// Any failure, or a GPU with no usable link, returns its status and the caller keeps PCIe.
pub fn construct_and_load(
    gsp: &mut dyn GspNvlinkIssuer,
    ver: NvlinkVersion,
    links: &mut [LinkCtl],
) -> NvStatus {
    match construct_and_load_steps(gsp, u32::from(ver.wire_version()), links) {
        Ok(()) => NvStatus::OK,
        Err(st) => st,
    }
}

fn construct_and_load_steps(
    gsp: &mut dyn GspNvlinkIssuer,
    wire: u32,
    links: &mut [LinkCtl],
) -> Result<(), NvStatus> {
    let info = device_info(gsp, wire)?;
    device_info(gsp, wire)?;
    for l in links.iter_mut() {
        l.discovered = link_in(info.discovered, l.link_id);
    }
    for ioctrl in ioctrl_bits(info.ioctrl_mask) {
        let mut p = [0u8; 0x20];
        ok(encode_ioctrl_query(&mut p, ioctrl))?;
        ok(gsp.issue(cmd::IOCTRL_DEVICE_INFO, &mut p))?;
    }

    // The first two passes send the masks as constructed: only `discovered` is set.
    let load_input = SyncInput {
        discovered: info.discovered,
        ..SyncInput::default()
    };
    sync_masks(gsp, links, load_input)?;
    issue_zeroed(gsp, cmd::GET_NUM_ACTIVE_LINK_PER_IOCTRL, 4)?;
    issue_zeroed(gsp, cmd::CORE_REG_0AC8, 4)?;
    issue_zeroed(gsp, cmd::PROCESS_INIT_DISABLED, 0x20)?;
    sync_masks(gsp, links, load_input)?;
    // `PROGRAM_LINK_SPEED` input: the `valid` byte is 0 because the stock platform helper returns
    // NOT_SUPPORTED in this build, and the second word is uninitialised stock stack data, written as 0.
    issue_zeroed(gsp, cmd::PROGRAM_LINK_SPEED, 0x0c)?;
    // The tail pass is `FilterBridgeLinks_TU102`. No link is registered yet, so connected and
    // bridged are 0 and only bridge-sensable (= discovered) is added.
    let filtered = bridge_sync_input(links, info.discovered);
    let sync = sync_masks(gsp, links, filtered)?;

    if links.is_empty() {
        return Ok(());
    }
    let usable = info.usable & !(sync.init_disabled | sync.vbios_disabled);
    for l in links.iter_mut() {
        if !link_in(usable, l.link_id) {
            l.excluded = true;
        }
        l.enabled = !l.excluded;
    }
    let enabled = links
        .iter()
        .filter(|l| !l.excluded)
        .fold(0u32, |m, l| m | (1u32 << l.link_id));
    if enabled == 0 {
        return Err(BAD_REPLY);
    }

    issue_zeroed(gsp, cmd::ENABLE_LINKS, 0)?;
    let mut act = [0u8; LINK_ACTIVE_BYTES];
    ok(encode_link_active_query(&mut act, enabled, false))?;
    ok(gsp.issue(cmd::LINK_ACTIVE_STATUS, &mut act))?;
    if links
        .iter()
        .filter(|l| !l.excluded)
        .all(|l| decode_link_active(&act, l.link_id))
    {
        let mut s = [0u8; 0x10];
        ok(encode_link_state_0aae(&mut s))?;
        ok(gsp.issue(cmd::LINK_STATE_0AAE, &mut s))?;
    }
    let mut q = [0u8; 0x10];
    ok(encode_program_buffer_ready(&mut q))?;
    ok(gsp.issue(cmd::PROGRAM_BUFFERREADY, &mut q))
}

/// Brings up a bridged pair after both GPUs are loaded, `a` being the GPU the core library
/// registered first: construct and load on each side, OFF -> SAFE over both GPUs' links
/// together, token discovery,
/// the topology controls driven from `a` ([`activate_connections`]), then SAFE -> HS for `a`'s
/// links to `b` and `b`'s links to `a` (`_nv042093rm` from each GPU's PostLoad). Any failure
/// returns its status; the caller then keeps the PCIe path.
pub fn bring_up_pair(a: &mut GpuEnd<'_>, b: &mut GpuEnd<'_>, ver: NvlinkVersion) -> NvStatus {
    let st = construct_and_load(a.gsp, ver, a.links);
    if st != NvStatus::OK {
        return st;
    }
    let st = construct_and_load(b.gsp, ver, b.links);
    if st != NvStatus::OK {
        return st;
    }
    let st = off_to_safe_ends(&mut [view(a), view(b)], ver);
    if st != NvStatus::OK {
        return st;
    }
    let st = discover(a, b, ver);
    if st != NvStatus::OK {
        return st;
    }
    let wire = u32::from(ver.wire_version());
    let mut ends = [view(a), view(b)];
    let st = activate_connections(&mut ends);
    if st != NvStatus::OK {
        return st;
    }
    let st = train_to_active(&mut ends, 0, wire);
    if st != NvStatus::OK {
        return st;
    }
    train_to_active(&mut ends, 1, wire)
}

/// The TU102 pair pass. `None` when the pass is not enabled for this family, and then no control is
/// issued. Otherwise the status of [`bring_up_pair`].
pub fn run_pair_pass(
    opt_in: bool,
    family: ArchFamily,
    a: &mut GpuEnd<'_>,
    b: &mut GpuEnd<'_>,
    ver: NvlinkVersion,
) -> Option<NvStatus> {
    pass_enabled(opt_in, family, true).then(|| bring_up_pair(a, b, ver))
}

/// `knvlinkCoreGetRemoteDeviceInfo` (`_nv041924rm`) run on `ends[0]` after discovery, in stock
/// order:
///
/// 1. For each enabled link of GPU 0 whose connection is not reported yet: `UPDATE_LINK_CONNECTION`
///    (`0x20800a82`) on GPU 0.
/// 2. For each such link L to GPU 1, in link order: `UPDATE_PEER_LINK_MASK` (`0x20800a7d`) on
///    GPU 0 with the mask so far plus L, `ENABLE_LINKS_POST_TOPOLOGY` (`0x20800a83`) with `BIT(L)`
///    on GPU 0, then for the remote link R: `UPDATE_LINK_CONNECTION` on GPU 1 when R's connection
///    was not reported yet, `UPDATE_PEER_LINK_MASK` and `ENABLE_LINKS_POST_TOPOLOGY(BIT(R))` on
///    GPU 1. A peer mask equal to the last one sent and a link GSP already reports initialized
///    are not sent again.
/// 3. `knvlinkUpdateCurrentConfig` (with its CE remap, [`update_ce_mappings`]) on GPU 0, then on
///    GPU 1 when a peer link was activated (statuses ignored, as stock does).
///
/// Any failed control in steps 1 and 2 returns its status.
fn activate_connections(ends: &mut [View<'_>; 2]) -> NvStatus {
    let pending = enabled_mask(ends[0].links);
    for l in ends[0].links.iter_mut() {
        if !link_in(u64::from(pending), l.link_id) || l.remote.is_none() || l.connection_reported {
            continue;
        }
        l.connection_reported = true;
        let st = report_connection(&mut *ends[0].gsp, l);
        if st != NvStatus::OK {
            return st;
        }
    }
    let (inst0, inst1, pci1) = (ends[0].inst, ends[1].inst, ends[1].pci);
    let mut peer_masks = [0u64; 2];
    let mut changed = false;
    let mut peer_activated = false;
    for li in 0..ends[0].links.len() {
        let l = ends[0].links[li];
        let Some(r) = l.remote else { continue };
        if !link_in(u64::from(pending), l.link_id) || !l.connection_reported {
            continue;
        }
        changed = true;
        if r.device_type != DEVICE_TYPE_GPU || !r.pci.same_dbdf(&pci1) {
            continue;
        }
        let st = activate_end(&mut ends[0], &mut peer_masks[0], inst1, li);
        if st != NvStatus::OK {
            return st;
        }
        let Some(ri) = ends[1]
            .links
            .iter()
            .position(|x| x.link_id == r.link_number)
        else {
            continue;
        };
        let was_reported = ends[1].links[ri].connection_reported;
        ends[1].links[ri].connection_reported = true;
        if !was_reported {
            let v = &mut ends[1];
            let st = report_connection(&mut *v.gsp, &v.links[ri]);
            if st != NvStatus::OK {
                return st;
            }
        }
        let st = activate_end(&mut ends[1], &mut peer_masks[1], inst0, ri);
        if st != NvStatus::OK {
            return st;
        }
        peer_activated = true;
    }
    if changed {
        let v = &mut ends[0];
        let _ = update_current_config(&mut *v.gsp, v.links, peer_masks[0]);
        if peer_activated {
            let v = &mut ends[1];
            let _ = update_current_config(&mut *v.gsp, v.links, peer_masks[1]);
        }
    }
    NvStatus::OK
}

/// One end of an activated peer connection: `knvlinkSetLinkMaskToPeer` (`_nv042070rm`, skipped
/// when the mask is unchanged) with link `li` added, then `EnableLinksPostTopology_GV100`
/// (`_nv041957rm`, skipped when GSP already reports the link initialized) with `BIT(link)`; its
/// reply replaces the initialized mask.
fn activate_end(v: &mut View<'_>, sent_mask: &mut u64, peer_inst: u32, li: usize) -> NvStatus {
    let link = v.links[li].link_id;
    let mask = *sent_mask | (1u64 << link);
    if mask != *sent_mask {
        *sent_mask = mask;
        let mut p = [0u8; PEER_LINK_MASK_BYTES];
        let st = encode_peer_link_mask(&mut p, peer_inst, mask);
        if st != NvStatus::OK {
            return st;
        }
        let st = v.gsp.issue(cmd::UPDATE_PEER_LINK_MASK, &mut p);
        if st != NvStatus::OK {
            return st;
        }
    }
    if v.links[li].post_topology {
        return NvStatus::OK;
    }
    let mut en = [0u8; 8];
    let st = encode_enable_post_topology(&mut en, 1u32 << link);
    if st != NvStatus::OK {
        return st;
    }
    let st = v.gsp.issue(cmd::ENABLE_LINKS_POST_TOPOLOGY, &mut en);
    if st == NvStatus::OK {
        set_post_topology(v.links, u64::from(le::idx::u32(&en, 4)));
    }
    st
}

/// `knvlinkUpdateLinkConnectionStatus` (`_nv042102rm`): `UPDATE_LINK_CONNECTION` for link `l`.
fn report_connection(gsp: &mut dyn GspNvlinkIssuer, l: &LinkCtl) -> NvStatus {
    let Some(r) = l.remote else {
        return BAD_REPLY;
    };
    let mut p = [0u8; LINK_CONNECTION_BYTES];
    let st = encode_link_connection(&mut p, l.link_id, l.rxdet_lanes, &r);
    if st != NvStatus::OK {
        return st;
    }
    gsp.issue(cmd::UPDATE_LINK_CONNECTION, &mut p)
}

/// `UPDATE_LINK_CONNECTION`: remote device type at `+0`, remote SID at `+8`, linkId at `+0x10`,
/// `laneRxdetStatusMask` at `+0x14`, remote link number at `+0x18`, remote PCI device ID at
/// `+0x1c`, domain at `+0x20`, bus/device/function at `+0x24..+0x26`, and `bConnected` at `+0x27`.
pub fn encode_link_connection(
    p: &mut [u8],
    link_id: u32,
    rxdet_lanes: u32,
    r: &RemoteEnd,
) -> NvStatus {
    let st = sized_zeroed(p, LINK_CONNECTION_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u64(p, 0, r.device_type);
    le::idx::put_u64(p, 8, r.chip_sid);
    le::idx::put_u32(p, 0x10, link_id);
    le::idx::put_u32(p, 0x14, rxdet_lanes);
    le::idx::put_u32(p, 0x18, r.link_number);
    le::idx::put_u32(p, 0x1c, r.pci.pci_device_id);
    le::idx::put_u32(p, 0x20, r.pci.domain);
    p[0x24] = r.pci.bus;
    p[0x25] = r.pci.device;
    p[0x26] = 0;
    p[0x27] = CONNECTED_LINK_FLAG;
    NvStatus::OK
}
