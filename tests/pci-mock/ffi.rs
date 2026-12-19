#[path = "../../src/nvidia/kernel/fifo_ids.rs"]
#[allow(dead_code)]
mod fifo_ids;
#[path = "../../src/nvidia/kernel/pci.rs"]
#[allow(dead_code)]
mod pci;
#[path = "../../src/nvidia/kernel/timer.rs"]
#[allow(dead_code)]
mod timer;
use core::{ffi::c_void, num::NonZeroU32};
use nv_rs_abi::NvStatus;
use nv_rs_core::fifo::{context, lpwr, preempt};
use nv_rs_core::{
    fifo::deadline::{self, Mode, Program},
    gpu::{
        gv100::load::access::PciAddress,
        timer::{self as ptimer, interrupt::Kind},
        RuntimeVariant,
    },
};

mod gpu {
    use super::{c_void, pci::LinuxPci};

    pub struct GpuLease(pub LinuxPci);
    pub struct LockedGpuRegisters;

    impl GpuLease {
        pub fn pci_token(&self) -> *mut c_void {
            self.0.token()
        }
        pub fn matches_pci(&self, pci: *mut c_void) -> bool {
            self.pci_token() == pci
        }
        pub fn same_owner(&self, other: &Self) -> bool {
            self.matches_pci(other.pci_token())
        }
        pub fn identity(&self) -> Result<(u32, u32), i32> {
            Ok((0x14, 0))
        }
        pub unsafe fn lock_register_io(&self) -> Result<LockedGpuRegisters, i32> {
            Ok(LockedGpuRegisters)
        }
    }

    impl nv_rs_core::gpu::registers::RegisterIo for LockedGpuRegisters {
        fn read32(&mut self, _: u32) -> Result<u32, super::NvStatus> {
            panic!("fixture only admits IRQ MMIO")
        }
        fn write32(&mut self, _: u32, _: u32) -> Result<(), super::NvStatus> {
            panic!("fixture only admits IRQ MMIO")
        }
    }
}

mod clock {
    pub struct LinuxClock;
    impl LinuxClock {
        pub fn system_time(&self) -> nv_rs_core::gpu::timer::init::SystemTime {
            panic!("fixture only admits the FIFO clock")
        }
    }
}

