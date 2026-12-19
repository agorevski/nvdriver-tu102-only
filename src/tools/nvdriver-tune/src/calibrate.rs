//! Orchestrator for TU102 VF-offset profile application, idle-only calibration, and live fault
//! ratcheting.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::bench::{self, ProbeOutcome};
use crate::gpu::{
    discover_gpus_in, normalize_bdf, pci_gpu_id_of_bdf, read_hwmon_sample, DiscoveredGpu,
    GpuFamily, HwmonSample,
};
use crate::kmsg::{FaultEvent, FaultKind, KmsgTail};
use crate::profile::{
    canonicalize_hardware_id, ClockDomain, GpuProfile, ProfileStatus, ProfileStore, StateLock,
};
use crate::sys;
use crate::sysfs::{
    is_gpu_open_by_other_process, load_modprobe_overrides, read_param, ManualOverrides,
    MODPROBE_DIR, SYSFS_PARAMS_DIR,
};
use crate::turing::{self, VfAction, VfControl};

pub const MAX_PROBE_TEMP_C: u32 = 80;
pub const MAX_IDLE_UTIL_PCT: u32 = 5;

/// Returns true if `gpu` matches an optional `--gpu <bdf|id>` CLI filter.
pub fn matches_gpu_filter(gpu: &DiscoveredGpu, filter: Option<&str>) -> bool {
    let Some(target) = filter else {
        return true;
    };
    if gpu.id == target || gpu.bdf == target {
        return true;
    }
    if canonicalize_hardware_id(target).is_some_and(|cid| cid.eq_ignore_ascii_case(&gpu.id)) {
        return true;
    }
    normalize_bdf(target).is_some_and(|b| b == gpu.bdf)
}

/// Returns true if persisted `prof` matches an optional `--gpu <bdf|id>` filter given the current
/// discovered GPU inventory.
///
/// Explicit hardware ID filters (`dsn:...` / `uuid:...`) always select that profile even if the
/// card moved or is offline. BDF filters resolve to the current occupant of that slot first so a
/// historical `last_bdf` cannot match a moved-away card when another GPU now occupies that slot;
/// only when the slot is currently empty does a BDF filter fall back to `prof.last_bdf`.
pub fn matches_profile_filter(
    prof: &GpuProfile,
    gpus: &[DiscoveredGpu],
    filter: Option<&str>,
) -> bool {
    let Some(target) = filter else {
        return true;
    };
    if prof.id == target
        || canonicalize_hardware_id(target).is_some_and(|cid| cid.eq_ignore_ascii_case(&prof.id))
    {
        return true;
    }
    if let Some(norm_bdf) = normalize_bdf(target) {
        if let Some(occupant) = gpus.iter().find(|g| g.bdf == norm_bdf) {
            return prof.id == occupant.id;
        }
        return normalize_bdf(&prof.last_bdf).as_deref() == Some(norm_bdf.as_str());
    }
    gpus.iter()
        .any(|g| g.id == prof.id && matches_gpu_filter(g, Some(target)))
}

/// Injectable system/hardware backend so every calibration & ratchet path is unit-testable.
pub trait TuneBackend {
    fn discover_gpus(&self) -> Vec<DiscoveredGpu>;
    fn manual_overrides(&self) -> ManualOverrides;
    fn read_hwmon(&self, bdf: &str) -> HwmonSample;
    fn is_gpu_busy(&self, gpu: &DiscoveredGpu) -> bool;
    fn drain_kmsg_events(&mut self) -> Vec<FaultEvent>;
    fn requeue_kmsg_events(&mut self, events: Vec<FaultEvent>);
    fn vf_limits(&self) -> [u16; 2] {
        [0; 2]
    }
    fn settle_vf(&self, _gpu: &DiscoveredGpu) {}
    fn open_vf(&mut self, _gpu: &DiscoveredGpu) -> Option<Box<dyn VfControl>> {
        None
    }
    fn probe_vf(
        &mut self,
        _gpu: &DiscoveredGpu,
        _domain: ClockDomain,
        _peak: &mut u32,
    ) -> ProbeOutcome {
        ProbeOutcome::Unavailable
    }
    fn current_boot_id(&self) -> Option<String> {
        sys::read_boot_id()
    }
    fn current_kmsg_ts_us(&self) -> Option<u64> {
        sys::monotonic_us()
    }
}

