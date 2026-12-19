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
/// Mask word of the init-disabled and VBIOS-disabled outputs of `SYNC_LINK_MASKS_AND_VBIOS_INFO`.
const SYNC_OUT_VBIOS_MASK: usize = 0x70;
const SYNC_OUT_INIT_DISABLED_MASK: usize = 0x88;
/// Local SID the TU102 pass reports to the peer. Stock sends 0 on TU102 unless GSP reports one.
pub const TU102_LOCAL_SID: u64 = 0;

const SYNC_FLAG: bool = false;
const DL_POLL_ITERS: u32 = 70;
const SUBLINK_POLL_ITERS: u32 = 70;
const HS_POLL_ITERS: u32 = 7000;
const POLL_STEP_US: u32 = 1000;
const MAX_SAFE_RETRIES: u8 = 7;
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
pub fn decode_mode_reply(p: &[u8]) -> u32 {
    le::idx::u32(p, 0x10)
}

/// Reads the `(sublinkMode, sublinkSubMode)` reply of a `GET_TX/RX_SUBLINK_MODE`.
pub fn decode_sublink_reply(p: &[u8]) -> (u32, u32) {
    (le::idx::u32(p, 0x10), le::idx::u32(p, 0x14))
}

/// Reads the token returned by `READ_DISCOVERY_TOKEN` (`+0x18`).
pub fn decode_token_reply(p: &[u8]) -> u64 {
    le::idx::u64(p, 0x18)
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
/// writes), which the notes record by offset only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LinkCtl {
    pub link_id: u32,
    /// This link's discovery token (the stock core library uses the link's kernel address).
    pub token: u64,
    /// The local SID reported to the peer as `chip_sid` (0 on TU102 unless GSP reports one).
    pub local_sid: u64,
    pub dl: u32,
    pub tx: u32,
    pub rx: u32,
    pub rx_detected: bool,
    pub excluded: bool,
    pub safe_timeout: bool,
    pub failed: bool,
    pub retries: u8,
    pub token_writes: u8,
    pub remote: Option<RemoteEnd>,
    pub active: bool,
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
    if st == NvStatus::OK {
        l.dl = decode_mode_reply(&p);
    }
    st
}

