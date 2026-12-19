#[path = "../../src/nvidia/kernel/dma.rs"]
#[allow(dead_code)]
mod dma;
#[path = "../../src/nvidia/kernel/gpu.rs"]
#[allow(dead_code)]
mod gpu;
#[path = "../../src/nvidia/kernel/rom.rs"]
#[allow(dead_code)]
mod rom;
#[path = "../../src/nvidia/kernel/rom_acquire.rs"]
mod rom_acquire;
#[path = "../../src/nvidia/kernel/rom_cache.rs"]
mod rom_cache;
#[path = "../../src/nvidia/kernel/rom_source.rs"]
mod rom_source;
struct RegistryWrites {
    calls: usize,
    expected_bytes: usize,
}
impl nv_rs_core::gpu::rom_tail::RegistryWriter for RegistryWrites {
    fn store(&mut self, name: &'static [u8], bytes: &[u8]) {
        if self.calls == 0 {
            assert_eq!(name, b"vbios");
            assert_eq!(bytes.len(), self.expected_bytes);
        } else {
            assert_eq!(name, b"vbiosSource");
            assert_eq!(bytes, [3]);
        }
        self.calls += 1;
    }
}
struct DisplayInterface {
    reads: std::vec::Vec<u32>,
    failure: bool,
}
impl nv_rs_core::gpu::registers::RegisterIo for DisplayInterface {
    fn read32(&mut self, offset: u32) -> Result<u32, nv_rs_abi::NvStatus> {
        self.reads.push(offset);
        if self.failure {
            return Err(nv_rs_abi::NvStatus(0x40));
        }
        match offset {
            0x625480 => Ok(0x100),
            0x610630 => Ok(7 << 16),
            _ => panic!("unexpected source register {offset:x}"),
        }
    }
    fn write32(&mut self, _: u32, _: u32) -> Result<(), nv_rs_abi::NvStatus> {
        panic!("source cannot write")
    }
}
#[path = "../../src/nvidia/kernel/rom_fw.rs"]
#[allow(dead_code)]
mod rom_fw;
struct NoRegisters;
impl nv_rs_core::gpu::rom_transform::Registers for NoRegisters {
    fn read_selected(&mut self, _: u32) -> Result<u32, nv_rs_abi::NvStatus> {
        panic!("no register predicates");
    }
}
struct RemoveDuringRegistry {
    raw: *mut gpu::KernelGpu,
    calls: usize,
}
impl nv_rs_core::gpu::rom_tail::RegistryWriter for RemoveDuringRegistry {
    fn store(&mut self, _: &'static [u8], _: &[u8]) {
        if self.calls == 0 {
            unsafe {
                gpu::nv_rs_gpu_mark_removed(self.raw);
            }
        }
        self.calls += 1;
    }
}
use core::{ffi::c_void, mem::MaybeUninit};
use nv_rs_core::gpu::RuntimeVariant;
use std::sync::atomic::{AtomicU32, Ordering};
extern "C" {
    fn fixture_pci_create() -> *mut c_void;
    fn fixture_pci_close(pci: *mut c_void) -> i32;
    fn fixture_pci_remove(pci: *mut c_void);
    fn fixture_module_pins() -> u32;
    fn fixture_rom_reset(failure: u32, allocation_failure: u32);
    fn fixture_rom_buffers() -> u32;
    fn fixture_rom_valid_image();
    fn fixture_fw_reset();
    fn fixture_rom_source(value: u32, error: u32);
    fn fixture_rom_source_reads() -> u32;
    fn fixture_rom_allocation_bounds() -> u32;
    fn fixture_fw_fail(stage: u32, count: u32);
    fn fixture_fw_pages() -> u32;
    fn fixture_fw_heap() -> u32;
    fn fixture_fw_uc() -> u32;
    fn fixture_fw_wb() -> u32;
    fn fixture_fw_audits() -> u32;
    fn fixture_fw_sync_cpu() -> u32;
    fn fixture_fw_sync_device() -> u32;
    fn fixture_fw_compare(source: *const u8, bytes: u32) -> u32;
    fn fixture_fw_c_checks() -> u32;
}
static DESTROYED: AtomicU32 = AtomicU32::new(0);
static LOCKED: AtomicU32 = AtomicU32::new(0);
struct Owner {
    gpu: *mut MaybeUninit<gpu::KernelGpu>,
    pci: *mut c_void,
}
unsafe extern "C" fn destroy(raw: *mut c_void) {
    let owner = Box::from_raw(raw.cast::<Owner>());
    assert_eq!(LOCKED.load(Ordering::Acquire), 0);
    assert_eq!(fixture_pci_close(owner.pci), 0);
    drop(Box::from_raw(owner.gpu));
    DESTROYED.fetch_add(1, Ordering::AcqRel);
}
unsafe extern "C" fn retry(_: *mut c_void) {
    panic!("unexpected cleanup retry")
}
unsafe extern "C" fn lock(_: *mut c_void) -> i32 {
    assert_eq!(LOCKED.swap(1, Ordering::AcqRel), 0);
    0
}
unsafe extern "C" fn unlock(_: *mut c_void) {
    assert_eq!(LOCKED.swap(0, Ordering::AcqRel), 1);
}
unsafe fn prepare() -> (*mut c_void, *mut gpu::KernelGpu, gpu::GpuLease) {
    let pci = fixture_pci_create();
    let storage = Box::into_raw(Box::new(MaybeUninit::<gpu::KernelGpu>::uninit()));
    let owner = Box::into_raw(Box::new(Owner { gpu: storage, pci }));
    let info = gpu::ProbeInfo {
        vendor: 0x10de,
        device: 0x1db5,
        subvendor: 0x10de,
        subdevice: 0,
        boot0: 0x140000a1,
        boot1: 0,
        boot42: 0x14000000,
    };
    assert_eq!(
        gpu::nv_rs_gpu_prepare_owned(
            pci,
            &info,
            storage.cast(),
            owner.cast(),
            Some(destroy),
            Some(retry),
            Some(lock),
            Some(unlock)
        ),
        0
    );
    let gpu = storage.cast();
    (pci, gpu, gpu::GpuLease::acquire_pinned(gpu).unwrap())
}

