//! TU102 (Turing) chip identity and HAL profile for NVIDIA 580.178.04.
//!
//! Bit-exact decoding of `PMC_BOOT_0` (`0x0`) and `PMC_BOOT_42` (`0xa00`) follows
//! `_nv030823rm` (`nv-kernel.o_binary` 580.178.04). Class IDs follow `_nv041172rm`,
//! and GSP-RM firmware defaults follow `_nv031458rm` (`hardware::firmware_capability`).
use crate::hardware;

/// Decoded `PMC_BOOT_0` + `PMC_BOOT_42` fields matching `_nv030823rm` (`GPU+0xd00..0xd34`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootId {
    /// `GPU+0xd00` / `GPU+0xd28`: `(boot42 >> 20) & 0x3f0` (e.g. `0x160` for TU102).
    pub architecture: u32,
    /// `GPU+0xd04` / `GPU+0xd24`: `(boot42 >> 20) & 0xf` (e.g. `0x2` for TU102).
    pub implementation: u32,
    /// `GPU+0xd0c`: `(boot42 >> 20) & 0x3ff`.
    pub chip_id: u32,
    /// `GPU+0xd2c`: `(boot42 >> 16) & 0xf` (major revision).
    pub major_rev: u32,
    /// `GPU+0xd30`: `(boot42 >> 12) & 0xf` (minor revision).
    pub minor_rev: u32,
    /// `GPU+0xd34`: `(boot42 >> 8) & 0xf` (minor extended revision).
    pub minor_ext_rev: u32,
    /// `GPU+0xd14`: legacy `PMC_BOOT_0` architecture (`((boot0 >> 3 & 0x20) | (boot0 >> 24 & 0x1f)) << 4`).
    pub boot0_arch: u32,
    /// `GPU+0xd10`: legacy `PMC_BOOT_0` implementation (`(boot0 >> 20) & 0xf`).
    pub boot0_impl: u32,
    /// `GPU+0xd18`: legacy `PMC_BOOT_0` major revision (`(boot0 >> 4) & 0xf`).
    pub boot0_major: u32,
    /// `GPU+0xd1c`: legacy `PMC_BOOT_0` minor revision (`boot0 & 0xf`).
    pub boot0_minor: u32,
}

impl BootId {
    /// Exact `_nv030823rm` decode of `(PMC_BOOT_0, PMC_BOOT_42)`.
    pub const fn decode(boot0: u32, boot42: u32) -> Self {
        let arch_impl_42 = boot42 >> 20;
        Self {
            architecture: arch_impl_42 & 0x3f0,
            implementation: arch_impl_42 & 0xf,
            chip_id: arch_impl_42 & 0x3ff,
            major_rev: (boot42 >> 16) & 0xf,
            minor_rev: (boot42 >> 12) & 0xf,
            minor_ext_rev: (boot42 >> 8) & 0xf,
            boot0_arch: (((boot0 >> 3) & 0x20) | ((boot0 >> 24) & 0x1f)) << 4,
            boot0_impl: (boot0 >> 20) & 0xf,
            boot0_major: (boot0 >> 4) & 0xf,
            boot0_minor: boot0 & 0xf,
        }
    }

    /// Alias of [`Self::decode`] matching `(PMC_BOOT_0, PMC_BOOT_42)` register inputs.
    pub const fn from_pmc_boot(pmc_boot_0: u32, pmc_boot_42: u32) -> Self {
        Self::decode(pmc_boot_0, pmc_boot_42)
    }

    /// 6-bit `PMC_BOOT_42` architecture number (`(boot42 >> 24) & 0x3f`, e.g. `0x16` for Turing).
    pub const fn boot42_arch(&self) -> u32 {
        self.architecture >> 4
    }

    /// Resolves the [`ArchFamily`] directly from this decoded `BootId`.
    pub const fn arch_family(&self) -> Option<ArchFamily> {
        ArchFamily::from_boot42_arch(self.boot42_arch())
    }

    /// Resolves the static [`ChipProfile`] for this decoded `BootId`.
    pub fn profile(&self) -> Option<ChipProfile> {
        profile_for(self.boot42_arch(), self.implementation)
    }
}

/// GPU architecture families supported by `nvdriver`: Turing only (TU102 / Quadro RTX 8000).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchFamily {
    /// TU100 (`NV_PMC_BOOT_42_ARCHITECTURE_TU100 = 0x16`).
    Turing,
}

impl ArchFamily {
    /// Maps the 6-bit `PMC_BOOT_42` architecture field to its family; every other
    /// architecture is unsupported.
    pub const fn from_boot42_arch(arch: u32) -> Option<Self> {
        match arch {
            0x16 => Some(Self::Turing),
            _ => None,
        }
    }

    /// Maps the 9-bit legacy `PMC_BOOT_0` architecture field to its family (the
    /// `PMC_BOOT_42` value scaled by 16).
    pub const fn from_boot0_arch(arch: u32) -> Option<Self> {
        match arch {
            0x160..=0x16f => Some(Self::Turing),
            _ => None,
        }
    }

    /// GMMU page-table format version for this architecture family.
    pub const fn mmu_format(self) -> MmuFormat {
        MmuFormat::Ver2
    }
}

