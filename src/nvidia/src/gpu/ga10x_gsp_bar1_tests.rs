extern crate std;

use super::{Bar1Invalidate, Bar1RootIo};
use core::cell::{Cell, RefCell};
use std::vec::Vec;

const ROOT: u64 = 0x2_f1ca_c000;
const INVALIDATE: u32 = 0xb8_30b0;
const OLD: u64 = 0x0123_4562;
const NEW: u64 = 0x089a_bcd2;
/// `INVALIDATE_ENTRIES` of the Turing BAR1 invalidate: trigger, all VA, single PDB, BAR hub-only,
/// SYSMEMBAR and global ACK (`kgmmuInvalidateTlb_GM107` with the TU102 downgrade hook).
const TURING_TRIGGER: u32 = 0x8000_00c5;

#[derive(Debug, PartialEq, Eq)]
enum Op {
    Read(u32, u32),
    Write(u32, u32),
    ReadFb(u64),
    ReadRoot(u64),
    WriteRoot(u64, u64),
    Check,
}

use Op::*;

struct Mock {
    trace: RefCell<Vec<Op>>,
    root: Cell<u64>,
    drop_new_write: bool,
}

impl Mock {
    fn new() -> Self {
        Self {
            trace: RefCell::default(),
            root: Cell::new(OLD),
            drop_new_write: false,
        }
    }

    fn log(&self, op: Op) {
        self.trace.borrow_mut().push(op);
    }

    fn invalidate_writes(&self) -> Vec<(u32, u32)> {
        self.trace
            .borrow()
            .iter()
            .filter_map(|op| match *op {
                Write(reg, value) => Some((reg, value)),
                _ => None,
            })
            .collect()
    }
}

impl Bar1RootIo for Mock {
    fn write_reg(&self, reg: u32, value: u32) {
        self.log(Write(reg, value));
    }

    fn read_fb32(&self, addr: u64) -> u32 {
        self.log(ReadFb(addr));
        0
    }

    fn read_root(&self, addr: u64) -> u64 {
        self.log(ReadRoot(addr));
        self.root.get()
    }

    fn write_root(&self, addr: u64, entry: u64) {
        self.log(WriteRoot(addr, entry));
        if !(self.drop_new_write && entry == NEW) {
            self.root.set(entry);
        }
    }

    fn invalidate_wait(&self) -> Result<(), i32> {
        self.log(Read(INVALIDATE, 0));
        Ok(())
    }
}

#[test]
fn turing_bar1_root_invalidates_without_rebinding() {
    let io = Mock::new();
    assert_eq!(
        Bar1Invalidate::Turing.update_bar1_root(&io, ROOT, NEW),
        Ok(())
    );
    assert_eq!(
        *io.trace.borrow(),
        [
            WriteRoot(ROOT, NEW),
            ReadRoot(ROOT),
            Read(INVALIDATE, 0),
            Write(0xb8_30a0, 0x02f1_cac0),
            Write(0xb8_30a4, 0),
            Write(INVALIDATE, TURING_TRIGGER),
            Read(INVALIDATE, 0),
        ]
    );
}

#[test]
fn zeroed_mem_selects_the_generic_invalidate() {
    assert_eq!(core::mem::size_of::<Bar1Invalidate>(), 1);
    assert_eq!(Bar1Invalidate::AllPdbs as u8, 0);
    let io = Mock::new();
    Bar1Invalidate::AllPdbs.issue(&io, ROOT).unwrap();
    assert_eq!(
        *io.trace.borrow(),
        [
            Read(INVALIDATE, 0),
            Write(INVALIDATE, 0x8000_0003),
            Read(INVALIDATE, 0)
        ]
    );
}

#[test]
fn turing_bar1_root_check_failure_rolls_back_with_a_second_invalidate() {
    let io = Mock::new();
    assert_eq!(
        Bar1Invalidate::Turing.replace_bar1_root(&io, ROOT, OLD, NEW, || {
            assert_eq!(io.root.get(), NEW);
            io.log(Check);
            Err(-5)
        }),
        Err((-5, Ok(())))
    );
    assert_eq!(io.root.get(), OLD);
    assert_eq!(
        io.invalidate_writes(),
        [
            (0xb8_30a0, 0x02f1_cac0),
            (0xb8_30a4, 0),
            (INVALIDATE, TURING_TRIGGER),
            (0xb8_30a0, 0x02f1_cac0),
            (0xb8_30a4, 0),
            (INVALIDATE, TURING_TRIGGER),
        ]
    );
    assert_eq!(
        io.trace
            .borrow()
            .iter()
            .filter(|op| matches!(op, WriteRoot(..) | Check))
            .collect::<Vec<_>>(),
        [&WriteRoot(ROOT, NEW), &Check, &WriteRoot(ROOT, OLD)]
    );
}

#[test]
fn turing_bar1_root_readback_failure_skips_check_and_rolls_back() {
    let mut io = Mock::new();
    io.drop_new_write = true;
    assert_eq!(
        Bar1Invalidate::Turing
            .replace_bar1_root(&io, ROOT, OLD, NEW, || panic!("root readback failed")),
        Err((-5, Ok(())))
    );
    assert_eq!(io.root.get(), OLD);
    assert_eq!(
        io.invalidate_writes(),
        [
            (0xb8_30a0, 0x02f1_cac0),
            (0xb8_30a4, 0),
            (INVALIDATE, TURING_TRIGGER)
        ]
    );
}

#[test]
fn turing_bar1_root_rejects_all_ones_in_either_word() {
    for entry in [0x3456_7890_ffff_ffff, 0xffff_ffff_1234_5678, u64::MAX] {
        assert!(!Bar1Invalidate::Turing.root_entry_readable(entry));
    }
    assert!(Bar1Invalidate::Turing.root_entry_readable(OLD));
    assert!(Bar1Invalidate::AllPdbs.root_entry_readable(u64::MAX));
}
