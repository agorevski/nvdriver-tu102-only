//! HBM2 PLL helpers for the opt-in GP100 and GA100 memory-clock profiles: coefficient
//! encoding, the per-profile survey, set and restore sequences, the per-BDF clock
//! override parser shared with the other opt-in clock and PCIe options, and the
//! backoff reasons the RM API reports.
//!
//! The write-only multicast HBM PLL coefficient register `0x98BC98` must never be read
//! (`0x988000..0x98C000` hangs the PRI ring). Register map and safety invariants derived
//! from `FBR-RAM-Downloader` (`v100-unlock`, MIT).
use crate::gpu::registers::RegisterIo;

/// `NV_PMC_BOOT_0` chip-ID canary register (`0x000000`).
pub const PMC_BOOT_0: u32 = 0x0000_0000;

/// Write-only multicast HBM PLL coefficient register (`0x98BC98`): one write updates all
/// 16 FBPA memory partitions simultaneously. NEVER read `0x988000..0x98C000` (hangs PRI ring).
pub const HBMPLL_COEFF_MC: u32 = 0x0098_bc98;
pub const NO_READ_START: u32 = 0x0098_8000;
pub const NO_READ_END: u32 = 0x0098_c000;

pub const FBPA_CFG_BASE: u32 = 0x0090_3c90;
pub const FBPA_COEFF_BASE: u32 = 0x0090_3c98;
pub const FBPA_STRIDE: u32 = 0x4000;
/// `PLL_LOCK` bit in `FBPA_CFG` (`bit 5`).
pub const CFG_PLL_LOCK: u32 = 1 << 5;

/// Stock GV100 HBM PLL dividers (`MHz = 27.0 * NDIV / MDIV / PLDIV = 13.5 * NDIV`).
pub const STOCK_MDIV: u8 = 2;
pub const STOCK_PLDIV: u8 = 1;

const LOCK_POLL_US: u32 = 20;
const LOCK_TIMEOUT_POLLS: u32 = 25_000; // 500 ms

pub use super::bar0_poll::is_pri_fault_word as is_bus_error;

#[inline]
pub const fn is_forbidden_read(off: u32) -> bool {
    off >= NO_READ_START && off < NO_READ_END
}

/// GV100 HBM PLL coefficient: `PLDIV` in `[21:16]`, `NDIV` in `[15:8]`, `MDIV` in `[7:0]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HbmCoeff(pub u32);

impl HbmCoeff {
    #[inline]
    pub const fn mdiv(self) -> u8 {
        self.0 as u8
    }

    #[inline]
    pub const fn ndiv(self) -> u8 {
        (self.0 >> 8) as u8
    }

    #[inline]
    pub const fn pldiv(self) -> u8 {
        ((self.0 >> 16) & 0x3f) as u8
    }

    #[inline]
    pub const fn with_ndiv(self, ndiv: u8) -> Self {
        Self((self.0 & !0xff00) | ((ndiv as u32) << 8))
    }

