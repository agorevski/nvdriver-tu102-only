extern crate std;

use super::{Bar1Invalidate, Bar1RootIo};
use crate::gpu::chip_arch::BootId;
use core::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::vec::Vec;

const ROOT: u64 = 0x2_f1ca_c000;
const INSTANCE: u64 = 0x2_f1cb_0000;
const BLOCK: u32 = 0xb8_0f40;
const STATUS: u32 = 0xb8_0f50;
const INVALIDATE: u32 = 0xb8_30b0;
const BIND: u32 = 0x802f_1cb0;
const OLD: u64 = 0x0123_4562;
const NEW: u64 = 0x089a_bcd2;
const FB_LEN: u64 = 0x3_0000_0000;

// Stock open-gpu-kernel-modules 580.178.04: src/nvidia/src/kernel/mem_mgr/

#[derive(Debug, PartialEq, Eq)]
enum Op {
    Read(u32, u32),
    Write(u32, u32),
    ReadFb(u64),
    ReadRoot(u64),
    WriteRoot(u64, u64),
    Flush,
}

use Op::*;

struct Mock {
    trace: RefCell<Vec<Op>>,
    status: RefCell<VecDeque<u32>>,
    stuck_status: u32,
    block: u32,
    pdb: u64,
    root: Cell<u64>,
    drop_new_write: bool,
}

impl Mock {
    fn new(status: &[u32]) -> Self {
        Self {
            trace: RefCell::default(),
            status: RefCell::new(status.iter().copied().collect()),
            stuck_status: 0,
            block: BIND,
            pdb: ROOT,
            root: Cell::new(OLD),
            drop_new_write: false,
        }
    }

    fn log(&self, op: Op) {
        self.trace.borrow_mut().push(op);
    }
}

impl Bar1RootIo for Mock {
    fn read_reg(&self, reg: u32) -> u32 {
        let value = match reg {
            BLOCK => self.block,
            0xb8_0f48 => BIND, // Deliberately plausible BAR2 data: the address must be checked.
            STATUS => self
                .status
                .borrow_mut()
                .pop_front()
                .unwrap_or(self.stuck_status),
            _ => 0,
        };
        self.log(Read(reg, value));
        value
    }

    fn write_reg(&self, reg: u32, value: u32) {
        self.log(Write(reg, value));
    }

    fn flush_writes(&self) {
        self.log(Flush);
    }

    fn read_fb32(&self, addr: u64) -> u32 {
        self.log(ReadFb(addr));
        match addr {
            a if a == INSTANCE + 0x200 => self.pdb as u32 | 0xc00,
            a if a == INSTANCE + 0x204 => (self.pdb >> 32) as u32,
            _ => 0,
        }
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

    fn poll_bind(&self, mut done: impl FnMut() -> bool) -> bool {
        (0..4).any(|_| done())
    }

    fn invalidate_wait(&self) -> Result<(), i32> {
        assert_eq!(self.read_reg(INVALIDATE), 0);
        Ok(())
    }
}

#[test]
fn turing_bar1_root_invalidates_without_rebinding() {
    let io = Mock::new(&[]);
    let turing = Bar1Invalidate::from_boot(BootId::from_pmc_boot(0x1620_00a1, 0x1620_0000));
    assert_eq!(turing.update_bar1_root(&io, ROOT, NEW, FB_LEN), Ok(()));
    assert_eq!(
        *io.trace.borrow(),
        [
            WriteRoot(ROOT, NEW),
            ReadRoot(ROOT),
            Read(INVALIDATE, 0),
            Write(0xb8_30a0, 0x02f1_cac0),
            Write(0xb8_30a4, 0),
            Write(INVALIDATE, 0x8000_00c5),
            Read(INVALIDATE, 0),
        ]
    );
}
