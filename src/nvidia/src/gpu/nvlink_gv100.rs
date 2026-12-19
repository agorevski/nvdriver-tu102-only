//! GV100 (Volta / Tesla V100-SXM2) NVLink HSHUB peer routing (`_nv035877rm`,
//! `0x1fbc00..0x1fbc08`), the PCE2LCE topology table and its programming, and the
//! copy-engine `PMC_ENABLE` bits, from NVIDIA 580.178.04 (`nv-kernel.o_binary`).

use super::registers::RegisterIo;

pub const GV100_LINK_MASK: u8 = 0x3f;

/// HSHUB peer routing registers (`_nv035877rm`, `_nv045547rm`, `_nv045423rm`).
pub const HSHUB_CONFIG0: u32 = 0x001f_bc00;
pub const HSHUB_CONFIG1: u32 = 0x001f_bc04;
pub const HSHUB_CONFIG2: u32 = 0x001f_bc08;
pub const HSHUB_CONFIG6: u32 = 0x001f_bc18;
pub const HSHUB_NUM_ACTIVE_LTCS: u32 = 0x001f_bc20;
pub const HSHUB_NUM_ACTIVE_LTCS2: u32 = 0x001f_bc24;
pub const FBHUB_NUM_ACTIVE_LTCS: u32 = 0x0010_0800;
pub const FBHUB_NUM_ACTIVE_LTCS2: u32 = 0x0010_0804;

#[inline]
fn rd<R: RegisterIo>(regs: &mut R, addr: u32) -> u32 {
    regs.read32(addr).unwrap_or(0xffff_ffff)
}

#[inline]
fn wr<R: RegisterIo>(regs: &mut R, addr: u32, val: u32) {
    let _ = regs.write32(addr, val);
}

/// Programs HSHUB (`0x1fbc00..0x1fbc08`) so `peer_id` (`0..7`) routes over NVLink
/// using the 6-bit `link_mask` (`_nv035877rm`). Returns readback `(cfg0, cfg1, cfg2)`.
pub fn program_hshub_peer<R: RegisterIo>(
    regs: &mut R,
    peer_id: u8,
    link_mask: u8,
) -> (u32, u32, u32) {
    if peer_id >= 8 {
        return (
            rd(regs, HSHUB_CONFIG0),
            rd(regs, HSHUB_CONFIG1),
            rd(regs, HSHUB_CONFIG2),
        );
    }
    let mask = u32::from(link_mask & GV100_LINK_MASK);
    let mut cfg0 = rd(regs, HSHUB_CONFIG0);
    let mut cfg1 = rd(regs, HSHUB_CONFIG1);
    let mut cfg2 = rd(regs, HSHUB_CONFIG2);
    // Bit (16 + peer_id) == 0 routes `peer_id` over NVLink (1 = PCIe).
    cfg0 &= !(1u32 << (16 + u32::from(peer_id)));
    if peer_id < 4 {
        let shift = u32::from(peer_id) * 8;
        cfg1 = (cfg1 & !(0xffu32 << shift)) | (mask << shift);
    } else {
        let shift = u32::from(peer_id - 4) * 8;
        cfg2 = (cfg2 & !(0xffu32 << shift)) | (mask << shift);
    }
    wr(regs, HSHUB_CONFIG0, cfg0);
    wr(regs, HSHUB_CONFIG1, cfg1);
    wr(regs, HSHUB_CONFIG2, cfg2);
    (
        rd(regs, HSHUB_CONFIG0),
        rd(regs, HSHUB_CONFIG1),
        rd(regs, HSHUB_CONFIG2),
    )
}

