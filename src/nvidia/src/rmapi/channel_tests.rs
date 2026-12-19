//! Tests of the node's memory side, the events and the handles of GSP-RM's channel objects
//! (`rmapi::channel`, `rmapi::event`, `rmapi::memory`) on a TU102.
//!
//! [`RecordingEngine`] is the hardware side for every test: it writes the default-space maps
//! down in order and can fail the scrub.
use super::channel::{self, Engine, PageDir};
use super::client::UserWrites;
use super::escape;
use super::event;
use super::gpu::GpuFacts;
use super::memory::{self, Backing, MappingContext, OsMemory, OsToken, VideoRegion};
use super::node::{Call, ControlNode, Step};
use super::server::Caller;
use super::status;
use super::system::Gpu;
use super::vaspace;
use nv_rs_abi::{CardInfo, NvStatus, PciInfo};
extern crate std;
use std::{boxed::Box, collections::BTreeMap, format, string::String, vec, vec::Vec};

type Node = ControlNode<8, 256>;

const GPU: u32 = 0xb300;
/// The hardware side for tests: a log of the system-memory maps, and a failing scrub.
#[derive(Default)]
pub(super) struct RecordingEngine {
    pub log: Vec<String>,
    /// The call with this name fails with the status.
    pub fail: Option<(&'static str, NvStatus)>,
}

impl RecordingEngine {
    fn result(&self, name: &str) -> NvStatus {
        match self.fail {
            Some((failing, status)) if failing == name => status,
            _ => status::OK,
        }
    }
    pub fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

impl Engine for RecordingEngine {
    fn map_space_sysmem_with_flags(
        &mut self,
        _: u32,
        pdb_phys: u64,
        _: u64,
        pages: OsToken,
        start: u64,
        count: u64,
        _: u8,
        read_only: bool,
        _: bool,
        _: bool,
    ) -> NvStatus {
        self.log.push(format!(
            "map-sysmem {pdb_phys:x} {pages:x} {start:x} {count:x} ro={}",
            u8::from(read_only)
        ));
        status::OK
    }
    fn scrub_video_memory(&mut self, _: u32, _: u64, _: u64) -> NvStatus {
        self.result("scrub")
    }
}

/// The operating-system side for tests: page allocations are numbered, and what the
/// channel code stores through a kernel mapping is kept.
#[derive(Default)]
pub(super) struct TestOs {
    tokens: u64,
    pub stored: BTreeMap<(OsToken, u64), Vec<u8>>,
    pub busy_write: bool,
    /// Where the doorbell page is in BAR1; `None`: only in BAR0.
    pub bar1_doorbell: Option<u64>,
    pub freed: Vec<OsToken>,
    /// `lock_user_pages` and `register_user_pages` succeed (class 0x71 objects).
    pub user_pages: bool,
    /// `(BAR1 offset, length)` of each user video map.
    pub video_maps: Vec<(u64, u64)>,
    /// Owner token of the GPU file a user video map records itself on (0: none).
    pub file_owner: u64,
    /// The caller's PID namespace view of global PIDs; empty: the init namespace.
    pub ns_pids: BTreeMap<u32, u32>,
}

impl OsMemory for TestOs {
    fn alloc_pages(
        &mut self,
        _: u32,
        _: u64,
        _: u64,
        _: bool,
        _: u32,
        _: i32,
    ) -> Result<OsToken, NvStatus> {
        self.tokens += 1;
        Ok(self.tokens)
    }
    fn free_pages(&mut self, _: u32, pages: OsToken, _: u64, _: bool, _: u32) {
        self.freed.push(pages);
    }
    fn kernel_map(&mut self, _: u32, _: OsToken, _: u64) -> Result<(), NvStatus> {
        Ok(())
    }
    fn kernel_unmap(&mut self, _: u32, _: OsToken) {}
    fn user_map(&mut self, _: OsToken, _: u64, _: u32, _: u64, _: u32) -> Result<u64, NvStatus> {
        Ok(0x7000_0000)
    }
    fn user_unmap(&mut self, _: OsToken, _: u64) {}
    fn match_offset(&mut self, _: OsToken, _: u64) -> Option<u64> {
        Some(0)
    }
    fn add_context(&mut self, _: &MappingContext) -> NvStatus {
        status::OK
    }
    fn lock_user_pages(&mut self, _: u64, _: u64, _: bool) -> Result<OsToken, NvStatus> {
        if !self.user_pages {
            return Err(status::NOT_SUPPORTED);
        }
        self.tokens += 1;
        Ok(self.tokens)
    }
    fn unlock_user_pages(&mut self, _: OsToken, _: u64, _: bool) {}
    fn lookup_user_io(&mut self, _: u64, _: u64) -> NvStatus {
        status::NOT_SUPPORTED
    }
    fn register_user_pages(
        &mut self,
        _: u32,
        lock: OsToken,
        _: u64,
        _: bool,
    ) -> Result<OsToken, NvStatus> {
        if !self.user_pages {
            return Err(status::NOT_SUPPORTED);
        }
        Ok(lock)
    }
    fn unregister_user_pages(&mut self, _: u32, _: OsToken, _: u64) {}
    fn reserve_page_tables(&mut self, _: u32, _: u64, _: u64) -> NvStatus {
        status::OK
    }
    fn flush_gpu_cache(&mut self, _: u32) {}
    fn map_video(&mut self, _: u32, offset: u64, length: u64, _: i32) -> Result<u64, NvStatus> {
        self.video_maps.push((offset, length));
        Ok(0xd000_0000 + offset)
    }
    fn map_video_with_cookie(
        &mut self,
        gpu: u32,
        offset: u64,
        length: u64,
        _: bool,
        descriptor: i32,
    ) -> Result<(u64, u64, u64), NvStatus> {
        let address = self.map_video(gpu, offset, length, descriptor)?;
        Ok((address, 0, self.file_owner))
    }
    fn map_video_scatter_with_cookie(
        &mut self,
        _: u32,
        extents: &[memory::Extent],
        _: bool,
        _: i32,
    ) -> Result<(u64, u64, u64), NvStatus> {
        for ext in extents {
            self.video_maps.push((ext.base, ext.last - ext.base + 1));
        }
        Ok((0xd000_0000 + extents[0].base, 0, self.file_owner))
    }

