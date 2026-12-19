//! VRAM sizing (`LOCAL_MEMORY_RANGE`, the original041679/043988 source, not BAR1 length),
//! operator VRAM limits and the internal VRAM windows.
/// Original041679: register100ce0, ECC consumes one-sixteenth of the lower
/// range. This is addressable usable size, not a proof of trained/live memory.
pub fn usable_bytes(raw: u32) -> u64 {
    let bytes = u64::from((raw >> 4) & 0x3f) << ((raw & 15) + 20);
    if raw & (1 << 30) != 0 {
        bytes / 16 * 15
    } else {
        bytes
    }
}

/// Sizes outside 64 MiB..=4 TiB are treated as unreadable.
const VRAM_BYTES_PLAUSIBLE: core::ops::RangeInclusive<u64> = 0x0400_0000..=(1u64 << 42);

/// TU10x VRAM sizing (`_nv041679rm`): the `0x100ce0` bitfield ([`usable_bytes`]), or `None`
/// when that register is unreadable or the size is implausible.
pub fn read_vram_bytes_for_family(
    family: crate::gpu::chip_arch::ArchFamily,
    mut read32: impl FnMut(u32) -> Option<u32>,
) -> Option<u64> {
    use crate::gpu::chip_arch::ArchFamily;
    let valid = |v: u32| v != 0 && v != 0xffff_ffff && (v >> 20) != 0xbad;
    let bytes = match family {
        ArchFamily::Turing => usable_bytes(read32(0x0010_0ce0).filter(|&v| valid(v))?),
    };
    VRAM_BYTES_PLAUSIBLE.contains(&bytes).then_some(bytes)
}

/// Clamps detected physical VRAM size downward when an opt-in `vram_limit_mb` override is set
/// (`#174`: allows unlocked CMP 100-100 / CMP 170HX cards with defective upper HBM banks to clamp
/// cleanly to their verified good ceiling as a single source of truth; never exceeds `detected_bytes`).
#[inline]
pub const fn clamp_vram_bytes(detected_bytes: u64, limit_mb: u32) -> u64 {
    if limit_mb == 0 {
        return detected_bytes;
    }
    let limit_bytes = (limit_mb as u64) << 20;
    if limit_bytes < detected_bytes {
        limit_bytes
    } else {
        detected_bytes
    }
}

/// Resolves the effective VRAM limit in MiB for a PCI BDF, preferring a per-BDF entry in
/// `vram_limit_mb_map` (e.g. `"0000:41:00.0=40960,42:00.0=0"`) over the global `vram_limit_mb`.
///
/// An explicit `=0` entry disables clamping for that specific board even when a global
/// ceiling is set.
pub fn effective_vram_limit_mb_for_bdf(
    global_limit_mb: u32,
    map_spec: &[u8],
    domain: u16,
    bus: u8,
    dev: u8,
    func: u8,
) -> u32 {
    if !map_spec.is_empty() {
        crate::gpu::hbm_clock::parse_bdf_clock_override_bytes(map_spec, domain, bus, dev, func)
            .unwrap_or(global_limit_mb)
    } else {
        global_limit_mb
    }
}

/// Clamps a GSP-RM client heap end address `[heap_base, natural_last]` downward to an
/// absolute VRAM ceiling of `limit_mb` MiB (`limit_bytes - 1`) while leaving WPR2 / FRTS /
/// internal top-of-VRAM allocations intact (`#174`: single source of truth for `client_last`,
/// `Node` allocator, `FB_GET_INFO_V2`, and `NVOS32_FUNCTION_INFO`).
///
/// Returns `None` if `natural_last < heap_base` or the configured ceiling falls below
/// `heap_base` (empty client heap), so callers reject or avoid publishing an inverted range.
#[inline]
pub const fn clamp_client_heap_last(
    heap_base: u64,
    natural_last: u64,
    limit_mb: u32,
) -> Option<u64> {
    if natural_last < heap_base {
        return None;
    }
    if limit_mb == 0 {
        return Some(natural_last);
    }
    let ceiling = ((limit_mb as u64) << 20).saturating_sub(1);
    if ceiling < heap_base {
        return None;
    }
    Some(if ceiling < natural_last {
        ceiling
    } else {
        natural_last
    })
}

