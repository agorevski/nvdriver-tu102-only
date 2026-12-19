//! TU102 (Turing, GSP-RM) NVLink pass behind the opt-in `tu102_nvlink` module parameter.
//!
//! When a Turing GPU's device node is opened and the GPU is attached (it then has its RM GPU
//! instance), the pass pairs it with another attached Turing GPU through the internal NVLink
//! controls of `nv_rs_core::gpu::nvlink_gsp` (construct and load, OFF -> SAFE, discovery,
//! topology, SAFE -> HS, active check), creates the NVLink peer, and publishes the trained links as
//! GPU facts. The NVLink caps, P2P caps and P2P transport answers read those facts. Any error leaves
//! both GPUs on the PCIe path. Every poll is bounded by the sequencer; nothing here panics.
//!
//! The whole pass runs with the RM API node lock held: it is what serializes GSP-RM RPCs on a GPU
//! (shared scratch buffer and command queue), and the peer is already serving clients.
//!
//! The discovery token is a unique, nonzero value per link object (stock uses the link's kernel
//! address; matching needs only uniqueness), and the local SID is 0 as stock sends on TU102 unless
//! GSP reports one. The GPU instance is the RM instance from the attach table.

use crate::ga10x;
use crate::ga10x_gsp;
use crate::rmapi_node::{self, Tu102GpuState};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::chip_arch::ArchFamily;
use nv_rs_core::gpu::nvlink::{NvlinkLiveLinkInfo, NvlinkProfile};
use nv_rs_core::gpu::nvlink_gsp::{
    self as seq, DiscoveryTokens, GpuEnd, GspNvlinkIssuer, PUBLISHED_LINKS,
};

unsafe extern "C" {
    fn nv_rs_tu102_nvlink_enabled() -> bool;
}

/// Link slots per GPU. TU102 has two NVLink 2.2 links (`NvlinkProfile::for_family(Turing)`).
const LINK_SLOTS: usize = 2;
const _: () =
    assert!(LINK_SLOTS == NvlinkProfile::for_family(ArchFamily::Turing).max_links as usize);

/// `-ETIMEDOUT`, noted when the pass runs out of its budget.
const ETIMEDOUT_ERRNO: i32 = -110;

/// Status for a GSP control the RPC layer could not complete (`NV_ERR_INVALID_STATE`).
const GSP_ERROR: NvStatus = NvStatus(0x40);

struct Slot {
    used: AtomicBool,
    gpu: AtomicU32,
    /// Slot indices of the peers this GPU has already tried a pair with since its GSP-RM boot.
    /// A pair is tried once; a failed pair leaves both GPUs free to pair with someone else.
    tried: AtomicU32,
    /// Discovery token of each link object of this GPU, drawn once when the slot is claimed.
    tokens: [AtomicU64; LINK_SLOTS],
}

const ZERO_TOKEN: AtomicU64 = AtomicU64::new(0);
const EMPTY_SLOT: Slot = Slot {
    used: AtomicBool::new(false),
    gpu: AtomicU32::new(0),
    tried: AtomicU32::new(0),
    tokens: [ZERO_TOKEN; LINK_SLOTS],
};

static SLOTS: [Slot; ga10x::MAX_GPUS] = [EMPTY_SLOT; ga10x::MAX_GPUS];
/// Source of every discovery token this module hands out. Tokens never repeat for the life of
/// the module, so two link objects never share one.
static LINK_TOKENS: DiscoveryTokens = DiscoveryTokens::new();

/// Issues NVLink controls to one GPU's GSP-RM through its internal subdevice. Looks the GPU up on
/// every call, so the two ends of a pair never hold a mutable borrow at the same time.
///
/// A transport failure (no reply, RPC timeout, truncated copy-back) makes the issuer fail every
/// later control at once: the sequencer's poll loops retry a failed read, and each retry would
/// otherwise wait out a full RPC timeout while the pass holds the RM API node lock.
struct KernelIssuer {
    gpu_id: u32,
    dead: bool,
    /// The first control GSP-RM answered with a non-OK status, for the failure note.
    first_bad: Option<(u32, u32)>,
    /// `ga10x_gsp::now_ns` when the pair attempt started; the pass gives up after `PASS_BUDGET_NS`.
    start_ns: u64,
    issued: u32,
    /// Core-library callbacks noted so far: refused ones (capped at `CALLBACK_NOTES`) and whether
    /// an accepted one was noted.
    callback_refusals_noted: u8,
    callback_ok_noted: bool,
    device_info_noted: bool,
}