/// Single-MSI interrupt rearm, GSP Falcon retrigger, and NVDisplay v05_01+/v05_02+ interrupt
/// policy for `ga10x_events`.
///
/// Valid all-zero (`GspSingleMsiPolicy::ZERO`), matching the all-zero initialization invariant
/// of kernel `Events` storage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GspSingleMsiPolicy {
    /// Write `NV_PCFG + NV_XVE_CYA_2` (`0x0008_8704 = 0`) to rearm single-MSI
    /// (`ogkm-580.178.04` `kernel_bif_gm107.c:136-151`, `unix_intr.c:586-596`).
    pub rearm_msi: bool,
    /// Write `NV_PGSP + NV_PFALCON_FALCON_INTR_RETRIGGER(0)` (`0x11_03e8 = 1`) after
    /// clearing GSP `SWGEN0`/`HALT` (`ogkm-580.178.04` `g_kernel_falcon_nvoc.c:645-649`).
    pub gsp_retrigger: bool,
    /// Write `NV_PDISP_FE_INTR_RETRIGGER(1)` (`0x0061_1F34 = 1`) after servicing
    /// `DISP_LOW` (`ogkm-620.85.02` `kern_disp_0501.c:420-431`, `kern_disp.c:1309, 1882`).
    pub disp_retrigger: bool,
    /// Use `NV_PDISP_FE_RM_INTR_EN1_HEAD_TIMING(head)` (`0x0061_1EF0 + 4*head`) instead of
    /// `0x0061_1D80 + 4*head` (`ogkm-620.85.02` `kernel_head_0502.c:41-59`).
    pub disp_vblank_en1: bool,
}

impl GspSingleMsiPolicy {
    /// Const all-zero policy matching `Default::default()` for static `Events` initialization.
    pub const ZERO: Self = Self {
        rearm_msi: false,
        gsp_retrigger: false,
        disp_retrigger: false,
        disp_vblank_en1: false,
    };

    /// Resolves the policy from an optional [`ArchFamily`]. Unknown families default to all
    /// flags `false`.
    ///
    /// Turing (`TU102`) rearms single-MSI through the config-space mirror
    /// (`ogkm-580.178.04` `g_kernel_bif_nvoc.c:261-271`, `PDB_PROP_KBIF_USE_CONFIG_SPACE_TO_REARM_MSI`
    /// `NV_TRUE` on `TU102..AD107`), has no GSP `INTR_RETRIGGER` (`g_kernel_falcon_nvoc.c:645-649`,
    /// `kflcnIntrRetrigger_b3696a` no-op on `TU102..TU117`), and uses the `v04_00` display
    /// interrupt registers (`g_kern_disp_nvoc.c:621-633`, `g_kernel_head_nvoc.c:174-225`).
    pub const fn for_arch(arch: Option<ArchFamily>) -> Self {
        match arch {
            Some(ArchFamily::Turing) => Self {
                rearm_msi: true,
                ..Self::ZERO
            },
            None => Self::ZERO,
        }
    }

    /// Resolves the policy directly from a decoded [`BootId`].
    pub const fn for_boot_id(boot_id: &BootId) -> Self {
        Self::for_arch(boot_id.arch_family())
    }
    /// Constrains `rearm_msi` to single-MSI mode (`nv_rs_irq_mode(irq) == MSI`), matching
    /// `ogkm-580.178.04` `kernel_bif.c:502-527` (`kbifCheckAndRearmMSI` only rearms XVE
    /// `NV_XVE_CYA_2` when single-MSI is active, never on MSI-X such as GA100 or INTx).
    /// `gsp_retrigger`, `disp_retrigger`, and `disp_vblank_en1` are hardware IP register
    /// policies and remain gated only by architecture.
    pub const fn with_single_msi(self, single_msi: bool) -> Self {
        Self {
            rearm_msi: self.rearm_msi && single_msi,
            gsp_retrigger: self.gsp_retrigger,
            disp_retrigger: self.disp_retrigger,
            disp_vblank_en1: self.disp_vblank_en1,
        }
    }

    /// Whether the single-MSI top-half ISR must write `NV_PCFG + NV_XVE_CYA_2 = 0` before
    /// returning, including on the `got == 0` early-return path
    /// (`ogkm-580.178.04` `unix_intr.c:586-596`, `kernel_bif.c:502-527`).
    pub const fn should_rearm_msi_on_isr_exit(self, _got: u32) -> bool {
        self.rearm_msi
    }

    /// Whether unmasking single-MSI interrupts must write `NV_PCFG + NV_XVE_CYA_2 = 0` after
    /// `TOP_EN_SET` to clear any pre-existing XVE MSI latch from boot or firmware.
    pub const fn should_rearm_msi_on_unmask(self) -> bool {
        self.rearm_msi
    }

    /// Whether acknowledging GSP Falcon `SWGEN0`/`HALT` bits (`ack != 0`) must also pulse
    /// `NV_PGSP + NV_PFALCON_FALCON_INTR_RETRIGGER(0)` (`0x11_03e8 = 1`).
    pub const fn should_retrigger_gsp(self, ack: u32) -> bool {
        ack != 0 && self.gsp_retrigger
    }

    /// Whether servicing `DISP_LOW` must pulse `NV_PDISP_FE_INTR_RETRIGGER(1)`
    /// (`0x0061_1F34 = 1`) so Blackwell `v05_01+` display hardware re-arms low-latency edges.
    pub const fn should_retrigger_disp(self) -> bool {
        self.disp_retrigger
    }

