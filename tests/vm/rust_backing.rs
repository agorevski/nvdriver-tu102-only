//! Guest-only Rust half of the EDU adapter test: GPU lifetime, registry and OS services.
#![no_std]
#![allow(dead_code)]
#[path = "../../src/nvidia/kernel/adapter_start.rs"]
mod adapter_start;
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
#[path = "../../src/nvidia/kernel/pci.rs"]
mod pci;
#[path = "../../src/nvidia/kernel/protocol.rs"]
mod protocol;
#[path = "../../src/nvidia/kernel/rmapi_node.rs"]
mod rmapi_node;
#[path = "../../src/nvidia/kernel/runtime_threads.rs"]
mod runtime_threads;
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
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    unsafe { core::arch::asm!("ud2", options(noreturn, nostack)) }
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
