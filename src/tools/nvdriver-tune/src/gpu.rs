//! Hardware discovery and PCIe Device Serial Number (DSN) extraction.

use std::fs;
use std::path::{Path, PathBuf};

/// GPU families `nvdriver-tune` distinguishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuFamily {
    /// Quadro RTX 8000, identified by PCI device and subsystem together.
    Tu102,
    /// Any other NVIDIA GPU bound to `nvidia_rs` (inventoried without clock overrides).
    Other,
}

impl GpuFamily {
    fn from_board(device: u16, vendor: Option<u16>, subsystem: Option<u16>) -> Self {
        // 1e30 alone also identifies the RTX 6000 (hardware/generated.rs).
        if device == 0x1e30
            && matches!(vendor, Some(0x10de | 0x1028 | 0x103c))
            && subsystem == Some(0x129e)
        {
            Self::Tu102
        } else {
            Self::Other
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tu102 => "tu102",
            Self::Other => "other",
        }
    }

    /// Parses a persisted family; families of earlier tuner versions read as `Other`.
    pub fn try_parse(s: &str) -> Option<Self> {
        match s.trim() {
            "tu102" => Some(Self::Tu102),
            "other" | "gv100" | "gp100" | "ga100" => Some(Self::Other),
            _ => None,
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::try_parse(s).unwrap_or(Self::Other)
    }
}

/// Live hwmon telemetry snapshot for a GPU (read without opening `/dev/nvidia*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HwmonSample {
    pub gpc_clock_mhz: Option<u32>,
    pub mem_clock_mhz: Option<u32>,
    pub gpu_util_pct: Option<u32>,
    pub mem_util_pct: Option<u32>,
    pub temp_c: Option<u32>,
    pub power_mw: Option<u32>,
}

/// Discovered NVIDIA GPU bound to `nvidia_rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredGpu {
    /// Canonical PCI BDF, e.g. `"0000:81:00.0"`.
    pub bdf: String,
    /// Stable hardware key: `"dsn:<16-hex>"`, `"uuid:<GPU-...>"`, or `"bdf:<bdf>"`.
    pub id: String,
    /// Optional PCIe Device Serial Number (64-bit).
    pub dsn: Option<u64>,
    /// Optional GPU UUID from `/proc/driver/nvidia/gpus/<bdf>/information`.
    pub uuid: Option<String>,
    /// Optional `/dev/nvidia<minor>` device minor.
    pub minor: Option<u32>,
    /// PCI device ID (e.g. `0x1db5`).
    pub pci_device: u16,
    pub family: GpuFamily,
}

impl DiscoveredGpu {
    pub(crate) fn has_board_uuid(&self) -> bool {
        let Some(uuid) = self.uuid.as_deref().and_then(|s| s.strip_prefix("GPU-")) else {
            return false;
        };
        // rmapi_node.c synthesizes the first UUID word from the PCI ID until GSP
        // publishes the real UUID. That identifier cannot distinguish slot swaps.
        let fallback = ((u32::from(self.pci_device) << 16 | 0x10de) ^ 0x5631_3030).swap_bytes();
        uuid.len() == 36
            && !uuid
                .to_ascii_lowercase()
                .starts_with(&format!("{fallback:08x}-"))
            && uuid.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
            && uuid.bytes().any(|b| b != b'0' && b != b'-')
    }

    /// True when the card exposes a hardware-bound identity (PCIe DSN or GPU UUID) rather than
    /// falling back to its PCIe slot (`bdf:...`), so saved silicon ceilings can safely follow the
    /// physical card across reboots and slot swaps.
    pub fn has_stable_identity(&self) -> bool {
        self.dsn.is_some() || self.uuid.is_some()
    }
}

/// Parses a PCI BDF selector into `(domain_opt, bus, dev, func)`.
/// `domain_opt` is `Some(dom)` for explicit `dddd:bb:dd.f` and `None` for domainless `bb:dd.f`
/// (which matches any PCI domain in `bdf_override::parse_bdf_override_bytes`).
pub fn parse_bdf_parts(raw: &str) -> Option<(Option<u16>, u8, u8, u8)> {
    let s = raw.trim().to_ascii_lowercase();
    let parts: Vec<&str> = s.split(':').collect();
    let (dom_opt, bus, devfn) = match parts.as_slice() {
        [d, b, df] => (Some(u16::from_str_radix(d, 16).ok()?), *b, *df),
        [b, df] => (None, *b, *df),
        _ => return None,
    };
    let (dev, func) = devfn.split_once('.')?;
    let bus = u8::from_str_radix(bus, 16).ok()?;
    let dev = u8::from_str_radix(dev, 16).ok()?;
    let func = u8::from_str_radix(func, 16).ok()?;
    if dev > 31 || func > 7 {
        return None;
    }
    Some((dom_opt, bus, dev, func))
}

