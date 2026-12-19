#!/usr/bin/env python3
"""Compile production GSP-RM firmware selection and the attach entry against fault injection.

The method and release/path declarations are extracted unchanged from the supplied
production Rust source. The attach entry point and the flush register programming use
production code. The fixture supplies PCI and firmware I/O, DMA allocation, heap
allocation, the version lock and gsprm_copy.
No kernel, firmware installation, GPU or Cargo dependency is required.
"""

from __future__ import annotations

import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile


def extract_item(source: str, pattern: str) -> str:
    matches = list(re.finditer(pattern, source, re.MULTILINE))
    if len(matches) != 1:
        raise ValueError(f"expected one declaration for {pattern!r}, found {len(matches)}")
    start = matches[0].start()
    opening = source.find("{", matches[0].end())
    if opening < 0:
        raise ValueError("missing body")
    depth = 0
    index = opening
    while index < len(source):
        if source.startswith("//", index):
            end = source.find("\n", index + 2)
            index = len(source) if end < 0 else end
        elif source.startswith("/*", index):
            nested = 1
            index += 2
            while index < len(source) and nested:
                if source.startswith("/*", index):
                    nested += 1
                    index += 2
                elif source.startswith("*/", index):
                    nested -= 1
                    index += 2
                else:
                    index += 1
            if nested:
                raise ValueError("unclosed comment")
        elif source[index] == '"':
            index += 1
            while index < len(source):
                if source[index] == "\\":
                    index += 2
                elif source[index] == '"':
                    index += 1
                    break
                else:
                    index += 1
            else:
                raise ValueError("unclosed string")
        else:
            if source[index] == "{":
                depth += 1
            elif source[index] == "}":
                depth -= 1
                if depth == 0:
                    return source[start:index + 1]
            index += 1
    raise ValueError("unclosed declaration")


