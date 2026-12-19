//! Host tests for the TU102 GSP-client NVLink sequencer, run against a fake GSP. The fake keeps
//! each link's DL and sublink modes and answers the core callbacks; a sublink pair moves
//! together, a SET_DL(PRE_HS) reaches HS at once, and a link reports active once it got
//! SET_DL(ENABLE_PM), so the sequence runs to completion. Fakes of one pair share a clock, so
//! the order of controls across both GPUs can be checked.
extern crate std;

use std::cell::Cell;
use std::rc::Rc;
use std::vec::Vec;

use super::chip_arch::ArchFamily;
use super::nvlink::{
    encode_caps, NvlinkLiveLinkInfo, NvlinkProfile, NvlinkVersion, CAPS_PARAMS_BYTES,
};
use super::nvlink_gsp::{
    self as seq, cmd, dl, sublink, CallbackType, GpuEnd, GpuPci, GspNvlinkIssuer, LinkCtl,
    CALLBACK_BYTES, TRAIN_FAILED,
};
use crate::le;
use nv_rs_abi::NvStatus;

const LOG_CAP: usize = 256;
const LINKS: usize = 18;
const STALL_FAIL: NvStatus = NvStatus(0x65);

/// One issued control as the fake saw it: the input bytes, and the shared clock at issue time.
struct Issued {
    id: u32,
    ty: u8,
    link: u32,
    mode: u64,
    at: u32,
    bytes: Vec<u8>,
}

struct FakeGsp {
    clock: Rc<Cell<u32>>,
    trace: Vec<Issued>,
    pm: [bool; LINKS],
    /// DL mode SET_DL(SAFE) leaves the link in, instead of SAFE (a link that never settles).
    stuck_dl: Option<u32>,
    /// GET_TX/GET_RX leave the reply untouched once the sublink is in HS.
    silent_hs_sublink: bool,
    /// RX terminations (SET_RX INIT_TERM) this GPU has received, shared with its peer.
    terminated: Rc<Cell<u32>>,
    /// GET_RX_SUBLINK_DETECT answers OBJECT_NOT_FOUND until the peer's `terminated` reaches 2,
    /// as the far end is not terminated yet on hardware.
    far_terminated: Option<Rc<Cell<u32>>>,
    log: [(u32, u8); LOG_CAP],
    log_len: usize,
    counts: [u32; 256],
    dl: [u32; LINKS],
    tx: [u32; LINKS],
    rx_detect: [u32; LINKS],
    remote_token: [u64; LINKS],
    active_mask: u32,
    write_not_supported: bool,
    fail_type: Option<(u8, u32)>,
    fail_cmd: Option<(u32, u32)>,
    delays: u32,
    dev_ioctrl: u32,
    dev_discovered: u64,
    dev_ip_ver: u32,
    dev_entries: u32,
    init_disabled: u64,
    vbios_disabled: u64,
    /// Truncates the reply of one block command to this many bytes, as a short GSP reply.
    truncate_block: Option<(u32, usize)>,
}

impl FakeGsp {
    fn new(remote_token: [u64; 2]) -> Self {
        let mut f = Self {
            clock: Rc::new(Cell::new(0)),
            trace: Vec::new(),
            pm: [false; LINKS],
            stuck_dl: None,
            silent_hs_sublink: false,
            terminated: Rc::new(Cell::new(0)),
            far_terminated: None,
            log: [(0, 0); LOG_CAP],
            log_len: 0,
            counts: [0; 256],
            dl: [dl::OFF; LINKS],
            tx: [0; LINKS],
            rx_detect: [0; LINKS],
            remote_token: [0; LINKS],
            active_mask: 0b11,
            write_not_supported: false,
            fail_type: None,
            fail_cmd: None,
            delays: 0,
            dev_ioctrl: 1,
            dev_discovered: 0b11,
            dev_ip_ver: 4,
            dev_entries: 2,
            init_disabled: 0,
            vbios_disabled: 0,
            truncate_block: None,
        };
        f.remote_token[0] = remote_token[0];
        f.remote_token[1] = remote_token[1];
        f
    }

    fn take_failure(&mut self, cmd_id: u32) -> Option<NvStatus> {
        match self.fail_cmd {
            Some((id, n)) if id == cmd_id && n > 0 => {
                self.fail_cmd = Some((id, n - 1));
                Some(STALL_FAIL)
            }
            _ => None,
        }
    }

    /// The `GET_NVLINK_DEVICE_INFO` reply: ioctrl mask, discovered mask, ipVer, entry count, then
    /// one valid entry per link id below the count.
    fn device_reply(&self, p: &mut [u8]) {
        le::idx::put_u32(p, 0, self.dev_ioctrl);
        le::idx::put_u64(p, 0x10, self.dev_discovered);
        le::idx::put_u32(p, 0x18, self.dev_ip_ver);
        le::idx::put_u32(p, 0x1c, self.dev_entries);
        for i in 0..(self.dev_entries as usize).min(64) {
            let e = 0x20 + 0x10 * i;
            p[e] = 1;
            p[e + 1] = i as u8;
            le::idx::put_u32(p, e + 0xc, self.dev_ip_ver);
        }
    }

    fn trace_input(&mut self, id: u32, p: &[u8]) {
        let at = self.clock.get();
        self.clock.set(at + 1);
        let cb = id == cmd::CORE_CALLBACK;
        self.trace.push(Issued {
            id,
            ty: if cb { p[8] } else { 0xff },
            link: if cb { le::idx::u32(p, 0) } else { 0 },
            mode: if cb { le::idx::u64(p, 0x10) } else { 0 },
            at,
            bytes: p.to_vec(),
        });
    }

    /// Issued controls with this id (and, for callbacks, this type), in order.
    fn issued(&self, id: u32, ty: u8) -> impl Iterator<Item = &Issued> {
        self.trace
            .iter()
            .filter(move |e| e.id == id && (id != cmd::CORE_CALLBACK || e.ty == ty))
    }

    /// Clock of the first callback of `ty` on `link` with `mode`.
    fn cb_at(&self, ty: u8, link: u32, mode: u64) -> u32 {
        self.issued(cmd::CORE_CALLBACK, ty)
            .find(|e| e.link == link && e.mode == mode)
            .map(|e| e.at)
            .unwrap()
    }

    /// Clock of the first control `id` issued at or after `from`.
    fn ctl_at(&self, id: u32, from: u32) -> u32 {
        self.issued(id, 0xff)
            .find(|e| e.at >= from)
            .map(|e| e.at)
            .unwrap()
    }

    fn record(&mut self, id: u32, ty: u8) {
        if id == cmd::CORE_CALLBACK {
            self.counts[ty as usize] += 1;
        }
        if self.log_len < LOG_CAP {
            self.log[self.log_len] = (id, ty);
            self.log_len += 1;
        }
    }

    fn position(&self, id: u32, ty: u8) -> Option<usize> {
        self.position_from(id, ty, 0)
    }

    fn position_from(&self, id: u32, ty: u8, from: usize) -> Option<usize> {
        self.log[from..self.log_len]
            .iter()
            .position(|e| *e == (id, ty))
            .map(|i| i + from)
    }

    fn count(&self, id: u32, ty: u8) -> usize {
        if id == cmd::CORE_CALLBACK {
            return self.counts[ty as usize] as usize;
        }
        self.log[..self.log_len]
            .iter()
            .filter(|e| **e == (id, ty))
            .count()
    }

    /// Non-callback controls in the order they were issued.
    fn control_ids(&self) -> std::vec::Vec<u32> {
        self.log[..self.log_len]
            .iter()
            .filter(|e| e.0 != cmd::CORE_CALLBACK)
            .map(|e| e.0)
            .collect()
    }
}