unsafe extern "C" {
    fn nv_rs_fixture_owner() -> *mut c_void;
    fn nv_rs_fixture_command_read_error(error: i32);
    fn nv_rs_fixture_bus_master_enabled() -> bool;
    fn nv_rs_fixture_bus_master_clears() -> u32;
    fn nv_rs_pci_revoke_bus_master_for_suspend(pci: *mut c_void);
    fn nv_rs_pci_clear_suspend_dma_revoked(pci: *mut c_void) -> bool;
    fn nv_rs_fixture_queries() -> u32;
    fn nv_rs_fixture_balanced() -> bool;
    fn nv_rs_fixture_clean() -> bool;
    fn nv_rs_fixture_no_access() -> bool;
    fn nv_rs_fixture_disconnect_target();
    fn nv_rs_fixture_config(offset: u32, value: u32, error: i32);
    fn nv_rs_fixture_config_reads() -> u32;
    fn nv_rs_fixture_set_pending(value: u32);
    fn nv_rs_fixture_pending() -> u32;
    fn nv_rs_fixture_set_timer(lo: u32, hi: u32);
    fn nv_rs_fixture_alarm() -> u32;
    fn nv_rs_fixture_countdown() -> u32;
    fn nv_rs_fixture_reads() -> u32;
    fn nv_rs_fixture_writes() -> u32;
    fn nv_rs_fixture_lock_state(pci: *mut c_void) -> u32;
    fn nv_rs_fixture_context_word(offset: u32) -> u32;
    fn nv_rs_fixture_pmu_mutex_setup();
    fn nv_rs_fixture_pmu_mutex_owner() -> u32;
    fn nv_rs_fixture_pmu_return_id() -> u32;
}
#[test]
fn actual_pci_and_fifo_owners_preserve_reference_and_irq_boundaries() {
    let mut owner = unsafe { pci::LinuxPci::from_probe(nv_rs_fixture_owner()).unwrap() };
    let mut boot_bus_master = pci::BootBusMaster::default();
    unsafe {
        let generation = pci::nv_rs_pci_suspend_dma_gen(owner.token());
        nv_rs_fixture_command_read_error(-5);
        assert_eq!(boot_bus_master.enable(owner.token()), Err(-5));
        assert!(nv_rs_fixture_bus_master_enabled());
        assert_eq!(boot_bus_master.confirm_disabled_for_gen(owner.token(), generation), Err(-5));
        assert!(!nv_rs_fixture_bus_master_enabled());
        assert!(boot_bus_master.may_be_enabled());
        nv_rs_fixture_command_read_error(0);
        assert_eq!(boot_bus_master.confirm_disabled_for_gen(owner.token(), generation), Ok(()));
        assert!(!boot_bus_master.may_be_enabled());

        boot_bus_master.enable(owner.token()).unwrap();
        nv_rs_pci_revoke_bus_master_for_suspend(owner.token());
        assert!(nv_rs_pci_clear_suspend_dma_revoked(owner.token()));
        owner.bus_master(true).unwrap();
        let clears = nv_rs_fixture_bus_master_clears();
        assert_eq!(boot_bus_master.confirm_disabled_for_gen(owner.token(), generation), Err(pci::ESTALE));
        assert_eq!(nv_rs_fixture_bus_master_clears(), clears);
        assert!(nv_rs_fixture_bus_master_enabled());
        owner.bus_master(false).unwrap();
    }

    let address = PciAddress {
        domain: i32::MAX as u32,
        bus: 255,
        slot: 31,
        function: 7,
    };
    assert_eq!(owner.pci_function_present(address), Ok(true));
    assert!(unsafe { nv_rs_fixture_balanced() && nv_rs_fixture_no_access() });
    assert_eq!(
        owner.pci_function_present(PciAddress {
            function: 6,
            ..address
        }),
        Ok(false)
    );
    let queries = unsafe { nv_rs_fixture_queries() };
    for invalid in [
        PciAddress {
            domain: 0x80000000,
            ..address
        },
        PciAddress {
            slot: 32,
            ..address
        },
        PciAddress {
            function: 8,
            ..address
        },
    ] {
        assert_eq!(owner.pci_function_present(invalid), Err(-22));
    }
    assert_eq!(unsafe { nv_rs_fixture_queries() }, queries);
    unsafe { nv_rs_fixture_config(0xffc, u32::MAX, 0) };
    assert_eq!(
        owner.read_function_config32(address, 0xffc),
        Ok(Some(u32::MAX))
    );
    assert_eq!(
        owner.read_function_config32(
            PciAddress {
                function: 6,
                ..address
            },
            0xffc
        ),
        Ok(None)
    );
    unsafe { nv_rs_fixture_config(0xffc, 0, 0x86) };
    assert_eq!(owner.read_function_config32(address, 0xffc), Err(-5));
    let reads = unsafe { nv_rs_fixture_config_reads() };
    assert_eq!(owner.read_function_config32(address, 1), Err(-22));
    assert_eq!(owner.read_function_config32(address, 0x1000), Err(-34));
    assert_eq!(unsafe { nv_rs_fixture_config_reads() }, reads);
    assert!(unsafe { nv_rs_fixture_balanced() && nv_rs_fixture_no_access() });
    unsafe { nv_rs_fixture_disconnect_target() };
    assert_eq!(owner.pci_function_present(address), Ok(false));
    assert_eq!(owner.read_function_config32(address, 0), Err(-19));
    assert!(unsafe { nv_rs_fixture_balanced() && nv_rs_fixture_no_access() });
    let queries = unsafe { nv_rs_fixture_queries() };
    unsafe { owner.mark_removed() };
    assert_eq!(owner.pci_function_present(address), Err(-19));
    assert_eq!(owner.read_function_config32(address, 0), Err(-19));
    assert_eq!(unsafe { nv_rs_fixture_queries() }, queries);
    drop(owner);
    assert!(unsafe {
        nv_rs_fixture_clean() && nv_rs_fixture_balanced() && nv_rs_fixture_no_access()
    });
    validate_fifo_deadlines();
}

struct FixtureTimer {
    pci: *mut c_void,
    now: u64,
    last: Option<Program>,
}

