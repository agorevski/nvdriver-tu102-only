//! Atomic persistent per-GPU profile store.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::gpu::{normalize_bdf, DiscoveredGpu, GpuFamily};
use crate::sys;

pub const DEFAULT_STATE_PATH: &str = "/var/lib/nvdriver/profiles.conf";
pub const SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileStatus {
    Unprofiled,
    Probing,
    Calibrated,
    Demoted,
    /// Calibration exhausted all allowed rungs (or the floor rung crashed) — no validated override.
    Failed,
}

impl ProfileStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unprofiled => "unprofiled",
            Self::Probing => "probing",
            Self::Calibrated => "calibrated",
            Self::Demoted => "demoted",
            Self::Failed => "failed",
        }
    }

    pub fn try_parse(s: &str) -> Option<Self> {
        match s.trim() {
            "unprofiled" => Some(Self::Unprofiled),
            "probing" => Some(Self::Probing),
            "calibrated" => Some(Self::Calibrated),
            "demoted" => Some(Self::Demoted),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// Clock domain of a VF offset: core (`Gpc`) or memory (`Hbm`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockDomain {
    Hbm,
    Gpc,
}

/// Persisted capability record for one physical GPU (keyed by hardware DSN/UUID).
#[derive(Clone, Debug, PartialEq)]
pub struct GpuProfile {
    pub id: String,
    /// TU102 VF offsets in NVML MHz, never NDIV. A pending pair must be undone,
    /// not replayed, after an interrupted write or probe.
    pub vf: Option<VfProfile>,
    pub family: GpuFamily,
    pub pci_device: u16,
    pub last_bdf: String,
    pub uuid: Option<String>,
    pub status: ProfileStatus,
    pub updated_epoch: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VfProfile {
    pub vbios: String,
    pub mhz: [u16; 2],
    pub pending: bool,
}

impl GpuProfile {
    pub fn new_for_gpu(gpu: &DiscoveredGpu) -> Self {
        Self {
            id: gpu.id.clone(),
            vf: None,
            family: gpu.family,
            pci_device: gpu.pci_device,
            last_bdf: gpu.bdf.clone(),
            uuid: gpu.uuid.clone(),
            status: ProfileStatus::Unprofiled,
            updated_epoch: now_epoch(),
        }
    }

    /// True if this profile is keyed by a hardware-bound identifier (`dsn:` or `uuid:`) rather
    /// than a slot-only `bdf:` fallback.
    pub fn has_stable_identity(&self) -> bool {
        !self.id.starts_with("bdf:")
    }

    pub fn touch_metadata(&mut self, gpu: &DiscoveredGpu) {
        self.family = gpu.family;
        self.pci_device = gpu.pci_device;
        self.last_bdf = gpu.bdf.clone();
        if gpu.uuid.is_some() {
            self.uuid = gpu.uuid.clone();
        }
    }
}

/// Validates and canonicalizes a persistent GPU hardware identifier (`dsn:`, `uuid:`, or `pci:`)
/// so malformed CLI selectors (e.g. containing `,`, `=`, `|`, or whitespace) can never corrupt
/// `profiles.conf`.
pub fn canonicalize_hardware_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("dsn:")
        .or_else(|| trimmed.strip_prefix("DSN:"))
    {
        if !hex.is_empty() && hex.len() <= 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let val = u64::from_str_radix(hex, 16).ok()?;
            return Some(format!("dsn:{val:016x}"));
        }
        return None;
    }
    if let Some(uuid) = trimmed
        .strip_prefix("uuid:")
        .or_else(|| trimmed.strip_prefix("UUID:"))
    {
        if !uuid.is_empty()
            && uuid
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Some(format!("uuid:{uuid}"));
        }
        return None;
    }
    if let Some(bdf) = trimmed
        .strip_prefix("pci:")
        .or_else(|| trimmed.strip_prefix("PCI:"))
    {
        let canonical = normalize_bdf(bdf)?;
        return Some(format!("pci:{canonical}"));
    }
    None
}

