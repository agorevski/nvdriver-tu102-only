//! CPU timeout configuration at the adapter factory boundary.
use crate::{
    device_software,
    gpu::{GpuLease, LockedGpuRegisters},
    gpu_registry, runtime_threads,
    scheduling::{Diagnostics, ThreadServices},
    thread_state, timeout_runtime,
    hypervisor::BuildProduct,
};
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::thread_timeout::Node;
// used only by the codegen audit's PMU wrappers (see `PmuWaitError`)
#[cfg(feature = "codegen_audit")]
use crate::pci::{PmuStartup, PmuStartupOwner};
#[cfg(feature = "codegen_audit")]
use nv_rs_core::gpu::{bringup::ExecutedStatus, pmu_sequence, pmu_wait, timeout};

unsafe extern "C" {
    fn nv_rs_hardware_inventory() -> bool;
    fn nv_rs_bringup_level() -> u32;
    fn nv_rs_runtime_engines() -> bool;
    fn nv_rs_bringup_note(pci: *mut core::ffi::c_void, code: u32, value: u32);
    fn nv_rs_open_trace_enabled() -> i32;
    fn nv_rs_vram_limit_mb() -> u32;
    fn nv_rs_vram_limit_mb_map_copy(out: *mut u8, cap: usize) -> usize;
    fn nv_rs_force_pcie_gen() -> u32;
    fn nv_rs_force_pcie_gen_map_copy(out: *mut u8, cap: usize) -> usize;
    fn nv_rs_pci_bdf(
        pci: *mut core::ffi::c_void,
        domain: *mut u16,
        bus: *mut u8,
        dev: *mut u8,
        func: *mut u8,
    ) -> bool;
    fn nv_rs_pci_upstream_max_gen(pci: *mut core::ffi::c_void) -> u32;
    fn nv_rs_pci_upstream_get_target_gen(pci: *mut core::ffi::c_void) -> u32;
    fn nv_rs_pci_upstream_set_target_gen(pci: *mut core::ffi::c_void, target_gen: u32) -> i32;
    fn nv_rs_hardware_inventory_log(pci: *mut core::ffi::c_void, offset: u32, value: u32);
}

// The ordinary startup path has no diagnostic callbacks. If configuration
// requests one, return the service error rather than claiming it executed.
struct UnavailableDiagnostics;
impl Diagnostics for UnavailableDiagnostics {
    fn print_node(&mut self, _: &Node) -> Result<(), NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }
    fn configured_timeout(&mut self, _: u64) -> Result<(), NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }
    fn assert_timeout(&mut self) -> Result<(), NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }
    fn log_yield(&mut self) -> Result<(), NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }
}

fn status_errno(status: NvStatus) -> i32 {
    match status {
        NvStatus(0x51) => -12,
        NvStatus::NOT_SUPPORTED => -95,
        _ => -5,
    }
}

/// Configure the first software graph under its operation lock. The caller
/// supplies the real entry point address for the registry trace.
/// # Safety
/// The caller holds the selected adapter's access policy in process context.
/// Lock order is GPU operation, then software manager. Registration, clock
/// reads, current-entry reset, and release do not reenter the manager.
pub unsafe fn configure_timeout(
    lease: &GpuLease,
    guard: &mut LockedGpuRegisters,
    caller: u64,
) -> Result<(), i32> {
    unsafe {
        configure_timeout_with(lease, guard, |registry, view| {
            let mut services = ThreadServices::new(UnavailableDiagnostics);
            let mut current = registry
                .enter(0, caller, &mut services)
                .map_err(status_errno)?
                .ok_or(-95)?;
            initialize_timeout(view, &mut current, &mut services)
        })
    }
}

