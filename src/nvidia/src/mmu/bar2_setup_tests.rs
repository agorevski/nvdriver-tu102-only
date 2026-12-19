extern crate std;
use super::*;

/// Inputs of 0000:b3:00.0 as the original driver used them in the transcript.
fn v100() -> Inputs {
    Inputs {
        visible_limit: 0x1ff_ffff,
        hidden_base: 0x200_0000,
        hidden_limit: 0xa09_0fff,
        rm_aperture_limit: 0xff_ffff,
        reserved_base: 0x7_fffa_0000,
        default_window: 0x7_fff0_0000,
        flush_page: 0x7_fdf7_f000,
        verify_page: 0x7_fdf7_e000,
    }
}

#[test]
fn v100_layout_is_the_one_in_the_physical_transcript() {
    let plan = Plan::new(v100()).unwrap();
    assert_eq!(plan.va_limit(), 0xa09_0fff);
    assert_eq!(plan.bar1_instance_block(), 0x7_fffa_0000);
    assert_eq!(plan.instance_block(), 0x7_fffa_1000);
    assert_eq!(plan.page_directory(), 0x7_fffa_2000);
    assert_eq!(plan.page_tables(), 0x7_fffa_6000);
    assert_eq!((plan.directory_count(), plan.table_count()), (4, 81));
    assert_eq!(plan.reserved_end_offset(), 0x5_7000);
    assert_eq!(plan.level_pages(), 85);
    assert_eq!(plan.page_levels_va(), 0xfa_a000);
    assert_eq!(plan.flush_va(), 0xfa_9000);
    assert_eq!(plan.bar2_mapping_bytes(), 0x100_0000);
    // Entry of the first page-level page: table 7 at 0x7fffad000, index 426.
    assert_eq!(plan.entry(0xfa_a000), Ok(0x7_fffa_dd50));
    assert_eq!(plan.entry(0xa09_0000), Ok(0x7_ffff_6480));
}

fn small() -> Inputs {
    Inputs {
        visible_limit: 0x3f_ffff,
        hidden_base: 0x40_0000,
        hidden_limit: 0x50_0fff,
        rm_aperture_limit: 0x3f_ffff,
        ..v100()
    }
}

#[test]
fn inputs_outside_the_implemented_layouts_are_refused() {
    let with = |change: fn(&mut Inputs)| {
        let mut inputs = v100();
        change(&mut inputs);
        Plan::new(inputs)
    };
    assert_eq!(
        with(|i| i.hidden_limit = 0x2000_0fff),
        Err(Error::Unsupported)
    );
    assert_eq!(
        with(|i| i.rm_aperture_limit = 0x3ff_ffff),
        Err(Error::Layout)
    );
    assert_eq!(
        with(|i| i.reserved_base = 0x7_fffa_0800),
        Err(Error::Layout)
    );
    assert_eq!(with(|i| i.hidden_base = 0x100_0000), Err(Error::Layout));
    assert_eq!(with(|i| i.flush_page = 0x7_fffa_3000), Err(Error::Layout));
    assert_eq!(with(|i| i.verify_page = i.flush_page), Err(Error::Layout));
    assert_eq!(
        with(|i| i.reserved_base = 0x1f_ffff_0000),
        Err(Error::Address)
    );
    assert_eq!(
        with(|i| i.default_window = 0x7_fff0_8000),
        Err(Error::Layout)
    );
    assert!(with(|i| i.hidden_limit = 0).is_ok());
}

#[test]
fn board_plan_supplies_the_ranges() {
    let format = bar2::Formats::initialize_selected(crate::gpu::RuntimeVariant::PfMonolithic, 0)
        .unwrap()
        .default_format()
        .unwrap();
    let demand = bar2::HiddenDemand::from_actual(0x1000, 0x1000, &[], 0x808_f000).unwrap();
    let board = bar2::BoardPlan::from_actual(
        format,
        Some(bar2::Window::new(0, 0x200_0000).unwrap()),
        bar2::Window::new(0x200_0000, 0xa09_1000).unwrap(),
        demand,
        0,
    )
    .unwrap();
    let v = v100();
    let inputs = Inputs::from_board(
        &board,
        v.rm_aperture_limit,
        v.reserved_base,
        v.default_window,
        v.flush_page,
        v.verify_page,
    )
    .unwrap();
    assert_eq!(inputs, v);
}

// ---------------------------------------------------------------------------
// GP106 (chip HAL 0x20, Pascal). Measured with tools/gp106/bar2_setup.py, which
// runs the same original instructions as the GV100 harness: the only BAR2-path
// binding that changes is KernelBus+1c0, where 039578 (`return 0`) replaces the
// GV100 flush-pointer setup 039577.
// ---------------------------------------------------------------------------

/// The `small` case of the GP106 oracle: 32 MiB visible, 16 MiB hidden, 4 MiB
/// RM aperture at the measured reservation point. GP106 allocates one page, so
/// the test page is the first one and `flush_page` is never read.
fn gp106() -> Inputs {
    Inputs {
        visible_limit: 0x3f_ffff,
        hidden_base: 0x40_0000,
        hidden_limit: 0x50_0fff,
        rm_aperture_limit: 0x3f_ffff,
        reserved_base: 0x7_fffa_0000,
        default_window: 0x7_fff0_0000,
        // Ignored with FlushPointer::Absent; 039578 allocates no flush page.
        flush_page: 0,
        verify_page: 0x7_fdf7_e000,
    }
}

