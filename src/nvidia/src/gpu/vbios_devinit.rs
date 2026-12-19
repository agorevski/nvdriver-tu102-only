//! InfoROM object parsers (`_nv036917rm`, `_nv037381rm`, `_nv013828rm` and their
//! object-specific callees) shared by the InfoROM readers (`inforom_spi`,
//! `gp100_inforom`) and the RM controls that report InfoROM contents.
use nv_rs_abi::NvStatus;

// ---------------------------------------------------------------------------
// InfoROM Parser Suite (`_nv036917rm`, `_nv037381rm`, `_nv013828rm`,
// `_nv013819rm`, `_nv013760rm`, `_nv037086rm`, `_nv037346rm`, `_nv037098rm`,
// `_nv037182rm`, `_nv037183rm`, `_nv037249rm`)
// ---------------------------------------------------------------------------

/// InfoROM object header (`"3s2bwb"`, 8 bytes) parsed by `_nv037095rm` / `_nv013828rm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomObjectHeader {
    pub object_type: [u8; 3],
    pub version: u8,
    pub subversion: u8,
    pub size: u16,
    pub checksum: u8,
}

/// InfoROM `ROM` / `RFR` / `ROX` directory entry (`_nv013760rm`: 5 bytes each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomDirEntry {
    pub object_type: [u8; 3],
    pub offset: u16,
}

/// Decoded InfoROM `ROM` root filesystem directory (`_nv013760rm`: max 19 entries).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomDirectory {
    pub header: InfoRomObjectHeader,
    pub count: u8,
    pub entries: [InfoRomDirEntry; 19],
}

/// Decoded InfoROM `IMG` object (`"3s2bwb16b4w32b"`, 64 bytes, `_nv037086rm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomImg {
    pub header: InfoRomObjectHeader,
    pub version_str: [u8; 16],
    pub flags: [u16; 4],
}

/// Decoded InfoROM `OBD` board info object (`"3s2bwbd116b"` 128B / `"3s2bwbd111b3d89b"` 224B, `_nv037346rm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomObd {
    pub header: InfoRomObjectHeader,
    pub build_date: u32,
    pub marketing_name: [u8; 24],
    pub serial_number: [u8; 16],
    pub part_number: [u8; 20],
}

/// Decoded InfoROM `OEM` object (`"3s2bwb504b"`, 512 bytes, `_nv037346rm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomOem {
    pub header: InfoRomObjectHeader,
    /// First 64 bytes of OEM info payload (full 504B stays in caller buffer to keep stack small).
    pub oem_info_prefix: [u8; 64],
    pub payload_len: u16,
}

/// Decoded InfoROM `ECC` object (v3 / v5 / v6 aggregate SBE/DBE counts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomEcc {
    pub header: InfoRomObjectHeader,
    pub sbe_total: u64,
    pub dbe_total: u64,
}

/// Decoded InfoROM `RRL` row-remapper log summary (`_nv037182rm` / `_nv037183rm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomRrl {
    pub header: InfoRomObjectHeader,
    pub flags: u32,
    /// Clamped to `0x200` when `(raw_max - 1) > 0x1ff` per `_nv037182rm` / `_nv037183rm`.
    pub max_entry_count: u32,
    pub valid_entries: u32,
}

/// Decoded InfoROM `PBL` page-blacklist summary (v2.00 / v2.01 / v3.00).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomPbl {
    pub header: InfoRomObjectHeader,
    pub page_size_log2: u8,
    pub retired_count: u8,
    pub max_entries: u16,
    /// Up to 8 first retired page addresses for quick inspection.
    pub sample_pages: [u64; 8],
}

/// Decoded InfoROM `PWR` power/TGP limits object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomPwr {
    pub header: InfoRomObjectHeader,
    pub rated_tgp_mw: u32,
    pub max_tgp_mw: u32,
    pub min_tgp_mw: u32,
}

/// Decoded InfoROM `SEN` / `EEN` / `DEN` thermal/enablement sensor object (`"3s2bwb26d"`, 112B, `_nv037353rm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomSen {
    pub header: InfoRomObjectHeader,
    /// Odd-parity bit computed by `_nv037098rm` over the 26-dword array.
    pub parity_enabled: bool,
    pub first_nonzero_word: u32,
}

/// Decoded InfoROM `GXI` GSP/InfoROM metadata object (`_nv037249rm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoRomGxi {
    pub header: InfoRomObjectHeader,
    pub activation_state: u8,
    pub metadata_len: u16,
}