    /// Returns the per-head VBLANK `LAST_DATA` interrupt enable register address for `head`:
    /// `0x0061_1EF0 + 4*head` (`NV_PDISP_FE_RM_INTR_EN1_HEAD_TIMING`) on Blackwell `v05_02+`,
    /// or `0x0061_1D80 + 4*head` (`NV_PDISP_FE_RM_INTR_EN_HEAD_TIMING`) on `v04_00..v05_01`.
    pub const fn vblank_intr_en_reg(self, head: u32) -> u32 {
        let base = if self.disp_vblank_en1 {
            PDISP_HEAD_TIMING_EN1_BASE
        } else {
            PDISP_HEAD_TIMING_EN_BASE
        };
        base + 4 * head
    }
}

/// Top-half interrupt register offsets shared by `ga10x_events` and its host tests.
pub const GA10X_INTR_LEAF0: u32 = 0xb8_1000;
pub const GA10X_INTR_TOP0: u32 = 0xb8_1600;
pub const GA10X_INTR_TOP_EN_SET: u32 = 0xb8_1608;
pub const GA10X_INTR_TOP_EN_CLEAR: u32 = 0xb8_1610;
pub const GA10X_MSI_REARM: u32 = 0x0008_8704;
/// `NV_PDISP_FE_RM_INTR_EN_HEAD_TIMING(0)` (`v04_00..v05_01`, `kernel_head_0400.c:65`).
pub const PDISP_HEAD_TIMING_EN_BASE: u32 = 0x0061_1d80;
/// `NV_PDISP_FE_RM_INTR_EN1_HEAD_TIMING(0)` (`v05_02+`, `kernel_head_0502.c:48`).
pub const PDISP_HEAD_TIMING_EN1_BASE: u32 = 0x0061_1ef0;
/// `NV_PDISP_FE_INTR_RETRIGGER(DISP_INTERRUPT_VECTOR_LOW_LATENCY)` (`0x0061_1F30 + 4*1`,
/// `v05_01/dev_disp.h:35`, `g_kern_disp_nvoc.h:81`, `kern_disp_0501.c:430`).
pub const PDISP_FE_INTR_RETRIGGER_LOW: u32 = 0x0061_1f34;

/// Top-half ISR return codes matching `kernel-open/nvidia/irq_adapter.c` (`NONE=0, HANDLED=1, WAKE_THREAD=2`).
pub const GA10X_IRQ_NONE: u32 = 0;
pub const GA10X_IRQ_HANDLED: u32 = 1;
pub const GA10X_IRQ_WAKE_THREAD: u32 = 2;

/// Leaf-0 (`INTR_LEAF(0)`, vectors `0..32`) vector masks precomputed at IRQ setup.
/// Valid all-zero (`nonstall_bits = 0, other_bits = 0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Leaf0Masks {
    /// Pure non-stall engine vectors in `INTR_LEAF(0)` (`slot != slot_gsp && slot != slot_disp`).
    pub nonstall_bits: u32,
    /// Non-engine vectors in `INTR_LEAF(0)` (`slot == slot_gsp || slot == slot_disp`).
    pub other_bits: u32,
}

impl Leaf0Masks {
    /// Classifies all vectors in `vecs` residing in leaf 0 (`vec < 32`).
    pub fn from_vecs(vecs: &[u32], slot_gsp: usize, slot_disp: usize) -> Self {
        let mut out = Self::default();
        for (slot, &v) in vecs.iter().enumerate() {
            if v < 32 {
                let bit = 1u32 << v;
                if slot == slot_gsp || slot == slot_disp {
                    out.other_bits |= bit;
                } else {
                    out.nonstall_bits |= bit;
                }
            }
        }
        out
    }

    /// Combined mask of every configured vector in leaf 0.
    #[inline]
    pub const fn any_bits(self) -> u32 {
        self.nonstall_bits | self.other_bits
    }
}

/// Decodes a leaf-0 read `v0` into `(clear_bits, engine_slots, non_engine_slots)`.
#[inline]
pub fn decode_leaf0_hits(
    v0: u32,
    vecs: &[u32],
    slot_gsp: usize,
    slot_disp: usize,
) -> (u32, u32, u32) {
    if v0 == u32::MAX {
        return (0, 0, 0);
    }
    let mut clear = 0u32;
    let mut engine = 0u32;
    let mut non_engine = 0u32;
    for (slot, &v) in vecs.iter().enumerate() {
        if v < 32 {
            let bit = 1u32 << v;
            if v0 & bit != 0 {
                clear |= bit;
                if slot == slot_gsp || slot == slot_disp {
                    non_engine |= 1u32 << slot;
                } else {
                    engine |= 1u32 << slot;
                }
            }
        }
    }
    (clear, engine, non_engine)
}

/// Hardware/OS callback surface for [`execute_ga10x_top`], monomorphized in `ga10x_events`
/// (zero indirect calls) and mocked in unit tests.
pub trait Ga10xTopBus {
    fn rd32(&mut self, addr: u32) -> u32;
    fn wr32(&mut self, addr: u32, val: u32);
    fn record_seen(&mut self, slot: usize);
    fn fast_post_nonstall(&mut self, engine_slots: u32) -> u32;
    fn queue_pending(&mut self, rm_slots: u32);
    fn service_fault(&mut self) -> u32;
    fn ack_gsp(&mut self);
    /// Returns `(wake_thread, disp_rm_events)`.
    fn ack_disp(&mut self) -> (bool, bool);
}

/// Configuration snapshot passed to [`execute_ga10x_top`].
#[derive(Clone, Copy)]
pub struct Ga10xTopConfig<'a> {
    pub vecs: &'a [u32],
    pub leaves: &'a [u32],
    pub top_mask: u32,
    pub leaf0: Leaf0Masks,
    pub msi_policy: GspSingleMsiPolicy,
    pub fault_attached: bool,
    pub fault_top_bit: u32,
    pub slot_gsp: usize,
    pub slot_disp: usize,
}

