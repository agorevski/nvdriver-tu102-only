//! Concrete Linux coherent system-memory instance block preparation.
//! This owner never installs a channel or performs VRAM/GPU TLB operations.
use crate::dma::LinuxDma;
use nv_rs_core::{
    dma::Manager,
    mmu::instance::{self, InstancePin, UnpublishedInstance, Update},
};
pub struct LinuxInstance {
    block: UnpublishedInstance<LinuxDma, 1>,
    closed: bool,
}
impl LinuxInstance {
    #[inline(always)]
    pub fn new(manager: Manager<LinuxDma, 1>) -> Self {
        Self {
            block: UnpublishedInstance::new(manager),
            closed: false,
        }
    }
    pub fn initialize(&mut self) -> Result<(), instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.initialize()
    }
    pub fn commit(&mut self, update: Update) -> Result<(), instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.commit(update)
    }
    pub fn commit_words(
        &mut self,
        words: &[nv_rs_core::mmu::ramin::Word],
    ) -> Result<(), instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.commit_words(words)
    }
    /// Pinned Nouveau v5.15 GV100 join plus exact580 GP100/GV100 PDB encodings.
    /// Only4K leaves are admitted by its enclosing small-page VM. No root or
    /// channel is installed; all writes target this unpublished coherent block.
    pub fn initialize_gv100_small_vm(
        &mut self,
        root_dma: u64,
        limit_exclusive: u64,
    ) -> Result<(), instance::Error> {
        use nv_rs_core::mmu::ramin::{
            self, Aperture, AtsDescriptor, BaseFeatures, RootDescriptor, Target, Word,
        };
        if limit_exclusive == 0 || limit_exclusive > 1u64 << 49 || limit_exclusive & 4095 != 0 {
            return Err(instance::Error::InvalidPatch);
        }
        let root = RootDescriptor {
            dma_address: root_dma,
            aperture: Aperture::SystemCoherent,
            volatile: true,
        };
        let features = BaseFeatures {
            version2: true,
            big_page_64k: true,
        };
        let base = ramin::encode_pdb(Some(root), Target::Base, false, features)
            .map_err(|_| instance::Error::InvalidPatch)?;
        self.commit(instance::Update {
            pdb: base,
            va_limit: Some(instance::VaLimit {
                offset: 0x208,
                value: limit_exclusive - 1,
            }),
            ats: Some(
                ramin::encode_ats_field(
                    Some(AtsDescriptor {
                        enabled: false,
                        pasid: 0,
                    }),
                    Target::Base,
                )
                .map_err(|_| instance::Error::InvalidPatch)?,
            ),
            magic: None,
        })?;
        for index in 0..64 {
            let target = Target::Subcontext(index);
            let pdb = ramin::encode_pdb(
                if index == 0 { Some(root) } else { None },
                target,
                false,
                features,
            )
            .map_err(|_| instance::Error::InvalidPatch)?;
            let ats = ramin::encode_ats_field(
                if index == 0 {
                    Some(AtsDescriptor {
                        enabled: false,
                        pasid: 0,
                    })
                } else {
                    None
                },
                target,
            )
            .map_err(|_| instance::Error::InvalidPatch)?;
            self.commit_words(&[pdb.high, pdb.low, ats])?;
        }
        self.commit_words(&[
            Word {
                offset: 0x298,
                value: 1,
            },
            Word {
                offset: 0x29c,
                value: 0,
            },
        ])
    }
    pub fn recover(&mut self) -> Result<(), instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.recover()
    }
    pub fn flush_system_memory(&mut self) -> Result<(), instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.flush_system_memory()
    }
    pub fn dma_address(&self) -> Result<u64, instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.dma_address()
    }
    pub fn read_unpublished(
        &mut self,
        offset: u64,
        bytes: &mut [u8],
    ) -> Result<(), instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.read_unpublished(offset, bytes)
    }
    pub fn freeze(&mut self) -> Result<InstancePin, instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.freeze()
    }
    /// # Safety
    /// Remove every GPU/channel reference and wait for all GPU work/instance
    /// fetches before thaw. A CPU full fence or DMA barrier is not GPU completion.
    pub unsafe fn thaw_after_gpu_quiescence(
        &mut self,
        pin: InstancePin,
    ) -> Result<(), (instance::Error, InstancePin)> {
        self.block.thaw_after_quiescence(pin)
    }
    pub fn close(&mut self) -> Result<(), instance::Error> {
        if self.closed {
            return Err(instance::Error::State);
        }
        self.block.drain()?;
        self.block
            .backend_mut_if_empty()?
            .close_in_place()
            .map_err(|e| instance::Error::Dma(nv_rs_core::dma::Error::Backend(e)))?;
        self.closed = true;
        Ok(())
    }
}
