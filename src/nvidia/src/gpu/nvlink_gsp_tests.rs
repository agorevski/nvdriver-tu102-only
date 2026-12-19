//! Host tests for the TU102 GSP-client NVLink sequencer, run against a fake GSP. The fake keeps
//! each link's DL and sublink modes and answers the core callbacks; a sublink pair moves
//! together, and a SET_DL(PRE_HS) reaches HS at once, so the sequence runs to completion.
extern crate std;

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

struct FakeGsp {
    log: [(u32, u8); LOG_CAP],
    log_len: usize,
    counts: [u32; 256],
    dl: [u32; LINKS],
    tx: [u32; LINKS],
    rx_detect: [u32; LINKS],
    remote_token: [u64; LINKS],
    active_mask: u32,
    ignore_safe: bool,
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
}

impl FakeGsp {
    fn new(remote_token: [u64; 2]) -> Self {
        let mut f = Self {
            log: [(0, 0); LOG_CAP],
            log_len: 0,
            counts: [0; 256],
            dl: [dl::OFF; LINKS],
            tx: [0; LINKS],
            rx_detect: [0; LINKS],
            remote_token: [0; LINKS],
            active_mask: 0b11,
            ignore_safe: false,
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
                        if p[4] != 0 && mask & bit != 0 && self.active_mask & bit != 0 {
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
            0x01 => {
                if !(self.ignore_safe && mode == dl::SAFE) {
                    self.dl[link] = match mode {
                        dl::PRE_HS => dl::HS,
                        m => m,
                    };
                    if mode == dl::SAFE {
                        self.tx[link] = sublink::SAFE;
                    }
                }
            }
            0x04 => {
                le::idx::put_u32(p, 0x10, self.tx[link]);
                le::idx::put_u32(p, 0x14, 0);
            }
            0x05 => {
                self.tx[link] = mode;
            }
            0x06 => {
                le::idx::put_u32(p, 0x10, self.tx[link]);
                le::idx::put_u32(p, 0x14, 0);
            }
            0x07 => {}
            0x08 => le::idx::put_u32(p, 0x10, self.rx_detect[link]),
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
        decode(&buf);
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
    let b = FakeGsp::new([0xa0, 0]);
    (a, b)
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
    assert_eq!(seq::encode_link_connection(&mut c, 0, &r), NvStatus::OK);
    assert_eq!(le::idx::u64(&c, 0), 2);
    assert_eq!(le::idx::u64(&c, 8), 0x55);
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
    let mut la = links([0xa0, 0xa1], 0x11);
    let mut lb = links([0xb0, 0xb1], 0x22);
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

    let peer_mask = fa.position(cmd::UPDATE_PEER_LINK_MASK, 0xff).unwrap();
    let enable = fa.position(cmd::ENABLE_LINKS_POST_TOPOLOGY, 0xff).unwrap();
    let conn = fa.position(cmd::UPDATE_LINK_CONNECTION, 0xff).unwrap();
    let cfg = fa.position(cmd::UPDATE_CURRENT_CONFIG, 0xff).unwrap();
    assert!(
        peer_mask < enable && enable < conn && conn < cfg,
        "post-topology order"
    );
    assert!(
        fa.position_from(cmd::CORE_CALLBACK, 0x01, cfg).is_some(),
        "SET_DL(HS) after topology"
    );
    assert!(
        fa.position_from(cmd::CORE_CALLBACK, 0x0c, cfg).is_some(),
        "training follows topology"
    );

    assert_eq!(la[0].remote.map(|r| r.link_number), Some(0));
    assert_eq!(lb[0].remote.map(|r| r.link_number), Some(0));
    assert!(la[0].active && lb[0].active);
    assert_eq!(fa.dl[0], dl::ENABLE_PM, "connected link reaches post-HS PM");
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
fn gsp_callback_failure_is_returned_unchanged() {
    let mut f = FakeGsp::new([0, 0]);
    f.fail_type = Some((0x01, 1));
    let mut l = links([1, 2], 3);
    assert_eq!(
        seq::off_to_safe(&mut f, NvlinkVersion::V2_2, &mut l),
        STALL_FAIL
    );
}

#[test]
fn stalled_safe_poll_is_bounded_and_marks_timeout() {
    let mut f = FakeGsp::new([0, 0]);
    f.ignore_safe = true;
    let mut l = links([1, 2], 3);
    assert_eq!(
        seq::off_to_safe(&mut f, NvlinkVersion::V2_2, &mut l),
        NvStatus::OK
    );
    assert!(l.iter().all(|x| x.safe_timeout), "stuck links are flagged");
    // 2 links x (70 DL + 70 TX + 70 RX polls) + one final step.
    assert_eq!(
        f.delays,
        2 * 3 * 70 + 1,
        "polls stay within the stock bounds"
    );
}

#[test]
fn legacy_safe_retries_stop_after_limit() {
    let mut f = FakeGsp::new([0, 0]);
    f.ignore_safe = true;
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
fn legacy_train_pair_reaches_hs_and_runs_post_hs_steps() {
    let mut g0 = FakeGsp::new([0, 0]);
    let mut g1 = FakeGsp::new([0, 0]);
    let mut l0 = LinkCtl::new(0, 1, 1);
    let mut l1 = LinkCtl::new(0, 2, 2);
    let r = seq::RemoteEnd {
        device_type: 2,
        chip_sid: 0,
        link_number: 0,
        pci: pci(0x1b),
    };
    let st = seq::train_pair_to_hs(&mut g0, &mut l0, r, &mut g1, &mut l1, r, 4);
    assert_eq!(st, NvStatus::OK, "fake reaches HS on PRE_HS");
    assert_eq!(
        g0.count(cmd::CORE_CALLBACK, 0x0c),
        1,
        "training-complete once per end"
    );
    assert_eq!(g1.count(cmd::CORE_CALLBACK, 0x0c), 1);
    assert_eq!(g1.dl[0], dl::ENABLE_PM);
}

#[test]
fn tu102_pass_is_opt_in_and_turing_gsp_only() {
    assert!(!seq::pass_enabled(false, ArchFamily::Turing, true));
    assert!(!seq::pass_enabled(true, ArchFamily::Ampere, true));
    assert!(!seq::pass_enabled(true, ArchFamily::Turing, false));
    assert!(seq::pass_enabled(true, ArchFamily::Turing, true));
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
    assert_eq!(seq::encode_sync_masks(&mut p, 0x3), NvStatus::OK);
    assert_eq!(le::idx::u64(&p, 0), 0x3, "discovered at +0");
    assert_eq!((p[8], le::idx::u64(&p, 0x10)), (1, 0x3), "mask at +8/+0x10");
    assert_eq!(
        (p[0x50], le::idx::u64(&p, 0x58)),
        (1, 0),
        "bridged at +0x50/+0x58"
    );
    le::idx::put_u64(&mut p, 0x70, 0b100);
    le::idx::put_u64(&mut p, 0x88, 0b10);
    assert_eq!(
        seq::decode_sync_masks(&p),
        seq::SyncMasks {
            init_disabled: 0b10,
            vbios_disabled: 0b100,
        }
    );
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