unsafe fn pipeline(lease: &gpu::GpuLease, pci: *mut c_void) -> rom_fw::Pipeline {
    fixture_rom_reset(0, 0);
    fixture_rom_valid_image();
    let snapshot =
        rom::PromSnapshot::capture_selected_prom(lease, RuntimeVariant::PfMonolithic, 512).unwrap();
    match rom_fw::Pipeline::prepare(snapshot, pci, 32, 4096) {
        Ok(owner) => owner,
        Err(failure) => panic!("prepare failed {}", failure.error),
    }
}
unsafe fn close(mut owner: rom_fw::Pipeline) {
    assert_eq!(owner.close(), Ok(()));
    drop(owner.into_candidate().ok().unwrap());
    assert_eq!(fixture_fw_pages(), 0);
    assert_eq!(fixture_fw_heap(), 0);
    assert_eq!(fixture_rom_buffers(), 0);
    assert_eq!(LOCKED.load(Ordering::Acquire), 0);
    assert_eq!(fixture_module_pins(), 1);
}
#[test]
fn actual_lease_and_c_adapter_contiguity_cache_dma_failure_and_removal() {
    unsafe {
        fixture_fw_reset();
        assert_eq!(fixture_rom_allocation_bounds(), 3);
        assert_eq!(fixture_fw_c_checks(), 43);
        fixture_fw_reset();
        let (pci, raw, lease) = prepare();
        // Actual owning GPU operation guard + C MMIO bridge at selected1580.
        fixture_rom_source(1, 0);
        let mut source = nv_rs_core::gpu::rom_source::State::default();
        let mut interface = DisplayInterface {
            reads: std::vec::Vec::new(),
            failure: false,
        };
        assert_eq!(
            rom_source::initialize(
                &lease,
                RuntimeVariant::PfMonolithic,
                &mut source,
                Some(nv_rs_core::gpu::rom_source::Display {
                    disabled_190a: false,
                    child_1a70_present: true,
                    display_ip: 9,
                    interface: &mut interface
                })
            ),
            Ok(1)
        );
        assert_eq!((source.initialized_1728, source.gpu_929), (true, 1));
        assert_eq!(fixture_rom_source_reads(), 1);
        assert_eq!(interface.reads, [0x625480, 0x610630]);
        assert_eq!(fixture_module_pins(), 1);
        assert_eq!(LOCKED.load(Ordering::Acquire), 0);
        source.gpu_929 = 0xa5;
        assert_eq!(
            rom_source::initialize(
                &lease,
                RuntimeVariant::PfMonolithic,
                &mut source,
                None::<nv_rs_core::gpu::rom_source::Display<DisplayInterface>>
            ),
            Ok(0xa5)
        );
        assert_eq!(source.gpu_929, 1);
        assert_eq!(fixture_rom_source_reads(), 1);
        fixture_rom_source(1, 1);
        let mut source = nv_rs_core::gpu::rom_source::State::default();
        assert!(matches!(
            rom_source::initialize(
                &lease,
                RuntimeVariant::PfMonolithic,
                &mut source,
                None::<nv_rs_core::gpu::rom_source::Display<DisplayInterface>>
            ),
            Err(rom_source::Error::Stage(
                nv_rs_core::gpu::rom_source::Error::Register(_)
            ))
        ));
        assert_eq!(source, nv_rs_core::gpu::rom_source::State::default());
        fixture_rom_source(1, 0);
        let mut interface = DisplayInterface {
            reads: std::vec::Vec::new(),
            failure: true,
        };
        assert!(matches!(
            rom_source::initialize(
                &lease,
                RuntimeVariant::PfMonolithic,
                &mut source,
                Some(nv_rs_core::gpu::rom_source::Display {
                    disabled_190a: false,
                    child_1a70_present: true,
                    display_ip: 9,
                    interface: &mut interface
                })
            ),
            Err(rom_source::Error::Stage(
                nv_rs_core::gpu::rom_source::Error::Register(_)
            ))
        ));
        assert_eq!(source, nv_rs_core::gpu::rom_source::State::default());
        assert_eq!(fixture_module_pins(), 1);
        assert_eq!(LOCKED.load(Ordering::Acquire), 0);
        let mut owner = pipeline(&lease, pci);
        let expected = owner.candidate().unwrap().bytes().unwrap().to_vec();
        assert!(owner.candidate_mut().is_ok());
        let outcome = owner.copy_image(0).unwrap();
        assert_eq!(outcome.status.0, 0);
        assert!(outcome.copy_present && !outcome.cleanup_pending);
        let info = owner.info().unwrap();
        assert_eq!((info.bytes, info.allocated_bytes), (512, 4096));
        assert_eq!(
            (
                info.address_space,
                info.cpu_cache,
                info.physically_contiguous,
                info.tag,
                info.copied
            ),
            (1, 1, 1, 61, 1)
        );
        assert_eq!(
            fixture_fw_compare(expected.as_ptr(), expected.len() as u32),
            1
        );
        assert!(fixture_fw_audits() > 0);
        assert_eq!(
            (
                fixture_fw_uc(),
                fixture_fw_sync_cpu(),
                fixture_fw_sync_device()
            ),
            (1, 1, 1)
        );
        assert!(owner.candidate_mut().is_err());
        assert_eq!(owner.copy_image(0x30).unwrap().status.0, 0);
        assert_eq!(owner.info().unwrap(), info);
        fixture_fw_fail(4, 1);
        assert_eq!(owner.close(), Err(-16));
        assert_eq!(fixture_fw_pages(), 1);
        assert!(owner.info().is_err());
        let pending = owner.copy_image(0).unwrap();
        assert_eq!(pending.status.0, 0xffff);
        assert!(pending.cleanup_pending && !pending.copy_present);
        close(owner);
        assert_eq!(fixture_fw_wb(), 2);
        for failure in [1, 2, 3, 5, 6, 7] {
            fixture_fw_reset();
            let mut owner = pipeline(&lease, pci);
            fixture_fw_fail(failure, 1);
            let outcome = owner.copy_image(0).unwrap();
            assert_eq!(outcome.status.0, 0xffff, "failure stage {}", failure);
            assert!(!outcome.copy_present && !outcome.cleanup_pending);
            assert_eq!(fixture_fw_pages(), 0);
            close(owner);
        }
        fixture_fw_reset();
        let mut owner = pipeline(&lease, pci);
        fixture_fw_fail(2, 1);
        fixture_fw_fail(4, 1);
        let pending = owner.copy_image(0).unwrap();
        assert_eq!(pending.status.0, 0xffff);
        assert!(pending.cleanup_pending);
        assert_eq!(fixture_fw_pages(), 1);
        close(owner);
        fixture_fw_reset();
        let mut owner = pipeline(&lease, pci);
        assert_eq!(owner.copy_image(0x10).unwrap().status.0, 0);
        assert_eq!(owner.info().unwrap().cpu_cache, 0);
        assert_eq!(fixture_fw_uc(), 0);
        close(owner);
        assert_eq!(fixture_fw_wb(), 0);
        fixture_fw_reset();
        let mut owner = pipeline(&lease, pci);
        let unsupported = owner.copy_image(0x30).unwrap();
        assert_eq!(unsupported.status.0, 0xffff);
        assert!(!unsupported.copy_present && !unsupported.cleanup_pending);
        close(owner);
        // Actual supplied source acquisition cannot be replaced by a raw
        // buffer/winner flag. Only a completed original priority path yields
        // the private selected type accepted by the generic FW pipeline.
        fixture_fw_reset();
        fixture_rom_source(1, 0);
        fixture_rom_reset(0, 0);
        fixture_rom_valid_image();
        let input_owner =
            rom::PromSnapshot::capture_selected_prom(&lease, RuntimeVariant::PfMonolithic, 512)
                .unwrap();
        let supplied_bytes = input_owner.bytes().unwrap().to_vec();
        drop(input_owner);
        let policy = nv_rs_core::gpu::rom_acquire::Policy {
            pmu_present: true,
            packed_pci: 0x1db510de,
            ..Default::default()
        };
        let mut state = nv_rs_core::gpu::rom_acquire::State::<8>::default();
        let attempt = match rom_acquire::Attempt::supplied(
            &lease,
            RuntimeVariant::PfMonolithic,
            policy,
            &mut state,
            Some(&supplied_bytes),
            None::<nv_rs_core::gpu::rom_source::Display<DisplayInterface>>,
        ) {
            Ok(v) => v,
            Err(e) => panic!(
                "supplied source failed {:?}, retained={}",
                e.error,
                e.owner.is_some()
            ),
        };
        assert_eq!(
            attempt.decision(),
            nv_rs_core::gpu::rom_acquire::Decision::Selected
        );
        assert_eq!(attempt.observed().replacement.unwrap().0, 0);
        assert_eq!(state.diagnostics[0], 3);
        assert_eq!(attempt.temporary_bytes().unwrap().unwrap(), supplied_bytes);
        assert_eq!(fixture_rom_buffers(), 1);
        let selected = attempt.into_selected().ok().unwrap();
        assert_eq!(selected.source_id(), 3);
        assert_eq!(selected.capacity(), 0x80000);
        assert_eq!(selected.bytes().unwrap(), supplied_bytes);
        let mut owner = match rom_fw::Pipeline::prepare(selected, pci, 32, 4096) {
            Ok(v) => v,
            Err(e) => panic!("supplied FW prepare {}", e.error),
        };
        let mut cache = nv_rs_core::gpu::rom_cache::Cache::new(rom_cache::LinuxRomStorage);
        let mut registry = RegistryWrites {
            calls: 0,
            expected_bytes: 512,
        };
        let outcome = owner
            .finish_selected_tail(
                RuntimeVariant::PfMonolithic,
                0x1db510de,
                false,
                &mut state.tail,
                &mut NoRegisters,
                nv_rs_core::gpu::rom_tail::Registry::Record {
                    source: 3,
                    writer: &mut registry,
                },
                &mut cache,
                999,
                0,
            )
            .unwrap();
        assert_eq!(outcome.status.0, 0);
        assert_eq!(registry.calls, 2);
        assert!(outcome.published.is_some() && outcome.fw.unwrap().copy_present);
        assert!(owner.candidate().is_none());
        assert_eq!(fixture_rom_buffers(), 1); // actual max-sized source temp freed
        assert_eq!(
            fixture_fw_compare(
                cache.bytes(outcome.published.unwrap()).unwrap().as_ptr(),
                512
            ),
            1
        );
        assert_eq!(owner.close(), Ok(()));
        drop(owner);
        assert_eq!(cache.release(outcome.published.unwrap()).0, 0);
        drop(cache);
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(fixture_module_pins(), 1);
        // Original prefix strip shrinks object length temporarily but the
        // tail restores the original supplied528bytes, including16zero bytes.
        let mut prefixed = vec![0; 16];
        prefixed[..4].copy_from_slice(&0x4947564eu32.to_le_bytes());
        prefixed[4..8].copy_from_slice(&0x80100u32.to_le_bytes());
        prefixed[12..16].copy_from_slice(&16u32.to_le_bytes());
        prefixed.extend_from_slice(&supplied_bytes);
        let mut prefix_state = nv_rs_core::gpu::rom_acquire::State::<8>::default();
        let attempt = match rom_acquire::Attempt::supplied(
            &lease,
            RuntimeVariant::PfMonolithic,
            policy,
            &mut prefix_state,
            Some(&prefixed),
            None::<nv_rs_core::gpu::rom_source::Display<DisplayInterface>>,
        ) {
            Ok(v) => v,
            Err(e) => panic!("NVGI source {:?} retained={}", e.error, e.owner.is_some()),
        };
        assert_eq!(
            attempt.decision(),
            nv_rs_core::gpu::rom_acquire::Decision::Selected
        );
        let selected = attempt.into_selected().ok().unwrap();
        assert_eq!(selected.bytes().unwrap().len(), 528);
        assert_eq!(&selected.bytes().unwrap()[512..], [0; 16]);
        let mut owner = match rom_fw::Pipeline::prepare(selected, pci, 32, 4096) {
            Ok(v) => v,
            Err(e) => panic!("NVGI prepare {}", e.error),
        };
        let mut cache = nv_rs_core::gpu::rom_cache::Cache::new(rom_cache::LinuxRomStorage);
        let mut registry = RegistryWrites {
            calls: 0,
            expected_bytes: 528,
        };
        let outcome = owner
            .finish_selected_tail(
                RuntimeVariant::PfMonolithic,
                0x1db510de,
                false,
                &mut prefix_state.tail,
                &mut NoRegisters,
                nv_rs_core::gpu::rom_tail::Registry::Record {
                    source: 3,
                    writer: &mut registry,
                },
                &mut cache,
                999,
                0,
            )
            .unwrap();
        assert_eq!(outcome.status.0, 0);
        assert_eq!(owner.info().unwrap().bytes, 528);
        assert_eq!(
            fixture_fw_compare(
                cache.bytes(outcome.published.unwrap()).unwrap().as_ptr(),
                528
            ),
            1
        );
        assert_eq!(
            &cache.bytes(outcome.published.unwrap()).unwrap()[512..],
            [0; 16]
        );
        assert_eq!(owner.close(), Ok(()));
        drop(owner);
        assert_eq!(cache.release(outcome.published.unwrap()).0, 0);
        drop(cache);
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(fixture_module_pins(), 1);
        // CPUu32 storage is independent of the proven physicalFW subset.
        // Genuine >512KiB source reallocates and reaches cache; physicalFW
        // allocation fails explicitly and keeps its published cache owner.
        let mut large = supplied_bytes.clone();
        large.resize(0x80001, 0);
        large[0x80000] = 0x7b;
        let mut large_state = nv_rs_core::gpu::rom_acquire::State::<8>::default();
        let attempt = match rom_acquire::Attempt::supplied(
            &lease,
            RuntimeVariant::PfMonolithic,
            policy,
            &mut large_state,
            Some(&large),
            None::<nv_rs_core::gpu::rom_source::Display<DisplayInterface>>,
        ) {
            Ok(v) => v,
            Err(e) => panic!("large source {:?} retained={}", e.error, e.owner.is_some()),
        };
        assert_eq!(
            attempt.decision(),
            nv_rs_core::gpu::rom_acquire::Decision::Selected
        );
        let selected = attempt.into_selected().ok().unwrap();
        assert_eq!(selected.capacity(), 0x80001);
        assert_eq!(selected.bytes().unwrap(), large);
        assert_eq!(fixture_rom_buffers(), 1); // initial512KiBallocation freed
        let mut owner = match rom_fw::Pipeline::prepare(selected, pci, 32, 4096) {
            Ok(v) => v,
            Err(e) => panic!("large prepare {}", e.error),
        };
        let mut cache = nv_rs_core::gpu::rom_cache::Cache::new(rom_cache::LinuxRomStorage);
        let mut registry = RegistryWrites {
            calls: 0,
            expected_bytes: 0x80001,
        };
        let outcome = owner
            .finish_selected_tail(
                RuntimeVariant::PfMonolithic,
                0x1db510de,
                false,
                &mut large_state.tail,
                &mut NoRegisters,
                nv_rs_core::gpu::rom_tail::Registry::Record {
                    source: 3,
                    writer: &mut registry,
                },
                &mut cache,
                999,
                0,
            )
            .unwrap();
        assert_eq!(outcome.status.0, 0xffff);
        assert!(outcome.published.is_some());
        assert!(!outcome.fw.unwrap().copy_present);
        assert!(!outcome.fw.unwrap().cleanup_pending);
        assert_eq!(cache.bytes(outcome.published.unwrap()).unwrap(), large);
        assert_eq!(fixture_rom_buffers(), 1);
        assert!(owner.candidate().is_none());
        assert_eq!(fixture_fw_pages(), 0);
        assert_eq!(owner.close(), Ok(()));
        drop(owner);
        assert_eq!(cache.release(outcome.published.unwrap()).0, 0);
        drop(cache);
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(fixture_module_pins(), 1);
        let mut state = nv_rs_core::gpu::rom_acquire::State::<8>::default();
        let firmware_first = nv_rs_core::gpu::rom_acquire::Policy {
            platform_994: true,
            ..policy
        };
        let pending = match rom_acquire::Attempt::supplied(
            &lease,
            RuntimeVariant::PfMonolithic,
            firmware_first,
            &mut state,
            Some(&supplied_bytes),
            None::<nv_rs_core::gpu::rom_source::Display<DisplayInterface>>,
        ) {
            Ok(v) => v,
            Err(e) => panic!(
                "pending source {:?}, retained={}",
                e.error,
                e.owner.is_some()
            ),
        };
        assert_eq!(
            pending.decision(),
            nv_rs_core::gpu::rom_acquire::Decision::Need(
                nv_rs_core::gpu::rom_acquire::Next::RegistryBlob
            )
        );
        assert!(pending.temporary_bytes().unwrap().unwrap().is_empty());
        let pending = pending.into_selected().err().unwrap();
        assert_eq!(fixture_rom_buffers(), 1);
        drop(pending);
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(fixture_module_pins(), 1);
        let mut invalid = supplied_bytes.clone();
        invalid[511] ^= 1;
        let mut state = nv_rs_core::gpu::rom_acquire::State::<8>::default();
        let pending = match rom_acquire::Attempt::supplied(
            &lease,
            RuntimeVariant::PfMonolithic,
            policy,
            &mut state,
            Some(&invalid),
            None::<nv_rs_core::gpu::rom_source::Display<DisplayInterface>>,
        ) {
            Ok(v) => v,
            Err(e) => panic!(
                "invalid source {:?}, retained={}",
                e.error,
                e.owner.is_some()
            ),
        };
        assert_eq!(
            pending.decision(),
            nv_rs_core::gpu::rom_acquire::Decision::Need(
                nv_rs_core::gpu::rom_acquire::Next::Acpi {
                    supplied_fallback: true
                }
            )
        );
        assert_eq!(pending.observed().parse.unwrap().0, 0x25);
        assert!(!pending.observed().primary_visible);
        drop(pending.into_selected().err().unwrap());
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(fixture_module_pins(), 1);
        // Complete constructor tail uses actual cache allocation and FW C
        // services, then frees the temporary before the final FW owner closes.
        fixture_fw_reset();
        let mut owner = pipeline(&lease, pci);
        let mut cache = nv_rs_core::gpu::rom_cache::Cache::new(rom_cache::LinuxRomStorage);
        let mut state = nv_rs_core::gpu::rom_tail::State::<8>::default();
        let tail = owner
            .finish_selected_tail(
                RuntimeVariant::PfMonolithic,
                0x1db510de,
                false,
                &mut state,
                &mut NoRegisters,
                nv_rs_core::gpu::rom_tail::Registry::PlatformManaged,
                &mut cache,
                999,
                0,
            )
            .unwrap();
        assert_eq!(tail.status.0, 0);
        assert_eq!(tail.transform_status.unwrap().0, 0xffff);
        assert!(tail.published.is_some() && tail.fw.unwrap().copy_present);
        assert!(owner.candidate().is_none());
        assert_eq!(fixture_rom_buffers(), 1); // cache only, temporary freed
        assert_eq!(owner.info().unwrap().bytes, 512);
        assert_eq!(
            fixture_fw_compare(cache.bytes(tail.published.unwrap()).unwrap().as_ptr(), 512),
            1
        );
        fixture_fw_fail(4, 1);
        assert_eq!(owner.close(), Err(-16));
        assert!(fixture_module_pins() > 1);
        assert_eq!(fixture_fw_pages(), 1);
        assert_eq!(owner.close(), Ok(()));
        assert!(owner.into_candidate().is_err()); // consumed original temporary
        assert_eq!(cache.release(tail.published.unwrap()).0, 0);
        drop(cache);
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(fixture_module_pins(), 1);
        fixture_fw_reset();
        let mut owner = pipeline(&lease, pci);
        let mut cache = nv_rs_core::gpu::rom_cache::Cache::new(rom_cache::LinuxRomStorage);
        for key in 1..=32 {
            assert_eq!(cache.handoff(&[0; 8], 0, key).status.0, 0);
        }
        let mut state = nv_rs_core::gpu::rom_tail::State::<8>::default();
        let tail = owner
            .finish_selected_tail(
                RuntimeVariant::PfMonolithic,
                0x1db510de,
                false,
                &mut state,
                &mut NoRegisters,
                nv_rs_core::gpu::rom_tail::Registry::PlatformManaged,
                &mut cache,
                999,
                0,
            )
            .unwrap();
        assert_eq!(tail.status.0, 0x1a);
        assert!(tail.published.is_some() && tail.fw.is_none());
        assert_eq!(cache.count(), 2);
        assert_eq!(cache.owner_count(), 32);
        assert_eq!(cache.references(tail.published.unwrap()).unwrap(), 1);
        assert_eq!(fixture_rom_buffers(), 2); // both cache entries, no temporary
        assert!(owner.candidate().is_none());
        assert_eq!(fixture_fw_pages(), 0);
        assert_eq!(owner.close(), Ok(()));
        drop(owner);
        assert_eq!(cache.release(tail.published.unwrap()).0, 0);
        drop(cache);
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(fixture_module_pins(), 1);
        fixture_fw_reset();
        fixture_rom_reset(0, 0);
        fixture_rom_valid_image();
        let snapshot =
            rom::PromSnapshot::capture_selected_prom(&lease, RuntimeVariant::PfMonolithic, 512)
                .unwrap();
        let foreign = fixture_pci_create();
        let mut failure = rom_fw::Pipeline::prepare(snapshot, foreign, 32, 4096)
            .err()
            .unwrap();
        assert_eq!(failure.error, -22);
        assert_eq!(failure.owner.close(), Ok(()));
        drop(failure.owner.into_candidate().ok().unwrap());
        assert_eq!(fixture_pci_close(foreign), 0);
        assert_eq!(fixture_fw_heap(), 0);
        let mut owner = pipeline(&lease, pci);
        let mut cache = nv_rs_core::gpu::rom_cache::Cache::new(rom_cache::LinuxRomStorage);
        let mut state = nv_rs_core::gpu::rom_tail::State::<8>::default();
        let mut removing = RemoveDuringRegistry { raw, calls: 0 };
        let tail = match owner.finish_selected_tail(
            RuntimeVariant::PfMonolithic,
            0x1db510de,
            false,
            &mut state,
            &mut NoRegisters,
            nv_rs_core::gpu::rom_tail::Registry::Record {
                source: 7,
                writer: &mut removing,
            },
            &mut cache,
            999,
            0,
        ) {
            Err(rom_fw::FinishError::Removed { error, outcome }) => {
                assert_eq!(error, -19);
                outcome
            }
            other => panic!("expected removal with retained effects, got {other:?}"),
        };
        assert_eq!(removing.calls, 2);
        assert_eq!(tail.status.0, 0);
        assert!(tail.published.is_some() && tail.fw.unwrap().copy_present);
        assert!(owner.candidate().is_none());
        assert_eq!(fixture_fw_pages(), 1);
        fixture_pci_remove(pci);
        gpu::nv_rs_gpu_release_driver(raw);
        assert_eq!(owner.info(), Err(-19));
        assert!(matches!(owner.copy_image(0), Err(-19)));
        assert_eq!(DESTROYED.load(Ordering::Acquire), 0);
        assert_eq!(owner.close(), Ok(()));
        drop(owner);
        assert_eq!(fixture_fw_pages(), 0);
        assert_eq!(cache.release(tail.published.unwrap()).0, 0);
        drop(cache);
        assert_eq!(fixture_rom_buffers(), 0);
        assert_eq!(DESTROYED.load(Ordering::Acquire), 0);
        drop(lease);
        assert_eq!(DESTROYED.load(Ordering::Acquire), 1);
        assert_eq!(fixture_module_pins(), 0);
    }
}