impl GspNvlinkIssuer for FakeGsp {
    fn issue(&mut self, cmd_id: u32, p: &mut [u8]) -> NvStatus {
        self.trace_input(cmd_id, p);
        if cmd_id != cmd::CORE_CALLBACK {
            self.record(cmd_id, 0xff);
            if let Some(st) = self.take_failure(cmd_id) {
                return st;
            }
            return match cmd_id {
                cmd::ENABLE_LINKS_POST_TOPOLOGY => {
                    let mask = le::idx::u32(p, 0);
                    le::idx::put_u32(p, 4, mask);
                    NvStatus::OK
                }
                cmd::LINK_ACTIVE_STATUS => {
                    // A load-time query (bActiveOnly = 0) sees no trained link.
                    let mask = le::idx::u32(p, 0);
                    for link in 0..LINKS as u32 {
                        let bit = 1u32 << link;
                        let trained = self.pm[link as usize];
                        if p[4] != 0 && mask & bit != 0 && self.active_mask & bit != 0 && trained {
                            p[5 + link as usize] = 1;
                        }
                    }
                    NvStatus::OK
                }
                _ => NvStatus::OK,
            };
        }
        let ty = p[8];
        let link = le::idx::u32(p, 0) as usize;
        self.record(cmd_id, ty);
        if ty == 0x0a && self.write_not_supported {
            return NvStatus::NOT_SUPPORTED;
        }
        if let Some((t, n)) = self.fail_type {
            if t == ty && n > 0 {
                self.fail_type = Some((t, n - 1));
                return STALL_FAIL;
            }
        }
        let mode = le::idx::u64(p, 0x10) as u32;
        match ty {
            0x00 => le::idx::put_u32(p, 0x10, self.dl[link]),
            0x01 => match (mode, self.stuck_dl) {
                (dl::SAFE, Some(stuck)) => self.dl[link] = stuck,
                (dl::SAFE, None) => {
                    self.dl[link] = dl::SAFE;
                    self.tx[link] = sublink::SAFE;
                }
                (dl::PRE_HS, _) => self.dl[link] = dl::HS,
                (dl::TRAFFIC_SETUP, _) => {}
                (dl::ENABLE_PM, _) => self.pm[link] = true,
                (m, _) => self.dl[link] = m,
            },
            0x04 | 0x06 => {
                if !(self.silent_hs_sublink && self.tx[link] == sublink::TX_HS) {
                    le::idx::put_u32(p, 0x10, self.tx[link]);
                    le::idx::put_u32(p, 0x14, 0);
                }
            }
            0x05 => {
                self.tx[link] = mode;
            }
            0x07 => {
                if mode == sublink::RX_INIT_TERM {
                    self.terminated.set(self.terminated.get() + 1);
                }
            }
            0x08 => {
                if self.far_terminated.as_ref().is_some_and(|t| t.get() < 2) {
                    return NvStatus(0x57);
                }
                le::idx::put_u32(p, 0x10, self.rx_detect[link]);
            }
            0x0b => le::idx::put_u64(p, 0x18, self.remote_token[link]),
            _ => {}
        }
        NvStatus::OK
    }

    fn issue_block(
        &mut self,
        cmd_id: u32,
        len: usize,
        encode: &mut dyn FnMut(&mut [u8]) -> NvStatus,
        decode: &mut dyn FnMut(&[u8]),
    ) -> NvStatus {
        self.record(cmd_id, 0xff);
        let mut buf = std::vec![0u8; len];
        let st = encode(&mut buf);
        if st != NvStatus::OK {
            return st;
        }
        self.trace_input(cmd_id, &buf);
        if let Some(st) = self.take_failure(cmd_id) {
            return st;
        }
        match cmd_id {
            cmd::GET_DEVICE_INFO => self.device_reply(&mut buf),
            cmd::SYNC_LINK_MASKS => {
                le::idx::put_u64(&mut buf, 0x88, self.init_disabled);
                le::idx::put_u64(&mut buf, 0x70, self.vbios_disabled);
                buf[0xa8] = 1;
            }
            _ => {}
        }
        let reply_len = match self.truncate_block {
            Some((id, n)) if id == cmd_id => n.min(len),
            _ => len,
        };
        decode(&buf[..reply_len]);
        NvStatus::OK
    }

    fn delay_us(&mut self, _us: u32) {
        self.delays += 1;
    }
}

fn pci(bus: u8) -> GpuPci {
    GpuPci {
        domain: 0,
        bus,
        device: 0,
        pci_device_id: 0x1e30,
    }
}

fn links(tokens: [u64; 2], sid: u64) -> [LinkCtl; 2] {
    [
        LinkCtl::new(0, tokens[0], sid),
        LinkCtl::new(1, tokens[1], sid),
    ]
}

/// A GPU pair where link 0 of each side pairs with the other and link 1 has no peer.
fn paired_fakes() -> (FakeGsp, FakeGsp) {
    let a = FakeGsp::new([0xb0, 0]);
    let mut b = FakeGsp::new([0xa0, 0]);
    b.clock = a.clock.clone();
    (a, b)
}

/// A GPU pair bridged on both links: link i of each side pairs with link i of the other.
fn bridged_fakes() -> (FakeGsp, FakeGsp) {
    let a = FakeGsp::new([0xb0, 0xb1]);
    let mut b = FakeGsp::new([0xa0, 0xa1]);
    b.clock = a.clock.clone();
    (a, b)
}

/// Runs `bring_up_pair` with `a` (instance `ia`, bus 0x1a) registered first and `b` (instance
/// `ib`, bus 0x1b), links tokens `0xa0..` and `0xb0..`.
fn bring_up(
    fa: &mut FakeGsp,
    fb: &mut FakeGsp,
    ia: u32,
    ib: u32,
) -> (NvStatus, [LinkCtl; 2], [LinkCtl; 2]) {
    let mut la = links([0xa0, 0xa1], 0x11);
    let mut lb = links([0xb0, 0xb1], 0x22);
    let st = {
        let mut a = GpuEnd {
            inst: ia,
            pci: pci(0x1a),
            gsp: fa,
            links: &mut la,
        };
        let mut b = GpuEnd {
            inst: ib,
            pci: pci(0x1b),
            gsp: fb,
            links: &mut lb,
        };
        seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2)
    };
    (st, la, lb)
}

#[test]
fn callback_and_topology_layouts_match_header() {
    let mut p = [0u8; CALLBACK_BYTES];
    assert_eq!(
        seq::encode_pre_hs(&mut p, 1, 2, 4),
        NvStatus::OK,
        "PRE_HS encodes"
    );
    assert_eq!(le::idx::u32(&p, 0), 1, "linkId at +0");
    assert_eq!(p[8], CallbackType::SetDlLinkMode as u8, "type at +8");
    assert_eq!(
        le::idx::u64(&p, 0x10),
        u64::from(dl::PRE_HS),
        "mode at +0x10"
    );
    assert_eq!(p[0x18], 0, "bSync at +0x18");
    assert_eq!(le::idx::u32(&p, 0x1c), dl::PRE_HS, "linkMode at +0x1c");
    assert_eq!(le::idx::u32(&p, 0x20), 2, "remote device type at +0x20");
    assert_eq!(le::idx::u32(&p, 0x24), 4, "ipVerDlPl at +0x24");

    assert_eq!(
        seq::encode_discovery_token(&mut p, 0, true, 4, 0xdead_beef),
        NvStatus::OK
    );
    assert_eq!(le::idx::u32(&p, 0x10), 4);
    assert_eq!(le::idx::u64(&p, 0x18), 0xdead_beef);

    let r = seq::RemoteEnd {
        device_type: 2,
        chip_sid: 0x55,
        link_number: 1,
        pci: GpuPci {
            domain: 0x10,
            bus: 0x1b,
            device: 0x02,
            pci_device_id: 0x1e30,
        },
    };
    let mut c = [0u8; seq::LINK_CONNECTION_BYTES];
    assert_eq!(
        seq::encode_link_connection(&mut c, 0, 0x0f, &r),
        NvStatus::OK
    );
    assert_eq!(le::idx::u64(&c, 0), 2);
    assert_eq!(le::idx::u64(&c, 8), 0x55);
    assert_eq!(le::idx::u32(&c, 0x14), 0x0f, "laneRxdetStatusMask");
    assert_eq!(le::idx::u32(&c, 0x18), 1, "remote link number");
    assert_eq!(le::idx::u32(&c, 0x1c), 0x1e30, "remote PCI device ID");
    assert_eq!(le::idx::u32(&c, 0x20), 0x10, "remote domain");
    assert_eq!((c[0x24], c[0x25], c[0x26], c[0x27]), (0x1b, 0x02, 0, 1));
}