/// At most this many refused core-library callbacks are noted per pass.
const CALLBACK_NOTES: u8 = 4;
/// `NV2080_CTRL_CMD_INTERNAL_NVLINK_GET_DEVICE_INFO`: its reply is noted once per pass.
const GET_DEVICE_INFO: u32 = 0x2080_0a87;

/// Wall-clock budget of one pair attempt per GPU. Stock's longest single wait is the ~7 s SAFE ->
/// HS poll; the pass holds the RM API node lock, so a pair that cannot train within this falls
/// back to PCIe instead of stalling every RM client.
const PASS_BUDGET_NS: u64 = 30_000_000_000;
/// A progress note every this many controls, so a pass that spins in a poll loop is visible.
const PROGRESS_EVERY: u32 = 1024;
/// The core-library callback control and the offset of its callback type byte.
const CORE_CALLBACK: u32 = 0x2080_0a24;
const CALLBACK_TYPE_AT: usize = 0x08;

impl KernelIssuer {
    fn new(gpu_id: u32) -> Self {
        Self {
            gpu_id,
            dead: false,
            first_bad: None,
            start_ns: ga10x_gsp::now_ns(),
            issued: 0,
            callback_refusals_noted: 0,
            callback_ok_noted: false,
            device_info_noted: false,
        }
    }

    /// Notes a core-library callback's link, type and status: the first accepted one and the
    /// first `CALLBACK_NOTES` refused ones.
    fn note_callback(&mut self, params: &[u8], st: u32) {
        let link = u64::from(params.first().copied().unwrap_or(0xff));
        let kind = u64::from(params.get(CALLBACK_TYPE_AT).copied().unwrap_or(0xff));
        if st == 0 {
            if self.callback_ok_noted {
                return;
            }
            self.callback_ok_noted = true;
        } else {
            if self.callback_refusals_noted >= CALLBACK_NOTES {
                return;
            }
            self.callback_refusals_noted += 1;
        }
        trace(
            self.gpu_id,
            b"TU102 NVLink: core callback (gpu, link << 8 | type, status)\0",
            link << 8 | kind,
            u64::from(st),
        );
    }

    /// Counts a control about to be issued: notes progress, and fails the pass once it has run
    /// past its budget. `kind` is the callback type of a core-library callback, else 0.
    fn admit(&mut self, cmd: u32, kind: u8) -> Result<(), NvStatus> {
        if self.dead {
            return Err(GSP_ERROR);
        }
        self.issued = self.issued.wrapping_add(1);
        if self.issued % PROGRESS_EVERY == 0 {
            trace(
                self.gpu_id,
                b"TU102 NVLink: pass progress (gpu, controls, cmd << 8 | callback type)\0",
                u64::from(self.issued),
                u64::from(cmd) << 8 | u64::from(kind),
            );
        }
        if ga10x_gsp::now_ns().saturating_sub(self.start_ns) > PASS_BUDGET_NS {
            return Err(self.fail(cmd, ETIMEDOUT_ERRNO));
        }
        Ok(())
    }

    fn answered(&mut self, cmd: u32, st: u32) -> NvStatus {
        if st != 0 && self.first_bad.is_none() {
            self.first_bad = Some((cmd, st));
        }
        NvStatus(st)
    }

    /// Notes the first non-OK control this issuer saw, after a pass that did not publish.
    fn note_first_bad(&self) {
        if let Some((cmd, st)) = self.first_bad {
            trace(
                self.gpu_id,
                b"TU102 NVLink: first control GSP-RM refused (gpu, cmd, status)\0",
                u64::from(cmd),
                u64::from(st),
            );
        }
    }

    /// Records the first transport failure (`err` is the RPC layer's errno, or 0 for a truncated
    /// copy-back) and returns the status every later control gets.
    fn fail(&mut self, cmd: u32, err: i32) -> NvStatus {
        if !self.dead {
            self.dead = true;
            trace(
                self.gpu_id,
                b"TU102 NVLink: GSP-RM control transport failed; pass abandoned (gpu, cmd, errno)\0",
                u64::from(cmd),
                err as i64 as u64,
            );
        }
        GSP_ERROR
    }
}

