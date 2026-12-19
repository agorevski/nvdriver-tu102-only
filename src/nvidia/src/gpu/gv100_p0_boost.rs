//! GV100 (Tesla V100) GPC NAFLL clock units and the locked-GPC-clock range the RM API
//! reports (`NDIV` steps of 7.5 MHz, boot `NDIV = 74`, factory max boost `NDIV = 204`).

pub const MIN_SAFE_GPC_NDIV: u16 = 74; // 555.0 MHz (boot)
/// Lowest GV100 P8 idle GPC NAFLL NDIV (`18 * 7.5 MHz = 135.0 MHz`, stock V100 P8 floor).
pub const MIN_IDLE_GPC_NDIV: u16 = 18;
pub const MAX_SAFE_GPC_NDIV: u16 = 204; // 1530.0 MHz (V100-SXM2 factory max boost)

#[inline]
pub const fn ndiv_to_khz(ndiv: u16) -> u32 {
    (ndiv as u32) * 7_500
}

/// Clamps a raw NDIV value into `[MIN_IDLE_GPC_NDIV, MAX_SAFE_GPC_NDIV]` (`135.0..=1530.0 MHz`).
#[inline]
const fn clamp_gpc_ndiv(ndiv: u32) -> u16 {
    if ndiv < MIN_IDLE_GPC_NDIV as u32 {
        MIN_IDLE_GPC_NDIV
    } else if ndiv > MAX_SAFE_GPC_NDIV as u32 {
        MAX_SAFE_GPC_NDIV
    } else {
        ndiv as u16
    }
}

/// Converts a GV100 GPC clock frequency in kHz to the nearest NAFLL NDIV (`7.5 MHz` step),
/// clamped to `[MIN_IDLE_GPC_NDIV, MAX_SAFE_GPC_NDIV]` (`135.0..=1530.0 MHz`).
///
/// Monotonic: `a <= b` always implies `khz_to_gpc_ndiv(a) <= khz_to_gpc_ndiv(b)`.
#[inline]
pub const fn khz_to_gpc_ndiv(khz: u32) -> u16 {
    clamp_gpc_ndiv(khz.saturating_add(3_750) / 7_500)
}

/// Rounds a GV100 GPC floor frequency UP to the lowest NAFLL NDIV `>= khz` (clamped).
#[inline]
const fn ceil_khz_to_gpc_ndiv(khz: u32) -> u16 {
    clamp_gpc_ndiv(khz.saturating_add(7_499) / 7_500)
}

/// Rounds a GV100 GPC ceiling frequency DOWN to the highest NAFLL NDIV `<= khz` (clamped).
#[inline]
const fn floor_khz_to_gpc_ndiv(khz: u32) -> u16 {
    clamp_gpc_ndiv(khz / 7_500)
}

/// User-configured GV100 GPC locked clock range (`0x2080e0af` / `nvidia-smi -lgc`, `-rgc`),
/// stored in raw kHz so `Some(0)` stays distinct from unlocked (`None`) and `min <= max`
/// validation runs before `7.5 MHz` NDIV quantization.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LockedGpcRange {
    pub min_khz: Option<u32>,
    pub max_khz: Option<u32>,
}

impl LockedGpcRange {
    pub const UNLOCKED: Self = Self {
        min_khz: None,
        max_khz: None,
    };

    /// Quantizes the kHz bounds into a packed NDIV lock for the GV100 clock governor.
    ///
    /// Rounds inward (`min` up, `max` down) whenever at least one `7.5 MHz` hardware step
    /// lies inside `[min_khz, max_khz]` so a floor is never rounded down nor a ceiling
    /// rounded up. For narrow sub-step ranges with no exact grid point inside (e.g.
    /// `nvidia-smi -lgc 1000,1000`), snaps both bounds to the nearest hardware step to
    /// match stock `nvidia-smi -lgc` behavior.
    #[inline]
    pub const fn to_ndiv_lock(self) -> GpcClockLock {
        match (self.min_khz, self.max_khz) {
            (None, None) => GpcClockLock::UNLOCKED,
            (Some(min_khz), None) => GpcClockLock {
                min_ndiv: ceil_khz_to_gpc_ndiv(min_khz),
                max_ndiv: 0,
            },
            (None, Some(max_khz)) => GpcClockLock {
                min_ndiv: 0,
                max_ndiv: floor_khz_to_gpc_ndiv(max_khz),
            },
            (Some(min_khz), Some(max_khz)) => {
                let lo = ceil_khz_to_gpc_ndiv(min_khz);
                let hi = floor_khz_to_gpc_ndiv(max_khz);
                if lo <= hi {
                    GpcClockLock {
                        min_ndiv: lo,
                        max_ndiv: hi,
                    }
                } else {
                    let mid = min_khz.saturating_add(max_khz.saturating_sub(min_khz) / 2);
                    let snap = khz_to_gpc_ndiv(mid);
                    GpcClockLock {
                        min_ndiv: snap,
                        max_ndiv: snap,
                    }
                }
            }
        }
    }
}