    fn unmap_video(&mut self, _: u32, _: u64) {}
    fn caller_ns_pid(&self, pid: u32) -> u32 {
        if self.ns_pids.is_empty() {
            pid
        } else {
            self.ns_pids.get(&pid).copied().unwrap_or(0)
        }
    }
    /// Descriptor 7 is the test's second `/dev/nvidiactl` file, owner `0x3000`.
    fn ctl_fd_owner(&self, fd: i32) -> Option<u64> {
        (fd == 7).then_some(0x3000)
    }
    fn map_register(
        &mut self,
        _: u32,
        offset: u64,
        _length: u64,
        _write_only: bool,
        _descriptor: i32,
    ) -> Result<u64, NvStatus> {
        Ok(0xec00_0000 + offset)
    }
    fn map_doorbell(
        &mut self,
        _: u32,
        offset: u64,
        _length: u64,
        _descriptor: i32,
    ) -> Result<u64, NvStatus> {
        self.bar1_doorbell
            .map(|base| base + offset)
            .ok_or(status::NOT_SUPPORTED)
    }
    fn kernel_write(&mut self, _: u32, pages: OsToken, offset: u64, bytes: &[u8]) -> NvStatus {
        if self.busy_write {
            return status::BUSY_RETRY;
        }
        self.stored.insert((pages, offset), bytes.to_vec());
        status::OK
    }
    fn page_dma(&mut self, _: u32, pages: OsToken, page_index: u64) -> Result<u64, NvStatus> {
        0x8000_0000u64
            .checked_add(
                pages
                    .checked_mul(0x0100_0000)
                    .ok_or(status::INVALID_ADDRESS)?,
            )
            .and_then(|base| base.checked_add(page_index.checked_mul(0x1000)?))
            .ok_or(status::INVALID_ADDRESS)
    }
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn put(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|index| u8::from_str_radix(&text[2 * index..2 * index + 2], 16).unwrap())
        .collect()
}

const DEVICE: u32 = 0x5c00_0001;
const SUBDEVICE: u32 = 0x5c00_0002;
const SPACE: u32 = 0x5c00_0003;
const USERD: u32 = 0x5c00_0004;
const NOTIFIER: u32 = 0x5c00_0005;
/// The page directory the tests register for the channel address space.
const DIRECTORY: PageDir = PageDir {
    address: 0x7_fdf6_4000,
    entries: 4,
    sysmem: false,
};

/// A node with one attached TU102 (Quadro RTX 8000) and one client that holds what libcuda holds before its
/// first channel group: device (VA mode 2), subdevice, the externally owned address space
/// with its directory registered, the 2 MiB GPFIFO/USERD block and one 4 KiB notifier.
struct World {
    node: Box<Node>,
    engine: RecordingEngine,
    os: TestOs,
    who: Caller,
    client: u32,
}

fn tu102() -> Gpu {
    let mut facts = GpuFacts::new(0x1620_00a1, 0x1e30_10de, 0x129e_10de, 0xa1);
    facts.video = Some(VideoRegion {
        base: 0,
        last: 0x7_eef5_ffff,
    });
    Gpu {
        card: CardInfo {
            valid: 0,
            pci_info: PciInfo {
                domain: 0,
                bus: 0xb3,
                slot: 0,
                function: 0,
                vendor_id: 0x10de,
                device_id: 0x1e30,
            },
            gpu_id: GPU,
            interrupt_line: 0xd3,
            reg_address: 0xa900_0000,
            reg_size: 0x100_0000,
            fb_address: 0x3870_0000_0000,
            fb_size: 0x8_0000_0000,
            minor_number: 0,
            dev_name: [0; 10],
        },
        extra: 0,
        excluded: false,
        attached: None,
        facts: Some(facts),
        opens: 0,
    }
}

impl World {
    fn bare() -> Self {
        let mut node = Box::new(Node::new());
        node.gpus.add(tu102()).unwrap();
        node.gpu_open(0).unwrap();
        let mut world = Self {
            node,
            engine: RecordingEngine::default(),
            os: TestOs::default(),
            who: Caller {
                owner: 0x1000,
                pid: 0,
                admin: false,
                gpu_access: 1,
                pinned: false,
            },
            client: 0,
        };
        world.client = world.root(0x1000);
        world
    }

    fn new() -> Self {
        let mut world = Self::bare();
        let client = world.client;
        world.populate(client);
        world
    }

    /// Device, subdevice, address space, USERD block and notifier under `client`.
    fn populate(&mut self, client: u32) {
        let mut device = [0u8; 56];
        put(&mut device, 4, client);
        device[48] = 2;
        assert_eq!(self.alloc_in(client, client, DEVICE, 0x80, &device).0, 0);
        assert_eq!(
            self.alloc_in(client, DEVICE, SUBDEVICE, 0x2080, &[0; 4]).0,
            0
        );
        // The workload's address space: externally owned, replayable faults.
        let space = hex("0000000048000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000");
        assert_eq!(
            self.alloc_in(client, DEVICE, SPACE, vaspace::CLASS_VASPACE, &space)
                .0,
            0
        );
        assert_eq!(
            self.node
                .classes
                .set_page_directory(client, SPACE, Some(DIRECTORY)),
            status::OK
        );
        // The workload's 2 MiB video memory request (capture record 724).
        let mut video = hex("6303d0c10000000001c101000000000000000000000000000000001800000000000000000000000000000000000000000000000000000000000000000000000000002000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000");
        put(&mut video, 0, client);
        assert_eq!(
            self.alloc_in(client, DEVICE, USERD, memory::CLASS_VIDEO, &video)
                .0,
            0
        );
        assert_eq!(self.notifier(client, NOTIFIER, 0x1000), 0);
    }

    /// A system memory object of `size` bytes as libcuda allocates its error notifiers
    /// (capture record 735).
    fn notifier(&mut self, client: u32, handle: u32, size: u64) -> u32 {
        let mut params = hex("3300005c0d00000001c000000000000000000000000000000000003a00000000000000000000000000000000000000000000000000000000000000000000000000100000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000");
        put(&mut params, 0, DEVICE);
        params[64..72].copy_from_slice(&size.to_le_bytes());
        self.alloc_in(client, DEVICE, handle, memory::CLASS_SYSTEM, &params)
            .0
    }

    fn call(
        &mut self,
        who: &Caller,
        escape: u32,
        control_node: bool,
        top: &[u8],
        params: &[u8],
        nested: &mut [u8],
    ) -> (i32, Vec<u8>, Vec<u8>) {
        let call = Call {
            caller: *who,
            escape,
            control_node,
        };
        let mut top = top.to_vec();
        let mut params = params.to_vec();
        let mut writes = UserWrites::default();
        let result = match self.node.prepare(&call, &mut top) {
            Step::Finish(result) => result,
            Step::Copy { len, .. } => {
                params.resize(params.len().max(len), 0);
                self.node.execute_test_ioctl(
                    &mut self.os,
                    &mut self.engine,
                    &call,
                    &mut top,
                    &mut params[..len],
                    nested,
                    &mut writes,
                )
            }
        };
        (result, top, params)
    }

    fn root(&mut self, owner: u64) -> u32 {
        let who = Caller { owner, ..self.who };
        let (result, top, _) = self.call(&who, escape::RM_ALLOC, true, &[0u8; 0x30], &[], &mut []);
        assert_eq!((result, word(&top, 40)), (0, 0));
        word(&top, 8)
    }

    /// An allocation under `client` by the file that owns it; returns the status and the
    /// parameter block afterwards.
    fn alloc_in(
        &mut self,
        client: u32,
        parent: u32,
        handle: u32,
        class: u32,
        params: &[u8],
    ) -> (u32, Vec<u8>) {
        let owner = self.node.server.client_owner(client).unwrap();
        let who = Caller { owner, ..self.who };
        let mut top = [0u8; 0x30];
        put(&mut top, 0, client);
        put(&mut top, 4, parent);
        put(&mut top, 8, handle);
        put(&mut top, 12, class);
        if !params.is_empty() {
            top[16..24].copy_from_slice(&0x1000u64.to_le_bytes());
        }
        let (result, top, params) = self.call(&who, escape::RM_ALLOC, true, &top, params, &mut []);
        assert_eq!(result, 0);
        (word(&top, 40), params)
    }
    fn alloc(&mut self, parent: u32, handle: u32, class: u32, params: &[u8]) -> (u32, Vec<u8>) {
        self.alloc_in(self.client, parent, handle, class, params)
    }

    fn control_nested(
        &mut self,
        object: u32,
        cmd: u32,
        params: &[u8],
        nested: &mut [u8],
    ) -> (u32, Vec<u8>) {
        let mut top = [0u8; 0x20];
        put(&mut top, 0, self.client);
        put(&mut top, 4, object);
        put(&mut top, 8, cmd);
        top[16..24].copy_from_slice(&0x1000u64.to_le_bytes());
        put(&mut top, 24, params.len() as u32);
        let who = self.who;
        let (result, top, params) = self.call(&who, escape::RM_CONTROL, true, &top, params, nested);
        assert_eq!(result, 0);
        (word(&top, 28), params)
    }
    fn control(&mut self, object: u32, cmd: u32, params: &[u8]) -> (u32, Vec<u8>) {
        self.control_nested(object, cmd, params, &mut [])
    }