impl GspNvlinkIssuer for KernelIssuer {
    fn issue(&mut self, cmd: u32, params: &mut [u8]) -> NvStatus {
        let kind = if cmd == CORE_CALLBACK {
            params.get(CALLBACK_TYPE_AT).copied().unwrap_or(0)
        } else {
            0
        };
        if let Err(st) = self.admit(cmd, kind) {
            return st;
        }
        match ga10x::get(self.gpu_id) {
            Some(g) => match g.internal_control_copyback(cmd, params) {
                Ok((0, false)) if !params.is_empty() => self.fail(cmd, 0),
                Ok((st, _)) => {
                    if cmd == CORE_CALLBACK {
                        self.note_callback(params, st);
                    }
                    self.answered(cmd, st)
                }
                Err(e) => self.fail(cmd, e),
            },
            None => self.fail(cmd, 0),
        }
    }

    fn issue_block(
        &mut self,
        cmd: u32,
        len: usize,
        encode: &mut dyn FnMut(&mut [u8]) -> NvStatus,
        decode: &mut dyn FnMut(&[u8]),
    ) -> NvStatus {
        if let Err(st) = self.admit(cmd, 0) {
            return st;
        }
        let note_info = cmd == GET_DEVICE_INFO && !self.device_info_noted;
        let gpu_id = self.gpu_id;
        let mut read = |p: &[u8]| {
            if note_info && p.len() >= 0x20 {
                let w32 = |o: usize| u64::from(nv_rs_core::le::idx::u32(p, o));
                trace(
                    gpu_id,
                    b"TU102 NVLink: device info (gpu, ioctrl << 32 | discovered lo, ipVer << 32 | entries)\0",
                    w32(0x00) << 32 | w32(0x10),
                    w32(0x18) << 32 | w32(0x1c),
                );
            }
            decode(p);
        };
        if note_info {
            self.device_info_noted = true;
        }
        match ga10x::get(self.gpu_id) {
            Some(g) => match g.internal_control_block(cmd, len, encode, &mut read) {
                Ok(st) => self.answered(cmd, st),
                Err(e) => self.fail(cmd, e),
            },
            None => self.fail(cmd, 0),
        }
    }

    fn delay_us(&mut self, us: u32) {
        // A dead or out-of-budget pass only finishes its loops; it does not wait any more.
        if self.dead {
            return;
        }
        if ga10x_gsp::now_ns().saturating_sub(self.start_ns) > PASS_BUDGET_NS {
            self.fail(0, ETIMEDOUT_ERRNO);
            return;
        }
        ga10x_gsp::sleep_us(us);
    }
}

/// Called when a device-node open has attached `gpu_id` (`nv_rs_rmapi_gpu_attached`). Pairs the
/// GPU with the first attached Turing peer that has no trained link, once per GSP-RM boot.
///
/// # Safety
/// The caller holds the RM API node lock for the whole call.
pub(crate) unsafe fn attached_locked(gpu_id: u32) {
    // SAFETY: the C accessor only reads the module parameter, which is set at load time.
    let enabled = unsafe { nv_rs_tu102_nvlink_enabled() };
    if !enabled {
        return;
    }
    run_pass(gpu_id, enabled);
}

fn claim(gpu_id: u32) -> Option<&'static Slot> {
    let mut free = None;
    for s in SLOTS.iter() {
        if s.used.load(Ordering::Acquire) {
            if s.gpu.load(Ordering::Relaxed) == gpu_id {
                return Some(s);
            }
        } else if free.is_none() {
            free = Some(s);
        }
    }
    let s = free?;
    s.gpu.store(gpu_id, Ordering::Relaxed);
    s.tried.store(0, Ordering::Relaxed);
    for t in s.tokens.iter() {
        t.store(LINK_TOKENS.fresh(), Ordering::Relaxed);
    }
    s.used.store(true, Ordering::Release);
    Some(s)
}

/// The bit of `s` in a `Slot::tried` mask (its index in `SLOTS`; `MAX_GPUS` <= 32).
fn slot_bit(s: &Slot) -> u32 {
    const _: () = assert!(ga10x::MAX_GPUS <= 32);
    SLOTS
        .iter()
        .position(|t| core::ptr::eq(t, s))
        .map_or(0, |i| 1u32 << i)
}

fn tokens_of(s: &Slot) -> [u64; LINK_SLOTS] {
    core::array::from_fn(|i| s.tokens[i].load(Ordering::Relaxed))
}