#[test]
fn peer_id_is_lowest_connecting_link() {
    assert_eq!(seq::unique_peer_id(0b11), Some(0));
    assert_eq!(seq::unique_peer_id(0b10), Some(1));
    assert_eq!(seq::unique_peer_id(0), None);
    let mut l = links([1, 2], 7);
    let peer = pci(0x1b);
    l[1].remote = Some(seq::RemoteEnd {
        device_type: 2,
        chip_sid: 0,
        link_number: 0,
        pci: peer,
    });
    assert_eq!(seq::peer_link_mask(&l, &peer), 0b10);
    assert_eq!(
        seq::peer_link_mask(&l, &pci(0x2b)),
        0,
        "other GPU has no links"
    );
}

#[test]
fn p2p_caps_and_pair_caps_encoding() {
    let (caps, status) = seq::p2p_caps_nvlink(true);
    assert_eq!(caps, 0x1b, "WRITE|READ|NVLINK|ATOMICS");
    assert_eq!(status, [0, 0, 0, 0, 5, 5, 5, 5, 5]);
    assert_eq!(
        seq::p2p_caps_nvlink(false).0,
        0x0b,
        "no atomics bit without atomics"
    );

    let tu = NvlinkProfile::for_family(ArchFamily::Turing);
    assert_eq!(tu.caps_tbl, 0x151f, "NVLink 2.2 enabled, no bridge bits");
    let bridged = seq::caps_profile_for_pair(tu, 0b11, 0b11);
    assert_eq!(
        bridged.caps_tbl, 0x15df,
        "bridge-sensable 0x80 and bridged 0x40 added"
    );
    assert_eq!(seq::caps_profile_for_pair(tu, 0, 0).caps_tbl, 0x151f);
    assert_eq!(seq::bridged_mask(&links([0, 0], 0)), 0);
}

#[test]
fn bring_up_pair_orders_controls_and_trains_to_active() {
    let (mut fa, mut fb) = paired_fakes();
    let (st, la, lb) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(st, NvStatus::OK);

    // `_nv041924rm` on A: A's UPDATE_LINK_CONNECTION comes first (discovery loop), then per
    // link A's peer mask and post-topology enable, B's connection, peer mask and enable, then
    // A's and B's current config.
    let a_conn = fa.ctl_at(cmd::UPDATE_LINK_CONNECTION, 0);
    let a_mask = fa.ctl_at(cmd::UPDATE_PEER_LINK_MASK, 0);
    let a_enable = fa.ctl_at(cmd::ENABLE_LINKS_POST_TOPOLOGY, 0);
    let b_conn = fb.ctl_at(cmd::UPDATE_LINK_CONNECTION, 0);
    let b_mask = fb.ctl_at(cmd::UPDATE_PEER_LINK_MASK, 0);
    let b_enable = fb.ctl_at(cmd::ENABLE_LINKS_POST_TOPOLOGY, 0);
    let a_cfg = fa.ctl_at(cmd::UPDATE_CURRENT_CONFIG, 0);
    let b_cfg = fb.ctl_at(cmd::UPDATE_CURRENT_CONFIG, 0);
    let order = [
        a_conn, a_mask, a_enable, b_conn, b_mask, b_enable, a_cfg, b_cfg,
    ];
    assert!(
        order.windows(2).all(|w| w[0] < w[1]),
        "topology order {order:?}"
    );
    assert!(
        fa.cb_at(0x01, 0, u64::from(dl::HS)) > b_cfg,
        "SET_DL(HS) on end 0 after topology"
    );
    assert!(
        fb.issued(cmd::CORE_CALLBACK, 0x0c).count() == 1,
        "training complete on end 1"
    );

    assert_eq!(la[0].remote.map(|r| r.link_number), Some(0));
    assert_eq!(lb[0].remote.map(|r| r.link_number), Some(0));
    assert!(la[0].active && lb[0].active);
    assert!(fa.pm[0] && fb.pm[0], "connected link reaches post-HS PM");
    assert!(la[1].remote.is_none(), "unpaired link stays PCIe");
    assert_eq!(
        fa.count(cmd::CORE_CALLBACK, 0x0a),
        2,
        "each of A's links wrote its token once"
    );
    assert_eq!(
        fb.count(cmd::CORE_CALLBACK, 0x0a),
        1,
        "B's unpaired link wrote once, no reader"
    );
}

#[test]
fn p2p_map_pair_programs_peer_zero_on_both_gpus() {
    let (mut fa, mut fb) = paired_fakes();
    let mut la = links([0xa0, 0xa1], 0x11);
    let mut lb = links([0xb0, 0xb1], 0x22);
    {
        let mut a = GpuEnd {
            inst: 0,
            pci: pci(0x1a),
            gsp: &mut fa,
            links: &mut la,
        };
        let mut b = GpuEnd {
            inst: 1,
            pci: pci(0x1b),
            gsp: &mut fb,
            links: &mut lb,
        };
        assert_eq!(
            seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2),
            NvStatus::OK
        );
        let ids = seq::p2p_map_pair(&mut a, &mut b);
        assert_eq!(ids, Ok((0, 0)));
    }
    let en = fa.position(cmd::ENABLE_NVLINK_PEER, 0xff).unwrap();
    let pre = fa.position(cmd::PRE_SETUP_NVLINK_PEER, 0xff).unwrap();
    let post = fa.position(cmd::POST_SETUP_NVLINK_PEER, 0xff).unwrap();
    assert!(en < pre && pre < post);
    assert!(fb.position(cmd::POST_SETUP_NVLINK_PEER, 0xff).is_some());
}

#[test]
fn single_gpu_has_no_connections_and_no_peer_mapping() {
    let mut fa = FakeGsp::new([0, 0]);
    let mut fb = FakeGsp::new([0, 0]);
    let mut la = links([0xa0, 0xa1], 1);
    let mut lb: [LinkCtl; 0] = [];
    let mut a = GpuEnd {
        inst: 0,
        pci: pci(0x1a),
        gsp: &mut fa,
        links: &mut la,
    };
    let mut b = GpuEnd {
        inst: 1,
        pci: pci(0x1b),
        gsp: &mut fb,
        links: &mut lb,
    };
    assert_eq!(
        seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2),
        NvStatus::OK
    );
    assert!(a.links.iter().all(|l| l.remote.is_none()));
    assert_eq!(
        seq::p2p_map_pair(&mut a, &mut b),
        Err(NvStatus::NOT_SUPPORTED)
    );
}

#[test]
fn inactive_connected_link_fails_bring_up() {
    let (mut fa, mut fb) = paired_fakes();
    fb.active_mask = 0;
    let mut la = links([0xa0, 0xa1], 1);
    let mut lb = links([0xb0, 0xb1], 2);
    let mut a = GpuEnd {
        inst: 0,
        pci: pci(0x1a),
        gsp: &mut fa,
        links: &mut la,
    };
    let mut b = GpuEnd {
        inst: 1,
        pci: pci(0x1b),
        gsp: &mut fb,
        links: &mut lb,
    };
    assert_eq!(
        seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2),
        TRAIN_FAILED
    );
}