    fn free(&mut self, object: u32) -> u32 {
        let mut top = [0u8; 0x10];
        put(&mut top, 0, self.client);
        put(&mut top, 8, object);
        let who = self.who;
        let (result, top, _) = self.call(&who, escape::RM_FREE, true, &top, &[], &mut []);
        assert_eq!(result, 0);
        word(&top, 12)
    }
}

const TSG: u32 = 0x5c00_0010;
const CH0: u32 = 0x5c00_0020;

/// Stock `os_desc_mem.c:75-86`: NVOS02 USER_READ_ONLY makes the surface DEVICE_READ_ONLY;
/// `mapping.c:177` refuses any NVOS46 ACCESS other than READ_ONLY on it. A read-only pin of a
/// page-cache page must never get a writable GPU PTE.
#[test]
fn read_only_user_pages_never_get_a_writable_dma_map() {
    const RO_PAGES: u32 = 0x5c00_0071;
    const RW_PAGES: u32 = 0x5c00_0072;
    let mut world = World::new();
    world.os.user_pages = true;
    let os_desc = |world: &mut World, handle: u32, flags: u32| {
        let mut top = [0u8; 0x38];
        put(&mut top, 0, world.client);
        put(&mut top, 4, DEVICE);
        put(&mut top, 8, handle);
        put(&mut top, 12, memory::CLASS_OS_DESCRIPTOR);
        // NVOS02: SYSMEM, NONCONTIGUOUS, CACHED, MAPPING_NO_MAP (30 = 1).
        put(&mut top, 16, 0x4000_1010 | flags);
        top[0x18..0x20].copy_from_slice(&0x7f00_0000u64.to_le_bytes());
        top[0x20..0x28].copy_from_slice(&0x1fffu64.to_le_bytes());
        let who = world.who;
        let (result, top, _) = world.call(&who, escape::RM_ALLOC_MEMORY, false, &top, &[], &mut []);
        assert_eq!(result, 0);
        word(&top, 0x28)
    };
    assert_eq!(os_desc(&mut world, RO_PAGES, 0x20_0000), 0); // USER_READ_ONLY
    assert_eq!(os_desc(&mut world, RW_PAGES, 0), 0);
    assert!(matches!(
        world
            .node
            .classes
            .memory
            .find(world.client, RO_PAGES)
            .map(|m| m.backing),
        Some(Backing::UserPages {
            writable: false,
            ..
        })
    ));
    let map = |world: &mut World, handle: u32, flags: u32| {
        let mut top = [0u8; 0x40];
        put(&mut top, 0, world.client);
        put(&mut top, 4, DEVICE);
        put(&mut top, 8, SPACE);
        put(&mut top, 12, handle);
        top[0x18..0x20].copy_from_slice(&0x1000u64.to_le_bytes());
        put(&mut top, 0x20, flags);
        let who = world.who;
        let (result, top, _) = world.call(&who, 0x57, true, &top, &[], &mut []);
        assert_eq!(result, 0);
        word(&top, 0x38)
    };
    world.engine.take();
    // NVOS46_FLAGS_ACCESS (1:0): 0 READ_WRITE, 2 WRITE_ONLY are refused, nothing is mapped.
    assert_eq!(map(&mut world, RO_PAGES, 0), status::INVALID_ARGUMENT.0);
    assert_eq!(map(&mut world, RO_PAGES, 2), status::INVALID_ARGUMENT.0);
    assert!(world.engine.take().is_empty());
    // READ_ONLY is accepted, and the PTEs are read-only.
    assert_eq!(map(&mut world, RO_PAGES, 1), 0);
    let log = world.engine.take();
    assert_eq!(log.len(), 1);
    assert!(log[0].starts_with("map-sysmem ") && log[0].ends_with(" ro=1"));
    // A writable descriptor still maps read-write.
    assert_eq!(map(&mut world, RW_PAGES, 0), 0);
    let log = world.engine.take();
    assert_eq!(log.len(), 1);
    assert!(log[0].ends_with(" ro=0"));
}

/// The shared decision: only DEVICE_READ_ONLY backing refuses; ACCESS READ_ONLY gives
/// read-only PTEs on any backing.
#[test]
fn dma_map_read_only_decision() {
    let ro = Backing::UserPages {
        lock: 1,
        pages: 1,
        writable: false,
    };
    let rw = Backing::UserPages {
        lock: 1,
        pages: 1,
        writable: true,
    };
    for flags in [0u32, 2, 3, 0x8_0000] {
        assert_eq!(
            memory::dma_map_read_only(&ro, flags),
            Err(status::INVALID_ARGUMENT)
        );
        assert_eq!(memory::dma_map_read_only(&rw, flags), Ok(false));
    }
    assert_eq!(memory::dma_map_read_only(&ro, 0x8_0001), Ok(true));
    assert_eq!(memory::dma_map_read_only(&rw, 1), Ok(true));
}

/// The body of `fn name(` in `src` (text up to the first line that is a lone `}`).
fn fn_body<'a>(src: &'a str, name: &str) -> &'a str {
    let start = src.find(&format!("fn {name}(")).expect(name);
    let len = src[start..].find("\n}\n").expect(name);
    &src[start..start + len]
}

#[test]
fn ga10x_dma_map_requires_local_video_and_uses_target_gpu_for_system_pages() {
    let route = include_str!("../../kernel/gsp_route.rs");
    // upstream #838 split the map into `prepare_ga10x_dma_map` (checks) and `map_dma_ga10x`
    // (PTE writes); both callers get `g` from `ga10x::get(map_gpu)`, so `g.gpu_id` is the target.
    let prepare = fn_body(route, "prepare_ga10x_dma_map");
    let guard = prepare.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(guard.contains(concat!(
        "if !dma_gpu_ok || (matches!(mem.backing, nv_rs_core::rmapi::memory::Backing::Video { .. }) ",
        "&& !nv_rs_core::rmapi::memory::usable_on_gpu(&mem, g.gpu_id)) ",
        "{ return Err((ST_INVALID_ARGUMENT, None)); }"
    )));
    assert_eq!(prepare.matches("usable_on_gpu(&mem,").count(), 1);
    let map = fn_body(route, "map_dma_ga10x");
    let (_, system) = map.split_once("Backing::System {").unwrap();
    let (system, user_pages) = system.split_once("Backing::UserPages {").unwrap();
    for arm in [system, user_pages] {
        assert!(arm.contains("nv_rs_rmapi_os_page_dma_batch(g.gpu_id,"));
    }
}

#[test]
fn modeset_video_uses_pre_turing_allocation_settings() {
    let node = include_str!("../../kernel/rmapi_node.rs");
    let alloc = fn_body(node, "modeset_vram_alloc");
    assert!(alloc.contains("gpu::grant_client_video("));
    assert!(alloc.contains("zero_granted_video("));
}

/// Text check of the kernel call sites (kernel/* has no host test runner): the GA10x DMA map
/// path, shared by `0x57` post and the `0x00fe` MAP op, uses the read-only decision and passes
/// it to the PTE writer; the PTE writer sets bit 6 for it.
#[test]
fn ga10x_dma_map_call_sites_use_the_read_only_decision() {
    let route = include_str!("../../kernel/gsp_route.rs");
    let prepare = fn_body(route, "prepare_ga10x_dma_map");
    assert!(prepare.contains("memory::dma_map_read_only(&mem.backing, flags)"));
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // The decision travels in `Ga10xDmaMap` from the checks to the PTE writes.
    assert!(flat(prepare).contains("space, access_ro, }))"));
    let map = fn_body(route, "map_dma_ga10x");
    let map_flat = flat(map);
    assert!(map_flat.contains("space, access_ro, .. } = *map;"));
    assert!(map_flat.contains(concat!(
        "let eff_ro = read_only || shared || access_ro || ",
        "node.classes.rusd.is_buffer(mem.gpu, pages);"
    )));
    assert!(map.contains("read_only || access_ro,"));
    for caller in ["exec_mm_map", "post_map_memory_dma"] {
        let body = fn_body(route, caller);
        assert!(body.contains("prepare_ga10x_dma_map(") && body.contains("map_dma_ga10x("));
    }
    assert!(fn_body(route, "exec_mm_op").contains("exec_mm_map("));
    let mem = include_str!("../../kernel/ga10x_mem.rs");
    assert!(fn_body(mem, "map4k_range_sysmem_flags_tracked").contains("flags |= 1 << 6;"));
}

/// NVOS32 FREE (3, FREE_HANDLE_PROVIDED) and HW_FREE (20) name the handle to free; stock
/// `_nvos32FunctionFree` / `_nvos32FunctionHwFree` free any handle with RmFree.
#[test]
fn vid_heap_free_handle_decode() {
    let mut top = [0u8; 0xb8];
    put(&mut top, 8, 3);
    put(&mut top, 0x2c, 0x1234);
    assert_eq!(super::node::vid_heap_free_handle(&top), None); // no FREE_HANDLE_PROVIDED
    put(&mut top, 0x30, 1);
    assert_eq!(super::node::vid_heap_free_handle(&top), Some(0x1234));
    put(&mut top, 8, 20);
    put(&mut top, 0x28, 0x5678);
    assert_eq!(super::node::vid_heap_free_handle(&top), Some(0x5678));
    for func in [0u32, 2, 5, 27] {
        put(&mut top, 8, func);
        assert_eq!(super::node::vid_heap_free_handle(&top), None);
    }
    assert_eq!(super::node::vid_heap_free_handle(&top[..0x20]), None);
}