/// Sets or clears `USE_NVLINK_PEER[peer_id]` (bit `16 + peer_id`) in
/// `NV_PFB_FBHUB_NUM_ACTIVE_LTCS (0x100800)` and mirrors it to
/// `NV_PFB_HSHUB_NUM_ACTIVE_LTCS (0x1fbc20)` (`_nv045547rm`, `_nv045423rm`).
pub fn set_use_nvlink_peer<R: RegisterIo>(regs: &mut R, peer_id: u8, enable: bool) -> (u32, u32) {
    if peer_id >= 8 {
        return (
            rd(regs, FBHUB_NUM_ACTIVE_LTCS),
            rd(regs, HSHUB_NUM_ACTIVE_LTCS),
        );
    }
    let bit = 1u32 << (16 + u32::from(peer_id));
    let mut fbhub = rd(regs, FBHUB_NUM_ACTIVE_LTCS);
    if enable {
        fbhub |= bit;
    } else {
        fbhub &= !bit;
    }
    wr(regs, FBHUB_NUM_ACTIVE_LTCS, fbhub);
    wr(regs, HSHUB_NUM_ACTIVE_LTCS, fbhub);
    let fbhub2 = rd(regs, FBHUB_NUM_ACTIVE_LTCS2);
    wr(regs, HSHUB_NUM_ACTIVE_LTCS2, fbhub2);
    (
        rd(regs, FBHUB_NUM_ACTIVE_LTCS),
        rd(regs, HSHUB_NUM_ACTIVE_LTCS),
    )
}

/// Clears HSHUB NVLink routing for `peer_id` (`0..7`), restoring PCIe routing for that slot.
pub fn clear_hshub_peer<R: RegisterIo>(regs: &mut R, peer_id: u8) {
    if peer_id >= 8 {
        return;
    }
    let _ = set_use_nvlink_peer(regs, peer_id, false);
    let mut cfg0 = rd(regs, HSHUB_CONFIG0);
    let mut cfg1 = rd(regs, HSHUB_CONFIG1);
    let mut cfg2 = rd(regs, HSHUB_CONFIG2);
    cfg0 |= 1u32 << (16 + u32::from(peer_id));
    if peer_id < 4 {
        let shift = u32::from(peer_id) * 8;
        cfg1 &= !(0xffu32 << shift);
    } else {
        let shift = u32::from(peer_id - 4) * 8;
        cfg2 &= !(0xffu32 << shift);
    }
    wr(regs, HSHUB_CONFIG0, cfg0);
    wr(regs, HSHUB_CONFIG1, cfg1);
    wr(regs, HSHUB_CONFIG2, cfg2);
}

/// GV100 Copy Engine `NV_CE_GRCE_CONFIG(0..1)`, `NV_CE_PCE2LCE_CONFIG(0..8)`,
/// clock-gating prod (`0x104200`/`0x104204`), and per-PCE pipelined mode (`0x104414 + pce*0x80`).
pub const CE_GRCE_CONFIG_0: u32 = 0x0010_4034;
pub const CE_GRCE_CONFIG_1: u32 = 0x0010_4038;
pub const CE_PCE2LCE_CONFIG_BASE: u32 = 0x0010_4040;
pub const CE_GRCE_SHARED: u32 = 0x4000_0000;
pub const CE_LCE_OPT: u32 = 0x0010_4200;
pub const CE_PCE_OPT: u32 = 0x0010_4204;
pub const CE_PCE_PIPELINED_BASE: u32 = 0x0010_4414;
pub const CE_PCE_PIPELINED_STRIDE: u32 = 0x80;

/// GV100 NVLink PCE-to-LCE auto-config derived from `580.178.04` `_nv039739rm` (`DAT_00f8f4a0`
/// entry 13, verified against `b3-bar0.txt` and `GV100_CE_CAPS` `presentMask = 0xff`), plus
/// bonding the otherwise-unassigned 9th physical copy engine (`PCE 8`) onto `LCE 3`:
/// - PCE 0 -> LCE 2 (PCIe Sysmem Read)
/// - PCE 1 + PCE 8 -> LCE 3 (2 PCEs bonded so `cudaMemcpyPeerAsync` on LCE 3 saturates NV2 48.5/97 GB/s!)
/// - PCE 2 + PCE 3 -> LCE 4 (2 PCEs bonded to NVLink P2P LCE 4)
/// - PCE 4 + PCE 5 -> LCE 5 (2 PCEs bonded to NVLink P2P LCE 5)
/// - PCE 6 -> LCE 6, PCE 7 -> LCE 7 (NVLink P2P LCEs)
/// - GRCE 0 shares LCE 4 (`0x4000_0004`), GRCE 1 shares LCE 5 (`0x4000_0005`).
pub const GV100_NVLINK_PCE2LCE: [u32; 9] = [2, 3, 4, 4, 5, 5, 6, 7, 3];
pub const GV100_NVLINK_GRCE: [u32; 2] = [CE_GRCE_SHARED | 4, CE_GRCE_SHARED | 5];