/// Computes the effective `vram_limit_bytes` cap for `NV2080_CTRL_CMD_FB_GET_INFO_V2`
/// `RAM_SIZE` patching on GSP-RM GPUs: returns `0` when no limit is configured (`limit_mb == 0`)
/// or physical framebuffer size is unknown, and otherwise bounds `limit_mb << 20` by the physical
/// framebuffer size (`physical_fb_bytes`) so an oversized limit neither inflates `RAM_SIZE` past
/// installed VRAM nor lowers a valid firmware `RAM_SIZE` to the smaller client-heap size.
#[inline]
pub const fn effective_vram_limit_bytes(physical_fb_bytes: u64, limit_mb: u32) -> u64 {
    if limit_mb == 0 || physical_fb_bytes == 0 {
        return 0;
    }
    let configured = (limit_mb as u64) << 20;
    if configured < physical_fb_bytes {
        configured
    } else {
        physical_fb_bytes
    }
}

/// Default size of the GV100 top-of-VRAM region (internal allocator window plus the top 48 MiB
/// placement/PMU/WPR guard), in MiB.
pub const GV100_INTERNAL_RESERVE_MB_DEFAULT: u32 = 512;
/// Lower bound for the internal VRAM reserve: 48 MiB top guard + 16 MiB PT reserve + bring-up/runtime headroom.
pub const GV100_INTERNAL_RESERVE_MB_MIN: u32 = 192;
/// Upper bound for the internal VRAM reserve.
pub const GV100_INTERNAL_RESERVE_MB_MAX: u32 = 1024;

/// Maps a requested internal VRAM reserve to the effective reserve in MiB:
/// `0` selects the default, anything else is clamped to `[MIN, MAX]` and rounded up to an
/// even MiB so the user heap ends on a 2 MiB boundary whenever `vram_usable` is 2 MiB-aligned
/// (BAR1 identity map uses 2 MiB pages).
#[inline]
pub const fn clamp_gv100_internal_reserve_mb(mb: u32) -> u32 {
    if mb == 0 {
        return GV100_INTERNAL_RESERVE_MB_DEFAULT;
    }
    let mb = if mb < GV100_INTERNAL_RESERVE_MB_MIN {
        GV100_INTERNAL_RESERVE_MB_MIN
    } else if mb > GV100_INTERNAL_RESERVE_MB_MAX {
        GV100_INTERNAL_RESERVE_MB_MAX
    } else {
        mb
    };
    (mb + 1) & !1
}

/// Computes `(vram_cursor, vram_floor, video_last)` for a GV100-class VRAM ceiling:
/// - `vram_usable == 0` (unprobed fallback): assumes 32 GiB (`0x8_0000_0000`).
/// - `vram_usable >= 1 GiB`: reserves top 48 MiB (`0x0300_0000`) for placement/PMU/WPR,
///   places the internal downward allocator in `[top - reserve .. top - 48 MiB)`, and
///   exposes `[0 .. top - reserve)` as the RM user video heap (`reserve` = 512 MiB here).
/// - `0 < vram_usable < 1 GiB` (e.g. a small `vram_limit_mb` clamp): scales the reserved
///   headroom and internal window proportionally inside `[0, vram_usable)` so neither the
///   allocator window nor `video_last` ever exceeds the clamped limit.
#[inline]
pub const fn gv100_vram_window(vram_usable: u64) -> (u64, u64, u64) {
    gv100_vram_window_with_reserve(vram_usable, GV100_INTERNAL_RESERVE_MB_DEFAULT)
}