/// Quantized GV100 GPC NAFLL locked clock bounds (`0` = that bound is unlocked; non-zero values
/// are valid NAFLL NDIVs in `MIN_IDLE_GPC_NDIV..=MAX_SAFE_GPC_NDIV`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpcClockLock {
    pub min_ndiv: u16,
    pub max_ndiv: u16,
}

impl GpcClockLock {
    pub const UNLOCKED: Self = Self {
        min_ndiv: 0,
        max_ndiv: 0,
    };

    #[inline]
    pub const fn is_active(self) -> bool {
        self.min_ndiv != 0 || self.max_ndiv != 0
    }

    #[inline]
    pub const fn pack(self) -> u32 {
        ((self.min_ndiv as u32) << 16) | (self.max_ndiv as u32)
    }

    #[inline]
    pub const fn unpack(packed: u32) -> Self {
        Self {
            min_ndiv: (packed >> 16) as u16,
            max_ndiv: (packed & 0xffff) as u16,
        }
    }

    /// True when the locked minimum clock exceeds the P8 low-power ceiling (`MIN_SAFE_GPC_NDIV`,
    /// `555 MHz`), so the GPU must stay in Active P0 rather than stepping down into P8 idle.
    #[inline]
    pub const fn prevent_low_power_idle(self) -> bool {
        self.min_ndiv > MIN_SAFE_GPC_NDIV
    }

    /// Applies the locked `[min_ndiv, max_ndiv]` envelope to an Active P0 target NDIV.
    ///
    /// Respects `base_ndiv == 0` (explicit `v100_p0_gpc_ndiv=0` disable) and keeps Active P0
    /// targets within `MIN_SAFE_GPC_NDIV..=MAX_SAFE_GPC_NDIV` so `boost_gv100_p0` always
    /// receives a safe P0 frequency.
    #[inline]
    pub const fn clamp_active_ndiv(self, base_ndiv: u16) -> u16 {
        if base_ndiv == 0 {
            return 0;
        }
        let hi = if self.max_ndiv == 0 || self.max_ndiv > MAX_SAFE_GPC_NDIV {
            MAX_SAFE_GPC_NDIV
        } else if self.max_ndiv < MIN_SAFE_GPC_NDIV {
            MIN_SAFE_GPC_NDIV
        } else {
            self.max_ndiv
        };
        let lo_raw = if self.min_ndiv > MIN_SAFE_GPC_NDIV {
            self.min_ndiv
        } else {
            MIN_SAFE_GPC_NDIV
        };
        let lo = if lo_raw > hi { hi } else { lo_raw };
        if base_ndiv < lo {
            lo
        } else if base_ndiv > hi {
            hi
        } else {
            base_ndiv
        }
    }

    /// Applies the locked `[min_ndiv, max_ndiv]` envelope to a LowPower P8 idle target NDIV
    /// while respecting the hardware floor (`MIN_IDLE_GPC_NDIV` with V/F, `MIN_SAFE_GPC_NDIV`
    /// on the static boot rail).
    #[inline]
    pub const fn clamp_idle_ndiv(self, base_idle_ndiv: u16, vf_active: bool) -> u16 {
        let hw_min = if vf_active {
            MIN_IDLE_GPC_NDIV
        } else {
            MIN_SAFE_GPC_NDIV
        };
        let mut ndiv = base_idle_ndiv;
        if self.min_ndiv != 0 && ndiv < self.min_ndiv {
            ndiv = self.min_ndiv;
        }
        if self.max_ndiv != 0 && ndiv > self.max_ndiv {
            ndiv = self.max_ndiv;
        }
        if ndiv < hw_min {
            hw_min
        } else if ndiv > MAX_SAFE_GPC_NDIV {
            MAX_SAFE_GPC_NDIV
        } else {
            ndiv
        }
    }
}
