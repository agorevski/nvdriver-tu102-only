use super::*;

#[test]
fn resolve_modeset_bar1_window_keeps_failed_runtime_map_distinct_from_legacy_aperture() {
    let pci_bar1 = 0x27cb_0000_0000u64;
    let bar1_256m = 256 * 1024 * 1024;
    let id_base = 2 * 1024 * 1024;
    let id_252m = 252 * 1024 * 1024;

    // Verified 256 MiB Quadro GV100 BAR1 identity map: exposes `[pci_bar1 + 2 MiB, +252 MiB)`.
    assert_eq!(
        resolve_modeset_bar1_window(
            pci_bar1,
            bar1_256m,
            RuntimeBar1Window::Mapped {
                base: id_base,
                bytes: id_252m,
            },
        ),
        (pci_bar1 + id_base, id_252m)
    );

    // Failed/unestablished runtime identity map on a 256 MiB BAR1 board must report 0 mapped
    // bytes so modeset refuses BAR1-mappable allocations instead of using raw PCI BAR1.
    assert_eq!(
        resolve_modeset_bar1_window(pci_bar1, bar1_256m, RuntimeBar1Window::Unmapped),
        (pci_bar1, 0)
    );

    // Zero-length or missing-BAR mapped descriptors also fail closed.
    assert_eq!(
        resolve_modeset_bar1_window(
            pci_bar1,
            bar1_256m,
            RuntimeBar1Window::Mapped {
                base: id_base,
                bytes: 0,
            },
        ),
        (pci_bar1, 0)
    );
    assert_eq!(
        resolve_modeset_bar1_window(
            0,
            bar1_256m,
            RuntimeBar1Window::Mapped {
                base: id_base,
                bytes: id_252m,
            },
        ),
        (0, 0)
    );
    assert_eq!(
        resolve_modeset_bar1_window(
            u64::MAX - 0x1000,
            bar1_256m,
            RuntimeBar1Window::Mapped {
                base: id_base,
                bytes: id_252m,
            },
        ),
        (0, 0)
    );

    // Valid legacy pre-Volta aperture retains raw PCI BAR1 base and size (or `(0, 0)` if absent).
    assert_eq!(
        resolve_modeset_bar1_window(pci_bar1, bar1_256m, RuntimeBar1Window::LegacyAperture),
        (pci_bar1, bar1_256m)
    );
    assert_eq!(
        resolve_modeset_bar1_window(0, bar1_256m, RuntimeBar1Window::LegacyAperture),
        (0, 0)
    );
}

#[test]
fn bar1_identity_offset_checked_enforces_mapped_extent_on_256mib_bar1() {
    let id_base = 2 * 1024 * 1024;
    let id_252m = 252 * 1024 * 1024;
    let mib = 1024 * 1024;

    // In-bounds requests inside `[0, 252 MiB)` translate to `[2 MiB, 254 MiB)`.
    assert_eq!(
        bar1_identity_offset_checked(0, 4096, id_base, id_252m),
        Some(id_base)
    );
    assert_eq!(
        bar1_identity_offset_checked(251 * mib, mib, id_base, id_252m),
        Some(253 * mib)
    );
    assert_eq!(
        bar1_identity_offset_checked(0, id_252m, id_base, id_252m),
        Some(id_base)
    );

    // Requests landing in the sparse top 2 MiB of a 256 MiB PCI BAR (e.g. VRAM 253 MiB ->
    // aperture 255 MiB, still < 256 MiB PCI BAR!) must be refused.
    assert_eq!(
        bar1_identity_offset_checked(253 * mib, mib, id_base, id_252m),
        None
    );
    assert_eq!(
        bar1_identity_offset_checked(id_252m, 4096, id_base, id_252m),
        None
    );
    assert_eq!(
        bar1_identity_offset_checked(251 * mib, 2 * mib, id_base, id_252m),
        None
    );
    assert_eq!(
        bar1_identity_offset_checked(u64::MAX - 0xfff, 0x2000, id_base, id_252m),
        None
    );

    // Legacy / ga10x paths (`identity_bytes == 0`) keep plain offset translation while
    // still guarding against arithmetic overflow.
    assert_eq!(
        bar1_identity_offset_checked(253 * mib, mib, 0, 0),
        Some(253 * mib)
    );
    assert_eq!(bar1_identity_offset_checked(u64::MAX, 1, 0, 0), None);
}
