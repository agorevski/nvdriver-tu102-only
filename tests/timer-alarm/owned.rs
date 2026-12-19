pub use nv_rs_core::gpu;
#[path = "../../src/nvidia/src/gpu/timer/alarm.rs"]
mod alarm;
use alarm::*;
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::bringup::ExecutedStatus;
struct Vector {
    kind: u8,
    deadline: u64,
    flags: u64,
    gpu908: u32,
    disabled: u8,
    countdown: u8,
    policy: u8,
    times: &'static [u64],
    pending: &'static [u8],
    events: &'static [&'static [u64]],
    status: Option<u32>,
}
#[rustfmt::skip]
#[path="vectors.rs"] mod data;
use data::VECTORS;
struct Backend<'a> {
    v: &'a Vector,
    events: Vec<Vec<u64>>,
    time: usize,
    pending: usize,
    fail: Option<usize>,
    countdown: u8,
    after_time: Option<u8>,
}
impl<'a> Backend<'a> {
    fn new(v: &'a Vector) -> Self {
        Self {
            v,
            events: vec![],
            time: 0,
            pending: 0,
            fail: None,
            countdown: v.countdown,
            after_time: None,
        }
    }
    fn event(&mut self, e: Vec<u64>) -> Result<(), NvStatus> {
        let at = self.events.len();
        self.events.push(e);
        if self.fail == Some(at) {
            Err(NvStatus(0xdead))
        } else {
            Ok(())
        }
    }
}
impl Io for Backend<'_> {
    fn disabled_24c(&mut self) -> Result<u8, NvStatus> {
        self.event(vec![0, 0x24c, u64::from(self.v.disabled)])?;
        Ok(self.v.disabled)
    }
    fn countdown_248(&mut self) -> Result<u8, NvStatus> {
        self.event(vec![0, 0x248, u64::from(self.countdown)])?;
        Ok(self.countdown)
    }
    fn gpu_access_state_908(&mut self) -> Result<u32, NvStatus> {
        self.event(vec![1, u64::from(self.v.gpu908)])?;
        Ok(self.v.gpu908)
    }
    fn write_timer(&mut self, o: u32, v: u32, f: u64) -> Result<(), NvStatus> {
        self.event(vec![2, u64::from(o), u64::from(v), f])
    }
    fn read_time_flags0(&mut self) -> Result<TimeRead, NvStatus> {
        let (value, status) = match self.v.policy {
            1 => (u64::MAX, 0xf),
            2 => (u64::MAX, 0x10),
            _ => {
                let v = self.v.times[self.time.min(self.v.times.len() - 1)];
                self.time += 1;
                (v, 0)
            }
        };
        self.event(vec![3, value, status])?;
        if let Some(new) = self.after_time.take() {
            self.countdown = new;
        }
        Ok(TimeRead {
            value,
            status: ExecutedStatus::completed(NvStatus(status as u32)),
        })
    }
    fn alarm_pending_flags0(&mut self) -> Result<u8, NvStatus> {
        let value = self.v.pending[self.pending.min(self.v.pending.len() - 1)];
        self.pending += 1;
        self.event(vec![4, u64::from(value)])?;
        Ok(value)
    }
    fn diagnostic(&mut self, d: Diagnostic) -> Result<(), NvStatus> {
        self.event(vec![
            5,
            match d {
                Diagnostic::AccessStateRejected8d => 1,
                Diagnostic::RetryLimitAf => 2,
            },
        ])
    }
}
fn run(io: &mut Backend<'_>, state: &mut State) -> Result<Option<NvStatus>, NvStatus> {
    match io.v.kind {
        0 => {
            let receipt = program_alarm(io, state, io.v.deadline, io.v.flags)?;
            let p = state.progress();
            assert_eq!(receipt.attempts, p.writes_completed);
            assert_eq!(
                receipt.stop,
                if io.v.gpu908 & 0xffff00 != 0 {
                    AlarmStop::AccessRejected
                } else if io.events.last() == Some(&vec![5, 2]) {
                    AlarmStop::RetryLimit
                } else if io.events.last().is_some_and(|e| e[0] == 4 && e[1] != 0) {
                    AlarmStop::Pending
                } else {
                    AlarmStop::Future
                }
            );
            Ok(Some(receipt.executed.status()))
        }
        1 => {
            let receipt = schedule(io, state, io.v.deadline)?;
            let branch = if io.v.disabled != 0 {
                Branch::Disabled
            } else if io.v.countdown == 0 {
                Branch::Alarm
            } else {
                Branch::Countdown
            };
            assert_eq!(receipt.branch, branch);
            assert_eq!(
                receipt.ignored_time_status,
                io.events
                    .iter()
                    .rev()
                    .find(|e| e[0] == 3)
                    .map(|e| NvStatus(e[2] as u32))
            );
            assert_eq!(
                receipt.ignored_dispatch_status,
                if branch == Branch::Disabled {
                    None
                } else if branch == Branch::Alarm && io.v.gpu908 & 0xffff00 != 0 {
                    Some(NvStatus(0x11))
                } else {
                    Some(NvStatus::OK)
                }
            );
            Ok(None)
        }
        2 => Ok(Some(
            program_countdown(io, state, io.v.deadline as u32, io.v.flags)?.status(),
        )),
        _ => panic!("kind"),
    }
}
#[test]
fn actual_whole_original_scheduling_alarm_countdown_and_statuses() {
    for v in VECTORS {
        let mut io = Backend::new(v);
        let mut state = State::from_owner();
        let status = run(&mut io, &mut state).unwrap();
        assert_eq!(status.map(|s| s.0), v.status);
        let expected: Vec<Vec<u64>> = v.events.iter().map(|x| x.to_vec()).collect();
        assert_eq!(io.events, expected);
        let p = state.progress();
        assert_eq!(
            usize::from(p.writes_completed),
            io.events.iter().filter(|e| e[0] == 2).count()
        );
        assert_eq!(
            usize::from(p.time_reads_completed),
            io.events.iter().filter(|e| e[0] == 3).count()
        );
        assert!(p.writes_completed <= 24);
        assert!(state.unavailable().is_none());
    }
}
#[test]
fn unavailable_at_every_service_boundary_retains_partial_effects_and_quarantines() {
    let mut injections = 0;
    for v in VECTORS {
        for fail in 0..v.events.len() {
            let mut io = Backend::new(v);
            io.fail = Some(fail);
            let mut state = State::from_owner();
            assert_eq!(run(&mut io, &mut state).err(), Some(NvStatus(0xdead)));
            assert_eq!(state.unavailable(), Some(NvStatus(0xdead)));
            let prefix = &v.events[..fail];
            let p = state.progress();
            assert_eq!(
                usize::from(p.writes_completed),
                prefix.iter().filter(|e| e[0] == 2).count()
            );
            assert_eq!(
                usize::from(p.time_reads_completed),
                prefix.iter().filter(|e| e[0] == 3).count()
            );
            assert_eq!(
                usize::from(p.pending_reads_completed),
                prefix.iter().filter(|e| e[0] == 4).count()
            );
            let n = io.events.len();
            assert_eq!(
                schedule(&mut io, &mut state, 1).err(),
                Some(NvStatus(0xdead))
            );
            assert_eq!(io.events.len(), n);
            injections += 1;
        }
    }
    assert!(injections > 1000);
}
#[test]
fn live_flags_are_not_captured_in_software_state_across_rearms() {
    let v = VECTORS
        .iter()
        .find(|v| {
            v.kind == 1
                && v.disabled == 0
                && v.countdown == 1
                && v.policy == 0
                && v.deadline == 1
                && v.times == [0]
        })
        .unwrap();
    let mut io = Backend::new(v);
    io.after_time = Some(0);
    let mut state = State::from_owner();
    assert_eq!(
        schedule(&mut io, &mut state, 1).unwrap().branch,
        Branch::Countdown
    );
    assert_eq!(io.countdown, 0);
    assert_eq!(
        schedule(&mut io, &mut state, 1).unwrap().branch,
        Branch::Alarm
    );
    assert_eq!(state.progress().writes_completed, 1);
}