/// Real Linux backend backed by sysfs, procfs, `/dev/kmsg`, NVML and dynamic `libcuda.so.1`.
pub struct LinuxBackend {
    pub sys_pci_root: PathBuf,
    pub proc_root: PathBuf,
    pub params_dir: PathBuf,
    pub modprobe_dir: PathBuf,
    pub dry_run: bool,
    pub hbm_probe_duration: Duration,
    pub sm_probe_duration: Duration,
    pub settle_duration: Duration,
    kmsg: Option<KmsgTail>,
    kmsg_open_err: Option<String>,
    /// Events drained during a probe that belong to other GPUs (or unattributed multi-GPU events)
    /// and must be forwarded to the live fault handler instead of dropped.
    pending_kmsg: VecDeque<FaultEvent>,
    my_pid: u32,
}

impl LinuxBackend {
    pub fn new(dry_run: bool) -> Self {
        let (kmsg, kmsg_open_err) = match KmsgTail::open_at_end() {
            Ok(tail) => (Some(tail), None),
            Err(e) => (None, Some(e.to_string())),
        };
        Self {
            sys_pci_root: PathBuf::from("/sys/bus/pci/devices"),
            proc_root: PathBuf::from("/proc"),
            params_dir: PathBuf::from(SYSFS_PARAMS_DIR),
            modprobe_dir: PathBuf::from(MODPROBE_DIR),
            dry_run,
            hbm_probe_duration: Duration::from_millis(1500),
            sm_probe_duration: Duration::from_millis(2000),
            settle_duration: Duration::from_millis(2500),
            kmsg,
            kmsg_open_err,
            pending_kmsg: VecDeque::new(),
            my_pid: sys::current_pid(),
        }
    }

    /// Ensures `/dev/kmsg` is open for live watch mode, failing with the open error if unavailable.
    pub fn ensure_kmsg(&mut self) -> io::Result<()> {
        if self.kmsg.is_some() {
            return Ok(());
        }
        match KmsgTail::open_at_end() {
            Ok(tail) => {
                self.kmsg = Some(tail);
                self.kmsg_open_err = None;
                Ok(())
            }
            Err(e) => {
                self.kmsg_open_err = Some(e.to_string());
                Err(io::Error::new(
                    e.kind(),
                    format!("cannot open /dev/kmsg for live fault monitoring: {e}"),
                ))
            }
        }
    }

    fn pull_raw_kmsg(&mut self) -> Vec<FaultEvent> {
        let mut out: Vec<FaultEvent> = self.pending_kmsg.drain(..).collect();
        if let Some(tail) = self.kmsg.as_mut() {
            out.extend(tail.drain_events());
        }
        out
    }

    /// Checks for a fault on `bdf` during the active probe while preserving any events for other
    /// GPUs (or unattributed events) in `self.pending_kmsg` for the live handler.
    fn check_gpu_fault(&mut self, bdf: &str) -> Option<String> {
        let events = self.pull_raw_kmsg();
        let target_gpu_id = pci_gpu_id_of_bdf(bdf);
        let mut iter = events.into_iter();
        while let Some(ev) = iter.next() {
            let attributed_to_this = if let Some(ref ev_bdf) = ev.bdf {
                ev_bdf == bdf
            } else if let Some(ev_gid) = ev.gpu_id {
                target_gpu_id.is_some_and(|gid| gid == ev_gid)
            } else {
                false
            };
            if !attributed_to_this {
                self.pending_kmsg.push_back(ev);
                continue;
            }
            let reason = match ev.kind {
                FaultKind::SmFault { xid } => format!("kernel Xid {xid} (SM fault) during probe"),
                FaultKind::HbmEccXid { xid } => {
                    format!("kernel Xid {xid} (memory ECC) during probe")
                }
            };
            // Preserve any remaining drained events for the live handler.
            self.pending_kmsg.extend(iter);
            return Some(reason);
        }
        None
    }
}

impl TuneBackend for LinuxBackend {
    fn discover_gpus(&self) -> Vec<DiscoveredGpu> {
        discover_gpus_in(
            &self.sys_pci_root,
            &self.proc_root.join("driver/nvidia/gpus"),
        )
    }

    fn manual_overrides(&self) -> ManualOverrides {
        load_modprobe_overrides(&self.modprobe_dir)
    }

    fn read_hwmon(&self, bdf: &str) -> HwmonSample {
        read_hwmon_sample(&self.sys_pci_root, bdf)
    }

    /// Distinguishes unknown from idle: missing device minor, unreadable `/proc`, missing
    /// temperature, or missing GPU utilization are treated as busy (unsafe to probe).
    fn is_gpu_busy(&self, gpu: &DiscoveredGpu) -> bool {
        if bench::is_gpu_teardown_pending(&gpu.bdf) {
            return true;
        }
        let Some(minor) = gpu.minor else {
            return true;
        };
        if is_gpu_open_by_other_process(&self.proc_root, minor, self.my_pid) {
            return true;
        }
        let hw = self.read_hwmon(&gpu.bdf);
        let Some(temp_c) = hw.temp_c else {
            return true;
        };
        if temp_c >= MAX_PROBE_TEMP_C {
            return true;
        }
        let Some(util_pct) = hw.gpu_util_pct else {
            return true;
        };
        util_pct > MAX_IDLE_UTIL_PCT
    }

