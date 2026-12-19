//! Actual GV100 supplied-image source prefix of059933; other source services
//! are explicit resumable dependencies, never fabricated winning candidates.
use super::{
    registers::RegisterIo, rom_cache::Storage, rom_dcb_factory::Gv100PfFactory, rom_descriptors,
    rom_source, rom_tail, rom_validate::SafetyError,
};
use nv_rs_abi::NvStatus;
pub const ACQUISITION_BYTES: usize = 0x80000;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    pub pmu_present: bool,
    pub image_already_owned: bool,
    pub platform_994: bool,
    pub legacy_90f: bool,
    pub platform_991: bool,
    pub vbios_2c5: bool,
    pub platform_92b: bool,
    pub vbios_2c7: bool,
    pub packed_pci: u32,
}
pub struct State<const N: usize> {
    pub source: rom_source::State,
    pub tail: rom_tail::State<N>,
    /// Original sourcebyteFDC and eight88-byte source diagnostics (FE0..1248).
    pub diagnostics: [u8; 0x270],
}
impl<const N: usize> Default for State<N> {
    fn default() -> Self {
        Self {
            source: rom_source::State::default(),
            tail: rom_tail::State::default(),
            diagnostics: [0; 0x270],
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    RegistryBlob,
    GpuDescriptorParse,
    CacheLookup,
    Acpi { supplied_fallback: bool },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Source(rom_source::Error),
    Bounds(SafetyError),
    DescriptorCapacity,
    StorageBounds,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    AlreadyOwned,
    Status(NvStatus),
    Need(Next),
    Selected,
    Safety(Error),
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Observed {
    pub prehook_executed: bool,
    pub normalize: Option<NvStatus>,
    pub parse: Option<NvStatus>,
    pub replacement: Option<NvStatus>,
    pub primary_visible: bool,
}
/// Own storage context and allocation together, including paused/failing paths.
pub struct Temporary<S: Storage> {
    storage: S,
    buffer: Option<S::Buffer>,
    bytes: usize,
}
impl<S: Storage> Temporary<S> {
    fn new(mut storage: S, bytes: usize) -> Result<Self, ErrorOrMemory> {
        let buffer = storage.allocate(bytes).map_err(|_| ErrorOrMemory::Memory)?;
        if buffer.as_ref().len() != bytes {
            storage.free(buffer);
            return Err(ErrorOrMemory::Safety);
        }
        Ok(Self {
            storage,
            buffer: Some(buffer),
            bytes: 0,
        })
    }
    fn reallocate(&mut self, bytes: usize) -> Result<(), ErrorOrMemory> {
        if let Some(buffer) = self.buffer.take() {
            self.storage.free(buffer);
        }
        self.bytes = 0;
        let buffer = self
            .storage
            .allocate(bytes)
            .map_err(|_| ErrorOrMemory::Memory)?;
        if buffer.as_ref().len() != bytes {
            self.storage.free(buffer);
            return Err(ErrorOrMemory::Safety);
        }
        self.buffer = Some(buffer);
        Ok(())
    }
    pub fn bytes(&self) -> Option<&[u8]> {
        self.buffer
            .as_ref()
            .and_then(|b| b.as_ref().get(..self.bytes))
    }
    pub fn capacity(&self) -> usize {
        self.buffer.as_ref().map_or(0, |b| b.as_ref().len())
    }
    pub fn with_backing<T>(&mut self, apply: impl FnOnce(&mut [u8], &mut usize) -> T) -> Option<T> {
        let b = self.buffer.as_mut()?;
        Some(apply(b.as_mut(), &mut self.bytes))
    }
}
impl<S: Storage> Drop for Temporary<S> {
    fn drop(&mut self) {
        if let Some(b) = self.buffer.take() {
            self.storage.free(b);
        }
    }
}
enum ErrorOrMemory {
    Memory,
    Safety,
}
/// Can be constructed only by the actual prefix after all required conditions
/// on this path have succeeded. A paused raw Temporary cannot manufacture it.
pub struct Selected<S: Storage> {
    temporary: Temporary<S>,
}
impl<S: Storage> Selected<S> {
    pub fn into_temporary(self) -> Temporary<S> {
        self.temporary
    }
}
pub struct Attempt<S: Storage> {
    decision: Decision,
    temporary: Option<Temporary<S>>,
    observed: Observed,
}
impl<S: Storage> Attempt<S> {
    pub const fn decision(&self) -> Decision {
        self.decision
    }
    pub const fn observed(&self) -> Observed {
        self.observed
    }
    pub fn temporary(&self) -> Option<&Temporary<S>> {
        self.temporary.as_ref()
    }
    pub fn into_selected(mut self) -> Result<Selected<S>, Self> {
        if self.decision == Decision::Selected {
            Ok(Selected {
                temporary: self.temporary.take().unwrap(),
            })
        } else {
            Err(self)
        }
    }
}
/// Executes the actual supported provided-image path, with real unresolved
/// source leaves returned as Need. Policy/factory/source metadata must describe
/// the actual owning graph. PMUprehook300 is exact052404 NV_OK on this binding,
/// not a default for other chips or other PMUHALs. No GPU readiness is implied.
#[allow(clippy::too_many_arguments)]
pub fn supplied<const N: usize, S: Storage, B: RegisterIo, D: RegisterIo>(
    binding: rom_source::Selection,
    factory: Gv100PfFactory,
    policy: Policy,
    state: &mut State<N>,
    provided: Option<&[u8]>,
    storage: S,
    boot: &mut B,
    display: Option<rom_source::Display<'_, D>>,
) -> Attempt<S> {
    let mut result = Attempt {
        decision: Decision::Status(NvStatus::OK),
        temporary: None,
        observed: Observed {
            prehook_executed: policy.pmu_present,
            ..Observed::default()
        },
    };
    // Actual capacitygetter059975 precedes diagnostics and prehook. Pmu300
    // selected052404 is pure NV_OK; early-owned return still resets diagnostics.
    state.diagnostics.fill(0);
    for i in 0..8 {
        state.diagnostics[4 + i * 0x58] = 0x34;
    }
    state.tail.descriptor_diagnostic_1248 = 0x34;
    if policy.image_already_owned {
        result.observed.primary_visible = true;
        result.decision = Decision::AlreadyOwned;
        return result;
    }
    if let Err(e) = rom_source::initialize(binding, &mut state.source, boot, display) {
        result.decision = Decision::Safety(Error::Source(e));
        return result;
    }
    let temporary = match Temporary::new(storage, ACQUISITION_BYTES) {
        Ok(v) => v,
        Err(ErrorOrMemory::Memory) => {
            state.tail.fd8 = 5;
            result.decision = Decision::Status(NvStatus(0x51));
            return result;
        }
        Err(ErrorOrMemory::Safety) => {
            result.decision = Decision::Safety(Error::StorageBounds);
            return result;
        }
    };
    result.temporary = Some(temporary);
    // In actual994 mode the registry firmware read has priority over provided
    // bytes. Selected GV100 platform2b0 is originalfalse, not a supplied image.
    if policy.platform_994 {
        result.decision = Decision::Need(Next::RegistryBlob);
        return result;
    }
    let Some(provided) = provided.filter(|p| !p.is_empty()) else {
        // ActualGV100288=059908 returnsNV56; conditional GPUdescriptor parse
        // must run before cache lookup, and is not replaced by CPU parsing.
        result.decision = Decision::Need(if policy.vbios_2c7 {
            Next::GpuDescriptorParse
        } else {
            Next::CacheLookup
        });
        return result;
    };
    if provided.len() > u32::MAX as usize {
        result.decision = Decision::Safety(Error::Bounds(SafetyError::Bounds));
        return result;
    }
    let temporary = result.temporary.as_mut().unwrap();
    if provided.len() > ACQUISITION_BYTES {
        if let Err(e) = temporary.reallocate(provided.len()) {
            result.temporary = None;
            result.decision = match e {
                ErrorOrMemory::Memory => {
                    state.tail.fd8 = 5;
                    Decision::Status(NvStatus(0x51))
                }
                ErrorOrMemory::Safety => Decision::Safety(Error::StorageBounds),
            };
            return result;
        }
    }
    let data = temporary.buffer.as_mut().unwrap().as_mut();
    if data.len() < provided.len() {
        result.decision = Decision::Safety(Error::StorageBounds);
        return result;
    }
    data[..provided.len()].copy_from_slice(provided);
    temporary.bytes = provided.len();
    state.diagnostics[0] = 3;
    result.observed.primary_visible = true;
    let normalized = match rom_descriptors::normalize_prefix(&mut data[..temporary.bytes]) {
        Ok(v) => v,
        Err(e) => {
            result.decision = Decision::Safety(Error::Bounds(e));
            return result;
        }
    };
    // Preliminary016399 updates VBIOS+2f0 but not the constructor's local
    // supplied length. The final063cd770 tail restores that original length;
    // retain it here, including the zeroed vacated prefix tail.
    result.observed.normalize = Some(normalized.status);
    let _parsed_ok = if state.tail.descriptors.is_some() {
        result.observed.parse = Some(NvStatus::OK);
        true
    } else {
        match rom_descriptors::parse_owned_gv100(&data[..normalized.bytes]) {
            Ok(v) => {
                state.tail.descriptors = Some(v);
                result.observed.parse = Some(NvStatus::OK);
                true
            }
            Err(rom_descriptors::Error::InvalidData(d)) => {
                state.tail.descriptor_diagnostic_1248 = d;
                state.diagnostics[0x26c] = d;
                result.observed.parse = Some(NvStatus(0x25));
                result.observed.primary_visible = false;
                false
            }
            Err(rom_descriptors::Error::Safety(e)) => {
                result.decision = Decision::Safety(Error::Bounds(e));
                return result;
            }
            Err(rom_descriptors::Error::Capacity) => {
                result.decision = Decision::Safety(Error::DescriptorCapacity);
                return result;
            }
        }
    };
    let force_gate = policy.platform_991 || policy.vbios_2c5 || state.source.gpu_929 != 0;
    // Original localflag55 is set1 regardless of the parser status. It is
    // supplied fallback presence, not validation success. The parser failure
    // still clears the object's current primary pointer/length (observed).
    if policy.legacy_90f && !force_gate {
        result.decision = Decision::Selected;
        return result;
    }
    let gate = match factory.verify_replacement(
        &data[..temporary.bytes],
        policy.packed_pci,
        policy.platform_92b,
        &mut state.tail.patch,
    ) {
        Ok(v) => v,
        Err(e) => {
            result.decision = Decision::Safety(Error::Bounds(e));
            return result;
        }
    };
    result.observed.replacement = Some(gate);
    result.decision = if gate == NvStatus::OK {
        Decision::Selected
    } else {
        Decision::Need(Next::Acpi {
            supplied_fallback: true,
        })
    };
    result
}
#[cfg(test)]
mod tests {
    extern crate std;
    use self::std::{cell::RefCell, rc::Rc, vec, vec::Vec};
    use super::*;
    struct Case {
        spec: [u32; 14],
        decision: u32,
        status: u32,
        bytes: usize,
        capacity: usize,
        digest: u64,
        normalize: u32,
        parse: u32,
        replacement: u32,
        diagnostic: u8,
        source: u8,
        bit: u32,
        primary: u32,
        dcb: u32,
        fd8: u32,
        gpu929: u8,
        initialized: u8,
        visible: bool,
        prehook: usize,
        alloc_count: usize,
        allocations: [usize; 2],
        fallback: bool,
    }
    include!("rom_acquire_vectors.rs");
    fn w16(b: &mut [u8], o: usize, v: u16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn w32(b: &mut [u8], o: usize, v: u32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    fn image(kind: u32) -> Option<Vec<u8>> {
        if kind == 0 {
            return None;
        }
        if kind == 1 {
            return Some(Vec::new());
        }
        let mut b = vec![0; if kind == 7 { 0x80001 } else { 512 }];
        w16(&mut b, 0, 0xaa55);
        w16(&mut b, 0x18, 0x40);
        w32(&mut b, 0x40, 0x52494350);
        w32(&mut b, 0x44, 0x1db510de);
        b[0x4f] = 3;
        b[0x50] = 1;
        b[0x55] = 0x80;
        if kind != 5 {
            b[0x80..0x8c].copy_from_slice(&[0xff, 0xb8, b'B', b'I', b'T', 0, 0, 0, 12, 8, 2, 0]);
            b[0x8b] = 0u8.wrapping_sub(b[0x80..0x8b].iter().fold(0u8, |s, v| s.wrapping_add(*v)));
            b[0x8c..0x90].copy_from_slice(&[b'B', 1, 22, 0]);
            w32(&mut b, 0x90, 0x100);
            b[0x94..0x98].copy_from_slice(&[b'i', 1, 11, 0]);
            w32(&mut b, 0x98, 0x180);
            w32(&mut b, 0x100, 0x12340001);
            w32(&mut b, 0x180, 0x12340002);
        }
        w16(&mut b, 0x36, 0x1a0);
        b[0x1a0..0x1a4].copy_from_slice(&[0x40, 23, 5, 8]);
        w32(
            &mut b,
            0x1a6,
            if kind == 4 { 0x12345678 } else { 0x4edcbdcb },
        );
        if kind == 6 {
            w16(&mut b, 0, 0x1234);
        }
        b[511] = 0u8
            .wrapping_sub(b[..511].iter().fold(0u8, |s, v| s.wrapping_add(*v)))
            .wrapping_add(u8::from(kind == 3));
        if kind == 8 || kind == 9 {
            let mut prefix = vec![0; 16];
            w32(&mut prefix, 0, 0x4947564e);
            w32(&mut prefix, 4, 0x80100);
            w32(&mut prefix, 12, 16);
            prefix.extend_from_slice(&b);
            b = prefix;
            if kind == 9 {
                w16(&mut b, 16, 0x1234);
            }
        }
        Some(b)
    }
    #[derive(Default)]
    struct Stats {
        requests: Vec<usize>,
        live: usize,
        freed: usize,
    }
    struct Memory {
        stats: Rc<RefCell<Stats>>,
        fail: usize,
    }
    impl Storage for Memory {
        type Buffer = Vec<u8>;
        fn allocate(&mut self, n: usize) -> Result<Vec<u8>, NvStatus> {
            let mut stats = self.stats.borrow_mut();
            stats.requests.push(n);
            if self.fail != 0 && stats.requests.len() == self.fail {
                return Err(NvStatus(0x51));
            }
            stats.live += 1;
            Ok(vec![0; n])
        }
        fn free(&mut self, _: Vec<u8>) {
            let mut s = self.stats.borrow_mut();
            s.live -= 1;
            s.freed += 1;
        }
    }
    struct Boot(u32);
    impl RegisterIo for Boot {
        fn read32(&mut self, o: u32) -> Result<u32, NvStatus> {
            assert_eq!(o, 0x1580);
            Ok(self.0)
        }
        fn write32(&mut self, _: u32, _: u32) -> Result<(), NvStatus> {
            panic!("no register writes")
        }
    }
    fn binding() -> rom_source::Selection {
        rom_source::Selection::select(0x14, 0, super::super::RuntimeVariant::PfMonolithic).unwrap()
    }
    fn factory() -> Gv100PfFactory {
        Gv100PfFactory::select(0x14, 0, super::super::RuntimeVariant::PfMonolithic).unwrap()
    }
    fn digest(data: &[u8]) -> u64 {
        data.iter().fold(0xcbf29ce484222325, |s, v| {
            (s ^ u64::from(*v)).wrapping_mul(0x100000001b3)
        })
    }
    #[test]
    fn full_original_supplied_prefix_priority_status_mutation_and_ownership_match() {
        for (index, c) in ACQUIRE_CASES.iter().enumerate() {
            let p = c.spec;
            let policy = Policy {
                pmu_present: p[0] != 0,
                image_already_owned: p[1] != 0,
                platform_994: p[4] != 0,
                legacy_90f: p[5] != 0,
                platform_991: p[6] != 0,
                vbios_2c5: p[7] != 0,
                platform_92b: p[8] != 0,
                vbios_2c7: p[9] != 0,
                packed_pci: 0x1db510de,
            };
            let mut state = State::<4> {
                source: rom_source::State {
                    initialized_1728: p[2] != 0,
                    gpu_929: p[3] as u8,
                },
                ..Default::default()
            };
            state.tail.patch.primary_510 = 0xaabbccdd;
            state.tail.patch.dcb_17c = 0x11223344;
            if p[12] != 0 {
                let mut previous = image(2).unwrap();
                previous.resize(1024, 0);
                previous[0x50] = 2;
                previous[1023] =
                    0u8.wrapping_sub(previous[..1023].iter().fold(0u8, |s, v| s.wrapping_add(*v)));
                state.tail.descriptors =
                    Some(rom_descriptors::parse_owned_gv100(&previous).unwrap());
            }
            let data = image(p[10]);
            let stats = Rc::new(RefCell::new(Stats::default()));
            let attempt = supplied(
                binding(),
                factory(),
                policy,
                &mut state,
                data.as_deref(),
                Memory {
                    stats: stats.clone(),
                    fail: p[11] as usize,
                },
                &mut Boot(p[13]),
                None::<rom_source::Display<Boot>>,
            );
            let decision = match attempt.decision() {
                Decision::AlreadyOwned => 0,
                Decision::Selected => 1,
                Decision::Need(Next::RegistryBlob) => 2,
                Decision::Need(Next::GpuDescriptorParse) => 3,
                Decision::Need(Next::CacheLookup) => 4,
                Decision::Need(Next::Acpi { .. }) => 5,
                Decision::Status(_) => 7,
                other => panic!("case {index} unexpected {other:?}"),
            };
            assert_eq!(decision, c.decision, "case {index} {:?}", c.spec);
            if let Decision::Status(status) = attempt.decision() {
                assert_eq!(status.0, c.status);
            }
            if let Decision::Need(Next::Acpi { supplied_fallback }) = attempt.decision() {
                assert_eq!(supplied_fallback, c.fallback);
            }
            let observed = attempt.observed();
            assert_eq!(
                (
                    observed.normalize.map_or(u32::MAX, |s| s.0),
                    observed.parse.map_or(u32::MAX, |s| s.0),
                    observed.replacement.map_or(u32::MAX, |s| s.0)
                ),
                (c.normalize, c.parse, c.replacement),
                "case {index} stages"
            );
            assert_eq!(
                observed.primary_visible, c.visible,
                "case {index} primary pointer"
            );
            assert_eq!(usize::from(observed.prehook_executed), c.prehook);
            assert_eq!(
                (
                    state.source.gpu_929,
                    u8::from(state.source.initialized_1728)
                ),
                (c.gpu929, c.initialized),
                "case {index} source init"
            );
            assert_eq!(
                (
                    state.tail.patch.bit_offset_2f8,
                    state.tail.patch.primary_510,
                    state.tail.patch.dcb_17c,
                    state.tail.fd8
                ),
                (c.bit, c.primary, c.dcb, c.fd8),
                "case {index} metadata"
            );
            assert_eq!(
                (state.diagnostics[0], state.diagnostics[0x26c]),
                (c.source, c.diagnostic),
                "case {index} diagnostics"
            );
            for i in 0..7 {
                assert_eq!(state.diagnostics[4 + i * 0x58], 0x34);
            }
            let bytes = attempt.temporary().and_then(|t| t.bytes()).unwrap_or(&[]);
            assert_eq!(
                (
                    bytes.len(),
                    attempt.temporary().map_or(0, |t| t.capacity()),
                    digest(bytes)
                ),
                (c.bytes, c.capacity, c.digest),
                "case {index} bytes"
            );
            assert_eq!(
                stats.borrow().requests,
                &c.allocations[..c.alloc_count],
                "case {index} allocations"
            );
            if c.decision == 1 {
                let selected = attempt.into_selected().ok().unwrap();
                assert_eq!(selected.into_temporary().bytes().unwrap().len(), c.bytes);
            } else {
                drop(attempt.into_selected().err().unwrap());
            }
            assert_eq!(
                stats.borrow().live,
                0,
                "case {index} every temporary reclaimed"
            );
        }
    }
    #[test]
    fn explicit_storage_bounds_and_source_failure_retain_no_false_winner() {
        struct Bad;
        impl Storage for Bad {
            type Buffer = Vec<u8>;
            fn allocate(&mut self, _: usize) -> Result<Vec<u8>, NvStatus> {
                Ok(vec![0; 1])
            }
            fn free(&mut self, _: Vec<u8>) {}
        }
        let mut state = State::<1>::default();
        let a = supplied(
            binding(),
            factory(),
            Policy::default(),
            &mut state,
            None,
            Bad,
            &mut Boot(0),
            None::<rom_source::Display<Boot>>,
        );
        assert_eq!(a.decision(), Decision::Safety(Error::StorageBounds));
        assert!(a.into_selected().is_err());
        struct Fail;
        impl RegisterIo for Fail {
            fn read32(&mut self, _: u32) -> Result<u32, NvStatus> {
                Err(NvStatus(0x40))
            }
            fn write32(&mut self, _: u32, _: u32) -> Result<(), NvStatus> {
                panic!()
            }
        }
        let stats = Rc::new(RefCell::new(Stats::default()));
        let mut state = State::<1>::default();
        let a = supplied(
            binding(),
            factory(),
            Policy::default(),
            &mut state,
            None,
            Memory {
                stats: stats.clone(),
                fail: 0,
            },
            &mut Fail,
            None::<rom_source::Display<Fail>>,
        );
        assert_eq!(
            a.decision(),
            Decision::Safety(Error::Source(rom_source::Error::Register(NvStatus(0x40))))
        );
        assert!(!state.source.initialized_1728);
        assert!(stats.borrow().requests.is_empty());
        assert!(a.into_selected().is_err());
    }
}
