//! Zero-allocation ELF64 parser for NVIDIA 580 GSP-RM firmware containers (`gsp_tu10x.bin`).
//!
//! Extracts `.fwimage`, `.fwversion`, and the per-chip `.fwsignature_<chip>` section matching
//! `nv-kernel.o_binary` (580.178.04).
use super::chip_arch::{ArchFamily, ChipProfile};
use crate::le::idx;

/// Expected `.fwversion` string embedded in NVIDIA 580.178.04 GSP-RM ELF containers.
pub const EXPECTED_FW_VERSION: &str = "580.178.04";
/// Expected `.fwversion` string embedded in NVIDIA 580.196.07 GSP-RM ELF containers. Its RPC structures, static
/// configuration and message queues match 580.178.04's; only the Booter ucode differs (open-gpu-kernel-modules
/// `580.178.04..580.196.07`).
pub const EXPECTED_FW_VERSION_580_196: &str = "580.196.07";

/// One GSP-RM firmware release: the `.fwversion` its containers carry and the
/// `nvidia/<release>/` directory the stock driver loads them from.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GspFwRelease {
    V580_178_04 = 0,
    V580_196_07 = 1,
}

impl GspFwRelease {
    /// The `.fwversion` string this release's containers carry.
    pub const fn fw_version(self) -> &'static str {
        match self {
            Self::V580_178_04 => EXPECTED_FW_VERSION,
            Self::V580_196_07 => EXPECTED_FW_VERSION_580_196,
        }
    }

    /// The `nvidia/<release>/` directory this release's containers live in.
    pub const fn dir(self) -> &'static str {
        match self {
            Self::V580_178_04 => "580.178.04",
            Self::V580_196_07 => "580.196.07",
        }
    }

    /// The 580 release whose GSP-RM matches the userspace driver version reported to NVML and libcuda
    /// (`driver_version`): 580.196.07 for that version, otherwise 580.178.04.
    pub fn for_driver_version(version: &[u8]) -> Self {
        if version == EXPECTED_FW_VERSION_580_196.as_bytes() {
            Self::V580_196_07
        } else {
            Self::V580_178_04
        }
    }
}

/// Loader outcomes shared by both kernel firmware loading paths.
/// NoData is distinct from a loader returning -EIO: it is never retried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareRequestError {
    Loader(i32),
    NoData,
}

