//! Actual coherent backing for unpublished 49-bit4KiB page-table trees.
//! No root programming or TLB completion is implemented by this wrapper.
use crate::dma::LinuxDma;
use nv_rs_core::{
    dma::Manager,
    mmu::{
        table_store::{self, TablePins, TableStore},
        Architecture, Pte,
    },
};
pub struct UnpublishedRoot<const N: usize> {
    tree: TableStore<LinuxDma, N>,
    closed: bool,
}
pub struct BuildFailure<const N: usize> {
    pub error: table_store::Error,
    pub root: UnpublishedRoot<N>,
}
pub struct CloseFailure<const N: usize> {
    pub error: table_store::Error,
    pub root: UnpublishedRoot<N>,
}
impl<const N: usize> UnpublishedRoot<N> {
    /// Construct directly into caller storage before initialize to avoid a large
    /// Result owner on small kernel stacks.
    #[inline(always)]
    pub fn uninitialized(
        manager: Manager<LinuxDma, N>,
        arch: Architecture,
        ats_enabled: bool,
    ) -> Self {
        Self {
            tree: TableStore::new_with_ats(manager, arch, ats_enabled),
            closed: false,
        }
    }
    pub fn initialize(&mut self) -> Result<(), table_store::Error> {
        if self.closed {
            return Err(table_store::Error::Busy);
        }
        self.tree.initialize()
    }
    pub fn drain_and_close(&mut self) -> Result<(), table_store::Error> {
        if self.closed {
            return Err(table_store::Error::Busy);
        }
        self.tree.drain()?;
        self.tree
            .backend_mut_if_empty()?
            .close_in_place()
            .map_err(|e| table_store::Error::Dma(nv_rs_core::dma::Error::Backend(e)))?;
        self.closed = true;
        Ok(())
    }
    /// Manager owns a LinuxDma context constructed from a valid owned PCI lease.
    /// Failure returns the root owner for retryable cleanup; nothing is leaked.
    #[allow(clippy::result_large_err)] // Failure returns the actual owned tree for retryable cleanup.
    pub fn build(
        manager: Manager<LinuxDma, N>,
        arch: Architecture,
        ats_enabled: bool,
    ) -> Result<Self, BuildFailure<N>> {
        let mut root = Self::uninitialized(manager, arch, ats_enabled);
        if let Err(error) = root.tree.set_ats_enabled(ats_enabled) {
            return Err(BuildFailure { error, root });
        }
        match root.tree.initialize() {
            Ok(()) => Ok(root),
            Err(error) => Err(BuildFailure { error, root }),
        }
    }
    pub fn dma_address(&self) -> Result<u64, table_store::Error> {
        self.tree.unpublished_root_address()
    }
    pub fn map_4k(&mut self, va: u64, pte: Pte) -> Result<(), table_store::Error> {
        self.tree.map_4k(va, pte)
    }
    pub fn sparsify_4k(&mut self, va: u64) -> Result<(), table_store::Error> {
        self.tree.sparsify_4k(va)
    }
    pub fn unmap_4k(&mut self, va: u64) -> Result<(), table_store::Error> {
        self.tree.unmap_4k(va)
    }
    pub fn inspect_4k(&mut self, va: u64) -> Result<[u64; 5], table_store::Error> {
        self.tree.inspect_4k(va)
    }
    pub fn inspect_addresses_4k(&mut self, va: u64) -> Result<[u64; 5], table_store::Error> {
        self.tree.inspect_addresses_4k(va)
    }
    pub fn recover(&mut self) -> Result<(), table_store::Error> {
        self.tree.recover()
    }
    pub fn freeze_retaining(
        &mut self,
        pins: &mut Option<TablePins<N>>,
    ) -> Result<(), table_store::Error> {
        if self.closed {
            return Err(table_store::Error::Busy);
        }
        self.tree.freeze_retaining(pins)
    }
    pub fn freeze(&mut self) -> Result<TablePins<N>, table_store::PinFailure<N>> {
        self.tree.freeze()
    }
    /// # Safety
    /// All GPU root references, page walks and in-flight work must be removed and
    /// completed before releasing these pins. A CPU fence alone is insufficient.
    pub unsafe fn thaw_after_gpu_quiescence(
        &mut self,
        pins: TablePins<N>,
    ) -> Result<(), table_store::PinFailure<N>> {
        self.tree.thaw(pins)
    }
    pub fn state(&self) -> table_store::State {
        self.tree.state()
    }
    pub fn table_count(&self) -> usize {
        self.tree.table_count()
    }
    #[allow(clippy::result_large_err)] // Keep the owning tree; no allocator is required for error paths.
    pub fn close(self) -> Result<LinuxDma, CloseFailure<N>> {
        match self.tree.shutdown() {
            Ok(b) => Ok(b),
            Err(e) => Err(CloseFailure {
                error: e.error,
                root: Self {
                    tree: e.store,
                    closed: false,
                },
            }),
        }
    }
}