#[test]
fn refused_set_callback_does_not_abort_off_to_safe() {
    // `_nv047761rm` ignores every phase's status and the phases ignore their set callbacks: a
    // refused SET_RX(INIT_TERM) on link 0 leaves the pass running, and both links reach SAFE.
    let mut f = FakeGsp::new([0, 0]);
    f.fail_type = Some((0x07, 1));
    let mut l = links([1, 2], 3);
    assert_eq!(
        seq::off_to_safe(&mut f, NvlinkVersion::V2_2, &mut l),
        NvStatus::OK
    );
    assert_eq!(
        f.count(cmd::CORE_CALLBACK, 0x07),
        2 + 2,
        "INIT_TERM and RXCAL on both"
    );
    assert_eq!(f.dl, {
        let mut d = [dl::OFF; LINKS];
        d[0] = dl::SAFE;
        d[1] = dl::SAFE;
        d
    });
    assert!(l.iter().all(|x| x.rx_detected && !x.excluded));
}

#[test]
fn off_to_safe_steps_both_gpus_through_each_phase_together() {
    // `_nv047748rm` hands `_nv047761rm` every link of every registered device, and each phase
    // walks that whole list: both GPUs' links are RX-terminated (B) before either runs RX detect
    // (C, D). Run per GPU, A's GET_RX_SUBLINK_DETECT came before B terminated and was refused
    // (0x57) on hardware.
    let (mut fa, mut fb) = paired_fakes();
    fa.far_terminated = Some(fb.terminated.clone());
    fb.far_terminated = Some(fa.terminated.clone());
    let (st, la, lb) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(st, NvStatus::OK);
    assert!(la.iter().chain(lb.iter()).all(|l| l.rx_detected));
    assert!(la[0].active && lb[0].active);
    let term = u64::from(sublink::RX_INIT_TERM);
    let last_term = [&fa, &fb]
        .iter()
        .flat_map(|f| {
            f.issued(cmd::CORE_CALLBACK, 0x07)
                .filter(|e| e.mode == term)
        })
        .map(|e| e.at)
        .max()
        .unwrap();
    for f in [&fa, &fb] {
        for ty in [0x08u8, 0x09] {
            assert!(
                f.issued(cmd::CORE_CALLBACK, ty).all(|e| e.at > last_term),
                "type {ty:#x}"
            );
        }
    }
    // Phase E (TX common mode) on B's last link comes before phase F (RXCAL) on A's first.
    let rxcal = u64::from(sublink::RX_CAL);
    assert!(fb.cb_at(0x05, 1, 8) < fa.cb_at(0x07, 0, rxcal));
}

#[test]
fn stalled_safe_poll_is_bounded_and_marks_timeout() {
    let mut f = FakeGsp::new([0, 0]);
    f.stuck_dl = Some(6);
    let mut l = links([1, 2], 3);
    assert_eq!(
        seq::off_to_safe(&mut f, NvlinkVersion::V2_2, &mut l),
        NvStatus::OK
    );
    assert!(l.iter().all(|x| x.safe_timeout), "stuck links are flagged");
    // `_nv047808rm`: 2 links x 70 DL polls; a DL timeout skips the sublink polls. One final step.
    assert_eq!(f.delays, 2 * 70 + 1, "polls stay within the stock bounds");
    assert_eq!(
        f.count(cmd::CORE_CALLBACK, 0x04),
        0,
        "no sublink poll after a DL timeout"
    );
}

#[test]
fn legacy_safe_retries_stop_after_limit() {
    let mut f = FakeGsp::new([0, 0]);
    f.stuck_dl = Some(6);
    let mut l = links([1, 2], 3);
    for _ in 0..9 {
        let _ = seq::off_to_safe(&mut f, NvlinkVersion::V2_2, &mut l);
    }
    assert!(l[0].failed && l[1].failed, "retry budget exhausted");
    assert_eq!(l[0].retries, 8);
    assert_eq!(
        f.count(cmd::CORE_CALLBACK, 0x01),
        2 * 8,
        "SET_DL(SAFE) sent only within budget"
    );
}

#[test]
fn discovery_tolerates_write_not_supported() {
    let (mut fa, mut fb) = paired_fakes();
    fa.write_not_supported = true;
    fb.write_not_supported = true;
    let mut la = links([0xa0, 0xa1], 1);
    let mut lb = links([0xb0, 0xb1], 2);
    let mut a = GpuEnd {
        inst: 0,
        pci: pci(0x1a),
        gsp: &mut fa,
        links: &mut la,
    };
    let mut b = GpuEnd {
        inst: 1,
        pci: pci(0x1b),
        gsp: &mut fb,
        links: &mut lb,
    };
    assert_eq!(
        seq::off_to_safe(a.gsp, NvlinkVersion::V2_2, a.links),
        NvStatus::OK
    );
    assert_eq!(
        seq::off_to_safe(b.gsp, NvlinkVersion::V2_2, b.links),
        NvStatus::OK
    );
    assert_eq!(
        seq::discover(&mut a, &mut b, NvlinkVersion::V2_2),
        NvStatus::OK
    );
    assert_eq!(a.links[0].remote.map(|r| r.link_number), Some(0));
    assert_eq!(a.links[1].remote, None);
    assert_eq!(a.links[0].token_writes, 1, "one write per eligible link");
}

#[test]
fn training_steps_every_connection_through_each_phase_together() {
    // `_nv047805rm` runs each SAFE -> HS phase over every connection before the next phase; only
    // the final HS poll and post-HS steps run per connection, end 0 then end 1 at each step.
    let (mut fa, mut fb) = bridged_fakes();
    let (st, la, lb) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(st, NvStatus::OK);
    assert!(la.iter().chain(lb.iter()).all(|l| l.active));
    let prbs = u64::from(sublink::TX_PRBS_EN);
    let hs_tx = u64::from(sublink::TX_HS);
    let (pre_hs, hs) = (u64::from(dl::PRE_HS), u64::from(dl::HS));
    let at = |f: &FakeGsp, ty, link, mode| f.cb_at(ty, link, mode);
    assert!(
        at(&fa, 0x05, 1, prbs) < at(&fa, 0x05, 0, hs_tx),
        "PRBS on both before TX HS"
    );
    assert!(at(&fb, 0x05, 1, prbs) < at(&fa, 0x05, 0, hs_tx));
    assert!(
        at(&fa, 0x05, 1, hs_tx) < at(&fa, 0x01, 0, pre_hs),
        "TX HS on both before PRE_HS"
    );
    assert!(
        at(&fa, 0x01, 1, hs) < at(&fa, 0x0c, 0, 0),
        "HS on both before training complete"
    );
    let tc0 = (at(&fa, 0x0c, 0, 0), at(&fb, 0x0c, 0, 0));
    let post0 = at(&fa, 0x05, 0, u64::from(sublink::TX_POST_HS));
    assert!(
        tc0.0 < tc0.1 && tc0.1 < post0,
        "each post-HS step on end 0 then end 1"
    );
    assert!(
        at(&fb, 0x01, 0, u64::from(dl::ENABLE_PM)) < at(&fa, 0x0c, 1, 0),
        "per connection"
    );
    assert_eq!(
        fa.issued(cmd::CORE_CALLBACK, 0x01)
            .filter(|e| e.mode == hs)
            .count(),
        2
    );
    assert_eq!(
        fb.issued(cmd::CORE_CALLBACK, 0x01)
            .filter(|e| e.mode == hs)
            .count(),
        0
    );
}

