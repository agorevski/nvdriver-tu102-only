//! Reusable resource providers for the existing admitted split-RM route.
//! Defaults preserve current behaviour, not hardware admission or qualification.
use super::chip_arch::{primary_classes, ArchFamily, BootId};
use super::ga10x_gsp::main_ctx_buffer_size;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryKinds {
    Existing,
    GenericOnly,
}

impl MemoryKinds {
    pub const fn for_existing_boot(_boot: BootId) -> Self {
        Self::Existing
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GraphicsResources {
    pub default_context_sizes: [u64; 3],
    pub golden_classes: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextSizes {
    pub bytes: [u64; 3],
    /// Bit i indicates that slot i was reported by firmware, not a default.
    pub observed_mask: u8,
}

impl GraphicsResources {
    pub const fn default_context_sizes_for_boot(boot: BootId) -> [u64; 3] {
        match boot.arch_family() {
            Some(ArchFamily::Turing) => [0x18_0000, 0x1_0000, 0x5000],
            None => [0x19_6000, 0x1_1b00, 0x5000],
        }
    }

    /// Preserve the historical Rubin golden capture compatibility classes,
    /// separately from the primary class metadata.
    pub const fn golden_classes_for_boot(boot: BootId) -> (u32, u32) {
        match boot.arch_family() {
            Some(f) => {
                let classes = primary_classes(f, boot.implementation);
                (classes.channel as u32, classes.graphics as u32)
            }
            None => (0xc56f, 0xc797),
        }
    }

    pub const fn for_existing_boot(boot: BootId) -> Self {
        Self {
            default_context_sizes: Self::default_context_sizes_for_boot(boot),
            golden_classes: Self::golden_classes_for_boot(boot),
        }
    }

    pub const fn resolve_context_sizes(
        self,
        reported: [u32; 3],
        max_subctx: u32,
        per_subctx_header: bool,
    ) -> ContextSizes {
        Self::resolve_sizes(
            self.default_context_sizes,
            reported,
            max_subctx,
            per_subctx_header,
        )
    }

    pub const fn context_sizes_for_boot(
        boot: BootId,
        reported: [u32; 3],
        max_subctx: u32,
        per_subctx_header: bool,
    ) -> ContextSizes {
        Self::resolve_sizes(
            Self::default_context_sizes_for_boot(boot),
            reported,
            max_subctx,
            per_subctx_header,
        )
    }

    const fn resolve_sizes(
        defaults: [u64; 3],
        reported: [u32; 3],
        max_subctx: u32,
        per_subctx_header: bool,
    ) -> ContextSizes {
        let mut bytes = defaults;
        let mut observed_mask = 0;
        if reported[0] != 0 {
            bytes[0] = main_ctx_buffer_size(reported[0], max_subctx, per_subctx_header);
            observed_mask |= 1;
        }
        if reported[1] != 0 {
            bytes[1] = reported[1] as u64;
            observed_mask |= 2;
        }
        if reported[2] != 0 {
            bytes[2] = reported[2] as u64;
            observed_mask |= 4;
        }
        ContextSizes {
            bytes,
            observed_mask,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceProfile {
    pub graphics: GraphicsResources,
    pub memory_kinds: MemoryKinds,
}

impl ResourceProfile {
    /// Select independently reusable resource policies for an existing route.
    /// Golden capture deliberately retains its historical Rubin compatibility
    /// classes; these differ from the primary class metadata. Do not infer
    /// new hardware support from a fallback or a known family number.
    pub const fn for_existing_boot(boot: BootId) -> Self {
        Self {
            graphics: GraphicsResources::for_existing_boot(boot),
            memory_kinds: MemoryKinds::for_existing_boot(boot),
        }
    }
}