impl FirmwareRequestError {
    pub const fn errno(self) -> i32 {
        match self {
            Self::Loader(error) => error,
            Self::NoData => -5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareProbeError {
    NoImage,
    Request(FirmwareRequestError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareRetryPolicy {
    /// Diagnostic loader: preserve last errno, retry any loader error.
    AnyLoaderError,
    /// Runtime split RM: only a missing file permits the caller's fallback.
    MissingOnly,
}

/// Execute a caller-reviewed release sequence through the existing filename
/// authority. No allocation or additional fallback.
/// Return the actual release with the successful ownership token. A loader
/// callback owns failure cleanup; the caller owns a successful token.
pub fn probe_firmware<T>(
    releases: impl IntoIterator<Item = GspFwRelease>,
    policy: FirmwareRetryPolicy,
    mut request: impl FnMut(&'static [u8]) -> Result<T, FirmwareRequestError>,
) -> Result<(GspFwRelease, T), FirmwareProbeError> {
    let mut last = FirmwareProbeError::NoImage;
    for release in releases {
        let name = firmware_filename_cstr_for_release(release);
        match request(name) {
            Ok(value) => return Ok((release, value)),
            Err(error) => {
                last = FirmwareProbeError::Request(error);
                match error {
                    FirmwareRequestError::Loader(errno)
                        if policy == FirmwareRetryPolicy::AnyLoaderError || errno == -2 => {}
                    _ => return Err(last),
                }
            }
        }
    }
    Err(last)
}

/// The `.fwversion` strings a 580 container may carry.
pub const ACCEPTED_FW_VERSIONS: [&str; 2] = [EXPECTED_FW_VERSION, EXPECTED_FW_VERSION_580_196];

/// Returns the Linux `request_firmware` relative path of the Turing container (`gsp_tu10x.bin`) of `release`.
pub const fn firmware_filename_for_release(release: GspFwRelease) -> &'static str {
    match release {
        GspFwRelease::V580_178_04 => "nvidia/580.178.04/gsp_tu10x.bin",
        GspFwRelease::V580_196_07 => "nvidia/580.196.07/gsp_tu10x.bin",
    }
}

/// Returns the NUL-terminated firmware path of [`firmware_filename_for_release`] for direct C FFI.
pub const fn firmware_filename_cstr_for_release(release: GspFwRelease) -> &'static [u8] {
    match release {
        GspFwRelease::V580_178_04 => b"nvidia/580.178.04/gsp_tu10x.bin\0",
        GspFwRelease::V580_196_07 => b"nvidia/580.196.07/gsp_tu10x.bin\0",
    }
}

const ELF_MAGIC: [u8; 4] = *b"\x7fELF";
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ELF64_EHDR_BYTES: usize = 64;
const ELF64_SHDR_BYTES: usize = 64;
const MAX_SECTIONS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    TooShort,
    BadMagic,
    UnsupportedElf,
    BadSectionTable,
    BadSectionBounds,
    MissingShstrtab,
}

use crate::le::idx::eq as bytes_eq;

/// Bounds-checked borrowed view over an ELF64 GSP-RM firmware image.
#[derive(Clone, Copy, Debug)]
pub struct GspFirmware<'a> {
    bytes: &'a [u8],
    shoff: usize,
    shnum: usize,
    shstr_off: usize,
    shstr_size: usize,
}

impl<'a> GspFirmware<'a> {
    /// Validates the ELF64 header, section header table, `.shstrtab`, and every section's bounds.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        if bytes.len() < ELF64_EHDR_BYTES {
            return Err(Error::TooShort);
        }
        if bytes[0..4] != ELF_MAGIC {
            return Err(Error::BadMagic);
        }
        if bytes[4] != ELFCLASS64 || bytes[5] != ELFDATA2LSB {
            return Err(Error::UnsupportedElf);
        }
        let shoff = usize::try_from(idx::u64(bytes, 40)).map_err(|_| Error::BadSectionTable)?;
        let shentsize = usize::from(idx::u16(bytes, 58));
        let shnum = usize::from(idx::u16(bytes, 60));
        let shstrndx = usize::from(idx::u16(bytes, 62));
        if shentsize != ELF64_SHDR_BYTES || shnum == 0 || shnum > MAX_SECTIONS || shstrndx >= shnum
        {
            return Err(Error::BadSectionTable);
        }
        let table_bytes = shnum
            .checked_mul(ELF64_SHDR_BYTES)
            .ok_or(Error::BadSectionTable)?;
        let table_end = shoff
            .checked_add(table_bytes)
            .ok_or(Error::BadSectionTable)?;
        if table_end > bytes.len() {
            return Err(Error::BadSectionTable);
        }
        for i in 0..shnum {
            let hdr = shoff + i * ELF64_SHDR_BYTES;
            let sh_type = idx::u32(bytes, hdr + 4);
            // SHT_NULL (0) and SHT_NOBITS (8) have no file payload.
            if sh_type == 0 || sh_type == 8 {
                continue;
            }
            let off =
                usize::try_from(idx::u64(bytes, hdr + 24)).map_err(|_| Error::BadSectionBounds)?;
            let sz =
                usize::try_from(idx::u64(bytes, hdr + 32)).map_err(|_| Error::BadSectionBounds)?;
            let end = off.checked_add(sz).ok_or(Error::BadSectionBounds)?;
            if end > bytes.len() {
                return Err(Error::BadSectionBounds);
            }
        }
        let str_hdr = shoff + shstrndx * ELF64_SHDR_BYTES;
        let shstr_type = idx::u32(bytes, str_hdr + 4);
        if shstr_type != 3 {
            // Must be SHT_STRTAB (3); reject SHT_NULL / SHT_NOBITS / other sections.
            return Err(Error::MissingShstrtab);
        }
        let shstr_off =
            usize::try_from(idx::u64(bytes, str_hdr + 24)).map_err(|_| Error::MissingShstrtab)?;
        let shstr_size =
            usize::try_from(idx::u64(bytes, str_hdr + 32)).map_err(|_| Error::MissingShstrtab)?;
        if shstr_size == 0
            || shstr_off
                .checked_add(shstr_size)
                .is_none_or(|end| end > bytes.len())
        {
            return Err(Error::MissingShstrtab);
        }
        Ok(Self {
            bytes,
            shoff,
            shnum,
            shstr_off,
            shstr_size,
        })
    }

