//! Actual constructed SYS OBJPFM/NBSI owner for early engine registry reads.
//! Per-GPU table-init invalidates this prefix; no absent-hardware inference.
use core::{
    ffi::c_void,
    mem,
    num::NonZeroU64,
    ptr::{self, NonNull},
    sync::atomic::{AtomicU32, AtomicU8, Ordering},
};
use nv_rs_core::mmu::nbsi_prefix;
unsafe extern "C" {
    fn nv_rs_clock_store_process_context() -> bool;
    fn nv_rs_clock_store_alloc(bytes: usize) -> *mut c_void;
}
struct Stored {
    references: AtomicU32,
    logical: NonZeroU64,
    image: [u8; nbsi_prefix::BYTES],
    phases: [AtomicU8; 32],
}
pub struct SystemPlatform {
    pointer: Option<NonNull<Stored>>,
}
pub struct PlatformReference {
    pointer: NonNull<Stored>,
}
// Image is immutable; only counts and per-GPU monotonic phase gates change.
unsafe impl Send for PlatformReference {}
unsafe impl Sync for PlatformReference {}
impl SystemPlatform {
    pub fn construct(logical: NonZeroU64) -> Result<Self, i32> {
        if !unsafe { nv_rs_clock_store_process_context() } {
            return Err(-11);
        }
        let pointer = NonNull::new(
            unsafe { nv_rs_clock_store_alloc(mem::size_of::<Stored>()) }.cast::<Stored>(),
        )
        .ok_or(-12)?;
        unsafe {
            let raw = pointer.as_ptr();
            // Field initialization avoids a large temporary kernel-stack object.
            for offset in 0..mem::size_of::<Stored>() {
                raw.cast::<u8>().add(offset).write(core::hint::black_box(0));
            }
            ptr::addr_of_mut!((*raw).references).write(AtomicU32::new(1));
            ptr::addr_of_mut!((*raw).logical).write(logical);
            for index in 0..32 {
                ptr::addr_of_mut!((*raw).phases)
                    .cast::<AtomicU8>()
                    .add(index)
                    .write(AtomicU8::new(0));
            }
            nbsi_prefix::initialize(&mut *ptr::addr_of_mut!((*raw).image));
        }
        Ok(Self {
            pointer: Some(pointer),
        })
    }
    pub fn reference(&self) -> Result<PlatformReference, i32> {
        let pointer = self.pointer.ok_or(-19)?;
        unsafe {
            pointer
                .as_ref()
                .references
                .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                    if n > 0 {
                        n.checked_add(1)
                    } else {
                        None
                    }
                })
        }
        .map_err(|_| -75)?;
        Ok(PlatformReference { pointer })
    }
    /// Caller holds the actual system/per-GPU initialization serialization. Call
    /// BEFORE any ACPI/ROM table discovery or driver-table publication. There is
    /// no reset-to-prefix operation after errors: actual later state is required.
    pub fn begin_table_initialization(&mut self, index: u32) -> Result<(), i32> {
        let pointer = self.pointer.ok_or(-19)?;
        let phase = unsafe { pointer.as_ref().phases.get(index as usize) }.ok_or(-22)?;
        phase
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| -16)?;
        Ok(())
    }
    pub fn close(&mut self) -> Result<(), i32> {
        crate::system_os::release(&mut self.pointer, |stored| &stored.references)
    }
}
impl PlatformReference {
    pub fn logical_base(&self) -> NonZeroU64 {
        unsafe { self.pointer.as_ref().logical }
    }
    pub fn try_clone(&self) -> Result<Self, i32> {
        unsafe {
            self.pointer
                .as_ref()
                .references
                .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                    if n > 1 {
                        n.checked_add(1)
                    } else {
                        None
                    }
                })
        }
        .map_err(|_| -75)?;
        Ok(Self {
            pointer: self.pointer,
        })
    }
    pub fn with_initial_image<R>(&self, read: impl FnOnce(&[u8; nbsi_prefix::BYTES]) -> R) -> R {
        read(unsafe { &self.pointer.as_ref().image })
    }
}
impl Drop for PlatformReference {
    fn drop(&mut self) {
        let old = unsafe {
            self.pointer
                .as_ref()
                .references
                .fetch_sub(1, Ordering::Release)
        };
        debug_assert!(old > 1);
    }
}
impl Drop for SystemPlatform {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