    fn drain_kmsg_events(&mut self) -> Vec<FaultEvent> {
        self.pull_raw_kmsg()
    }

    fn requeue_kmsg_events(&mut self, events: Vec<FaultEvent>) {
        // Prepend preserved events ahead of any newer queued events to maintain chronological order.
        for ev in events.into_iter().rev() {
            self.pending_kmsg.push_front(ev);
        }
    }

    fn vf_limits(&self) -> [u16; 2] {
        turing::operator_limits()
    }

    fn settle_vf(&self, gpu: &DiscoveredGpu) {
        // The most recent utilization sample can still reflect this process's probe.
        let deadline = Instant::now() + self.settle_duration;
        while self.is_gpu_busy(gpu) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn open_vf(&mut self, gpu: &DiscoveredGpu) -> Option<Box<dyn VfControl>> {
        if self.dry_run
            || turing::BOOT_OFFSETS
                .iter()
                .any(|key| read_param(&self.params_dir, key).as_deref().ok() != Some("0"))
        {
            return None;
        }
        bench::VfDevice::open(gpu).map(|d| Box::new(d) as Box<dyn VfControl>)
    }

    fn probe_vf(
        &mut self,
        gpu: &DiscoveredGpu,
        domain: ClockDomain,
        peak: &mut u32,
    ) -> ProbeOutcome {
        if self.dry_run || self.ensure_kmsg().is_err() {
            return ProbeOutcome::Unavailable;
        }
        self.run_probe_domain(gpu, peak, domain)
    }
}

fn probe_busy_guard(
    proc_root: &Path,
    sys_pci: &Path,
    bdf: &str,
    minor: Option<u32>,
    my_pid: u32,
) -> bool {
    minor.is_none_or(|m| is_gpu_open_by_other_process(proc_root, m, my_pid))
        || read_hwmon_sample(sys_pci, bdf)
            .temp_c
            .is_none_or(|t| t >= MAX_PROBE_TEMP_C)
}

impl LinuxBackend {
    fn run_probe_domain(
        &mut self,
        gpu: &DiscoveredGpu,
        peak: &mut u32,
        domain: ClockDomain,
    ) -> ProbeOutcome {
        let sys_pci = self.sys_pci_root.clone();
        let proc_root = self.proc_root.clone();
        let minor = gpu.minor;
        let my_pid = self.my_pid;
        let bdf = gpu.bdf.clone();
        let clk_sys_pci = self.sys_pci_root.clone();
        let clk_bdf = gpu.bdf.clone();
        let is_busy = || probe_busy_guard(&proc_root, &sys_pci, &bdf, minor, my_pid);
        let goal = bench::ClockGoal::Boost(peak);
        match domain {
            ClockDomain::Hbm => bench::run_hbm_probe(
                &bdf,
                self.hbm_probe_duration,
                goal,
                is_busy,
                || self.check_gpu_fault(&bdf),
                || read_hwmon_sample(&clk_sys_pci, &clk_bdf).mem_clock_mhz,
            ),
            ClockDomain::Gpc => bench::run_sm_probe(
                &bdf,
                self.sm_probe_duration,
                goal,
                is_busy,
                || self.check_gpu_fault(&bdf),
                || read_hwmon_sample(&clk_sys_pci, &clk_bdf).gpc_clock_mhz,
            ),
        }
    }
}

/// Summary of actions taken by an apply / calibrate / watch cycle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunReport {
    pub applied_gpus: usize,
    pub calibrated_gpus: usize,
    pub skipped_busy: usize,
}

fn save_if_enabled(store: &ProfileStore, state_path: Option<&Path>) -> io::Result<()> {
    if let Some(p) = state_path {
        store.save_atomic(p)?;
    }
    Ok(())
}

/// Updates metadata for GPUs with stable hardware identity and re-applies saved TU102 VF offsets.
pub fn reconcile_and_apply<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    state_path: Option<&Path>,
) -> io::Result<RunReport> {
    reconcile_and_apply_filtered(backend, store, state_path, None)
}

