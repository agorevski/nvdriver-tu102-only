//! Requests of firmware files through the Linux firmware loader.
use core::{ffi::c_void, ptr::NonNull};

unsafe extern "C" {
    fn nv_rs_firmware_request(
        pci: *mut c_void,
        name: *const u8,
        data: *mut *const u8,
        size: *mut usize,
        handle: *mut *mut c_void,
    ) -> i32;
    fn nv_rs_firmware_release(handle: *mut c_void);
}

/// A file held by the Linux firmware loader until `nv_rs_firmware_release(handle)`.
pub(crate) struct Requested {
    pub handle: NonNull<c_void>,
    pub data: NonNull<u8>,
    pub size: usize,
}

/// A failed request holds nothing; any returned handle was released.
pub(crate) use nv_rs_core::gpu::gsp_image::FirmwareRequestError as RequestError;

/// `nv_rs_firmware_request` for the NUL-terminated `name`.
/// # Safety
/// `pci` is the live adapter token of the calling owner, `name` points to a NUL-terminated
/// string, and the caller is in sleepable process context without spinlocks held.
#[inline(never)]
pub(crate) unsafe fn request_cstr(
    pci: *mut c_void,
    name: *const u8,
) -> Result<Requested, RequestError> {
    let mut data = core::ptr::null();
    let mut size = 0usize;
    let mut handle = core::ptr::null_mut();
    let error = unsafe { nv_rs_firmware_request(pci, name, &mut data, &mut size, &mut handle) };
    if let (0, Some(handle), Some(data)) =
        (error, NonNull::new(handle), NonNull::new(data.cast_mut()))
    {
        return Ok(Requested { handle, data, size });
    }
    // Whatever the loader handed back on a failure is released, also with an
    // errno (the C loader sets no handle then; the GA10x path always did this).
    if !handle.is_null() {
        unsafe { nv_rs_firmware_release(handle) };
    }
    Err(if error != 0 {
        RequestError::Loader(error)
    } else {
        RequestError::NoData
    })
}

/// [`request_cstr`] for a path given without its NUL (a driver profile's firmware name):
/// empty or 96 bytes and longer is `Loader(-EINVAL)`. The path is terminated in a stack buffer with
/// volatile stores, which keep the copy from becoming a `memcpy` call.
/// # Safety
/// Same requirements as [`request_cstr`].
#[inline(never)]
pub(crate) unsafe fn request_bytes(
    pci: *mut c_void,
    raw: &[u8],
) -> Result<Requested, RequestError> {
    if raw.is_empty() || raw.len() >= 96 {
        return Err(RequestError::Loader(-22));
    }
    let mut buf = core::mem::MaybeUninit::<[u8; 96]>::uninit();
    let dst = buf.as_mut_ptr().cast::<u8>();
    for (i, &b) in raw.iter().enumerate() {
        unsafe { core::ptr::write_volatile(dst.add(i), b) };
    }
    unsafe { core::ptr::write_volatile(dst.add(raw.len()), 0) };
    unsafe { request_cstr(pci, dst.cast_const()) }
}
