//! Compile-only roots retaining exact production constructors and payload
//! writers. This feature is never part of a loaded module; no wrapper executes
//! or changes ownership semantics to force code generation.
use crate::{
    gpu::GpuLease,
    small_vm::{Error, Layout, PrepareFailure, Program, SmallVm},
};
use core::{ffi::c_void, num::NonZeroU32};
use nv_rs_core::compute::gv100::{self, Validated, CONSTANT_WORDS, PUSH_WORDS, QMD_WORDS};

#[no_mangle]
pub static NV_RS_AUDIT_FIRMWARE_UNPACK: fn(
    nv_rs_core::gpu::firmware_unpack::Header,
    nv_rs_core::gpu::firmware_unpack::Role,
    &[u8],
    nv_rs_core::gpu::firmware_unpack::Limits,
    core::num::NonZeroUsize,
) -> Result<crate::firmware::Firmware, crate::firmware::CreationFailure> =
    crate::firmware::Firmware::unpack;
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
