//! Operation-scoped clock software-object transport. Every image and provider
//! is retained by ClockStore; only this scoped view borrows the register guard.
use crate::gpu::{GpuLease, LockedGpuRegisters};
use core::num::{NonZeroU32, NonZeroU64};
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::{
    clock_factory::RegistryValue,
    clock_inputs::{CacheServices, ObjectOwner, PartitionIo, PartitionOwners},
    clock_level::{Images, Io},
    clock_level_memory::{Memory, Role},
    clock_registry::Policy,
    gv100::power::FusePolicy,
    registers::RegisterIo,
};
const INVALID: NvStatus = NvStatus(0x40);
/// # Safety
/// Providers own independently constructed Rust HAL/registry/diagnostic state
/// for the retained GPU; no original-driver heap or native C++ owner is used.
/// They must not invent absent facts, reacquire the already-held operation
/// mutex, escape borrowed memory/registers, sleep while holding an IRQ lock,
/// unwind, or change the caller's process/IRQ context. Their destructor runs
/// before GPU/module release and must preserve that execution context.
/// FUSE routing and access/power guards must be resolved for the actual owner;
/// a nonzero image method identity alone does not establish those prerequisites.
pub unsafe trait Providers: 'static {
    fn owner_key(&self) -> NonZeroU32;
    fn matches_gpu(&self, gpu: &GpuLease) -> bool;
    fn fuse_query_118(
        &mut self,
        memory: &mut Memory<'_, '_>,
        registers: &mut LockedGpuRegisters,
        gpu: u64,
        fuse: ObjectOwner,
        method: u64,
        key: u32,
    ) -> Result<FusePolicy, NvStatus>;
    fn memory_engine_mask_8c0(
        &mut self,
        memory: &mut Memory<'_, '_>,
        registers: &mut LockedGpuRegisters,
        gpu: u64,
        memory_system: ObjectOwner,
        method: u64,
    ) -> Result<u64, NvStatus>;
    fn rm_clk2_enable(
        &mut self,
        memory: &mut Memory<'_, '_>,
        gpu: u64,
    ) -> Result<RegistryValue, NvStatus>;
    fn log_047868(&mut self, memory: &mut Memory<'_, '_>, args: &[u64]) -> Result<(), NvStatus>;
    fn log_047869(&mut self, memory: &mut Memory<'_, '_>, args: &[u64]) -> Result<(), NvStatus>;
    fn diagnostic_046745(&mut self, memory: &mut Memory<'_, '_>, site: u32)
        -> Result<(), NvStatus>;
    fn diagnostic_046747(
        &mut self,
        memory: &mut Memory<'_, '_>,
        status: NvStatus,
        site: u32,
    ) -> Result<(), NvStatus>;
    fn clock_assert_020158(&mut self, memory: &mut Memory<'_, '_>) -> Result<(), NvStatus>;
}
pub(super) struct Transport<'a, 'regions, 'images, P: Providers> {
    pub memory: Memory<'regions, 'images>,
    pub providers: &'a mut P,
    pub registers: &'a mut LockedGpuRegisters,
    pub gpu: u64,
    pub errno: Option<i32>,
}
impl<P: Providers> PartitionIo for Transport<'_, '_, '_, P> {
    fn gpu_owner(&self) -> NonZeroU32 {
        self.memory.owner()
    }
    fn fuse_query_118(&mut self, fuse: ObjectOwner, key: u32) -> Result<FusePolicy, NvStatus> {
        if fuse.gpu != self.memory.owner() {
            return Err(INVALID);
        }
        self.memory
            .validate_region(fuse.identity.get(), 0x120, Role::Other, false)?;
        let method = self.memory.load(fuse.identity.get() + 0x118, 64)?;
        if method == 0 {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        self.providers.fuse_query_118(
            &mut self.memory,
            self.registers,
            self.gpu,
            fuse,
            method,
            key,
        )
    }
    fn bus_count_664(&mut self, bus: ObjectOwner) -> Result<u32, NvStatus> {
        if bus.gpu != self.memory.owner() {
            return Err(INVALID);
        }
        self.memory
            .validate_region(bus.identity.get(), 0x668, Role::Other, false)?;
        Ok(self.memory.load(bus.identity.get() + 0x664, 32)? as u32)
    }
    fn query_failure_diagnostic(&mut self, status: NvStatus) -> Result<(), NvStatus> {
        self.providers.log_047869(
            &mut self.memory,
            &[0xe461ce3, 0x3e1000, u64::from(status.0)],
        )?;
        self.providers
            .diagnostic_046747(&mut self.memory, status, 0x3e)
    }
    fn zero_count_diagnostic(&mut self) -> Result<(), NvStatus> {
        self.providers
            .log_047869(&mut self.memory, &[0xe461ce3, 0x450000])?;
        self.providers.diagnostic_046745(&mut self.memory, 0x45)
    }
}
impl<P: Providers> CacheServices for Transport<'_, '_, '_, P> {
    fn capture_partition_owners(&mut self) -> Result<PartitionOwners, NvStatus> {
        let key = self.memory.owner();
        let fuse = self.memory.load(self.gpu + 0x1e78, 64)?;
        let bus = self.memory.load(self.gpu + 0x1f78, 64)?;
        PartitionOwners::bind(
            key,
            ObjectOwner {
                gpu: key,
                identity: NonZeroU64::new(fuse).ok_or(INVALID)?,
            },
            ObjectOwner {
                gpu: key,
                identity: NonZeroU64::new(bus).ok_or(INVALID)?,
            },
        )
    }
    fn memory_engine_mask_8c0(&mut self) -> Result<u64, NvStatus> {
        let address = self.memory.load(self.gpu + 0x1ec0, 64)?;
        self.memory
            .validate_region(address, 0x8c8, Role::MemorySystem, false)?;
        let method = self.memory.load(address + 0x8c0, 64)?;
        if method == 0 {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        let owner = ObjectOwner {
            gpu: self.memory.owner(),
            identity: NonZeroU64::new(address).ok_or(INVALID)?,
        };
        self.providers.memory_engine_mask_8c0(
            &mut self.memory,
            self.registers,
            self.gpu,
            owner,
            method,
        )
    }
    fn cache_query_failure_diagnostic(&mut self, _status: NvStatus) -> Result<(), NvStatus> {
        self.providers
            .log_047869(&mut self.memory, &[0xe02019b, 0x2780000])?;
        self.providers.diagnostic_046745(&mut self.memory, 0x278)
    }
}
impl<P: Providers> RegisterIo for Transport<'_, '_, '_, P> {
    fn read32(&mut self, offset: u32) -> Result<u32, NvStatus> {
        // The selected complete020153 body reads exactly this strap offset.
        if offset != 0x101000 {
            return Err(NvStatus::NOT_SUPPORTED);
        }
        self.registers.read(offset).map_err(|error| {
            self.errno = Some(error);
            NvStatus::NOT_SUPPORTED
        })
    }
    fn write32(&mut self, _offset: u32, _value: u32) -> Result<(), NvStatus> {
        Err(NvStatus::NOT_SUPPORTED)
    }
}
impl<P: Providers> Io for Transport<'_, '_, '_, P> {
    fn validate_images(
        &mut self,
        images: Images,
        _level: nv_rs_core::gpu::clock_factory::Level,
    ) -> Result<(), NvStatus> {
        if self.providers.owner_key() != self.memory.owner() || images.gpu != self.gpu {
            return Err(INVALID);
        }
        self.memory
            .validate_region(images.gpu, 0x1f80, Role::Gpu, false)?;
        self.memory
            .validate_region(images.clock, 0x1304, Role::ClockManager, false)?;
        self.memory
            .validate_region(images.cache, 0x2a491, Role::Pool, true)?;
        self.memory
            .validate_region(images.level, 0x5370, Role::Pool, true)?;
        if let Some(parent) = images.parent {
            self.memory
                .validate_region(parent, 0x5370, Role::Pool, false)?;
        }
        let memory = self.memory.load(images.gpu + 0x1ec0, 64)?;
        self.memory
            .validate_region(memory, 0x4388, Role::MemorySystem, false)
    }
    fn load(&mut self, address: u64, width: u8) -> Result<u64, NvStatus> {
        self.memory.load(address, width)
    }
    fn store(&mut self, address: u64, width: u8, value: u64) -> Result<(), NvStatus> {
        self.memory.store(address, width, value)
    }
    fn table_lookup_020418(&mut self, clock: u64, index: u32) -> Result<Option<u64>, NvStatus> {
        self.memory
            .validate_region(clock, 0x818, Role::ClockManager, false)?;
        let offset = u64::from(index)
            .checked_mul(8)
            .and_then(|offset| offset.checked_add(0x810))
            .and_then(|offset| clock.checked_add(offset))
            .ok_or(INVALID)?;
        let mut pointer = self.memory.load(offset, 64)?;
        if pointer == 0 {
            pointer = self.memory.load(clock + 0x810, 64)?;
        }
        if pointer == 0 {
            self.providers
                .log_047869(&mut self.memory, &[0xe22393e, 0x41b1000, u64::from(index)])?;
            return Ok(None);
        }
        self.memory
            .validate_region(pointer, 1, Role::Table, false)?;
        Ok(Some(pointer))
    }
    fn log_047869(&mut self, args: &[u64]) -> Result<(), NvStatus> {
        self.providers.log_047869(&mut self.memory, args)
    }
    fn diagnostic_046745(&mut self, site: u32) -> Result<(), NvStatus> {
        self.providers.diagnostic_046745(&mut self.memory, site)
    }
    fn clock_assert_020158(&mut self) -> Result<(), NvStatus> {
        self.providers.clock_assert_020158(&mut self.memory)
    }
}
impl<P: Providers> Policy for Transport<'_, '_, '_, P> {
    fn rm_clk2_enable(&mut self, gpu: u64) -> Result<RegistryValue, NvStatus> {
        if gpu != self.gpu {
            return Err(INVALID);
        }
        self.providers.rm_clk2_enable(&mut self.memory, gpu)
    }
    fn log_047868(&mut self, args: &[u64]) -> Result<(), NvStatus> {
        self.providers.log_047868(&mut self.memory, args)
    }
}
