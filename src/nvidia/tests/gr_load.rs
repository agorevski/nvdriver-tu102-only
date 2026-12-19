//! Differential parent sequencing; child providers remain explicit scripted
//! services and these tests never establish GR hardware initialization.
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::gr_load::{Configuration, Error, Load, Phase, Services};
struct Case {
    mask: u32,
    flags: u32,
    query: u32,
    status: u32,
    control: u32,
    initial: bool,
    final_byte: bool,
    events: &'static [(u32, u32)],
}
include!("data/gr_load_vectors.rs");
struct Script {
    events: Vec<(u32, u32)>,
    control: u32,
    status: NvStatus,
    query: u32,
    fail_at: Option<usize>,
    quiesce_fail: bool,
}
impl Script {
    fn step(&mut self, code: u32, value: u32) -> Result<(), usize> {
        let index = self.events.len();
        self.events.push((code, value));
        if self.fail_at == Some(index) {
            Err(index)
        } else {
            Ok(())
        }
    }
}
impl Services for Script {
    type Unavailable = usize;
    fn read_control(&mut self) -> Result<u32, usize> {
        self.step(0, self.control)?;
        Ok(self.control)
    }
    fn write_control(&mut self, value: u32) -> Result<(), usize> {
        self.step(1, value)
    }
    fn prepare_033468(&mut self) -> Result<(), usize> {
        self.step(2, 0)
    }
    fn initialize_033298(&mut self) -> Result<NvStatus, usize> {
        self.step(3, 1)?;
        Ok(self.status)
    }
    fn report_init_error(&mut self, status: NvStatus) -> Result<(), usize> {
        self.step(4, status.0)?;
        self.step(5, 0x2e5)
    }
    fn falcon_027641(&mut self) -> Result<(), usize> {
        self.step(6, 0)
    }
    fn query_c78(&mut self) -> Result<u32, usize> {
        self.step(7, self.query)?;
        Ok(self.query)
    }
    fn falcon_method_80(&mut self) -> Result<(), usize> {
        self.step(8, 0)
    }
    fn finish_033505(&mut self) -> Result<(), usize> {
        self.step(9, 0)
    }
    fn method_1428(&mut self, flags: u32) -> Result<(), usize> {
        self.step(10, flags)
    }
    fn method_1438(&mut self, flags: u32) -> Result<(), usize> {
        self.step(11, flags)
    }
    fn quiesce_for_teardown(&mut self) -> Result<(), usize> {
        if self.quiesce_fail {
            Err(999)
        } else {
            Ok(())
        }
    }
}
fn owner(case: &Case, fail_at: Option<usize>) -> Load<Script> {
    Load::new(
        Script {
            events: Vec::new(),
            control: case.control,
            status: NvStatus(case.status),
            query: case.query,
            fail_at,
            quiesce_fail: false,
        },
        Configuration {
            field_15ab: case.mask & 1 != 0,
            field_1595: case.mask & 2 != 0,
            field_15d3: case.mask & 4 != 0,
            field_15e5: case.mask & 8 != 0,
        },
        case.initial,
    )
}
#[test]
fn complete_original_load_parent_sequences_and_statuses() {
    assert_eq!(ORIGINAL_CASES.len(), 576);
    for (index, case) in ORIGINAL_CASES.iter().enumerate() {
        let mut load = owner(case, None);
        assert_eq!(load.phase(), Phase::New);
        assert_eq!(
            load.run(case.flags),
            if case.status == 0 {
                Ok(())
            } else {
                Err(Error::Executed(NvStatus(case.status)))
            },
            "case{index}"
        );
        assert_eq!(load.services().events, case.events, "case{index}");
        assert_eq!(load.field_1591(), case.final_byte, "case{index}");
        assert_eq!(
            load.phase(),
            if case.status == 0 {
                Phase::Complete
            } else {
                Phase::Quarantined
            }
        );
        assert_eq!(load.run(case.flags), Err(Error::State));
        assert!(load.try_into_services_after_quiescence().is_ok());
    }
}
#[test]
fn unavailable_children_quarantine_resources_and_failed_quiescence_retains_owner() {
    let mut injections = 0;
    for case in ORIGINAL_CASES {
        for fail_at in 0..case.events.len() {
            let mut load = owner(case, Some(fail_at));
            assert_eq!(load.run(case.flags), Err(Error::Unavailable(fail_at)));
            assert_eq!(load.services().events, case.events[..=fail_at]);
            assert_eq!(load.field_1591(), case.initial);
            assert_eq!(load.phase(), Phase::Quarantined);
            let before = load.services().events.len();
            assert_eq!(load.run(case.flags), Err(Error::State));
            assert_eq!(load.services().events.len(), before);
            load.with_recovery(|io| io.quiesce_fail = true).unwrap();
            let (mut retained, error) = match load.try_into_services_after_quiescence() {
                Err(failure) => failure,
                Ok(_) => panic!("failed quiescence released resources"),
            };
            assert_eq!(error, 999);
            assert_eq!(retained.phase(), Phase::Quarantined);
            retained
                .with_recovery(|io| io.quiesce_fail = false)
                .unwrap();
            assert!(retained.try_into_services_after_quiescence().is_ok());
            injections += 1;
        }
    }
    assert!(injections > 3000);
}
