//! KernelBus InitLocked BAR2 bring-up as a register and PRAMIN sequence.
//!
//! This is the kernel half of the original InitLocked body 039592 from the
//! default PRAMIN window to the end of the BAR2 pattern test: BAR2 GPU address
//! space 039566 (page levels and instance block through the BAR0 window),
//! commit 039325 (bind 039307, page-level mapping, flush pointer 039577) and
//! the test 039656. `tools/check_gpu_bar2_setup_binary.py` runs those original
//! instructions; the ignored tests compare every access with it and with the
//! physical transcript of a Tesla V100.
//!
//! The same body runs on GP106 (chip HAL 0x20, Pascal) with one measured
//! difference: KernelBus+1c0 binds 039578 instead of the GV100 flush-pointer
//! setup 039577, so there is no bus-flush page in the BAR2 space and every
//! "flush after a mapping" is the register flush instead of a read of that
//! page. `FlushPointer` carries that decision explicitly and
//! `tools/gp106/bar2_setup.py` produced the GP106 oracle the tests replay.
//!
//! What the original takes from other subsystems is an input here: the range
//! limits, the reserved-memory base and the two framebuffer pages come from the
//! caller. The CPU objects of the original (walker state, descriptors, the
//! mapping cache) have no counterpart; only the device-visible effects are
//! produced. The caller must hold the GPU attached and out of reset, own the
//! framebuffer ranges named by the plan, and serialize every PRAMIN user.
use super::{bar2, pramin, Aperture, Architecture, Protection, Pte, K4};
use nv_rs_abi::NvStatus;

/// Status of an expired original timeout check.
pub const TIMEOUT: NvStatus = NvStatus(0x65);
/// Invalid and volatile: the sparse entry the format family holds for version 2.
pub const SPARSE_PTE: u64 = 8;
const PAGE: u64 = 0x1000;
const TABLE_SPAN: u64 = 1 << 21;
/// One lowest directory covers 512 MiB; larger spaces are outside this module.
const SINGLE_DIRECTORY: u64 = 1 << 29;

/// The four original polling loops. `line` is the value each passes to its
/// timeout check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Bind,
    Flush,
    InvalidateQueue,
    InvalidateAck,
}
impl Wait {
    pub const fn line(self) -> u32 {
        match self {
            Self::Bind => 0x15d8,
            Self::Flush => 0x2a3,
            Self::InvalidateQueue => 0xb2,
            Self::InvalidateAck => 0xdd,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// PRAMIN readback of the first pattern word.
    PraminStore,
    /// The same word after the level-2 cache service.
    PraminAfterEvict,
    /// A word written through BAR2 read through PRAMIN.
    Bar2ToPramin(u32),
    /// A word written through PRAMIN read through BAR2.
    PraminToBar2(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The inputs describe a layout this module does not implement.
    Unsupported,
    /// The inputs contradict each other.
    Layout,
    /// An address is outside the encodable range.
    Address,
    Register(NvStatus),
    Window(pramin::Error),
    /// A bind or flush loop saw its timeout expire.
    Timeout(Wait),
    /// An invalidate loop got a nonzero status from its timeout check.
    Wait(Wait, NvStatus),
    /// The pattern test failed; the test mapping was removed again.
    Verify(Check),
    /// The level-2 cache service failed; the test mapping was removed again.
    Cache(NvStatus),
}
/// The status the BAR1/BAR2 users of this module return for `error`: the
/// status a register, wait or cache step carried, [`TIMEOUT`] for an expired
/// loop, and an invalid argument for everything else.
pub fn status(error: Error) -> NvStatus {
    match error {
        Error::Register(status) | Error::Wait(_, status) | Error::Cache(status) => status,
        Error::Timeout(_) => TIMEOUT,
        _ => NvStatus::INVALID_ARGUMENT,
    }
}

impl From<pramin::Error> for Error {
    fn from(error: pramin::Error) -> Self {
        Self::Window(error)
    }
}

/// What the original reads from its engine objects before BAR2 setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inputs {
    /// KernelBus cpuVisibleLimit; the visible range starts at 0. 32 MiB - 1
    /// unless the BAR2 aperture size registry override of the public source is set.
    pub visible_limit: u64,
    /// KernelBus cpuInvisibleBase and cpuInvisibleLimit, computed by 039317
    /// from the fault-buffer and FIFO demand (`bar2::HiddenDemand`).
    pub hidden_base: u64,
    pub hidden_limit: u64,
    /// KernelBus rmApertureLimit: 16 MiB - 1 unless overridden.
    pub rm_aperture_limit: u64,
    /// MemoryManager rsvdMemoryBase (043997): start of the RM reserved region
    /// near the top of the framebuffer.
    pub reserved_base: u64,
    /// Window base 039592 selects first: framebuffer size minus 1 MiB on the
    /// path taken with the fixture and on the traced V100.
    pub default_window: u64,
    /// Framebuffer page 039577 allocates for flush reads through BAR2.
    pub flush_page: u64,
    /// Framebuffer page 039656 allocates for the pattern test.
    pub verify_page: u64,
}
impl Inputs {
    /// Ranges from the existing board plan; the remaining values are still inputs.
    pub fn from_board(
        board: &bar2::BoardPlan,
        rm_aperture_limit: u64,
        reserved_base: u64,
        default_window: u64,
        flush_page: u64,
        verify_page: u64,
    ) -> Result<Self, Error> {
        let visible = board.visible().ok_or(Error::Unsupported)?;
        if visible.start() != 0 || board.format().big_page_size() != 65536 {
            return Err(Error::Unsupported);
        }
        Ok(Self {
            visible_limit: visible.end_exclusive() - 1,
            hidden_base: board.hidden().start(),
            hidden_limit: board.hidden().end_exclusive() - 1,
            rm_aperture_limit,
            reserved_base,
            default_window,
            flush_page,
            verify_page,
        })
    }
}

/// Derived layout. Field meanings follow the original KernelBus members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    inputs: Inputs,
    va_limit: u64,
    directory_offset: u64,
    table_offset: u64,
    reserved_end_offset: u64,
    directory_count: u32,
    table_count: u32,
    table_bytes: u64,
    level_pages: u64,
    flush_pointer: FlushPointer,
}

fn directory_bytes(base: u64, limit: u64, shift: u8, entry: u64) -> u64 {
    let per = 1u64 << shift;
    let entries = (limit - (base & !(per - 1))).div_ceil(per);
    (entries * entry).next_multiple_of(PAGE)
}

/// Sizes of the BAR2 page levels: 039455 (VA limit), 039445 (directory
/// bytes, KernelBus+158) and 039447 (table bytes, KernelBus+150).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelSizes {
    pub va_limit: u64,
    /// Sum of the four directory levels, each rounded to pages.
    pub directory_bytes: u64,
    pub table_count: u64,
    /// Bytes of one table.
    pub table_bytes: u64,
    /// Bytes of all tables.
    pub tables_bytes: u64,
}