/// `NV_FUSE_OPT_NVLINK_DISABLE` (Volta/GV100): bits `[5:0]` disable NVLink links `0..5`.
/// On PCIe-only SKUs (Tesla V100-PCIE, Titan V, Quadro GV100 without bridge), all 6 links
/// are disabled (`val & 0x3f == 0x3f`).
pub const NV_FUSE_OPT_NVLINK_DISABLE: u32 = 0x0002_1400;
pub const GV100_ALL_NVLINKS_MASK: u32 = 0x3f;

/// Returns `true` when all 6 GV100 NVLink links are fused off (`NV_FUSE_OPT_NVLINK_DISABLE`).
#[inline]
pub fn nvlink_is_fused_off<R: RegisterIo>(regs: &mut R) -> bool {
    let fuse = regs
        .read32(NV_FUSE_OPT_NVLINK_DISABLE)
        .unwrap_or(GV100_ALL_NVLINKS_MASK);
    (fuse & GV100_ALL_NVLINKS_MASK) == GV100_ALL_NVLINKS_MASK
}

/// One topology entry from 580.178.04 `_nv039739rm` (`DAT_00f8f4a0`, stride `0xd4`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gv100PceLceTopoEntry {
    pub sysmem_links: u32,
    pub max_links_per_peer: u32,
    pub num_peers: u32,
    pub symmetric: bool,
    pub pce2lce: [u32; 9],
    pub grce_config: [u32; 2],
    pub expose_ce_mask: u32,
}

/// Exact REA-recovered direct (non-NVSwitch) `DAT_00f8f4a0` entries `0..=13` from
/// 580.178.04 `_nv039739rm` (`0x17aaf0`, `.data + 0x10c20`, stride `0xd4`):
/// - `[0]` PCIe-only (`0` NVLinks): `expose = 0x0f`, dedicated GRCEs `[0, 0]`.
/// - `[1..=4]` Sysmem-NVLink topologies (POWER9 / Witherspoon).
/// - `[5..=8]` Dual-V100 topologies: NV2 (`0x1f`), NV3 (`0x3f`), NV4 (`0x3f`), NV6 (`0x3f`).
/// - `[9..=10]` 3-GPU topologies (NV3 / asymmetric NV4).
/// - `[11..=12]` 4-GPU all-to-all NV2 mesh (`3` peers × `2` links, `expose = 0x7f`):
///   `pce2lce = [2, 3, 4, 4, 5, 5, 6, 6, 0]`, `grce = [0, SHARED | 0]` so ALL 3 peer LCEs
///   (LCE 4, 5, 6) are unshared with 2 PCEs each (saturating 48.2 / 96.4 GB/s NV2!).
/// - `[13]` 8-GPU DGX-1 cube (`4` peers × `2` links, `expose = 0xff`): uses
///   [`GV100_NVLINK_PCE2LCE`] (bonding spare PCE 8 to LCE 3) and `grce = [SHARED | 4, SHARED | 5]`.
pub const GV100_TOPO_PCIE_IDX: usize = 0;
pub const GV100_TOPO_4GPU_NV2_IDX: usize = 11;
pub const GV100_TOPO_DEFAULT_NVLINK_IDX: usize = 13;