#[test]
fn hs_end_is_the_token_writer_not_the_lower_instance() {
    // The legacy training sends SET_DL(HS) to `conn+0x10`, the link that wrote the token
    // (`_nv047734rm(writer, reader)`). Writers are walked in core-library registration order, so
    // `a` (registered first) is end 0 even with the higher GPU instance. The lower-instance link
    // master (`_nv047835rm`) only sets the core-library master flag; it issues no control.
    let (mut fa, mut fb) = paired_fakes();
    let (st, la, lb) = bring_up(&mut fa, &mut fb, 7, 2);
    assert_eq!(st, NvStatus::OK);
    assert!(la[0].end0 && !lb[0].end0);
    let hs = u64::from(dl::HS);
    assert_eq!(
        fa.issued(cmd::CORE_CALLBACK, 0x01)
            .filter(|e| e.mode == hs)
            .count(),
        1
    );
    assert_eq!(
        fb.issued(cmd::CORE_CALLBACK, 0x01)
            .filter(|e| e.mode == hs)
            .count(),
        0
    );
    let mask = fa.issued(cmd::UPDATE_PEER_LINK_MASK, 0xff).next().unwrap();
    assert_eq!(
        le::idx::u32(&mask.bytes, 0),
        2,
        "peer mask names the peer's instance"
    );
}

#[test]
fn trained_pair_publishes_connected_links_and_caps_from_that_state() {
    let (mut fa, mut fb) = paired_fakes();
    let mut la = links([0xa0, 0xa1], 0x11);
    let mut lb = links([0xb0, 0xb1], 0x22);
    let peer = pci(0x1b);
    let st = {
        let mut a = GpuEnd {
            inst: 0,
            pci: pci(0x1a),
            gsp: &mut fa,
            links: &mut la,
        };
        let mut b = GpuEnd {
            inst: 1,
            pci: peer,
            gsp: &mut fb,
            links: &mut lb,
        };
        seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2)
    };
    assert_eq!(st, NvStatus::OK);

    let (table, mask) = seq::published_links(st, &la, 7, &peer);
    assert_eq!(mask, 0b01, "link 1 has no remote end and stays down");
    assert_eq!(
        table[0],
        NvlinkLiveLinkInfo {
            active: true,
            remote_gpu_id: 7,
            remote_link: 0,
        }
    );
    assert_eq!(table[1], NvlinkLiveLinkInfo::default());
    assert_eq!(
        seq::published_links(st, &la, 9, &pci(0x1c)).1,
        0,
        "a GPU that is not the remote end publishes nothing"
    );

    let profile = seq::caps_profile_for_pair(
        NvlinkProfile::for_family(ArchFamily::Turing),
        u64::from(mask),
        u64::from(mask),
    );
    let mut caps = [0u8; CAPS_PARAMS_BYTES];
    assert_eq!(
        encode_caps(profile, u64::from(mask), u64::from(mask), &mut caps),
        NvStatus::OK
    );
    assert_eq!(&caps[0..4], &0x15dfu32.to_le_bytes());
    assert_eq!(&caps[4..8], &[4, 4, 4, 4]);
}

#[test]
fn failed_bring_up_publishes_nothing_and_keeps_pcie() {
    let (mut fa, mut fb) = paired_fakes();
    fb.active_mask = 0;
    let mut la = links([0xa0, 0xa1], 1);
    let mut lb = links([0xb0, 0xb1], 2);
    let peer = pci(0x1b);
    let st = {
        let mut a = GpuEnd {
            inst: 0,
            pci: pci(0x1a),
            gsp: &mut fa,
            links: &mut la,
        };
        let mut b = GpuEnd {
            inst: 1,
            pci: peer,
            gsp: &mut fb,
            links: &mut lb,
        };
        seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2)
    };
    assert_eq!(st, TRAIN_FAILED);
    assert!(
        la[0].remote.is_some(),
        "the remote end was recorded before the failure"
    );
    assert_eq!(
        seq::published_links(st, &la, 7, &peer),
        ([NvlinkLiveLinkInfo::default(); seq::PUBLISHED_LINKS], 0)
    );
}

#[test]
fn construct_load_controls_follow_stock_order() {
    let mut f = FakeGsp::new([0, 0]);
    let mut l = links([1, 2], 0);
    assert_eq!(
        seq::construct_and_load(&mut f, NvlinkVersion::V2_2, &mut l),
        NvStatus::OK
    );
    assert_eq!(
        f.control_ids(),
        std::vec![
            cmd::GET_DEVICE_INFO,
            cmd::GET_DEVICE_INFO,
            cmd::IOCTRL_DEVICE_INFO,
            cmd::SYNC_LINK_MASKS,
            cmd::GET_NUM_ACTIVE_LINK_PER_IOCTRL,
            cmd::CORE_REG_0AC8,
            cmd::PROCESS_INIT_DISABLED,
            cmd::SYNC_LINK_MASKS,
            cmd::PROGRAM_LINK_SPEED,
            cmd::SYNC_LINK_MASKS,
            cmd::ENABLE_LINKS,
            cmd::LINK_ACTIVE_STATUS,
            cmd::PROGRAM_BUFFERREADY,
        ],
        "PreInit, IsPresent, then Load; no link-state 0xaae before training"
    );
    assert_eq!(f.delays, 0, "the construct stage polls nothing");
    assert!(l.iter().all(|x| !x.excluded));
}

#[test]
fn construct_control_error_falls_back_before_any_token_is_written() {
    let ids = [
        cmd::GET_DEVICE_INFO,
        cmd::IOCTRL_DEVICE_INFO,
        cmd::SYNC_LINK_MASKS,
        cmd::GET_NUM_ACTIVE_LINK_PER_IOCTRL,
        cmd::CORE_REG_0AC8,
        cmd::PROCESS_INIT_DISABLED,
        cmd::PROGRAM_LINK_SPEED,
        cmd::ENABLE_LINKS,
        cmd::LINK_ACTIVE_STATUS,
        cmd::PROGRAM_BUFFERREADY,
    ];
    for id in ids {
        let (mut fa, mut fb) = paired_fakes();
        fa.fail_cmd = Some((id, 1));
        let mut la = links([0xa0, 0xa1], 0);
        let mut lb = links([0xb0, 0xb1], 0);
        let st = {
            let mut a = GpuEnd {
                inst: 0,
                pci: pci(0x1a),
                gsp: &mut fa,
                links: &mut la,
            };
            let mut b = GpuEnd {
                inst: 1,
                pci: pci(0x1b),
                gsp: &mut fb,
                links: &mut lb,
            };
            seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2)
        };
        assert_eq!(st, STALL_FAIL, "control {id:#x} failure is returned");
        assert_eq!(
            fa.count(cmd::CORE_CALLBACK, 0x0a),
            0,
            "no token written after {id:#x} failed"
        );
        assert!(la.iter().all(|x| x.remote.is_none()));
    }
}

#[test]
fn device_info_unusable_reply_falls_back() {
    let cases: [(&str, fn(&mut FakeGsp)); 5] = [
        ("no discovered links", |f| f.dev_discovered = 0),
        ("no ioctrl", |f| f.dev_ioctrl = 0),
        ("wrong ipver", |f| f.dev_ip_ver = 5),
        ("no entries", |f| f.dev_entries = 0),
        ("entry count past the array", |f| f.dev_entries = 65),
    ];
    for (name, mutate) in cases {
        let mut f = FakeGsp::new([0, 0]);
        mutate(&mut f);
        let mut l = links([1, 2], 0);
        assert_eq!(
            seq::construct_and_load(&mut f, NvlinkVersion::V2_2, &mut l),
            seq::BAD_REPLY,
            "{name}"
        );
    }
}

#[test]
fn gsp_init_disabled_link_is_excluded_and_never_controlled() {
    let mut f = FakeGsp::new([0, 0]);
    f.init_disabled = 0b10;
    let mut l = links([1, 2], 0);
    assert_eq!(
        seq::construct_and_load(&mut f, NvlinkVersion::V2_2, &mut l),
        NvStatus::OK
    );
    assert!(!l[0].excluded && l[1].excluded);
    assert_eq!(
        seq::off_to_safe(&mut f, NvlinkVersion::V2_2, &mut l),
        NvStatus::OK
    );
    assert_eq!(f.dl[0], dl::SAFE, "usable link reaches SAFE");
    assert_eq!(f.dl[1], dl::OFF, "excluded link gets no SET_DL");
    assert_eq!(f.count(cmd::CORE_CALLBACK, 0x01), 1);
}

