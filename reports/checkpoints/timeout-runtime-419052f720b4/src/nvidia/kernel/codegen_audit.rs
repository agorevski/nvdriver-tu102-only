//! Compile-only roots retaining exact production constructors and payload
//! writers. This feature is never part of a loaded module; no wrapper executes
//! or changes ownership semantics to force code generation.
use crate::{
    gpu::GpuLease,
    small_vm::{Error, Layout, PrepareFailure, Program, SmallVm},
};
use core::{ffi::c_void, num::NonZeroU32};
use nv_rs_core::compute::gv100::{self, Validated, CONSTANT_WORDS, PUSH_WORDS, QMD_WORDS};

// Retain the real DMA/table constructors with an actual register-owner type.
// No timeout/flush service is invented to instantiate the still-generic waits.
type Registers = crate::fault_ring::Gv100Registers<crate::gpu::LockedGpuRegisters>;
type Bar2 = crate::shared_bar2::SharedBar2<Registers>;
type Bar2Reference = crate::shared_bar2::Reference<Registers>;
type Bar2Mapping = crate::shared_bar2::Mapping<Registers>;
type Fault = crate::fault_owner::FaultOwner<Registers>;
// Retain the new actual canonical CPU accessors and named registry composition.
// No identity, diagnostics or thread service is invented to instantiate the
// runtime factory, whose real parent association remains a separate dependency.
#[no_mangle]
pub static NV_RS_AUDIT_TIMEOUT_FIELDS: fn(
    &crate::pf_software::PfSoftware,
) -> Result<crate::pf_software::TimeoutFields, i32> =
    crate::pf_software::PfSoftware::timeout_fields;
#[no_mangle]
pub static NV_RS_AUDIT_TIMEOUT_COMMIT: unsafe fn(
    &mut crate::pf_software::PfSoftware,
    &nv_rs_core::gpu::timeout::config::Defaults,
) -> Result<(), i32> = crate::pf_software::PfSoftware::commit_timeout_defaults;
#[no_mangle]
pub static NV_RS_AUDIT_TIMEOUT_INTERNAL_COMMIT: unsafe fn(
    &mut crate::pf_software::PfSoftware,
    u32,
) -> Result<(), i32> = crate::pf_software::PfSoftware::commit_timeout_override_internal;
#[no_mangle]
pub static NV_RS_AUDIT_REGISTRY_DWORD_BASE: fn(
    &mut crate::registry::LinuxRegistry,
    &crate::pf_software::PfSoftware,
    &core::ffi::CStr,
) -> Result<
    nv_rs_core::mmu::init::RegistryRead,
    crate::registry::Error,
> = crate::registry::LinuxRegistry::read_dword_base;
#[no_mangle]
pub static NV_RS_AUDIT_REGISTRY_DWORD_COMPLETE: fn(
    &mut crate::registry::CompleteDwordRegistry<'_, '_, '_>,
    &core::ffi::CStr,
) -> Result<
    nv_rs_core::mmu::init::RegistryRead,
    nv_rs_abi::NvStatus,
> = registry_dword_complete;
fn registry_dword_complete(
    registry: &mut crate::registry::CompleteDwordRegistry<'_, '_, '_>,
    key: &core::ffi::CStr,
) -> Result<nv_rs_core::mmu::init::RegistryRead, nv_rs_abi::NvStatus> {
    registry.read(key)
}
#[no_mangle]
pub static NV_RS_AUDIT_FAULT_PREPARE_DEFAULT: unsafe fn(
    GpuLease,
    *mut c_void,
    u32,
    nv_rs_core::mmu::fault_setup::SizePolicy,
) -> Result<
    Fault,
    (crate::fault_owner::Error, Fault),
> = Fault::prepare_default;
#[no_mangle]
pub static NV_RS_AUDIT_FAULT_CLOSE: fn(&mut Fault) -> Result<(), crate::fault_owner::Error> =
    Fault::close_unpublished;
#[no_mangle]
pub static NV_RS_AUDIT_FAULT_RETIRE: unsafe fn(
    &mut Fault,
) -> Result<
    Option<Registers>,
    crate::fault_owner::Error,