pub const GV100_PCE2LCE_TOPOLOGY_TABLE: [Gv100PceLceTopoEntry; 14] = [
    // [0] PCIe-only (0 NVLinks)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 0,
        num_peers: 0,
        symmetric: true,
        pce2lce: [0xf, 2, 3, 0, 1, 0xf, 0xf, 0xf, 0xf],
        grce_config: [0, 0],
        expose_ce_mask: 0x0f,
    },
    // [1] 2 sysmem links, 2 peers x 2 links
    Gv100PceLceTopoEntry {
        sysmem_links: 2,
        max_links_per_peer: 2,
        num_peers: 2,
        symmetric: true,
        pce2lce: [0xf, 2, 2, 3, 3, 4, 4, 5, 5],
        grce_config: [CE_GRCE_SHARED | 2, CE_GRCE_SHARED | 3],
        expose_ce_mask: 0x3f,
    },
    // [2] 3 sysmem links, 1 peer x 3 links
    Gv100PceLceTopoEntry {
        sysmem_links: 3,
        max_links_per_peer: 3,
        num_peers: 1,
        symmetric: true,
        pce2lce: [0xf, 2, 2, 3, 3, 4, 4, 5, 5],
        grce_config: [CE_GRCE_SHARED | 2, CE_GRCE_SHARED | 3],
        expose_ce_mask: 0x3f,
    },
    // [3] 3 sysmem links, 0 peers
    Gv100PceLceTopoEntry {
        sysmem_links: 3,
        max_links_per_peer: 0,
        num_peers: 0,
        symmetric: true,
        pce2lce: [0xf, 1, 1, 2, 2, 3, 3, 0xf, 0xf],
        grce_config: [CE_GRCE_SHARED | 1, 0],
        expose_ce_mask: 0x0f,
    },
    // [4] 2 sysmem links, 0 peers
    Gv100PceLceTopoEntry {
        sysmem_links: 2,
        max_links_per_peer: 0,
        num_peers: 0,
        symmetric: true,
        pce2lce: [0xf, 1, 1, 2, 2, 3, 3, 0xf, 0xf],
        grce_config: [CE_GRCE_SHARED | 1, 0],
        expose_ce_mask: 0x0f,
    },
    // [5] Dual-V100 NV2 (1 peer x 2 links)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 2,
        num_peers: 1,
        symmetric: true,
        pce2lce: [2, 3, 4, 4, 0, 1, 0xf, 0xf, 0xf],
        grce_config: [0, 0],
        expose_ce_mask: 0x1f,
    },
    // [6] Dual-V100 NV3 (1 peer x 3 links)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 3,
        num_peers: 1,
        symmetric: true,
        pce2lce: [2, 3, 4, 4, 4, 5, 5, 0, 1],
        grce_config: [0, 0],
        expose_ce_mask: 0x3f,
    },
    // [7] Dual-V100 NV4 (1 peer x 4 links)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 4,
        num_peers: 1,
        symmetric: true,
        pce2lce: [2, 2, 3, 4, 4, 4, 4, 5, 5],
        grce_config: [CE_GRCE_SHARED | 2, CE_GRCE_SHARED | 3],
        expose_ce_mask: 0x3f,
    },
    // [8] Dual-V100 NV6 (1 peer x 6 links, #165)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 6,
        num_peers: 1,
        symmetric: true,
        pce2lce: [2, 3, 4, 4, 4, 4, 4, 5, 5],
        grce_config: [CE_GRCE_SHARED | 5, CE_GRCE_SHARED | 3],
        expose_ce_mask: 0x3f,
    },
    // [9] 3-GPU NV3 (2 peers x 3 links)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 3,
        num_peers: 2,
        symmetric: true,
        pce2lce: [2, 3, 4, 5, 0, 4, 5, 0, 0xf],
        grce_config: [0, CE_GRCE_SHARED],
        expose_ce_mask: 0x3f,
    },
    // [10] 3-GPU asymmetric NV4 (2 peers, max 4 links)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 4,
        num_peers: 2,
        symmetric: false,
        pce2lce: [2, 3, 4, 4, 4, 4, 5, 5, 0],
        grce_config: [0, CE_GRCE_SHARED],
        expose_ce_mask: 0x3f,
    },
    // [11] 4-GPU all-to-all NV2 mesh (3 peers x 2 links, symmetric)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 2,
        num_peers: 3,
        symmetric: true,
        pce2lce: [2, 3, 4, 4, 5, 5, 6, 6, 0],
        grce_config: [0, CE_GRCE_SHARED],
        expose_ce_mask: 0x7f,
    },
    // [12] 4-GPU asymmetric NV2 (3 peers, max 2 links)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 2,
        num_peers: 3,
        symmetric: false,
        pce2lce: [2, 3, 4, 4, 5, 5, 6, 6, 0],
        grce_config: [0, CE_GRCE_SHARED],
        expose_ce_mask: 0x7f,
    },
    // [13] 8-GPU DGX-1 cube (4 peers, max 2 links, asymmetric)
    Gv100PceLceTopoEntry {
        sysmem_links: 0,
        max_links_per_peer: 2,
        num_peers: 4,
        symmetric: false,
        pce2lce: GV100_NVLINK_PCE2LCE,
        grce_config: GV100_NVLINK_GRCE,
        expose_ce_mask: 0xff,
    },
];

