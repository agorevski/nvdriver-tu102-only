//! Actual C probe publication and Rust lease lookup in the Linux guest.
use crate::{
    gpu::GpuLease,
    gpu_registry::{self, Key},
};
pub unsafe fn probe(lease: &GpuLease, out: *mut Key) -> i32 {
    let mut checks = 0;
    macro_rules! check {
        ($p:expr) => {
            if !$p {
                return -5;
            }
            checks += 1;
        };
    }
    let key = match gpu_registry::key_for(lease) {
        Ok(k) => k,
        Err(_) => return -5,
    };
    checks += 1;
    check!(key.index() < 32 && key.generation() != 0);
    check!(gpu_registry::keys().iter().flatten().count() == 1);
    let acquired = match gpu_registry::acquire(key) {
        Ok(g) => g,
        Err(_) => return -5,
    };
    checks += 1;
    check!(gpu_registry::key_for(&acquired) == Ok(key));
    check!(acquired.identity() == lease.identity());
    check!(!acquired.hardware_ready());
    check!(gpu_registry::acquire(Key::invalid()).is_err());
    core::ptr::write(out, key);
    checks
}
pub unsafe fn removed(key: Key) -> i32 {
    if gpu_registry::acquire(key).is_ok() {
        return -5;
    }
    if !gpu_registry::keys().iter().all(Option::is_none) {
        return -5;
    }
    2
}