#[test]
fn sync_masks_layout_matches_header() {
    let mut p = [0u8; seq::SYNC_MASKS_BYTES];
    let input = seq::SyncInput {
        discovered: 0x3,
        connected: 0x1,
        bridge_sensable: 0x3,
        bridged: 0x2,
    };
    assert_eq!(seq::encode_sync_masks(&mut p, input), NvStatus::OK);
    assert_eq!(le::idx::u64(&p, 0), 0x3, "discovered at +0");
    assert_eq!((p[8], le::idx::u64(&p, 0x10)), (1, 0x3), "mask at +8/+0x10");
    assert_eq!(
        (le::idx::u32(&p, 0x18), p[0x20], le::idx::u64(&p, 0x28)),
        (1, 1, 1),
        "connected at +0x18/+0x20/+0x28"
    );
    assert_eq!(
        (le::idx::u64(&p, 0x30), p[0x38], le::idx::u64(&p, 0x40)),
        (3, 1, 3),
        "bridge-sensable at +0x30/+0x38/+0x40"
    );
    assert_eq!(
        (le::idx::u32(&p, 0x48), p[0x50], le::idx::u64(&p, 0x58)),
        (2, 1, 2),
        "bridged at +0x48/+0x50/+0x58"
    );
    le::idx::put_u64(&mut p, 0x70, 0b100);
    le::idx::put_u64(&mut p, 0x88, 0b10);
    le::idx::put_u64(&mut p, 0xa0, 0b1);
    assert_eq!(
        seq::decode_sync_masks(&p),
        Some(seq::SyncMasks {
            init_disabled: 0b10,
            vbios_disabled: 0b100,
            initialized: 0b1,
        })
    );
}

#[test]
fn decoders_reject_short_replies_without_panicking() {
    assert_eq!(seq::decode_mode_reply(&[0u8; 0x13]), None);
    assert_eq!(seq::decode_mode_reply(&[0u8; 0x14]), Some(0));
    assert_eq!(seq::decode_sublink_reply(&[0u8; 0x17]), None);
    assert_eq!(seq::decode_sublink_reply(&[0u8; 0x18]), Some((0, 0)));
    assert_eq!(seq::decode_token_reply(&[0u8; 0x1f]), None);
    assert_eq!(seq::decode_token_reply(&[0u8; 0x20]), Some(0));
    assert_eq!(seq::decode_sync_masks(&[0u8; 0x8f]), None);
    assert_eq!(seq::decode_sync_masks(&[0u8; 0xa7]), None);
    assert_eq!(
        seq::decode_sync_masks(&[0u8; seq::SYNC_MASKS_BYTES]),
        Some(seq::SyncMasks::default())
    );
}

#[test]
fn short_block_replies_fall_back_without_panicking() {
    let cases: [(&str, u32, usize); 2] = [
        (
            "device info",
            cmd::GET_DEVICE_INFO,
            seq::DEVICE_INFO_BYTES - 1,
        ),
        ("sync masks", cmd::SYNC_LINK_MASKS, 0x8f),
    ];
    for (name, id, n) in cases {
        let mut f = FakeGsp::new([0, 0]);
        f.truncate_block = Some((id, n));
        let mut l = links([1, 2], 0);
        assert_eq!(
            seq::construct_and_load(&mut f, NvlinkVersion::V2_2, &mut l),
            seq::BAD_REPLY,
            "{name}"
        );
    }
}

#[test]
fn discovery_tokens_are_unique_nonzero_and_sid_is_zero() {
    let src = seq::DiscoveryTokens::new();
    let a = seq::link_slots([src.fresh(), src.fresh()]);
    let b = seq::link_slots([src.fresh(), src.fresh()]);
    let mut all: std::vec::Vec<u64> = a.iter().chain(b.iter()).map(|l| l.token).collect();
    assert!(all.iter().all(|t| *t != 0), "no zero token");
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 4, "unique across links and GPUs");
    assert!(a.iter().chain(b.iter()).all(|l| l.local_sid == 0));
    assert_eq!((a[1].link_id, b[0].link_id), (1, 0));
}

#[test]
fn pair_forms_with_fresh_tokens_and_zero_sid() {
    let src = seq::DiscoveryTokens::new();
    let mut la = seq::link_slots([src.fresh(), src.fresh()]);
    let mut lb = seq::link_slots([src.fresh(), src.fresh()]);
    let (ta, tb) = (la[0].token, lb[0].token);
    let mut fa = FakeGsp::new([tb, 0]);
    let mut fb = FakeGsp::new([ta, 0]);
    let st = {
        let mut a = GpuEnd {
            inst: 0,
            pci: pci(0x1a),
            gsp: &mut fa,
            links: &mut la,
        };
        let mut b = GpuEnd {
            inst: 1,
            pci: pci(0x1b),
            gsp: &mut fb,
            links: &mut lb,
        };
        seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2)
    };
    assert_eq!(st, NvStatus::OK);
    assert_eq!(la[0].remote.map(|r| r.chip_sid), Some(0), "SID sent is 0");
    assert_eq!(lb[0].remote.map(|r| r.chip_sid), Some(0));
}

#[test]
fn failed_token_write_is_ignored_like_stock() {
    let (mut fa, mut fb) = paired_fakes();
    fa.fail_type = Some((0x0a, 8));
    let mut la = links([0xa0, 0xa1], 1);
    let mut lb = links([0xb0, 0xb1], 2);
    let mut a = GpuEnd {
        inst: 0,
        pci: pci(0x1a),
        gsp: &mut fa,
        links: &mut la,
    };
    let mut b = GpuEnd {
        inst: 1,
        pci: pci(0x1b),
        gsp: &mut fb,
        links: &mut lb,
    };
    assert_eq!(
        seq::off_to_safe(a.gsp, NvlinkVersion::V2_2, a.links),
        NvStatus::OK
    );
    assert_eq!(
        seq::off_to_safe(b.gsp, NvlinkVersion::V2_2, b.links),
        NvStatus::OK
    );
    assert_eq!(
        seq::discover(&mut a, &mut b, NvlinkVersion::V2_2),
        NvStatus::OK
    );
    assert_eq!(a.links[0].remote.map(|r| r.link_number), Some(0));
}

#[test]
fn failed_token_read_does_not_connect() {
    let (mut fa, mut fb) = paired_fakes();
    fa.fail_type = Some((0x0b, 100));
    fb.fail_type = Some((0x0b, 100));
    let mut la = links([0xa0, 0xa1], 1);
    let mut lb = links([0xb0, 0xb1], 2);
    let mut a = GpuEnd {
        inst: 0,
        pci: pci(0x1a),
        gsp: &mut fa,
        links: &mut la,
    };
    let mut b = GpuEnd {
        inst: 1,
        pci: pci(0x1b),
        gsp: &mut fb,
        links: &mut lb,
    };
    assert_eq!(
        seq::off_to_safe(a.gsp, NvlinkVersion::V2_2, a.links),
        NvStatus::OK
    );
    assert_eq!(
        seq::off_to_safe(b.gsp, NvlinkVersion::V2_2, b.links),
        NvStatus::OK
    );
    assert_eq!(
        seq::discover(&mut a, &mut b, NvlinkVersion::V2_2),
        NvStatus::OK
    );
    assert!(a.links.iter().all(|l| l.remote.is_none()));
    assert!(b.links.iter().all(|l| l.remote.is_none()));
}

