//! Actual supplied-image source acquisition with retained GPU/CPU ownership.
use crate::{gpu::GpuLease, rom::OwnedCandidate, rom_cache::LinuxRomStorage};
use nv_rs_abi::NvStatus;
use nv_rs_core::gpu::{
    registers::RegisterIo, rom_acquire, rom_dcb_factory::Gv100PfFactory, rom_source, RuntimeVariant,
};
#[must_use = "retain the candidate and owning GPU while resolving the reported next source"]
pub struct Attempt {
    // Temporary storage must drop before its module-owning GPU token.
    core: rom_acquire::Attempt<LinuxRomStorage>,
    gpu: GpuLease,
}
#[must_use = "a selected source still requires complete tail/cache/FW construction"]
pub struct SuppliedCandidate {
    temporary: rom_acquire::Temporary<LinuxRomStorage>,
    gpu: GpuLease,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable(i32),
    Factory(NvStatus),
    Removed(i32),
}
pub struct Failure {
    pub error: Error,
    pub owner: Option<Attempt>,
}
impl Attempt {
    /// # Safety
    /// Sourcepolicy/PMU presence/existing-image facts, runtime and metadata are
    /// from this GPU's actual serialized owning source factory. Display's
    /// object/child/interface route is owned and synchronized through this call.
    /// The supplied bytes are the actual constructor input (not a later source
    /// substituted ahead of registry/platform priority). No winner is inferred
    /// from a raw snapshot. Full tail and consumers remain separate obligations.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn supplied<const N: usize, D: RegisterIo>(
        owner: &GpuLease,
        runtime: RuntimeVariant,
        policy: rom_acquire::Policy,
        state: &mut rom_acquire::State<N>,
        provided: Option<&[u8]>,
        display: Option<rom_source::Display<'_, D>>,
    ) -> Result<Self, Failure> {
        let gpu = owner.try_clone().map_err(|error| Failure {
            error: Error::Unavailable(error),
            owner: None,
        })?;
        let mut boot = gpu.lock_register_io().map_err(|error| Failure {
            error: Error::Unavailable(error),
            owner: None,
        })?;
        let (architecture, implementation) = gpu.identity().map_err(|error| Failure {
            error: Error::Unavailable(error),
            owner: None,
        })?;
        let binding = rom_source::Selection::select(architecture, implementation, runtime)
            .map_err(|status| Failure {
                error: Error::Factory(status),
                owner: None,
            })?;
        let factory =
            Gv100PfFactory::select(architecture, implementation, runtime).map_err(|status| {
                Failure {
                    error: Error::Factory(status),
                    owner: None,
                }
            })?;
        let core = rom_acquire::supplied(
            binding,
            factory,
            policy,
            state,
            provided,
            LinuxRomStorage,
            &mut boot,
            display,
        );
        let available = gpu.identity();
        drop(boot);
        let attempt = Self { core, gpu };
        if let Err(error) = available {
            return Err(Failure {
                error: Error::Removed(error),
                owner: Some(attempt),
            });
        }
        Ok(attempt)
    }
    pub fn decision(&self) -> rom_acquire::Decision {
        self.core.decision()
    }
    pub fn observed(&self) -> rom_acquire::Observed {
        self.core.observed()
    }
    pub fn temporary_bytes(&self) -> Result<Option<&[u8]>, i32> {
        self.gpu.identity()?;
        Ok(self.core.temporary().and_then(|t| t.bytes()))
    }
    pub fn into_selected(self) -> Result<SuppliedCandidate, Self> {
        let Self { core, gpu } = self;
        match core.into_selected() {
            Ok(selected) => Ok(SuppliedCandidate {
                temporary: selected.into_temporary(),
                gpu,
            }),
            Err(core) => Err(Self { core, gpu }),
        }
    }
}
impl SuppliedCandidate {
    pub fn bytes(&self) -> Result<&[u8], i32> {
        self.gpu.identity()?;
        self.temporary.bytes().ok_or(-5)
    }
    pub fn capacity(&self) -> usize {
        self.temporary.capacity()
    }
    pub const fn source_id(&self) -> u8 {
        3
    }
}
unsafe impl OwnedCandidate for SuppliedCandidate {
    fn clone_lifetime(&self) -> Result<GpuLease, i32> {
        self.gpu.try_clone()
    }
    fn bytes(&self) -> Result<&[u8], i32> {
        self.bytes()
    }
    fn with_tail_candidate<T>(
        &mut self,
        apply: impl FnOnce(&mut [u8], &mut usize) -> T,
    ) -> Result<T, i32> {
        self.gpu.identity()?;
        self.temporary.with_backing(apply).ok_or(-5)
    }
}
