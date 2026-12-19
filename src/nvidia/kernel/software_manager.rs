//! Module-lifetime process mutex (`nv_rs_software_manager_lock`) that serializes the
//! runtime thread registry. Lock admission rejects atomic/IRQ contexts and recursion.
unsafe extern "C" {
    fn nv_rs_software_manager_lock() -> i32;
    fn nv_rs_software_manager_unlock();
}
pub(crate) struct Lock;
impl Lock {
    pub(crate) fn acquire() -> Result<Self, i32> {
        // SAFETY: the C adapter takes a sleepable mutex and refuses atomic, IRQ and
        // recursive callers with an error instead of blocking.
        let status = unsafe { nv_rs_software_manager_lock() };
        if status != 0 {
            Err(status)
        } else {
            Ok(Self)
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        // SAFETY: a `Lock` exists only after `nv_rs_software_manager_lock` succeeded on
        // this task, so this releases the mutex its owner holds.
        unsafe { nv_rs_software_manager_unlock() };
    }
}