pub fn level_sizes(
    visible_limit: u64,
    hidden_base: u64,
    hidden_limit: u64,
) -> Result<LevelSizes, Error> {
    let page_aligned = |value: u64| value & (PAGE - 1) == 0;
    let visible_end = visible_limit.checked_add(1).ok_or(Error::Layout)?;
    let hidden_end = hidden_limit.checked_add(1).ok_or(Error::Layout)?;
    if visible_limit == 0 || !page_aligned(visible_end) {
        return Err(Error::Layout);
    }
    let hidden = hidden_limit != 0;
    if hidden
        && (!page_aligned(hidden_base)
            || !page_aligned(hidden_end)
            || hidden_limit <= hidden_base
            || hidden_base <= visible_limit)
    {
        return Err(Error::Layout);
    }
    let va_limit = if hidden { hidden_limit } else { visible_limit };
    if va_limit >= SINGLE_DIRECTORY {
        return Err(Error::Unsupported);
    }
    let contiguous = !hidden || visible_end == hidden_base;
    let mut directories = 0;
    for (shift, entry) in [(47u8, 8u64), (38, 8), (29, 8), (21, 16)] {
        let per = 1u64 << shift;
        directories += if contiguous || visible_limit & !(per - 1) == hidden_base & !(per - 1) {
            directory_bytes(0, va_limit, shift, entry)
        } else {
            directory_bytes(hidden_base, hidden_limit, shift, entry)
                + directory_bytes(0, visible_limit, shift, entry)
        };
    }
    let span = visible_end + if hidden { hidden_end - hidden_base } else { 0 };
    let table_count = span.div_ceil(TABLE_SPAN);
    let (table_bytes, tables_bytes) = if span < TABLE_SPAN {
        let bytes = span.div_ceil(PAGE) * 8;
        (bytes, bytes)
    } else {
        (PAGE, table_count * PAGE)
    };
    Ok(LevelSizes {
        va_limit,
        directory_bytes: directories,
        table_count,
        table_bytes,
        tables_bytes,
    })
}