/// Exact `inforomCalculateChecksum` (`_nv037353rm` / `_nv013819rm`): two's-complement 8-bit byte sum.
pub fn inforom_calculate_checksum(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    0u8.wrapping_sub(sum)
}

/// Verifies an InfoROM object's byte-sum checksum (8-bit sum of all bytes == 0).
pub fn inforom_verify_checksum(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |acc, &b| acc.wrapping_add(b)) == 0
}

/// Exact `_nv013819rm` (`0x68de8b0`): validates a 128-byte InfoROM RFR/ROX filesystem block
/// (16-byte block header + 112-byte payload). If bit 3 of `header[0]` is set, checksum is skipped.
/// Otherwise sums all 127 bytes excluding `header[8]` and checks `header[8] == 0u8.wrapping_sub(sum)`.
pub fn inforom_validate_rfr_block(header: &[u8; 16], payload: &[u8; 0x70]) -> NvStatus {
    if ((header[0] >> 3) & 1) != 0 {
        return NvStatus::OK;
    }
    let mut sum = 0u8;
    for (i, &b) in header.iter().enumerate() {
        if i != 8 {
            sum = sum.wrapping_add(b);
        }
    }
    for &b in payload.iter() {
        sum = sum.wrapping_add(b);
    }
    if header[8] == 0u8.wrapping_sub(sum) {
        NvStatus::OK
    } else {
        NvStatus(0x25) // NV_ERR_INVALID_DATA
    }
}

/// Exact `_nv013828rm` (`0x68e20c0`): validates expected 3-byte object type and packed size
/// against the raw 8-byte InfoROM object header.
pub fn inforom_validate_object_header(
    expected_type: &[u8; 3],
    expected_size: u16,
    packed: &[u8],
) -> NvStatus {
    if packed.len() < 8 {
        return NvStatus(0x25);
    }
    let actual_size = u16::from_le_bytes([packed[5], packed[6]]);
    if actual_size != expected_size {
        return NvStatus(0x25);
    }
    if packed[0] != expected_type[0]
        || packed[1] != expected_type[1]
        || packed[2] != expected_type[2]
    {
        return NvStatus(0x25);
    }
    NvStatus::OK
}

/// Exact `_nv036917rm` (`0x68e1890`): `inforomCalcPackedObjectSize(fmt)`.
/// Returns `0` on invalid format character or odd `'n'` nibble count.
pub fn inforom_packed_object_size(fmt: &[u8]) -> u32 {
    let mut i = 0usize;
    let mut total = 0u32;
    while i < fmt.len() && fmt[i] != 0 {
        let has_digits = fmt[i].is_ascii_digit();
        let mut count = 0u32;
        if has_digits {
            while i < fmt.len() && fmt[i].is_ascii_digit() {
                count = count
                    .wrapping_mul(10)
                    .wrapping_add(u32::from(fmt[i] - b'0'));
                i += 1;
            }
            if (count as u16) == 0 {
                count = 1;
            }
        } else {
            count = 1;
        }
        if i >= fmt.len() || fmt[i] == 0 {
            return 0;
        }
        let ch = fmt[i];
        i += 1;
        match ch {
            b's' | b'b' | b'x' => total = total.wrapping_add(count),
            b'w' => total = total.wrapping_add(count.wrapping_mul(2)),
            b't' => total = total.wrapping_add(count.wrapping_mul(3)),
            b'd' => total = total.wrapping_add(count.wrapping_mul(4)),
            b'q' => total = total.wrapping_add(count.wrapping_mul(8)),
            b'n' => {
                if !has_digits || (count & 1) != 0 {
                    return 0;
                }
                total = total.wrapping_add(u32::from((count as u16) >> 1));
            }
            _ => return 0,
        }
    }
    total
}