fn set_dl(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl, mode: u32) -> NvStatus {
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
    let st = gsp.issue(cmd::CORE_CALLBACK, &mut p);
    if st == NvStatus::OK {
        l.dl = mode;
    }
    st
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

/// `GET_RX_SUBLINK_DETECT`: a non-zero lane mask means the receiver is not detected yet.
fn get_rx_detect(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) -> NvStatus {
    let mut p = [0u8; CALLBACK_BYTES];
    let st = put_callback_header(&mut p, l.link_id, CallbackType::GetRxSublinkDetect);
    if st != NvStatus::OK {
        return st;
    }
    gsp.issue(cmd::CORE_CALLBACK, &mut p)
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
    let st = gsp.issue(cmd::CORE_CALLBACK, &mut p);
    if st != NvStatus::OK {
        return Err(st);
    }
    Ok(decode_sublink_reply(&p))
}

/// Polls `GET_DL_LINK_MODE` until the link reaches `want`, at most `iters` times, one
/// `POLL_STEP_US` apart. Returns whether it was reached.
fn poll_dl(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl, want: u32, iters: u32) -> bool {
    for _ in 0..iters {
        if get_dl(gsp, l) == NvStatus::OK && l.dl == want {
            return true;
        }
        gsp.delay_us(POLL_STEP_US);
    }
    false
}

/// Polls one sublink until it reports `(mode, submode)`.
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

/// OFF -> SAFE for every link of one GPU, the TU102 path (`KernelNvlink+0x2bc == 4`, flags 0).
///
/// Runs the core library's phases in stock order: DL reads, RX termination and RX-detect for
/// links not yet detected, TX common-mode, RX calibration, TX common-mode disable and data ready,
/// then DL -> SAFE with bounded retries, then the SAFE settle polls. Phases A and I (NVLink 3.x
/// negotiation) are skipped because they apply only above version 4.
pub fn off_to_safe(
    gsp: &mut dyn GspNvlinkIssuer,
    ver: NvlinkVersion,
    links: &mut [LinkCtl],
) -> NvStatus {
    let wire = ver.wire_version();
    for l in links.iter_mut().filter(|l| !l.excluded) {
        let st = get_dl(gsp, l);
        if st != NvStatus::OK {
            return st;
        }
    }
    if wire > 3 {
        for l in links.iter_mut().filter(|l| !l.excluded) {
            if !l.rx_detected && !(1..=5).contains(&l.dl) && l.rx != sublink::RX_CAL {
                let st = set_rx(gsp, l, sublink::RX_INIT_TERM);
                if st != NvStatus::OK {
                    return st;
                }
            }
        }
        for l in links.iter_mut().filter(|l| !l.excluded && !l.rx_detected) {
            let _ = get_dl(gsp, l);
        }
        for l in links.iter_mut().filter(|l| !l.excluded) {
            if l.rx_detected {
                continue;
            }
            if l.dl == dl::OFF || l.dl > 5 {
                if l.rx != sublink::RX_CAL {
                    let st = set_rx_detect(gsp, l);
                    if st != NvStatus::OK {
                        return st;
                    }
                }
            } else if (1..=2).contains(&l.dl) {
                l.rx_detected = true;
            }
        }
    }
    for l in links.iter_mut().filter(|l| !l.excluded && !l.rx_detected) {
        let _ = get_dl(gsp, l);
    }
    for l in links.iter_mut().filter(|l| !l.excluded) {
        if l.rx_detected || (l.dl != dl::OFF && l.dl <= 5) {
            continue;
        }
        if get_rx_detect(gsp, l) == NvStatus::OK {
            l.rx_detected = true;
        }
    }
    for l in links.iter_mut() {
        if l.trainable() && !(1..=5).contains(&l.dl) && !(8..=10).contains(&l.tx) {
            if set_tx(gsp, l, sublink::TX_COMMON_MODE) != NvStatus::OK {
                l.excluded = true;
            }
        }
    }
    for l in links.iter_mut() {
        if l.trainable() {
            let _ = get_dl(gsp, l);
        }
    }
    for l in links.iter_mut() {
        if l.trainable() && l.rx != sublink::RX_CAL {
            let st = set_rx(gsp, l, sublink::RX_CAL);
            if st != NvStatus::OK {
                return st;
            }
        }
    }
    for l in links.iter_mut() {
        if l.trainable() && !matches!(l.tx, 9 | 10) {
            let st = set_tx(gsp, l, sublink::TX_COMMON_MODE_DISABLE);
            if st != NvStatus::OK {
                return st;
            }
        }
    }
    for l in links.iter_mut() {
        if l.trainable() && l.tx != sublink::TX_DATA_READY {
            let st = set_tx(gsp, l, sublink::TX_DATA_READY);
            if st != NvStatus::OK {
                return st;
            }
        }
    }
    for l in links.iter_mut() {
        if l.trainable() {
            let _ = get_dl(gsp, l);
        }
    }
    for l in links.iter_mut() {
        if !l.trainable() || matches!(l.dl, dl::HS | dl::SAFE) || l.failed {
            continue;
        }
        if l.retries > MAX_SAFE_RETRIES && wire <= 4 {
            l.failed = true;
        } else {
            let st = set_dl(gsp, l, dl::SAFE);
            if st != NvStatus::OK {
                return st;
            }
            l.retries = l.retries.saturating_add(1);
        }
    }
    for l in links.iter_mut() {
        if l.excluded || !l.rx_detected {
            continue;
        }
        let dl_ok = poll_dl(gsp, l, dl::SAFE, DL_POLL_ITERS);
        let tx_ok = poll_sublink(gsp, l, true, (sublink::SAFE, 0), SUBLINK_POLL_ITERS);
        let rx_ok = poll_sublink(gsp, l, false, (sublink::SAFE, 0), SUBLINK_POLL_ITERS);
        l.safe_timeout = !(dl_ok && tx_ok && rx_ok);
    }
    gsp.delay_us(POLL_STEP_US);
    NvStatus::OK
}

/// Token exchange between two GPUs (`_nv047748rm`): each eligible link writes its token, then
/// the other GPU's eligible links read; a read that matches connects the pair.
pub fn discover(a: &mut GpuEnd<'_>, b: &mut GpuEnd<'_>, ver: NvlinkVersion) -> NvStatus {
    let wire = ver.wire_version();
    let st = write_and_read(a, b, wire);
    if st != NvStatus::OK {
        return st;
    }
    write_and_read(b, a, wire)
}

fn write_and_read(w: &mut GpuEnd<'_>, r: &mut GpuEnd<'_>, wire: u8) -> NvStatus {
    for wi in 0..w.links.len() {
        let writer = w.links[wi];
        if !writer.trainable()
            || writer.remote.is_some()
            || writer.token_writes >= MAX_TOKEN_WRITES
            || !matches!(writer.dl, dl::HS | dl::SAFE)
        {
            continue;
        }
        let mut p = [0u8; CALLBACK_BYTES];
        let st =
            encode_discovery_token(&mut p, writer.link_id, true, u32::from(wire), writer.token);
        if st != NvStatus::OK {
            return st;
        }
        // Stock ignores the status of the token write. A write that did not land leaves no token
        // for the reads below to match, so the pair does not form and the GPU keeps PCIe.
        let _ = w.gsp.issue(cmd::CORE_CALLBACK, &mut p);
        w.links[wi].token_writes = w.links[wi].token_writes.saturating_add(1);
        for ri in 0..r.links.len() {
            let reader = r.links[ri];
            if !reader.trainable() || reader.remote.is_some() {
                continue;
            }
            let mut q = [0u8; CALLBACK_BYTES];
            let st = encode_discovery_token(&mut q, reader.link_id, false, u32::from(wire), 0);
            if st != NvStatus::OK {
                return st;
            }
            // A failed read writes no reply, so it never matches a non-zero token.
            let read_ok = r.gsp.issue(cmd::CORE_CALLBACK, &mut q) == NvStatus::OK;
            if read_ok && decode_token_reply(&q) == writer.token {
                connect(w, wi, r, ri);
                break;
            }
        }
    }
    NvStatus::OK
}

/// Records the connection on both ends: each end's remote is the other GPU's link.
fn connect(a: &mut GpuEnd<'_>, ai: usize, b: &mut GpuEnd<'_>, bi: usize) {
    let (la, lb) = (a.links[ai], b.links[bi]);
    a.links[ai].remote = Some(RemoteEnd {
        device_type: DEVICE_TYPE_GPU,
        chip_sid: lb.local_sid,
        link_number: lb.link_id,
        pci: b.pci,
    });
    b.links[bi].remote = Some(RemoteEnd {
        device_type: DEVICE_TYPE_GPU,
        chip_sid: la.local_sid,
        link_number: la.link_id,
        pci: a.pci,
    });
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

/// Bridged-link mask for `GET_NVLINK_CAPS` (`FilterBridgeLinks`, TU102): the links whose core
/// link was rx-detected.
pub fn bridged_mask(links: &[LinkCtl]) -> u64 {
    links.iter().fold(0u64, |m, l| {
        if l.rx_detected {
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
/// on each GPU for its own peer ID, then per GPU pre-setup, current config and post-setup.
/// Returns the peer ID of each side. A pair with no connecting link is `NOT_SUPPORTED`.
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

fn setup_peer(g: &mut GpuEnd<'_>, id: u32, mask: u64) -> Result<(), NvStatus> {
    let mut pre = [0u8; 0x18];
    ok(encode_pre_setup_peer(&mut pre, id, mask))?;
    issue_checked(g, cmd::PRE_SETUP_NVLINK_PEER, &mut pre)?;
    let mut cfg = [0u8; 1];
    encode_update_current_config(&mut cfg);
    issue_checked(g, cmd::UPDATE_CURRENT_CONFIG, &mut cfg)?;
    let mut post = [0u8; 4];
    ok(encode_post_setup_peer(&mut post, id))?;
    issue_checked(g, cmd::POST_SETUP_NVLINK_PEER, &mut post)
}

/// Trains one connection from SAFE to HS (`_nv047804rm`, the legacy path for versions <= 4):
/// PRBS-enable and HS TX on both ends, sublink polls, PRE_HS on both ends and HS on the first,
/// then the HS poll and the post-HS steps. Returns the first training error, but still runs the
/// post-HS steps on both ends.
pub fn train_pair_to_hs(
    g0: &mut dyn GspNvlinkIssuer,
    l0: &mut LinkCtl,
    r0: RemoteEnd,
    g1: &mut dyn GspNvlinkIssuer,
    l1: &mut LinkCtl,
    r1: RemoteEnd,
    wire: u32,
) -> NvStatus {
    let mut first_err = NvStatus::OK;
    let mut note = |st: NvStatus| {
        if first_err == NvStatus::OK {
            first_err = st;
        }
    };
    note(set_tx(g0, l0, sublink::TX_PRBS_EN));
    note(set_tx(g1, l1, sublink::TX_PRBS_EN));
    note(set_tx(g0, l0, sublink::TX_HS));
    note(set_tx(g1, l1, sublink::TX_HS));
    let end0_tx = poll_sublink(g0, l0, true, (sublink::TX_HS, 0), HS_POLL_ITERS);
    let end1_rx = poll_sublink(g1, l1, false, (sublink::TX_HS, 0), HS_POLL_ITERS);
    if !(end0_tx && end1_rx) {
        note(TRAIN_FAILED);
    }
    let end1_tx = poll_sublink(g1, l1, true, (sublink::TX_HS, 0), HS_POLL_ITERS);
    let end0_rx = poll_sublink(g0, l0, false, (sublink::TX_HS, 0), HS_POLL_ITERS);
    if !(end1_tx && end0_rx) {
        note(TRAIN_FAILED);
    }
    let mut p0 = [0u8; CALLBACK_BYTES];
    let mut p1 = [0u8; CALLBACK_BYTES];
    note(encode_pre_hs(
        &mut p0,
        l0.link_id,
        r0.device_type as u32,
        wire,
    ));
    note(encode_pre_hs(
        &mut p1,
        l1.link_id,
        r1.device_type as u32,
        wire,
    ));
    note(g0.issue(cmd::CORE_CALLBACK, &mut p0));
    note(g1.issue(cmd::CORE_CALLBACK, &mut p1));
    note(set_dl(g0, l0, dl::HS));
    if !poll_dl(g1, l1, dl::HS, HS_POLL_ITERS) {
        note(TRAIN_FAILED);
    }
    note(post_hs(g0, l0));
    note(post_hs(g1, l1));
    first_err
}

/// The post-HS steps on one end: training complete, POST_HS sublink, TRAFFIC_SETUP, ENABLE_PM.
/// Every step runs even after a failure; the first failure is returned.
fn post_hs(gsp: &mut dyn GspNvlinkIssuer, l: &mut LinkCtl) -> NvStatus {
    let mut t = [0u8; CALLBACK_BYTES];
    let _ = put_callback_header(&mut t, l.link_id, CallbackType::TrainingComplete);
    let steps = [
        gsp.issue(cmd::CORE_CALLBACK, &mut t),
        set_tx(gsp, l, sublink::TX_POST_HS),
        set_dl(gsp, l, dl::TRAFFIC_SETUP),
        set_dl(gsp, l, dl::ENABLE_PM),
    ];
    steps
        .into_iter()
        .find(|st| *st != NvStatus::OK)
        .unwrap_or(NvStatus::OK)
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

/// The init-disabled and VBIOS-disabled link masks of a `SYNC_LINK_MASKS_AND_VBIOS_INFO` reply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncMasks {
    pub init_disabled: u64,
    pub vbios_disabled: u64,
}

/// Encodes the `SYNC_LINK_MASKS_AND_VBIOS_INFO` input (`0xb0` bytes): `discovered` at `+0`, then
/// the connected, bridge-sensable and bridged masks, all zero at load. Each mask is a legacy scalar
/// followed by a `{u8 lenMasks = 1; u64 masks[1]}` at `+8` (`NV2080_CTRL_NVLINK_LINK_MASK`). The
/// legacy scalar and the mask word carry the same value (580.95.05 `knvlinkSyncLinkMasksAndVbiosInfo`).
pub fn encode_sync_masks(p: &mut [u8], discovered: u64) -> NvStatus {
    let st = sized_zeroed(p, SYNC_MASKS_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    put_link_mask(p, 0, true, discovered);
    put_link_mask(p, 0x18, false, 0);
    put_link_mask(p, 0x30, true, 0);
    put_link_mask(p, 0x48, false, 0);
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

/// Reads the init-disabled and VBIOS-disabled mask words of a `SYNC_LINK_MASKS_AND_VBIOS_INFO` reply.
pub fn decode_sync_masks(p: &[u8]) -> SyncMasks {
    SyncMasks {
        init_disabled: le::idx::u64(p, SYNC_OUT_INIT_DISABLED_MASK),
        vbios_disabled: le::idx::u64(p, SYNC_OUT_VBIOS_MASK),
    }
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

fn sync_masks(gsp: &mut dyn GspNvlinkIssuer, discovered: u64) -> Result<SyncMasks, NvStatus> {
    let mut decoded = None;
    ok(gsp.issue_block(
        cmd::SYNC_LINK_MASKS,
        SYNC_MASKS_BYTES,
        &mut |p: &mut [u8]| encode_sync_masks(p, discovered),
        &mut |p: &[u8]| decoded = Some(decode_sync_masks(p)),
    ))?;
    decoded.ok_or(BAD_REPLY)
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
    for ioctrl in ioctrl_bits(info.ioctrl_mask) {
        let mut p = [0u8; 0x20];
        ok(encode_ioctrl_query(&mut p, ioctrl))?;
        ok(gsp.issue(cmd::IOCTRL_DEVICE_INFO, &mut p))?;
    }

    sync_masks(gsp, info.discovered)?;
    issue_zeroed(gsp, cmd::GET_NUM_ACTIVE_LINK_PER_IOCTRL, 4)?;
    issue_zeroed(gsp, cmd::CORE_REG_0AC8, 4)?;
    issue_zeroed(gsp, cmd::PROCESS_INIT_DISABLED, 0x20)?;
    sync_masks(gsp, info.discovered)?;
    // `PROGRAM_LINK_SPEED` input: the `valid` byte is 0 because the stock platform helper returns
    // NOT_SUPPORTED in this build, and the second word is uninitialised stock stack data, written as 0.
    issue_zeroed(gsp, cmd::PROGRAM_LINK_SPEED, 0x0c)?;
    let sync = sync_masks(gsp, info.discovered)?;

    if links.is_empty() {
        return Ok(());
    }
    let usable = info.usable & !(sync.init_disabled | sync.vbios_disabled);
    for l in links.iter_mut() {
        if !link_in(usable, l.link_id) {
            l.excluded = true;
        }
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

/// Brings up a bridged pair after both GPUs are post-loaded: construct and load on each side, OFF ->
/// SAFE on each side, token discovery, the peer mask and post-topology controls, SAFE -> HS on every
/// discovered connection, then the active check. Any failure returns its status; the caller then
/// keeps the PCIe path.
pub fn bring_up_pair(a: &mut GpuEnd<'_>, b: &mut GpuEnd<'_>, ver: NvlinkVersion) -> NvStatus {
    let st = construct_and_load(a.gsp, ver, a.links);
    if st != NvStatus::OK {
        return st;
    }
    let st = construct_and_load(b.gsp, ver, b.links);
    if st != NvStatus::OK {
        return st;
    }
    let st = off_to_safe(a.gsp, ver, a.links);
    if st != NvStatus::OK {
        return st;
    }
    let st = off_to_safe(b.gsp, ver, b.links);
    if st != NvStatus::OK {
        return st;
    }
    let st = discover(a, b, ver);
    if st != NvStatus::OK {
        return st;
    }
    let st = program_topology(a, b.inst, b.pci);
    if st != NvStatus::OK {
        return st;
    }
    let st = program_topology(b, a.inst, a.pci);
    if st != NvStatus::OK {
        return st;
    }
    let st = train_connections(a, b, ver.wire_version().into());
    if st != NvStatus::OK {
        return st;
    }
    let st = check_active(a);
    if st != NvStatus::OK {
        return st;
    }
    check_active(b)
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

/// Per-GPU post-topology controls, in stock order: peer link mask (`0x20800a7d`, peer's instance
/// as `gpuInst`), enable links (`0x20800a83`), link connection per connected link (`0x20800a82`),
/// then current config (`0x20800a78`).
fn program_topology(g: &mut GpuEnd<'_>, peer_inst: u32, peer_pci: GpuPci) -> NvStatus {
    let peer_mask = peer_link_mask(g.links, &peer_pci);
    if peer_mask != 0 {
        let mut p = [0u8; PEER_LINK_MASK_BYTES];
        let st = encode_peer_link_mask(&mut p, peer_inst, peer_mask);
        if st != NvStatus::OK {
            return st;
        }
        let st = g.gsp.issue(cmd::UPDATE_PEER_LINK_MASK, &mut p);
        if st != NvStatus::OK {
            return st;
        }
    }
    let mask = connected_mask(g.links);
    let mut en = [0u8; 8];
    let st = encode_enable_post_topology(&mut en, mask);
    if st != NvStatus::OK {
        return st;
    }
    let st = g.gsp.issue(cmd::ENABLE_LINKS_POST_TOPOLOGY, &mut en);
    if st != NvStatus::OK {
        return st;
    }
    for l in g.links.iter() {
        let Some(r) = l.remote else { continue };
        let mut p = [0u8; LINK_CONNECTION_BYTES];
        let st = encode_link_connection(&mut p, l.link_id, &r);
        if st != NvStatus::OK {
            return st;
        }
        let st = g.gsp.issue(cmd::UPDATE_LINK_CONNECTION, &mut p);
        if st != NvStatus::OK {
            return st;
        }
    }
    let mut cfg = [0u8; 1];
    encode_update_current_config(&mut cfg);
    g.gsp.issue(cmd::UPDATE_CURRENT_CONFIG, &mut cfg)
}

/// Mask of the links that have a remote end.
fn connected_mask(links: &[LinkCtl]) -> u32 {
    links.iter().fold(0u32, |m, l| {
        if l.remote.is_some() {
            m | (1u32 << l.link_id)
        } else {
            m
        }
    })
}

/// `UPDATE_LINK_CONNECTION`: remote device type at `+0`, remote SID at `+8`, linkId at `+0x10`,
/// remote link number at `+0x18`, remote PCI device ID at `+0x1c`, domain at `+0x20`,
/// bus/device/function at `+0x24..+0x26`, and `bConnected` at `+0x27`.
pub fn encode_link_connection(p: &mut [u8], link_id: u32, r: &RemoteEnd) -> NvStatus {
    let st = sized_zeroed(p, LINK_CONNECTION_BYTES);
    if st != NvStatus::OK {
        return st;
    }
    le::idx::put_u64(p, 0, r.device_type);
    le::idx::put_u64(p, 8, r.chip_sid);
    le::idx::put_u32(p, 0x10, link_id);
    le::idx::put_u32(p, 0x18, r.link_number);
    le::idx::put_u32(p, 0x1c, r.pci.pci_device_id);
    le::idx::put_u32(p, 0x20, r.pci.domain);
    p[0x24] = r.pci.bus;
    p[0x25] = r.pci.device;
    p[0x26] = 0;
    p[0x27] = CONNECTED_LINK_FLAG;
    NvStatus::OK
}

/// Trains every connection once, from the lower GPU instance's side (the link master), and
/// marks both ends' DL as HS on success.
fn train_connections(a: &mut GpuEnd<'_>, b: &mut GpuEnd<'_>, wire: u32) -> NvStatus {
    for ai in 0..a.links.len() {
        let Some(ra) = a.links[ai].remote else {
            continue;
        };
        if a.links[ai].dl == dl::HS {
            continue;
        }
        let Some(bi) = b.links.iter().position(|l| l.link_id == ra.link_number) else {
            return TRAIN_FAILED;
        };
        let (la, lb) = (&mut a.links[ai], &mut b.links[bi]);
        if la.dl != dl::SAFE || lb.dl != dl::SAFE {
            return TRAIN_FAILED;
        }
        let Some(rb) = lb.remote else {
            return TRAIN_FAILED;
        };
        let st = train_pair_to_hs(&mut *a.gsp, la, ra, &mut *b.gsp, lb, rb, wire);
        if st != NvStatus::OK {
            return st;
        }
    }
    NvStatus::OK
}

/// `LINK_ACTIVE_STATUS` (active-only) over the connected links of one GPU; every connected link
/// must report active, otherwise the bring-up fails with `TRAIN_FAILED`.
fn check_active(g: &mut GpuEnd<'_>) -> NvStatus {
    let mut p = [0u8; LINK_ACTIVE_BYTES];
    let st = encode_link_active_query(&mut p, connected_mask(g.links), true);
    if st != NvStatus::OK {
        return st;
    }
    let st = g.gsp.issue(cmd::LINK_ACTIVE_STATUS, &mut p);
    if st != NvStatus::OK {
        return st;
    }
    for l in g.links.iter_mut() {
        if l.remote.is_some() {
            l.active = decode_link_active(&p, l.link_id);
            if !l.active {
                return TRAIN_FAILED;
            }
        }
    }
    NvStatus::OK
}
