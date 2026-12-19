use super::*;

/// The RTX 4090's user register access map as stock 615 reserves it [O] (FB_STATS_GET `ACCESS_MAP` 524288).
const ACCESS_MAP: u64 = 0x8_0000;

#[test]
fn rtx4090_reserved_heap_parts() {
    // the RTX 4090's heap region as GSP-RM 615 reported it in trial 615-8
    let usable = 0x5_f243_0000 - 0x61e_0000;
    // PTEs 0x2f62000 + 0x2f7000 (64 KiB big pages), 1 + 2 MiB, 448 KiB runlists, 39 MiB contexts, 1 MiB UVM, rounded
    // to 64 KiB
    assert_eq!(reserved_heap(usable, 0, 0), 0x5dd_0000);
    // stock's PAGE_PTE entry on this card [O] (`NV_FB_ALLOC_RM_INTERNAL_OWNER_PAGE_PTE`, FB_STATS_GET) for its usable
    // size, 0x3c0000 smaller at the bottom (console size 0x300000 and the zero-FB-address flag 0xc0000)
    let stock_usable = 0x5_f243_0000 - 0x65a_0000;
    let pte = |u: u64| round_up(u / 0x1000 * 8, 0x1000) + round_up(u / BIG_PAGE * 8, 0x1000);
    assert_eq!(pte(stock_usable), 52_781_056);
    // with the access map, stock's usable size gives stock's reserved heap [O] (`cpu.reserved_heap` 98893824)
    assert_eq!(reserved_heap(stock_usable, ACCESS_MAP, 0), 98_893_824);
    assert_eq!(reserved_heap(usable, ACCESS_MAP, 0), 0x5e5_0000);
}

#[test]
fn a_small_fb_caps_the_reservation_at_half() {
    assert_eq!(reserved_heap(0x40_0000, 0, 0), 0x20_0000);
    assert_eq!(reserved_heap(0x40_0000, ACCESS_MAP, 0), 0x20_0000);
    let mib = 1u64 << 20;
    assert_eq!(reserved_heap(60 * mib, 0, 0), 30 * mib);
}

#[test]
fn cpu_rm_reserved_is_stocks_on_the_rtx4090() {
    // BAR2: 32 MiB CPU-visible aperture; 4 directory levels of one 4 KiB page each; 16 page tables
    assert_eq!(bar2_page_dirs(), 0x4000);
    assert_eq!(bar2_page_tables(), 0x1_0000);
    // 0x10000 display instance memory + 2 instance blocks + 0x4000 + 0x10000 = 0x26000, rounded to 64 KiB: stock's
    // `cpu.reserved` 196608 on the RTX 4090 [O]
    assert_eq!(cpu_rm_reserved(true), 0x3_0000);
    // no KernelDisplay: 0x16000
    assert_eq!(cpu_rm_reserved(false), 0x2_0000);
}

#[test]
fn turing_580_total_matches_stock_quadro_rtx_6000_and_tu117() {
    // TU102 Quadro RTX 6000 (10de:1e30) under stock 580.178.04: GSP-RM heap 0x8f40000..0x5f3b6ffff, CUDA total
    // memory 25,188,630,528 B = usable - CPU-RM reserved 0x30000 - reserved heap 0xd640000 [O].
    let usable = 0x5f3b_6ffffu64 - 0x8f4_0000 + 1;
    assert_eq!(usable, 0x5_eac3_0000);
    assert_eq!(cpu_rm_reserved(true), 0x3_0000);
    assert_eq!(
        reserved_heap_turing(usable - 0x3_0000, TURING_ACCESS_MAP),
        0xd64_0000
    );
    assert_eq!(turing_total_from_usable(usable, true), 25_188_630_528);
    // TU117: usable 0xf2ef0000, stock total 3,895,132,160 B = usable - 0x30000 - 0xac10000 [O].
    assert_eq!(
        reserved_heap_turing(0xf2ef_0000 - 0x3_0000, TURING_ACCESS_MAP),
        0xac1_0000
    );
    assert_eq!(turing_total_from_usable(0xf2ef_0000, true), 3_895_132_160);
    // Headless: no 64 KiB display instance memory in the CPU-RM reservation.
    assert_eq!(cpu_rm_reserved(false), 0x2_0000);
    assert_eq!(
        turing_total_from_usable(usable, false),
        usable - 0x2_0000 - reserved_heap_turing(usable - 0x2_0000, TURING_ACCESS_MAP)
    );
    // A usable range that the CPU-RM reservation alone fills has no total.
    assert_eq!(turing_total_from_usable(0x3_0000, true), 0);
    // The client heap is capped to that total: the TU102's old client last 0x5ec3fffff shrinks so HEAP_FREE and the
    // allocator match stock instead of exceeding HEAP_SIZE by the 95 MiB difference.
    let total = turing_total_from_usable(usable, true);
    let base = 0x8f4_0000;
    let old_last = 0x5ec3_fffff;
    let capped = cap_client_extent(base, old_last, total);
    assert_eq!(capped, base + total - 1);
    assert_eq!(capped - base + 1, total);
    assert!(capped < old_last);
    assert_eq!(cap_client_extent(base, old_last, 0), old_last);
    assert_eq!(
        cap_client_extent(base, old_last, old_last - base + 1),
        old_last
    );
    // A smaller VRAM limit cap is kept (total larger than the client extent).
    assert_eq!(cap_client_extent(base, old_last, u64::MAX), old_last);
}
