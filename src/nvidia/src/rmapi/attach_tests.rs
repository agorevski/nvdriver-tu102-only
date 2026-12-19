//! Attachment of GPUs to files as the id-info controls report it, on a two-TU102 machine.
use super::channel::NoEngine;
use super::client::{self, AttachedGpu, IdFlags, UserWrites};
use super::escape;
use super::gpu::GpuFacts;
use super::memory::NoOs;
use super::node::{Call, ControlNode, Step};
use super::server::Caller;
use super::system::{self, Gpu};
use nv_rs_abi::{CardInfo, PciInfo};
extern crate std;
use std::vec::Vec;

/// Two Quadro RTX 8000 boards (TU102, PCI 10de:1e30) on buses 0x1a and 0x1b, attached in
/// probe order.
fn tu102_machine(node: &mut ControlNode<16, 512>) {
    for (index, bus) in [0x1au8, 0x1b].into_iter().enumerate() {
        let gpu_id = u32::from(bus) << 8;
        node.gpus
            .add(Gpu {
                card: CardInfo {
                    valid: 0,
                    pci_info: PciInfo {
                        domain: 0,
                        bus,
                        slot: 0,
                        function: 0,
                        vendor_id: 0x10de,
                        device_id: 0x1e30,
                    },
                    gpu_id,
                    interrupt_line: 0xd3 + index as u16,
                    reg_address: 0xa900_0000 - ((index as u64) << 24),
                    reg_size: 0x100_0000,
                    fb_address: 0x3870_0000_0000 - ((index as u64) << 36),
                    fb_size: 0x10_0000_0000,
                    minor_number: index as u32,
                    dev_name: [0; 10],
                },
                extra: 0,
                excluded: false,
                attached: Some(AttachedGpu {
                    gpu_id,
                    gpu_instance: index as u32,
                    device_instance: index as u32,
                    subdevice_instance: 0,
                    board_id: gpu_id,
                    numa_id: client::INVALID_ID,
                    sli_status: 0x2000_0000,
                    flags: IdFlags {
                        bit4: true,
                        ..IdFlags::default()
                    },
                }),
                facts: Some(GpuFacts::new(0x1620_00a1, 0x1e30_10de, 0x129e_10de, 0xa1)),
                opens: 1,
            })
            .unwrap();
    }
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn set_word(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// One escape on a test node: (node, file owner, escape, escape block, parameters) -> return value.
type RunEscape<'a> =
    dyn FnMut(&mut ControlNode<16, 512>, u64, u32, &mut [u8], &mut [u8]) -> i32 + 'a;

/// IN_USE of the GPU id info follows `gpuIsInUse`: a file with the GPU attached (`NV_ESC_ATTACH_GPUS_TO_FD` ->
/// `nvidia_dev_get` -> `externalKernelClientCount`) holds it until that file is closed, before any device exists
/// (libcuda asks for the id info right after attaching; the stock 615 capture shows IN_USE set there).
#[test]
fn id_info_in_use_follows_attached_files() {
    let mut node = std::boxed::Box::new(ControlNode::<16, 512>::new());
    tu102_machine(&mut node);
    let mut os = NoOs;
    let mut engine = NoEngine;
    let caller = |owner| Caller {
        owner,
        pid: 0,
        admin: false,
        gpu_access: 0xff,
        pinned: false,
    };
    let mut run = |node: &mut ControlNode<16, 512>,
                   owner: u64,
                   escape_number: u32,
                   top: &mut [u8],
                   params: &mut [u8]| {
        let call = Call {
            caller: caller(owner),
            escape: escape_number,
            control_node: true,
        };
        let mut writes = UserWrites::default();
        let mut nested = Vec::new();
        match node.prepare(&call, top) {
            Step::Finish(result) => result,
            Step::Copy { len, .. } => node.execute_full(
                &mut os,
                &mut engine,
                &call,
                top,
                &mut params[..len],
                &mut nested,
                &mut writes,
            ),
        }
    };
    // a client of file 1
    let mut alloc = [0u8; 48];
    assert_eq!(run(&mut node, 1, escape::RM_ALLOC, &mut alloc, &mut []), 0);
    assert_eq!(word(&alloc, 40), 0);
    let client_handle = word(&alloc, 8);
    let id_info = |node: &mut ControlNode<16, 512>, run: &mut RunEscape<'_>, gpu_id: u32| {
        let mut params = [0u8; 32];
        set_word(&mut params, 0, gpu_id);
        let mut top = [0u8; 32];
        set_word(&mut top, 0, client_handle);
        set_word(&mut top, 4, client_handle);
        set_word(&mut top, 8, client::CMD_ID_INFO_V2);
        top[16..24].copy_from_slice(&0x1000u64.to_le_bytes());
        set_word(&mut top, 24, 32);
        assert_eq!(run(node, 1, escape::RM_CONTROL, &mut top, &mut params), 0);
        assert_eq!(word(&top, 28), 0);
        word(&params, 4) & 1
    };
    assert_eq!(id_info(&mut node, &mut run, 0x1b00), 0);
    // file 2 attaches the second GPU (0x1b00, instance 1)
    let mut attach = [0u8; 32 * 4];
    set_word(&mut attach, 0, 0x1b00);
    assert_eq!(
        run(
            &mut node,
            2,
            system::ESC_ATTACH_GPUS_TO_FD,
            &mut attach,
            &mut []
        ),
        0
    );
    assert_eq!(id_info(&mut node, &mut run, 0x1b00), 1);
    assert_eq!(id_info(&mut node, &mut run, 0x1a00), 0);
    // closing file 2 lets the GPU go
    node.close(2);
    assert_eq!(id_info(&mut node, &mut run, 0x1b00), 0);
    // a removed GPU leaves the files that attached it: a GPU added later under its id is not held by them
    let mut attach = [0u8; 32 * 4];
    set_word(&mut attach, 0, 0x1b00);
    assert_eq!(
        run(
            &mut node,
            3,
            system::ESC_ATTACH_GPUS_TO_FD,
            &mut attach,
            &mut []
        ),
        0
    );
    assert_eq!(id_info(&mut node, &mut run, 0x1b00), 1);
    node.forget_attachments(0x1b00);
    assert_eq!(id_info(&mut node, &mut run, 0x1b00), 0);
}
