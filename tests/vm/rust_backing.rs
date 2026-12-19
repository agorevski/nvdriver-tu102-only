//! Guest-only Rust half of the EDU adapter test: GPU lifetime, registry, timers and OS services.
#![no_std]
#![allow(dead_code)]
#[path = "../../src/nvidia/kernel/adapter_start.rs"]
mod adapter_start;
#[path = "../../src/nvidia/kernel/clock.rs"]
mod clock;
#[path = "../../src/nvidia/kernel/dma.rs"]
mod dma;
#[path = "../../src/nvidia/kernel/firmware_pack.rs"]
mod firmware_pack;
#[path = "../../src/nvidia/kernel/gpu.rs"]
mod gpu;
#[path = "../../src/nvidia/kernel/gpu_registry.rs"]
mod gpu_registry;
#[path = "gpu_registry.rs"]
mod gpu_registry_test;
#[path = "../../src/nvidia/kernel/gsp_bringup.rs"]
mod gsp_bringup;
#[path = "../../src/nvidia/kernel/hypervisor.rs"]
mod hypervisor;
#[path = "../../src/nvidia/kernel/irq.rs"]
mod irq;
#[path = "../../src/nvidia/kernel/kernel_vec.rs"]
mod kernel_vec;
#[path = "../../src/nvidia/kernel/nano_timer.rs"]
mod nano_timer;
#[path = "nano_timer.rs"]
mod nano_timer_test;
#[path = "../../src/nvidia/kernel/pci.rs"]
mod pci;
#[path = "../../src/nvidia/kernel/protocol.rs"]
mod protocol;
#[path = "../../src/nvidia/kernel/rmapi_node.rs"]
mod rmapi_node;
#[path = "../../src/nvidia/kernel/runtime_threads.rs"]
mod runtime_threads;
#[path = "../../src/nvidia/kernel/scheduling.rs"]
mod scheduling;
#[path = "../../src/nvidia/kernel/software_manager.rs"]
mod software_manager;
#[path = "../../src/nvidia/kernel/system_memory.rs"]
mod system_memory;
#[path = "../../src/nvidia/kernel/system_memory_ffi.rs"]
mod system_memory_ffi;
#[path = "../../src/nvidia/kernel/thread.rs"]
mod thread;
#[path = "../../src/nvidia/kernel/thread_state.rs"]
mod thread_state;
#[path = "../../src/nvidia/kernel/timer_event.rs"]
mod timer_event;
#[path = "timer_event.rs"]
mod timer_event_test;
use core::{mem, ptr};
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_registry_probe(
    lease: *const gpu::GpuLease,
    out: *mut gpu_registry::Key,
    domain: u32,
    bus: u32,
    slot: u32,
    function: u32,
    physical: u64,
    bytes: u64,
) -> i32 {
    unsafe { gpu_registry_test::probe(&*lease, out, domain, bus, slot, function, physical, bytes) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_registry_removed(key: *const gpu_registry::Key) -> i32 {
    unsafe { gpu_registry_test::removed(ptr::read(key)) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_os_event(lease: *const gpu::GpuLease) -> i32 {
    unsafe { timer_event_test::run(&*lease) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_nano_timer(lease: *const gpu::GpuLease) -> i32 {
    unsafe { nano_timer_test::run(&*lease) }
}
#[unsafe(no_mangle)]
pub extern "C" fn vm_nano_size() -> usize {
    mem::size_of::<nano_timer_test::Timer>()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_nano_hold(
    lease: *const gpu::GpuLease,
    storage: *mut nano_timer_test::Timer,
) -> i32 {
    unsafe { nano_timer_test::hold(&*lease, storage) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_nano_removed(storage: *mut nano_timer_test::Timer) -> i32 {
    unsafe { nano_timer_test::removed(storage) }
}
#[unsafe(no_mangle)]
pub extern "C" fn vm_gpu_lease_size() -> usize {
    mem::size_of::<gpu::GpuLease>()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_lease_acquire(
    state: *mut gpu::KernelGpu,
    storage: *mut gpu::GpuLease,
) -> i32 {
    unsafe {
        if storage.is_null() || !(storage as usize).is_multiple_of(mem::align_of::<gpu::GpuLease>())
        {
            return -22;
        }
        match gpu::GpuLease::acquire_pinned(state) {
            Ok(lease) => {
                ptr::write(storage, lease);
                0
            }
            Err(error) => error,
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_lease_ready(storage: *const gpu::GpuLease) -> bool {
    unsafe { (&*storage).hardware_ready() }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_lease_drop(storage: *mut gpu::GpuLease) {
    unsafe {
        ptr::drop_in_place(storage);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn vm_gpu_registers_size() -> usize {
    mem::size_of::<gpu::GpuRegisters>()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_registers_acquire(
    lease: *const gpu::GpuLease,
    storage: *mut gpu::GpuRegisters,
) -> i32 {
    unsafe {
        if storage.is_null()
            || !(storage as usize).is_multiple_of(mem::align_of::<gpu::GpuRegisters>())
        {
            return -22;
        }
        match (&*lease).register_io() {
            Ok(registers) => {
                ptr::write(storage, registers);
                0
            }
            Err(error) => error,
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_registers_read(
    storage: *mut gpu::GpuRegisters,
    offset: u32,
    output: *mut u32,
) -> i32 {
    unsafe {
        ptr::write(output, 0);
        match (&mut *storage).read(offset) {
            Ok(value) => {
                ptr::write(output, value);
                0
            }
            Err(error) => error,
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_registers_write(
    storage: *mut gpu::GpuRegisters,
    offset: u32,
    value: u32,
) -> i32 {
    unsafe { (&mut *storage).write(offset, value).err().unwrap_or(0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_registers_drop(storage: *mut gpu::GpuRegisters) {
    unsafe {
        ptr::drop_in_place(storage);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn vm_gpu_locked_size() -> usize {
    mem::size_of::<gpu::LockedGpuRegisters>()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_locked_acquire(
    lease: *const gpu::GpuLease,
    storage: *mut gpu::LockedGpuRegisters,
) -> i32 {
    unsafe {
        match (&*lease).lock_register_io() {
            Ok(value) => {
                ptr::write(storage, value);
                0
            }
            Err(error) => error,
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_locked_read(
    storage: *mut gpu::LockedGpuRegisters,
    offset: u32,
    output: *mut u32,
) -> i32 {
    unsafe {
        ptr::write(output, 0);
        match (&mut *storage).read(offset) {
            Ok(value) => {
                ptr::write(output, value);
                0
            }
            Err(error) => error,
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_locked_write(
    storage: *mut gpu::LockedGpuRegisters,
    offset: u32,
    value: u32,
) -> i32 {
    unsafe { (&mut *storage).write(offset, value).err().unwrap_or(0) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_locked_drop(storage: *mut gpu::LockedGpuRegisters) {
    unsafe {
        ptr::drop_in_place(storage);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vm_gpu_waited_acquire(state: *mut gpu::KernelGpu) -> i32 {
    unsafe {
        // Fixture holds the unpublished driver base until acquisition has reached
        // its operation-lock callback. This lease is created/dropped on this task.
        let lease = match gpu::GpuLease::acquire_pinned(state) {
            Ok(value) => value,
            Err(error) => return error,
        };
        match lease.lock_register_io() {
            Ok(guard) => {
                drop(guard);
                0
            }
            Err(error) => error,
        }
    }
}
struct MissingDiagnostics;
static THREAD_CALLBACK_ORDER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[unsafe(no_mangle)]
pub extern "C" fn vm_thread_state() -> i32 {
    use core::{num::NonZeroU32, sync::atomic::Ordering};
    use nv_rs_abi::NvStatus;
    use nv_rs_core::gpu::{thread_timeout as t, timeout};
    let registry = match thread_state::Registry::new(
        t::Database {
            setup_flags: 3,
            timeout_flags: timeout::OS_TIMER,
            compute_ms: 1000,
            non_compute_ms: 1000,
            compute_gpu_mask: 0,
        },
        NonZeroU32::new(4).unwrap(),
    ) {
        Ok(value) => value,
        Err(_) => return -5,
    };
    if registry.current() != Err(NvStatus(0x57)) {
        return -5;
    }
    let mut services = scheduling::ThreadServices::new(MissingDiagnostics);
    let mut entry =
        match unsafe { registry.enter(0, vm_thread_state as *const () as u64, &mut services) } {
            Ok(Some(entry)) => entry,
            _ => return -5,
        };
    let current = match thread::current() {
        Ok(value) => value,
        Err(_) => return -5,
    };
    let snapshot = match entry.snapshot() {
        Ok(value) => value,
        Err(_) => return -5,
    };
    if snapshot.thread_id != current.thread_id || snapshot.thread_id == 0 {
        return -5;
    }
    if snapshot.cpu >= 4 || snapshot.flags & 0x120 != 0x120 {
        return -5;
    }
    if !matches!(
        unsafe { registry.enter(0, 0, &mut services) },
        Err(NvStatus(0xffff))
    ) || entry.snapshot() != Ok(snapshot)
    {
        return -5;
    }
    THREAD_CALLBACK_ORDER.store(0, Ordering::SeqCst);
    if entry
        .on_free(|| THREAD_CALLBACK_ORDER.store(1, Ordering::SeqCst))
        .is_err()
    {
        return -5;
    }
    let cancelled = match entry.on_free(|| THREAD_CALLBACK_ORDER.store(99, Ordering::SeqCst)) {
        Ok(id) => id,
        Err(_) => return -5,
    };
    if entry.cancel_callback(cancelled) != Ok(true) {
        return -5;
    }
    if entry
        .on_free(|| {
            let next = if THREAD_CALLBACK_ORDER.load(Ordering::SeqCst) == 1 {
                3
            } else {
                999
            };
            THREAD_CALLBACK_ORDER.store(next, Ordering::SeqCst);
        })
        .is_err()
    {
        return -5;
    }
    if entry.reset_timeout(&mut services) != Ok(NvStatus::OK) {
        return -5;
    }
    if entry.check_timeout(&mut services, None, None) != Ok(NvStatus(0x40)) {
        return -5;
    }
    if entry.yield_cpu(&mut services, true) != Ok(()) {
        return -5;
    }
    drop(entry);
    if THREAD_CALLBACK_ORDER.load(Ordering::SeqCst) != 3 {
        return -5;
    }
    if registry.current() != Err(NvStatus(0x57)) {
        return -5;
    }
    12
}
impl scheduling::Diagnostics for MissingDiagnostics {
    fn print_node(
        &mut self,
        _: &nv_rs_core::gpu::thread_timeout::Node,
    ) -> Result<(), nv_rs_abi::NvStatus> {
        Err(nv_rs_abi::NvStatus::NOT_SUPPORTED)
    }
    fn configured_timeout(&mut self, _: u64) -> Result<(), nv_rs_abi::NvStatus> {
        Err(nv_rs_abi::NvStatus::NOT_SUPPORTED)
    }
    fn assert_timeout(&mut self) -> Result<(), nv_rs_abi::NvStatus> {
        Err(nv_rs_abi::NvStatus::NOT_SUPPORTED)
    }
    fn log_yield(&mut self) -> Result<(), nv_rs_abi::NvStatus> {
        Err(nv_rs_abi::NvStatus::NOT_SUPPORTED)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn vm_host_services() -> i32 {
    use nv_rs_abi::NvStatus;
    use nv_rs_core::gpu::{thread_timeout as t, timeout};
    let mut os = scheduling::LinuxScheduling;
    if os.delay_us(0) != Ok(NvStatus::OK) {
        return -5;
    }
    if os.delay_ns_wrapper(0) != Ok(NvStatus::OK) {
        return -5;
    }
    if os.delay_us(1001) != Ok(NvStatus::OK) {
        return -5;
    }
    if os.schedule_cpu() != Ok(NvStatus::OK) {
        return -5;
    }
    let wall_clock = clock::LinuxClock.system_time();
    if wall_clock.seconds == 0 || wall_clock.microseconds >= 1_000_000 {
        return -5;
    }
    let mut services = scheduling::ThreadServices::new(MissingDiagnostics);
    let db = t::Database {
        setup_flags: t::ENABLED | t::TIMEOUT_ENABLED,
        timeout_flags: timeout::OS_TIMER,
        compute_ms: 1000,
        non_compute_ms: 1000,
        compute_gpu_mask: 0,
    };
    let mut node = t::Node::default();
    // This is an owned fixture node, not an invented RM registry lookup.
    if t::reset_current(&mut services, &db, || Ok(t::Lookup::Found(&mut node))) != Ok(NvStatus::OK)
        || node.flags & t::NODE_TIMEOUT_INITIALIZED == 0
    {
        return -5;
    }
    node.next_yield_ns = 0;
    if t::yield_current(&mut services, &db, true, || Ok(t::Lookup::Found(&mut node))) != Ok(()) {
        return -5;
    }
    if node.next_yield_ns == 0 {
        return -5;
    }
    if t::check_current(&mut services, &db, None, None, || {
        Ok(t::Lookup::Found(&mut node))
    }) != Ok(timeout::INVALID_STATE)
    {
        return -5;
    }
    9
}
#[unsafe(no_mangle)]
pub extern "C" fn vm_host_irq_services() -> i32 {
    use nv_rs_core::gpu::host_time;
    let mut os = scheduling::LinuxScheduling;
    if host_time::Io::context(&mut os)
        .map(|flags| flags & (host_time::HARD_IRQ | host_time::INTERRUPT))
        != Ok(host_time::HARD_IRQ | host_time::INTERRUPT)
    {
        return -5;
    }
    if os.delay_us(20001) != Ok(host_time::GENERIC) {
        return -5;
    }
    if os.schedule_cpu() != Ok(host_time::ILLEGAL_ACTION) {
        return -5;
    }
    if os.delay_us(1) != Ok(nv_rs_abi::NvStatus::OK) {
        return -5;
    }
    4
}
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    unsafe { core::arch::asm!("ud2", options(noreturn, nostack)) }
}
/// Clock properties and the Rust process-context snapshot on the probe task.
#[unsafe(no_mangle)]
pub extern "C" fn vm_rust_context() -> i32 {
    let mut clock = clock::LinuxClock;
    if clock.tick_resolution_ns() == 0 || clock.monotonic_ns() > clock.monotonic_ns() {
        return -5;
    }
    let context = match thread::current() {
        Ok(c) => c,
        Err(e) => return e,
    };
    if context.thread_id == 0 || context.in_interrupt != 0 {
        return -5;
    }
    4
}

#[unsafe(no_mangle)]
pub extern "C" fn vm_software_manager_init() -> i32 {
    hypervisor::BuildProduct::current()
        .map_err(|_| -95)
        .and_then(|_| runtime_threads::initialize())
        .map_or_else(|e| e, |()| 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn vm_software_manager_shutdown() -> i32 {
    runtime_threads::shutdown().map_or_else(|e| e, |()| 0)
}