/// Selects the matching `DAT_00f8f4a0` PCE2LCE entry for the discovered NVLink topology
/// (defaulting to entry 0 PCIe-only when `nvlink_fused_off` or no peers/sysmem links).
pub fn select_gv100_pce2lce_topology(
    nvlink_fused_off: bool,
    sysmem_links: u32,
    max_links_per_peer: u32,
    num_peers: u32,
) -> &'static Gv100PceLceTopoEntry {
    if nvlink_fused_off || (sysmem_links == 0 && num_peers == 0) {
        return &GV100_PCE2LCE_TOPOLOGY_TABLE[GV100_TOPO_PCIE_IDX];
    }
    for entry in &GV100_PCE2LCE_TOPOLOGY_TABLE {
        if entry.sysmem_links == sysmem_links
            && entry.max_links_per_peer == max_links_per_peer
            && entry.num_peers == num_peers
        {
            return entry;
        }
    }
    // Partial/intermediate multi-peer NV2 discovery (e.g. 2 peers x 2 links while a 4-GPU
    // mesh is still bringing up its 4th GPU): use 4-GPU NV2 (`[11]`, 2 PCEs per peer LCE).
    if sysmem_links == 0 && max_links_per_peer == 2 && num_peers == 2 {
        return &GV100_PCE2LCE_TOPOLOGY_TABLE[GV100_TOPO_4GPU_NV2_IDX];
    }
    // Multi-peer SXM2 fallback (e.g. 8-GPU cube).
    &GV100_PCE2LCE_TOPOLOGY_TABLE[GV100_TOPO_DEFAULT_NVLINK_IDX]
}

fn write_gv100_ce_map_words<R: RegisterIo>(regs: &mut R, entry: &Gv100PceLceTopoEntry) {
    wr(regs, CE_GRCE_CONFIG_0, 0);
    wr(regs, CE_GRCE_CONFIG_1, 0);
    for (pce, &lce) in entry.pce2lce.iter().enumerate() {
        wr(regs, CE_PCE2LCE_CONFIG_BASE + (pce as u32) * 4, lce);
    }
    wr(regs, CE_GRCE_CONFIG_0, entry.grce_config[0]);
    wr(regs, CE_GRCE_CONFIG_1, entry.grce_config[1]);
}

/// Writes GV100 copy-engine prod and pipelined option registers (`0x104204=0x40`,
/// `0x104200=0xc242`, `0x104414+pce*0x80=0xa`) without touching PCE2LCE/GRCE maps.
fn write_gv100_ce_opt_regs_checked<R: RegisterIo>(regs: &mut R) -> Result<(), nv_rs_abi::NvStatus> {
    regs.write32(CE_PCE_OPT, 0x0000_0040)?;
    regs.write32(CE_LCE_OPT, 0x0000_c242)?;
    for pce in 0u32..9u32 {
        regs.write32(
            CE_PCE_PIPELINED_BASE + pce * CE_PCE_PIPELINED_STRIDE,
            0x0000_000a,
        )?;
    }
    Ok(())
}

/// `NV_PMC_ENABLE` and its GV100 copy-engine bits (CE0..CE8), as used by the runtime
/// PCE2LCE reprogram and fault recovery in `rmapi_engine.rs`.
pub const PMC_ENABLE: u32 = 0x0000_0200;
pub const PMC_ENABLE_ALL_CE: u32 = (1 << 6)
    | (1 << 7)
    | (1 << 9)
    | (1 << 10)
    | (1 << 11)
    | (1 << 21)
    | (1 << 22)
    | (1 << 23)
    | (1 << 24);

/// GV100 `NV_PMC_ENABLE` (`0x200`) reset bit for a single async CE runlist (`6..=12`, LCE2..LCE8),
/// decoded directly from GV100 `NV_PTOP_DEVICE_INFO` (`0x22700`, physical `0000:b3:00.0`).
/// Returns `0` for GR0 (`0`) and any non-CE runlist so single-runlist RC recovery never resets
/// unrelated copy engines.
pub const fn gv100_ce_pmc_enable_bit_for_runlist(runlist: u32) -> u32 {
    match runlist {
        6 => 1 << 21,  // LCE2
        7 => 1 << 22,  // LCE3 (Scrub-CE)
        8 => 1 << 23,  // LCE4
        9 => 1 << 24,  // LCE5
        10 => 1 << 9,  // LCE6
        11 => 1 << 10, // LCE7
        12 => 1 << 11, // LCE8
        _ => 0,
    }
}