unsafe fn configure_timeout_with(
    lease: &GpuLease,
    guard: &mut LockedGpuRegisters,
    configure: impl FnOnce(&thread_state::Registry, device_software::View<'_>) -> Result<(), i32>,
) -> Result<(), i32> {
    unsafe {
        runtime_threads::with_configuration(|registry| {
            device_software::with(lease, guard, |view| {
                match view.record.phase() {
                    timeout_runtime::Phase::Configured => return Ok(()),
                    timeout_runtime::Phase::Fresh => {}
                    _ => return Err(-5),
                }
                configure(registry, view)
            })
            .map_err(|error| error.kernel)?
        })?
    }
}

fn initialize_timeout(
    mut view: device_software::View<'_>,
    current: &mut thread_state::Entry<'_>,
    services: &mut ThreadServices<UnavailableDiagnostics>,
) -> Result<(), i32> {
    let mut product = BuildProduct::current().map_err(|_| -95)?;
    view.initialize_timeout(current, &mut product, services)
        .map_err(|error| match error {
            timeout_runtime::Error::Parent(errno) => errno,
            timeout_runtime::Error::Service(status) => status_errno(status),
            _ => -5,
        })
}

/// Read-only GV100 registers logged for bring-up when the module parameter
/// asks for it: identity, interrupt and engine enables, PTIMER, the FIFO
/// configuration with its PBDMA runlist masks, the 64 device-info words, the
/// local memory range and the control and security words of the PMU, SEC2,
/// FECS and GPCCS Falcons. Each entry is a first offset and a word count.
static INVENTORY: [(u32, u32); 23] = [
    (0x0000_0000, 2),
    (0x0000_0a00, 1),
    (0x0000_0100, 2),
    (0x0000_0140, 2),
    (0x0000_0200, 1),
    (0x0000_1100, 1),
    (0x0000_1140, 1),
    (0x0000_9080, 1),
    (0x0000_9400, 1),
    (0x0000_9410, 1),
    (0x0008_8000, 4),
    (0x0000_2004, 1),
    (0x0000_2390, 16),
    (0x0002_2700, 64),
    (0x0010_0ce0, 1),
    (0x0010_a100, 1),
    (0x0010_a240, 1),
    (0x0008_7100, 1),
    (0x0008_7240, 1),
    (0x0040_9100, 1),
    (0x0040_9240, 1),
    (0x0041_a100, 1),
    (0x0041_a240, 1),
];

/// Diagnostic only. It performs no writes and is not part of initialization.
fn log_register_inventory(lease: &GpuLease) -> Result<(), i32> {
    let mut guard = unsafe { lease.lock_register_io() }?;
    for &(first, count) in INVENTORY.iter() {
        for index in 0..count {
            let offset = first + index * 4;
            let value = guard.read(offset)?;
            unsafe { nv_rs_hardware_inventory_log(guard.pci_token(), offset, value) };
        }
    }
    Ok(())
}

/// Resolves the effective opt-in `force_pcie_gen` for `pci`, honoring per-BDF
/// `force_pcie_gen_map` overrides over the global value.
#[inline(never)]
pub(crate) fn effective_force_pcie_gen(pci: *mut core::ffi::c_void) -> u32 {
    let global = unsafe { nv_rs_force_pcie_gen() };
    let (mut domain, mut bus, mut dev, mut func) = (0u16, 0u8, 0u8, 0u8);
    if unsafe { nv_rs_pci_bdf(pci, &mut domain, &mut bus, &mut dev, &mut func) } {
        let mut buf = [core::mem::MaybeUninit::<u8>::uninit(); 256];
        let n = unsafe { nv_rs_force_pcie_gen_map_copy(buf.as_mut_ptr().cast::<u8>(), 256) }
            .min(256);
        if n > 0 {
            let slice = unsafe { core::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), n) };
            return nv_rs_core::gpu::pcie_bif::effective_pcie_gen_for_bdf(
                global, slice, domain, bus, dev, func,
            );
        }
    }
    global
}