#[test]
fn vid_heap_free_requires_the_whole_parameter_block() {
    let mut top = [0u8; 0xb8];
    put(&mut top, 8, 20);
    put(&mut top, 0x28, 0x5678);
    assert_eq!(super::node::vid_heap_free_handle(&top[..0xb7]), None);
    assert_eq!(super::node::vid_heap_free_handle(&top), Some(0x5678));
}

/// Text check of the GA10x route (kernel/* has no host test runner): NV_ESC_RM_VID_HEAP_CONTROL
/// FREE / HW_FREE run the same pre-free hooks (`free_memory_users`, sparse unmap) and post-free
/// cleanup (GSP-RM free, mirror drop) as NV_ESC_RM_FREE (0x29).
#[test]
fn ga10x_vid_heap_free_runs_the_route_free_hooks() {
    let route = include_str!("../../kernel/gsp_route.rs");
    let pre = fn_body(route, "pre");
    let post = fn_body(route, "post");
    let pre_free = fn_body(route, "pre_free");
    let rm_free_object = fn_body(route, "rm_free_object");
    assert!(pre_free.contains("free_memory_users("));
    assert!(pre_free.contains("pre_free_virtual_sparse("));
    assert!(rm_free_object.contains(".rm_free("));
    assert!(rm_free_object.contains("drop_subtree("));
    for body in [pre, post] {
        assert_eq!(body.matches("vid_heap_free_handle(top)").count(), 1);
    }
    assert!(pre.contains("pre_free(node, owner, client, rd(top, 4), object)"));
    assert_eq!(pre.matches("pre_free(node, owner,").count(), 2);
    // NVOS32 +0x04 is the device, not the parent: the 0x4a free takes it from the mirror.
    assert!(post.contains("if let Some(m) = find(root, object) {"));
    assert!(post.contains("rm_free_object(&mut node.gpu_nice, root, m.parent, object, true)"));
    assert_eq!(
        post.matches("rm_free_object(&mut node.gpu_nice, root,")
            .count(),
        2
    );
}

fn os_event(client: u32, fd: u32) -> [u8; 16] {
    let mut top = [0u8; 16];
    put(&mut top, 0, client);
    put(&mut top, 4, SUBDEVICE);
    put(&mut top, 8, fd);
    top
}
fn event_params(client: u32, index: u32, fd: u32) -> Vec<u8> {
    let mut params = vec![0u8; event::PARAMS];
    put(&mut params, 0, client);
    put(&mut params, 8, 0x79);
    put(&mut params, 12, index);
    put(&mut params, 16, fd);
    params
}

#[test]
fn os_event_escapes() {
    let mut world = World::new();
    let client = world.client;
    // The record remembers the file of the request (a device file here).
    let file = Caller {
        owner: 0x3000,
        ..world.who
    };
    let escape = |world: &mut World, number: u32, top: &[u8]| {
        let (result, top, _) = world.call(&file, number, false, top, &[], &mut []);
        (result, top)
    };
    let (result, top) = escape(
        &mut world,
        event::ESC_ALLOC_OS_EVENT,
        &os_event(client, 0x24),
    );
    assert_eq!((result, word(&top, 12)), (0, 0));
    // The same (client, descriptor) again.
    let (result, top) = escape(
        &mut world,
        event::ESC_ALLOC_OS_EVENT,
        &os_event(client, 0x24),
    );
    assert_eq!((result, word(&top, 12)), (0, 0x1a));
    // Another descriptor of the same file; a client handle nobody checks.
    assert_eq!(
        word(
            &escape(
                &mut world,
                event::ESC_ALLOC_OS_EVENT,
                &os_event(client, 0x25)
            )
            .1,
            12
        ),
        0
    );
    assert_eq!(
        word(
            &escape(
                &mut world,
                event::ESC_ALLOC_OS_EVENT,
                &os_event(0x1234, 0x24)
            )
            .1,
            12
        ),
        0
    );
    assert_eq!(world.node.classes.events.os_event_count(), 3);
    // A wrong size fails the ioctl and leaves the block alone.
    assert_eq!(
        escape(&mut world, event::ESC_ALLOC_OS_EVENT, &[0u8; 12]),
        (-22, vec![0u8; 12])
    );
    assert_eq!(
        escape(&mut world, event::ESC_FREE_OS_EVENT, &[0u8; 20]).0,
        -22
    );
    // Free: found once, then INVALID_EVENT.
    let (result, top) = escape(
        &mut world,
        event::ESC_FREE_OS_EVENT,
        &os_event(client, 0x24),
    );
    assert_eq!((result, word(&top, 12)), (0, 0));
    let (result, top) = escape(
        &mut world,
        event::ESC_FREE_OS_EVENT,
        &os_event(client, 0x24),
    );
    assert_eq!((result, word(&top, 12)), (0, 0x28));
    // Closing the file purges its records; freeing a client purges that client's.
    assert_eq!(world.node.classes.events.os_event_count(), 2);
    let control = world.who;
    world.call(
        &control,
        event::ESC_ALLOC_OS_EVENT,
        true,
        &os_event(client, 0x30),
        &[],
        &mut [],
    );
    world
        .node
        .close_full(&mut world.os, &mut world.engine, 0x3000);
    assert_eq!(world.node.classes.events.os_event_count(), 1);
    assert_eq!(world.free(client), 0);
    assert_eq!(world.node.classes.events.os_event_count(), 0);
}