    /// Number of ELF sections.
    pub const fn section_count(&self) -> usize {
        self.shnum
    }

    fn section_name_matches(&self, sh_name: u32, target: &[u8]) -> bool {
        let start = sh_name as usize;
        if start >= self.shstr_size {
            return false;
        }
        let tail = &self.bytes[self.shstr_off + start..self.shstr_off + self.shstr_size];
        // An exact name must have a NUL immediately after the target, with no
        // earlier NUL. Never scan an arbitrarily long unrelated name.
        if tail.get(target.len()) != Some(&0) {
            return false;
        }
        let mut i = 0;
        while i < target.len() {
            let byte = core::hint::black_box(tail[i]);
            if byte == 0 || byte != target[i] {
                return false;
            }
            i += 1;
        }
        true
    }

    /// Looks up a section by exact ASCII name (e.g. `".fwimage"`, `".fwsignature_tu10x"`).
    pub fn section(&self, name: &str) -> Option<&'a [u8]> {
        let target = name.as_bytes();
        for i in 0..self.shnum {
            let hdr = self.shoff + i * ELF64_SHDR_BYTES;
            let sh_type = idx::u32(self.bytes, hdr + 4);
            if sh_type == 0 || sh_type == 8 {
                continue;
            }
            let sh_name = idx::u32(self.bytes, hdr);
            if self.section_name_matches(sh_name, target) {
                let off = idx::u64(self.bytes, hdr + 24) as usize;
                let sz = idx::u64(self.bytes, hdr + 32) as usize;
                return Some(&self.bytes[off..off + sz]);
            }
        }
        None
    }

    /// Returns the `.fwimage` payload slice.
    pub fn fwimage(&self) -> Option<&'a [u8]> {
        self.section(".fwimage")
    }

    /// Returns the `.fwversion` slice (NUL-terminated ASCII version string, e.g. `580.178.04`).
    pub fn fwversion(&self) -> Option<&'a [u8]> {
        self.section(".fwversion")
    }

    /// Validates that `.fwversion` matches `expected` (ignoring trailing NUL bytes, matching `_nv013972rm`).
    pub fn validate_version(&self, expected: &str) -> bool {
        let Some(raw) = self.fwversion() else {
            return false;
        };
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        bytes_eq(&raw[..end], expected.as_bytes())
    }

    /// Whether `.fwversion` is one of `versions` (see [`ACCEPTED_FW_VERSIONS`]).
    pub fn validate_version_any(&self, versions: &[&str]) -> bool {
        versions
            .iter()
            .any(|expected| self.validate_version(expected))
    }

    /// Returns the per-chip signature section for `profile` (and optional Confidential Compute mode).
    pub fn signature_for(
        &self,
        profile: &ChipProfile,
        confidential_compute: bool,
    ) -> Option<&'a [u8]> {
        let name = signature_section_name(profile, confidential_compute)?;
        self.section(name)
    }
}

