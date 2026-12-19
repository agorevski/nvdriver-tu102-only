//! TU102 (Turing, GSP-RM) NVLink pass behind the opt-in `tu102_nvlink` module parameter.
//!
//! After a Turing GPU's GSP-RM boot, the pass pairs it with another booted Turing GPU through the
//! internal NVLink controls of `nv_rs_core::gpu::nvlink_gsp` (construct and load, OFF -> SAFE,
//! discovery, topology, SAFE -> HS, active check), creates the NVLink peer, and publishes the
//! trained links as GPU facts. The NVLink caps, P2P caps and P2P transport answers read those
//! facts. Any error leaves both GPUs on the PCIe path. Every poll is bounded by the sequencer;
//! nothing here panics.
//!
//! Not verified on silicon. The discovery token is a unique, nonzero value per link object (stock
//! uses the link's kernel address; matching needs only uniqueness), and the local SID is 0 as
//! stock sends on TU102 unless GSP reports one. The GPU instance is the RM instance from the
//! attach table, not yet checked against stock.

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
    fn nv_rs_rmapi_node_lock();
    fn nv_rs_rmapi_node_unlock();
}

/// Link slots per GPU. TU102 has two NVLink 2.2 links (`NvlinkProfile::for_family(Turing)`).
const LINK_SLOTS: usize = 2;
const _: () =
    assert!(LINK_SLOTS == NvlinkProfile::for_family(ArchFamily::Turing).max_links as usize);

/// Status for a GSP control the RPC layer could not complete (`NV_ERR_INVALID_STATE`).
const GSP_ERROR: NvStatus = NvStatus(0x40);

struct Slot {
    used: AtomicBool,
    gpu: AtomicU32,
    /// This GPU has run its boot-time pass; a later open does not repeat it.
    attempted: AtomicBool,
    /// Discovery token of each link object of this GPU, drawn once when the slot is claimed.
    tokens: [AtomicU64; LINK_SLOTS],
}

const ZERO_TOKEN: AtomicU64 = AtomicU64::new(0);
const EMPTY_SLOT: Slot = Slot {
    used: AtomicBool::new(false),
    gpu: AtomicU32::new(0),
    attempted: AtomicBool::new(false),
    tokens: [ZERO_TOKEN; LINK_SLOTS],
};

static SLOTS: [Slot; ga10x::MAX_GPUS] = [EMPTY_SLOT; ga10x::MAX_GPUS];
/// Serializes passes: a second boot that finds a pass running skips and is retried on its next open.
static PASS_BUSY: AtomicBool = AtomicBool::new(false);
/// Source of every discovery token this module hands out. Tokens never repeat for the life of
/// the module, so two link objects never share one.
static LINK_TOKENS: DiscoveryTokens = DiscoveryTokens::new();

/// Issues NVLink controls to one GPU's GSP-RM through its internal subdevice. Looks the GPU up on
/// every call, so the two ends of a pair never hold a mutable borrow at the same time.
struct KernelIssuer {
    gpu_id: u32,
}

impl GspNvlinkIssuer for KernelIssuer {
    fn issue(&mut self, cmd: u32, params: &mut [u8]) -> NvStatus {
        match ga10x::get(self.gpu_id) {
            Some(g) => match g.internal_control_status(cmd, params) {
                Ok(st) => NvStatus(st),
                Err(_) => GSP_ERROR,
            },
            None => GSP_ERROR,
        }
    }

    fn issue_block(
        &mut self,
        cmd: u32,
        len: usize,
        encode: &mut dyn FnMut(&mut [u8]) -> NvStatus,
        decode: &mut dyn FnMut(&[u8]),
    ) -> NvStatus {
        match ga10x::get(self.gpu_id) {
            Some(g) => match g.internal_control_block(cmd, len, encode, decode) {
                Ok(st) => NvStatus(st),
                Err(_) => GSP_ERROR,
            },
            None => GSP_ERROR,
        }
    }

    fn delay_us(&mut self, us: u32) {
        ga10x_gsp::sleep_us(us);
    }
}

/// Called from `ga10x::open` after a GPU's facts are published. Pairs the GPU with the first
/// booted Turing peer that has no trained link, once per boot.
pub(crate) fn post_load(gpu_id: u32) {
    // SAFETY: the C accessor only reads the module parameter, which is set at load time.
    let enabled = unsafe { nv_rs_tu102_nvlink_enabled() };
    if !enabled {
        return;
    }
    if PASS_BUSY
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    run_pass(gpu_id, enabled);
    PASS_BUSY.store(false, Ordering::Release);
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
    s.attempted.store(false, Ordering::Relaxed);
    for t in s.tokens.iter() {
        t.store(LINK_TOKENS.fresh(), Ordering::Relaxed);
    }
    s.used.store(true, Ordering::Release);
    Some(s)
}