#[test]
fn event_class_rules() {
    let mut world = World::new();
    let client = world.client;
    // The request arrives on a device file that registered the control file: the adapter
    // passes the control file as the owner, so the client check passes.
    let who = world.who;
    let event = |world: &mut World, parent: u32, handle: u32, class: u32, params: &[u8]| {
        let mut top = [0u8; 0x30];
        put(&mut top, 0, client);
        put(&mut top, 4, parent);
        put(&mut top, 8, handle);
        put(&mut top, 12, class);
        top[16..24].copy_from_slice(&0x1000u64.to_le_bytes());
        let (result, top, params) =
            world.call(&who, escape::RM_ALLOC, false, &top, params, &mut []);
        assert_eq!(result, 0);
        (word(&top, 40), word(&top, 12), params)
    };
    let graphics = 0x3800_000c;
    // No OS event record for the descriptor: hSrcResource is still written back.
    let (result, _, reply) = event(
        &mut world,
        SUBDEVICE,
        0x5c00_0070,
        0x79,
        &event_params(client, graphics, 0x24),
    );
    assert_eq!(
        (result, word(&reply, 4)),
        (status::OBJECT_NOT_FOUND.0, SUBDEVICE)
    );
    world.call(
        &who,
        event::ESC_ALLOC_OS_EVENT,
        false,
        &os_event(client, 0x24),
        &[],
        &mut [],
    );
    // The workload's subdevice event: NONSTALL, index 12 (graphics).
    let (result, class, reply) = event(
        &mut world,
        SUBDEVICE,
        0x5c00_0070,
        0x79,
        &event_params(client, graphics, 0x24),
    );
    assert_eq!((result, class, word(&reply, 4)), (0, 0x79, SUBDEVICE));
    // `data` comes back as an opaque non-zero cookie, not the descriptor.
    let cookie = u64::from_le_bytes(reply[16..24].try_into().unwrap());
    assert!(cookie != 0 && cookie != 0x24);
    assert_eq!(&reply[..4], &client.to_le_bytes());
    assert_eq!((word(&reply, 8), word(&reply, 12)), (0x79, graphics));
    let registered = world
        .node
        .classes
        .events
        .event(client, 0x5c00_0070)
        .unwrap();
    assert!(registered.nonstall && registered.source == SUBDEVICE);
    // The copy-engine indexes of the workload (25..30) and class 0x05 naming 0x79.
    for (n, index) in (25..=30).enumerate() {
        let (result, class, _) = event(
            &mut world,
            SUBDEVICE,
            0x5c00_0071 + n as u32,
            if n == 0 { 0x05 } else { 0x79 },
            &event_params(client, 0x3800_0000 | index, 0x24),
        );
        assert_eq!((result, class), (0, if n == 0 { 0x05 } else { 0x79 }));
    }
    // An index that names no engine.
    assert_eq!(
        event(
            &mut world,
            SUBDEVICE,
            0x5c00_0080,
            0x79,
            &event_params(client, 0x3800_0001, 0x24)
        )
        .0,
        status::NOT_SUPPORTED.0
    );
    // A source that implements no notifier interface.
    for source in [DEVICE, USERD, SPACE] {
        assert_eq!(
            event(
                &mut world,
                source,
                0x5c00_0091,
                0x79,
                &event_params(client, 0x3000_0001, 0x24)
            )
            .0,
            status::INVALID_OBJECT.0,
            "source {source:#x}"
        );
    }
    // A parent that does not exist; kernel callbacks; a class 0x05 that names no event
    // class.
    assert_eq!(
        event(
            &mut world,
            0x4321,
            0x5c00_0091,
            0x79,
            &event_params(client, graphics, 0x24)
        )
        .0,
        status::OBJECT_NOT_FOUND.0
    );
    assert_eq!(
        event(
            &mut world,
            SUBDEVICE,
            0x5c00_0091,
            0x78,
            &event_params(client, graphics, 0x24)
        )
        .0,
        status::ILLEGAL_ACTION.0
    );
    let mut wrong = event_params(client, graphics, 0x24);
    put(&mut wrong, 8, 0x80);
    assert_eq!(
        event(&mut world, SUBDEVICE, 0x5c00_0091, 0x05, &wrong).0,
        status::INVALID_CLASS.0
    );
    // hParentClient 0: the object is re-parented under the client itself.
    let (result, _, reply) = event(
        &mut world,
        SUBDEVICE,
        0x5c00_0092,
        0x79,
        &event_params(0, graphics, 0x24),
    );
    assert_eq!((result, word(&reply, 4)), (0, SUBDEVICE));
    assert_eq!(
        world
            .node
            .server
            .object(client, 0x5c00_0092)
            .unwrap()
            .parent,
        client
    );
    let count = world.node.classes.events.event_count();
    assert_eq!(count, 1 + 6 + 1);
    // Events go with their own free.
    assert_eq!(world.free(0x5c00_0070), 0);
    assert_eq!(world.node.classes.events.event_count(), count - 1);
    // Freeing the OS event record leaves registered events alone.
    world.call(
        &who,
        event::ESC_FREE_OS_EVENT,
        false,
        &os_event(client, 0x24),
        &[],
        &mut [],
    );
    assert_eq!(world.node.classes.events.event_count(), count - 1);
    assert_eq!(world.free(client), 0);
    assert_eq!(world.node.classes.events.event_count(), 0);
}

/// An OS event on an `NV01_CONTEXT_DMA` (0x0002): 580.178.04 `ContextDma` is an `INotifier`, so
/// the event registers against it and the registration goes with it (`CliDelObjectEvents`).
#[test]
fn event_on_a_context_dma_source() {
    const CTXDMA: u32 = 0x5c00_00c0;
    const EVENT: u32 = 0x5c00_00c1;
    let mut world = World::new();
    let client = world.client;
    let who = world.who;
    world.call(
        &who,
        event::ESC_ALLOC_OS_EVENT,
        false,
        &os_event(client, 0x24),
        &[],
        &mut [],
    );
    let mut top = [0u8; 0x30];
    put(&mut top, 0, client);
    put(&mut top, 4, CTXDMA);
    put(&mut top, 8, EVENT);
    put(&mut top, 12, 0x79);
    top[16..24].copy_from_slice(&0x1000u64.to_le_bytes());
    // hParentClient 0 puts the event object under the client: it outlives its source.
    for notifier_client in [client, 0] {
        assert_eq!(world.alloc(DEVICE, CTXDMA, 0x0002, &[0u8; 0x20]).0, 0);
        let params = event_params(notifier_client, 0, 0x24);
        // A failed object insert takes the registration back.
        world.node.classes.fail_entry_insert = true;
        let (_, out, _) = world.call(&who, escape::RM_ALLOC, false, &top, &params, &mut []);
        world.node.classes.fail_entry_insert = false;
        assert_eq!(word(&out, 40), status::INSUFFICIENT_RESOURCES.0);
        assert!(world.node.classes.events.event(client, EVENT).is_none());
        let (result, out, _) = world.call(&who, escape::RM_ALLOC, false, &top, &params, &mut []);
        assert_eq!((result, word(&out, 40)), (0, 0));
        let registered = world.node.classes.events.event(client, EVENT).unwrap();
        assert_eq!((registered.source, registered.notify_index), (CTXDMA, 0));
        assert_eq!(world.free(CTXDMA), 0);
        assert!(world.node.classes.events.event(client, EVENT).is_none());
        assert_eq!(
            world.node.server.object(client, EVENT).map(|o| o.parent),
            (notifier_client == 0).then_some(client)
        );
    }
    assert_eq!(world.free(EVENT), 0);
    assert_eq!(world.free(client), 0);
}

#[test]
fn nonstall_indexes() {
    for index in [12, 23, 25, 30, 32, 35, 146, 153, 166, 175, 180, 183] {
        assert!(event::nonstall_engine_exists(index), "{index}");
    }
    for index in [
        0, 1, 11, 33, 34, 36, 37, 41, 114, 134, 145, 154, 165, 176, 0xffff,
    ] {
        assert!(!event::nonstall_engine_exists(index), "{index}");
    }
}

#[test]
fn register_windows_usermode_and_subdevice_master() {
    let mut world = World::new();
    let client = world.client;
    let usermode = 0x5c00_0080;
    let master = 0x5c00_0081;
    // 0xc461 TURING_USERMODE_A and 0x90e6 GF100_SUBDEVICE_MASTER under subdevice.
    assert_eq!(
        world
            .alloc(SUBDEVICE, usermode, memory::CLASS_TURING_USERMODE, &[])
            .0,
        0
    );
    assert_eq!(
        world
            .alloc(SUBDEVICE, master, memory::CLASS_SUBDEVICE_MASTER, &[])
            .0,
        0
    );
    // 0xd01 reports ADDR_SPACE_REGMEM (3) for both.
    for handle in [usermode, master] {
        let mut params = [0u8; 12];
        put(&mut params, 0, handle);
        let (result, reply) = world.control(client, memory::CMD_ADDR_SPACE_TYPE, &params);
        assert_eq!((result, word(&reply, 8)), (0, memory::ADDR_SPACE_REGMEM));
    }
    // 0x90e60101 returns NV_PMC_INTR_0 (0x100), ECC mask (0x0200_3000), NVLINK mask (0x0040_0000).
    let (result, reply) = world.control(master, memory::CMD_MASTER_ERROR_INTR, &[0u8; 16]);
    assert_eq!(
        (
            result,
            word(&reply, 0),
            word(&reply, 4),
            word(&reply, 8),
            word(&reply, 12)
        ),
        (0, 0x100, 0x0200_3000, 0x0200_3000, 0x0040_0000)
    );
    // RM_MAP_MEMORY and RM_UNMAP_MEMORY for 0xc461 (BAR0+0xbb0000, 64 KiB) and 0x90e6 (BAR0+0, 4 KiB).
    for (handle, len, expected_addr) in [
        (usermode, 0x1_0000u64, 0xecbb_0000u64),
        (master, 0x1000u64, 0xec00_0000u64),
    ] {
        let mut map = [0u8; 0x38];
        put(&mut map, 0, client);
        put(&mut map, 4, SUBDEVICE);
        put(&mut map, 8, handle);
        map[24..32].copy_from_slice(&len.to_le_bytes());
        put(&mut map, 48, 5);
        let (rc, out, _) = world.call(
            &world.who.clone(),
            escape::RM_MAP_MEMORY,
            true,
            &map,
            &[],
            &mut [],
        );
        assert_eq!(rc, 0);
        assert_eq!(word(&out, 40), 0);
        assert_eq!(
            u64::from_le_bytes(out[32..40].try_into().unwrap()),
            expected_addr
        );
        assert_eq!((word(&out, 44) >> 23) & 7, 6);
        let mut unmap = [0u8; 0x20];
        put(&mut unmap, 0, client);
        put(&mut unmap, 4, SUBDEVICE);
        put(&mut unmap, 8, handle);
        unmap[16..24].copy_from_slice(&expected_addr.to_le_bytes());
        let (rc, out, _) = world.call(
            &world.who.clone(),
            escape::RM_UNMAP_MEMORY,
            true,
            &unmap,
            &[],
            &mut [],
        );
        assert_eq!((rc, word(&out, 24)), (0, 0));
    }
}