> = Fault::close_after_quiescence;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_PREPARE: unsafe fn(
    crate::fault_owner::FaultOwner<Registers>,
    *mut c_void,
    u32,
    nv_rs_core::mmu::bar2::BoardPlan,
    nv_rs_core::gpu::timeout::GpuId,
) -> Result<
    Bar2,
    crate::shared_bar2::Failure<Registers>,
> = Bar2::prepare_after_admission;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_CLOSE: fn(&mut Bar2) -> Result<(), crate::shared_bar2::Error> =
    Bar2::close;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_FREEZE: fn(
    &mut Bar2,
    &mut crate::gpu::LockedGpuRegisters,
) -> Result<(), crate::shared_bar2::Error> = Bar2::freeze;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_BIND: unsafe fn(
    &mut Bar2,
    &mut crate::gpu::LockedGpuRegisters,
    nv_rs_core::mmu::bar2::BindMode,
) -> Result<(), crate::shared_bar2::Error> = Bar2::issue_bind;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_RETIRE: unsafe fn(
    &mut Bar2,
    Option<&mut crate::gpu::LockedGpuRegisters>,
) -> Result<(), crate::shared_bar2::Error> = Bar2::retire_after_gpu_quiescence;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_REFERENCE: fn(
    &Bar2,
) -> Result<
    Bar2Reference,
    crate::shared_bar2::Error,
> = Bar2::reference;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_INSERT: unsafe fn(
    &mut Bar2Reference,
    nv_rs_core::dma::DeviceMapping,
    &mut crate::gpu::LockedGpuRegisters,
) -> crate::fifo_methods::MapAttempt<
    Bar2Mapping,
> = <Bar2Reference as crate::fifo_methods::Bar2Mapper>::insert_system_coherent;
#[no_mangle]
pub static NV_RS_AUDIT_SHARED_BAR2_REMOVE: unsafe fn(
    &mut Bar2Reference,
    &mut Bar2Mapping,
    Option<&mut crate::gpu::LockedGpuRegisters>,
) -> Result<(), nv_rs_abi::NvStatus> = <Bar2Reference as crate::fifo_methods::Bar2Mapper>::remove;

#[no_mangle]
pub static NV_RS_AUDIT_FIRMWARE_UNPACK: fn(
    nv_rs_core::gpu::firmware_unpack::Header,
    nv_rs_core::gpu::firmware_unpack::Role,
    &[u8],
    nv_rs_core::gpu::firmware_unpack::Limits,
    core::num::NonZeroUsize,
) -> Result<
    crate::firmware::Firmware,
    crate::firmware::CreationFailure,
> = crate::firmware::Firmware::unpack;
#[no_mangle]
pub static NV_RS_AUDIT_FIRMWARE_CLOSE: fn(
    &mut crate::firmware::Firmware,
) -> Result<(), crate::firmware::Error> = crate::firmware::Firmware::close;

#[no_mangle]
pub static NV_RS_AUDIT_NATIVE_POPULATE: fn(
    &mut SmallVm,
    u32,
    NonZeroU32,
    u8,
) -> Result<
    crate::native_program::ProgramInfo,
    crate::native_program::Error,
> = crate::native_program::populate;

#[no_mangle]
pub static NV_RS_AUDIT_SMALL_VM_PREPARE: for<'a> unsafe fn(
    GpuLease,
    *mut c_void,
    Layout,
    Program<'a>,
) -> Result<SmallVm, PrepareFailure> = SmallVm::prepare;
#[no_mangle]
pub static NV_RS_AUDIT_SMALL_VM_FREEZE: fn(&mut SmallVm) -> Result<(), Error> = SmallVm::freeze;
#[no_mangle]
pub static NV_RS_AUDIT_SMALL_VM_CLOSE: fn(&mut SmallVm) -> Result<(), Error> = SmallVm::close;
#[no_mangle]
pub static NV_RS_AUDIT_QMD: fn(&mut [u32; QMD_WORDS], Validated, NonZeroU32) = gv100::write_qmd;
#[no_mangle]
pub static NV_RS_AUDIT_CONSTANTS: fn(&mut [u32; CONSTANT_WORDS], Validated, u32) =
    gv100::write_constants;
#[no_mangle]
pub static NV_RS_AUDIT_PUSHBUFFER: fn(
    &mut [u32; PUSH_WORDS],
    Validated,
    u8,
) -> Result<(), nv_rs_core::channels::EncodeError> = gv100::write_pushbuffer;