#[test]
fn tu102_pass_off_issues_no_control() {
    let (mut fa, mut fb) = paired_fakes();
    let mut la = links([0xa0, 0xa1], 1);
    let mut lb = links([0xb0, 0xb1], 2);
    let off = {
        let mut a = GpuEnd {
            inst: 0,
            pci: pci(0x1a),
            gsp: &mut fa,
            links: &mut la,
        };
        let mut b = GpuEnd {
            inst: 1,
            pci: pci(0x1b),
            gsp: &mut fb,
            links: &mut lb,
        };
        seq::run_pair_pass(
            false,
            ArchFamily::Turing,
            &mut a,
            &mut b,
            NvlinkVersion::V2_2,
        )
    };
    assert_eq!(off, None);
    assert_eq!(fa.log_len + fb.log_len, 0, "no control reached either GSP");
    let on = {
        let mut a = GpuEnd {
            inst: 0,
            pci: pci(0x1a),
            gsp: &mut fa,
            links: &mut la,
        };
        let mut b = GpuEnd {
            inst: 1,
            pci: pci(0x1b),
            gsp: &mut fb,
            links: &mut lb,
        };
        seq::run_pair_pass(
            true,
            ArchFamily::Turing,
            &mut a,
            &mut b,
            NvlinkVersion::V2_2,
        )
    };
    assert_eq!(on, Some(NvStatus::OK));
    assert!(fa.log_len > 0, "the enabled pass issues controls");
}

#[test]
fn link_connection_precedes_post_topology_and_carries_the_rxdet_mask() {
    // `_nv041924rm`: A's UPDATE_LINK_CONNECTION (0x20800a82) goes out in the discovery loop,
    // before the activation loop's ENABLE_LINKS_POST_TOPOLOGY (0x20800a83); B's goes out from A's
    // activation, before B's own 0x20800a83. `+0x14` is the GET_RX_SUBLINK_DETECT reply word of
    // that GPU's link (`_nv041925rm` -> `KN.link+0x68` -> `_nv042102rm`).
    let (mut fa, mut fb) = bridged_fakes();
    fa.rx_detect = [0x0f; LINKS];
    fb.rx_detect = [0x3c; LINKS];
    let (st, ..) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(st, NvStatus::OK);
    let a_conns: Vec<&Issued> = fa.issued(cmd::UPDATE_LINK_CONNECTION, 0xff).collect();
    let b_conns: Vec<&Issued> = fb.issued(cmd::UPDATE_LINK_CONNECTION, 0xff).collect();
    assert_eq!((a_conns.len(), b_conns.len()), (2, 2));
    let a_enables: Vec<&Issued> = fa.issued(cmd::ENABLE_LINKS_POST_TOPOLOGY, 0xff).collect();
    let b_enables: Vec<&Issued> = fb.issued(cmd::ENABLE_LINKS_POST_TOPOLOGY, 0xff).collect();
    assert!(
        a_conns[1].at < a_enables[0].at,
        "both A connections before A's first enable"
    );
    assert!(b_conns[0].at < b_enables[0].at && b_conns[1].at < b_enables[1].at);
    assert!(
        a_enables[0].at < b_conns[0].at,
        "B's connection comes from A's activation"
    );
    for (e, link) in a_enables.iter().zip(0u32..) {
        assert_eq!(le::idx::u32(&e.bytes, 0), 1 << link, "one link per enable");
    }
    for c in &a_conns {
        assert_eq!(le::idx::u32(&c.bytes, 0x14), 0x0f, "A's rxdet lane mask");
    }
    for c in &b_conns {
        assert_eq!(le::idx::u32(&c.bytes, 0x14), 0x3c, "B's rxdet lane mask");
    }
    let masks: Vec<u64> = fa
        .issued(cmd::UPDATE_PEER_LINK_MASK, 0xff)
        .map(|e| le::idx::u64(&e.bytes, 8))
        .collect();
    assert_eq!(
        masks,
        [0b01, 0b11],
        "the peer mask grows by one link per activation"
    );
}

#[test]
fn current_config_resyncs_bridge_masks_first() {
    // `_nv042101rm` calls `FilterBridgeLinks_TU102` (`_nv041970rm`), which re-sends
    // SYNC_LINK_MASKS (0x20803039) with connected = bridged = rx-detected links and
    // bridge-sensable = discovered, before UPDATE_CURRENT_CONFIG (0x20800a78). The same filter is
    // the tail pass at load, where no link is registered yet.
    let (mut fa, mut fb) = paired_fakes();
    let (st, ..) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(st, NvStatus::OK);
    for f in [&fa, &fb] {
        let syncs: Vec<&Issued> = f.issued(cmd::SYNC_LINK_MASKS, 0xff).collect();
        assert_eq!(
            syncs.len(),
            4,
            "three load passes and the current-config pass"
        );
        let load_tail = &syncs[2].bytes;
        assert_eq!(
            le::idx::u64(load_tail, 0x40),
            0b11,
            "load tail: bridge-sensable"
        );
        assert_eq!(
            le::idx::u64(load_tail, 0x28),
            0,
            "load tail: nothing connected yet"
        );
        assert_eq!(
            le::idx::u64(&syncs[1].bytes, 0x40),
            0,
            "earlier passes: no bridge-sensable"
        );
        let resync = syncs[3];
        let cfg = f.ctl_at(cmd::UPDATE_CURRENT_CONFIG, 0);
        assert!(resync.at < cfg, "resync right before current config");
        assert_eq!(le::idx::u64(&resync.bytes, 0), 0b11, "discovered");
        assert_eq!(
            (
                le::idx::u32(&resync.bytes, 0x18),
                le::idx::u64(&resync.bytes, 0x28)
            ),
            (0b11, 0b11),
            "connected = rx-detected links, not only the paired one"
        );
        assert_eq!(le::idx::u64(&resync.bytes, 0x40), 0b11, "bridge-sensable");
        assert_eq!(le::idx::u64(&resync.bytes, 0x58), 0b11, "bridged");
    }
}

#[test]
fn sublink_reads_preset_off_so_an_untouched_reply_is_not_hs() {
    // `_nv041928rm` / `_nv041926rm` store u64 7 at `+0x10` before the call. A GSP that answers
    // OK without filling the reply then reads (OFF, 0), not (TX_HS, 0), and the HS sublink polls
    // run to their 7000-read bound instead of passing at once.
    let (mut fa, mut fb) = paired_fakes();
    fa.silent_hs_sublink = true;
    fb.silent_hs_sublink = true;
    let (st, la, _) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(
        st,
        NvStatus::OK,
        "training statuses are ignored; the active check decides"
    );
    assert!(la[0].active);
    assert!(
        fa.issued(cmd::CORE_CALLBACK, 0x04).all(|e| e.mode == 7),
        "every TX read presets OFF"
    );
    assert!(fb.issued(cmd::CORE_CALLBACK, 0x06).all(|e| e.mode == 7));
    // Both `_nv047780rm` polls time out on TX, so neither RX poll runs; plus the one final step
    // of the shared OFF -> SAFE pass.
    assert_eq!(fa.delays + fb.delays, 1 + 2 * 7000);
}

#[test]
fn discovery_writes_a_token_only_after_a_fresh_safe_read() {
    // A link whose SET_DL(SAFE) did not take reads its DL from GSP before writing a token
    // (`_nv047748rm`, `handlers+0x30`); stock never reads the safe-timeout flag. The sequencer
    // keeps no optimistic DL, so no token is written and the GPU keeps PCIe.
    let (mut fa, mut fb) = paired_fakes();
    fa.stuck_dl = Some(6);
    fb.stuck_dl = Some(6);
    let (st, la, lb) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(st, NvStatus::OK, "nothing connected, nothing to train");
    assert!(la
        .iter()
        .chain(lb.iter())
        .all(|l| l.safe_timeout && l.remote.is_none()));
    assert_eq!(
        fa.count(cmd::CORE_CALLBACK, 0x0a) + fb.count(cmd::CORE_CALLBACK, 0x0a),
        0
    );
    assert_eq!(fa.issued(cmd::UPDATE_LINK_CONNECTION, 0xff).count(), 0);
    assert_eq!(
        seq::published_links(st, &la, 7, &pci(0x1b)).1,
        0,
        "no link published"
    );
}