/// Whether the chip's KernelBus binds a bus-flush pointer at `KernelBus+1c0`.
///
/// GV100 binds 039577 (`kbusSetupCpuPointerForBusFlush_GV100`): it allocates a
/// 4 KiB uncached framebuffer page and maps it into the BAR2 space, and every
/// later flush verifies through that page. GP106 binds 039578, which is
/// `return 0`: the BAR2 space has no flush page, nothing is mapped below the
/// page levels and the flushes are the register ones only. Measured by running
/// both original binders under `tools/gp106/bar2_setup.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlushPointer {
    Present,
    Absent,
}
impl FlushPointer {
    pub const fn present(self) -> bool {
        matches!(self, Self::Present)
    }
}

impl Plan {
    /// Layout arithmetic of 039455 (VA limit), 039445 (directories), 039447
    /// (tables) and 044075 (placement behind the two instance blocks that
    /// 044065 puts at offsets 0 and 0x1000 of reserved memory).
    pub fn new(inputs: Inputs) -> Result<Self, Error> {
        Self::build(inputs, FlushPointer::Present)
    }
    /// The same layout for a chip whose bus-flush pointer binding is `pointer`.
    /// Only `FlushPointer::present` decides whether `Inputs::flush_page` is
    /// used, so the GV100 plan is unchanged by construction.
    pub fn build(inputs: Inputs, pointer: FlushPointer) -> Result<Self, Error> {
        let i = inputs;
        let page_aligned = |value: u64| value & (PAGE - 1) == 0;
        let rm_end = i.rm_aperture_limit.checked_add(1).ok_or(Error::Layout)?;
        if !page_aligned(rm_end)
            || !page_aligned(i.reserved_base)
            || (pointer.present() && !page_aligned(i.flush_page))
            || !page_aligned(i.verify_page)
            || i.default_window & 0xffff != 0
        {
            return Err(Error::Layout);
        }
        if i.rm_aperture_limit > i.visible_limit {
            return Err(Error::Layout);
        }
        let levels = level_sizes(i.visible_limit, i.hidden_base, i.hidden_limit)?;
        let (va_limit, directories, table_count, table_bytes, tables) = (
            levels.va_limit,
            levels.directory_bytes,
            levels.table_count,
            levels.table_bytes,
            levels.tables_bytes,
        );
        let directory_offset = 0x2000;
        let table_offset = (directory_offset + directories).next_multiple_of(PAGE);
        let reserved_end_offset = (table_offset + tables).next_multiple_of(PAGE);
        let plan = Self {
            inputs,
            va_limit,
            directory_offset,
            table_offset,
            reserved_end_offset,
            directory_count: (directories / PAGE) as u32,
            table_count: table_count as u32,
            table_bytes,
            level_pages: (directories + tables).div_ceil(PAGE),
            flush_pointer: pointer,
        };
        let last = plan.table_index(va_limit >> 21).ok_or(Error::Layout)?;
        let used = last.max(
            plan.table_index(i.visible_limit >> 21)
                .ok_or(Error::Layout)?,
        ) + 1;
        if used > table_count {
            return Err(Error::Unsupported);
        }
        let end = i
            .reserved_base
            .checked_add(reserved_end_offset)
            .ok_or(Error::Address)?;
        if end > 1 << 37
            || (pointer.present() && i.flush_page >= 1 << 37)
            || i.verify_page >= 1 << 37
        {
            return Err(Error::Address);
        }
        // Persistent mappings grow down from the page below the last one of the
        // RM aperture; the test page is the first one from the bottom. A chip
        // without a bus-flush pointer maps only the test page, so it needs one
        // page fewer below the page levels.
        let top = i.rm_aperture_limit + 1 - PAGE;
        let below = if pointer.present() { 2 * PAGE } else { PAGE };
        if plan.level_pages * PAGE + below > top {
            return Err(Error::Layout);
        }
        let overlaps = |page: u64| page + PAGE > i.reserved_base && page < end;
        if overlaps(i.verify_page)
            || (pointer.present() && (overlaps(i.flush_page) || i.flush_page == i.verify_page))
        {
            return Err(Error::Layout);
        }
        Ok(plan)
    }
    pub const fn inputs(&self) -> Inputs {
        self.inputs
    }
    /// Whether this plan maps a bus-flush page below the page levels.
    pub const fn flush_pointer(&self) -> FlushPointer {
        self.flush_pointer
    }
    pub const fn va_limit(&self) -> u64 {
        self.va_limit
    }
    /// BAR1 instance block slot; not written by this module.
    pub const fn bar1_instance_block(&self) -> u64 {
        self.inputs.reserved_base
    }
    pub const fn instance_block(&self) -> u64 {
        self.inputs.reserved_base + PAGE
    }
    pub const fn directory_offset(&self) -> u64 {
        self.directory_offset
    }
    pub const fn table_offset(&self) -> u64 {
        self.table_offset
    }
    pub const fn reserved_end_offset(&self) -> u64 {
        self.reserved_end_offset
    }
    /// Root directory; the next three pages hold the lower directories.
    pub const fn page_directory(&self) -> u64 {
        self.inputs.reserved_base + self.directory_offset
    }
    pub const fn page_tables(&self) -> u64 {
        self.inputs.reserved_base + self.table_offset
    }
    pub const fn directory_count(&self) -> u32 {
        self.directory_count
    }
    pub const fn table_count(&self) -> u32 {
        self.table_count
    }
    /// Pages of the page-level mapping (directories and tables).
    pub const fn level_pages(&self) -> u64 {
        self.level_pages
    }
    /// BAR2 offset where the page levels are mapped.
    pub const fn page_levels_va(&self) -> u64 {
        self.inputs.rm_aperture_limit + 1 - PAGE - self.level_pages * PAGE
    }
    /// BAR2 offset reserved for the bus-flush page when `FlushPointer::Present`.
    /// Callers supporting chips without a flush pointer should use `flush_pointer_va`.
    pub const fn flush_va(&self) -> u64 {
        self.page_levels_va() - PAGE
    }
    /// BAR2 offset of the bus-flush page, or `None` when `FlushPointer::Absent`.
    pub const fn flush_pointer_va(&self) -> Option<u64> {
        if self.flush_pointer.present() {
            Some(self.flush_va())
        } else {
            None
        }
    }
    pub const fn verify_va(&self) -> u64 {
        0
    }
    /// BAR2 bytes the caller must map before `commit`.
    pub const fn bar2_mapping_bytes(&self) -> u64 {
        self.inputs.rm_aperture_limit + 1
    }
    fn hidden(&self) -> Option<(u64, u64)> {
        (self.inputs.hidden_limit != 0)
            .then_some((self.inputs.hidden_base, self.inputs.hidden_limit))
    }
    /// Allocation order of the walker: the visible range first, then the tables
    /// the hidden range adds.
    fn table_index(&self, slot: u64) -> Option<u64> {
        let visible_last = self.inputs.visible_limit >> 21;
        if slot <= visible_last {
            return Some(slot);
        }
        let (base, limit) = self.hidden()?;
        let first = base >> 21;
        if slot < first || slot > limit >> 21 {
            return None;
        }
        let shared = (visible_last + 1).saturating_sub(first);
        Some(visible_last + 1 + (slot - first) - shared)
    }
    fn table(&self, slot: u64) -> Option<u64> {
        Some(self.page_tables() + self.table_index(slot)? * self.table_bytes)
    }
    fn entry(&self, va: u64) -> Result<u64, Error> {
        Ok(self.table(va >> 21).ok_or(Error::Layout)? + super::leaf_entry_offset(va))
    }
    /// BAR2 offset of a page-level word once the levels are mapped.
    fn level_offset(&self, address: u64) -> u32 {
        (self.page_levels_va() + (address - self.page_directory())) as u32
    }
}

fn mapped_entry(page: u64) -> Result<u64, Error> {
    super::encode_pte(
        Architecture::Volta,
        Pte {
            address: page,
            aperture: Aperture::Video,
            protection: Protection::ReadWriteAtomic,
            cached: true,
            access_counters_disabled: false,
        },
        K4,
    )
    .map_err(|_| Error::Address)
}

/// What a later mapping through the bound BAR2 space needs from this module:
/// the BAR2 offset of the entry of `va`, the entry of a framebuffer page, a
/// directory entry, the two flushes and the BAR-space invalidate.
impl Plan {
    pub fn entry_offset(&self, va: u64) -> Result<u32, Error> {
        Ok(self.level_offset(self.entry(va)?))
    }
    /// VRAM physical address of the leaf PTE for `va`, usable via PRAMIN even after BAR2 CPU unmap.
    pub fn entry_vram_phys(&self, va: u64) -> Result<u64, Error> {
        self.entry(va)
    }
}
pub fn page_entry(page: u64) -> Result<u64, Error> {
    mapped_entry(page)
}
pub const fn directory_pointer(table: u64) -> u64 {
    ((table >> 12) << 8) | 2
}

#[cfg(test)]
#[path = "bar2_setup_tests.rs"]
mod tests;