    /// Frequency in kHz (`27_000 * NDIV / (MDIV * PLDIV)`).
    #[inline]
    pub const fn khz(self) -> u32 {
        let m = if self.mdiv() == 0 {
            1
        } else {
            self.mdiv() as u32
        };
        let p = if self.pldiv() == 0 {
            1
        } else {
            self.pldiv() as u32
        };
        (27_000u32 * (self.ndiv() as u32)) / (m * p)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HbmUnlockStatus {
    /// Disabled (`target_ndiv == 0`) or non-GV100 silicon.
    Skipped,
    /// Card is already at or above `target_ndiv` (e.g. V100S at 1107 MHz).
    AlreadyAtOrAbove { current: HbmCoeff },
    /// Successfully raised HBM2 clock and verified lock + readback on every enabled partition.
    Unlocked {
        from: HbmCoeff,
        to: HbmCoeff,
        lock_us: u32,
    },
    /// Survey/lock/readback failed; card was left untouched or verified rolled back to `from`.
    FailedRolledBack,
    /// Lock/readback failed and rollback to `from` could not be verified.
    /// Callers must treat the live clock as unknown and retain `from` for teardown restore.
    FailedUnverified { from: HbmCoeff },
}

/// Guarded BAR0 read. `Err` carries the refused raw word (a PRI bus-error pattern), or
/// `u32::MAX` when the offset is in the no-read window or the read itself failed.
fn read_or_raw(io: &mut impl RegisterIo, off: u32) -> Result<u32, u32> {
    if is_forbidden_read(off) {
        return Err(u32::MAX);
    }
    match io.read32(off) {
        Ok(v) if is_bus_error(v) => Err(v),
        Ok(v) => Ok(v),
        Err(_) => Err(u32::MAX),
    }
}

fn safe_read(io: &mut impl RegisterIo, off: u32) -> Option<u32> {
    read_or_raw(io, off).ok()
}

/// Memory-subsystem trigger reason for adaptive HBM2 stability backoff (#260).
///
/// Bitmask values are shared with `nv_rs_hbm_clock_backoff_log` in `gpu_owner.c` so each
/// de-rate logs the exact hardware signal(s) that caused it at `pr_warn`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum HbmBackoffReason {
    /// New FBPA DRAM single-bit ECC error (SEC counter incremented).
    EccSbe = 1 << 0,
    /// New FBPA DRAM double-bit ECC error (DED counter incremented).
    EccDbe = 1 << 1,
    /// Hardware CE VRAM scrub timed out waiting for completion semaphore.
    CeTimeout = 1 << 2,
    /// Live RC recovery for a DRAM/ECC Xid (48, 63, 64, 94, 95).
    EccPoisonXid = 1 << 3,
}

impl HbmBackoffReason {
    #[inline]
    pub const fn bit(self) -> u32 {
        self as u32
    }
}

/// Returns `true` only for NVIDIA Xid codes indicating genuine DRAM/ECC memory errors
/// (Xid 48 DBE, Xid 63/64 ECC page retirement, Xid 94/95 contained/uncontained ECC poison).
/// Non-ECC software/MMU/channel faults (e.g., Xid 31 MMU fault, Xid 13 GR exception) must
/// not trigger HBM2 clock de-rating (#260).
#[inline]
pub const fn is_hbm_ecc_xid(xid_code: u32) -> bool {
    matches!(xid_code, 48 | 63 | 64 | 94 | 95)
}

fn parse_dec_u32(s: &[u8]) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    let mut acc = 0u32;
    for &b in s {
        if !b.is_ascii_digit() {
            return None;
        }
        acc = acc.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
    }
    Some(acc)
}

fn parse_hex_u16(s: &[u8]) -> Option<u16> {
    if s.is_empty() {
        return None;
    }
    let mut acc = 0u16;
    for &b in s {
        let d = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        };
        acc = acc.checked_mul(16)?.checked_add(u16::from(d))?;
    }
    Some(acc)
}