/// One pass for a newly attached GPU: tries each attached, untrained Turing peer it has not tried
/// yet, until one pair trains. Each pair is tried once per GSP-RM boot (`Slot::tried`, re-armed by
/// `forget_gpu_locked`), so on a board with several bridged pairs a GPU that first meets a GPU of
/// another pair can still pair with its own partner later. A failed attempt can cost up to
/// `PASS_BUDGET_NS`.
fn run_pass(gpu_id: u32, enabled: bool) {
    if ga10x::get(gpu_id).is_none() {
        return;
    }
    let Some(slot) = claim(gpu_id) else {
        skip(gpu_id, SKIP_NO_SLOT, 0, 0);
        return;
    };
    let Some(me) = locked_state(gpu_id) else {
        skip(gpu_id, SKIP_NO_STATE, 0, 0);
        return;
    };
    if !seq::pass_enabled(enabled, me.family, true) || me.active_mask != 0 {
        return;
    }
    let mut candidates = [0u32; ga10x::MAX_GPUS];
    let mut count = 0usize;
    ga10x::each_active(|g| {
        if g.gpu_id != gpu_id && count < candidates.len() {
            candidates[count] = g.gpu_id;
            count += 1;
        }
    });
    for &peer_id in candidates.iter().take(count) {
        let Some(peer) = locked_state(peer_id) else {
            skip(gpu_id, SKIP_NO_STATE, u64::from(peer_id), 1);
            continue;
        };
        if peer.family != ArchFamily::Turing || peer.active_mask != 0 {
            skip(gpu_id, SKIP_NOT_ELIGIBLE, u64::from(peer_id), u64::from(peer.active_mask));
            continue;
        }
        let Some(peer_slot) = claim(peer_id) else {
            skip(gpu_id, SKIP_NO_SLOT, u64::from(peer_id), 1);
            continue;
        };
        if slot.tried.load(Ordering::Relaxed) & slot_bit(peer_slot) != 0 {
            continue;
        }
        slot.tried.fetch_or(slot_bit(peer_slot), Ordering::Relaxed);
        peer_slot.tried.fetch_or(slot_bit(slot), Ordering::Relaxed);
        // End 0 is the lower GPU instance, the order stock's core library walks a connection in.
        let (mine, theirs) = ((gpu_id, me, tokens_of(slot)), (peer_id, peer, tokens_of(peer_slot)));
        let (a, b) = if peer.instance < me.instance {
            (theirs, mine)
        } else {
            (mine, theirs)
        };
        let pair = Pair {
            enabled,
            a_id: a.0,
            a: a.1,
            ta: a.2,
            b_id: b.0,
            b: b.1,
            tb: b.2,
        };
        if try_pair(pair) {
            return;
        }
    }
    if count == 0 {
        skip(gpu_id, SKIP_NO_PEER, 0, 0);
    }
}

/// The pairing state of `gpu_id`. Runs inside `attached_locked`, so the node lock is held.
fn locked_state(gpu_id: u32) -> Option<Tu102GpuState> {
    // SAFETY: every caller runs under `attached_locked`, whose caller holds the node lock.
    unsafe { rmapi_node::tu102_gpu_state_locked(gpu_id) }
}

/// The two GPUs of one pass attempt, with their discovery tokens.
struct Pair {
    enabled: bool,
    a_id: u32,
    a: Tu102GpuState,
    ta: [u64; LINK_SLOTS],
    b_id: u32,
    b: Tu102GpuState,
    tb: [u64; LINK_SLOTS],
}

