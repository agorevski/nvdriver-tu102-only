#[path = "../../src/nvidia/kernel/pci.rs"]
#[allow(dead_code)]
mod pci;
use core::ffi::c_void;

unsafe extern "C" {
    fn nv_rs_fixture_owner() -> *mut c_void;
    fn nv_rs_pci_open(pdev: *mut c_void, result: *mut *mut c_void) -> i32;
    fn nv_rs_pci_put(pci: *mut c_void);
    fn nv_rs_fixture_command_read_error(error: i32);
    fn nv_rs_fixture_bus_master_enabled() -> bool;
    fn nv_rs_fixture_bus_master_clears() -> u32;
    fn nv_rs_pci_bus_master(pci: *mut c_void, enabled: bool) -> i32;
    fn nv_rs_pci_revoke_bus_master_for_suspend(pci: *mut c_void);
    fn nv_rs_pci_clear_suspend_dma_revoked(pci: *mut c_void) -> bool;
    fn nv_rs_fixture_balanced() -> bool;
    fn nv_rs_fixture_clean() -> bool;
}
#[test]
fn boot_bus_master_follows_the_suspend_dma_generation() {
    let mut owner = core::ptr::null_mut();
    assert_eq!(unsafe { nv_rs_pci_open(nv_rs_fixture_owner(), &mut owner) }, 0);
    let mut boot_bus_master = pci::BootBusMaster::default();
    unsafe {
        let generation = pci::nv_rs_pci_suspend_dma_gen(owner);
        nv_rs_fixture_command_read_error(-5);
        assert_eq!(boot_bus_master.enable(owner), Err(-5));
        assert!(nv_rs_fixture_bus_master_enabled());
        assert_eq!(boot_bus_master.confirm_disabled_for_gen(owner, generation), Err(-5));
        assert!(!nv_rs_fixture_bus_master_enabled());
        assert!(boot_bus_master.may_be_enabled());
        nv_rs_fixture_command_read_error(0);
        assert_eq!(boot_bus_master.confirm_disabled_for_gen(owner, generation), Ok(()));
        assert!(!boot_bus_master.may_be_enabled());

        boot_bus_master.enable(owner).unwrap();
        nv_rs_pci_revoke_bus_master_for_suspend(owner);
        assert!(nv_rs_pci_clear_suspend_dma_revoked(owner));
        assert_eq!(nv_rs_pci_bus_master(owner, true), 0);
        let clears = nv_rs_fixture_bus_master_clears();
        assert_eq!(boot_bus_master.confirm_disabled_for_gen(owner, generation), Err(pci::ESTALE));
        assert_eq!(nv_rs_fixture_bus_master_clears(), clears);
        assert!(nv_rs_fixture_bus_master_enabled());
        assert_eq!(nv_rs_pci_bus_master(owner, false), 0);
    }

    unsafe { nv_rs_pci_put(owner) };
    assert!(unsafe { nv_rs_fixture_balanced() && nv_rs_fixture_clean() });
}