fn find_byte(s: &[u8], needle: u8) -> Option<usize> {
    let mut i = 0;
    while i < s.len() {
        if s[i] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn rfind_byte(s: &[u8], needle: u8) -> Option<usize> {
    let mut i = s.len();
    while i > 0 {
        i -= 1;
        if s[i] == needle {
            return Some(i);
        }
    }
    None
}

fn parse_bdf_entry_bytes(entry_raw: &[u8]) -> Option<(Option<u16>, u8, u8, u8, u32)> {
    let entry = entry_raw.trim_ascii();
    if entry.is_empty() {
        return None;
    }
    let eq_pos = find_byte(entry, b'=')?;
    let bdf = entry[..eq_pos].trim_ascii();
    let val = parse_dec_u32(entry[eq_pos + 1..].trim_ascii())?;
    let dot_pos = rfind_byte(bdf, b'.')?;
    let func = parse_hex_u16(&bdf[dot_pos + 1..]).and_then(|v| u8::try_from(v).ok())?;
    let dev_part = &bdf[..dot_pos];
    let c1 = find_byte(dev_part, b':')?;
    let after_c1 = &dev_part[c1 + 1..];
    let (dom_opt, b_bytes, d_bytes) = match find_byte(after_c1, b':') {
        Some(c2) => {
            let d_tail = &after_c1[c2 + 1..];
            if find_byte(d_tail, b':').is_some() {
                return None;
            }
            let dom = parse_hex_u16(&dev_part[..c1])?;
            (Some(dom), &after_c1[..c2], d_tail)
        }
        None => (None, &dev_part[..c1], after_c1),
    };
    let bus = parse_hex_u16(b_bytes).and_then(|v| u8::try_from(v).ok())?;
    let dev = parse_hex_u16(d_bytes).and_then(|v| u8::try_from(v).ok())?;
    Some((dom_opt, bus, dev, func, val))
}

/// Pure byte-slice parser for comma-separated per-PCI-BDF clock overrides such as
/// `b"0000:81:00.0=67,82:00.0=82"` (avoids pulling prebuilt `libcore` `from_utf8`/`memchr`
/// into `#![no_std]` kernel objects under `-Z function-return=thunk-extern`).
pub fn parse_bdf_clock_override_bytes(
    spec: &[u8],
    domain: u16,
    bus: u8,
    dev: u8,
    func: u8,
) -> Option<u32> {
    let mut matched = None;
    let mut rest = spec;
    while !rest.is_empty() {
        let (entry_raw, next) = match find_byte(rest, b',') {
            Some(pos) => (&rest[..pos], &rest[pos + 1..]),
            None => (rest, &[][..]),
        };
        rest = next;
        let Some((dom_opt, b, d, f, val)) = parse_bdf_entry_bytes(entry_raw) else {
            continue;
        };
        if dom_opt.is_none_or(|dom| dom == domain) && b == bus && d == dev && f == func {
            matched = Some(val);
        }
    }
    matched
}

// ============================================================================
// Multi-generation HBM2 / HBM2e support: GP100 (P100/CMP 100-100),
// GV100 (V100/CMP 100-210), and GA100 (A100/CMP 170HX) — Issues #1 & #170.
// ============================================================================

/// GP100 HBMPLL unicast CFG base (`0x901248`, stride `0x4000`, 580.178.04 `_nv020152rm`).
pub const GP100_HBMPLL_CFG_BASE: u32 = 0x0090_1248;
/// GP100 HBMPLL unicast COEFF base (`0x901250`, stride `0x4000`, 580.178.04 `_nv020152rm`).
pub const GP100_HBMPLL_COEFF_BASE: u32 = 0x0090_1250;
/// GP100 HBMPLL broadcast COEFF write register (`0x9A1250`, 580.178.04 `_nv020152rm`).
pub const GP100_HBMPLL_COEFF_BC: u32 = 0x009a_1250;
/// GP100 active HBMPLL FBPA sites (4 stacks: sites 2, 6, 10, 14).
pub const GP100_HBMPLL_SITES: [u8; 4] = [2, 6, 10, 14];
/// GP100 stock HBM2 NDIV (`53` -> 715.5 MHz at `MDIV=2, PLDIV=1`).
pub const GP100_STOCK_NDIV: u8 = 53;
/// GP100 conservative safety bounds (`45` = 607.5 MHz .. `66` = 891.0 MHz).
pub const GP100_MIN_NDIV: u8 = 45;
pub const GP100_MAX_SAFE_NDIV: u8 = 66;
pub const GP100_BACKOFF_LADDER: [u8; 5] = [66, 62, 58, 55, GP100_STOCK_NDIV];

/// GA100 FBPA0 HBMPLL priv-level mask (`0x903C7C`); bit 4 (`0x10`) = host level-0 write enable.
pub const GA100_HBMPLL_PLM: u32 = 0x0090_3c7c;
/// `WRITE_PROTECTION_LEVEL0_ENABLE` bit in `GA100_HBMPLL_PLM`.
pub const GA100_PLM_WRITE_L0: u32 = 1 << 4;
/// GA100 active HBMPLL FBPA sites (`0..12`, 6 HBM2e stacks x 2 FBPAs).
pub const GA100_HBMPLL_SITES: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
/// GA100 stock HBM2e NDIV (`64` -> 1728.0 MHz at `MDIV=1, PLDIV=1`).
pub const GA100_STOCK_NDIV: u8 = 64;
/// GA100 conservative safety bounds (`30` = 810 MHz .. `80` = 2160 MHz; serving ref `70` = 1890 MHz).
pub const GA100_MIN_NDIV: u8 = 30;
pub const GA100_MAX_SAFE_NDIV: u8 = 80;
pub const GA100_BACKOFF_LADDER: [u8; 6] = [80, 76, 72, 70, 67, GA100_STOCK_NDIV];

/// Supported HBM2 / HBM2e GPU generations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HbmArch {
    Gp100,
    Gv100,
    Ga100,
}

impl HbmArch {
    #[inline]
    pub const fn log_id(self) -> u32 {
        match self {
            Self::Gp100 => 1,
            Self::Gv100 => 2,
            Self::Ga100 => 3,
        }
    }
}

/// Result of checking an optional HBMPLL priv-level mask before writing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HbmPlmStatus {
    /// No PLM gate or level-0 host writes are enabled.
    Writable,
    /// Host level-0 write protection is closed (e.g. stock GA100 `0xFFFF_FFCF`).
    Closed { raw_plm: u32 },
    /// Register read returned a bus/PRI error.
    BusError,
}