impl deadline::Timer for FixtureTimer {
    fn sample(&mut self) -> Result<u64, NvStatus> {
        assert_eq!(unsafe { nv_rs_fixture_lock_state(self.pci) }, 2);
        Ok(self.now)
    }
    fn program(&mut self, program: Program) -> Result<(), NvStatus> {
        assert_eq!(unsafe { nv_rs_fixture_lock_state(self.pci) }, 2);
        self.last = Some(program);
        Ok(())
    }
}

// Called from the existing fixture test because the C fixture is a singleton.
fn validate_fifo_deadlines() {
    let pci = unsafe { pci::LinuxPci::from_probe(nv_rs_fixture_owner()).unwrap() };
    validate_fifo_context(&pci);
    let gpu = gpu::GpuLease(pci.try_lease().unwrap());
    let mut fifo = unsafe { fifo_ids::FifoNamespace::attach_gv100(gpu, 2).ok().unwrap() };
    let mut timer = FixtureTimer {
        pci: pci.token(),
        now: 500,
        last: None,
    };
    let mode = Mode {
        fifo_countdown: false,
        timer_alternate: false,
    };
    let mut first = fifo.reserve_native_pair().ok().unwrap();
    let mut later = fifo.reserve_native_pair().ok().unwrap();
    assert_eq!(
        first.schedule_deadline(256, 0),
        Err(fifo_ids::Error::Unpublished)
    );
    assert_eq!(fifo.close(), Err(fifo_ids::Error::Busy));
    first.mark_gpu_visible().unwrap();
    later.mark_gpu_visible().unwrap();
    first.schedule_deadline(256, 0).unwrap();
    later.schedule_deadline(1024, 0).unwrap();
    unsafe { nv_rs_fixture_set_pending(0) };
    assert_eq!(
        unsafe {
            fifo.service_deadline_irq(&pci, Kind::Alarm, &mut timer, mode, |_| {
                panic!("a nonpending interrupt cannot dispatch")
            })
        },
        Ok(None)
    );
    assert_eq!(timer.last, None);
    unsafe { nv_rs_fixture_set_pending(3) };
    let mut expired = None;
    let first_group = first.group().unwrap();
    let result = unsafe {
        fifo.service_deadline_irq(&pci, Kind::Alarm, &mut timer, mode, |group| {
            assert_eq!(nv_rs_fixture_lock_state(pci.token()), 0);
            assert_eq!(nv_rs_fixture_pending(), 1);
            assert_eq!(
                first.release_after_gpu_quiescence(),
                Err(fifo_ids::Error::Busy)
            );
            expired = Some(group);
            Ok(())
        })
    };
    assert_eq!(result, Ok(Some(Ok(()))));
    assert_eq!(expired, Some(first_group));
    assert_eq!(timer.last, Some(Program::Alarm(10_500)));
    validate_bar0_timer(&pci, &fifo, mode);
    unsafe {
        first.release_after_gpu_quiescence().unwrap();
        later.release_after_gpu_quiescence().unwrap();
    }
    let mut reused = fifo.reserve_native_pair().ok().unwrap();
    assert_eq!(reused.group(), Ok(0));
    assert_eq!(reused.cancel_deadline(), Ok(false));
    timer.last = None;
    unsafe { fifo.rearm_deadlines(&mut timer, mode).unwrap() };
    assert_eq!(timer.last, None);
    reused.rollback_unpublished().unwrap();
    fifo.close().unwrap();
    drop(pci);
    assert!(unsafe { nv_rs_fixture_clean() });
}