/// `NV_HOPPER_USERMODE_A_PARAMS.bBar1Mapping`: the doorbell is mapped from BAR1 where there is one, else from BAR0.
#[test]
fn usermode_doorbell_in_bar1() {
    for (bar1_mapping, bar1_doorbell, expected) in [
        (1u8, Some(0xd000_0000u64), 0xd000_0000u64),
        (0, Some(0xd000_0000), 0xecbb_0000),
        (1, None, 0xecbb_0000),
    ] {
        let mut world = World::new();
        world.os.bar1_doorbell = bar1_doorbell;
        let usermode = 0x5c00_0080;
        assert_eq!(
            world
                .alloc(SUBDEVICE, usermode, 0xc761, &[bar1_mapping, 0])
                .0,
            0
        );
        let mut map = [0u8; 0x38];
        put(&mut map, 0, world.client);
        put(&mut map, 4, SUBDEVICE);
        put(&mut map, 8, usermode);
        map[24..32].copy_from_slice(&0x1_0000u64.to_le_bytes());
        put(&mut map, 48, 5);
        let (rc, out, _) = world.call(
            &world.who.clone(),
            escape::RM_MAP_MEMORY,
            true,
            &map,
            &[],
            &mut [],
        );
        assert_eq!((rc, word(&out, 40)), (0, 0));
        assert_eq!(
            u64::from_le_bytes(out[32..40].try_into().unwrap()),
            expected
        );
        // a register mapping either way: uncached
        assert_eq!((word(&out, 44) >> 23) & 7, 6);
    }
}

// A freed group's method buffers go back to the engine, so an alloc/free loop
// cannot drain the internal VRAM arena.

// While a retired channel may still be on an in-flight runlist, its RAMFC still
// names the group's method buffers; they must not be reused.

// FECS can hold the instance of any member of the faulting TSG; RC must treat a
// sibling as the faulting context and another group's channel as not.

// Follow-up: nvidia-uvm keeps instance_ptr -> channel while it retains the channel
// (stock pins the instance memdesc: uvm_channel_retainer.c:75-83). The block of a
// retained channel must not go back to the pool on RM free, or the next channel gets
// that address and its faults route to the old va_space.

// Follow-up: after UVM releases the channel, RM free gives the block back.

// Follow-up: the deferred free of a retire_pending channel also keeps a retained block.

/// The modeset scanout fallback hands video memory to user space (DRM render-node
/// GEM mmap). Its grant goes through the same scrub as class 0x40; when the scrub fails
/// the grant is refused and nothing is recorded.
#[test]
fn kernel_video_grant_is_scrubbed_or_refused() {
    let mut world = World::new();
    let region = VideoRegion {
        base: 0,
        last: 0x7_eef5_ffff,
    };
    let block = || {
        let mut b = vec![0u8; memory::PARAMS];
        put(&mut b, 0, super::server::INTERNAL_CLIENT_MODESET_VRAM);
        put(&mut b, 8, memory::FLAG_ALIGNMENT_FORCE);
        put(&mut b, 24, (2 << 27) | (2 << 23));
        b[64..72].copy_from_slice(&0x20_0000u64.to_le_bytes());
        b[72..80].copy_from_slice(&0x1_0000u64.to_le_bytes());
        b
    };
    world.engine.fail = Some(("scrub", NvStatus(0x65)));
    assert_eq!(
        world
            .node
            .classes
            .alloc_scrubbed_video(&mut world.engine, GPU, &mut block(), &region)
            .map(|v| v.size),
        Err(NvStatus(0x65)),
        "a grant whose scrub failed was handed out"
    );
    world.engine.fail = None;
    let granted = world
        .node
        .classes
        .alloc_scrubbed_video(&mut world.engine, GPU, &mut block(), &region)
        .expect("scrubbed grant");
    assert_eq!(granted.size, 0x20_0000);
}

#[test]
fn failed_video_scrub_releases_the_scatter_segments() {
    let mut world = World::new();
    let mut block = [0u8; memory::PARAMS];
    put(&mut block, 0, world.client);
    block[64..72].copy_from_slice(&0x20_0000u64.to_le_bytes());
    // Keep the second 2 MiB occupied and free the first (USERD).
    assert_eq!(
        world
            .alloc(DEVICE, 0x5c00_0090, memory::CLASS_VIDEO, &block)
            .0,
        0
    );
    assert_eq!(world.free(USERD), 0);
    let region = VideoRegion {
        base: 0,
        last: 0x5f_ffff,
    };
    put(&mut block, 24, 1 << 27); // NONCONTIGUOUS
    block[64..72].copy_from_slice(&0x40_0000u64.to_le_bytes());
    world.engine.fail = Some(("scrub", NvStatus(0x65)));
    assert_eq!(
        world
            .node
            .classes
            .alloc_scrubbed_video(&mut world.engine, GPU, &mut block, &region),
        Err(NvStatus(0x65))
    );
    assert_eq!(world.node.classes.memory.scatter_segment_count(), 0);
}

fn user_video_map_status<A: super::slab::RmAlloc>(
    node: &mut ControlNode<8, 256, A>,
    os: &mut dyn OsMemory,
    caller: Caller,
    client: u32,
    handle: u32,
    length: u64,
) -> NvStatus {
    let mut top = [0u8; 0x38];
    put(&mut top, 0, client);
    put(&mut top, 4, DEVICE);
    put(&mut top, 8, handle);
    top[24..32].copy_from_slice(&length.to_le_bytes());
    put(&mut top, 48, 17);
    let call = Call {
        caller,
        escape: escape::RM_MAP_MEMORY,
        control_node: true,
    };
    assert_eq!(
        node.execute_with(os, &call, &mut top, &mut [], &mut UserWrites::default()),
        0
    );
    NvStatus(word(&top, 40))
}

#[test]
fn video_map_refuses_an_exhausted_cpu_pin_slab() {
    let world = World::new();
    let client = world.client;
    let mut node = Box::new(ControlNode::<8, 256, super::slab::LimitedAlloc<2>>::new());
    let call = Call {
        caller: world.who,
        escape: escape::RM_ALLOC,
        control_node: true,
    };
    let mut root = [0u8; 0x30];
    put(&mut root, 0, client);
    put(&mut root, 8, client);
    put(&mut root, 12, 0x41);
    assert_eq!(
        node.execute(&call, &mut root, &mut [], &mut UserWrites::default()),
        0
    );
    assert_eq!(word(&root, 40), 0);
    for handle in [DEVICE, USERD] {
        node.classes
            .insert_entry(world.node.classes.find(client, handle).unwrap())
            .unwrap();
    }
    let object = world.node.classes.memory.find(client, USERD).unwrap();
    node.classes.memory.insert(object).unwrap();
    for owner in [1, 2] {
        let slot = node.classes.memory.reserve_cpu_map_pin().unwrap();
        node.classes
            .memory
            .commit_cpu_map_pin(slot, owner, GPU, object.backing);
    }

    let mut os = TestOs::default();
    assert_eq!(
        user_video_map_status(&mut node, &mut os, world.who, client, USERD, 0x1000),
        status::INSUFFICIENT_RESOURCES
    );
    assert!(os.video_maps.is_empty());
}

#[test]
fn contiguous_video_map_refuses_a_wrapping_physical_window() {
    let mut world = World::new();
    let handle = 0x5c00_0090;
    assert_eq!(
        world.node.register_external_video_memory(
            world.client,
            DEVICE,
            handle,
            GPU,
            u64::MAX - 0xfff,
            0x1000,
            0,
        ),
        status::OK
    );
    assert_eq!(
        user_video_map_status(
            &mut world.node,
            &mut memory::NoOs,
            world.who,
            world.client,
            handle,
            0x1000
        ),
        status::INVALID_LIMIT
    );
}