/// Architecture-parameterized HBM2 / HBM2e PLL profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HbmArchProfile {
    pub arch: HbmArch,
    /// Expected `BootId::boot0_arch` (`0x130` GP100, `0x140` GV100, `0x170` GA100).
    pub boot0_arch: u32,
    /// Expected `BootId::boot0_impl` (`0x0` for GP100, GV100, GA100).
    pub boot0_impl: u32,
    pub fbpa_cfg_base: u32,
    pub fbpa_coeff_base: u32,
    pub fbpa_stride: u32,
    pub coeff_write_reg: u32,
    pub plm_reg: Option<u32>,
    pub plm_write_l0_mask: u32,
    pub sites: &'static [u8],
    pub expected_mdiv: u8,
    /// Optional alternate valid stock MDIV (e.g. GP100 boards reporting `0x00013501` with
    /// `MDIV=1, NDIV=53, PLDIV=1` feeding the fixed `/2` HBM2 divider alongside `MDIV=2`).
    pub alt_expected_mdiv: Option<u8>,
    pub expected_pldiv: u8,
    pub min_ndiv: u8,
    pub stock_ndiv: u8,
    pub max_safe_ndiv: u8,
    pub backoff_ladder: &'static [u8],
}

impl HbmArchProfile {
    #[inline]
    pub const fn accepts_mdiv(&self, mdiv: u8) -> bool {
        if mdiv == self.expected_mdiv {
            return true;
        }
        match self.alt_expected_mdiv {
            Some(alt) => mdiv == alt,
            None => false,
        }
    }

    /// Computes effective HBM clock frequency in kHz for `coeff` under `self`.
    /// On GP100 boards reporting `MDIV=1` (`0x00013501`, 1431 MHz VCO feeding a fixed `/2`
    /// HBM2 clock divider), returns `13_500 * NDIV / PLDIV` (= `715_500 kHz` at `NDIV=53`).
    #[inline]
    pub const fn coeff_khz(&self, coeff: HbmCoeff) -> u32 {
        match self.arch {
            HbmArch::Gp100 if coeff.mdiv() == 1 => {
                let p = if coeff.pldiv() == 0 {
                    1
                } else {
                    coeff.pldiv() as u32
                };
                (13_500u32 * (coeff.ndiv() as u32)) / p
            }
            _ => coeff.khz(),
        }
    }
    #[inline]
    pub const fn site_cfg(&self, site: u8) -> u32 {
        self.fbpa_cfg_base + (site as u32) * self.fbpa_stride
    }

    #[inline]
    pub const fn site_coeff(&self, site: u8) -> u32 {
        self.fbpa_coeff_base + (site as u32) * self.fbpa_stride
    }

    #[inline]
    pub const fn matches_boot0(&self, boot0: u32) -> bool {
        if is_bus_error(boot0) || boot0 == 0 {
            return false;
        }
        let id = crate::gpu::chip_arch::BootId::decode(boot0, 0);
        id.boot0_arch == self.boot0_arch && id.boot0_impl == self.boot0_impl
    }

    /// Returns the next lower stability rung strictly below `current_ndiv`.
    pub const fn next_lower_ndiv(&self, current_ndiv: u8) -> Option<u8> {
        let mut i = 0usize;
        while i < self.backoff_ladder.len() {
            let rung = self.backoff_ladder[i];
            if rung < current_ndiv {
                return Some(rung);
            }
            i += 1;
        }
        None
    }
}