/// The GP106 6 GiB board class: 32 MiB visible, 16 MiB hidden, 16 MiB RM
/// aperture, default window at framebuffer end - 1 MiB.
fn gp106_6g() -> Inputs {
    Inputs {
        visible_limit: 0x1ff_ffff,
        hidden_base: 0x200_0000,
        hidden_limit: 0x200_0fff,
        rm_aperture_limit: 0xff_ffff,
        reserved_base: 0x0001_7ffa_0000,
        default_window: 0x0001_7ff0_0000,
        flush_page: 0,
        verify_page: 0x0001_7fdf_e000,
    }
}

#[test]
fn gp106_plan_never_needs_a_flush_page() {
    let plan = Plan::build(gp106(), FlushPointer::Absent).unwrap();
    assert_eq!(plan.flush_pointer(), FlushPointer::Absent);
    assert!(!plan.flush_pointer().present());
    assert_eq!(plan.flush_pointer_va(), None);
    // Same page levels as the GV100 `small` plan: the ranges are identical.
    let gv = Plan::new(small()).unwrap();
    assert_eq!(gv.flush_pointer_va(), Some(gv.flush_va()));
    assert_eq!(plan.page_directory(), gv.page_directory());
    assert_eq!(plan.page_tables(), gv.page_tables());
    assert_eq!(plan.level_pages(), gv.level_pages());
    assert_eq!(plan.page_levels_va(), gv.page_levels_va());
    // The VA limit and the reserved extent are unchanged by the chip.
    assert_eq!(plan.va_limit(), 0x50_0fff);
    assert_eq!(plan.reserved_end_offset(), gv.reserved_end_offset());
    // The flush page is not part of a plan without a flush pointer: an
    // unaligned or overlapping value is accepted because it is never used.
    let mut inputs = gp106();
    inputs.flush_page = 0x1234;
    assert!(Plan::build(inputs, FlushPointer::Absent).is_ok());
    assert_eq!(Plan::new(inputs), Err(Error::Layout));
    let mut inputs = gp106();
    inputs.flush_page = plan.page_tables();
    assert!(Plan::build(inputs, FlushPointer::Absent).is_ok());
    assert_eq!(Plan::new(inputs), Err(Error::Layout));
    // The test page is still validated.
    let mut inputs = gp106();
    inputs.verify_page = plan.page_tables();
    assert_eq!(
        Plan::build(inputs, FlushPointer::Absent),
        Err(Error::Layout)
    );
    // A six GiB plan keeps the 16 MiB aperture and the measured window.
    let six = Plan::build(gp106_6g(), FlushPointer::Absent).unwrap();
    assert_eq!(six.va_limit(), 0x200_0fff);
    assert!(six.level_pages() > gv.level_pages());
    assert_eq!(six.verify_va(), 0);
}

#[test]
fn gv100_plan_defaults_to_bus_flush_page() {
    assert_eq!(
        Plan::new(v100()).unwrap().flush_pointer(),
        FlushPointer::Present
    );
    assert_eq!(
        Plan::build(v100(), FlushPointer::Present).unwrap(),
        Plan::new(v100()).unwrap()
    );
}

#[test]
fn gv100_hidden_bar2_method_buffer_ptes_fit_inside_rm_aperture() {
    let plan = Plan::new(v100()).expect("V100 BAR2 plan");
    // One CE fault-method buffer for capabilities 0x1ff (`_nv018898rm`): 16 KiB.
    let mb_bytes = 0x4000u64;
    let hidden_base = plan.inputs().hidden_base;
    let hidden_limit = plan.inputs().hidden_limit;
    assert_eq!((hidden_base, hidden_limit), (0x0200_0000, 0x0a09_0fff));

    let rm_end = plan.bar2_mapping_bytes();
    let levels_start = plan.page_levels_va();
    // Sample first, middle, and final 16 KiB fault method buffer slots across hidden BAR2.
    let slots = [
        hidden_base,
        hidden_base + mb_bytes,
        hidden_base + 128 * mb_bytes,
        (hidden_limit + 1 - mb_bytes) & !0xfff,
    ];
    for base_va in slots {
        for page in 0..(mb_bytes / 0x1000) {
            let va = base_va + page * 0x1000;
            let bar2_off = u64::from(plan.entry_offset(va).expect("hidden BAR2 PTE offset"));
            assert!(
                bar2_off >= levels_start && bar2_off + 8 <= rm_end,
                "VA {va:#x} PTE BAR2 offset {bar2_off:#x} outside [{levels_start:#x}..{rm_end:#x})"
            );
            assert_eq!(bar2_off & 7, 0);
        }
    }
    // Past the final 2 MiB hidden page table must be rejected rather than aliasing another table.
    assert!(plan.entry_offset((hidden_limit | 0x1f_ffff) + 1).is_err());
}