/// Same as [`reconcile_and_apply`], scoped strictly to `filter_gpu` when provided so a single-GPU
/// `calibrate --gpu` / `watch --gpu` invocation never alters other GPUs' profiles.
pub fn reconcile_and_apply_filtered<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    state_path: Option<&Path>,
    filter_gpu: Option<&str>,
) -> io::Result<RunReport> {
    let mut report = RunReport::default();
    let gpus = backend.discover_gpus();
    let mut dirty = false;
    for gpu in &gpus {
        if !matches_gpu_filter(gpu, filter_gpu) {
            continue;
        }
        // Never persist or restore profiles keyed solely by PCI slot (`bdf:...`).
        if !gpu.has_stable_identity() {
            continue;
        }
        if gpu.family == GpuFamily::Tu102 && !gpu.has_board_uuid() {
            continue;
        }
        let entry = store.profiles.entry(gpu.id.clone()).or_insert_with(|| {
            dirty = true;
            GpuProfile::new_for_gpu(gpu)
        });
        if entry.vf.is_some()
            && (entry.uuid != gpu.uuid
                || entry.family != gpu.family
                || entry.pci_device != gpu.pci_device)
        {
            // A move must not replace the identity that authorized a saved VF offset.
            continue;
        }
        if gpu.family == GpuFamily::Tu102 && (entry.family != gpu.family || entry.uuid != gpu.uuid)
        {
            *entry = GpuProfile::new_for_gpu(gpu);
            dirty = true;
        }
        if entry.last_bdf != gpu.bdf || entry.pci_device != gpu.pci_device {
            entry.touch_metadata(gpu);
            dirty = true;
        }
    }
    if dirty {
        save_if_enabled(store, state_path)?;
    }
    for gpu in &gpus {
        if gpu.family == GpuFamily::Tu102 && matches_gpu_filter(gpu, filter_gpu) {
            report.applied_gpus += usize::from(turing::manage(
                backend,
                store,
                state_path,
                gpu,
                VfAction::Apply,
            )?);
        }
    }
    Ok(report)
}

/// Resets saved profile(s): rolls back verified TU102 VF offsets, removes the matching profiles,
/// and advances the reset generation/boundary so queued pre-reset faults are discarded. Returns
/// the number of persisted profiles removed.
pub fn reset_profiles<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    state_path: Option<&Path>,
    filter: Option<&str>,
) -> io::Result<usize> {
    let discovered = backend.discover_gpus();
    for gpu in &discovered {
        if gpu.family == GpuFamily::Tu102 && matches_gpu_filter(gpu, filter) {
            turing::manage(backend, store, state_path, gpu, VfAction::Reset)?;
        }
    }
    let mut reset_gpu_ids: Vec<String> = Vec::new();
    let mut push_reset_id = |id: &str| {
        if let Some(canonical) = canonicalize_hardware_id(id) {
            if !reset_gpu_ids.iter().any(|x| x == &canonical) {
                reset_gpu_ids.push(canonical);
            }
        }
    };
    let before = store.profiles.len();
    if let Some(target) = filter {
        store.profiles.retain(|id, p| {
            let matches = matches_profile_filter(p, &discovered, Some(target));
            if matches {
                push_reset_id(id);
            }
            !matches
        });
        for g in &discovered {
            if matches_gpu_filter(g, Some(target)) {
                push_reset_id(&g.id);
            }
        }
        // An explicit hardware ID (`dsn:` / `uuid:` / `pci:`) of an offline GPU whose profile was
        // already absent still advances its per-GPU reset generation/boundary.
        if let Some(canonical_id) = canonicalize_hardware_id(target) {
            push_reset_id(&canonical_id);
        }
    } else {
        store.profiles.clear();
    }
    let cleared = before.saturating_sub(store.profiles.len());
    if let Some(path) = state_path {
        let boot_id = backend.current_boot_id();
        let reset_ts_us = backend.current_kmsg_ts_us();
        if filter.is_none() {
            store.record_global_reset(boot_id.as_deref(), reset_ts_us);
        } else if !reset_gpu_ids.is_empty() {
            store.record_gpu_resets(
                reset_gpu_ids.iter().map(String::as_str),
                boot_id.as_deref(),
                reset_ts_us,
            );
        }
        store.save_atomic(path)?;
    }
    Ok(cleared)
}

fn flush_kmsg_before_probe<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    state_path: Option<&Path>,
    filter_gpu: Option<&str>,
) -> io::Result<()> {
    let events = backend.drain_kmsg_events();
    let mut iter = events.into_iter();
    while let Some(ev) = iter.next() {
        if let Err(e) = handle_fault_event(backend, store, state_path, &ev, filter_gpu) {
            // Preserve `ev` AND all remaining events.
            let mut remaining = Vec::with_capacity(1 + iter.len());
            remaining.push(ev);
            remaining.extend(iter);
            backend.requeue_kmsg_events(remaining);
            return Err(e);
        }
    }
    Ok(())
}

