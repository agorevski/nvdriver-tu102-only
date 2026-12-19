use crate::rmapi::abi;

#[test]
fn tables_are_sorted_for_the_binary_searches() {
    let t = abi::tables();
    assert!(t
        .methods
        .windows(2)
        .all(|w| (w[0].class, w[0].id) < (w[1].class, w[1].id)));
    assert!(t.ancestors.windows(2).all(|w| w[0].0 < w[1].0));
}

#[test]
fn gpu_id_info_of_a_lone_gsp_gpu() {
    // stock 615 on the RTX 4090: gpuFlags 9 (IN_USE | BOOT_MASTER) and sliStatus 0x41 once a client holds a device
    use crate::rmapi::client::{self, SystemView};
    use crate::rmapi::gpu::GpuFacts;
    use crate::rmapi::system::{Gpu, GpuTable};
    use nv_rs_abi::{CardInfo, PciInfo};
    let mut table = GpuTable::new();
    let mut facts = GpuFacts::new(0x1920_00a1, 0x2684_10de, 0, 0xa1);
    facts.primary_device = true;
    let card = CardInfo {
        valid: 0,
        pci_info: PciInfo {
            domain: 0,
            bus: 0xd,
            slot: 0,
            function: 0,
            vendor_id: 0x10de,
            device_id: 0x2684,
        },
        gpu_id: 0xd00,
        interrupt_line: 0,
        reg_address: 0,
        reg_size: 0,
        fb_address: 0,
        fb_size: 0,
        minor_number: 0,
        dev_name: [0; 10],
    };
    table
        .add(Gpu {
            card,
            extra: 0,
            excluded: false,
            attached: None,
            facts: Some(facts),
            opens: 0,
        })
        .unwrap();
    table.open(0).unwrap();
    let attached = table.attached(0).unwrap();
    assert_eq!(attached.sli_status, 0x41);
    assert_eq!(attached.flags.word(), 0x8);
    table.set_in_use(0xd00, true);
    let mut block = [0u8; 32];
    block[0..4].copy_from_slice(&0xd00u32.to_le_bytes());
    assert_eq!(
        client::id_info_v2(&table, &mut block),
        crate::rmapi::status::OK
    );
    assert_eq!(u32::from_le_bytes(block[4..8].try_into().unwrap()), 9);
    assert_eq!(u32::from_le_bytes(block[16..20].try_into().unwrap()), 0x41);
}

#[test]
fn gpu_id_info_mobile_flag_of_a_gsp_gpu() {
    // [O] stock 580.178.04 on the AD106M laptop (R13): gpuFlags 0x5 (IN_USE | MOBILE) in 0x202 and 0x205.
    // MOBILE is `bIsMobile` of the GSP-RM static config (`PDB_PROP_GPU_IS_MOBILE`, GPU+0x94c).
    use crate::rmapi::client;
    use crate::rmapi::gpu::GpuFacts;
    use crate::rmapi::system::{Gpu, GpuTable};
    use nv_rs_abi::{CardInfo, PciInfo};
    let card = CardInfo {
        valid: 0,
        pci_info: PciInfo {
            domain: 0,
            bus: 1,
            slot: 0,
            function: 0,
            vendor_id: 0x10de,
            device_id: 0x28a0,
        },
        gpu_id: 0x100,
        interrupt_line: 0,
        reg_address: 0,
        reg_size: 0,
        fb_address: 0,
        fb_size: 0,
        minor_number: 0,
        dev_name: [0; 10],
    };
    let ask = |table: &GpuTable| {
        let mut v2 = [0u8; 32];
        v2[0..4].copy_from_slice(&0x100u32.to_le_bytes());
        assert_eq!(client::id_info_v2(table, &mut v2), crate::rmapi::status::OK);
        let mut v1 = [0u8; 40];
        v1[0..4].copy_from_slice(&0x100u32.to_le_bytes());
        assert_eq!(client::id_info(table, &mut v1), crate::rmapi::status::OK);
        let flags = |b: &[u8]| u32::from_le_bytes(b[4..8].try_into().unwrap());
        assert_eq!(flags(&v2), flags(&v1));
        flags(&v2)
    };
    let build = |mobile: bool| {
        let mut table = GpuTable::new();
        let mut facts = GpuFacts::new(0x1920_00a1, 0x28a0_10de, 0, 0xa1);
        facts.mobile = mobile;
        table
            .add(Gpu {
                card,
                extra: 0,
                excluded: false,
                attached: None,
                facts: Some(facts),
                opens: 0,
            })
            .unwrap();
        table.open(0).unwrap();
        table
    };
    let mut table = build(true);
    assert_eq!(ask(&table), 0x4);
    table.set_in_use(0x100, true);
    assert_eq!(ask(&table), 0x5);
    // a desktop GPU keeps its flags
    let mut desktop = build(false);
    desktop.set_in_use(0x100, true);
    assert_eq!(ask(&desktop), 0x1);
    // the static config arriving after the GPU was attached
    desktop.set_mobile(0x100, true);
    assert_eq!(ask(&desktop), 0x5);
}

#[test]
fn gss_legacy_privileged_gates_all_five_unflagged_controls() {
    for cmd in [
        0x2080_c601u32,
        0x2080_c602,
        0x2080_c603,
        0x2080_e0d0,
        0x2080_e805,
    ] {
        assert!(
            abi::gss_legacy_privileged(cmd),
            "cmd {cmd:#x} must be gated as RM_GSS_LEGACY_MASK_PRIVILEGED"
        );
    }
    assert!(!abi::gss_legacy_privileged(0x2080_8001));
    assert!(!abi::gss_legacy_privileged(0x2080_4001));
    assert!(!abi::gss_legacy_privileged(0x2080_0101));

    let route = include_str!("../../kernel/gsp_route.rs");
    assert!(route.contains("nv_rs_core::rmapi::abi::gss_legacy_privileged(cmd) && !admin"));
}