/// A register word that was actually read: not all ones (a failed read, see [`rd`]) and not
/// a PRI error word (`0xbadxxxxx`).
fn valid_word(raw: u32) -> bool {
    raw != u32::MAX && (raw >> 20) != 0xbad
}

/// Returns `true` when `NV_CE_PCE2LCE_CONFIG(0..8)` and `NV_CE_GRCE_CONFIG(0..1)` already
/// hold `entry` and none of the register reads return `u32::MAX` or a PRI error (`0xbadxxxxx`).
pub fn gv100_pce2lce_matches<R: RegisterIo>(regs: &mut R, entry: &Gv100PceLceTopoEntry) -> bool {
    let pce_ok = entry.pce2lce.iter().enumerate().all(|(pce, &lce)| {
        let raw = rd(regs, CE_PCE2LCE_CONFIG_BASE + (pce as u32) * 4);
        valid_word(raw) && (raw & 0xf) == (lce & 0xf)
    });
    if !pce_ok {
        return false;
    }
    let grce_mask = CE_GRCE_SHARED | 0xf;
    let g0 = rd(regs, CE_GRCE_CONFIG_0);
    let g1 = rd(regs, CE_GRCE_CONFIG_1);
    valid_word(g0)
        && valid_word(g1)
        && (g0 & grce_mask) == (entry.grce_config[0] & grce_mask)
        && (g1 & grce_mask) == (entry.grce_config[1] & grce_mask)
}

/// Writes `entry`'s PCE2LCE and GRCE words and reads them back, rewriting once if the first
/// readback does not match. Only called with CE0..CE8 held in reset. Returns whether the map
/// reads back as `entry`; on `false` the caller keeps the CEs held.
fn write_and_verify_gv100_ce_map<R: RegisterIo>(
    regs: &mut R,
    entry: &Gv100PceLceTopoEntry,
) -> bool {
    for _ in 0..2 {
        write_gv100_ce_map_words(regs, entry);
        if gv100_pce2lce_matches(regs, entry) {
            return true;
        }
    }
    false
}