/// Exact `_nv037381rm` (`0x68e1af0`): `inforomUnpackObject(fmt, packed, unpacked)`.
/// Returns `Ok(bytes_written)` on success or `Err(NvStatus(0x44))` on format/bounds error.
pub fn inforom_unpack_object(fmt: &[u8], packed: &[u8], out: &mut [u8]) -> Result<usize, NvStatus> {
    let mut fi = 0usize;
    let mut pi = 0usize;
    let mut oi = 0usize;
    while fi < fmt.len() && fmt[fi] != 0 {
        let mut count = 1u16;
        if fmt[fi].is_ascii_digit() {
            let mut acc = 0u16;
            while fi < fmt.len() && fmt[fi].is_ascii_digit() {
                acc = acc.wrapping_mul(10).wrapping_add(u16::from(fmt[fi] - b'0'));
                fi += 1;
            }
            count = if acc == 0 { 1 } else { acc };
        }
        if fi >= fmt.len() || fmt[fi] == 0 {
            return Err(NvStatus(0x44));
        }
        let ch = fmt[fi];
        fi += 1;
        match ch {
            b'x' => {
                let n = count as usize;
                let src = packed.get(pi..pi + n).ok_or(NvStatus(0x44))?;
                let adv = (n + 3) & !3;
                if oi + adv > out.len() {
                    return Err(NvStatus(0x44));
                }
                crate::le::idx::copy(&mut out[oi..oi + n], src);
                pi += n;
                oi += adv;
            }
            b'n' => {
                if (count & 1) != 0 {
                    return Err(NvStatus(0x44));
                }
                let mut rem = count;
                while rem > 0 {
                    let b = *packed.get(pi).ok_or(NvStatus(0x44))?;
                    pi += 1;
                    if oi + 8 > out.len() {
                        return Err(NvStatus(0x44));
                    }
                    out[oi..oi + 4].copy_from_slice(&u32::from(b & 0xf).to_le_bytes());
                    out[oi + 4..oi + 8].copy_from_slice(&u32::from(b >> 4).to_le_bytes());
                    oi += 8;
                    rem -= 2;
                }
            }
            b's' | b'b' | b'w' | b't' | b'd' | b'q' => {
                for _ in 0..count {
                    match ch {
                        b's' => {
                            let b = *packed.get(pi).ok_or(NvStatus(0x44))?;
                            pi += 1;
                            if oi + 4 > out.len() {
                                return Err(NvStatus(0x44));
                            }
                            let v = (b as i8) as i32 as u32;
                            out[oi..oi + 4].copy_from_slice(&v.to_le_bytes());
                            oi += 4;
                        }
                        b'b' => {
                            let b = *packed.get(pi).ok_or(NvStatus(0x44))?;
                            pi += 1;
                            if oi + 4 > out.len() {
                                return Err(NvStatus(0x44));
                            }
                            out[oi..oi + 4].copy_from_slice(&u32::from(b).to_le_bytes());
                            oi += 4;
                        }
                        b'w' => {
                            let s = packed.get(pi..pi + 2).ok_or(NvStatus(0x44))?;
                            pi += 2;
                            if oi + 4 > out.len() {
                                return Err(NvStatus(0x44));
                            }
                            let v = u32::from(u16::from_le_bytes([s[0], s[1]]));
                            out[oi..oi + 4].copy_from_slice(&v.to_le_bytes());
                            oi += 4;
                        }
                        b't' => {
                            let s = packed.get(pi..pi + 3).ok_or(NvStatus(0x44))?;
                            pi += 3;
                            if oi + 4 > out.len() {
                                return Err(NvStatus(0x44));
                            }
                            let v =
                                u32::from(s[0]) | (u32::from(s[1]) << 8) | (u32::from(s[2]) << 16);
                            out[oi..oi + 4].copy_from_slice(&v.to_le_bytes());
                            oi += 4;
                        }
                        b'd' => {
                            let s = packed.get(pi..pi + 4).ok_or(NvStatus(0x44))?;
                            pi += 4;
                            if oi + 4 > out.len() {
                                return Err(NvStatus(0x44));
                            }
                            out[oi..oi + 4].copy_from_slice(s);
                            oi += 4;
                        }
                        b'q' => {
                            let s = packed.get(pi..pi + 8).ok_or(NvStatus(0x44))?;
                            pi += 8;
                            if oi + 8 > out.len() {
                                return Err(NvStatus(0x44));
                            }
                            out[oi..oi + 8].copy_from_slice(s);
                            oi += 8;
                        }
                        _ => unreachable!(),
                    }
                }
            }
            _ => return Err(NvStatus(0x44)),
        }
    }
    Ok(oi)
}

/// Exact `_nv037098rm` (`0x68e10f0`): scans `words` for the first non-zero 32-bit word and
/// returns `popcount(word) & 1 != 0` (used for `SEN`/`EEN`/`DEN` InfoROM objects).
pub fn inforom_first_nonzero_parity(words: &[u32]) -> bool {
    for &w in words {
        if w != 0 {
            return (w.count_ones() & 1) != 0;
        }
    }
    false
}