/// Same as [`gv100_vram_window`] with a configurable reserve (passed
/// through [`clamp_gv100_internal_reserve_mb`]). Sub-1 GiB ceilings ignore the parameter. The
/// reserve is additionally capped at `vram_usable / 2` (aligned down to 2 MiB) so `floor > 0`
/// and `floor < cursor`.
#[inline]
pub const fn gv100_vram_window_with_reserve(vram_usable: u64, reserve_mb: u32) -> (u64, u64, u64) {
    let reserve = (clamp_gv100_internal_reserve_mb(reserve_mb) as u64) << 20;
    if vram_usable == 0 {
        let top = 0x8_0000_0000u64;
        let cursor = top - 0x0300_0000;
        let floor = top - reserve;
        return (cursor, floor, floor - 1);
    }
    if vram_usable >= 0x4000_0000 {
        let half = (vram_usable / 2) & !0x1f_ffff;
        let reserve = if reserve > half { half } else { reserve };
        let cursor = vram_usable - 0x0300_0000;
        let floor = vram_usable - reserve;
        return (cursor, floor, floor - 1);
    }
    let top = vram_usable & !0xfff;
    let reserve_top = (top / 16) & !0xfff;
    let engine_span = (top / 4) & !0xfff;
    let cursor = top.saturating_sub(reserve_top);
    let floor = cursor.saturating_sub(engine_span);
    (cursor, floor, floor.saturating_sub(1))
}

/// Computes `(vram_cursor, vram_floor, video_last)` for Maxwell/Pascal legacy pre-GSP GPUs:
/// - `vram_bytes == 0` (unprobed fallback): assumes 16 GiB (`0x4_0000_0000`).
/// - `vram_bytes >= 512 MiB`: reserves `min(total / 8, 512 MiB)` at top with a 48 MiB top guard.
/// - `0 < vram_bytes < 512 MiB` (small `vram_limit_mb` / `vram_limit_map` clamp): scales the
///   reserved region (`total / 8`) and top guard (`reserved / 4`) strictly inside `[0, vram_bytes)`
///   so `video_last < vram_floor <= vram_cursor <= vram_bytes` always holds.
#[inline]
pub const fn legacy_vram_window(vram_bytes: u64) -> (u64, u64, u64) {
    if vram_bytes == 0 {
        let top = 16 * 1024 * 1024 * 1024u64;
        let floor = top - 512 * 1024 * 1024;
        let cursor = top - 48 * 1024 * 1024;
        return (cursor, floor, floor - 1);
    }
    if vram_bytes >= 512 * 1024 * 1024 {
        let reserved = if vram_bytes / 8 < 512 * 1024 * 1024 {
            (vram_bytes / 8) & !0xfff
        } else {
            512 * 1024 * 1024
        };
        let floor = vram_bytes.saturating_sub(reserved);
        let cursor = vram_bytes.saturating_sub(48 * 1024 * 1024);
        return (cursor, floor, floor.saturating_sub(1));
    }
    let top = vram_bytes & !0xfff;
    let reserved = (top / 8) & !0xfff;
    let floor = top.saturating_sub(reserved);
    let top_guard = (reserved / 4) & !0xfff;
    let cursor = top.saturating_sub(top_guard);
    (cursor, floor, floor.saturating_sub(1))
}

