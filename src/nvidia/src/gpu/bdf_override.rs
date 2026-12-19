//! Per-PCI-BDF module-option override maps (`force_pcie_gen_map`, `vram_limit_mb_map`, and the
//! signed clock-offset maps): `[domain:]bus:dev.func=value` entries separated by commas.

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

fn parse_dec_i32(s: &[u8]) -> Option<i32> {
    if s.is_empty() {
        return None;
    }
    let (neg, digits) = match s[0] {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    let mag = parse_dec_u32(digits)?;
    if neg {
        if mag == (i32::MAX as u32) + 1 {
            Some(i32::MIN)
        } else {
            i32::try_from(mag).ok().map(|v| -v)
        }
    } else {
        i32::try_from(mag).ok()
    }
}

fn parse_bdf_prefix_bytes(entry_raw: &[u8]) -> Option<(Option<u16>, u8, u8, u8, &[u8])> {
    let entry = entry_raw.trim_ascii();
    if entry.is_empty() {
        return None;
    }
    let eq_pos = find_byte(entry, b'=')?;
    let bdf = entry[..eq_pos].trim_ascii();
    let val_bytes = entry[eq_pos + 1..].trim_ascii();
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
    Some((dom_opt, bus, dev, func, val_bytes))
}

/// Walks the entries; the last one matching the BDF whose value `parse_val` accepts wins (an
/// entry with an unparsable value is skipped).
fn parse_bdf_override_with<T>(
    spec: &[u8],
    domain: u16,
    bus: u8,
    dev: u8,
    func: u8,
    mut parse_val: impl FnMut(&[u8]) -> Option<T>,
) -> Option<T> {
    let mut matched = None;
    let mut rest = spec;
    while !rest.is_empty() {
        let (entry_raw, next) = match find_byte(rest, b',') {
            Some(pos) => (&rest[..pos], &rest[pos + 1..]),
            None => (rest, &[][..]),
        };
        rest = next;
        let Some((dom_opt, b, d, f, val_bytes)) = parse_bdf_prefix_bytes(entry_raw) else {
            continue;
        };
        let Some(val) = parse_val(val_bytes) else {
            continue;
        };
        if dom_opt.is_none_or(|dom| dom == domain) && b == bus && d == dev && f == func {
            matched = Some(val);
        }
    }
    matched
}

/// Pure byte-slice parser for comma-separated per-PCI-BDF overrides such as
/// `b"0000:81:00.0=67,82:00.0=82"`; the last entry matching the BDF wins (avoids pulling prebuilt `libcore` `from_utf8`/`memchr`
/// into `#![no_std]` kernel objects under `-Z function-return=thunk-extern`).
pub fn parse_bdf_override_bytes(
    spec: &[u8],
    domain: u16,
    bus: u8,
    dev: u8,
    func: u8,
) -> Option<u32> {
    parse_bdf_override_with(spec, domain, bus, dev, func, parse_dec_u32)
}

/// Signed variant of [`parse_bdf_override_bytes`] for clock-offset maps such as
/// `b"0000:01:00.0=+180,02:00.0=-100"`.
pub fn parse_bdf_signed_override_bytes(
    spec: &[u8],
    domain: u16,
    bus: u8,
    dev: u8,
    func: u8,
) -> Option<i32> {
    parse_bdf_override_with(spec, domain, bus, dev, func, parse_dec_i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_bdf_signed_override_parses_signed_values_and_rejects_overflow() {
        let spec = b"0000:01:00.0=+180, 02:00.0=-250, 0001:b3:00.0=0, 01:00.0=210, 03:00.0=9999999999, 04:00.0=-, 05:00.0=-2147483648";
        let at = |dom, bus| parse_bdf_signed_override_bytes(spec, dom, bus, 0, 0);
        assert_eq!(at(0, 0x01), Some(210));
        assert_eq!(at(0, 0x02), Some(-250));
        assert_eq!(at(1, 0xb3), Some(0));
        assert_eq!(at(0, 0xb3), None);
        assert_eq!(at(0, 0x03), None);
        assert_eq!(at(0, 0x04), None);
        assert_eq!(at(0, 0x05), Some(i32::MIN));
    }
}
