//! Actual Linux coherent DMA on EDU.
//! The synthetic GV100 probe identity admits CPU policy only. No GPU root,
//! runlist, GR context or doorbell is ever installed by this experiment.
use crate::{gpu::GpuLease, small_vm::*};
use core::{ffi::c_void, num::NonZeroU32};
unsafe extern "C" {
    fn fixture_small_vm_pte(address: u64, readonly: u32) -> u64;
}
pub unsafe fn run(lease: &GpuLease, pci: *mut c_void) -> i32 {
    unsafe {
        let mut checks = 0;
        macro_rules! check {
            ($value:expr) => {
                if !$value {
                    return -5;
                }
                checks += 1;
            };
        }
        macro_rules! value {
            ($result:expr) => {
                match $result {
                    Ok(value) => value,
                    Err(_) => return -5,
                }
            };
        }
        let cloned = value!(lease.try_clone());
        let mut vm = match SmallVm::prepare(
            cloned,
            pci,
            value!(Layout::from_base(0x100000)),
            Program {
                code: &[0x77; 256],
                constants: &[],
                output_initial: &[],
                qmd: &[],
            },
        ) {
            Ok(vm) => vm,
            Err(mut failure) => {
                if let Some(owner) = failure.owner.as_mut() {
                    let _ = owner.close();
                }
                return -5;
            }
        };
        check!(vm.phase() == Ok(Phase::Writable));
        check!(vm.matches_gpu(lease));
        let payload = NonZeroU32::new(0x654321).unwrap();
        let mut code = [0; 256];
        value!(vm.read_buffer(Role::Code, 0, &mut code));
        check!(code.iter().all(|&b| core::hint::black_box(b) == 0x77));
        for role in [
            Role::Code,
            Role::Constants,
            Role::Output,
            Role::Qmd,
            Role::Completion,
            Role::Pushbuffer,
            Role::Gpfifo,
        ] {
            let path = value!(vm.inspect_mapping(role));
            let dma = value!(vm.buffer_dma_address(role));
            let readonly = matches!(
                role,
                Role::Code | Role::Constants | Role::Pushbuffer | Role::Gpfifo
            );
            check!(path[4] == fixture_small_vm_pte(dma, u32::from(readonly)));
        }
        check!(value!(vm.instance_address()) & 4095 == 0);
        check!(value!(vm.root_address()) & 4095 == 0);
        check!(vm.freeze().is_ok());
        check!(vm.close() == Err(Error::State));
        check!(vm.completion_word(payload.get()) == Ok(0));
        check!(vm.output_word_after_release(payload.get(), 0) == Err(Error::State));
        // No address has been published to EDU or a NVIDIA device. This test's
        // quiescence argument is absence of any hardware publication, not polling.
        check!(vm.thaw_after_gpu_quiescence().is_ok());
        check!(vm.close().is_ok());
        check!(!lease.hardware_ready());
        checks
    }
}