#[test]
fn cpu_map_window_pins_the_whole_last_partial_page() {
    let Some(Backing::Video { offset, bytes, .. }) = memory::cpu_map_window(0x2800, 0x801) else {
        panic!("expected a video window");
    };
    assert_eq!((offset, bytes), (0x2000, 0x2000));
}

/// A user BAR1 map of video memory leaves an mmap record on the GPU file that outlives
/// `NV_ESC_RM_UNMAP_MEMORY` and `NV_ESC_RM_FREE`. The frames stay out of the allocator
/// until that file is released, so no later allocation can be reached through the old
/// record or VMA.
#[test]
fn video_map_frames_stay_reserved_until_the_gpu_file_is_released() {
    const FILE: u64 = 0xf11e;
    const V: u32 = 0x5c00_0090;
    const W: u32 = 0x5c00_0091;
    const X: u32 = 0x5c00_0092;
    let mut world = World::new();
    world.os.file_owner = FILE;
    let client = world.client;
    let who = world.who;
    let mut video = hex("6303d0c10000000001c101000000000000000000000000000000001800000000000000000000000000000000000000000000000000000000000000000000000000002000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000");
    put(&mut video, 0, client);
    let offset_of = |world: &World, handle: u32| match world
        .node
        .classes
        .memory
        .find(client, handle)
        .unwrap()
        .backing
    {
        Backing::Video { offset, .. } => offset,
        _ => panic!("video memory"),
    };
    // Map and unmap, then free; and map, then free with the map still made.
    for unmap_first in [true, false] {
        assert_eq!(world.alloc(DEVICE, V, memory::CLASS_VIDEO, &video).0, 0);
        let freed = offset_of(&world, V);
        let mut map = [0u8; 0x38];
        put(&mut map, 0, client);
        put(&mut map, 4, DEVICE);
        put(&mut map, 8, V);
        map[24..32].copy_from_slice(&0x20_0000u64.to_le_bytes());
        put(&mut map, 48, 17);
        let (rc, reply, _) = world.call(&who, escape::RM_MAP_MEMORY, true, &map, &[], &mut []);
        assert_eq!((rc, word(&reply, 40)), (0, 0));
        if unmap_first {
            let mut unmap = [0u8; 0x20];
            put(&mut unmap, 0, client);
            put(&mut unmap, 4, DEVICE);
            put(&mut unmap, 8, V);
            unmap[16..24].copy_from_slice(&reply[32..40]);
            let (rc, reply, _) =
                world.call(&who, escape::RM_UNMAP_MEMORY, true, &unmap, &[], &mut []);
            assert_eq!((rc, word(&reply, 24)), (0, 0));
        }
        assert_eq!(world.free(V), 0);
        // The record on FILE still names the frames: a new allocation must not get them.
        assert_eq!(world.alloc(DEVICE, W, memory::CLASS_VIDEO, &video).0, 0);
        assert_ne!(
            offset_of(&world, W),
            freed,
            "freed frames that FILE can still map went to a new allocation"
        );
        assert_eq!(world.free(W), 0);
        // The release of another file does not end the record.
        world.node.close_with(&mut world.os, 0x7777);
        assert_eq!(world.alloc(DEVICE, X, memory::CLASS_VIDEO, &video).0, 0);
        assert_ne!(offset_of(&world, X), freed);
        assert_eq!(world.free(X), 0);
        // The release of FILE does: then the frames are free again.
        world.node.close_with(&mut world.os, FILE);
        assert_eq!(world.alloc(DEVICE, X, memory::CLASS_VIDEO, &video).0, 0);
        assert_eq!(offset_of(&world, X), freed);
        assert_eq!(world.free(X), 0);
    }
}

/// The same for a discontiguous (scatter) object mapped through the scatter BAR1 path.
#[test]
fn scatter_video_map_frames_stay_reserved_until_the_gpu_file_is_released() {
    const FILE: u64 = 0xf11e;
    const A: u32 = 0x5c00_0090;
    const B: u32 = 0x5c00_0091;
    const S: u32 = 0x5c00_0092;
    const W: u32 = 0x5c00_0093;
    let mut world = World::new();
    world.os.file_owner = FILE;
    let client = world.client;
    let who = world.who;
    let mut video = hex("6303d0c10000000001c101000000000000000000000000000000001800000000000000000000000000000000000000000000000000000000000000000000000000002000000000000000200000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000");
    put(&mut video, 0, client);
    let backing_of = |world: &World, handle: u32| {
        world
            .node
            .classes
            .memory
            .find(client, handle)
            .unwrap()
            .backing
    };
    // Limit the scatter request to the 2 MiB hole, B, and 2 MiB above B.
    assert_eq!(world.alloc(DEVICE, A, memory::CLASS_VIDEO, &video).0, 0);
    assert_eq!(world.alloc(DEVICE, B, memory::CLASS_VIDEO, &video).0, 0);
    let Backing::Video { offset: hole, .. } = backing_of(&world, A) else {
        panic!("video memory");
    };
    assert_eq!(world.free(A), 0);
    let mut scatter = video.clone();
    let flags = word(&video, 8) | memory::FLAG_USE_BEGIN_END;
    put(&mut scatter, 8, flags);
    put(&mut scatter, 24, 1 << 27);
    scatter[48..56].copy_from_slice(&hole.to_le_bytes());
    scatter[56..64].copy_from_slice(&(hole + 0x60_0000).to_le_bytes());
    scatter[64..72].copy_from_slice(&0x40_0000u64.to_le_bytes());
    assert_eq!(world.alloc(DEVICE, S, memory::CLASS_VIDEO, &scatter).0, 0);
    let Backing::Video { scatter_id, .. } = backing_of(&world, S) else {
        panic!("video memory");
    };
    assert_ne!(scatter_id, 0);
    let mut map = [0u8; 0x38];
    put(&mut map, 0, client);
    put(&mut map, 4, DEVICE);
    put(&mut map, 8, S);
    map[24..32].copy_from_slice(&0x40_0000u64.to_le_bytes());
    put(&mut map, 48, 17);
    let (rc, reply, _) = world.call(&who, escape::RM_MAP_MEMORY, true, &map, &[], &mut []);
    assert_eq!((rc, word(&reply, 40)), (0, 0));
    assert!(
        world.os.video_maps.len() > 1,
        "the scatter path made the map"
    );
    assert!(world.os.video_maps.iter().any(|&(base, _)| base == hole));
    assert_eq!(world.free(S), 0);
    // The hole is still named by the record on FILE.
    assert_eq!(world.alloc(DEVICE, W, memory::CLASS_VIDEO, &video).0, 0);
    let Backing::Video { offset, .. } = backing_of(&world, W) else {
        panic!("video memory");
    };
    assert_ne!(
        offset, hole,
        "freed scatter frames went to a new allocation"
    );
    assert_eq!(world.free(W), 0);
    world.node.close_with(&mut world.os, FILE);
    assert_eq!(world.alloc(DEVICE, W, memory::CLASS_VIDEO, &video).0, 0);
    let Backing::Video { offset, .. } = backing_of(&world, W) else {
        panic!("video memory");
    };
    assert_eq!(offset, hole);
}