/// Calibrates unprofiled (or `force`d) idle TU102 boards one by one, yielding immediately if a
/// user opens a GPU mid-probe.
pub fn calibrate_gpus<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    state_path: Option<&Path>,
    filter_gpu: Option<&str>,
    force: bool,
) -> io::Result<RunReport> {
    let mut report = reconcile_and_apply_filtered(backend, store, state_path, filter_gpu)?;
    let gpus = backend.discover_gpus();
    for gpu in &gpus {
        if !matches_gpu_filter(gpu, filter_gpu)
            || !gpu.has_stable_identity()
            || gpu.family != GpuFamily::Tu102
        {
            continue;
        }
        let needs_cal = store
            .profiles
            .get(&gpu.id)
            .is_none_or(|p| force || p.status == ProfileStatus::Unprofiled);
        if !needs_cal {
            continue;
        }
        if backend.is_gpu_busy(gpu) {
            report.skipped_busy += 1;
            continue;
        }
        if backend.vf_limits() == [0, 0] {
            continue;
        }
        flush_kmsg_before_probe(backend, store, state_path, filter_gpu)?;
        report.calibrated_gpus += usize::from(turing::manage(
            backend,
            store,
            state_path,
            gpu,
            VfAction::Calibrate { force },
        )?);
    }
    Ok(report)
}

fn resolve_fault_gpu<'a>(
    gpus: &'a [DiscoveredGpu],
    event: &FaultEvent,
) -> Option<&'a DiscoveredGpu> {
    if let Some(ref bdf) = event.bdf {
        return gpus.iter().find(|g| &g.bdf == bdf);
    }
    let gid = event.gpu_id?;
    let mut matches = gpus
        .iter()
        .filter(|g| pci_gpu_id_of_bdf(&g.bdf) == Some(gid));
    let first = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(first)
}

/// Returns `true` when `event` carries a `/dev/kmsg` monotonic timestamp emitted at or before
/// the persisted reset boundary for `gpu_id` in the current boot.
fn is_fault_before_reset(
    store: &ProfileStore,
    gpu_id: &str,
    event: &FaultEvent,
    current_boot_id: Option<&str>,
) -> bool {
    event.kmsg_ts_us.is_some_and(|ev_ts| {
        store
            .effective_reset_ts_us(gpu_id, current_boot_id)
            .is_some_and(|rst_ts| ev_ts <= rst_ts)
    })
}

/// Rolls a faulting TU102 board back to stock and demotes its profile. When `expected_gpu_id` is
/// `Some(id)`, binds the fault strictly to that hardware ID in a single discovery snapshot (so a
/// moved card still receives its demotion and a replacement card in the old slot never does).
fn handle_fault_event_bound<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    state_path: Option<&Path>,
    event: &FaultEvent,
    filter_gpu: Option<&str>,
    expected_gpu_id: Option<&str>,
) -> io::Result<bool> {
    let gpus = backend.discover_gpus();
    let gpu = match expected_gpu_id {
        Some(id) => gpus.iter().find(|g| g.id == id),
        None => resolve_fault_gpu(&gpus, event),
    };
    let Some(gpu) = gpu else {
        return Ok(false);
    };
    if !matches_gpu_filter(gpu, filter_gpu)
        || !gpu.has_stable_identity()
        || gpu.family != GpuFamily::Tu102
    {
        return Ok(false);
    }
    let boot_id = backend.current_boot_id();
    if is_fault_before_reset(store, &gpu.id, event, boot_id.as_deref()) {
        return Ok(false);
    }
    turing::manage(backend, store, state_path, gpu, VfAction::Fault)
}

/// Processes a single live `/dev/kmsg` fault event; returns whether a profile changed.
pub fn handle_fault_event<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    state_path: Option<&Path>,
    event: &FaultEvent,
    filter_gpu: Option<&str>,
) -> io::Result<bool> {
    handle_fault_event_bound(backend, store, state_path, event, filter_gpu, None)
}

/// Queued fault bound to the stable hardware identity and per-GPU reset generation observed
/// under `StateLock` when the batch was drained, so a deferred retry follows that physical card
/// across moves, never demotes a replacement occupant, and cannot reverse a reset.
struct BoundFaultEvent {
    gpu_id: String,
    event: FaultEvent,
    observed_reset_gen: u64,
}

