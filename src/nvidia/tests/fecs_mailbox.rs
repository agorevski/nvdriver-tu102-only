use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::{
    fecs_mailbox::{
        self as fecs, Condition, Error, FailureKind, Request, Side, SubmitIo, Timing, WaitIo,
        Window,
    },
    registers::RegisterIo,
};
struct WaitCase {
    scenario: u32,
    mask: u32,
    interval: u32,
    extra: bool,
    index: u32,
    reset: u32,
    status: u32,
    value: u32,
    events: &'static [(u32, u32, u32)],
}
struct SubmitCase {
    method: u32,
    data: u32,
    clear: u32,
    clear_value: u32,
    writes: &'static [(u32, u32)],
}
include!("data/fecs_mailbox_vectors.rs");
struct Script {
    events: Vec<(u32, u32, u32)>,
    reads: Vec<u32>,
    ticks: Vec<u32>,
    read: usize,
    tick: usize,
    reset: u32,
    fail_at: Option<usize>,
}
impl Script {
    fn step(&mut self, code: u32, a: u32, b: u32) -> Result<(), usize> {
        let at = self.events.len();
        self.events.push((code, a, b));
        if self.fail_at == Some(at) {
            Err(at)
        } else {
            Ok(())
        }
    }
}
impl RegisterIo for Script {
    fn read32(&mut self, address: u32) -> Result<u32, NvStatus> {
        let value = self.reads[self.read.min(self.reads.len() - 1)];
        self.read += 1;
        self.step(2, address, value).map_err(|_| NvStatus(0xbeef))?;
        Ok(value)
    }
    fn write32(&mut self, address: u32, value: u32) -> Result<(), NvStatus> {
        self.step(12, address, value).map_err(|_| NvStatus(0xbeef))
    }
}
impl WaitIo for Script {
    type Unavailable = usize;
    fn reset_timeout(&mut self) -> Result<NvStatus, usize> {
        self.step(0, self.reset, 0)?;
        Ok(NvStatus(self.reset))
    }
    fn start_timer(&mut self, window: Window) -> Result<(), usize> {
        self.step(1, window.interval, window.flags)
    }
    fn check_timeout(&mut self) -> Result<NvStatus, usize> {
        let value = self.ticks[self.tick.min(self.ticks.len() - 1)];
        self.tick += 1;
        self.step(4, value, 0)?;
        Ok(NvStatus(value))
    }
    fn invalid_condition(&mut self, side: Side, operation: u32) -> Result<(), usize> {
        self.step(3, if side == Side::Success { 1 } else { 2 }, operation)
    }
    fn extra_work_033180(&mut self) -> Result<(), usize> {
        self.step(5, 0, 0)
    }
    fn yield_049819(&mut self) -> Result<(), usize> {
        self.step(6, 0, 0)
    }
    fn report_failure(
        &mut self,
        kind: FailureKind,
        tag: u32,
        index: u32,
        value: u32,
    ) -> Result<(), usize> {
        self.step(
            7,
            if kind == FailureKind::Timeout {
                0x3000000
            } else {
                0x4000000
            },
            tag,
        )?;
        self.step(8, 0, 0)?;
        if kind == FailureKind::Timeout {
            self.step(9, 0x65, 0)
        } else {
            self.step(9, index, value)
        }
    }
}
impl SubmitIo for Script {
    type Unavailable = usize;
    fn prepare_submit(&mut self, method: u32) -> Result<(), usize> {
        self.step(13, method, 0)
    }
}
fn setup(case: &WaitCase, fail_at: Option<usize>) -> (Script, Request) {
    let (reads, ticks, sop, fop) = match case.scenario {
        0 => (vec![0x1234], vec![0], 0, 0),
        1 => (vec![0, 0x1234], vec![0], 0, 0),
        2 => (vec![0, 0xdead], vec![0], 0, 0),
        3 => (vec![0], vec![0x65], 0, 0),
        4 => (vec![0, 0x1234], vec![0x65], 0, 0),
        5 => (vec![0, 0xdead], vec![0x65], 0, 0),
        6 => (vec![0], vec![0], 99, 0),
        7 => (vec![0], vec![0], 0, 99),
        8 => (vec![0x1234], vec![0], 0, 99),
        9 => (vec![0, 0, 0], vec![0x40, 0x65], 0, 0),
        _ => unreachable!(),
    };
    (
        Script {
            events: Vec::new(),
            reads,
            ticks,
            read: 0,
            tick: 0,
            reset: case.reset,
            fail_at,
        },
        Request {
            index: case.index,
            success: Condition {
                operation: sop,
                value: 0x1234,
            },
            failure: Condition {
                operation: fop,
                value: 0xdead,
            },
            extra_work: case.extra,
            timing: Timing {
                field_1e18: case.interval,
                field_90e: case.mask & 1 != 0,
                field_4de2: case.mask & 2 != 0,
            },
        },
    )
}
#[test]
fn predicates_match_whole_original_instructions_and_diagnostic_order() {
    assert_eq!(ORIGINAL_PROBES.len(), 2240);
    for &(value, sop, sv, fop, fv, status, side) in ORIGINAL_PROBES {
        let result = fecs::evaluate(
            value,
            Condition {
                operation: sop,
                value: sv,
            },
            Condition {
                operation: fop,
                value: fv,
            },
        );
        assert_eq!(result.status, NvStatus(status));
        assert_eq!(
            result.invalid,
            match side {
                0 => None,
                1 => Some((Side::Success, sop)),
                2 => Some((Side::Failure, fop)),
                _ => unreachable!(),
            }
        );
    }
}
#[test]
fn whole_original_poll_sequences_include_final_read_after_expiration() {
    assert_eq!(ORIGINAL_WAITS.len(), 240);
    for (number, case) in ORIGINAL_WAITS.iter().enumerate() {
        let (mut io, request) = setup(case, None);
        let completed = fecs::wait(&mut io, request).unwrap();
        assert_eq!(completed.status, NvStatus(case.status), "case{number}");
        assert_eq!(completed.value, case.value, "case{number}");
        assert_eq!(io.events, case.events, "case{number}");
    }
}
#[test]
fn unavailable_services_and_bad_mailbox_never_report_completion() {
    let mut count = 0;
    for case in ORIGINAL_WAITS {
        for at in 0..case.events.len() {
            let (mut io, request) = setup(case, Some(at));
            let expected = if case.events[at].0 == 2 {
                Error::Register(NvStatus(0xbeef))
            } else {
                Error::Unavailable(at)
            };
            assert_eq!(fecs::wait(&mut io, request), Err(expected));
            assert_eq!(io.events, case.events[..=at]);
            count += 1;
        }
    }
    assert!(count > 1000);
    let (mut io, mut request) = setup(&ORIGINAL_WAITS[0], None);
    request.index = 16;
    assert_eq!(fecs::wait(&mut io, request), Err(Error::Mailbox));
    assert!(io.events.is_empty());
}
#[test]
fn submission_masks_method_and_preserves_zero_clear_and_failure_order() {
    // Whole original033685 register transcript, with Lpwr/cache preparation
    // explicitly delegated. The fixture does not prove a real prep provider.
    assert_eq!(ORIGINAL_SUBMISSIONS.len(), 144);
    for case in ORIGINAL_SUBMISSIONS {
        let (mut io, _) = setup(&ORIGINAL_WAITS[0], None);
        let command = || fecs::Submission {
            method: case.method,
            data: case.data,
            clear_index: case.clear,
            clear_value: case.clear_value,
        };
        fecs::submit(&mut io, command()).unwrap();
        let mut expected = vec![(13, case.method, 0)];
        expected.extend(case.writes.iter().map(|&(a, b)| (12, a, b)));
        assert_eq!(io.events, expected);
        for at in 0..expected.len() {
            let (mut io, _) = setup(&ORIGINAL_WAITS[0], Some(at));
            assert!(fecs::submit(&mut io, command()).is_err());
            assert_eq!(io.events, expected[..=at]);
        }
    }
}