FIXTURE = r'''
#![allow(dead_code)]
use core::{ffi::c_void, ptr};
use std::{cell::RefCell, collections::{HashSet, VecDeque}, ffi::CStr};
use nv_rs_core::gpu::gsp_image::GspFwRelease as Release;

const EIO: i32 = -5;
const ENOMEM: i32 = -12;
const EINVAL: i32 = -22;
const EOPNOTSUPP: i32 = -95;
const GSP_PAGE: u64 = 0x1000;

mod fw {
    pub type Result<T> = core::result::Result<T, Error>;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    @FW_ERROR@
}

@FW_ERRNO@

mod le {
    @LE_GET@
}

mod firmware_pack {
    use super::{nv_rs_firmware_release, nv_rs_firmware_request};
    use core::{ffi::c_void, ptr::NonNull};
    @REQUESTED@
    @REQUEST_ALIAS@
    @REQUEST_CSTR@
}

mod nv_rs_core {
    pub mod rmapi {
        pub mod client {
            pub fn is_auto_driver_version() -> bool {
                crate::STATE.with(|state| {
                    let state = state.borrow();
                    assert!(state.version_locked);
                    state.auto
                })
            }
        }
    }
    pub mod gpu {
        pub mod gsp_image {
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            @RELEASE_ENUM@
            @PATH_FUNCTION@
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            @REQUEST_ERROR@
            @REQUEST_ERROR_IMPL@
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            @PROBE_ERROR@
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            @PROBE_POLICY@
            @PROBE_FUNCTION@
        }
    }
}

mod rmapi_node {
    pub struct VersionLockGuard;
    impl VersionLockGuard {
        pub fn acquire() -> Self {
            crate::STATE.with(|state| {
                let mut state = state.borrow_mut();
                assert!(!state.version_locked);
                state.version_locked = true;
            });
            Self
        }
    }
    impl Drop for VersionLockGuard {
        fn drop(&mut self) {
            crate::STATE.with(|state| {
                let mut state = state.borrow_mut();
                assert!(state.version_locked);
                state.version_locked = false;
            });
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Request(String),
    Release(usize),
    Copy(Release, Vec<u8>),
}

#[derive(Clone, Copy)]
struct Reply {
    rc: i32,
    data: Option<&'static [u8]>,
    handle: usize,
}

fn found(id: usize) -> Reply {
    Reply { rc: 0, data: Some(b"selected-firmware"), handle: id }
}

fn failed(rc: i32, handle: usize) -> Reply {
    Reply { rc, data: None, handle }
}

struct State {
    auto: bool,
    version_locked: bool,
    replies: VecDeque<Reply>,
    live_handles: HashSet<usize>,
    events: Vec<Event>,
    copy_result: Result<(), i32>,
    observations: Vec<usize>,
    live_heaps: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            auto: true, version_locked: false, replies: VecDeque::new(),
            live_handles: HashSet::new(), events: Vec::new(),
            copy_result: Ok(()), observations: Vec::new(), live_heaps: 0,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

unsafe fn nv_rs_firmware_request(
    pci: *mut c_void, name: *const u8,
    data: *mut *const u8, size: *mut usize, handle: *mut *mut c_void,
) -> i32 {
    assert_eq!(pci as usize, 7);
    let name = unsafe { CStr::from_ptr(name.cast()) }.to_str().unwrap().to_owned();
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        assert!(!state.version_locked, "request_firmware must run outside the version lock");
        state.events.push(Event::Request(name));
        let reply = state.replies.pop_front().expect("unexpected extra firmware request");
        if reply.handle != 0 {
            assert!(state.live_handles.insert(reply.handle));
        }
        unsafe {
            *data = reply.data.map_or(ptr::null(), |blob| blob.as_ptr());
            *size = reply.data.map_or(0, |blob| blob.len());
            *handle = reply.handle as *mut c_void;
        }
        reply.rc
    })
}

unsafe fn nv_rs_firmware_release(handle: *mut c_void) {
    let id = handle as usize;
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        assert!(id != 0 && state.live_handles.remove(&id), "null, unknown or double release: {id}");
        state.events.push(Event::Release(id));
    });
}

struct DmaError(i32);
struct Heap<T>(Box<T>);
impl<T> Heap<T> {
    unsafe fn zeroed() -> Option<Self> {
        STATE.with(|cell| cell.borrow_mut().live_heaps += 1);
        Some(Self(Box::new(unsafe { core::mem::zeroed() })))
    }
    fn get(&mut self) -> &mut T { &mut self.0 }
    fn into_raw(self) -> *mut T { panic!("unexpected DMA leak") }
}
impl<T> Drop for Heap<T> {
    fn drop(&mut self) {
        STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            assert!(state.live_heaps > 0);
            state.live_heaps -= 1;
        });
    }
}

struct Ga10xGsp {
    pci: *mut c_void,
    release: Release,
}

impl Ga10xGsp {
    fn new(release: Release) -> Self {
        Self { pci: 7usize as *mut c_void, release }
    }

    fn error(&self, _what: &[u8], _a: u64, _b: u64, _c: u64, _d: u64) {}

    fn observe_staged(&self, role: u32, handle: *mut c_void) {
        STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            assert_eq!(role, 0);
            assert!(state.live_handles.contains(&(handle as usize)));
            assert!(state.copy_result.is_ok());
            assert!(matches!(state.events.last(), Some(Event::Copy(..))));
            state.observations.push(handle as usize);
        });
    }

    fn gsprm_copy(&mut self, file: &[u8]) -> Result<(), i32> {
        STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            assert_eq!(state.live_handles.len(), 1, "copy must run before releasing selected firmware");
            state.events.push(Event::Copy(self.release, file.to_vec()));
            state.copy_result
        })
    }

    @LOAD_METHOD@
}

fn reset(auto: bool, replies: Vec<Reply>) {
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        assert!(state.live_handles.is_empty() && !state.version_locked);
        *state = State { auto, replies: replies.into(), ..State::default() };
    });
}

fn events() -> Vec<Event> {
    STATE.with(|cell| {
        let state = cell.borrow();
        assert!(state.live_handles.is_empty(), "firmware handle leak");
        assert!(!state.version_locked, "version lock leaked");
        assert_eq!(state.live_heaps, 0, "staging allocation leaked");
        state.events.clone()
    })
}

fn request_paths() -> Vec<String> {
    events().into_iter().filter_map(|event| {
        if let Event::Request(path) = event { Some(path) } else { None }
    }).collect()
}

const P178: &str = "nvidia/580.178.04/gsp_tu10x.bin";
const P196: &str = "nvidia/580.196.07/gsp_tu10x.bin";

mod attach {
    use super::{c_void, DmaError, Heap, EINVAL, GSP_PAGE};

    const EACCES: i32 = -13;
    const EBUSY: i32 = -16;
    const ENOMEM: i32 = -12;

    #[derive(Default)]
    struct Device {
        wpr2_hi: u32,
        dma_opens: u32,
        bus_master: Vec<bool>,
        bus_master_status: i32,
        flush_addr: u64,
        flush_error: i32,
        flush_writes: Vec<(u32, u32)>,
    }
    struct Regs(*mut c_void);
    impl Regs {
        fn rd(&self, reg: u32) -> u32 {
            match reg {
                0x1f_a824 => 0,
                0x1f_a828 => unsafe { (*self.0.cast::<Device>()).wpr2_hi },
                _ => panic!("unexpected register {reg:#x}"),
            }
        }
    }
    unsafe fn nv_rs_pci_bus_master(pci: *mut c_void, enable: bool) -> i32 {
        let dev = unsafe { &mut *pci.cast::<Device>() };
        dev.bus_master.push(enable);
        dev.bus_master_status
    }
    unsafe fn nv_rs_pci_bus_master_disable_for_gen(pci: *mut c_void, _: u64) -> i32 {
        unsafe { nv_rs_pci_bus_master(pci, false) }
    }
    @PCI_STATUS@
    struct BootBusMaster(bool);
    @BOOT_BUS_MASTER_IMPL@
    unsafe fn nv_rs_pci_widen_dma(_: *mut c_void, _: u32) -> i32 { 0 }
    struct LinuxDma(*mut Device);
    impl LinuxDma {
        unsafe fn from_owned_pci(pci: *mut c_void, _: u32) -> Result<Self, DmaError> {
            let dev = pci.cast::<Device>();
            unsafe { (*dev).dma_opens += 1 };
            Ok(Self(dev))
        }
    }
    fn note(_: *mut c_void, _: &[u8], _: u64, _: u64, _: u64, _: u64) {}
    use note as error;
    struct FlushPage(u64);
    impl FlushPage {
        fn alloc_into(&mut self, dma: &mut LinuxDma, _: u64) -> Result<(), i32> {
            let dev = unsafe { &*dma.0 };
            if dev.flush_error != 0 { return Err(dev.flush_error); }
            self.0 = if dev.flush_addr == 0 { 0x34_5678_9000 } else { dev.flush_addr };
            Ok(())
        }
        fn addr(&self) -> u64 { self.0 }
        fn free(&mut self, _: &mut LinuxDma) { self.0 = 0; }
    }
    pub(crate) struct Ga10xGsp {
        pci: *mut c_void, regs: Regs, dma: LinuxDma, dma_open: bool, bus_master: BootBusMaster,
        sysmem_flush: FlushPage, sysmem_flush_programmed: bool, suspend_gen: u64,
    }
    impl Ga10xGsp {
        fn begin_provenance(&mut self) {}
        @NEW_INTO@
        @READ_REG@
        @SETUP_SYSMEM_FLUSH@
        fn wr(&self, reg: u32, value: u32) {
            let dev = unsafe { &mut *self.pci.cast::<Device>() };
            assert_eq!(dev.bus_master.last(), Some(&true));
            dev.flush_writes.push((reg, value));
        }
        fn note(&self, _: &[u8], _: u64, _: u64, _: u64, _: u64) {}
        fn error(&self, _: &[u8], _: u64, _: u64, _: u64, _: u64) {}
        fn init(&mut self) -> Result<(), i32> { Ok(()) }
        fn boot(&mut self) -> Result<(), i32> { self.setup_sysmem_flush() }
        fn fini(&mut self) -> FiniStatus { FiniStatus { dma_closed: true } }
        fn abandon_dma_pci(&mut self) -> bool { panic!("unexpected DMA quarantine") }
    }
    struct FiniStatus { dma_closed: bool }
    @ALLOC_STATE@
    @BOOT_FAILURE@
    @BOOT_ENTRY@

    #[test]
    fn inherited_wpr2_refuses_attach_before_shared_dma() {
        let mut dev = Device { wpr2_hi: 0x10, ..Device::default() };
        let failure = boot(alloc_state().unwrap(), (&raw mut dev).cast(), 0).err().unwrap();
        assert_eq!(dev.dma_opens, 0);
        assert!(dev.bus_master.is_empty());
        assert!(dev.flush_writes.is_empty());
        assert_eq!(failure.error, EBUSY);
        assert!(!failure.dma_leaked && failure.retained.is_none());

        dev.wpr2_hi = 0xf;
        assert!(boot(alloc_state().unwrap(), (&raw mut dev).cast(), 0).is_ok());
        assert_eq!(dev.dma_opens, 1);
        assert_eq!(dev.bus_master, [true]);
        assert_eq!(dev.flush_writes, [(0x10_0c10, 0x3456_7890)]);
    }

    #[test]
    fn refuses_flush_programming_when_bus_master_enable_is_revoked() {
        let mut dev = Device { bus_master_status: EACCES, ..Device::default() };
        let failure = boot(alloc_state().unwrap(), (&raw mut dev).cast(), 0).err().unwrap();
        assert_eq!(failure.error, EACCES);
        assert_eq!(dev.bus_master, [true]);
        assert!(dev.flush_writes.is_empty());
    }

    #[test]
    fn turing_validates_the_flush_page_before_enabling_bus_master() {
        for (addr, alloc_error, enable_error, result, enabled) in [
            (0x1234_5678_9000, ENOMEM, 0, Err(ENOMEM), false),
            (0x1234_5678_9000, 0, 0, Err(EINVAL), false),
            (0x34_5678_9000, 0, EACCES, Err(EACCES), true),
            (0x34_5678_9000, 0, 0, Ok(()), true),
        ] {
            let mut dev = Device {
                flush_addr: addr, flush_error: alloc_error, bus_master_status: enable_error,
                ..Device::default()
            };
            let mut h = alloc_state().unwrap();
            let g = h.get();
            g.pci = (&raw mut dev).cast();
            g.dma = unsafe { LinuxDma::from_owned_pci(g.pci, 32).ok().unwrap() };
            assert_eq!(g.setup_sysmem_flush(), result);
            assert_eq!(dev.bus_master.as_slice(), if enabled { &[true][..] } else { &[] });
            assert_eq!(g.sysmem_flush_programmed, result.is_ok());
            if result.is_ok() {
                assert_eq!(dev.flush_writes, [(0x10_0c10, 0x3456_7890)]);
            } else {
                assert!(dev.flush_writes.is_empty());
            }
            if enable_error != 0 {
                assert_eq!(g.sysmem_flush.addr(), 0);
            }
        }
    }
}

#[test]
fn primary_success_uses_one_request() {
    for (release, path) in [(Release::V580_178_04, P178), (Release::V580_196_07, P196)] {
        for auto in [false, true] {
            reset(auto, vec![found(1)]);
            let mut gpu = Ga10xGsp::new(release);
            assert_eq!(gpu.gsprm_load(), Ok(()));
            assert_eq!(events(), vec![Event::Request(path.into()), Event::Copy(release, b"selected-firmware".to_vec()), Event::Release(1)]);
            STATE.with(|cell| assert_eq!(cell.borrow().observations, [1]));
            assert_eq!(gpu.release, release);
        }
    }
}

#[test]
fn auto_missing_firmware_selects_the_other_r580_release() {
    for (first, other, first_path, other_path) in [
        (Release::V580_178_04, Release::V580_196_07, P178, P196),
        (Release::V580_196_07, Release::V580_178_04, P196, P178),
    ] {
        reset(true, vec![failed(-2, 1), found(2)]);
        let mut gpu = Ga10xGsp::new(first);
        assert_eq!(gpu.gsprm_load(), Ok(()));
        assert_eq!(gpu.release, other);
        STATE.with(|cell| assert_eq!(cell.borrow().observations, [2]));
        assert_eq!(events(), vec![
            Event::Request(first_path.into()), Event::Release(1),
            Event::Request(other_path.into()),
            Event::Copy(other, b"selected-firmware".to_vec()), Event::Release(2),
        ]);
    }
}

#[test]
fn explicitly_requested_release_never_falls_back() {
    for (release, path) in [(Release::V580_178_04, P178), (Release::V580_196_07, P196)] {
        reset(false, vec![failed(-2, 1), found(2)]);
        let mut gpu = Ga10xGsp::new(release);
        assert_eq!(gpu.gsprm_load(), Err(-2));
        assert_eq!(events(), vec![Event::Request(path.into()), Event::Release(1)]);
        assert_eq!(gpu.release, release);
    }
}

#[test]
fn only_enoent_permits_auto_fallback() {
    for release in [Release::V580_178_04, Release::V580_196_07] {
        for error in [-13, -5, -12, -110, -22] {
            reset(true, vec![failed(error, 1), found(2)]);
            let mut gpu = Ga10xGsp::new(release);
            assert_eq!(gpu.gsprm_load(), Err(error));
            assert_eq!(request_paths().len(), 1);
            assert_eq!(events().last(), Some(&Event::Release(1)));
            assert_eq!(gpu.release, release);
        }
    }
}

#[test]
fn second_request_error_is_preserved_and_both_handles_are_released() {
    for error in [-2, -13, -5, -12] {
        reset(true, vec![failed(-2, 1), failed(error, 2)]);
        let mut gpu = Ga10xGsp::new(Release::V580_178_04);
        assert_eq!(gpu.gsprm_load(), Err(error));
        assert_eq!(events(), vec![Event::Request(P178.into()), Event::Release(1), Event::Request(P196.into()), Event::Release(2)]);
        assert_eq!(gpu.release, Release::V580_178_04);
    }
}

#[test]
fn missing_data_or_handle_is_eio_without_fallback() {
    for reply in [
        Reply { rc: 0, data: None, handle: 1 },
        Reply { rc: 0, data: Some(b"payload"), handle: 0 },
        Reply { rc: 0, data: None, handle: 0 },
    ] {
        reset(true, vec![reply, found(2)]);
        let mut gpu = Ga10xGsp::new(Release::V580_196_07);
        assert_eq!(gpu.gsprm_load(), Err(-5));
        assert_eq!(request_paths(), vec![P196]);
        assert!(events().iter().all(|event| !matches!(event, Event::Copy(..))));
    }
}

#[test]
fn invalid_second_success_returns_eio_instead_of_first_enoent() {
    reset(true, vec![failed(-2, 0), Reply { rc: 0, data: None, handle: 2 }]);
    let mut gpu = Ga10xGsp::new(Release::V580_178_04);
    assert_eq!(gpu.gsprm_load(), Err(-5));
    assert_eq!(events(), vec![Event::Request(P178.into()), Event::Request(P196.into()), Event::Release(2)]);
}

#[test]
fn copy_errors_do_not_trigger_a_new_firmware_request() {
    for fallback in [false, true] {
        reset(true, if fallback { vec![failed(-2, 0), found(2)] } else { vec![found(1)] });
        STATE.with(|cell| cell.borrow_mut().copy_result = Err(-22));
        let mut gpu = Ga10xGsp::new(Release::V580_178_04);
        assert_eq!(gpu.gsprm_load(), Err(-22));
        STATE.with(|cell| assert!(cell.borrow().observations.is_empty()));
        assert_eq!(request_paths().len(), if fallback { 2 } else { 1 });
        assert_eq!(events().last(), Some(&Event::Release(if fallback { 2 } else { 1 })));
    }
}
'''