/// Drains pending `/dev/kmsg` fault events and stamps the entire batch with each GPU's current
/// effective reset generation from the locked `store` snapshot.
fn drain_and_stamp_faults<B: TuneBackend>(
    backend: &mut B,
    store: &ProfileStore,
    retry_events: &mut VecDeque<BoundFaultEvent>,
    filter_gpu: Option<&str>,
) {
    let drained = backend.drain_kmsg_events();
    if drained.is_empty() {
        return;
    }
    let gpus = backend.discover_gpus();
    let boot_id = backend.current_boot_id();
    for event in drained {
        // Only enqueue events that resolve to a stable hardware identity at drain time.
        if let Some(gpu) = resolve_fault_gpu(&gpus, &event) {
            if gpu.has_stable_identity()
                && gpu.family == GpuFamily::Tu102
                && matches_gpu_filter(gpu, filter_gpu)
            {
                if is_fault_before_reset(store, &gpu.id, &event, boot_id.as_deref()) {
                    continue;
                }
                let observed_reset_gen = store.effective_reset_gen(&gpu.id);
                retry_events.push_back(BoundFaultEvent {
                    gpu_id: gpu.id.clone(),
                    event,
                    observed_reset_gen,
                });
            }
        }
    }
}

fn process_retry_events<B: TuneBackend>(
    backend: &mut B,
    store: &mut ProfileStore,
    persist_path: Option<&Path>,
    retry_events: &mut VecDeque<BoundFaultEvent>,
    filter_gpu: Option<&str>,
) {
    while let Some(item) = retry_events.pop_front() {
        let cur_gpu_gen = store.effective_reset_gen(&item.gpu_id);
        if cur_gpu_gen != item.observed_reset_gen {
            eprintln!(
                "nvdriver-tune: discarding pre-reset deferred fault for {} (gpu_reset_gen {} -> {})",
                item.gpu_id, item.observed_reset_gen, cur_gpu_gen
            );
            continue;
        }
        if let Err(e) = handle_fault_event_bound(
            backend,
            store,
            persist_path,
            &item.event,
            filter_gpu,
            Some(&item.gpu_id),
        ) {
            eprintln!("nvdriver-tune: fault rollback failed (retrying): {e}");
            retry_events.push_front(item);
            break;
        }
    }
}