/// Collection of per-GPU profiles persisted in `profiles.conf`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileStore {
    pub schema_version: u32,
    /// Monotonic counter bumped on every `reset` so deferred pre-reset fault retries cannot
    /// recreate or demote a profile after `reset` cleared it.
    pub reset_gen: u64,
    /// Highest `reset_gen` from an unfiltered (all-GPU) `reset`.
    pub global_reset_gen: u64,
    /// Per-GPU (`gpu_id -> reset_gen`) reset generations persisted independently of `profiles`
    /// so targeted resets affect only that GPU and survive subsequent recalibration.
    pub gpu_reset_gens: BTreeMap<String, u64>,
    /// Boot UUID associated with `global_reset_ts_us` / `gpu_reset_ts_us` so monotonic kmsg
    /// timestamps from a prior boot never reject faults after reboot.
    pub reset_boot_id: Option<String>,
    /// Monotonic `/dev/kmsg` timestamp (us) of the latest unfiltered `reset` in `reset_boot_id`.
    pub global_reset_ts_us: u64,
    /// Per-GPU monotonic `/dev/kmsg` timestamp (us) of the latest targeted `reset` in `reset_boot_id`.
    pub gpu_reset_ts_us: BTreeMap<String, u64>,
    pub profiles: BTreeMap<String, GpuProfile>,
}

fn parse_err(line_no: usize, msg: impl std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("profiles.conf line {line_no}: {msg}"),
    )
}

fn parse_bool_field(val: &str, line_no: usize, key: &str) -> io::Result<bool> {
    match val {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(parse_err(line_no, format!("invalid {key}: {val:?}"))),
    }
}