/// Applies the opt-in `force_pcie_gen` / `force_pcie_gen_map` override (#168), clamping to both
/// the GPU's `device_max` and the upstream root port / bridge `PCI_EXP_LNKCAP` max speed.
/// Returns `Some((before, target, after))` if a link speed transition was attempted and succeeded.
#[inline(never)]
pub(crate) fn apply_opt_in_pcie_gen_override<R: nv_rs_core::gpu::registers::RegisterIo>(
    pci: *mut core::ffi::c_void,
    io: &mut R,
    device_max: nv_rs_core::gpu::pcie_bif::PcieSpeed,
    delay_us: impl FnMut(u32),
) -> Option<(
    nv_rs_core::gpu::pcie_bif::PcieSpeed,
    nv_rs_core::gpu::pcie_bif::PcieSpeed,
    nv_rs_core::gpu::pcie_bif::PcieSpeed,
)> {
    let req_gen = effective_force_pcie_gen(pci);
    let upstream_raw = unsafe { nv_rs_pci_upstream_max_gen(pci) };
    nv_rs_core::gpu::pcie_bif::apply_pcie_gen_override_with_upstream(
        req_gen,
        device_max,
        upstream_raw,
        || unsafe { nv_rs_pci_upstream_get_target_gen(pci) },
        |target_gen| unsafe { nv_rs_pci_upstream_set_target_gen(pci, target_gen) },
        io,
        delay_us,
    )
}

/// Resolves the effective opt-in downward VRAM ceiling (MiB) for `pci`, honoring
/// per-BDF `vram_limit_mb_map` overrides over the global `vram_limit_mb` (#174).
/// Kept `#[inline(never)]` so the 256-byte map buffer stays out of caller frames.
#[inline(never)]
pub(crate) fn effective_vram_limit_mb(pci: *mut core::ffi::c_void) -> u32 {
    let global = unsafe { nv_rs_vram_limit_mb() };
    let mut map_buf = core::mem::MaybeUninit::<[u8; 256]>::uninit();
    let map_len =
        unsafe { nv_rs_vram_limit_mb_map_copy(map_buf.as_mut_ptr().cast::<u8>(), 256) }.min(256);
    if map_len == 0 {
        return global;
    }
    let mut dom = 0u16;
    let mut bus = 0u8;
    let mut dev = 0u8;
    let mut func = 0u8;
    if unsafe { nv_rs_pci_bdf(pci, &mut dom, &mut bus, &mut dev, &mut func) } {
        let slice = unsafe { core::slice::from_raw_parts(map_buf.as_ptr().cast::<u8>(), map_len) };
        nv_rs_core::mmu::vram::effective_vram_limit_mb_for_bdf(global, slice, dom, bus, dev, func)
    } else {
        global
    }
}

/// Resolves `(runtime_engines, bringup_level)` for GSP-RM bring-up: an explicit `bringup=N` (`N > 0`) diagnostic staging request always
/// takes precedence over the default `runtime_engines=1` runtime mode.
#[inline]
unsafe fn resolve_bringup_mode() -> (bool, u32) {
    let bringup_req = unsafe { nv_rs_bringup_level() };
    let runtime = if bringup_req > 0 {
        false
    } else {
        unsafe { nv_rs_runtime_engines() }
    };
    let level = if runtime { 9 } else { bringup_req };
    (runtime, level)
}

/// Emit an open-path trace step (note `0x4c4700f0`) when the `open_trace`
/// module parameter is enabled. Used to time the sequence between the
/// device-node open and the first bring-up note.
fn open_trace_note(pci: *mut core::ffi::c_void, step: u32) {
    if unsafe { nv_rs_open_trace_enabled() } != 0 {
        unsafe { nv_rs_bringup_note(pci, 0x4c47_00f0, step) };
    }
}

