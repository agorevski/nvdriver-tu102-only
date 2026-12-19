use super::*;
extern crate std;
use std::vec::Vec;

struct Case {
    operation: u8,
    value: u32,
    initial: u8,
    result: u32,
    final_marker: u8,
    events: &'static [(u8, u32, u32)],
}
include!("interrupt_vectors.rs");
struct Io {
    value: u32,
    events: Vec<(u8, u32, u32)>,
    fail_at: Option<usize>,
}
impl RegisterIo for Io {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        self.events.push((0, offset, self.value));
        if self.fail_at == Some(self.events.len()) {
            Err(NvStatus(0x40))
        } else {
            Ok(self.value)
        }
    }
    fn write32(&mut self, offset: u32, value: u32) -> Result<(), NvStatus> {
        self.events.push((1, offset, value));
        if self.fail_at == Some(self.events.len()) {
            Err(NvStatus(0x40))
        } else {
            Ok(())
        }
    }
}
#[test]
fn actual_original_bodies_preserve_enable_bits_and_raw_timer_marker() {
    for case in CASES {
        let mut io = Io {
            value: case.value,
            events: Vec::new(),
            fail_at: None,
        };
        let mut state = State::from_owner(case.initial);
        let kind = if case.operation & 1 == 0 {
            Kind::Alarm
        } else {
            Kind::Countdown
        };
        let result = if case.operation < 2 {
            u32::from(pending(&mut io, kind).unwrap())
        } else {
            enable(&mut io, &mut state, kind).unwrap().status().0
        };
        assert_eq!(result, case.result);
        assert_eq!(state.alarm_enabled_byte(), case.final_marker);
        assert_eq!(io.events, case.events);
    }
}
#[test]
fn unavailable_read_or_write_does_not_mark_alarm_enabled() {
    for fail_at in [1, 2] {
        for kind in [Kind::Alarm, Kind::Countdown] {
            let mut io = Io {
                value: 0x80,
                events: Vec::new(),
                fail_at: Some(fail_at),
            };
            let mut state = State::from_owner(0xa5);
            assert_eq!(enable(&mut io, &mut state, kind), Err(NvStatus(0x40)));
            assert_eq!(state.alarm_enabled_byte(), 0xa5);
            assert_eq!(io.events.len(), fail_at);
        }
    }
}