fn tokens_of(s: &Slot) -> [u64; LINK_SLOTS] {
    core::array::from_fn(|i| s.tokens[i].load(Ordering::Relaxed))
}

fn run_pass(gpu_id: u32, enabled: bool) {
    let Some(slot) = claim(gpu_id) else {
        return;
    };
    if slot.attempted.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(me) = locked_state(gpu_id) else {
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
            continue;
        };
        if peer.family != ArchFamily::Turing || peer.active_mask != 0 {
            continue;
        }
        let Some(peer_slot) = claim(peer_id) else {
            continue;
        };
        let pair = Pair {
            enabled,
            a_id: gpu_id,
            a: me,
            ta: tokens_of(slot),
            b_id: peer_id,
            b: peer,
            tb: tokens_of(peer_slot),
        };
        if try_pair(pair) {
            return;
        }
    }
}

fn locked_state(gpu_id: u32) -> Option<Tu102GpuState> {
    // SAFETY: each call pairs with the unlock below and reads only node state under that lock.
    unsafe { nv_rs_rmapi_node_lock() };
    let state = unsafe { rmapi_node::tu102_gpu_state_locked(gpu_id) };
    unsafe { nv_rs_rmapi_node_unlock() };
    state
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
    let mut ia = KernelIssuer { gpu_id: p.a_id };
    let mut ib = KernelIssuer { gpu_id: p.b_id };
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
            None => return false,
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
    let (table_a, mask_a) = seq::published_links(st, &la, p.b_id, &p.b.pci);
    let (table_b, mask_b) = seq::published_links(st, &lb, p.a_id, &p.a.pci);
    if st != NvStatus::OK || mask_a == 0 || mask_b == 0 {
        log_outcome(p.a_id, p.b_id, st);
        return false;
    }
    // SAFETY: the node lock is taken here and released below; publication touches only node facts.
    unsafe { nv_rs_rmapi_node_lock() };
    let published = publish_pair(p.a_id, &table_a, mask_a, p.b_id, &table_b, mask_b);
    // SAFETY: releases the lock taken above.
    unsafe { nv_rs_rmapi_node_unlock() };
    log_outcome(
        p.a_id,
        p.b_id,
        if published { NvStatus::OK } else { GSP_ERROR },
    );
    published
}

#[inline(never)]
fn publish_pair(
    a_id: u32,
    table_a: &[NvlinkLiveLinkInfo; PUBLISHED_LINKS],
    mask_a: u32,
    b_id: u32,
    table_b: &[NvlinkLiveLinkInfo; PUBLISHED_LINKS],
    mask_b: u32,
) -> bool {
    // SAFETY: both callers hold the node lock (`try_pair` takes it before calling this).
    unsafe {
        rmapi_node::publish_nvlink_links_locked(a_id, table_a, mask_a)
            && rmapi_node::publish_nvlink_links_locked(b_id, table_b, mask_b)
    }
}

fn log_outcome(a_id: u32, b_id: u32, st: NvStatus) {
    let Some(g) = ga10x::get(a_id) else {
        return;
    };
    ga10x_gsp::note(
        g.pci,
        b"TU102 NVLink pair pass (gpu a, gpu b, status)\0",
        u64::from(a_id),
        u64::from(b_id),
        u64::from(st.0),
        0,
    );
}

/// Ends the pass state for `gpu_id` when its GSP-RM ends (`ga10x::end`, node lock held). Clears
/// every link that ran to it and lets those peers pair again after this GPU boots.
pub(crate) fn forget_gpu_locked(gpu_id: u32) {
    // SAFETY: the C accessor only reads the module parameter, which is set at load time.
    if !unsafe { nv_rs_tu102_nvlink_enabled() } {
        return;
    }
    for s in SLOTS.iter() {
        if s.used.load(Ordering::Acquire) && s.gpu.load(Ordering::Relaxed) == gpu_id {
            s.used.store(false, Ordering::Release);
        }
    }
    for s in SLOTS.iter() {
        if !s.used.load(Ordering::Acquire) {
            continue;
        }
        let peer = s.gpu.load(Ordering::Relaxed);
        // SAFETY: `ga10x::end` runs with the node lock held, which these node-fact edits require.
        if unsafe { rmapi_node::unpublish_links_to_locked(peer, gpu_id) } {
            s.attempted.store(false, Ordering::Relaxed);
        }
    }
    let empty = [NvlinkLiveLinkInfo::default(); PUBLISHED_LINKS];
    // SAFETY: as above, the node lock is held by the caller.
    unsafe { rmapi_node::publish_nvlink_links_locked(gpu_id, &empty, 0) };
}