#[test]
fn ph400_cstatus_decode_matches_r580_cold_post_and_pre_devinit_observation() {
    use crate::gpu::chip_arch::ArchFamily;

    // Owner PH400 field evidence: after VFIO reset + R580 cold init the working
    // driver reads CSTATUS (0x100ce0) as 0x209 on the 16 GiB P100. Base 32,
    // exponent 9: 32 << 29 == 16 GiB, ECC bit (30) clear.
    assert_eq!(usable_bytes(0x209), 16 * 1024 * 1024 * 1024);
    // Same board with ECC enabled (bit 30) reserves one sixteenth: 15 GiB.
    assert_eq!(usable_bytes(0x4000_0209), 15 * 1024 * 1024 * 1024);
    assert_eq!(
        read_vram_bytes_for_family(ArchFamily::Turing, |reg| (reg == 0x100ce0).then_some(0x209)),
        Some(16 * 1024 * 1024 * 1024)
    );
    // nvdriver's observed pre-DEVINIT cold read: CSTATUS zero. This must reject
    // VRAM admission, never fall through to a synthetic size.
    assert_eq!(
        read_vram_bytes_for_family(ArchFamily::Turing, |reg| (reg == 0x100ce0).then_some(0)),
        None
    );
    // A lost BAR0 must reject admission as well.
    assert_eq!(
        read_vram_bytes_for_family(ArchFamily::Turing, |_| Some(u32::MAX)),
        None
    );
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    mod original {
        include!("vram_size_vectors.rs");
    }
    #[test]
    fn complete_register_size_fields_match_original_instructions() {
        for &(raw, expected) in original::VECTORS {
            assert_eq!(usable_bytes(raw), expected);
        }
    }

    #[test]
    fn clamp_vram_bytes_preserves_unlocked_cmp_and_clamps_downward_only() {
        use crate::gpu::chip_arch::ArchFamily;

        let g12 = 12u64 << 30;
        let g22 = 22u64 << 30;
        let g40 = 40u64 << 30;
        let g64 = 64u64 << 30;
        let g80 = 80u64 << 30;
        // 0 = unclamped (preserves full 12 GiB CMP 100-100 / 22 GiB 2080 Ti / 64 GiB CMP 170HX).
        assert_eq!(clamp_vram_bytes(g12, 0), g12);
        assert_eq!(clamp_vram_bytes(g22, 0), g22);
        assert_eq!(clamp_vram_bytes(g64, 0), g64);
        // Clamps 80 GiB CMP 170HX safely down to 40 GiB (40960 MiB), and 12 GiB CMP 100-100 to 11264 MiB.
        assert_eq!(clamp_vram_bytes(g80, 40960), g40);
        assert_eq!(clamp_vram_bytes(g12, 11264), 11264u64 << 20);
        // Never exceeds physical detected VRAM.
        assert_eq!(clamp_vram_bytes(g12, 65536), g12);

        // Live hardware register detection for a 22 GiB RTX 2080 Ti (TU102) has zero SKU caps.
        // 22 GiB = 22 << (10 + 20) -> base=22 (0x16 << 4), range=10.
        let raw_22g_100ce0 = (22u32 << 4) | 10u32;
        assert_eq!(
            read_vram_bytes_for_family(ArchFamily::Turing, |r| (r == 0x10_0ce0)
                .then_some(raw_22g_100ce0)),
            Some(g22)
        );
        // Unreadable or PRI-error 0x100ce0 is no size.
        assert_eq!(
            read_vram_bytes_for_family(ArchFamily::Turing, |r| (r == 0x10_0ce0)
                .then_some(0xbadf_5040)),
            None
        );

        // Per-BDF vram_limit_mb_map overrides global ceiling and supports explicit =0 unclamped.
        let map = b"0000:41:00.0=40960,42:00.0=0,43:00.0=11264";
        assert_eq!(
            effective_vram_limit_mb_for_bdf(32768, map, 0, 0x41, 0, 0),
            40960
        );
        assert_eq!(
            effective_vram_limit_mb_for_bdf(32768, map, 0, 0x42, 0, 0),
            0
        );
        assert_eq!(
            effective_vram_limit_mb_for_bdf(32768, map, 0, 0x43, 0, 0),
            11264
        );
        assert_eq!(
            effective_vram_limit_mb_for_bdf(32768, map, 0, 0x44, 0, 0),
            32768
        );

        // GSP-RM client_last clamping uses limit_bytes - 1 as an absolute VRAM ceiling,
        // keeps WPR2/internal top intact, and returns None when the ceiling falls below heap_base.
        let heap_base = 0x20_0000u64;
        let natural_last = (63u64 << 30) - 1;
        assert_eq!(
            clamp_client_heap_last(heap_base, natural_last, 0),
            Some(natural_last)
        );
        assert_eq!(
            clamp_client_heap_last(heap_base, natural_last, 40960),
            Some((40960u64 << 20) - 1)
        );
        // Limits whose absolute ceiling falls below heap_base (2 MiB) yield an empty heap (None).
        assert_eq!(clamp_client_heap_last(heap_base, natural_last, 1), None);
        assert_eq!(clamp_client_heap_last(heap_base, natural_last, 2), None);
        assert_eq!(
            clamp_client_heap_last(heap_base, natural_last, 3),
            Some((3u64 << 20) - 1)
        );
        // Clamping above natural_last never expands past GSP-reserved top-of-VRAM.
        assert_eq!(
            clamp_client_heap_last(heap_base, natural_last, 81920),
            Some(natural_last)
        );

        // gv100_vram_window keeps cursor/floor/video_last within [0, clamped_vram) even for
        // sub-1 GiB limits instead of falling back to 32 GiB.
        assert_eq!(
            gv100_vram_window(0),
            (0x7_fd00_0000, 0x7_e000_0000, 0x7_dfff_ffff)
        );
        assert_eq!(
            gv100_vram_window(16u64 << 30),
            (0x3_fd00_0000, 0x3_e000_0000, 0x3_dfff_ffff)
        );
        // Default reserve is bit-identical to the historical window; other values move only floor.
        assert_eq!(
            gv100_vram_window_with_reserve(32u64 << 30, 0),
            gv100_vram_window(32u64 << 30)
        );
        assert_eq!(
            gv100_vram_window_with_reserve(32u64 << 30, 256),
            (0x7_fd00_0000, 0x7_f000_0000, 0x7_efff_ffff)
        );
        assert_eq!(
            gv100_vram_window_with_reserve(0, 256),
            (0x7_fd00_0000, 0x7_f000_0000, 0x7_efff_ffff)
        );
        // Clamp: below MIN -> 192, above MAX -> 1024, odd -> next even, 0 -> 512.
        assert_eq!(clamp_gv100_internal_reserve_mb(0), 512);
        assert_eq!(clamp_gv100_internal_reserve_mb(1), 192);
        assert_eq!(clamp_gv100_internal_reserve_mb(257), 258);
        assert_eq!(clamp_gv100_internal_reserve_mb(u32::MAX), 1024);
        // Boundary sizes never underflow and keep video_last < floor < cursor < limit.
        for usable in [1u64 << 30, 2 << 30, 16 << 30, 32 << 30, 80 << 30] {
            for mb in [0u32, 1, 192, 256, 512, 1024, u32::MAX] {
                let (cursor, floor, video_last) = gv100_vram_window_with_reserve(usable, mb);
                assert!(video_last < floor && floor < cursor && cursor < usable);
                assert_eq!(floor % (2 << 20), 0);
            }
        }
        // Odd-MiB vram_limit_mb ceilings still keep strict ordering without underflow.
        for odd_mb in [1025u64, 1501] {
            let usable = odd_mb << 20;
            for mb in [0u32, 192, 256, 512, 1024] {
                let (cursor, floor, video_last) = gv100_vram_window_with_reserve(usable, mb);
                assert!(video_last < floor && floor < cursor && cursor < usable);
            }
        }
        // Sub-1 GiB clamps ignore the parameter.
        assert_eq!(
            gv100_vram_window_with_reserve(512 << 20, 1024),
            gv100_vram_window(512 << 20)
        );
        for small_mb in [16u64, 64, 256, 512, 768] {
            let limit = small_mb << 20;
            let (cursor, floor, video_last) = gv100_vram_window(limit);
            assert!(video_last < floor, "small_mb={small_mb}");
            assert!(floor < cursor, "small_mb={small_mb}");
            assert!(cursor < limit, "small_mb={small_mb}");
        }

        // legacy_vram_window preserves small clamped limits (< 256 MiB / < 512 MiB) instead of
        // jumping up to 16 GiB, keeping video_last < floor < cursor < limit.
        assert_eq!(
            legacy_vram_window(0),
            (
                (16u64 << 30) - (48 << 20),
                (16u64 << 30) - (512 << 20),
                (16u64 << 30) - (512 << 20) - 1,
            )
        );
        for mb in [16u64, 64, 128, 256, 512, 4096] {
            let limit = mb << 20;
            let (cursor, floor, video_last) = legacy_vram_window(limit);
            assert!(video_last < floor, "legacy mb={mb}");
            assert!(floor < cursor, "legacy mb={mb}");
            assert!(cursor < limit, "legacy mb={mb}");
        }
    }
}