/// Parses an 8-byte InfoROM object header, optionally verifying the inner object
/// checksum byte. Flat-ROM callers must pass `verify_checksum = true`; GP100
/// block-FS callers already verify per-block checksums and pass `false` because
/// the block-FS format does not maintain the inner object checksum byte.
fn parse_inforom_header_with_checksum(
    raw: &[u8],
    verify_checksum: bool,
) -> Result<InfoRomObjectHeader, NvStatus> {
    if raw.len() < 8 {
        return Err(NvStatus(0x25));
    }
    let size = crate::le::idx::u16(raw, 5);
    if (size as usize) < 8 || (size as usize) > raw.len() {
        return Err(NvStatus(0x25));
    }
    if verify_checksum && !inforom_verify_checksum(&raw[..size as usize]) {
        return Err(NvStatus(0x25));
    }
    Ok(InfoRomObjectHeader {
        object_type: [raw[0], raw[1], raw[2]],
        version: raw[3],
        subversion: raw[4],
        size,
        checksum: raw[7],
    })
}

/// Parses and checksum-validates an 8-byte InfoROM object header.
pub fn parse_inforom_header(raw: &[u8]) -> Result<InfoRomObjectHeader, NvStatus> {
    parse_inforom_header_with_checksum(raw, true)
}

/// Parses an InfoROM `ROM` / `RFR` / `ROX` root directory object (`_nv013760rm`).
pub fn parse_inforom_directory(raw: &[u8]) -> Result<InfoRomDirectory, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if &header.object_type != b"ROM"
        && &header.object_type != b"RFR"
        && &header.object_type != b"ROX"
    {
        return Err(NvStatus(0x25));
    }
    let max_slots = match header.size {
        0x40 => 10usize,
        0x70 => 19usize,
        _ => return Err(NvStatus(0x25)),
    };
    let mut entries = [InfoRomDirEntry {
        object_type: [0; 3],
        offset: 0,
    }; 19];
    let mut count = 0usize;
    for slot in 0..max_slots {
        let off = 0xe + slot * 5;
        let b0 = raw[off];
        let b1 = raw[off + 1];
        let b2 = raw[off + 2];
        let is_zero = b0 == 0 && b1 == 0 && b2 == 0;
        let is_erased = (b0 & b1 & b2) == 0xff;
        if !is_zero && !is_erased {
            entries[count] = InfoRomDirEntry {
                object_type: [b0, b1, b2],
                offset: u16::from_le_bytes([raw[off + 3], raw[off + 4]]),
            };
            count += 1;
        }
    }
    Ok(InfoRomDirectory {
        header,
        count: count as u8,
        entries,
    })
}

/// Parses an InfoROM `IMG` object (`"3s2bwb16b4w32b"`, 64 bytes, `_nv037086rm`).
pub fn parse_inforom_img(raw: &[u8]) -> Result<InfoRomImg, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if inforom_validate_object_header(b"IMG", 64, raw) != NvStatus::OK {
        return Err(NvStatus(0x25));
    }
    let mut version_str = [0u8; 16];
    crate::le::idx::copy(&mut version_str, &raw[8..24]);
    let flags = [
        u16::from_le_bytes([raw[24], raw[25]]),
        u16::from_le_bytes([raw[26], raw[27]]),
        u16::from_le_bytes([raw[28], raw[29]]),
        u16::from_le_bytes([raw[30], raw[31]]),
    ];
    Ok(InfoRomImg {
        header,
        version_str,
        flags,
    })
}

/// Parses an InfoROM `OBD` board info object (`"3s2bwbd116b"` 128B or `"3s2bwbd111b3d89b"` 224B).
pub fn parse_inforom_obd(raw: &[u8]) -> Result<InfoRomObd, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if &header.object_type != b"OBD" || header.size < 128 {
        return Err(NvStatus(0x25));
    }
    let build_date = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    let mut marketing_name = [0u8; 24];
    let mut serial_number = [0u8; 16];
    let mut part_number = [0u8; 20];
    crate::le::idx::copy(&mut marketing_name, &raw[12..36]);
    crate::le::idx::copy(&mut serial_number, &raw[36..52]);
    crate::le::idx::copy(&mut part_number, &raw[52..72]);
    Ok(InfoRomObd {
        header,
        build_date,
        marketing_name,
        serial_number,
        part_number,
    })
}