def make_harness(source: str, image: str, core: str, pci: str, le: str, firmware: str) -> str:
    alias = re.search(
        r"^pub\(crate\) use nv_rs_core::gpu::gsp_image::FirmwareRequestError as RequestError;",
        firmware, re.MULTILINE)
    if alias is None:
        raise ValueError("missing shared production RequestError alias")
    replacements = {
        "@ALLOC_STATE@": extract_item(source, r"^pub\(crate\) fn alloc_state\("),
        "@BOOT_FAILURE@": extract_item(source, r"^pub\(crate\) struct BootFailure\b"),
        "@BOOT_ENTRY@": extract_item(source, r"^pub\(crate\) fn boot\("),
        "@PCI_STATUS@": extract_item(pci, r"^fn status\("),
        "@BOOT_BUS_MASTER_IMPL@": extract_item(pci, r"^impl BootBusMaster\b"),
        "@NEW_INTO@": extract_item(source, r"^[ \t]*fn new_into\("),
        "@READ_REG@": extract_item(source, r"^[ \t]*fn rd\(&self, a:"),
        "@SETUP_SYSMEM_FLUSH@": extract_item(source, r"^[ \t]*fn setup_sysmem_flush\("),
        "@RELEASE_ENUM@": extract_item(image, r"^pub enum GspFwRelease\b"),
        "@PATH_FUNCTION@": extract_item(image, r"^pub const fn firmware_filename_cstr_for_release\("),
        "@LOAD_METHOD@": extract_item(source, r"^[ \t]*fn gsprm_load\("),
        "@FW_ERROR@": extract_item(core, r"^pub enum Error\b"),
        "@FW_ERRNO@": extract_item(source, r"^fn fw_errno\("),
        "@LE_GET@": extract_item(le, r"^pub\(crate\) mod get\b"),
        "@REQUESTED@": extract_item(firmware, r"^pub\(crate\) struct Requested\b"),
        "@REQUEST_ALIAS@": alias.group().replace("use nv_rs_core::", "use crate::nv_rs_core::", 1),
        "@REQUEST_ERROR@": extract_item(image, r"^pub enum FirmwareRequestError\b"),
        "@REQUEST_ERROR_IMPL@": extract_item(image, r"^impl FirmwareRequestError\b"),
        "@PROBE_ERROR@": extract_item(image, r"^pub enum FirmwareProbeError\b"),
        "@PROBE_POLICY@": extract_item(image, r"^pub enum FirmwareRetryPolicy\b"),
        "@PROBE_FUNCTION@": extract_item(image, r"^pub fn probe_firmware\b"),
        "@REQUEST_CSTR@": extract_item(firmware, r"^pub\(crate\) unsafe fn request_cstr\("),
    }
    harness = FIXTURE
    for marker, content in replacements.items():
        harness = harness.replace(marker, content)
    return harness


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="src/nvidia/kernel/ga10x_gsp.rs")
    parser.add_argument("image", type=Path, help="src/nvidia/src/gpu/gsp_image.rs")
    parser.add_argument("--core", type=Path, help="src/nvidia/src/gpu/ga10x_gsp.rs (defaults beside image)")
    parser.add_argument("--rustc", default="rustc")
    parser.add_argument("--emit-only", type=Path)
    args = parser.parse_args()
    try:
        core = args.core or args.image.with_name("ga10x_gsp.rs")
        harness = make_harness(
            args.source.read_text(), args.image.read_text(), core.read_text(),
            args.source.with_name("pci.rs").read_text(),
            core.parent.parent.joinpath("le.rs").read_text(),
            args.source.with_name("firmware_pack.rs").read_text(),
        )
        if args.emit_only:
            args.emit_only.write_text(harness)
            print(f"Generated {args.emit_only}; Rust tests were not run.")
            return 0
        with tempfile.TemporaryDirectory(prefix="ga10x-firmware-request-") as directory:
            source = Path(directory) / "firmware_request.rs"
            binary = Path(directory) / "firmware-request-tests"
            source.write_text(harness)
            compiled = subprocess.run([args.rustc, "--edition=2021", "--test", "-Dwarnings", str(source), "-o", str(binary)], timeout=60, check=False)
            if compiled.returncode:
                return compiled.returncode
            return subprocess.run([str(binary), "--test-threads=1"], timeout=10, check=False).returncode
    except (OSError, ValueError, UnicodeError, subprocess.TimeoutExpired) as error:
        print(f"production Rust firmware-request tests could not run: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
