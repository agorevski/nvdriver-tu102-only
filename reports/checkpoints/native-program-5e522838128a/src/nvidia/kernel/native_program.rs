//! Populate an unpublished SYS-memory VM with the native acceptance program.
//! This performs CPU writes only. It does not initialize GR, publish a FIFO,
//! freeze backing, or authorize a doorbell write.
use crate::small_vm::{self, Role, SmallVm};
use core::num::NonZeroU32;
use nv_rs_core::{
    channels::{EncodeError, GpEntry, HostFormat},
    compute::gv100::{self, Bindings, Validated},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Memory(small_vm::Error),
    Layout(gv100::Error),
    Packet(EncodeError),
}
impl From<small_vm::Error> for Error {
    fn from(error: small_vm::Error) -> Self {
        Self::Memory(error)
    }
}

/// Metadata only, tied to no hardware readiness or ownership capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgramInfo {
    pub pushbuffer_bytes: u32,
    pub initial_gp_put: u32,
    pub completion_payload: NonZeroU32,
    pub seed: u32,
}

/// Caller must still retain the actual VM and initialize all hardware owners.
/// On a write failure the VM remains owned and unpublished. Retry or close it;
/// a partial write must never be treated as a prepared submission.
pub fn populate(
    vm: &mut SmallVm,
    seed: u32,
    payload: NonZeroU32,
    subchannel: u8,
) -> Result<ProgramInfo, Error> {
    let mut completion = [0; 4];
    vm.read_buffer(Role::Completion, 0, &mut completion)?;
    if completion != [0; 4] {
        return Err(Error::Memory(small_vm::Error::State));
    }
    let binding = Bindings {
        code: vm.gpu_va(Role::Code)?,
        constants: vm.gpu_va(Role::Constants)?,
        output: vm.gpu_va(Role::Output)?,
        qmd: vm.gpu_va(Role::Qmd)?,
        completion: vm.gpu_va(Role::Completion)?,
    }
    .validate()
    .map_err(Error::Layout)?;
    // Validate the packet and GPFIFO before modifying memory. GV100 uses the
    // pre-Turing host entry format; the hardware class header sets PRIV=1.
    let mut pushbuffer = [0; gv100::PUSH_WORDS];
    gv100::write_pushbuffer(&mut pushbuffer, binding, subchannel).map_err(Error::Packet)?;
    let bytes = (gv100::PUSH_WORDS * 4) as u32;
    let entry = GpEntry::encode(
        HostFormat::MaxwellKernel,
        vm.gpu_va(Role::Pushbuffer)?,
        bytes,
        false,
    )
    .map_err(Error::Packet)?;
    vm.write_buffer(Role::Code, 0, gv100::CODE)?;
    constants(vm, binding, seed)?;
    qmd(vm, binding, payload)?;
    for index in 0..gv100::OUTPUT_WORDS {
        vm.write_buffer(
            Role::Output,
            (index * 4) as u64,
            &0xaaaa_aaaau32.to_le_bytes(),
        )?;
    }
    write_words(vm, Role::Pushbuffer, &pushbuffer)?;
    vm.write_buffer(Role::Gpfifo, 0, &entry.to_le_bytes())?;
    Ok(ProgramInfo {
        pushbuffer_bytes: bytes,
        initial_gp_put: 1,
        completion_payload: payload,
        seed,
    })
}

// Separate bounded frames, using exact production flags. Never create a whole
// page or all descriptor buffers as a single kernel-stack temporary.
#[inline(never)]
fn constants(vm: &mut SmallVm, binding: Validated, seed: u32) -> Result<(), Error> {
    let mut words: [u32; gv100::CONSTANT_WORDS] =
        core::array::from_fn(|_| core::hint::black_box(0));
    gv100::write_constants(&mut words, binding, seed);
    write_words(vm, Role::Constants, &words)
}
#[inline(never)]
fn qmd(vm: &mut SmallVm, binding: Validated, payload: NonZeroU32) -> Result<(), Error> {
    let mut words: [u32; gv100::QMD_WORDS] = core::array::from_fn(|_| core::hint::black_box(0));
    gv100::write_qmd(&mut words, binding, payload);
    write_words(vm, Role::Qmd, &words)
}
fn write_words(vm: &mut SmallVm, role: Role, words: &[u32]) -> Result<(), Error> {
    for (index, word) in words.iter().enumerate() {
        vm.write_buffer(role, (index * 4) as u64, &word.to_le_bytes())?;
    }
    Ok(())
}