/// GP100 (`Tesla P100` / `CMP 100-100`) HBM2 profile (`_nv020152rm`).
/// Accepts both `MDIV=2` (`0x00013502`) and `MDIV=1` (`0x00013501`, 1431 MHz VCO with fixed `/2`
/// HBM2 clock divider), preserving the board's existing `MDIV`/`PLDIV` bits on NDIV updates.
pub const PROFILE_GP100: HbmArchProfile = HbmArchProfile {
    arch: HbmArch::Gp100,
    boot0_arch: 0x130,
    boot0_impl: 0x0,
    fbpa_cfg_base: GP100_HBMPLL_CFG_BASE,
    fbpa_coeff_base: GP100_HBMPLL_COEFF_BASE,
    fbpa_stride: FBPA_STRIDE,
    coeff_write_reg: GP100_HBMPLL_COEFF_BC,
    plm_reg: None,
    plm_write_l0_mask: 0,
    sites: &GP100_HBMPLL_SITES,
    expected_mdiv: STOCK_MDIV,
    alt_expected_mdiv: Some(1),
    expected_pldiv: STOCK_PLDIV,
    min_ndiv: GP100_MIN_NDIV,
    stock_ndiv: GP100_STOCK_NDIV,
    max_safe_ndiv: GP100_MAX_SAFE_NDIV,
    backoff_ladder: &GP100_BACKOFF_LADDER,
};

/// GA100 (`A100` / `CMP 170HX`) HBM2e profile (`170tune` / `cmpunlocker`).
pub const PROFILE_GA100: HbmArchProfile = HbmArchProfile {
    arch: HbmArch::Ga100,
    boot0_arch: 0x170,
    boot0_impl: 0x0,
    fbpa_cfg_base: FBPA_CFG_BASE,
    fbpa_coeff_base: FBPA_COEFF_BASE,
    fbpa_stride: FBPA_STRIDE,
    coeff_write_reg: HBMPLL_COEFF_MC,
    plm_reg: Some(GA100_HBMPLL_PLM),
    plm_write_l0_mask: GA100_PLM_WRITE_L0,
    sites: &GA100_HBMPLL_SITES,
    expected_mdiv: 1,
    alt_expected_mdiv: None,
    expected_pldiv: 1,
    min_ndiv: GA100_MIN_NDIV,
    stock_ndiv: GA100_STOCK_NDIV,
    max_safe_ndiv: GA100_MAX_SAFE_NDIV,
    backoff_ladder: &GA100_BACKOFF_LADDER,
};

fn check_profile_canary(io: &mut impl RegisterIo, profile: &HbmArchProfile) -> bool {
    match safe_read(io, PMC_BOOT_0) {
        Some(boot0) => profile.matches_boot0(boot0),
        None => false,
    }
}

/// Checks whether host level-0 writes to the HBMPLL COEFF register are permitted.
pub fn check_plm_writable(io: &mut impl RegisterIo, profile: &HbmArchProfile) -> HbmPlmStatus {
    let Some(plm_reg) = profile.plm_reg else {
        return HbmPlmStatus::Writable;
    };
    let Some(raw_plm) = safe_read(io, plm_reg) else {
        return HbmPlmStatus::BusError;
    };
    if (raw_plm & profile.plm_write_l0_mask) != 0 {
        HbmPlmStatus::Writable
    } else {
        HbmPlmStatus::Closed { raw_plm }
    }
}

/// Surveys all active HBMPLL sites for `profile`; returns `Some(coeff)` iff every site is
/// locked (without all-ones / PRI bus errors), agrees on the same coefficient, and passes
/// `PMC_BOOT_0` canary before and after.
pub fn survey_hbm_for_profile(
    io: &mut impl RegisterIo,
    profile: &HbmArchProfile,
) -> Option<HbmCoeff> {
    if profile.sites.is_empty() || !check_profile_canary(io, profile) {
        return None;
    }
    let mut first = 0u32;
    let mut idx = 0usize;
    while idx < profile.sites.len() {
        let site = profile.sites[idx];
        let cfg = safe_read(io, profile.site_cfg(site))?;
        let coeff = safe_read(io, profile.site_coeff(site))?;
        if (cfg & CFG_PLL_LOCK) == 0 {
            return None;
        }
        if idx == 0 {
            first = coeff;
        } else if coeff != first {
            return None;
        }
        idx += 1;
    }
    if !check_profile_canary(io, profile) {
        return None;
    }
    Some(HbmCoeff(first))
}