/// Runs the pair sequence and, on full success, publishes both ends. Returns whether the pair
/// trained. On failure nothing is published and the caller keeps the PCIe path.
#[inline(never)]
fn try_pair(p: Pair) -> bool {
    let version = NvlinkProfile::for_family(ArchFamily::Turing).version;
    let mut ia = KernelIssuer::new(p.a_id);
    let mut ib = KernelIssuer::new(p.b_id);
    let mut la = seq::link_slots(p.ta);
    let mut lb = seq::link_slots(p.tb);
    let st = {
        let mut ea = GpuEnd {
            inst: p.a.instance,
            pci: p.a.pci,
            gsp: &mut ia,
            links: &mut la,
        };
        let mut eb = GpuEnd {
            inst: p.b.instance,
            pci: p.b.pci,
            gsp: &mut ib,
            links: &mut lb,
        };
        let st = match seq::run_pair_pass(p.enabled, p.a.family, &mut ea, &mut eb, version) {
            Some(st) => st,
            None => {
                skip(p.a_id, SKIP_GATE, u64::from(p.b_id), p.a.family as u64);
                return false;
            }
        };
        if st != NvStatus::OK {
            st
        } else {
            match seq::p2p_map_pair(&mut ea, &mut eb) {
                Ok(_) => NvStatus::OK,
                Err(e) => e,
            }
        }
    };
    forget_ce_topology(p.a_id);
    forget_ce_topology(p.b_id);
    let (table_a, mask_a) = seq::published_links(st, &la, p.b_id, &p.b.pci);
    let (table_b, mask_b) = seq::published_links(st, &lb, p.a_id, &p.a.pci);
    if st != NvStatus::OK || mask_a == 0 || mask_b == 0 {
        log_outcome(p.a_id, p.b_id, st);
        trace(
            p.a_id,
            b"TU102 NVLink: no published links (gpu a, gpu b, mask a | mask b << 8)\0",
            u64::from(p.b_id),
            u64::from(mask_a) | u64::from(mask_b) << 8,
        );
        ia.note_first_bad();
        ib.note_first_bad();
        return false;
    }
    // The node lock is held for the whole pass (`attached_locked`), so the re-check and the publish
    // see the same node facts the sequence ran against.
    let published = still_current_locked(&p)
        && publish_pair(p.a_id, &table_a, mask_a, p.b_id, &table_b, mask_b);
    log_outcome(
        p.a_id,
        p.b_id,
        if published { NvStatus::OK } else { GSP_ERROR },
    );
    published
}

/// Whether both GPUs of `p` are still the GPUs the pair was computed for: each is attached with the
/// same PCI identity and instance and has no active NVLink, and each slot still holds the claim
/// whose tokens the pair used. Tokens are drawn fresh per claim, so a re-claim never matches.
/// The caller holds the node lock, which `forget_gpu_locked` also takes.
fn still_current_locked(p: &Pair) -> bool {
    let same = |id: u32, snap: &Tu102GpuState| {
        // SAFETY: the caller holds the node lock.
        match unsafe { rmapi_node::tu102_gpu_state_locked(id) } {
            Some(now) => {
                now.instance == snap.instance
                    && now.pci.same_dbdf(&snap.pci)
                    && now.active_mask == 0
            }
            None => false,
        }
    };
    same(p.a_id, &p.a)
        && same(p.b_id, &p.b)
        && SLOTS.iter().any(|s| claim_is_current(s, p.a_id, &p.ta))
        && SLOTS.iter().any(|s| claim_is_current(s, p.b_id, &p.tb))
}

fn claim_is_current(s: &Slot, gpu_id: u32, tokens: &[u64; LINK_SLOTS]) -> bool {
    s.used.load(Ordering::Acquire)
        && s.gpu.load(Ordering::Relaxed) == gpu_id
        && s.tokens
            .iter()
            .zip(tokens.iter())
            .all(|(have, want)| have.load(Ordering::Relaxed) == *want)
}

/// Publishes A then B. If B does not publish, A is cleared again so one end never stays visible
/// without the other. A was idle before the pass (`active_mask == 0`, re-checked under the lock),
/// so clearing its links to B restores its prior state. The caller holds the node lock.
#[inline(never)]
fn publish_pair(
    a_id: u32,
    table_a: &[NvlinkLiveLinkInfo; PUBLISHED_LINKS],
    mask_a: u32,
    b_id: u32,
    table_b: &[NvlinkLiveLinkInfo; PUBLISHED_LINKS],
    mask_b: u32,
) -> bool {
    // SAFETY: the caller holds the node lock for every call below, so the node facts are stable.
    unsafe {
        if !rmapi_node::publish_nvlink_links_locked(a_id, table_a, mask_a) {
            return false;
        }
        if rmapi_node::publish_nvlink_links_locked(b_id, table_b, mask_b) {
            set_trained(a_id, true);
            set_trained(b_id, true);
            return true;
        }
        rmapi_node::unpublish_links_to_locked(a_id, b_id);
    }
    false
}