fn validate_fifo_context(pci: &pci::LinuxPci) {
    let descriptor = context::Descriptor {
        address: 0x123_456_000,
        address_space_70: 1,
        coherency_7c: 1,
    };
    let policy = preempt::Policy {
        blocked_917: 0,
        lost_or_disabled_918: 0,
        blocked_926: 0,
        restriction_enabled_52f3: true,
        restriction_disabled_52f2: false,
    };
    let mut rejected = context::Command::new(&descriptor, 4, 16, 0x1234_5678)
        .ok()
        .unwrap();
    let writes = unsafe { nv_rs_fixture_writes() };
    let result = unsafe {
        pci.submit_fifo_context(&mut rejected, &policy, |_| {
            assert_eq!(nv_rs_fixture_lock_state(pci.token()), 4);
            Ok(true)
        })
    };
    assert_eq!(result.unwrap().status(), NvStatus(0x40));
    assert_eq!(unsafe { nv_rs_fixture_writes() }, writes);
    assert_eq!(unsafe { nv_rs_fixture_lock_state(pci.token()) }, 0);
    let mut command = context::Command::new(&descriptor, 4, 16, 0x1234_5678)
        .ok()
        .unwrap();
    let result = unsafe {
        pci.submit_fifo_context(&mut command, &policy, |runlist| {
            assert_eq!(runlist, 4);
            assert_eq!(nv_rs_fixture_lock_state(pci.token()), 4);
            Ok(false)
        })
    };
    assert_eq!(result.unwrap().status(), NvStatus::OK);
    assert_eq!(unsafe { nv_rs_fixture_writes() } - writes, 2);
    assert_eq!(unsafe { nv_rs_fixture_context_word(0x2270) }, 0x3012_3456);
    assert_eq!(unsafe { nv_rs_fixture_context_word(0x2274) }, 0x0040_5678);
    assert_eq!(unsafe { nv_rs_fixture_lock_state(pci.token()) }, 0);

    let writes = unsafe { nv_rs_fixture_writes() };
    unsafe { nv_rs_fixture_pmu_mutex_setup() };
    let mut owner = ContextOwner {
        pci,
        mutex: lpwr::mutex::Mutex::default(),
        lookups: 0,
    };
    let mut wrapper = context::Dispatch::default();
    let mut power_reference = lpwr::Reference::default();
    let outer = unsafe {
        pci.dispatch_fifo_context(
            &mut wrapper,
            context::DispatchInput {
                descriptor: Some(&descriptor),
                runlist: 4,
                control: 7,
                thread_flags_48: 0,
            },
            &mut power_reference.context_owner(&mut owner),
        )
    };
    assert_eq!(outer.unwrap().status(), NvStatus::OK);
    assert_eq!(wrapper.child_status().unwrap().status(), NvStatus(0x40));
    assert_eq!(wrapper.command_phase(), Some(context::Phase::Restricted));
    assert_eq!(unsafe { nv_rs_fixture_writes() } - writes, 3);
    assert_eq!(unsafe { nv_rs_fixture_context_word(0x2274) }, 0x0040_5678);
    assert_eq!(unsafe { nv_rs_fixture_pmu_mutex_owner() }, 0);
    assert_eq!(unsafe { nv_rs_fixture_pmu_return_id() }, 0xbacd0042);
    assert_eq!(owner.mutex.phase(), lpwr::mutex::Phase::Idle);
    assert!(!wrapper.power_reference_held());
    assert_eq!(owner.lookups, 2);
}

struct ContextOwner<'a> {
    pci: &'a pci::LinuxPci,
    mutex: lpwr::mutex::Mutex,
    lookups: u8,
}

impl context::DispatchPolicy for ContextOwner<'_> {
    fn restriction_policy(&mut self) -> preempt::Policy {
        preempt::Policy {
            blocked_917: 0,
            lost_or_disabled_918: 0,
            blocked_926: 0,
            restriction_enabled_52f3: true,
            restriction_disabled_52f2: false,
        }
    }
    fn restricted(&mut self, runlist: u8) -> Result<bool, NvStatus> {
        assert_eq!(runlist, 4);
        let lock = unsafe { nv_rs_fixture_lock_state(self.pci.token()) };
        assert_eq!(lock, if self.lookups == 0 { 0 } else { 4 });
        self.lookups += 1;
        Ok(matches!(
            self.mutex.phase(),
            lpwr::mutex::Phase::Held { .. }
        ))
    }
    fn runlist_count(&mut self) -> Result<u32, NvStatus> {
        Ok(16)
    }
    fn diagnostic(&mut self, _: context::DispatchDiagnostic) {
        panic!("fixture admits outer dispatch");
    }
}