pub fn run_watch_loop(
    state_path: &Path,
    dry_run: bool,
    filter_gpu: Option<&str>,
) -> io::Result<()> {
    let mut backend = LinuxBackend::new(dry_run);
    if !dry_run {
        backend.ensure_kmsg()?;
    }

    let mut dry_store = if dry_run {
        Some(ProfileStore::load(state_path)?)
    } else {
        None
    };

    let mut last_cal_attempt = Instant::now() - Duration::from_secs(600);
    let cal_interval = Duration::from_secs(30);
    let mut retry_events: VecDeque<BoundFaultEvent> = VecDeque::new();

    loop {
        let exhausted = bench::exhausted_teardown_gpus();
        if !exhausted.is_empty() {
            return Err(io::Error::other(format!(
                "unconfirmed CUDA context teardown exhausted retries on {}; exiting so service can restart cleanly",
                exhausted.join(", ")
            )));
        }
        if last_cal_attempt.elapsed() >= cal_interval {
            if let Some(store) = dry_store.as_mut() {
                let _ = calibrate_gpus(&mut backend, store, None, filter_gpu, false)?;
            } else {
                let _lock = StateLock::acquire(state_path)?;
                let mut store = ProfileStore::load(state_path)?;
                let _ = calibrate_gpus(
                    &mut backend,
                    &mut store,
                    Some(state_path),
                    filter_gpu,
                    false,
                )?;
            }
            last_cal_attempt = Instant::now();
        }

        // Drain, stamp and process retries under one `StateLock` snapshot so a concurrent
        // `reset` can never interleave between drain and stamping.
        if let Some(store) = dry_store.as_mut() {
            drain_and_stamp_faults(&mut backend, store, &mut retry_events, filter_gpu);
            if !retry_events.is_empty() {
                process_retry_events(&mut backend, store, None, &mut retry_events, filter_gpu);
            }
        } else {
            let _lock = StateLock::acquire(state_path)?;
            let mut store = ProfileStore::load(state_path)?;
            drain_and_stamp_faults(&mut backend, &store, &mut retry_events, filter_gpu);
            if !retry_events.is_empty() {
                process_retry_events(
                    &mut backend,
                    &mut store,
                    Some(state_path),
                    &mut retry_events,
                    filter_gpu,
                );
            }
        }

        thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[derive(Default)]
    struct MockVf {
        live: Cell<[u16; 2]>,
        writes: Cell<usize>,
        fail_reset: Cell<bool>,
        fail_memory: Cell<bool>,
        no_gain: Cell<bool>,
        unsupported: Cell<bool>,
    }

    impl VfControl for Rc<MockVf> {
        fn vbios(&self) -> &str {
            "90.02.01.00.01"
        }
        fn current(&self, index: usize) -> Option<i32> {
            Some(i32::from(self.live.get()[index]))
        }
        fn bounds(&self, index: usize) -> Option<(i32, i32)> {
            (!self.unsupported.get()).then_some((-100, [40, 200][index]))
        }
        fn write(&self, index: usize, mhz: u16) -> io::Result<()> {
            self.writes.set(self.writes.get() + 1);
            if mhz == 0 && self.fail_reset.get() {
                return Err(io::Error::other("mock restore rejected"));
            }
            let mut values = self.live.get();
            values[index] = mhz;
            self.live.set(values);
            if index == 1 && mhz > 0 && self.fail_memory.get() {
                return Err(io::Error::other("mock setter failed after write"));
            }
            Ok(())
        }
    }

    struct MockBackend {
        vf: Rc<MockVf>,
        limits: [u16; 2],
        gpus: Vec<DiscoveredGpu>,
        overrides: ManualOverrides,
        busy_bdfs: Vec<String>,
        /// If true, a memory-domain probe with a raised offset yields busy.
        yield_on_hbm: bool,
        kmsg: Vec<FaultEvent>,
    }

    impl TuneBackend for MockBackend {
        fn vf_limits(&self) -> [u16; 2] {
            self.limits
        }
        fn open_vf(&mut self, gpu: &DiscoveredGpu) -> Option<Box<dyn VfControl>> {
            assert_eq!(gpu.family, GpuFamily::Tu102);
            Some(Box::new(self.vf.clone()))
        }
        fn probe_vf(
            &mut self,
            _gpu: &DiscoveredGpu,
            domain: ClockDomain,
            peak: &mut u32,
        ) -> ProbeOutcome {
            let i = usize::from(domain == ClockDomain::Hbm);
            let delta = self.vf.live.get()[i];
            if delta > 0 && self.yield_on_hbm {
                return ProbeOutcome::YieldedBusy;
            }
            *peak = 1500 + u32::from(delta);
            let metric = if self.vf.no_gain.get() {
                1.0
            } else {
                *peak as f32
            };
            ProbeOutcome::Passed { metric }
        }
        fn discover_gpus(&self) -> Vec<DiscoveredGpu> {
            self.gpus.clone()
        }
        fn manual_overrides(&self) -> ManualOverrides {
            self.overrides.clone()
        }
        fn read_hwmon(&self, _bdf: &str) -> HwmonSample {
            HwmonSample::default()
        }
        fn is_gpu_busy(&self, gpu: &DiscoveredGpu) -> bool {
            self.busy_bdfs.iter().any(|b| b == &gpu.bdf)
        }
        fn drain_kmsg_events(&mut self) -> Vec<FaultEvent> {
            std::mem::take(&mut self.kmsg)
        }
        fn requeue_kmsg_events(&mut self, mut events: Vec<FaultEvent>) {
            events.append(&mut self.kmsg);
            self.kmsg = events;
        }
        fn current_boot_id(&self) -> Option<String> {
            Some("mock-boot-1".into())
        }
        fn current_kmsg_ts_us(&self) -> Option<u64> {
            Some(1_000_000)
        }
    }

    fn with_tu102(test: impl FnOnce(&mut MockBackend, &mut ProfileStore, &Path, &str)) {
        let mut b = MockBackend {
            vf: Rc::default(),
            limits: [60, 100],
            gpus: vec![DiscoveredGpu {
                bdf: "0000:67:00.0".to_string(),
                id: format!("dsn:{:016x}", 0x1111),
                dsn: Some(0x1111),
                uuid: Some("GPU-12345678-1234-1234-1234-123456789abc".into()),
                minor: Some(0),
                pci_device: 0x1e30,
                family: GpuFamily::Tu102,
            }],
            overrides: ManualOverrides::default(),
            busy_bdfs: Vec::new(),
            yield_on_hbm: false,
            kmsg: Vec::new(),
        };
        let id = b.gpus[0].id.clone();
        let path = std::env::temp_dir().join(format!(
            "nvdriver-tu102-{}-{:?}.conf",
            sys::current_pid(),
            std::thread::current().id()
        ));
        test(&mut b, &mut ProfileStore::new(), &path, &id);
        if path.exists() {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn tu102_limits_replay_and_fault_are_bound_to_the_card() {
        with_tu102(|b, s, path, id| {
            assert_eq!(
                calibrate_gpus(b, s, Some(path), None, false)
                    .unwrap()
                    .calibrated_gpus,
                1
            );
            assert_eq!(b.vf.live.get(), [40, 100]);
            *s = ProfileStore::load(path).unwrap();
            assert_eq!(s.profiles[id].vf.as_ref().unwrap().mhz, [40, 100]);
            b.vf.live.set([0, 0]);
            b.gpus[0].bdf = "0000:68:00.0".into();
            reconcile_and_apply_filtered(b, s, Some(path), Some("67:00.0")).unwrap();
            assert_eq!(b.vf.live.get(), [0, 0]);
            reconcile_and_apply(b, s, Some(path)).unwrap();
            assert_eq!(b.vf.live.get(), [40, 100]);
            let ev = FaultEvent {
                bdf: Some(b.gpus[0].bdf.clone()),
                gpu_id: None,
                kmsg_ts_us: None,
                kind: FaultKind::SmFault { xid: 13 },
            };
            assert!(handle_fault_event(b, s, Some(path), &ev, None).unwrap());
            assert_eq!(b.vf.live.get(), [0, 0]);
            assert_eq!(
                ProfileStore::load(path).unwrap().profiles[id].status,
                ProfileStatus::Demoted
            );
            assert_eq!(
                calibrate_gpus(b, s, Some(path), None, false)
                    .unwrap()
                    .calibrated_gpus,
                0
            );
        });
    }

    #[test]
    fn tu102_dry_run_no_limits_manual_busy_or_unavailable_never_writes() {
        with_tu102(|b, s, path, id| {
            calibrate_gpus(b, s, None, None, false).unwrap();
            b.limits = [0, 0];
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            b.limits = [40, 100];
            b.overrides =
                crate::sysfs::parse_modprobe_overrides("options nvidia_rs mem_clk_offset_mhz=0");
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            b.overrides = Default::default();
            b.busy_bdfs.push(b.gpus[0].bdf.clone());
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            b.busy_bdfs.clear();
            b.vf.unsupported.set(true);
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            b.vf.unsupported.set(false);
            let original = b.gpus[0]
                .uuid
                .replace("GPU-ee200148-1234-1234-1234-123456789abc".into());
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            b.gpus[0].uuid = original;
            b.vf.live.set([9, 0]);
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            assert_eq!(b.vf.writes.get(), 0);
            assert_eq!(s.profiles[id].status, ProfileStatus::Unprofiled);
        });
    }

    #[test]
    fn tu102_changed_identity_firmware_and_lowered_caps_block_replay() {
        with_tu102(|b, s, path, id| {
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            b.vf.live.set([0, 0]);
            let writes = b.vf.writes.get();
            let uuid = b.gpus[0].uuid.replace("GPU-changed".into());
            b.gpus[0].bdf = "0000:68:00.0".into();
            reconcile_and_apply(b, s, Some(path)).unwrap();
            assert_eq!(s.profiles[id].uuid, uuid);
            b.gpus[0].uuid = uuid;
            let original = s.profiles[id].vf.clone();
            s.profiles.get_mut(id).unwrap().vf.as_mut().unwrap().vbios = "90.02.01.00.02".into();
            reconcile_and_apply(b, s, Some(path)).unwrap();
            assert_eq!(b.vf.writes.get(), writes);
            s.profiles.get_mut(id).unwrap().vf = original;
            b.limits = [1, 0];
            reconcile_and_apply(b, s, Some(path)).unwrap();
            assert_eq!(b.vf.writes.get(), writes);
            assert!(s.profiles[id].vf.is_none());
        });
    }

    #[test]
    fn tu102_partial_write_and_failed_rollback_survive_restart() {
        with_tu102(|b, s, path, id| {
            b.vf.fail_memory.set(true);
            b.vf.fail_reset.set(true);
            assert!(calibrate_gpus(b, s, Some(path), None, false).is_err());
            *s = ProfileStore::load(path).unwrap();
            assert!(s.profiles[id].vf.as_ref().unwrap().pending);
            assert_eq!(b.vf.live.get(), [20, 50]);
            b.vf.fail_reset.set(false);
            b.limits = [0, 0];
            reconcile_and_apply(b, s, Some(path)).unwrap();
            assert_eq!(b.vf.live.get(), [0, 0]);
            assert!(s.profiles[id].vf.is_none());
        });
    }

    #[test]
    fn tu102_yield_no_gain_and_reset_leave_stock() {
        with_tu102(|b, s, path, id| {
            b.limits = [0, 100];
            b.yield_on_hbm = true;
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            assert_eq!(b.vf.live.get(), [0, 0]);
            assert_eq!(s.profiles[id].status, ProfileStatus::Unprofiled);
            b.yield_on_hbm = false;
            b.vf.no_gain.set(true);
            calibrate_gpus(b, s, Some(path), None, false).unwrap();
            assert_eq!(b.vf.live.get(), [0, 0]);
            assert_ne!(s.profiles[id].status, ProfileStatus::Calibrated);
            b.vf.no_gain.set(false);
            calibrate_gpus(b, s, Some(path), None, true).unwrap();
            assert_eq!(b.vf.live.get(), [0, 100]);
            reset_profiles(b, s, Some(path), Some(id)).unwrap();
            assert_eq!(b.vf.live.get(), [0, 0]);
            assert!(!s.profiles.contains_key(id));
        });
    }
}