#[inline(always)]
fn record_slot_mask<B: Ga10xTopBus>(bus: &mut B, mut mask: u32) {
    while mask != 0 {
        let slot = mask.trailing_zeros() as usize;
        bus.record_seen(slot);
        mask &= mask - 1;
    }
}

#[inline(always)]
fn collect_top_leaves<B: Ga10xTopBus>(
    bus: &mut B,
    cfg: &Ga10xTopConfig<'_>,
    force_top_read: bool,
) -> (u32, bool) {
    let top_val = if force_top_read || cfg.leaves.len() > 1 || cfg.fault_attached {
        let v = bus.rd32(GA10X_INTR_TOP0);
        if v == 0 {
            return (0, false);
        }
        if v == u32::MAX {
            return (0, cfg.fault_attached);
        }
        Some(v)
    } else {
        None
    };
    let check_fault = cfg.fault_attached && top_val.is_some_and(|tv| (tv & cfg.fault_top_bit) != 0);
    let mut got = 0u32;
    for &leaf in cfg.leaves {
        if let Some(tv) = top_val
            && leaf < 64
            && (tv & (1 << (leaf / 2))) == 0
        {
            continue;
        }
        let leaf_addr = GA10X_INTR_LEAF0 + 4 * leaf;
        let v = bus.rd32(leaf_addr);
        if v == 0 || v == u32::MAX {
            continue;
        }
        let mut clear = 0u32;
        for (slot, &vec) in cfg.vecs.iter().enumerate() {
            if vec != u32::MAX && vec / 32 == leaf && v & (1 << (vec % 32)) != 0 {
                clear |= 1 << (vec % 32);
                got |= 1 << slot;
                bus.record_seen(slot);
            }
        }
        if clear != 0 {
            bus.wr32(leaf_addr, clear);
        }
    }
    (got, check_fault)
}

/// Top-half ISR core with leaf-0-first fast-path: checks and clears `INTR_LEAF(0)` and calls
/// `fast_post_nonstall` *before* reading `INTR_TOP(0)`, then services remaining leaves, faults,
/// `TOP_EN_CLEAR`/`TOP_EN_SET`, and single-MSI rearm.
#[inline(always)]
pub fn execute_ga10x_top<B: Ga10xTopBus>(bus: &mut B, cfg: &Ga10xTopConfig<'_>) -> u32 {
    let non_engine_mask = (1u32 << cfg.slot_gsp) | (1u32 << cfg.slot_disp);
    let mut got0 = 0u32;
    let mut rem0 = 0u32;
    let mut did_leaf0 = false;
    if cfg.leaf0.nonstall_bits != 0 {
        did_leaf0 = true;
        let v0 = bus.rd32(GA10X_INTR_LEAF0);
        if v0 != u32::MAX && (v0 & cfg.leaf0.any_bits()) != 0 {
            let (clear0, engine0, non_engine0) =
                decode_leaf0_hits(v0, cfg.vecs, cfg.slot_gsp, cfg.slot_disp);
            if clear0 != 0 {
                bus.wr32(GA10X_INTR_LEAF0, clear0);
            }
            if engine0 != 0 {
                record_slot_mask(bus, engine0);
                rem0 = bus.fast_post_nonstall(engine0);
                if rem0 != 0 {
                    bus.queue_pending(rem0);
                }
            }
            if non_engine0 != 0 {
                record_slot_mask(bus, non_engine0);
            }
            got0 = engine0 | non_engine0;
        }
    }

    let (got_rest, check_fault) = collect_top_leaves(bus, cfg, did_leaf0);
    let got = got0 | got_rest;
    let fault_rc = if check_fault {
        bus.service_fault()
    } else {
        GA10X_IRQ_NONE
    };
    if got == 0 {
        if cfg.msi_policy.should_rearm_msi_on_isr_exit(got) {
            bus.wr32(GA10X_MSI_REARM, 0);
        }
        return fault_rc;
    }

    if got & (1 << cfg.slot_gsp) != 0 {
        bus.ack_gsp();
    }
    let (vblank_wake, disp_rm_events) = if got & (1 << cfg.slot_disp) != 0 {
        bus.ack_disp()
    } else {
        (false, false)
    };
    let engine_rest = got_rest & !non_engine_mask;
    let rem_engine = if engine_rest != 0 {
        bus.fast_post_nonstall(engine_rest)
    } else {
        0
    };
    let rm_slots = (got & (1 << cfg.slot_gsp))
        | rem_engine
        | if disp_rm_events {
            1 << cfg.slot_disp
        } else {
            0
        };
    if rm_slots != 0 {
        bus.queue_pending(rm_slots);
    }
    // Match stock `kbifCheckAndRearmMSI_IMPL` (`kernel_bif.c:890-903`): single-MSI GPUs with
    // `PDB_PROP_KBIF_USE_CONFIG_SPACE_TO_REARM_MSI` (Maxwell..Ada) rearm via `kbifRearmMSI`
    // (`NV_XVE_CYA_2 = 0`) ONLY; Hopper/Blackwell and MSI-X/INTx retrigger via `TOP_EN_CLEAR/SET`.
    if cfg.msi_policy.should_rearm_msi_on_isr_exit(got) {
        bus.wr32(GA10X_MSI_REARM, 0);
    } else {
        bus.wr32(GA10X_INTR_TOP_EN_CLEAR, cfg.top_mask);
        bus.wr32(GA10X_INTR_TOP_EN_SET, cfg.top_mask);
    }
    if rem0 != 0 || rm_slots != 0 || vblank_wake || fault_rc == GA10X_IRQ_WAKE_THREAD {
        GA10X_IRQ_WAKE_THREAD
    } else {
        GA10X_IRQ_HANDLED
    }
}

