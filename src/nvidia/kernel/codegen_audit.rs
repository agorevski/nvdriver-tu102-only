//! Compile-only roots retaining exact production constructors and payload
//! writers. This feature is never part of a loaded module; no wrapper executes
//! or changes ownership semantics to force code generation.

#[cfg(not(nv_rs_edu_guest))]
#[unsafe(no_mangle)]
pub static NV_RS_AUDIT_GA10X_KCHAN_BUILD: fn(
    &mut crate::ga10x::Ga10xGpu,
    &crate::ga10x_kchan::KchanConfig,
) -> Result<(), crate::ga10x_kchan::Fail> = crate::ga10x_kchan::build;
#[cfg(not(nv_rs_edu_guest))]
#[unsafe(no_mangle)]
pub static NV_RS_AUDIT_GA10X_KCHAN_RELEASE: fn(
    &mut crate::ga10x::Ga10xGpu,
    &crate::ga10x_kchan::KchanConfig,
) -> bool = crate::ga10x_kchan::release;
#[cfg(not(nv_rs_edu_guest))]
#[unsafe(no_mangle)]
pub static NV_RS_AUDIT_GA10X_KCHAN_RELEASE_IDLE: fn(
    &mut crate::ga10x::Ga10xGpu,
    &crate::ga10x_kchan::KchanConfig,
    fn(),
) -> bool = crate::ga10x_kchan::release_idle;
#[cfg(not(nv_rs_edu_guest))]
#[unsafe(no_mangle)]
pub static NV_RS_AUDIT_GA10X_KCHAN_PICK_CE: fn(
    &mut crate::ga10x::Ga10xGpu,
) -> Result<u32, crate::ga10x_kchan::Fail> = crate::ga10x_kchan::pick_first_async_ce;