/// Normalizes a PCI BDF string to lowercase `"dddd:bb:dd.f"` (assuming domain 0 if omitted).
pub fn normalize_bdf(raw: &str) -> Option<String> {
    let (dom_opt, bus, dev, func) = parse_bdf_parts(raw)?;
    let dom = dom_opt.unwrap_or(0);
    Some(format!("{dom:04x}:{bus:02x}:{dev:02x}.{func:x}"))
}

/// Computes the driver's `nv_rs_pci_gpu_id` encoding (`(domain << 16) | (bus << 8) | dev`)
/// from a canonical BDF string, used to match `NVRM: Xid (GPU:0x%08x)` records.
pub fn pci_gpu_id_of_bdf(bdf: &str) -> Option<u32> {
    let (dom_opt, bus, dev, _func) = parse_bdf_parts(bdf)?;
    let dom = dom_opt?;
    Some((u32::from(dom) << 16) | (u32::from(bus) << 8) | u32::from(dev))
}

/// Extracts the 64-bit PCIe Device Serial Number from PCIe Extended Capability `0x0003`
/// inside raw PCI configuration space (`>= 256` bytes).
pub fn parse_pcie_dsn(config: &[u8]) -> Option<u64> {
    if config.len() < 0x104 {
        return None;
    }
    let mut off = 0x100usize;
    let mut visited = 0usize;
    while off >= 0x100 && off + 4 <= config.len() && visited < 64 {
        let hdr = u32::from_le_bytes(config[off..off + 4].try_into().ok()?);
        if hdr == 0 || hdr == u32::MAX {
            return None;
        }
        let cap_id = (hdr & 0xffff) as u16;
        let next = ((hdr >> 20) & 0xfff) as usize;
        if cap_id == 0x0003 {
            if off + 12 > config.len() {
                return None;
            }
            let lo = u32::from_le_bytes(config[off + 4..off + 8].try_into().ok()?);
            let hi = u32::from_le_bytes(config[off + 8..off + 12].try_into().ok()?);
            let dsn = (u64::from(hi) << 32) | u64::from(lo);
            return if dsn != 0 && dsn != u64::MAX {
                Some(dsn)
            } else {
                None
            };
        }
        if next == 0 || next == off {
            break;
        }
        off = next;
        visited += 1;
    }
    None
}

