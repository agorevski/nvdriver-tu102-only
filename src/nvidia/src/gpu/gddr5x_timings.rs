//! DRAM type decoding of `NV_PFB_FBPA_FBIO_BROADCAST[3:0]` (`0x9A0590`, `DDR_MODE`) into
//! the `NV2080_CTRL_FB_INFO_RAM_TYPE_*` values (`nv-kernel.o_binary` 580.178.04
//! `_nv045286rm` -> `_nv045288rm`).
/// Decoded DRAM type from `NV_PFB_FBPA_FBIO_BROADCAST[3:0]` (`_nv045286rm`..`_nv045283rm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DramType {
    Unknown(u8),
    Sddr3,
    Gddr4,
    Gddr5,
    Sddr4,
    Lpddr4,
    Hbm1,
    Hbm2,
    Gddr5x,
    Gddr6,
    Gddr6x,
    Hbm3,
    Gddr7,
}

impl DramType {
    /// Decodes the 4-bit `NV_PFB_FBPA_FBIO_BROADCAST_DDR_MODE` field using the exact
    /// 580.178.04 `_nv045286rm` -> `_nv045287rm` -> `_nv045288rm` -> `_nv045289rm` ->
    /// `_nv045282rm` -> `_nv045284rm` -> `_nv045283rm` table.
    #[inline]
    pub const fn from_fbio_ddr_mode(ddr_mode: u8) -> Self {
        match ddr_mode & 0x0f {
            1 => Self::Sddr3,
            3 => Self::Gddr4,
            4 => Self::Gddr5,
            6 => Self::Sddr4,
            7 => Self::Hbm2,
            8 => Self::Gddr5x,
            10 => Self::Lpddr4,
            11 => Self::Hbm1,
            12 => Self::Gddr6,
            13 => Self::Gddr6x,
            14 => Self::Hbm3,
            15 => Self::Gddr7,
            other => Self::Unknown(other),
        }
    }

    /// Corresponding `NV2080_CTRL_FB_INFO_RAM_TYPE_*` value (`ctrl2080fb.h`).
    #[inline]
    pub const fn nv2080_ram_type(self) -> u32 {
        match self {
            Self::Unknown(_) => 0x00,
            Self::Gddr4 => 0x06,
            Self::Sddr3 => 0x07,
            Self::Gddr5 => 0x08,
            Self::Sddr4 => 0x0c,
            Self::Lpddr4 => 0x0d,
            Self::Hbm1 => 0x0e,
            Self::Hbm2 => 0x0f,
            Self::Gddr5x => 0x10,
            Self::Gddr6 => 0x11,
            Self::Gddr6x => 0x12,
            Self::Hbm3 => 0x14,
            Self::Gddr7 => 0x15,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dram_type_table_matches_580_178_04_nv045288rm() {
        assert_eq!(DramType::from_fbio_ddr_mode(4), DramType::Gddr5);
        assert_eq!(DramType::Gddr5.nv2080_ram_type(), 0x08);
        assert_eq!(DramType::from_fbio_ddr_mode(7), DramType::Hbm2);
        assert_eq!(DramType::Hbm2.nv2080_ram_type(), 0x0f);
        assert_eq!(DramType::from_fbio_ddr_mode(8), DramType::Gddr5x);
        assert_eq!(DramType::Gddr5x.nv2080_ram_type(), 0x10);
        assert_eq!(DramType::from_fbio_ddr_mode(12), DramType::Gddr6);
        assert_eq!(DramType::from_fbio_ddr_mode(13), DramType::Gddr6x);
    }
}