/// Parses an InfoROM `OEM` object (`"3s2bwb504b"`, 512 bytes, `_nv037346rm`).
pub fn parse_inforom_oem(raw: &[u8]) -> Result<InfoRomOem, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if inforom_validate_object_header(b"OEM", 512, raw) != NvStatus::OK {
        return Err(NvStatus(0x25));
    }
    let mut oem_info_prefix = [0u8; 64];
    crate::le::idx::copy(&mut oem_info_prefix, &raw[8..72]);
    Ok(InfoRomOem {
        header,
        oem_info_prefix,
        payload_len: 504,
    })
}

/// Parses an InfoROM `ECC` object (v3 / v5 / v6 aggregate SBE/DBE counts).
pub fn parse_inforom_ecc(raw: &[u8]) -> Result<InfoRomEcc, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if &header.object_type != b"ECC" || header.size < 24 {
        return Err(NvStatus(0x25));
    }
    let (sbe_total, dbe_total) = match header.version {
        3 => {
            let sbe = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as u64;
            let dbe = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]) as u64;
            (sbe, dbe)
        }
        5 | 6 => {
            let sbe = u64::from_le_bytes([
                raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
            ]);
            let dbe = u64::from_le_bytes([
                raw[16], raw[17], raw[18], raw[19], raw[20], raw[21], raw[22], raw[23],
            ]);
            (sbe, dbe)
        }
        _ => return Err(NvStatus(0x56)), // NV_ERR_NOT_SUPPORTED
    };
    Ok(InfoRomEcc {
        header,
        sbe_total,
        dbe_total,
    })
}

/// Parses an InfoROM `RRL` row-remapper log object (`_nv037182rm` / `_nv037183rm`).
pub fn parse_inforom_rrl(raw: &[u8]) -> Result<InfoRomRrl, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if &header.object_type != b"RRL" || header.size < 20 {
        return Err(NvStatus(0x25));
    }
    let flags = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    let raw_max = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
    let max_entry_count = if raw_max.wrapping_sub(1) > 0x1ff {
        0x200
    } else {
        raw_max
    };
    let valid_entries = u32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]);
    Ok(InfoRomRrl {
        header,
        flags,
        max_entry_count,
        valid_entries,
    })
}

/// Maximum number of retired pages in an InfoROM `PBL` v2.00 / v3.00 object (`_nv037253rm`).
pub const INFOROM_PBL_MAX_ENTRIES: usize = 64;

/// Decodes all retired-page entries from a raw InfoROM `PBL` object using the exact
/// stock 580.178.04 `_nv037253rm` / `_nv057676rm` packed layout:
/// - v2.00 (`"3s2bwb3b128q5b"`, 1040 B): 64 × `u64` ECC-on at `+11`, 64 × `u64` ECC-off at `+523`
/// - v2.01 (`"3s2bwb3b40q5b"`, 336 B): 20 × `u64` ECC-on at `+11`, 20 × `u64` ECC-off at `+171`
/// - v3.00 (`"3s2bwb3b128q64d1b"`, 1292 B): 64 × `u64` ECC-on at `+11`, 64 × `u64` ECC-off at `+523`
///
/// Each output entry in `out_ecc_on` / `out_ecc_off` is the 28-bit 4 KiB page frame number
/// (`low32 & 0x0fff_ffff`; physical VRAM byte address = `pfn << 12`), and `out_sources[i]`
/// holds bits `[31:29]` of the ECC-off low word (retirement cause: SBE/DBE).
pub fn parse_inforom_pbl_entries(
    raw: &[u8],
    out_ecc_on: &mut [u32; INFOROM_PBL_MAX_ENTRIES],
    out_ecc_off: &mut [u32; INFOROM_PBL_MAX_ENTRIES],
    out_sources: &mut [u8; INFOROM_PBL_MAX_ENTRIES],
) -> Result<(InfoRomObjectHeader, usize), NvStatus> {
    parse_inforom_pbl_entries_with_checksum(raw, true, out_ecc_on, out_ecc_off, out_sources)
}