/// Parses `GPU UUID:` and `Device Minor:` from `/proc/driver/nvidia/gpus/<bdf>/information`.
pub fn parse_proc_gpu_info(text: &str) -> (Option<String>, Option<u32>) {
    let mut uuid = None;
    let mut minor = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("GPU UUID:") {
            let val = rest.trim();
            if val.starts_with("GPU-") && !val.contains('?') {
                uuid = Some(val.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("Device Minor:") {
            if let Ok(m) = rest.trim().parse::<u32>() {
                minor = Some(m);
            }
        }
    }
    (uuid, minor)
}

/// Builds the canonical hardware identity string for a GPU.
pub fn build_gpu_id(dsn: Option<u64>, uuid: Option<&str>, bdf: &str) -> String {
    if let Some(d) = dsn {
        format!("dsn:{d:016x}")
    } else if let Some(u) = uuid {
        format!("uuid:{u}")
    } else {
        format!("bdf:{bdf}")
    }
}

fn read_hex_u16(path: &Path) -> Option<u16> {
    let s = fs::read_to_string(path).ok()?;
    let trimmed = s.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u16::from_str_radix(hex, 16).ok()
}

fn read_u32_file(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse::<u32>().ok()
}

/// Discovers all NVIDIA GPUs currently bound to `nvidia_rs` under `sys_pci_root`
/// (typically `/sys/bus/pci/devices`) and enriches them from `proc_gpus_root`
/// (typically `/proc/driver/nvidia/gpus`).
pub fn discover_gpus_in(sys_pci_root: &Path, proc_gpus_root: &Path) -> Vec<DiscoveredGpu> {
    let Ok(entries) = fs::read_dir(sys_pci_root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some(bdf) = normalize_bdf(&name) else {
            continue;
        };
        // Only touch devices bound to `nvidia_rs`.
        let Ok(driver_target) = fs::read_link(dir.join("driver")) else {
            continue;
        };
        if driver_target.file_name().and_then(|n| n.to_str()) != Some("nvidia_rs") {
            continue;
        }
        if read_hex_u16(&dir.join("vendor")) != Some(0x10de) {
            continue;
        }
        let Some(pci_device) = read_hex_u16(&dir.join("device")) else {
            continue;
        };
        let dsn = fs::read(dir.join("config"))
            .ok()
            .and_then(|cfg| parse_pcie_dsn(&cfg));
        let (uuid, minor) = fs::read_to_string(proc_gpus_root.join(&bdf).join("information"))
            .ok()
            .map(|t| parse_proc_gpu_info(&t))
            .unwrap_or((None, None));
        let id = build_gpu_id(dsn, uuid.as_deref(), &bdf);
        out.push(DiscoveredGpu {
            bdf,
            id,
            dsn,
            uuid,
            minor,
            pci_device,
            family: GpuFamily::from_board(
                pci_device,
                read_hex_u16(&dir.join("subsystem_vendor")),
                read_hex_u16(&dir.join("subsystem_device")),
            ),
        });
    }
    out.sort_by(|a, b| a.bdf.cmp(&b.bdf));
    out
}

/// Reads live hwmon telemetry for `bdf` under `sys_pci_root` without opening `/dev/nvidia*`.
pub fn read_hwmon_sample(sys_pci_root: &Path, bdf: &str) -> HwmonSample {
    let hwmon_root = sys_pci_root.join(bdf).join("hwmon");
    let Ok(entries) = fs::read_dir(&hwmon_root) else {
        return HwmonSample::default();
    };
    let mut hwmon_dir: Option<PathBuf> = None;
    for e in entries.flatten() {
        if e.file_name()
            .to_str()
            .is_some_and(|n| n.starts_with("hwmon"))
        {
            hwmon_dir = Some(e.path());
            break;
        }
    }
    let Some(dir) = hwmon_dir else {
        return HwmonSample::default();
    };
    HwmonSample {
        gpc_clock_mhz: read_u32_file(&dir.join("gpc_clock_mhz")),
        mem_clock_mhz: read_u32_file(&dir.join("mem_clock_mhz")),
        gpu_util_pct: read_u32_file(&dir.join("gpu_util_pct")),
        mem_util_pct: read_u32_file(&dir.join("mem_util_pct")),
        temp_c: read_u32_file(&dir.join("temp1_input")).map(|mc| mc / 1000),
        power_mw: read_u32_file(&dir.join("power1_average")).map(|uw| uw / 1000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtx8000_requires_the_board_id() {
        let family = GpuFamily::from_board(0x1e30, Some(0x10de), Some(0x129e));
        assert_eq!(family, GpuFamily::Tu102);
        assert_eq!(
            GpuFamily::from_board(0x1e30, Some(0x10de), None),
            GpuFamily::Other
        );
        assert_eq!(
            GpuFamily::from_board(0x1e30, Some(0x10de), Some(0x1325)),
            GpuFamily::Other
        );
    }

    #[test]
    fn parse_pcie_dsn_walks_ext_cap_chain() {
        let mut cfg = vec![0u8; 0x200];
        // ExtCap at 0x100: cap_id=0x0001 (AER), next=0x140
        cfg[0x100..0x104].copy_from_slice(&(0x0001u32 | (0x140u32 << 20)).to_le_bytes());
        // ExtCap at 0x140: cap_id=0x0003 (DSN), next=0x000
        cfg[0x140..0x144].copy_from_slice(&0x0003u32.to_le_bytes());
        cfg[0x144..0x148].copy_from_slice(&0x89ab_cdefu32.to_le_bytes());
        cfg[0x148..0x14c].copy_from_slice(&0x0123_4567u32.to_le_bytes());
        assert_eq!(parse_pcie_dsn(&cfg), Some(0x0123_4567_89ab_cdef));
    }

    #[test]
    fn parse_pcie_dsn_handles_cycles_and_missing_cap() {
        let mut cfg = vec![0u8; 0x120];
        cfg[0x100..0x104].copy_from_slice(&(0x0001u32 | (0x100u32 << 20)).to_le_bytes());
        assert_eq!(parse_pcie_dsn(&cfg), None);
    }

    #[test]
    fn normalize_bdf_and_gpu_ids() {
        assert_eq!(normalize_bdf("81:00.0").as_deref(), Some("0000:81:00.0"));
        assert_eq!(
            normalize_bdf("0000:B3:00.0").as_deref(),
            Some("0000:b3:00.0")
        );
        assert_eq!(normalize_bdf("bad"), None);
        assert_eq!(pci_gpu_id_of_bdf("0000:81:00.0"), Some(0x0000_8100));
        assert_eq!(pci_gpu_id_of_bdf("0001:b3:04.0"), Some(0x0001_b304));
        assert_eq!(parse_bdf_parts("81:00.0"), Some((None, 0x81, 0, 0)));
        assert_eq!(parse_bdf_parts("0000:81:00.0"), Some((Some(0), 0x81, 0, 0)));
    }

    #[test]
    fn parse_proc_info_extracts_uuid_and_minor() {
        let txt = "Model: \t\t NVIDIA GPU (0x1db5)\n\
                   GPU UUID: \t GPU-11223344-5566-7788-99aa-bbccddeeff00\n\
                   Device Minor: \t 3\n";
        let (uuid, minor) = parse_proc_gpu_info(txt);
        assert_eq!(
            uuid.as_deref(),
            Some("GPU-11223344-5566-7788-99aa-bbccddeeff00")
        );
        assert_eq!(minor, Some(3));
    }

    #[test]
    fn parse_proc_info_ignores_uninitialized_placeholder_uuid() {
        let txt = "Model: \t\t Tesla V100-SXM2-32GB\n\
                   GPU UUID: \t GPU-????????-????-????-????-????????????\n\
                   Device Minor: \t 0\n";
        let (uuid, minor) = parse_proc_gpu_info(txt);
        assert_eq!(uuid, None);
        assert_eq!(minor, Some(0));
    }
}
