extern crate std;
use super::*;
use std::vec::Vec;
struct Case {
    operation: u8,
    bits: u8,
    mode: u32,
    initial_busy: u32,
    seconds: u32,
    microseconds: u32,
    control: u32,
    status: u32,
    busy: u32,
    events: &'static [(u8, u32, u32)],
}
include!("init_vectors.rs");
struct Backend {
    time: SystemTime,
    control: u32,
    events: Vec<(u8, u32, u32)>,
    fail: Option<usize>,
}
impl Backend {
    fn event(&mut self, event: (u8, u32, u32)) -> Result<(), NvStatus> {
        self.events.push(event);
        if self.fail == Some(self.events.len() - 1) {
            Err(NvStatus::NOT_SUPPORTED)
        } else {
            Ok(())
        }
    }
}
impl RegisterIo for Backend {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.event((0, offset, self.control))?;
        Ok(self.control)
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.event((2, offset, value))
    }
}
impl Io for Backend {
    fn system_time(&mut self) -> Result<SystemTime, NvStatus> {
        self.event((1, self.time.seconds, self.time.microseconds))?;
        Ok(self.time)
    }
    fn diagnostic(&mut self, event: Diagnostic) -> Result<(), NvStatus> {
        let tag = match event {
            Diagnostic::ControlMessage4e => 0x4e0000,
            Diagnostic::ControlMessage50 => 0x500000,
            Diagnostic::Assertion50 => 0x50,
        };
        self.event((3, tag, 0))
    }
}
fn selection(bits: u8, mode: u32) -> Selection {
    Selection {
        gpu_90b: bits & 1 != 0,
        timer_24e: bits & 2 != 0,
        gpu_998: bits & 4 != 0,
        gpu_69e4: mode,
        gpu_e01: bits & 8 != 0,
    }
}
#[test]
fn original_full_wrapper_and_programming_instructions_match_status_fields_and_order() {
    assert_eq!(CASES.len(), 2175);
    for c in CASES {
        let mut backend = Backend {
            time: SystemTime {
                seconds: c.seconds,
                microseconds: c.microseconds,
            },
            control: c.control,
            events: Vec::new(),
            fail: None,
        };
        let mut state = InitState::from_owner(c.initial_busy);
        let status = if c.operation == 0 {
            program_time(&mut backend)
        } else {
            initialize_locked(&mut backend, &mut state, &selection(c.bits, c.mode))
        };
        assert_eq!(status.map(|s| s.status()), Ok(NvStatus(c.status)));
        assert_eq!(state.busy(), c.busy);
        assert_eq!(state.unavailable(), None);
        assert_eq!(backend.events, c.events);
    }
}
#[test]
fn unavailable_services_keep_partial_busy_state_and_quarantine_all_retries() {
    for (control, count) in [(16, 4), (0, 4)] {
        for failure in 0..count {
            let mut backend = Backend {
                time: SystemTime {
                    seconds: 1,
                    microseconds: 2,
                },
                control,
                events: Vec::new(),
                fail: Some(failure),
            };
            let mut state = InitState::from_owner(7);
            assert_eq!(
                initialize_locked(&mut backend, &mut state, &selection(1, 0)).map(|s| s.status()),
                Err(NvStatus::NOT_SUPPORTED)
            );
            assert_eq!(state.busy(), 1);
            assert_eq!(state.unavailable(), Some(NvStatus::NOT_SUPPORTED));
            assert_eq!(backend.events.len(), failure + 1);
            backend.events.clear();
            backend.fail = None;
            // Even changing to the original early-return branch cannot turn
            // an unavailable partial operation into successful recovery.
            assert_eq!(
                initialize_locked(&mut backend, &mut state, &selection(2, 0)).map(|s| s.status()),
                Err(NvStatus::NOT_SUPPORTED)
            );
            assert!(backend.events.is_empty());
        }
    }
}