impl lpwr::Services for ContextOwner<'_> {
    fn pmu_policy(&mut self) -> Result<Option<lpwr::Policy>, NvStatus> {
        Ok(Some(lpwr::Policy {
            enabled_271: true,
            engine_mask_e0: 4,
            engine0_policy_130: 0,
        }))
    }
    fn try_acquire(&mut self, slot: u32, token: u32) -> Result<lpwr::Attempt, NvStatus> {
        assert_eq!((slot, token), (6, 0));
        assert_eq!(unsafe { nv_rs_fixture_lock_state(self.pci.token()) }, 0);
        unsafe { self.pci.try_pmu_lpwr_mutex(&mut self.mutex, token) }
    }
    fn release(&mut self, slot: u32, token: u32) -> Result<(), NvStatus> {
        assert_eq!((slot, token), (6, 0x42));
        assert_eq!(unsafe { nv_rs_fixture_lock_state(self.pci.token()) }, 0);
        unsafe { self.pci.release_pmu_lpwr_mutex(&mut self.mutex, token) }
    }
    fn engine_enabled(&mut self, _: u8) -> Result<bool, NvStatus> {
        panic!("fixture acquires a mutex token")
    }
    fn disable_engine(&mut self, _: u8) -> Result<(), NvStatus> {
        panic!("fixture acquires a mutex token")
    }
}

fn validate_bar0_timer(pci: &pci::LinuxPci, fifo: &fifo_ids::FifoNamespace, mode: Mode) {
    let mut state = timer::DeadlineState::from_timer(ptimer::State {
        runtime: RuntimeVariant::PfMonolithic,
        usermode_enabled_96c: false,
        retry_times_2510: 2,
        error_count_2514: 0,
    });
    let fields = timer::DeadlineFields {
        parent_present: true,
        connected_915: true,
        blocked_917: 0,
        lost_or_disabled_918: 0,
        blocked_926: 0,
        access_state_908: 0,
    };
    let mut diagnostics = Vec::new();
    {
        let mut diagnostic = |message| {
            assert_eq!(unsafe { nv_rs_fixture_lock_state(pci.token()) }, 2);
            diagnostics.push(message);
        };
        let mut source = unsafe {
            timer::DeadlineTimer::new(
                pci,
                &mut state,
                &fields,
                NonZeroU32::new(8).unwrap(),
                &mut diagnostic,
            )
            .unwrap()
        };
        unsafe { nv_rs_fixture_set_timer(512, 0) };
        let reads = unsafe { nv_rs_fixture_reads() };
        let writes = unsafe { nv_rs_fixture_writes() };
        unsafe { fifo.rearm_deadlines(&mut source, mode).unwrap() };
        assert_eq!(unsafe { nv_rs_fixture_alarm() }, 10_512);
        assert_eq!(unsafe { nv_rs_fixture_reads() } - reads, 6);
        assert_eq!(unsafe { nv_rs_fixture_writes() } - writes, 1);
        let countdown_mode = Mode {
            fifo_countdown: true,
            timer_alternate: true,
        };
        unsafe { nv_rs_fixture_set_pending(2) };
        let reads = unsafe { nv_rs_fixture_reads() };
        let writes = unsafe { nv_rs_fixture_writes() };
        assert_eq!(
            unsafe {
                fifo.service_deadline_irq(pci, Kind::Countdown, &mut source, countdown_mode, |_| {
                    panic!("future entry must stay queued")
                })
            },
            Ok(Some(Ok(())))
        );
        assert_eq!(unsafe { nv_rs_fixture_countdown() }, 10_000);
        // Pending check, expiry sample and a fresh sample for rearm.
        assert_eq!(unsafe { nv_rs_fixture_reads() } - reads, 7);
        assert_eq!(unsafe { nv_rs_fixture_writes() } - writes, 2);
        unsafe { nv_rs_fixture_set_timer(513, 0) };
        let writes = unsafe { nv_rs_fixture_writes() };
        assert_eq!(
            unsafe { fifo.rearm_deadlines(&mut source, mode) },
            Err(NvStatus(0x55))
        );
        let reads = unsafe { nv_rs_fixture_reads() };
        assert_eq!(
            unsafe { fifo.rearm_deadlines(&mut source, mode) },
            Err(NvStatus(0x55))
        );
        assert_eq!(unsafe { nv_rs_fixture_reads() }, reads);
        assert_eq!(unsafe { nv_rs_fixture_writes() }, writes);
    }
    assert!(state.recovery_required());
    assert_eq!(state.time_state().error_count_2514, 1);
    assert_eq!(diagnostics, [timer::DeadlineDiagnostic::UnstableLow(513)]);
}
