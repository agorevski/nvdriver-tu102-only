//! Original006535/003332/037840 root register-aperture construction for the
//! selected normal-PCI registerAccessConstruct path. CPU ownership/metadata only;
//! every physical register operation still requires the real checked backend.
use core::num::{NonZeroU32, NonZeroU64};
use nv_rs_abi::NvStatus;
/// Validated image plan writes every byte into final CPU storage; no aggregate
/// return or large temporary is needed by the kernel owner.
pub struct PrimaryImage {
    base: NonZeroU64,
    gpu: NonZeroU64,
    mapping: NonZeroU64,
    length: NonZeroU32,
}
impl PrimaryImage {
    pub fn new(
        base: NonZeroU64,
        gpu: NonZeroU64,
        mapping: NonZeroU64,
        length: NonZeroU32,
    ) -> Result<Self, NvStatus> {
        base.get().checked_add(0x88).ok_or(NvStatus(0x40))?;
        Ok(Self {
            base,
            gpu,
            mapping,
            length,
        })
    }
    pub fn write(&self, mut word: impl FnMut(usize, u64)) {
        for offset in (0..0x88).step_by(8) {
            let value = match offset {
                0 => 0x05ec6da0,
                8 => 0x05ec6db8,
                0x10 => self.base.get() + 8,
                0x38 => 0x05ec6dd0,
                0x40 => self.base.get() + 0x38,
                0x48 => self.base.get() + 8,
                0x50 => self.base.get() + 0x38,
                0x58 => self.base.get(),
                0x60 => self.gpu.get(),
                0x70 => self.mapping.get(),
                0x80 => u64::from(self.length.get()),
                _ => 0,
            };
            word(offset, value);
        }
    }
}