/// # Safety
/// A published owner serializes device-node access against destruction of
/// the key storage. This entry runs in sleepable VFS context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_gpu_first_open(key: *const gpu_registry::Key) -> i32 {
    unsafe {
        if key.is_null()
            || !(key as usize).is_multiple_of(core::mem::align_of::<gpu_registry::Key>())
        {
            return -22;
        }
        let result: Result<(), i32> = (|| {
            let lease = gpu_registry::acquire(key.read())?;
            open_trace_note(lease.pci_token(), 0x02);
            lease.with_open_power(|| {
                open_trace_note(lease.pci_token(), 0x03);
                // Only GSP-RM cards (Turing and later) have a first-open path.
                let boot = lease.boot()?;
                open_trace_note(lease.pci_token(), 0x04);
                let boot_id =
                    nv_rs_core::gpu::chip_arch::BootId::from_pmc_boot(boot.boot0, boot.boot42);
                if !crate::gsp_bringup::is_gsp_rm_arch(&boot_id) {
                    return Err(-19);
                }
                // The inventory describes the card, not the level: `boot_gsp_rm`
                // returns at its level-0 gate before any other read. No write is
                // made and no GSP register state is touched.
                if nv_rs_hardware_inventory() {
                    log_register_inventory(&lease)?;
                }
                let (_runtime, level) = resolve_bringup_mode();
                crate::gsp_bringup::boot_gsp_rm(&lease, boot_id, level)
            })?
        })();
        result.map_or_else(|error| error, |()| 0)
    }
}

/// The PMU readiness wrappers below are the native-codegen audit's targets (`codegen_audit.rs`,
/// `tools/check_native_codegen.py`): the module itself does not call them.
#[cfg(feature = "codegen_audit")]
#[derive(Debug)]
#[allow(
    dead_code,
    reason = "the payloads are the cause, kept for `Debug`; the audit only compiles the wrappers"
)]
pub(crate) enum PmuWaitError {
    Device(device_software::Error),
    TimeoutAssociation(timeout_runtime::Error),
    Service(NvStatus),
}

/// Drive PMU readiness with the actual timeout record for this locked GPU.
/// # Safety
/// The caller owns the startup phase, same-GPU PMU lifecycle, IRQ dispatcher
/// and any firmware storage. Providers must not reacquire the operation lock.
#[cfg(feature = "codegen_audit")]
pub(crate) unsafe fn wait_pmu_ready(
    lease: &GpuLease,
    guard: &mut LockedGpuRegisters,
    services: &mut dyn pmu_wait::Services,
    io: &mut dyn timeout::Io,
    mode: pmu_wait::Mode,
) -> Result<ExecutedStatus, PmuWaitError> {
    unsafe {
        let data = pmu_timeout_data(lease, guard)?;
        pmu_wait::wait(services, io, &data, mode).map_err(PmuWaitError::Service)
    }
}

#[cfg(feature = "codegen_audit")]
unsafe fn pmu_timeout_data(
    lease: &GpuLease,
    guard: &mut LockedGpuRegisters,
) -> Result<timeout::Data, PmuWaitError> {
    unsafe {
        device_software::with(lease, guard, |mut view| {
            view.with_timeout_data(|data| timeout::Data {
                default_us: data.default_us,
                default_flags: data.default_flags,
                gpu: data.gpu,
            })
        })
        .map_err(PmuWaitError::Device)?
        .map_err(PmuWaitError::TimeoutAssociation)
    }
}

/// # Safety
/// The supplied startup owns the serialized services for this GPU for the
/// duration of the wait. Its callbacks must not reacquire the GPU operation lock.
#[cfg(feature = "codegen_audit")]
pub(crate) unsafe fn wait_pmu_startup<O: PmuStartupOwner + ?Sized>(
    lease: &GpuLease,
    guard: &mut LockedGpuRegisters,
    startup: &mut PmuStartup<'_, '_, '_, O>,
    io: &mut dyn timeout::Io,
    mode: pmu_wait::Mode,
) -> Result<ExecutedStatus, PmuWaitError> {
    unsafe {
        if !lease.matches_pci(startup.pci_token()) {
            return Err(PmuWaitError::Service(NvStatus(0x40)));
        }
        wait_pmu_ready(lease, guard, startup, io, mode)
    }
}