/// Exact `.fwsignature_*` section name in `gsp_tu10x.bin` (580.178.04). Confidential Compute has no Turing
/// signature.
pub const fn signature_section_name(
    profile: &ChipProfile,
    confidential_compute: bool,
) -> Option<&'static str> {
    if !profile.gsp_supported {
        return None;
    }
    match (profile.family, profile.boot42_impl, confidential_compute) {
        (ArchFamily::Turing, 7 | 8, false) => Some(".fwsignature_tu11x"),
        (ArchFamily::Turing, _, false) => Some(".fwsignature_tu10x"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::chip_arch::profile_for;
    use crate::hardware;
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    fn build_fake_gsp_elf() -> Vec<u8> {
        let fwimage = b"GSP_IMAGE_PAYLOAD";
        let fwver = b"580.178.04\0";
        let sig = [0xa5u8; 64];
        let shstrtab = b"\0.fwimage\0.fwversion\0.fwsignature_tu10x\0.shstrtab\0";

        let mut buf = vec![0u8; ELF64_EHDR_BYTES];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS64;
        buf[5] = ELFDATA2LSB;
        buf[6] = 1;

        let off_img = buf.len();
        buf.extend_from_slice(fwimage);
        let off_ver = buf.len();
        buf.extend_from_slice(fwver);
        let off_sig = buf.len();
        buf.extend_from_slice(&sig);
        let off_str = buf.len();
        buf.extend_from_slice(shstrtab);

        let shoff = buf.len();
        buf[40..48].copy_from_slice(&(shoff as u64).to_le_bytes());
        buf[58..60].copy_from_slice(&(ELF64_SHDR_BYTES as u16).to_le_bytes());
        buf[60..62].copy_from_slice(&5u16.to_le_bytes()); // NULL + 4 sections
        buf[62..64].copy_from_slice(&4u16.to_le_bytes()); // shstrndx = 4

        let push_shdr = |buf: &mut Vec<u8>, name_off: u32, sh_type: u32, off: usize, sz: usize| {
            let mut h = [0u8; ELF64_SHDR_BYTES];
            h[0..4].copy_from_slice(&name_off.to_le_bytes());
            h[4..8].copy_from_slice(&sh_type.to_le_bytes());
            h[24..32].copy_from_slice(&(off as u64).to_le_bytes());
            h[32..40].copy_from_slice(&(sz as u64).to_le_bytes());
            buf.extend_from_slice(&h);
        };
        push_shdr(&mut buf, 0, 0, 0, 0);
        push_shdr(&mut buf, 1, 1, off_img, fwimage.len());
        push_shdr(&mut buf, 10, 1, off_ver, fwver.len());
        push_shdr(&mut buf, 21, 1, off_sig, sig.len());
        push_shdr(&mut buf, 40, 3, off_str, shstrtab.len());
        buf
    }

    #[test]
    fn section_names_match_only_exact_terminated_bytes() {
        let raw = build_fake_gsp_elf();
        let fw = GspFirmware::parse(&raw).unwrap();
        assert_eq!(fw.section(".fwimage"), Some(&b"GSP_IMAGE_PAYLOAD"[..]));
        for name in [
            ".fw",
            ".fwimage\0",
            ".fwimage\0.fwversion",
            ".fwimagex",
            "\0",
        ] {
            assert_eq!(fw.section(name), None);
        }
        assert!(fw.section_name_matches(0, b""));
        assert!(!fw.section_name_matches(u32::MAX, b""));
        assert!(!fw.section_name_matches(fw.shstr_size as u32, b""));
        // The last name cannot match if the terminating byte lies beyond the
        // string table, even when the ELF contains a zero just after it.
        let mut bad = raw.clone();
        bad[fw.shstr_off + fw.shstr_size - 1] = b'x';
        let bad = GspFirmware::parse(&bad).unwrap();
        assert_eq!(bad.section(".shstrtab"), None);
        assert_eq!(bad.fwimage(), fw.fwimage());
        let mut names = raw.clone();
        let off = fw.shstr_off;
        names[off + 2] = 0;
        let names = GspFirmware::parse(&names).unwrap();
        assert!(!names.section_name_matches(1, b".\0wimage"));
        assert!(names.section_name_matches(1, b"."));
    }

    #[test]
    fn parses_gsp_elf_and_extracts_sections() {
        let raw = build_fake_gsp_elf();
        let fw = GspFirmware::parse(&raw).unwrap();
        assert_eq!(fw.section_count(), 5);
        assert_eq!(fw.fwimage().unwrap(), b"GSP_IMAGE_PAYLOAD");
        assert_eq!(fw.fwversion().unwrap(), b"580.178.04\0");
        let tu102 = profile_for(0x16, 0x2).unwrap();
        assert_eq!(fw.signature_for(&tu102, false).unwrap(), &[0xa5u8; 64]);
        assert!(fw.signature_for(&tu102, true).is_none());
    }

    /// Opt-in check against a real container on disk, e.g.
    /// `NV_RS_GSP_CONTAINER=/lib/firmware/nvidia/580.178.04/gsp_tu10x.bin`. Skipped when unset.
    #[test]
    fn real_container_parses_and_sizes() {
        use crate::gpu::gsp_boot::GspRadix3Layout;
        let Ok(path) = std::env::var("NV_RS_GSP_CONTAINER") else {
            return;
        };
        let bytes = std::fs::read(&path).expect("read container");
        let fw = GspFirmware::parse(&bytes).expect("parse container");
        let raw = fw.fwversion().expect("fwversion section");
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        let version = core::str::from_utf8(&raw[..end]).expect("utf8 fwversion");
        assert!(
            fw.validate_version_any(&ACCEPTED_FW_VERSIONS),
            "{version} is not a 580 release"
        );
        let image = fw.fwimage().expect("fwimage section");
        let layout = GspRadix3Layout::compute(image.len() as u64).expect("radix3 sizing");
        std::eprintln!(
            "{path}: fwversion={version} fwimage={} radix3_total={} sections={}",
            image.len(),
            layout.total_bytes(),
            fw.section_count()
        );
    }

    #[test]
    fn releases_map_to_their_tu10x_containers() {
        assert_eq!(
            GspFwRelease::for_driver_version(b"580.196.07"),
            GspFwRelease::V580_196_07
        );
        for v in [&b"580.178.04"[..], b"620.73.04", b"", b"580.196.0"] {
            assert_eq!(
                GspFwRelease::for_driver_version(v),
                GspFwRelease::V580_178_04
            );
        }
        for release in [GspFwRelease::V580_178_04, GspFwRelease::V580_196_07] {
            let path = firmware_filename_for_release(release);
            assert_eq!(path, std::format!("nvidia/{}/gsp_tu10x.bin", release.dir()));
            let cstr = firmware_filename_cstr_for_release(release);
            assert_eq!(&cstr[..cstr.len() - 1], path.as_bytes());
            assert_eq!(cstr[cstr.len() - 1], 0);
        }
        assert_eq!(GspFwRelease::V580_196_07.fw_version(), "580.196.07");
        assert_eq!(ACCEPTED_FW_VERSIONS, ["580.178.04", "580.196.07"]);
    }

    #[test]
    fn rejects_truncated_or_bad_magic_elf() {
        assert_eq!(GspFirmware::parse(&[0; 16]).unwrap_err(), Error::TooShort);
        assert_eq!(GspFirmware::parse(&[0; 64]).unwrap_err(), Error::BadMagic);

        // shstrndx pointing to SHT_NOBITS (type 8) instead of SHT_STRTAB (3) must be rejected.
        let mut bad = build_fake_gsp_elf();
        let shoff = u64::from_le_bytes(bad[40..48].try_into().unwrap()) as usize;
        let str_hdr = shoff + 4 * ELF64_SHDR_BYTES;
        bad[str_hdr + 4..str_hdr + 8].copy_from_slice(&8u32.to_le_bytes());
        assert_eq!(
            GspFirmware::parse(&bad).unwrap_err(),
            Error::MissingShstrtab
        );
    }

    #[test]
    fn turing_chips_have_a_signature_section_name() {
        for chip in &hardware::CHIPS {
            if chip.architecture != 0x16 || chip.soc != 0 {
                continue;
            }
            // only TU102 has a profile
            let prof = profile_for(chip.architecture, chip.implementation);
            assert_eq!(prof.is_some(), chip.implementation == 0x2);
            if let Some(prof) = prof {
                assert_eq!(
                    signature_section_name(&prof, false).is_some(),
                    prof.gsp_supported
                );
            }
        }
        let tu102 = profile_for(0x16, 0x2).unwrap();
        assert_eq!(
            signature_section_name(&tu102, false),
            Some(".fwsignature_tu10x")
        );
        assert_eq!(signature_section_name(&tu102, true), None);
    }

    #[test]
    fn shared_firmware_probe_matches_existing_retry_policies() {
        use FirmwareProbeError as P;
        use FirmwareRequestError as E;
        use FirmwareRetryPolicy as R;
        use GspFwRelease as V;
        let outcomes = [
            Ok(7u32),
            Err(E::Loader(-2)),
            Err(E::Loader(-5)),
            Err(E::Loader(-12)),
            Err(E::NoData),
        ];
        let releases = [V::V580_178_04, V::V580_196_07, V::V580_178_04];
        // Independent former-loop reference for each policy, recording exact
        // path order and final result including errno distinctions.
        fn reference(
            releases: &[V],
            mode: R,
            outcomes: &[Result<u32, E>],
        ) -> (Result<(V, u32), P>, Vec<&'static [u8]>) {
            let mut names = Vec::new();
            let mut last = P::NoImage;
            for &release in releases {
                let name = firmware_filename_cstr_for_release(release);
                let outcome = outcomes[names.len()];
                names.push(name);
                match outcome {
                    Ok(v) => return (Ok((release, v)), names),
                    Err(E::NoData) => return (Err(P::Request(E::NoData)), names),
                    Err(E::Loader(errno)) => {
                        last = P::Request(E::Loader(errno));
                        if mode == R::MissingOnly && errno != -2 {
                            return (Err(last), names);
                        }
                    }
                }
            }
            (Err(last), names)
        }
        let mut cases = 0;
        {
            for policy in [R::MissingOnly, R::AnyLoaderError] {
                for order in [
                    &releases[..0],
                    &releases[..1],
                    &releases[..2],
                    &releases[..],
                    &[V::V580_196_07, V::V580_178_04][..],
                ] {
                    for a in outcomes {
                        for b in outcomes {
                            for c in outcomes {
                                let sequence = [a, b, c];
                                let expected = reference(order, policy, &sequence);
                                let mut names = Vec::new();
                                let actual =
                                    probe_firmware(order.iter().copied(), policy, |name| {
                                        let answer = sequence[names.len()];
                                        names.push(name);
                                        answer
                                    });
                                assert_eq!((actual, names), expected);
                                cases += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(cases, 1250);
    }

    /// A firmware container is external input: every truncated prefix and every
    /// corrupted section-table field must be rejected, never panic.
    #[test]
    fn every_truncated_or_corrupted_gsp_elf_is_rejected() {
        let raw = build_fake_gsp_elf();
        assert!(GspFirmware::parse(&raw).is_ok());
        for n in 0..raw.len() {
            assert!(
                GspFirmware::parse(&raw[..n]).is_err(),
                "prefix of {n} bytes parsed"
            );
        }

        let shoff = u64::from_le_bytes(raw[40..48].try_into().unwrap()) as usize;
        let shnum = u16::from_le_bytes(raw[60..62].try_into().unwrap());
        let str_hdr = shoff
            + usize::from(u16::from_le_bytes(raw[62..64].try_into().unwrap())) * ELF64_SHDR_BYTES;

        let mut bad = raw.clone();
        bad[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(
            GspFirmware::parse(&bad).unwrap_err(),
            Error::BadSectionTable
        );

        let mut bad = raw.clone();
        bad[60..62].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(
            GspFirmware::parse(&bad).unwrap_err(),
            Error::BadSectionTable
        );

        let mut bad = raw.clone();
        bad[58..60].copy_from_slice(&(ELF64_SHDR_BYTES as u16 - 1).to_le_bytes());
        assert_eq!(
            GspFirmware::parse(&bad).unwrap_err(),
            Error::BadSectionTable
        );

        let mut bad = raw.clone();
        bad[62..64].copy_from_slice(&shnum.to_le_bytes());
        assert_eq!(
            GspFirmware::parse(&bad).unwrap_err(),
            Error::BadSectionTable
        );

        // First real section payload past the end of the image.
        let mut bad = raw.clone();
        let first = shoff + ELF64_SHDR_BYTES;
        bad[first + 24..first + 32].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(
            GspFirmware::parse(&bad).unwrap_err(),
            Error::BadSectionBounds
        );

        let mut bad = raw.clone();
        bad[str_hdr + 32..str_hdr + 40].copy_from_slice(&0u64.to_le_bytes());
        assert_eq!(
            GspFirmware::parse(&bad).unwrap_err(),
            Error::MissingShstrtab
        );
    }

    /// Firmware is external input: deterministic mutations must never panic the
    /// parser or the section lookups, whatever they return.
    #[test]
    fn mutated_gsp_elfs_never_panic() {
        let raw = build_fake_gsp_elf();
        let check = |bytes: &[u8]| {
            if let Ok(fw) = GspFirmware::parse(bytes) {
                let _ = fw.section_count();
                for name in [
                    ".fwimage",
                    ".fwversion",
                    ".fwsignature_tu10x",
                    ".shstrtab",
                    "",
                    "x",
                ] {
                    let _ = fw.section(name);
                }
            }
        };
        for i in 0..raw.len() {
            let mut bad = raw.clone();
            bad[i] ^= 0xff;
            check(&bad);
        }
        let mut state = 0x1234_5678_9abc_def0u64;
        for _ in 0..10_000 {
            // One advance per iteration: with an odd multiplier and increment 1,
            // the index parity then alternates and both even and odd offsets are
            // mutated. A second advance before the index would pin it to one parity.
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let at = (state as usize) % raw.len();
            let mut bad = raw.clone();
            bad[at] ^= (state as u8) | 1;
            check(&bad);
        }
    }
}