/// Like [`parse_inforom_pbl_entries`], but allows callers that already validated
/// per-block checksums (GP100/GV100 block-FS InfoROM) to skip the inner object
/// checksum byte, which the block-FS format does not maintain.
pub fn parse_inforom_pbl_entries_with_checksum(
    raw: &[u8],
    verify_checksum: bool,
    out_ecc_on: &mut [u32; INFOROM_PBL_MAX_ENTRIES],
    out_ecc_off: &mut [u32; INFOROM_PBL_MAX_ENTRIES],
    out_sources: &mut [u8; INFOROM_PBL_MAX_ENTRIES],
) -> Result<(InfoRomObjectHeader, usize), NvStatus> {
    let header = parse_inforom_header_with_checksum(raw, verify_checksum)?;
    if !crate::le::idx::eq(&header.object_type, b"PBL") || header.size < 16 {
        return Err(NvStatus(0x25));
    }
    let (array_slots, max_valid) = match (header.version, header.subversion) {
        (2, 0) => (64usize, 64usize),
        (2, 1) => (20usize, 20usize),
        (3, 0) => {
            let v3_cap = usize::from(raw[10]);
            let eff_cap = if v3_cap == 0 || v3_cap > 64 {
                64
            } else {
                v3_cap
            };
            (64usize, eff_cap)
        }
        _ => return Err(NvStatus(0x56)),
    };
    let ecc_on_base = 11usize;
    let ecc_off_base = ecc_on_base + array_slots * 8;
    let count = usize::from(raw[9])
        .min(max_valid)
        .min(INFOROM_PBL_MAX_ENTRIES);
    let mut valid = 0usize;
    let mut i = 0usize;
    while i < count {
        let on_off = ecc_on_base + i * 8;
        let off_off = ecc_off_base + i * 8;
        if off_off + 8 > raw.len() {
            break;
        }
        let on_lo = crate::le::idx::u32(raw, on_off);
        let off_lo = crate::le::idx::u32(raw, off_off);
        out_ecc_on[valid] = on_lo & 0x0fff_ffff;
        out_ecc_off[valid] = off_lo & 0x0fff_ffff;
        out_sources[valid] = (off_lo >> 29) as u8;
        valid += 1;
        i += 1;
    }
    Ok((header, valid))
}

/// Parses an InfoROM `PBL` page-blacklist object (v2.00 `"3s2bwb3b128q5b"`,
/// v2.01 `"3s2bwb3b40q5b"`, v3.00 `"3s2bwb3b128q64d1b"`).
pub fn parse_inforom_pbl(raw: &[u8]) -> Result<InfoRomPbl, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if &header.object_type != b"PBL" || header.size < 16 {
        return Err(NvStatus(0x25));
    }
    let max_entries = match (header.version, header.subversion) {
        (2, 0) => 128u16,
        (2, 1) => 40u16,
        (3, 0) => 128u16,
        _ => return Err(NvStatus(0x56)),
    };
    let page_size_log2 = raw[8];
    let retired_count = raw[9];
    let mut sample_pages = [0u64; 8];
    let avail = ((header.size as usize).saturating_sub(11)) / 8;
    let take = (retired_count as usize).min(avail).min(8);
    for (idx, dst) in sample_pages.iter_mut().enumerate().take(take) {
        let off = 11 + idx * 8;
        *dst = u64::from_le_bytes([
            raw[off],
            raw[off + 1],
            raw[off + 2],
            raw[off + 3],
            raw[off + 4],
            raw[off + 5],
            raw[off + 6],
            raw[off + 7],
        ]);
    }
    Ok(InfoRomPbl {
        header,
        page_size_log2,
        retired_count,
        max_entries,
        sample_pages,
    })
}

/// Parses an InfoROM `PWR` power/TGP limits object.
pub fn parse_inforom_pwr(raw: &[u8]) -> Result<InfoRomPwr, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if &header.object_type != b"PWR" || header.size < 20 {
        return Err(NvStatus(0x25));
    }
    Ok(InfoRomPwr {
        header,
        rated_tgp_mw: u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]),
        max_tgp_mw: u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]),
        min_tgp_mw: u32::from_le_bytes([raw[16], raw[17], raw[18], raw[19]]),
    })
}

/// Parses an InfoROM `SEN` / `EEN` / `DEN` object (`"3s2bwb26d"`, 112 bytes, `_nv037353rm`).
pub fn parse_inforom_sen(raw: &[u8]) -> Result<InfoRomSen, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if (&header.object_type != b"SEN"
        && &header.object_type != b"EEN"
        && &header.object_type != b"DEN")
        || header.size != 112
    {
        return Err(NvStatus(0x25));
    }
    let mut words = [0u32; 26];
    let mut first_nonzero_word = 0u32;
    for (idx, dst) in words.iter_mut().enumerate() {
        let off = 8 + idx * 4;
        let w = u32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
        *dst = w;
        if first_nonzero_word == 0 && w != 0 {
            first_nonzero_word = w;
        }
    }
    Ok(InfoRomSen {
        header,
        parity_enabled: inforom_first_nonzero_parity(&words),
        first_nonzero_word,
    })
}