/// # Safety
/// Same GPU and serialization contract as the startup wait. The completion
/// receiver must remain valid if the command remains in flight after an error.
#[cfg(feature = "codegen_audit")]
pub(crate) unsafe fn submit_pmu_sync<O: PmuStartupOwner + ?Sized>(
    lease: &GpuLease,
    guard: &mut LockedGpuRegisters,
    startup: &mut PmuStartup<'_, '_, '_, O>,
    io: &mut dyn timeout::Io,
    request: pmu_sequence::Request<'_>,
    timeout_us: u32,
    flags: u32,
) -> Result<Result<pmu_sequence::Submitted, pmu_sequence::Error>, PmuWaitError> {
    unsafe {
        if !lease.matches_pci(startup.pci_token()) {
            return Err(PmuWaitError::Service(NvStatus(0x40)));
        }
        let data = pmu_timeout_data(lease, guard)?;
        let mut deadline =
            timeout::Token::start(io, &data, timeout_us, flags).map_err(PmuWaitError::Service)?;
        Ok(startup.submit_sync(io, &data, &mut deadline, request))
    }
}

/// Note codes for PM suspend/resume hardware health checks.
const NOTE_PM_ALIVE: u32 = 0x504d_0001;
const NOTE_PM_LOST: u32 = 0x504d_00ee;

/// Validate `PMC_BOOT_0` readback against the probed GPU identity.
/// Mirrors 580.178.04 `nv_check_gpu_state` (`nv.c:4336-4341`): `0xffff_ffff`
/// or a mismatched `PMC_BOOT_0` reports `-ENODEV` (`NV_ERR_GPU_IS_LOST`).
pub const fn verify_boot0_alive(expected_boot0: u32, observed_boot0: u32) -> Result<(), i32> {
    if observed_boot0 == u32::MAX || observed_boot0 == 0 || observed_boot0 != expected_boot0 {
        Err(-19)
    } else {
        Ok(())
    }
}

/// Verify BAR0 `PMC_BOOT_0` is reachable and matches the probed chip across
/// S3/S4 suspend/resume and RTD3 runtime resume.
/// # Safety
/// `storage` is a live `KernelGpu` owned by the PCI driver.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nv_rs_gpu_pm_verify_alive(storage: *mut crate::gpu::KernelGpu) -> i32 {
    unsafe {
        let lease = match GpuLease::acquire_pinned(storage) {
            Ok(lease) => lease,
            Err(err) => return err,
        };
        let expected = match lease.boot() {
            Ok(boot) => boot.boot0,
            Err(err) => return err,
        };
        let mut guard = match lease.lock_register_io() {
            Ok(guard) => guard,
            Err(err) => return err,
        };
        let observed = match guard.read(0x0000_0000) {
            Ok(val) => val,
            Err(err) => return err,
        };
        match verify_boot0_alive(expected, observed) {
            Ok(()) => {
                // Check NV_PBUS_VBIOS_SCRATCH(4) (0x1410) bit 6 (devinit completed) on resume
                // so cold-POSTed GPUs after D3cold/S3 are flagged for full re-init.
                let vbios_scratch = guard.read(0x0000_1410).unwrap_or(0);
                let devinit_done = (vbios_scratch & (1 << 6)) != 0;
                nv_rs_bringup_note(
                    guard.pci_token(),
                    NOTE_PM_ALIVE,
                    if devinit_done { observed } else { observed | 1 },
                );
                0
            }
            Err(err) => {
                nv_rs_bringup_note(guard.pci_token(), NOTE_PM_LOST, observed);
                err
            }
        }
    }
}

#[cfg(test)]
mod pm_verify_tests {
    use super::verify_boot0_alive;

    #[test]
    fn boot0_alive_accepts_exact_match_and_rejects_lost_gpu() {
        const GV100_BOOT0: u32 = 0x1400_00a1;
        assert_eq!(verify_boot0_alive(GV100_BOOT0, GV100_BOOT0), Ok(()));
        assert_eq!(verify_boot0_alive(GV100_BOOT0, u32::MAX), Err(-19));
        assert_eq!(verify_boot0_alive(GV100_BOOT0, 0), Err(-19));
        assert_eq!(verify_boot0_alive(GV100_BOOT0, 0x1680_00a1), Err(-19));
    }
}