/// `NV0000_CTRL_CMD_OS_UNIX_EXPORT_OBJECTS_TO_FD` (0x3d0b) into a used slot must release the
/// old export's system pages once nothing else holds them (stock `os.c`
/// `cliresCtrlCmdOsUnixExportObjectsToFd`: "If the handle already exists in this position,
/// free it"). Before the fix the overwrite dropped the pin and the pages leaked.
#[test]
fn export_slot_overwrite_releases_orphaned_sysmem() {
    const M: u32 = 0x5c00_0070;
    const N: u32 = 0x5c00_0071;
    let mut world = World::new();
    let client = world.client;
    assert_eq!(world.notifier(client, M, 0x2000), 0);
    assert_eq!(world.notifier(client, N, 0x1000), 0);
    let pages_of =
        |world: &World, h: u32| match world.node.classes.memory.find(client, h).unwrap().backing {
            Backing::System { pages, .. } => pages,
            _ => panic!("not system memory"),
        };
    let (m_pages, n_pages) = (pages_of(&world, M), pages_of(&world, N));
    let export = |world: &mut World, h: u32| {
        let mut p = vec![0u8; 2128];
        put(&mut p, 0, 7); // fd
        put(&mut p, 4, DEVICE);
        p[8] = 4; // maxObjects
        put(&mut p, 0x4c, h);
        p[0x84c] = 1; // numObjects
        world.control(client, 0x0000_3d0b, &p).0
    };
    // A live source keeps its pages across an overwrite of its slot.
    assert_eq!(export(&mut world, M), 0);
    assert_eq!(export(&mut world, M), 0);
    assert!(!world.os.freed.contains(&m_pages));
    // RM_FREE of the source: the export pin keeps the pages.
    assert_eq!(world.free(M), 0);
    assert!(!world.os.freed.contains(&m_pages));
    // Overwrite the slot: the orphaned pages go back once, the new export stays.
    assert_eq!(export(&mut world, N), 0);
    assert_eq!(world.os.freed.iter().filter(|&&t| t == m_pages).count(), 1);
    assert!(!world.os.freed.contains(&n_pages));
    // Closing the export file frees nothing more while N lives.
    world
        .node
        .close_full(&mut world.os, &mut world.engine, 0x3000);
    assert_eq!(world.os.freed.iter().filter(|&&t| t == m_pages).count(), 1);
    assert!(!world.os.freed.contains(&n_pages));
}

/// `GET_PIDS` and `GET_PID_INFO` answer in the caller's PID namespace (stock `gpu_rmapi.c`
/// `_gpuConvertPid` / `os_find_ns_pid` = `pid_vnr`): a process the caller cannot see is left
/// out, a visible one shows its namespace PID, and a request by a raw global PID matches
/// nothing. Before the fix both controls gave the init-namespace TGIDs of every process.
#[test]
fn get_pids_and_pid_info_answer_in_the_callers_pid_namespace() {
    use super::pid_info as pi;
    let mut world = World::bare();
    // Two GPU processes: global TGID 100 (seen as 7 in the caller's namespace) and 200
    // (outside it).
    let mut clients = [0u32; 2];
    for (slot, (owner, pid)) in clients.iter_mut().zip([(0x2000u64, 100u32), (0x4000, 200)]) {
        world.who.pid = pid;
        *slot = world.root(owner);
        world.populate(*slot);
    }
    world.client = clients[0];
    world.who.owner = 0x2000;
    world.os.ns_pids.insert(100, 7);

    let mut pids = vec![0u8; pi::GET_PIDS_PARAMS];
    put(&mut pids, 4, 0x2080);
    let (st, pids) = world.control(SUBDEVICE, pi::CMD_GET_PIDS, &pids);
    assert_eq!(st, 0);
    assert_eq!((word(&pids, 8), word(&pids, 12)), (1, 7));

    let mut info = vec![0u8; pi::GET_PID_INFO_PARAMS];
    put(&mut info, 0, 2);
    put(&mut info, 8, 7);
    put(&mut info, 80, 100);
    let (st, info) = world.control(SUBDEVICE, pi::CMD_GET_PID_INFO, &info);
    assert_eq!(st, 0);
    let private = |at: usize| u64::from_le_bytes(info[at..at + 8].try_into().unwrap());
    assert!(private(24) > 0, "namespace PID 7 gets its VRAM use");
    assert_eq!(private(96), 0, "raw global PID 100 matches nothing");

    // The init namespace (no mapping) still sees every process by its global TGID.
    world.os.ns_pids.clear();
    let mut pids = vec![0u8; pi::GET_PIDS_PARAMS];
    put(&mut pids, 4, 0x2080);
    let (_, pids) = world.control(SUBDEVICE, pi::CMD_GET_PIDS, &pids);
    let mut got = [word(&pids, 12), word(&pids, 16)];
    got.sort();
    assert_eq!((word(&pids, 8), got), (2, [100, 200]));
}

#[test]
fn mps_compute_alloc_and_get_pids_match_stock() {
    use super::pid_info as pi;
    const MPS_H1: u32 = 0x5c00_9001;
    const MPS_H2: u32 = 0x5c00_9002;

    let mut world = World::bare();
    world.who.pid = 4242;
    let client = world.root(0x3000);
    world.client = client;
    world.who.owner = 0x3000;
    world.populate(client);

    // Stock MpsApi (0x900e): non-privileged root-client child with zero-byte params.
    assert_eq!(world.alloc(client, MPS_H1, 0x900e, &[]).0, 0);
    // Multi-instance is false: a second 0x900e under the same client fails.
    assert_ne!(world.alloc(client, MPS_H2, 0x900e, &[]).0, 0);

    // GET_PIDS with id == MPS_COMPUTE (0x900e) returns clients holding 0x900e on this GPU.
    let mut pids = vec![0u8; pi::GET_PIDS_PARAMS];
    put(&mut pids, 4, 0x900e);
    let (st, reply) = world.control(SUBDEVICE, pi::CMD_GET_PIDS, &pids);
    assert_eq!(st, 0);
    assert_eq!((word(&reply, 8), word(&reply, 12)), (1, 4242));

    // Freeing 0x900e removes the client from GET_PIDS(0x900e) and allows re-allocation.
    assert_eq!(world.free(MPS_H1), 0);
    let (st, reply) = world.control(SUBDEVICE, pi::CMD_GET_PIDS, &pids);
    assert_eq!(st, 0);
    assert_eq!(word(&reply, 8), 0);
    assert_eq!(world.alloc(client, MPS_H1, 0x900e, &[]).0, 0);
}

#[test]
fn compute_objects_offer_an_empty_mmio_page_for_dma_mapping() {
    const COMPUTE: u32 = 0x5c00_0050;
    const COPY: u32 = 0x5c00_0051;
    let mut world = World::new();
    // TURING_CHANNEL_GPFIFO_A in a group, TURING_COMPUTE_A and TURING_DMA_COPY_A on it: the
    // objects live in GSP-RM, the node holds their handles.
    assert_eq!(world.alloc(DEVICE, TSG, 0xa06c, &[0; 32]).0, 0);
    assert_eq!(world.alloc(TSG, CH0, 0xc46f, &[0; 32]).0, 0);
    assert_eq!(world.alloc(CH0, COMPUTE, 0xc5c0, &[0; 16]).0, 0);
    assert_eq!(world.alloc(CH0, COPY, 0xc5b5, &[0; 8]).0, 0);
    // `kgrobjSetComputeMmio`: one 4 KiB SMSKED_MESSAGE page that owns no video memory.
    let mmio = world
        .node
        .compute_mmio_object(world.client, COMPUTE, COMPUTE, Some(1))
        .unwrap();
    assert_eq!(mmio.size, memory::COMPUTE_MMIO_BYTES);
    assert!(memory::backing_is_empty(mmio.backing));
    assert!(matches!(
        mmio.backing,
        Backing::Video {
            pte_kind: memory::KIND_SMSKED_MESSAGE_VOLTA,
            scatter_id: 0,
            ..
        }
    ));
    // Nothing to pin, so no later unmap can scrub or release frames on its behalf.
    assert!(!world.node.classes.memory.has_backing_ref(1, mmio.backing));
    assert!(!memory::backing_shares_resource(
        1,
        mmio.backing,
        1,
        mmio.backing
    ));
    // Other engine objects, context-DMA resolutions and unknown handles keep failing.
    assert!(world
        .node
        .compute_mmio_object(world.client, COPY, COPY, Some(1))
        .is_none());
    assert!(world
        .node
        .compute_mmio_object(world.client, COMPUTE, 0x5c00_0099, Some(1))
        .is_none());
    assert!(world
        .node
        .compute_mmio_object(world.client, 0x5c00_0099, 0x5c00_0099, Some(1))
        .is_none());
    assert!(!channel::is_compute_mmio_class(0xb0c0));
    assert!(!channel::is_compute_mmio_class(0xb1c0));
    assert!(channel::is_compute_mmio_class(0xc0c0));
    assert!(channel::is_compute_mmio_class(0xc1c0));
    assert!(channel::is_compute_mmio_class(0xc3c0));
    assert!(channel::is_compute_mmio_class(0xc9c0));
    assert!(!channel::is_compute_mmio_class(0xc997));
    assert!(!channel::is_compute_mmio_class(0xc197));
    assert!(!channel::is_compute_mmio_class(0xa0c0));
}