impl ProfileStore {
    pub fn new() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            reset_gen: 0,
            global_reset_gen: 0,
            gpu_reset_gens: BTreeMap::new(),
            reset_boot_id: None,
            global_reset_ts_us: 0,
            gpu_reset_ts_us: BTreeMap::new(),
            profiles: BTreeMap::new(),
        }
    }

    /// Returns the effective reset generation for `gpu_id`, combining global resets and
    /// GPU-specific targeted resets.
    pub fn effective_reset_gen(&self, gpu_id: &str) -> u64 {
        let key = canonicalize_hardware_id(gpu_id);
        let specific = key
            .as_deref()
            .and_then(|k| self.gpu_reset_gens.get(k))
            .or_else(|| self.gpu_reset_gens.get(gpu_id))
            .copied()
            .unwrap_or(0);
        self.global_reset_gen.max(specific)
    }

    /// Returns the effective monotonic `/dev/kmsg` reset timestamp boundary (us) for `gpu_id`
    /// ONLY when a known `current_boot_id` matches `self.reset_boot_id`.
    pub fn effective_reset_ts_us(
        &self,
        gpu_id: &str,
        current_boot_id: Option<&str>,
    ) -> Option<u64> {
        let cur_boot = current_boot_id.filter(|s| !s.is_empty())?;
        if self.reset_boot_id.as_deref() != Some(cur_boot) {
            return None;
        }
        let key = canonicalize_hardware_id(gpu_id);
        let specific = key
            .as_deref()
            .and_then(|k| self.gpu_reset_ts_us.get(k))
            .or_else(|| self.gpu_reset_ts_us.get(gpu_id))
            .copied()
            .unwrap_or(0);
        let ts = self.global_reset_ts_us.max(specific);
        (ts > 0).then_some(ts)
    }

    fn sync_reset_boot_id(&mut self, known_boot_id: &str) {
        if self.reset_boot_id.as_deref() != Some(known_boot_id) {
            self.reset_boot_id = Some(known_boot_id.to_string());
            self.global_reset_ts_us = 0;
            self.gpu_reset_ts_us.clear();
        }
    }

    /// Advances `reset_gen` and marks all GPUs as reset at the new generation (and records the
    /// kmsg timestamp boundary only when a known `boot_id` is available).
    pub fn record_global_reset(&mut self, boot_id: Option<&str>, kmsg_ts_us: Option<u64>) {
        self.reset_gen = self.reset_gen.saturating_add(1);
        self.global_reset_gen = self.reset_gen;
        if let (Some(known_boot), Some(ts)) = (
            boot_id.filter(|s| !s.is_empty()),
            kmsg_ts_us.filter(|&t| t > 0),
        ) {
            self.sync_reset_boot_id(known_boot);
            self.global_reset_ts_us = self.global_reset_ts_us.max(ts);
        }
    }

    /// Advances `reset_gen` once and records it for each valid, canonicalized GPU hardware ID
    /// (recording kmsg timestamp boundaries only when a known `boot_id` is available).
    pub fn record_gpu_resets<'a>(
        &mut self,
        gpu_ids: impl IntoIterator<Item = &'a str>,
        boot_id: Option<&str>,
        kmsg_ts_us: Option<u64>,
    ) {
        let valid_ts = boot_id
            .filter(|s| !s.is_empty())
            .zip(kmsg_ts_us.filter(|&t| t > 0));
        let mut bumped = false;
        for raw_id in gpu_ids {
            let Some(id) = canonicalize_hardware_id(raw_id) else {
                continue;
            };
            if !bumped {
                self.reset_gen = self.reset_gen.saturating_add(1);
                bumped = true;
                if let Some((known_boot, _)) = valid_ts {
                    self.sync_reset_boot_id(known_boot);
                }
            }
            self.gpu_reset_gens.insert(id.clone(), self.reset_gen);
            if let Some((_, ts)) = valid_ts {
                let entry = self.gpu_reset_ts_us.entry(id).or_insert(0);
                *entry = (*entry).max(ts);
            }
        }
    }

    /// Loads `profiles.conf`, returning an empty store ONLY for `ErrorKind::NotFound`.
    /// Malformed fields, corrupt recovery breadcrumbs, and unsupported schema versions return
    /// an `InvalidData` error.
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::new()),
            Err(e) => Err(e),
        }
    }

    pub fn parse(text: &str) -> io::Result<Self> {
        let mut store = Self::new();
        let mut cur_id: Option<String> = None;
        let mut saw_schema = false;
        let mut saw_content = false;

        for (idx, raw_line) in text.lines().enumerate() {
            let line_no = idx + 1;
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            saw_content = true;
            if line.starts_with('[') {
                let sec = line
                    .strip_prefix('[')
                    .and_then(|l| l.strip_suffix(']'))
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        parse_err(line_no, format!("malformed section header: {line:?}"))
                    })?;
                let id = sec.to_string();
                store
                    .profiles
                    .entry(id.clone())
                    .or_insert_with(|| GpuProfile {
                        id: id.clone(),
                        vf: None,
                        family: GpuFamily::Other,
                        pci_device: 0,
                        last_bdf: String::new(),
                        uuid: None,
                        status: ProfileStatus::Unprofiled,
                        updated_epoch: 0,
                    });
                cur_id = Some(id);
                continue;
            }
            let (k, v) = line
                .split_once('=')
                .ok_or_else(|| parse_err(line_no, format!("expected key = value, got {line:?}")))?;
            let key = k.trim();
            let val = v.trim();
            if cur_id.is_none() {
                if key == "schema_version" {
                    let ver = val.parse::<u32>().map_err(|_| {
                        parse_err(line_no, format!("invalid schema_version: {val:?}"))
                    })?;
                    if ver != 1 && ver != SCHEMA_VERSION {
                        return Err(parse_err(
                            line_no,
                            format!(
                                "unsupported schema_version {ver} (supported: 1..={SCHEMA_VERSION})"
                            ),
                        ));
                    }
                    store.schema_version = ver;
                    saw_schema = true;
                    continue;
                }
                if key == "reset_gen" {
                    store.reset_gen = val
                        .parse::<u64>()
                        .map_err(|_| parse_err(line_no, format!("invalid reset_gen: {val:?}")))?;
                    continue;
                }
                if key == "global_reset_gen" {
                    store.global_reset_gen = val.parse::<u64>().map_err(|_| {
                        parse_err(line_no, format!("invalid global_reset_gen: {val:?}"))
                    })?;
                    continue;
                }
                if key == "gpu_reset_gens" {
                    for part in val.split(',') {
                        let entry = part.trim();
                        if entry.is_empty() || entry == "none" {
                            continue;
                        }
                        let (id_str, gen_str) = entry.split_once('=').ok_or_else(|| {
                            parse_err(line_no, format!("invalid gpu_reset_gens entry: {entry:?}"))
                        })?;
                        let id = canonicalize_hardware_id(id_str).ok_or_else(|| {
                            parse_err(line_no, format!("invalid gpu_reset_gens id: {id_str:?}"))
                        })?;
                        let g = gen_str.trim().parse::<u64>().map_err(|_| {
                            parse_err(
                                line_no,
                                format!("invalid gpu_reset_gens value: {gen_str:?}"),
                            )
                        })?;
                        store.gpu_reset_gens.insert(id, g);
                        if g > store.reset_gen {
                            store.reset_gen = g;
                        }
                    }
                    continue;
                }
                if key == "reset_boot_id" {
                    if !val.is_empty() && val != "none" {
                        if !val
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                        {
                            return Err(parse_err(
                                line_no,
                                format!("invalid reset_boot_id: {val:?}"),
                            ));
                        }
                        store.reset_boot_id = Some(val.to_string());
                    }
                    continue;
                }
                if key == "global_reset_ts_us" {
                    store.global_reset_ts_us = val.parse::<u64>().map_err(|_| {
                        parse_err(line_no, format!("invalid global_reset_ts_us: {val:?}"))
                    })?;
                    continue;
                }
                if key == "gpu_reset_ts_us" {
                    for part in val.split(',') {
                        let entry = part.trim();
                        if entry.is_empty() || entry == "none" {
                            continue;
                        }
                        let (id_str, ts_str) = entry.split_once('=').ok_or_else(|| {
                            parse_err(line_no, format!("invalid gpu_reset_ts_us entry: {entry:?}"))
                        })?;
                        let id = canonicalize_hardware_id(id_str).ok_or_else(|| {
                            parse_err(line_no, format!("invalid gpu_reset_ts_us id: {id_str:?}"))
                        })?;
                        let ts = ts_str.trim().parse::<u64>().map_err(|_| {
                            parse_err(
                                line_no,
                                format!("invalid gpu_reset_ts_us value: {ts_str:?}"),
                            )
                        })?;
                        store.gpu_reset_ts_us.insert(id, ts);
                    }
                    continue;
                }
                if key == "pending_reset_bdfs" {
                    // Kernel NDIV-map reset intents of earlier tuner versions: nothing to clear.
                    continue;
                }
                return Err(parse_err(
                    line_no,
                    format!("unexpected top-level key {key:?} outside profile section"),
                ));
            }
            let prof = cur_id
                .as_ref()
                .and_then(|id| store.profiles.get_mut(id))
                .expect("section inserted above");
            match key {
                "tu102_vf_mhz" => {
                    let fields: Vec<_> = val.split_whitespace().collect();
                    let [vbios, core, memory, pending] = fields.as_slice() else {
                        return Err(parse_err(line_no, "invalid TU102 VF record"));
                    };
                    if prof.vf.is_some()
                        || !vbios.bytes().all(|b| b.is_ascii_hexdigit() || b == b'.')
                    {
                        return Err(parse_err(line_no, "duplicate or invalid TU102 VF record"));
                    }
                    let mhz = |s: &str| {
                        s.parse()
                            .map_err(|_| parse_err(line_no, "invalid VF offset"))
                    };
                    prof.vf = Some(VfProfile {
                        vbios: vbios.to_string(),
                        mhz: [mhz(core)?, mhz(memory)?],
                        pending: parse_bool_field(pending, line_no, key)?,
                    });
                }
                "family" => {
                    prof.family = GpuFamily::try_parse(val)
                        .ok_or_else(|| parse_err(line_no, format!("invalid family: {val:?}")))?;
                }
                "pci_device" => {
                    let hex = val
                        .strip_prefix("0x")
                        .or_else(|| val.strip_prefix("0X"))
                        .unwrap_or(val);
                    prof.pci_device = u16::from_str_radix(hex, 16)
                        .map_err(|_| parse_err(line_no, format!("invalid pci_device: {val:?}")))?;
                }
                "last_bdf" => {
                    prof.last_bdf = if val.is_empty() {
                        String::new()
                    } else {
                        normalize_bdf(val).unwrap_or_else(|| val.to_string())
                    };
                }
                "uuid" => {
                    prof.uuid = if val.is_empty() {
                        None
                    } else {
                        Some(val.to_string())
                    };
                }
                "status" => {
                    prof.status = ProfileStatus::try_parse(val)
                        .ok_or_else(|| parse_err(line_no, format!("invalid status: {val:?}")))?;
                }
                // NDIV-ladder fields of earlier tuner versions: the driver no longer has those
                // clock maps, so they are read and dropped.
                "hbm_ndiv"
                | "hbm_min_bad_ndiv"
                | "gpc_ndiv"
                | "gpc_min_bad_ndiv"
                | "hbm_bw_gbps"
                | "sm_gflops"
                | "testing_domain"
                | "testing_ndiv"
                | "pending_restore_hbm"
                | "pending_restore_gpc"
                | "pending_sysfs_sync"
                | "pending_sync_hbm"
                | "pending_confirm_hbm"
                | "pending_confirm_hbm_baseline"
                | "pending_confirm_hbm_boot_id"
                | "pending_sync_gpc"
                | "pending_retire_bdf"
                | "pending_retire_bdfs"
                | "demotions" => {}
                "updated_epoch" => {
                    prof.updated_epoch = val.parse::<u64>().map_err(|_| {
                        parse_err(line_no, format!("invalid updated_epoch: {val:?}"))
                    })?;
                }
                _ => {
                    return Err(parse_err(line_no, format!("unknown profile key {key:?}")));
                }
            }
        }
        if saw_content && !saw_schema {
            return Err(parse_err(1, "missing required schema_version header"));
        }
        if store.global_reset_gen > store.reset_gen {
            store.reset_gen = store.global_reset_gen;
        }
        for prof in store.profiles.values() {
            if prof.vf.as_ref().is_some_and(|vf| {
                prof.family != GpuFamily::Tu102
                    || prof.pci_device != 0x1e30
                    || vf.mhz == [0, 0]
                    || prof.uuid.is_none()
                    || (!vf.pending && prof.status != ProfileStatus::Calibrated)
            }) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "incompatible VF profile",
                ));
            }
        }
        Ok(store)
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str("# Managed by nvdriver-tune (per-GPU silicon capability store)\n");
        out.push_str(&format!("schema_version = {}\n", SCHEMA_VERSION));
        if self.reset_gen > 0 {
            out.push_str(&format!("reset_gen = {}\n", self.reset_gen));
        }
        if self.global_reset_gen > 0 {
            out.push_str(&format!("global_reset_gen = {}\n", self.global_reset_gen));
        }
        if !self.gpu_reset_gens.is_empty() {
            let formatted: Vec<String> = self
                .gpu_reset_gens
                .iter()
                .filter_map(|(id, g)| canonicalize_hardware_id(id).map(|cid| format!("{cid}={g}")))
                .collect();
            if !formatted.is_empty() {
                out.push_str(&format!("gpu_reset_gens = {}\n", formatted.join(",")));
            }
        }
        if let Some(boot_id) = &self.reset_boot_id {
            out.push_str(&format!("reset_boot_id = {boot_id}\n"));
        }
        if self.global_reset_ts_us > 0 {
            out.push_str(&format!(
                "global_reset_ts_us = {}\n",
                self.global_reset_ts_us
            ));
        }
        if !self.gpu_reset_ts_us.is_empty() {
            let formatted: Vec<String> = self
                .gpu_reset_ts_us
                .iter()
                .filter_map(|(id, ts)| {
                    (*ts > 0)
                        .then(|| canonicalize_hardware_id(id).map(|cid| format!("{cid}={ts}")))
                        .flatten()
                })
                .collect();
            if !formatted.is_empty() {
                out.push_str(&format!("gpu_reset_ts_us = {}\n", formatted.join(",")));
            }
        }
        for p in self.profiles.values() {
            let status = p.status;
            out.push('\n');
            out.push_str(&format!("[{}]\n", p.id));
            out.push_str(&format!("family = {}\n", p.family.as_str()));
            out.push_str(&format!("pci_device = 0x{:04x}\n", p.pci_device));
            out.push_str(&format!("last_bdf = {}\n", p.last_bdf));
            if let Some(u) = &p.uuid {
                out.push_str(&format!("uuid = {u}\n"));
            }
            out.push_str(&format!("status = {}\n", status.as_str()));
            if let Some(vf) = &p.vf {
                out.push_str(&format!(
                    "tu102_vf_mhz = {} {} {} {}\n",
                    vf.vbios, vf.mhz[0], vf.mhz[1], vf.pending
                ));
            }
            out.push_str(&format!("updated_epoch = {}\n", p.updated_epoch));
        }
        out
    }

    /// Writes `profiles.conf` durably (`open parent dir` -> `write` -> `sync_all` -> atomic
    /// `rename` -> parent `dir.sync_all`), removing the temporary file if any step fails.
    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        let parent = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        fs::create_dir_all(parent)?;
        // Open parent directory BEFORE committing so we never rename without being able to fsync.
        let dir = File::open(parent)?;
        let tmp = tmp_path(path);
        let mut cleanup = TempFileGuard {
            path: tmp.clone(),
            armed: true,
        };
        {
            let mut f = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&tmp)?;
            f.write_all(self.serialize().as_bytes())?;
            f.sync_all()?;
        }
        fs::rename(&tmp, path)?;
        cleanup.armed = false;
        dir.sync_all()?;
        Ok(())
    }
}

struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".tmp.{}", sys::current_pid()));
    PathBuf::from(s)
}

/// Exclusive advisory `flock` guard protecting `profiles.conf` across concurrent invocations.
pub struct StateLock {
    file: File,
}

impl StateLock {
    pub fn acquire(state_path: &Path) -> io::Result<Self> {
        let parent = match state_path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        fs::create_dir_all(parent)?;
        let mut lock_os = state_path.as_os_str().to_os_string();
        lock_os.push(".lock");
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(PathBuf::from(lock_os))?;
        let rc = unsafe { sys::flock(file.as_raw_fd(), sys::LOCK_EX) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { file })
    }
}

impl Drop for StateLock {
    fn drop(&mut self) {
        unsafe {
            let _ = sys::flock(self.file.as_raw_fd(), sys::LOCK_UN);
        }
    }
}

pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_gpu() -> DiscoveredGpu {
        DiscoveredGpu {
            bdf: "0000:81:00.0".into(),
            id: "dsn:0123456789abcdef".into(),
            dsn: Some(0x0123_4567_89ab_cdef),
            uuid: Some("GPU-11223344-5566-7788-99aa-bbccddeeff00".into()),
            minor: Some(0),
            pci_device: 0x1e30,
            family: GpuFamily::Tu102,
        }
    }

    #[test]
    fn round_trip_serialize_and_parse() {
        let mut store = ProfileStore::new();
        let mut prof = GpuProfile::new_for_gpu(&sample_gpu());
        prof.status = ProfileStatus::Calibrated;
        prof.vf = Some(VfProfile {
            vbios: "90.02.01.00.01".into(),
            mhz: [40, 100],
            pending: false,
        });
        store.record_gpu_resets(
            ["dsn:0123456789abcdef"],
            Some("boot-uuid-1"),
            Some(42_000_000),
        );
        store.profiles.insert(prof.id.clone(), prof.clone());

        let parsed = ProfileStore::parse(&store.serialize()).unwrap();
        assert_eq!(parsed.schema_version, SCHEMA_VERSION);
        assert_eq!(parsed.reset_gen, 1);
        assert_eq!(parsed.effective_reset_gen("dsn:0123456789abcdef"), 1);
        assert_eq!(parsed.effective_reset_gen("dsn:other"), 0);
        assert_eq!(
            parsed.effective_reset_ts_us("dsn:0123456789abcdef", Some("boot-uuid-1")),
            Some(42_000_000)
        );
        assert_eq!(
            parsed.effective_reset_ts_us("dsn:0123456789abcdef", Some("boot-uuid-2")),
            None
        );
        let p2 = parsed.profiles.get(&prof.id).unwrap();
        assert_eq!(p2.vf, prof.vf);
        assert_eq!(p2.status, ProfileStatus::Calibrated);
    }

    /// A store written by an earlier tuner keeps loading: its NDIV-ladder keys and kernel map
    /// reset intents are dropped, malformed values of known keys are still refused.
    #[test]
    fn legacy_ndiv_keys_are_dropped_and_bad_schema_refused() {
        let legacy = "\
schema_version = 2
pending_reset_bdfs = gv100:0000:82:00.0|dsn:fedcba9876543210

[dsn:0000000000000001]
family = gv100
pci_device = 0x1db5
last_bdf = 0000:81:00.0
status = calibrated
hbm_ndiv = 78
gpc_ndiv = 184
testing_domain = none
testing_ndiv = 0
demotions = 2
";
        let loaded = ProfileStore::parse(legacy).unwrap();
        let p = &loaded.profiles["dsn:0000000000000001"];
        assert_eq!(
            (p.family, p.status),
            (GpuFamily::Other, ProfileStatus::Calibrated)
        );
        let reloaded = ProfileStore::parse(&loaded.serialize()).unwrap();
        assert_eq!(reloaded, loaded);
        for bad in [
            "schema_version = 99\n",
            "schema_version = 2\n[dsn:1]\nstatus = bogus\n",
        ] {
            assert_eq!(
                ProfileStore::parse(bad).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }
}