/// Programs `entry` like `configure_gv100_ce_pce2lce_for_topology`. When the hardware map
/// differs, it first writes the PCE2LCE and GRCE words with CE0..CE8 held in reset through
/// `NV_PMC_ENABLE`, confirms readback while still in reset, then releases them and runs the
/// normal sequence (which also writes the per-CE prod and pipelined registers, so those land
/// on running engines).
///
/// A PCE that the previous owner left unassigned (`0xf`) does not pick up a new bonding while
/// its CE is running: after stock `nvidia.ko` (which leaves the PCIe map
/// `[f, 2, 3, 0, 1, f, f, f, f]`) PCE 8 never joins LCE 3, the internal CE3 scrubber's first
/// memset never completes, and every later `NV01_MEMORY_LOCAL_USER` alloc fails with
/// `NV_ERR_TIMEOUT` (#134).
pub fn reset_and_configure_gv100_ce_pce2lce<R: RegisterIo, D: FnMut(u32)>(
    regs: &mut R,
    entry: &Gv100PceLceTopoEntry,
    mut delay_us: D,
) -> Result<u32, nv_rs_abi::NvStatus> {
    let pmc = regs.read32(PMC_ENABLE)?;
    if pmc == u32::MAX {
        return Err(crate::rmapi::status::INVALID_STATE);
    }
    let needs_reprogram = !gv100_pce2lce_matches(regs, entry);
    let ce_in_reset = (pmc & PMC_ENABLE_ALL_CE) != PMC_ENABLE_ALL_CE;
    if needs_reprogram {
        regs.write32(PMC_ENABLE, pmc & !PMC_ENABLE_ALL_CE)?;
        let held = regs.read32(PMC_ENABLE)?;
        if held == u32::MAX || (held & PMC_ENABLE_ALL_CE) != 0 {
            return Err(crate::rmapi::status::INVALID_STATE);
        }
        delay_us(20);
        if !write_and_verify_gv100_ce_map(regs, entry) {
            // Keep CE0..CE8 held in reset when map readback verification fails so engines
            // never come out of reset with an unconfirmed PCE-to-LCE mapping.
            return Err(crate::rmapi::status::INVALID_STATE);
        }
    }
    if needs_reprogram || ce_in_reset {
        regs.write32(PMC_ENABLE, pmc | PMC_ENABLE_ALL_CE)?;
        let after = regs.read32(PMC_ENABLE)?;
        if after == u32::MAX || (after & PMC_ENABLE_ALL_CE) != PMC_ENABLE_ALL_CE {
            return Err(crate::rmapi::status::INVALID_STATE);
        }
        delay_us(20);
    }
    // Option/prod registers land on running engines; never rewrite the already-verified
    // PCE2LCE/GRCE map after releasing CE reset.
    write_gv100_ce_opt_regs_checked(regs)?;
    Ok(entry.expose_ce_mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bringup_map_is_the_stock_no_peer_map() {
        // Stock 580.178.04 on a V100-SXM2 with NVLink enabled and MINION booted, no peers:
        // 0x104034/38 = 0, 0x104040.. = f,2,3,0,1,f,f,f,f.
        let entry = &GV100_PCE2LCE_TOPOLOGY_TABLE[GV100_TOPO_PCIE_IDX];
        assert_eq!(entry.pce2lce, [0xf, 2, 3, 0, 1, 0xf, 0xf, 0xf, 0xf]);
        assert_eq!(entry.grce_config, [0, 0]);
        // Training with no peer found keeps it; a peer moves to its topology entry.
        let none = select_gv100_pce2lce_topology(false, 0, 0, 0);
        assert_eq!(
            (none.pce2lce, none.grce_config),
            (entry.pce2lce, entry.grce_config)
        );
        let nv6 = select_gv100_pce2lce_topology(false, 0, 6, 1);
        assert_ne!(nv6.pce2lce, entry.pce2lce);
    }

    #[test]
    fn gv100_pce2lce_topology_table_matches_580_dat_00f8f4a0() {
        // PCIe-only (NVLink fused off) selects entry 0: expose_ce_mask=0x0f, dedicated GRCEs.
        let pcie = select_gv100_pce2lce_topology(true, 0, 0, 0);
        assert_eq!(pcie.expose_ce_mask, 0x0f);
        assert_eq!(pcie.grce_config, [0, 0]);
        assert_eq!(pcie.pce2lce[1], 2);
        assert_eq!(pcie.pce2lce[2], 3);

        // 2 sysmem links, 2 peers x 2 links selects entry 1: expose_ce_mask=0x3f.
        let e1 = select_gv100_pce2lce_topology(false, 2, 2, 2);
        assert_eq!(e1.expose_ce_mask, 0x3f);
        assert_eq!(e1.grce_config, [CE_GRCE_SHARED | 2, CE_GRCE_SHARED | 3]);

        // 4-GPU all-to-all NV2 mesh (3 peers x 2 links) selects stock entry 11:
        // expose_ce_mask=0x7f, LCE 4/5/6 each backed by 2 PCEs, GRCE0 dedicated on PCE 8.
        let mesh4 = select_gv100_pce2lce_topology(false, 0, 2, 3);
        assert_eq!(mesh4.expose_ce_mask, 0x7f);
        assert_eq!(mesh4.pce2lce, [2, 3, 4, 4, 5, 5, 6, 6, 0]);
        assert_eq!(mesh4.grce_config, [0, CE_GRCE_SHARED]);

        // 8-GPU DGX-1 cube (4 peers x 2 links) selects stock entry 13: expose_ce_mask=0xff.
        let sxm8 = select_gv100_pce2lce_topology(false, 0, 2, 4);
        assert_eq!(sxm8.expose_ce_mask, 0xff);

        // Dual-V100 NV2 (1 peer x 2 links) selects stock entry 5: expose_ce_mask=0x1f.
        let nv2_2gpu = select_gv100_pce2lce_topology(false, 0, 2, 1);
        assert_eq!(nv2_2gpu.expose_ce_mask, 0x1f);
        assert_eq!(nv2_2gpu.pce2lce, [2, 3, 4, 4, 0, 1, 0xf, 0xf, 0xf]);

        // Dual-V100 NV6 (1 peer x 6 links, #165) selects stock entry 8: LCE 4 backed by 5 PCEs.
        let nv6 = select_gv100_pce2lce_topology(false, 0, 6, 1);
        assert_eq!(nv6.pce2lce, [2, 3, 4, 4, 4, 4, 4, 5, 5]);
        assert_eq!(nv6.grce_config, [CE_GRCE_SHARED | 5, CE_GRCE_SHARED | 3]);
        assert_eq!(nv6.expose_ce_mask, 0x3f);
    }

    #[test]
    fn reset_and_configure_releases_retained_ce_reset_on_matching_retry() {
        struct MockRegs {
            pmc: u32,
            pce2lce: [u32; 9],
            grce: [u32; 2],
            drop_map_writes: bool,
            drop_pmc_release: bool,
        }
        impl RegisterIo for MockRegs {
            fn read32(&mut self, offset: u32) -> Result<u32, nv_rs_abi::NvStatus> {
                if offset == PMC_ENABLE {
                    Ok(self.pmc)
                } else if offset == CE_GRCE_CONFIG_0 {
                    Ok(self.grce[0])
                } else if offset == CE_GRCE_CONFIG_1 {
                    Ok(self.grce[1])
                } else if (CE_PCE2LCE_CONFIG_BASE..CE_PCE2LCE_CONFIG_BASE + 36).contains(&offset) {
                    Ok(self.pce2lce[((offset - CE_PCE2LCE_CONFIG_BASE) / 4) as usize])
                } else {
                    Ok(0)
                }
            }
            fn write32(&mut self, offset: u32, value: u32) -> Result<(), nv_rs_abi::NvStatus> {
                if offset == PMC_ENABLE {
                    if self.drop_pmc_release && (value & PMC_ENABLE_ALL_CE) == PMC_ENABLE_ALL_CE {
                        return Ok(());
                    }
                    self.pmc = value;
                } else if !self.drop_map_writes {
                    if offset == CE_GRCE_CONFIG_0 {
                        self.grce[0] = value;
                    } else if offset == CE_GRCE_CONFIG_1 {
                        self.grce[1] = value;
                    } else if (CE_PCE2LCE_CONFIG_BASE..CE_PCE2LCE_CONFIG_BASE + 36)
                        .contains(&offset)
                    {
                        self.pce2lce[((offset - CE_PCE2LCE_CONFIG_BASE) / 4) as usize] = value;
                    }
                }
                Ok(())
            }
        }
        let target = select_gv100_pce2lce_topology(false, 0, 2, 3);
        let mut regs = MockRegs {
            pmc: PMC_ENABLE_ALL_CE,
            pce2lce: [0, 1, 2, 3, 4, 5, 6, 7, 8],
            grce: [0, 0],
            drop_map_writes: true,
            drop_pmc_release: false,
        };
        // Attempt 1: map writes dropped -> fails verification and leaves CEs held in reset.
        assert!(reset_and_configure_gv100_ce_pce2lce(&mut regs, target, |_| {}).is_err());
        assert_eq!(regs.pmc & PMC_ENABLE_ALL_CE, 0);

        // Suppose the map now matches while CEs remain held in reset: a retry must release
        // CE reset and confirm PMC_ENABLE readback before returning Ok.
        regs.drop_map_writes = false;
        regs.pce2lce = target.pce2lce;
        regs.grce = target.grce_config;

        // If PMC_ENABLE release fails to stick, the retry must report Err.
        regs.drop_pmc_release = true;
        assert!(reset_and_configure_gv100_ce_pce2lce(&mut regs, target, |_| {}).is_err());
        assert_eq!(regs.pmc & PMC_ENABLE_ALL_CE, 0);

        // Once PMC_ENABLE release sticks, the retry releases CE reset and succeeds.
        regs.drop_pmc_release = false;
        assert_eq!(
            reset_and_configure_gv100_ce_pce2lce(&mut regs, target, |_| {}),
            Ok(target.expose_ce_mask)
        );
        assert_eq!(regs.pmc & PMC_ENABLE_ALL_CE, PMC_ENABLE_ALL_CE);
    }
}