/// Parses an InfoROM `GXI` GSP/InfoROM metadata object (`_nv037249rm`).
pub fn parse_inforom_gxi(raw: &[u8]) -> Result<InfoRomGxi, NvStatus> {
    let header = parse_inforom_header(raw)?;
    if &header.object_type != b"GXI" || header.size < 16 {
        return Err(NvStatus(0x25));
    }
    let activation_state = raw[8];
    Ok(InfoRomGxi {
        header,
        activation_state,
        metadata_len: header.size.saturating_sub(8),
    })
}

// ---------------------------------------------------------------------------
// Board-SKU Quirk Flags Across Maxwell–Blackwell
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn finalize_inforom(buf: &mut [u8], tag: &[u8; 3], ver: u8, subver: u8) {
        let sz = buf.len() as u16;
        buf[0..3].copy_from_slice(tag);
        buf[3] = ver;
        buf[4] = subver;
        buf[5..7].copy_from_slice(&sz.to_le_bytes());
        buf[7] = 0;
        buf[7] = inforom_calculate_checksum(buf);
    }

    #[test]
    fn inforom_format_size_unpack_checksum_and_all_objects_parse() {
        // Exact _nv036917rm sizes
        assert_eq!(inforom_packed_object_size(b"3s2bwb"), 8);
        assert_eq!(inforom_packed_object_size(b"3s2bwb16b4w32b"), 64);
        assert_eq!(inforom_packed_object_size(b"3s2bwbd116b"), 128);
        assert_eq!(inforom_packed_object_size(b"3s2bwbd111b3d89b"), 224);
        assert_eq!(inforom_packed_object_size(b"3s2bwb504b"), 512);
        assert_eq!(inforom_packed_object_size(b"3s2bwb26d"), 112);
        assert_eq!(inforom_packed_object_size(b"3s2bwb3b128q5b"), 1040);
        assert_eq!(inforom_packed_object_size(b"3s2bwb3b40q5b"), 336);
        assert_eq!(inforom_packed_object_size(b"3s2bwb3b128q64d1b"), 1292);
        assert_eq!(inforom_packed_object_size(b"3n"), 0); // odd nibbles rejected

        // RFR 128B block validation (_nv013819rm)
        let mut rfr_hdr = [0u8; 16];
        let mut rfr_pay = [0x11u8; 0x70];
        rfr_hdr[0] = 0x01; // bit 3 clear -> checksum enforced
        rfr_hdr[1..4].copy_from_slice(b"OBD");
        let mut sum = 0u8;
        for (i, &b) in rfr_hdr.iter().enumerate() {
            if i != 8 {
                sum = sum.wrapping_add(b);
            }
        }
        for &b in &rfr_pay {
            sum = sum.wrapping_add(b);
        }
        rfr_hdr[8] = 0u8.wrapping_sub(sum);
        assert_eq!(inforom_validate_rfr_block(&rfr_hdr, &rfr_pay), NvStatus::OK);
        rfr_pay[0] ^= 1;
        assert_eq!(
            inforom_validate_rfr_block(&rfr_hdr, &rfr_pay),
            NvStatus(0x25)
        );
        rfr_hdr[0] |= 1 << 3; // skip bit
        assert_eq!(inforom_validate_rfr_block(&rfr_hdr, &rfr_pay), NvStatus::OK);

        // ROM directory (_nv013760rm)
        let mut rom_dir = [0u8; 0x40];
        rom_dir[0x0e..0x13].copy_from_slice(&[b'O', b'B', b'D', 0x00, 0x01]);
        rom_dir[0x13..0x18].copy_from_slice(&[0xff, 0xff, 0xff, 0x00, 0x00]);
        rom_dir[0x18..0x1d].copy_from_slice(&[b'I', b'M', b'G', 0x40, 0x02]);
        finalize_inforom(&mut rom_dir, b"ROM", 1, 0);
        let dir = parse_inforom_directory(&rom_dir).unwrap();
        assert_eq!(dir.count, 2);
        assert_eq!(&dir.entries[0].object_type, b"OBD");
        assert_eq!(dir.entries[0].offset, 0x0100);
        assert_eq!(&dir.entries[1].object_type, b"IMG");
        assert_eq!(dir.entries[1].offset, 0x0240);

        // IMG
        let mut img = [0u8; 64];
        img[8..24].copy_from_slice(b"G500.0200.00.02\0");
        finalize_inforom(&mut img, b"IMG", 1, 0);
        let parsed_img = parse_inforom_img(&img).unwrap();
        assert_eq!(&parsed_img.version_str[..15], b"G500.0200.00.02");

        // OBD
        let mut obd = [0u8; 128];
        obd[8..12].copy_from_slice(&0x5a00_1234u32.to_le_bytes());
        obd[12..22].copy_from_slice(b"Tesla V100");
        obd[36..44].copy_from_slice(b"03245180");
        obd[52..62].copy_from_slice(b"692-2G500-");
        finalize_inforom(&mut obd, b"OBD", 1, 0);
        let parsed_obd = parse_inforom_obd(&obd).unwrap();
        assert_eq!(parsed_obd.build_date, 0x5a00_1234);
        assert_eq!(&parsed_obd.marketing_name[..10], b"Tesla V100");

        // OEM
        let mut oem = [0u8; 512];
        oem[8..14].copy_from_slice(b"NVIDIA");
        finalize_inforom(&mut oem, b"OEM", 1, 0);
        assert_eq!(
            &parse_inforom_oem(&oem).unwrap().oem_info_prefix[..6],
            b"NVIDIA"
        );

        // ECC v5
        let mut ecc = [0u8; 32];
        ecc[8..16].copy_from_slice(&42u64.to_le_bytes());
        ecc[16..24].copy_from_slice(&3u64.to_le_bytes());
        finalize_inforom(&mut ecc, b"ECC", 5, 0);
        let parsed_ecc = parse_inforom_ecc(&ecc).unwrap();
        assert_eq!((parsed_ecc.sbe_total, parsed_ecc.dbe_total), (42, 3));

        // RRL clamping (_nv037182rm)
        let mut rrl = [0u8; 32];
        rrl[12..16].copy_from_slice(&0u32.to_le_bytes()); // 0 -> clamped to 0x200
        rrl[16..20].copy_from_slice(&7u32.to_le_bytes());
        finalize_inforom(&mut rrl, b"RRL", 1, 0);
        let parsed_rrl = parse_inforom_rrl(&rrl).unwrap();
        assert_eq!(parsed_rrl.max_entry_count, 0x200);
        assert_eq!(parsed_rrl.valid_entries, 7);

        // PBL v2.01
        let mut pbl = [0u8; 40];
        pbl[8] = 12;
        pbl[9] = 1;
        pbl[11..19].copy_from_slice(&0x1234_5000u64.to_le_bytes());
        finalize_inforom(&mut pbl, b"PBL", 2, 1);
        let parsed_pbl = parse_inforom_pbl(&pbl).unwrap();
        assert_eq!(parsed_pbl.max_entries, 40);
        assert_eq!(parsed_pbl.sample_pages[0], 0x1234_5000);

        // PWR
        let mut pwr = [0u8; 24];
        pwr[8..12].copy_from_slice(&300_000u32.to_le_bytes());
        pwr[12..16].copy_from_slice(&350_000u32.to_le_bytes());
        pwr[16..20].copy_from_slice(&150_000u32.to_le_bytes());
        finalize_inforom(&mut pwr, b"PWR", 1, 0);
        let parsed_pwr = parse_inforom_pwr(&pwr).unwrap();
        assert_eq!(parsed_pwr.rated_tgp_mw, 300_000);

        // SEN (_nv037098rm popcount parity)
        let mut sen = [0u8; 112];
        sen[12..16].copy_from_slice(&0b1011u32.to_le_bytes()); // popcount=3 -> odd -> true
        finalize_inforom(&mut sen, b"SEN", 1, 0);
        let parsed_sen = parse_inforom_sen(&sen).unwrap();
        assert!(parsed_sen.parity_enabled);
        assert_eq!(parsed_sen.first_nonzero_word, 0b1011);

        // GXI
        let mut gxi = [0u8; 24];
        gxi[8] = 1;
        finalize_inforom(&mut gxi, b"GXI", 1, 0);
        assert_eq!(parse_inforom_gxi(&gxi).unwrap().activation_state, 1);
    }
}