#[test]
fn training_needs_both_ends_in_safe() {
    // `_nv047841rm` trains a connection only when `_nv047737rm(conn, SAFE)` reads both DLs and
    // all four sublinks in SAFE; B's link stuck outside SAFE leaves the pair untrained.
    let (mut fa, mut fb) = paired_fakes();
    fb.stuck_dl = Some(dl::SAFE);
    let (st, la, _) = bring_up(&mut fa, &mut fb, 0, 1);
    assert_eq!(st, TRAIN_FAILED);
    assert!(
        la[0].remote.is_some(),
        "the token exchange still pairs the links"
    );
    assert_eq!(
        fa.count(cmd::CORE_CALLBACK, 0x0c),
        0,
        "no training step was sent"
    );
}

/// The `CE_UPDATE_PCE_LCE_MAPPINGS_V2` block stock sends a TU102 bridged to one peer over two
/// links (`.data+0x11cc0` entry 2 through `_nv039740rm` and `_nv039840rm`).
fn two_link_pce_lce_block() -> [u8; seq::PCE_LCE_MAPPINGS_BYTES] {
    let mut want = [0u8; seq::PCE_LCE_MAPPINGS_BYTES];
    for i in 0..32 {
        le::idx::put_u32(&mut want, 4 * i, 0xf);
    }
    for (i, lce) in [3u32, 4, 4, 2].into_iter().enumerate() {
        le::idx::put_u32(&mut want, 4 * i, lce);
    }
    le::idx::put_u32(&mut want, 0x80, 0x4000_0003);
    le::idx::put_u32(&mut want, 0x84, 0x4000_0002);
    le::idx::put_u32(&mut want, 0x88, 0xf);
    le::idx::put_u32(&mut want, 0x8c, 0xf);
    le::idx::put_u32(&mut want, 0x90, 0x1f);
    want[0x94] = 1;
    want
}

/// Clocks of `UPDATE_CURRENT_CONFIG` and the CE remap that follows it (class DB, PCE-LCE update,
/// class DB), each at or after `from`.
fn ce_remap_after(f: &FakeGsp, from: u32) -> [u32; 4] {
    let cfg = f.ctl_at(cmd::UPDATE_CURRENT_CONFIG, from);
    let db0 = f.ctl_at(cmd::CE_UPDATE_CLASS_DB, cfg);
    let map = f.ctl_at(cmd::CE_UPDATE_PCE_LCE_MAPPINGS, db0);
    let db1 = f.ctl_at(cmd::CE_UPDATE_CLASS_DB, map);
    [cfg, db0, map, db1]
}

fn map_bridged_pair(fa: &mut FakeGsp, fb: &mut FakeGsp) -> Result<(u32, u32), NvStatus> {
    let mut la = links([0xa0, 0xa1], 0x11);
    let mut lb = links([0xb0, 0xb1], 0x22);
    let mut a = GpuEnd {
        inst: 0,
        pci: pci(0x1a),
        gsp: fa,
        links: &mut la,
    };
    let mut b = GpuEnd {
        inst: 1,
        pci: pci(0x1b),
        gsp: fb,
        links: &mut lb,
    };
    assert_eq!(
        seq::bring_up_pair(&mut a, &mut b, NvlinkVersion::V2_2),
        NvStatus::OK
    );
    seq::p2p_map_pair(&mut a, &mut b)
}

#[test]
fn two_link_pair_remaps_ces_after_each_current_config() {
    // `knvlinkUpdateCurrentConfig` (`_nv042101rm`) runs `_nv039840rm` for the shim-head CE after
    // UPDATE_CURRENT_CONFIG: CE_UPDATE_CLASS_DB, CE_UPDATE_PCE_LCE_MAPPINGS_V2, CE_UPDATE_CLASS_DB.
    // It runs from the topology pass (A, then B) and from each GPU's peer setup, between
    // PRE_SETUP and POST_SETUP.
    let (mut fa, mut fb) = bridged_fakes();
    assert_eq!(map_bridged_pair(&mut fa, &mut fb), Ok((0, 0)));
    let want = two_link_pce_lce_block();
    for f in [&fa, &fb] {
        let maps: Vec<&Issued> = f.issued(cmd::CE_UPDATE_PCE_LCE_MAPPINGS, 0xff).collect();
        assert_eq!(maps.len(), 2, "topology pass and peer setup");
        for m in &maps {
            assert_eq!(m.bytes[..], want[..], "2-link entry");
        }
        assert_eq!(f.count(cmd::CE_UPDATE_CLASS_DB, 0xff), 4);
        let topo = ce_remap_after(f, 0);
        assert!(topo.windows(2).all(|w| w[0] < w[1]), "remap order {topo:?}");
        let pre = f.ctl_at(cmd::PRE_SETUP_NVLINK_PEER, 0);
        let setup = ce_remap_after(f, pre);
        let post = f.ctl_at(cmd::POST_SETUP_NVLINK_PEER, 0);
        assert!(
            pre < setup[0] && setup.windows(2).all(|w| w[0] < w[1]) && setup[3] < post,
            "peer setup order {pre} {setup:?} {post}"
        );
    }
    let a_topo = ce_remap_after(&fa, 0);
    let b_topo = ce_remap_after(&fb, 0);
    assert!(a_topo[3] < b_topo[0], "A's topology remap before B's");
    let b_pre = fb.ctl_at(cmd::PRE_SETUP_NVLINK_PEER, 0);
    let a_post = fa.ctl_at(cmd::POST_SETUP_NVLINK_PEER, 0);
    assert!(a_post < b_pre, "A's peer setup before B's");
}

#[test]
fn ce_remap_failures_stop_where_stock_stops_and_keep_the_mapping() {
    // `_nv039840rm`: a failed first CE_UPDATE_CLASS_DB sends no map; a failed map skips the second
    // CE_UPDATE_CLASS_DB. `_nv042101rm` skips the remap when UPDATE_CURRENT_CONFIG fails. Callers
    // ignore the status, so the pair still maps.
    let cases = [
        (cmd::CE_UPDATE_CLASS_DB, 0, 2),
        (cmd::CE_UPDATE_PCE_LCE_MAPPINGS, 2, 2),
        (cmd::UPDATE_CURRENT_CONFIG, 0, 0),
    ];
    for (fail, maps, dbs) in cases {
        let (mut fa, mut fb) = bridged_fakes();
        fa.fail_cmd = Some((fail, u32::MAX));
        assert_eq!(map_bridged_pair(&mut fa, &mut fb), Ok((0, 0)), "{fail:#x}");
        assert_eq!(
            fa.count(cmd::CE_UPDATE_PCE_LCE_MAPPINGS, 0xff),
            maps,
            "{fail:#x}: maps sent"
        );
        assert_eq!(
            fa.count(cmd::CE_UPDATE_CLASS_DB, 0xff),
            dbs,
            "{fail:#x}: class DB syncs"
        );
        assert_eq!(fa.count(cmd::POST_SETUP_NVLINK_PEER, 0xff), 1);
        assert_eq!(fb.count(cmd::CE_UPDATE_PCE_LCE_MAPPINGS, 0xff), 2);
    }
}

#[test]
fn ce_auto_config_picks_the_tu102_entry_for_the_link_count() {
    // `_nv039709rm` matches sysmem links, max links per peer, symmetric, switch and peer count;
    // no match falls back to entry 0.
    let pick = |mask: u64| {
        let e = seq::tu102_ce_auto_config(&seq::CeTopology::single_peer(mask));
        (e.pce_lce, e.grce_lce)
    };
    assert_eq!(pick(0), ([0xf, 4, 2, 3], [4, 3]));
    assert_eq!(pick(0b10), ([0xf, 4, 2, 3], [3, 4]));
    assert_eq!(pick(0b11), ([3, 4, 4, 2], [3, 2]));
    assert_eq!(pick(0b111), pick(0), "no entry: entry 0");
}