/// GPU MMU page-table format version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MmuFormat {
    /// Kepler / Maxwell (2-level PDE/PTE, 8-byte entries, 40-bit VA).
    Ver1,
    /// Pascal / Volta / Turing / Ampere / Ada (5-level 49-bit VA).
    Ver2,
    /// Hopper / Blackwell (5-level 57-bit VA, 512 MiB pages).
    Ver3,
}

/// Static HAL profile for a discrete GPU chip in NVIDIA 580.178.04.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChipProfile {
    pub family: ArchFamily,
    pub boot42_arch: u8,
    pub boot42_impl: u8,
    pub mmu_format: MmuFormat,
    /// Primary Compute class ID (verified against `_nv041172rm`).
    pub compute_class: u16,
    /// Primary 3D class ID (verified against `_nv041172rm`).
    pub three_d_class: u16,
    /// Primary GPFIFO channel class ID (verified against `_nv000100rm`).
    pub channel_class: u16,
    /// Primary DMA Copy Engine class ID (verified against `_nv039713rm`).
    pub copy_engine_class: u16,
    /// Primary Usermode doorbell class ID (verified against `_nv046795rm` / `.rodata` class tables).
    pub usermode_class: Option<u16>,
    /// Shipped 580.178.04 GSP-RM ELF firmware filename (`gsp_tu10x.bin`), when supported.
    pub gsp_firmware: Option<&'static str>,
    /// GSP-RM capability from `_nv031458rm` (`hardware::firmware_capability`).
    pub gsp_supported: bool,
    pub gsp_default: bool,
}

/// Named primary class metadata, shared by HAL profiles and RM class translation.
/// These class IDs describe interfaces, not proof of engine presence or compatibility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrimaryClasses {
    pub compute: u16,
    pub graphics: u16,
    pub channel: u16,
    pub copy: u16,
}

/// Selects the primary class metadata of an architecture family: Turing `TURING_COMPUTE_A`
/// (`0xc5c0`), `TURING_A` (`0xc597`), `TURING_CHANNEL_GPFIFO_A` (`0xc46f`) and
/// `TURING_DMA_COPY_A` (`0xc5b5`).
pub const fn primary_classes(family: ArchFamily, _boot42_impl: u32) -> PrimaryClasses {
    match family {
        ArchFamily::Turing => PrimaryClasses {
            compute: 0xc5c0,
            graphics: 0xc597,
            channel: 0xc46f,
            copy: 0xc5b5,
        },
    }
}

/// The TU102 `PMC_BOOT_42` implementation (`chip_id = 0x162`).
pub const TU102_IMPLEMENTATION: u32 = 0x2;