fn program_coeff_for_profile(
    io: &mut impl RegisterIo,
    profile: &HbmArchProfile,
    coeff: HbmCoeff,
    mut delay_us: impl FnMut(u32),
) -> Option<u32> {
    if profile.sites.is_empty() || !check_profile_canary(io, profile) {
        return None;
    }
    if check_plm_writable(io, profile) != HbmPlmStatus::Writable {
        return None;
    }
    io.write32(profile.coeff_write_reg, coeff.0).ok()?;
    let _ = safe_read(io, profile.site_coeff(profile.sites[0]))?;
    if !check_profile_canary(io, profile) {
        return None;
    }
    let mut elapsed_us = 0u32;
    let mut polls = 0u32;
    while polls < LOCK_TIMEOUT_POLLS {
        let mut all_locked = true;
        let mut idx = 0usize;
        while idx < profile.sites.len() {
            let site = profile.sites[idx];
            match safe_read(io, profile.site_cfg(site)) {
                Some(cfg) if (cfg & CFG_PLL_LOCK) != 0 => {}
                _ => {
                    all_locked = false;
                    break;
                }
            }
            idx += 1;
        }
        if all_locked {
            let confirmed = survey_hbm_for_profile(io, profile)?;
            if confirmed == coeff {
                return Some(elapsed_us);
            }
            return None;
        }
        delay_us(LOCK_POLL_US);
        elapsed_us = elapsed_us.saturating_add(LOCK_POLL_US);
        polls += 1;
    }
    None
}

/// Programs a GP100 / GV100 / GA100 HBM PLL to an exact `target_ndiv` (clamped to the
/// profile's safe range), verifying PLM (on GA100), all-site PLL lock, and readback, with
/// automatic rollback to `from` on failure.
///
/// Unlike [`unlock_gv100_hbm`], which is strictly raise-only, this exact-target setter
/// writes in either direction (raising or lowering) whenever `from.ndiv() != target` and
/// returns [`HbmUnlockStatus::Unlocked`] on verified lock; it returns
/// [`HbmUnlockStatus::AlreadyAtOrAbove`] only when `from.ndiv() == target` (no-op).
/// Returns [`HbmUnlockStatus::Skipped`] when `target_ndiv == 0`, silicon does not match
/// `profile`, or GA100 PLM is closed (`WRITE_L0 == 0`).
pub fn set_hbm_ndiv_for_profile(
    io: &mut impl RegisterIo,
    profile: &HbmArchProfile,
    target_ndiv: u8,
    mut delay_us: impl FnMut(u32),
) -> HbmUnlockStatus {
    if target_ndiv == 0 || !check_profile_canary(io, profile) {
        return HbmUnlockStatus::Skipped;
    }
    if check_plm_writable(io, profile) != HbmPlmStatus::Writable {
        return HbmUnlockStatus::Skipped;
    }
    let target = target_ndiv.clamp(profile.min_ndiv, profile.max_safe_ndiv);
    let Some(from) = survey_hbm_for_profile(io, profile) else {
        return HbmUnlockStatus::FailedRolledBack;
    };
    if !profile.accepts_mdiv(from.mdiv())
        || from.pldiv() != profile.expected_pldiv
        || from.ndiv() < profile.min_ndiv
        || from.ndiv() > profile.max_safe_ndiv
    {
        return HbmUnlockStatus::Skipped;
    }
    if from.ndiv() == target {
        return HbmUnlockStatus::AlreadyAtOrAbove { current: from };
    }
    let to = from.with_ndiv(target);
    match program_coeff_for_profile(io, profile, to, &mut delay_us) {
        Some(lock_us) => HbmUnlockStatus::Unlocked { from, to, lock_us },
        None => {
            if program_coeff_for_profile(io, profile, from, &mut delay_us).is_some() {
                HbmUnlockStatus::FailedRolledBack
            } else {
                HbmUnlockStatus::FailedUnverified { from }
            }
        }
    }
}

/// Restores a GP100 / GV100 / GA100 HBM PLL back to `original` on teardown.
pub fn restore_hbm_for_profile(
    io: &mut impl RegisterIo,
    profile: &HbmArchProfile,
    original: HbmCoeff,
    delay_us: impl FnMut(u32),
) -> bool {
    program_coeff_for_profile(io, profile, original, delay_us).is_some()
}