/// CE controls whose answer changes when the pass remaps the PCEs (`CE_UPDATE_PCE_LCE_MAPPINGS`,
/// `0x20802a0d`) or trains links: `0x20802a02` (the reply stock itself drops before every mapping
/// update, `_nv054207rm`), `0x20802a09` and `CE_GET_ALL_CAPS` `0x20802a0a` (NVLINK_P2P, SHARED).
/// Cached replies from before are dropped so the next query asks GSP-RM again.
const CE_TOPOLOGY_CONTROLS: [u32; 3] = [0x2080_2a02, 0x2080_2a09, 0x2080_2a0a];

/// Records whether `gpu_id` has trained links (`Ga10xGpu::nvlink_trained`, read by the CE caps
/// shaping) and drops the CE replies cached under the previous state.
fn set_trained(gpu_id: u32, trained: bool) {
    if let Some(g) = ga10x::get(gpu_id) {
        g.nvlink_trained = trained;
    }
    forget_ce_topology(gpu_id);
}

/// Drops `gpu_id`'s cached CE topology replies (`CE_TOPOLOGY_CONTROLS`). Runs after every pair
/// attempt, trained or not: the sequence may already have sent a PCE-LCE mapping update.
fn forget_ce_topology(gpu_id: u32) {
    let Some(g) = ga10x::get(gpu_id) else {
        return;
    };
    for cmd in CE_TOPOLOGY_CONTROLS {
        g.rm_ctrl_cache.invalidate_whole(cmd);
        g.rm_ctrl_cache.invalidate_keyed(cmd);
        g.rm_ctrl_cache.invalidate_large(cmd);
    }
}

fn log_outcome(a_id: u32, b_id: u32, st: NvStatus) {
    trace(a_id, b"TU102 NVLink pair pass (gpu a, gpu b, status)\0", u64::from(b_id), u64::from(st.0));
}

/// Why a pass on `gpu_id` stopped before pairing (`SKIP_*`), with two reason-specific values.
const SKIP_NO_SLOT: u64 = 1;
const SKIP_NO_STATE: u64 = 3;
const SKIP_NOT_ELIGIBLE: u64 = 4;
const SKIP_NO_PEER: u64 = 5;
const SKIP_GATE: u64 = 6;

fn skip(gpu_id: u32, reason: u64, a: u64, b: u64) {
    let Some(g) = ga10x::get(gpu_id) else {
        return;
    };
    ga10x_gsp::note(
        g.pci,
        b"TU102 NVLink pass skipped (gpu, reason, a, b)\0",
        u64::from(gpu_id),
        reason,
        a,
        b,
    );
}

fn trace(gpu_id: u32, msg: &'static [u8], a: u64, b: u64) {
    let Some(g) = ga10x::get(gpu_id) else {
        return;
    };
    ga10x_gsp::note(g.pci, msg, u64::from(gpu_id), a, b, 0);
}

/// Ends the pass state for `gpu_id` when its GSP-RM ends or is lost (`ga10x::end`,
/// `ga10x::mark_suspend_teardown_skipped`; node lock held). Clears every link that ran to it, and
/// the CE caps that depended on them, and lets those peers pair again after this GPU boots.
pub(crate) fn forget_gpu_locked(gpu_id: u32) {
    // SAFETY: the C accessor only reads the module parameter, which is set at load time.
    if !unsafe { nv_rs_tu102_nvlink_enabled() } {
        return;
    }
    let mut ended = 0u32;
    for s in SLOTS.iter() {
        if s.used.load(Ordering::Acquire) && s.gpu.load(Ordering::Relaxed) == gpu_id {
            ended |= slot_bit(s);
            s.used.store(false, Ordering::Release);
        }
    }
    for s in SLOTS.iter() {
        if !s.used.load(Ordering::Acquire) {
            continue;
        }
        // The ended GPU may pair again after its next boot, possibly in another slot.
        s.tried.fetch_and(!ended, Ordering::Relaxed);
        let peer = s.gpu.load(Ordering::Relaxed);
        // SAFETY: the caller holds the node lock, which these node-fact edits require.
        if unsafe { rmapi_node::unpublish_links_to_locked(peer, gpu_id) } {
            set_trained(peer, false);
        }
    }
    set_trained(gpu_id, false);
    let empty = [NvlinkLiveLinkInfo::default(); PUBLISHED_LINKS];
    // SAFETY: as above, the node lock is held by the caller.
    unsafe { rmapi_node::publish_nvlink_links_locked(gpu_id, &empty, 0) };
}