/// Resolves the static HAL profile for TU102 (`boot42_arch = 0x16`, `boot42_impl = 2`); every
/// other chip has no profile.
pub fn profile_for(boot42_arch: u32, boot42_impl: u32) -> Option<ChipProfile> {
    let family = ArchFamily::from_boot42_arch(boot42_arch)?;
    if boot42_impl != TU102_IMPLEMENTATION {
        return None;
    }
    let classes = primary_classes(family, boot42_impl);
    let boot42 = ((boot42_arch & 0x3f) << 24) | ((boot42_impl & 0xf) << 20);
    let cap = hardware::firmware_capability(boot42, false, false);
    Some(ChipProfile {
        family,
        boot42_arch: boot42_arch as u8,
        boot42_impl: boot42_impl as u8,
        mmu_format: family.mmu_format(),
        compute_class: classes.compute,
        three_d_class: classes.graphics,
        channel_class: classes.channel,
        copy_engine_class: classes.copy,
        usermode_class: Some(0xc461),
        gsp_firmware: cap.supported.then_some("gsp_tu10x.bin"),
        gsp_supported: cap.supported,
        gsp_default: cap.default_enabled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gv100_boot_decode_matches_nv030823rm() {
        let id = BootId::decode(0x1400_00a1, 0x1401_0000);
        assert_eq!(id.architecture, 0x140);
        assert_eq!(id.implementation, 0x0);
        assert_eq!(id.chip_id, 0x140);
        assert_eq!(id.major_rev, 0x1);
        assert_eq!(id.boot0_arch, 0x140);
        assert_eq!(id.boot0_major, 0xa);
        assert_eq!(id.boot0_minor, 0x1);
        assert_eq!(id.boot42_arch(), 0x14);
    }

    #[test]
    fn only_tu102_has_a_verified_profile_and_classes() {
        let prof = profile_for(0x16, TU102_IMPLEMENTATION).expect("TU102 profile");
        assert_eq!(prof.family, ArchFamily::Turing);
        assert_eq!(prof.mmu_format, MmuFormat::Ver2);
        assert_eq!(
            (
                prof.compute_class,
                prof.three_d_class,
                prof.channel_class,
                prof.copy_engine_class
            ),
            (0xc5c0, 0xc597, 0xc46f, 0xc5b5)
        );
        assert_eq!(prof.usermode_class, Some(0xc461));
        // Cross-check GSP capability against `_nv031458rm`.
        let cap = hardware::firmware_capability(0x1620_0000, false, false);
        assert_eq!(prof.gsp_supported, cap.supported);
        assert_eq!(prof.gsp_default, cap.default_enabled);
        assert_eq!(prof.gsp_firmware, Some("gsp_tu10x.bin"));
        // Other Turing implementations and every other architecture are unsupported.
        assert_eq!(profile_for(0x16, 0x4), None);
        for arch in [0x11, 0x13, 0x14, 0x17, 0x19, 0x1b] {
            assert_eq!(ArchFamily::from_boot42_arch(arch), None);
            assert_eq!(profile_for(arch, 0x2), None);
        }
        assert_eq!(
            BootId::decode(0x1620_00a1, 0x1620_00a1).arch_family(),
            Some(ArchFamily::Turing)
        );
        assert_eq!(ArchFamily::from_boot0_arch(0x140), None);
        assert_eq!(ArchFamily::from_boot0_arch(0x162), Some(ArchFamily::Turing));
    }

    #[test]
    fn gsp_single_msi_policy_covers_unmask_spurious_and_no_gsp_retrigger() {
        // Safe all-zero / unknown-chip default.
        let unknown = GspSingleMsiPolicy::for_boot_id(&BootId::decode(0, 0));
        assert_eq!(unknown, GspSingleMsiPolicy::default());
        assert!(!unknown.should_rearm_msi_on_unmask());
        assert!(!unknown.should_rearm_msi_on_isr_exit(0));
        assert!(!unknown.should_rearm_msi_on_isr_exit(1));
        assert!(!unknown.should_retrigger_gsp(0x40));

        // Turing (TU102): must rearm single-MSI on unmask, normal exit, AND `got == 0`,
        // and must NEVER write unmapped GA100+ `GSP_INTR_RETRIGGER`.
        let tu106 = GspSingleMsiPolicy::for_boot_id(&BootId::decode(0x1620_00a1, 0x1620_00a1));
        assert!(!tu106.should_retrigger_disp());
        assert_eq!(tu106.vblank_intr_en_reg(3), 0x0061_1d8c);
        assert!(tu106.rearm_msi);
        assert!(!tu106.gsp_retrigger);
        assert!(tu106.should_rearm_msi_on_unmask());
        assert!(tu106.should_rearm_msi_on_isr_exit(0));
        assert!(tu106.should_rearm_msi_on_isr_exit(1 << 0));
        assert!(tu106.should_rearm_msi_on_isr_exit(1 << 11));
        assert!(!tu106.should_retrigger_gsp(0));
        assert!(!tu106.should_retrigger_gsp(0x40));
        assert!(!tu106.should_retrigger_gsp(0x50));

        let tu106_intx = tu106.with_single_msi(false);
        assert!(!tu106_intx.rearm_msi);
        assert!(!tu106_intx.gsp_retrigger);
        assert_eq!(tu106.with_single_msi(true), tu106);
    }

    mod leaf0_tests {
        extern crate std;
        use super::*;

        #[derive(Clone, Debug, PartialEq, Eq)]
        enum BusEvent {
            Rd(u32),
            Wr(u32, u32),
            Seen(usize),
            FastPost(u32),
            Pending(u32),
            ServiceFault,
            AckGsp,
            AckDisp,
        }

        struct MockTopBus {
            reads: std::collections::VecDeque<(u32, u32)>,
            events: std::vec::Vec<BusEvent>,
            fault_rc: u32,
            fast_rem: u32,
            disp_ret: (bool, bool),
        }

        impl MockTopBus {
            fn new(reads: &[(u32, u32)]) -> Self {
                Self {
                    reads: reads.iter().copied().collect(),
                    events: std::vec::Vec::new(),
                    fault_rc: GA10X_IRQ_NONE,
                    fast_rem: 0,
                    disp_ret: (false, false),
                }
            }
        }

        impl Ga10xTopBus for MockTopBus {
            fn rd32(&mut self, addr: u32) -> u32 {
                self.events.push(BusEvent::Rd(addr));
                match self.reads.front().copied() {
                    Some((expected, val)) if expected == addr => {
                        self.reads.pop_front();
                        val
                    }
                    _ => 0,
                }
            }
            fn wr32(&mut self, addr: u32, val: u32) {
                self.events.push(BusEvent::Wr(addr, val));
            }
            fn record_seen(&mut self, slot: usize) {
                self.events.push(BusEvent::Seen(slot));
            }
            fn fast_post_nonstall(&mut self, engine_slots: u32) -> u32 {
                self.events.push(BusEvent::FastPost(engine_slots));
                engine_slots & self.fast_rem
            }
            fn queue_pending(&mut self, rm_slots: u32) {
                self.events.push(BusEvent::Pending(rm_slots));
            }
            fn service_fault(&mut self) -> u32 {
                self.events.push(BusEvent::ServiceFault);
                self.fault_rc
            }
            fn ack_gsp(&mut self) {
                self.events.push(BusEvent::AckGsp);
            }
            fn ack_disp(&mut self) -> (bool, bool) {
                self.events.push(BusEvent::AckDisp);
                self.disp_ret
            }
        }

        fn ad102_vecs() -> [u32; 29] {
            let mut vecs = [u32::MAX; 29];
            vecs[0] = 0; // GR0 nonstall in leaf 0
            vecs[3] = 7; // CE2 nonstall in leaf 0
            vecs[4] = 8; // CE3 nonstall in leaf 0
            vecs[11] = 0x9b; // SLOT_GSP in leaf 4
            vecs[12] = 0x9a; // SLOT_DISP in leaf 4
            vecs
        }

        #[test]
        fn leaf0_fast_path_posts_before_intr_top_and_handles_mixed_and_spurious() {
            let vecs = ad102_vecs();
            let leaf0 = Leaf0Masks::from_vecs(&vecs, 11, 12);
            assert_eq!(leaf0.nonstall_bits, (1 << 0) | (1 << 7) | (1 << 8));
            assert_eq!(leaf0.other_bits, 0);

            let ada_msi =
                GspSingleMsiPolicy::for_boot_id(&BootId::decode(0x1620_00a1, 0x1620_00a1));
            let leaves = [0u32, 4u32];
            let cfg = Ga10xTopConfig {
                vecs: &vecs,
                leaves: &leaves,
                top_mask: 0x5,
                leaf0,
                msi_policy: ada_msi,
                fault_attached: true,
                fault_top_bit: 1 << 1, // leaf 2 fault subtree
                slot_gsp: 11,
                slot_disp: 12,
            };

            // 1. Pure leaf-0 non-stall compute IRQ: fast_post_nonstall fires BEFORE reading INTR_TOP(0),
            //    and INTR_TOP(0)==0 skips re-reading leaf 0; AD102 single-MSI rearms via MSI_REARM
            //    only (no redundant TOP_EN_CLEAR/SET, matching stock `kernel_bif.c:890-898`).
            let mut bus = MockTopBus::new(&[(GA10X_INTR_LEAF0, 1 << 0), (GA10X_INTR_TOP0, 0)]);
            assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_HANDLED);
            assert!(bus.reads.is_empty());
            assert_eq!(
                bus.events,
                std::vec![
                    BusEvent::Rd(GA10X_INTR_LEAF0),
                    BusEvent::Wr(GA10X_INTR_LEAF0, 1 << 0),
                    BusEvent::Seen(0),
                    BusEvent::FastPost(1 << 0),
                    BusEvent::Rd(GA10X_INTR_TOP0),
                    BusEvent::Wr(GA10X_MSI_REARM, 0),
                ]
            );

            // 2. Mixed leaf-0 (CE2) + leaf-4 (GSP+DISP) + leaf-2 (UVM fault): fast_post fires before INTR_TOP(0),
            //    leaf 0 is NOT re-read since tv & 1 == 0, fault + GSP + DISP run, returns WAKE_THREAD.
            let mut bus = MockTopBus::new(&[
                (GA10X_INTR_LEAF0, 1 << 7),
                (GA10X_INTR_TOP0, (1 << 1) | (1 << 2)),
                (
                    GA10X_INTR_LEAF0 + 4 * 4,
                    (1 << (0x9b % 32)) | (1 << (0x9a % 32)),
                ),
            ]);
            bus.fault_rc = GA10X_IRQ_WAKE_THREAD;
            bus.disp_ret = (false, true);
            assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_WAKE_THREAD);
            assert!(bus.reads.is_empty());
            assert_eq!(
                bus.events,
                std::vec![
                    BusEvent::Rd(GA10X_INTR_LEAF0),
                    BusEvent::Wr(GA10X_INTR_LEAF0, 1 << 7),
                    BusEvent::Seen(3),
                    BusEvent::FastPost(1 << 3),
                    BusEvent::Rd(GA10X_INTR_TOP0),
                    BusEvent::Rd(GA10X_INTR_LEAF0 + 16),
                    BusEvent::Seen(11),
                    BusEvent::Seen(12),
                    BusEvent::Wr(
                        GA10X_INTR_LEAF0 + 16,
                        (1 << (0x9b % 32)) | (1 << (0x9a % 32))
                    ),
                    BusEvent::ServiceFault,
                    BusEvent::AckGsp,
                    BusEvent::AckDisp,
                    BusEvent::Pending((1 << 11) | (1 << 12)),
                    BusEvent::Wr(GA10X_MSI_REARM, 0),
                ]
            );

            // 3. Pure stall/fault IRQ (leaf 0 idle): leaf 0 is read once, not re-read when tv & 1 == 0.
            let mut bus = MockTopBus::new(&[
                (GA10X_INTR_LEAF0, 0),
                (GA10X_INTR_TOP0, 1 << 2),
                (GA10X_INTR_LEAF0 + 16, 1 << (0x9b % 32)),
            ]);
            assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_WAKE_THREAD);
            assert!(bus.reads.is_empty());
            assert!(!bus
                .events
                .iter()
                .any(|e| matches!(e, BusEvent::FastPost(_))));

            // 4. Spurious got == 0 with single-MSI still rearms MSI and returns NONE.
            let mut bus = MockTopBus::new(&[(GA10X_INTR_LEAF0, 0), (GA10X_INTR_TOP0, 0)]);
            assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_NONE);
            assert_eq!(
                bus.events,
                std::vec![
                    BusEvent::Rd(GA10X_INTR_LEAF0),
                    BusEvent::Rd(GA10X_INTR_TOP0),
                    BusEvent::Wr(GA10X_MSI_REARM, 0),
                ]
            );

            // 5. Racing leaf-0 edge arriving between Rd(INTR_LEAF0) and Rd(INTR_TOP0) is still caught!
            let mut bus = MockTopBus::new(&[
                (GA10X_INTR_LEAF0, 0),
                (GA10X_INTR_TOP0, 1 << 0),
                (GA10X_INTR_LEAF0, 1 << 8),
            ]);
            assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_HANDLED);
            assert!(bus.reads.is_empty());
            assert!(bus.events.contains(&BusEvent::FastPost(1 << 4)));

            // 6. Pure leaf-0 non-stall IRQ where fast_post_nonstall falls back (`rem0 != 0`, e.g.
            //    SemaphoreSurface / kernel callback) MUST queue `rem0` AND return `GA10X_IRQ_WAKE_THREAD`.
            let mut bus = MockTopBus::new(&[(GA10X_INTR_LEAF0, 1 << 0), (GA10X_INTR_TOP0, 0)]);
            bus.fast_rem = 1 << 0;
            assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_WAKE_THREAD);
            assert!(bus.reads.is_empty());
            assert_eq!(
                bus.events,
                std::vec![
                    BusEvent::Rd(GA10X_INTR_LEAF0),
                    BusEvent::Wr(GA10X_INTR_LEAF0, 1 << 0),
                    BusEvent::Seen(0),
                    BusEvent::FastPost(1 << 0),
                    BusEvent::Pending(1 << 0),
                    BusEvent::Rd(GA10X_INTR_TOP0),
                    BusEvent::Wr(GA10X_MSI_REARM, 0),
                ]
            );

            // 7. Fault-only IRQ (got == 0, fault_attached == true) still rearms single-MSI
            //    before returning fault_rc (HANDLED or WAKE_THREAD).
            for fault_rc in [GA10X_IRQ_HANDLED, GA10X_IRQ_WAKE_THREAD] {
                let mut bus = MockTopBus::new(&[(GA10X_INTR_LEAF0, 0), (GA10X_INTR_TOP0, 1 << 1)]);
                bus.fault_rc = fault_rc;
                assert_eq!(execute_ga10x_top(&mut bus, &cfg), fault_rc);
                assert!(bus.reads.is_empty());
                assert_eq!(
                    bus.events,
                    std::vec![
                        BusEvent::Rd(GA10X_INTR_LEAF0),
                        BusEvent::Rd(GA10X_INTR_TOP0),
                        BusEvent::ServiceFault,
                        BusEvent::Wr(GA10X_MSI_REARM, 0),
                    ]
                );
            }
        }

        #[test]
        fn single_msi_rearm_skips_top_en_retrigger_while_non_rearm_emits_it() {
            let vecs = ad102_vecs();
            let leaf0 = Leaf0Masks::from_vecs(&vecs, 11, 12);
            let leaves = [0u32, 4u32];

            // Turing (TU102) in single-MSI mode:
            // rearm_msi == true -> write ONLY GA10X_MSI_REARM, never TOP_EN_CLEAR/SET.
            {
                let pol =
                    GspSingleMsiPolicy::for_boot_id(&BootId::decode(0x1620_00a1, 0x1620_00a1))
                        .with_single_msi(true);
                assert!(pol.rearm_msi);
                let cfg = Ga10xTopConfig {
                    vecs: &vecs,
                    leaves: &leaves,
                    top_mask: 0x5,
                    leaf0,
                    msi_policy: pol,
                    fault_attached: false,
                    fault_top_bit: 0,
                    slot_gsp: 11,
                    slot_disp: 12,
                };
                let mut bus = MockTopBus::new(&[(GA10X_INTR_LEAF0, 1 << 0), (GA10X_INTR_TOP0, 0)]);
                assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_HANDLED);
                assert!(bus.events.contains(&BusEvent::Wr(GA10X_MSI_REARM, 0)));
                assert!(!bus.events.iter().any(|e| matches!(
                    e,
                    BusEvent::Wr(GA10X_INTR_TOP_EN_CLEAR | GA10X_INTR_TOP_EN_SET, _)
                )));
            }

            // TU102 MSI-X / INTx and unknown chips:
            // rearm_msi == false -> write TOP_EN_CLEAR + TOP_EN_SET, never GA10X_MSI_REARM.
            let non_rearm_policies = [
                GspSingleMsiPolicy::for_boot_id(&BootId::decode(0x1620_00a1, 0x1620_00a1))
                    .with_single_msi(false),
                GspSingleMsiPolicy::default(),
            ];
            for pol in non_rearm_policies {
                assert!(!pol.rearm_msi);
                let cfg = Ga10xTopConfig {
                    vecs: &vecs,
                    leaves: &leaves,
                    top_mask: 0x5,
                    leaf0,
                    msi_policy: pol,
                    fault_attached: false,
                    fault_top_bit: 0,
                    slot_gsp: 11,
                    slot_disp: 12,
                };
                let mut bus = MockTopBus::new(&[(GA10X_INTR_LEAF0, 1 << 0), (GA10X_INTR_TOP0, 0)]);
                assert_eq!(execute_ga10x_top(&mut bus, &cfg), GA10X_IRQ_HANDLED);
                assert_eq!(
                    bus.events,
                    std::vec![
                        BusEvent::Rd(GA10X_INTR_LEAF0),
                        BusEvent::Wr(GA10X_INTR_LEAF0, 1 << 0),
                        BusEvent::Seen(0),
                        BusEvent::FastPost(1 << 0),
                        BusEvent::Rd(GA10X_INTR_TOP0),
                        BusEvent::Wr(GA10X_INTR_TOP_EN_CLEAR, 0x5),
                        BusEvent::Wr(GA10X_INTR_TOP_EN_SET, 0x5),
                    ]
                );
            }
        }
    }
}