/// Resolves the effective NDIV override for a PCI BDF (`map` overrides `global`, with an
/// explicit `0` entry forcing stock even if `global > 0`).
pub fn effective_hbm_ndiv_for_bdf(
    global_ndiv: u32,
    map_spec: &[u8],
    domain: u16,
    bus: u8,
    dev: u8,
    func: u8,
) -> u8 {
    let raw = if !map_spec.is_empty() {
        parse_bdf_clock_override_bytes(map_spec, domain, bus, dev, func).unwrap_or(global_ndiv)
    } else {
        global_ndiv
    };
    if raw > u32::from(u8::MAX) {
        u8::MAX
    } else {
        raw as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nv_rs_abi::NvStatus;

    struct MockMultiGenHbm {
        boot0: u32,
        profile: &'static HbmArchProfile,
        plm: u32,
        coeff: [u32; 16],
        cfg: [u32; 16],
        writes: usize,
        last_write_reg: u32,
        inject_all_ones_cfg_after_write: bool,
        inject_all_ones_cfg_on_write: Option<usize>,
    }

    impl MockMultiGenHbm {
        fn new(boot0: u32, profile: &'static HbmArchProfile, ndiv: u8, plm: u32) -> Self {
            let c = ((profile.expected_pldiv as u32) << 16)
                | ((ndiv as u32) << 8)
                | (profile.expected_mdiv as u32);
            Self {
                boot0,
                profile,
                plm,
                coeff: [c; 16],
                cfg: [CFG_PLL_LOCK; 16],
                writes: 0,
                last_write_reg: 0,
                inject_all_ones_cfg_after_write: false,
                inject_all_ones_cfg_on_write: None,
            }
        }
    }

    impl RegisterIo for MockMultiGenHbm {
        fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
            if is_forbidden_read(offset) {
                panic!("forbidden multicast PRI read at 0x{offset:x}");
            }
            if offset == PMC_BOOT_0 {
                return Ok(self.boot0);
            }
            if self.profile.plm_reg == Some(offset) {
                return Ok(self.plm);
            }
            for &site in self.profile.sites {
                if offset == self.profile.site_cfg(site) {
                    if (self.inject_all_ones_cfg_after_write && self.writes > 0)
                        || self.inject_all_ones_cfg_on_write == Some(self.writes)
                    {
                        return Ok(u32::MAX);
                    }
                    return Ok(self.cfg[site as usize]);
                }
                if offset == self.profile.site_coeff(site) {
                    return Ok(self.coeff[site as usize]);
                }
            }
            Ok(0)
        }

        fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
            self.writes += 1;
            self.last_write_reg = offset;
            if offset == self.profile.coeff_write_reg {
                for &site in self.profile.sites {
                    self.coeff[site as usize] = value;
                }
            }
            Ok(())
        }
    }

    #[test]
    fn ga100_all_ones_false_lock_distinguishes_verified_and_unverified_rollback() {
        // 1. Transient all-ones on write 1 only -> rollback write 2 verifies -> FailedRolledBack.
        let mut verified =
            MockMultiGenHbm::new(0x1700_00a1, &PROFILE_GA100, GA100_STOCK_NDIV, 0xffff_ffdf);
        verified.inject_all_ones_cfg_on_write = Some(1);
        let st_ok = set_hbm_ndiv_for_profile(&mut verified, &PROFILE_GA100, 72, |_| {});
        assert_eq!(st_ok, HbmUnlockStatus::FailedRolledBack);
        assert_eq!(HbmCoeff(verified.coeff[0]).ndiv(), GA100_STOCK_NDIV);

        // 2. Persistent all-ones across rollback -> FailedUnverified { from }.
        let mut unverified =
            MockMultiGenHbm::new(0x1700_00a1, &PROFILE_GA100, GA100_STOCK_NDIV, 0xffff_ffdf);
        let stock_coeff = HbmCoeff(unverified.coeff[0]);
        unverified.inject_all_ones_cfg_after_write = true;
        let st_unv = set_hbm_ndiv_for_profile(&mut unverified, &PROFILE_GA100, 72, |_| {});
        assert_eq!(
            st_unv,
            HbmUnlockStatus::FailedUnverified { from: stock_coeff }
        );
        // Rollback still attempted writing the stock NDIV back after the failed lock attempt.
        assert_eq!(HbmCoeff(unverified.coeff[0]).ndiv(), GA100_STOCK_NDIV);
    }
}
