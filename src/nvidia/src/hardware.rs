//! Recovered static admission and firmware-selection gates. No GPU initialization.
//! Provenance: abi/hardware; original580.178.04 ELF and packaged product matrix.
#[rustfmt::skip]
mod generated;
#[rustfmt::skip]
mod device_names;
#[cfg(test)]
#[rustfmt::skip]
mod device_name_vectors;
#[cfg(test)]
mod device_name_tests;
pub use generated::{CHIPS, LEGACY, PRODUCTS};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Proprietary,
    BothGsp,
    OpenOnly,
}
#[derive(Debug, Clone, Copy)]
pub struct Product {
    pub device: u16,
    pub subvendor: Option<u16>,
    pub subdevice: Option<u16>,
    pub name: &'static str,
    pub route: Route,
}
#[derive(Debug, Clone, Copy)]
pub struct Legacy {
    pub device: u16,
    pub subvendor: u16,
    pub subdevice: u16,
    pub branch: u8,
}
#[derive(Debug, Clone, Copy)]
pub struct ChipTuple {
    pub architecture: u32,
    pub implementation: u32,
    pub soc: u32,
}
/// TU102 boards outside the pinned product matrix rows (ex-mining CMP 50HX, Tesla T10)
/// unlocked for full CUDA compute and P2P without mining-only driver locks.
pub const CMP_UNLOCK_PRODUCTS: &[Product] = &[
    // Tesla T10 16GB (pci.ids `1e37  TU102GL [Tesla T10 16GB / GRID RTX T10-2/T10-4/T10-8]`,
    // subsystems 10de:1304/1370). Headless datacenter TU102GL, same silicon and GSP route as the
    // Quadro RTX 6000 (0x1e30); it has no row in the 580.178.04 product matrix, so without this
    // entry KernelGpu::prepare ends the probe in -ENODEV after BAR setup.
    Product {
        device: 0x1e37,
        subvendor: None,
        subdevice: None,
        name: "NVIDIA Tesla T10 16GB",
        route: Route::BothGsp,
    },
    Product {
        device: 0x1e09,
        subvendor: None,
        subdevice: None,
        name: "NVIDIA CMP 50HX (TU102 Unlocked)",
        route: Route::BothGsp,
    },
];

/// The board name stock prints as `Model:` in `/proc/driver/nvidia/gpus/<bdf>/information`:
/// `rm_get_device_name` of 580.178.04 (`0x06ed6330`) [D].
///
/// It walks its own `.rodata` table (`device_names.rs`, 6,793 rows, extracted and checked by
/// `tools/generate_device_names.py`) in table order. A row of `device` with both subsystem
/// IDs 0 sets the candidate and the walk goes on; a row whose subsystem vendor and device
/// both match returns its name at once; otherwise the last candidate, or `"Unknown"`.
///
/// This is not [`product`]: that one searches the packaged product matrix
/// (`abi/hardware/product-matrix.json`), whose rows and names differ from the RM table for
/// many boards (vGPU profiles, OEM Quadro variants, Tesla M10), and keeps the CMP unlock rows.
/// Stock uses this table for the procfs name, so the two lookups stay separate.
pub fn device_name(device: u16, subvendor: u16, subdevice: u16) -> &'static str {
    let mut name = None;
    for &(row_device, row_subvendor, row_subdevice, row_name) in &device_names::DEVICE_NAMES {
        if row_device != device {
            continue;
        }
        if row_subvendor == 0 && row_subdevice == 0 {
            name = Some(row_name);
        } else if row_subvendor == subvendor && row_subdevice == subdevice {
            name = Some(row_name);
            break;
        }
    }
    if let Some(name) = name
        .and_then(|index| device_names::NAMES.get(usize::from(index)))
        .copied()
    {
        return name;
    }
    "Unknown"
}

/// Product listing is scope metadata, not proof the replacement can drive this GPU.
pub fn product(device: u16, subvendor: u16, subdevice: u16) -> Option<&'static Product> {
    let mut generic = None;
    // Keep the original cheap early exact match for the first device group.
    // Generic matches still fall through, since a later specific row wins.
    if device == PRODUCTS[0].device {
        for p in &PRODUCTS {
            if p.device != device {
                break;
            }
            if (p.subvendor.is_some() || p.subdevice.is_some())
                && p.subvendor.is_none_or(|v| v == subvendor)
                && p.subdevice.is_none_or(|v| v == subdevice)
            {
                return Some(p);
            }
        }
    }
    let index = &generated::PRODUCT_INDEX;
    let first = index.partition_point(|&i| PRODUCTS[usize::from(i)].device < device);
    for &i in &index[first..] {
        let p = &PRODUCTS[usize::from(i)];
        if p.device != device {
            break;
        }
        if p.subvendor.is_none() && p.subdevice.is_none() {
            generic = Some(p)
        } else if p.subvendor.is_none_or(|v| v == subvendor)
            && p.subdevice.is_none_or(|v| v == subdevice)
        {
            return Some(p);
        }
    }
    if generic.is_some() {
        return generic;
    }
    CMP_UNLOCK_PRODUCTS.iter().find(|p| p.device == device)
}
/// PCI device IDs of TU102 (`0x1e00..=0x1e7f`; TU104 starts at `0x1e80`), the only chip
/// this driver supports.
pub const TU102_DEVICE_IDS: core::ops::RangeInclusive<u16> = 0x1e00..=0x1e7f;

/// Original rm_is_supported_pci_device legacy blacklist, inside the TU102 device IDs.
pub fn pci_admitted(
    class: u8,
    subclass: u32,
    vendor: u16,
    device: u16,
    subvendor: u16,
    subdevice: u16,
) -> bool {
    if class != 3
        || subclass & 0xfd != 0
        || vendor != 0x10de
        || device <= 0x1f
        || !TU102_DEVICE_IDS.contains(&device)
    {
        return false;
    }
    if CMP_UNLOCK_PRODUCTS.iter().any(|p| p.device == device) {
        return true;
    }
    let index = &generated::LEGACY_INDEX;
    let first = index.partition_point(|&i| LEGACY[usize::from(i)].device < device);
    for &i in &index[first..] {
        let r = &LEGACY[usize::from(i)];
        if r.device != device {
            break;
        }
        if r.branch != 0
            && (r.subdevice == 0 || (r.subdevice == subdevice && r.subvendor == subvendor))
        {
            return false;
        }
    }
    true
}
pub fn soc_key(boot0: u32) -> u32 {
    let a = (boot0 >> 8) & 255;
    let mut b = (boot0 >> 4) & 15;
    if a == 0x23 && b == 10 {
        b = 4
    }
    (a << 4) | b
}
/// Exact113tuple gate. Supplied booleans describe original factory slot availability;
/// no function pointers or MMIO are dereferenced by this model.
pub fn chip_dispatch(boot0: u32, boot42: u32, factory_slots: &[bool; 113]) -> Option<usize> {
    CHIPS
        .iter()
        .enumerate()
        .find(|(i, t)| {
            factory_slots[*i]
                && if t.soc == 0 {
                    boot42 != 0
                        && t.architecture == (boot42 >> 24) & 63
                        && t.implementation == (boot42 >> 20) & 15
                } else {
                    t.soc == soc_key(boot0)
                }
        })
        .map(|(i, _)| i)
}

/// Runtime chip-tuple admission: the exact 580.178.04 `CHIPS` gate. Architecture
/// support (Turing only) is decided afterwards by `gpu::chip_arch`.
pub fn runtime_chip_admitted(boot0: u32, boot42: u32) -> bool {
    let architecture = (boot42 >> 24) & 63;
    let implementation = (boot42 >> 20) & 15;
    let soc = soc_key(boot0);
    CHIPS.iter().any(|t| {
        if t.soc == 0 {
            boot42 != 0
                && t.architecture != 0
                && t.architecture == architecture
                && t.implementation == implementation
        } else {
            t.soc == soc
        }
    })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootRegisters {
    pub boot0: u32,
    pub boot1: u32,
    pub boot42: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterGateError<E> {
    Read(E),
    FallenOffBus,
    UnsupportedTuple,
}
/// Implementations own mapping, barriers, endianness and access safety. This trait
/// specifies only three observed reads; no initializer or safe physical-MMIO adapter.
pub trait RegisterReader {
    type Error;
    fn read32(&mut self, offset: u32) -> Result<u32, Self::Error>;
}
pub fn read_boot_registers<M: RegisterReader>(mmio: &mut M) -> Result<BootRegisters, M::Error> {
    Ok(BootRegisters {
        boot0: mmio.read32(0)?,
        boot1: mmio.read32(4)?,
        boot42: mmio.read32(0xa00)?,
    })
}
/// Partial register gate; later legacy-architecture/GRID/virtualization gates remain outside it.
pub fn bounded_register_gate<M: RegisterReader>(
    mmio: &mut M,
    slots: &[bool; 113],
) -> Result<(BootRegisters, usize), RegisterGateError<M::Error>> {
    let r = read_boot_registers(mmio).map_err(RegisterGateError::Read)?;
    if r.boot0 & r.boot42 == u32::MAX {
        return Err(RegisterGateError::FallenOffBus);
    }
    let i = chip_dispatch(r.boot0, r.boot42, slots).ok_or(RegisterGateError::UnsupportedTuple)?;
    Ok((r, i))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirmwareCapability {
    pub supported: bool,
    pub default_enabled: bool,
}
/// _nv031458rm; vgpu_host must be stable across the original repeated OS queries.
pub fn firmware_capability(boot42: u32, soc_display: bool, vgpu_host: bool) -> FirmwareCapability {
    let arch = (boot42 >> 24) & 63;
    let supported = soc_display || if vgpu_host { arch > 0x17 } else { arch > 0x15 };
    FirmwareCapability {
        supported,
        default_enabled: supported && !soc_display && !(arch == 0x1b && (boot42 >> 20) & 15 == 0xb),
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirmwarePolicy {
    pub request_firmware: bool,
    pub allow_fallback: bool,
}
/// rm_set_rm_firmware_requested + _nv031433rm core policy. None reproduces
/// early OS-unsupported return (caller state must remain unchanged).
/// force_disable and grid_override are externally recovered later wrapper predicates;
/// they are not invented virtual hardware discovery.
#[allow(clippy::too_many_arguments)]
pub fn firmware_policy(
    os_supported: bool,
    boot42: u32,
    soc_display: bool,
    vgpu_host: bool,
    registry: u32,
    global_all: bool,
    force_disable: bool,
    grid_override: bool,
) -> Option<FirmwarePolicy> {
    if !os_supported {
        return None;
    }
    let mut policy = registry;
    if policy == 0x12 && global_all {
        policy = (policy & !15) | 1
    }
    if vgpu_host {
        policy &= !0x10
    }
    let cap = firmware_capability(boot42, soc_display, vgpu_host);
    let mode = policy & 15;
    let mut request = cap.supported && (mode == 1 || (mode != 0 && cap.default_enabled));
    if force_disable {
        request = false
    } else if grid_override {
        request = mode != 0
    }
    Some(FirmwarePolicy {
        request_firmware: request,
        allow_fallback: policy & 0x10 != 0,
    })
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareAcquisition {
    Monolithic,
    FirmwareClient,
    MissingRequiredFirmware,
}
/// This acquisition decision precedes actual GSP authentication/boot and later
/// initialization failure cleanup; FirmwareClient does not mean firmware started.
pub fn firmware_acquisition(
    policy: FirmwarePolicy,
    soc_display: bool,
    firmware_available: bool,
) -> FirmwareAcquisition {
    if !policy.request_firmware {
        FirmwareAcquisition::Monolithic
    } else if soc_display || firmware_available {
        FirmwareAcquisition::FirmwareClient
    } else if policy.allow_fallback {
        FirmwareAcquisition::Monolithic
    } else {
        FirmwareAcquisition::MissingRequiredFirmware
    }
}
/// Scope and unsupported operations are explicit to prevent admission being confused with driver support.
pub const REMAINING_COVERAGE: &[&str] = &[
    "No GPU initialization, BAR mapping, DMA, interrupts, reset or shutdown",
    "Legacy architecture and GRID/vGPU hardware gates after initial register reads are not modeled",
    "HAL factory construction, per-chip callbacks and MMIO write sequencing are not implemented",
    "GSP image validation, upload, bootstrap, RPC and post-init fallback are not implemented",
    "No Rust GPU execution or hardware equivalence validation; listed product rows are metadata",
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_indexes_preserve_all_original_admission_and_product_precedence() {
        fn old_product(d: u16, v: u16, s: u16) -> Option<&'static Product> {
            let mut generic = None;
            for p in &PRODUCTS {
                if p.device != d {
                    continue;
                }
                if p.subvendor.is_none() && p.subdevice.is_none() {
                    generic = Some(p);
                } else if p.subvendor.is_none_or(|x| x == v) && p.subdevice.is_none_or(|x| x == s) {
                    return Some(p);
                }
            }
            generic.or_else(|| CMP_UNLOCK_PRODUCTS.iter().find(|p| p.device == d))
        }
        fn check(d: u16, v: u16, s: u16) {
            match (product(d, v, s), old_product(d, v, s)) {
                (Some(a), Some(b)) => {
                    // The unlocked fallback is a const slice, so identical
                    // promoted values need not have pointer identity across
                    // call sites in debug builds. Compare every public field.
                    assert_eq!(
                        (a.device, a.subvendor, a.subdevice, a.name, a.route),
                        (b.device, b.subvendor, b.subdevice, b.name, b.route),
                        "device {d:#x}"
                    );
                    if PRODUCTS.iter().any(|p| core::ptr::eq(p, b)) {
                        assert!(core::ptr::eq(a, b), "source row precedence {d:#x}");
                    }
                }
                (None, None) => {}
                _ => panic!("product mismatch {d:#x}"),
            }
            let old = d > 0x1f
                && TU102_DEVICE_IDS.contains(&d)
                && (CMP_UNLOCK_PRODUCTS.iter().any(|p| p.device == d)
                    || !LEGACY.iter().any(|r| {
                        r.device == d
                            && r.branch != 0
                            && (r.subdevice == 0 || (r.subdevice == s && r.subvendor == v))
                    }));
            assert_eq!(pci_admitted(3, 2, 0x10de, d, v, s), old);
        }
        for d in 0..=u16::MAX {
            check(d, 0, 0);
            check(d, 0xffff, 0xffff);
        }
        for p in &PRODUCTS {
            check(p.device, p.subvendor.unwrap_or(0), p.subdevice.unwrap_or(0));
        }
        for r in &LEGACY {
            check(r.device, r.subvendor, r.subdevice);
        }
    }

    #[test]
    fn tuples_require_factory() {
        for (i, t) in CHIPS.iter().enumerate() {
            let boot42 = (t.architecture << 24) | (t.implementation << 20);
            let boot0 = ((t.soc >> 4) << 8) | ((t.soc & 15) << 4);
            let mut slots = [false; 113];
            assert_eq!(chip_dispatch(boot0, boot42, &slots), None);
            slots[i] = true;
            assert_eq!(
                chip_dispatch(boot0, boot42, &slots),
                if t.soc == 0 && boot42 == 0 {
                    None
                } else {
                    Some(i)
                }
            );
        }
    }
    #[test]
    fn policy_boundaries() {
        for arch in 0..64 {
            for soc in [false, true] {
                for vgpu in [false, true] {
                    let c = firmware_capability(arch << 24, soc, vgpu);
                    assert_eq!(c.supported, soc || arch > if vgpu { 23 } else { 21 });
                    for mode in 0..16 {
                        let p = firmware_policy(
                            true,
                            arch << 24,
                            soc,
                            vgpu,
                            0x10 | mode,
                            false,
                            false,
                            false,
                        )
                        .unwrap();
                        assert_eq!(p.allow_fallback, !vgpu);
                        assert_eq!(
                            p.request_firmware,
                            c.supported && (mode == 1 || (mode != 0 && c.default_enabled))
                        );
                    }
                }
            }
        }
        assert!(!firmware_capability(0x1bb00000, false, false).default_enabled);
        assert_eq!(
            firmware_policy(false, 0, false, false, 0, true, false, false),
            None
        );
    }
    #[test]
    fn firmware_fallback() {
        use FirmwareAcquisition::*;
        for allow in [false, true] {
            let p = FirmwarePolicy {
                request_firmware: true,
                allow_fallback: allow,
            };
            assert_eq!(
                firmware_acquisition(p, false, false),
                if allow {
                    Monolithic
                } else {
                    MissingRequiredFirmware
                }
            );
            assert_eq!(firmware_acquisition(p, false, true), FirmwareClient);
            assert_eq!(firmware_acquisition(p, true, false), FirmwareClient);
        }
    }
    #[test]
    fn wrapper_overrides() {
        let normal =
            firmware_policy(true, 0x16000000, false, false, 0x12, false, false, false).unwrap();
        assert!(normal.request_firmware && normal.allow_fallback);
        let default_disabled =
            firmware_policy(true, 0x1bb00000, false, false, 0x12, false, false, false).unwrap();
        assert!(!default_disabled.request_firmware);
        assert!(
            firmware_policy(true, 0x1bb00000, false, false, 0x12, true, false, false)
                .unwrap()
                .request_firmware
        );
        assert!(
            !firmware_policy(true, 0x18000000, false, true, 0x11, false, false, false)
                .unwrap()
                .allow_fallback
        );
        assert!(
            !firmware_policy(true, 0x18000000, false, false, 1, false, true, true)
                .unwrap()
                .request_firmware
        );
        assert!(
            firmware_policy(true, 0, false, false, 1, false, false, true)
                .unwrap()
                .request_firmware
        );
    }
    struct Mock {
        values: [u32; 3],
        n: usize,
    }
    impl RegisterReader for Mock {
        type Error = ();
        fn read32(&mut self, o: u32) -> Result<u32, ()> {
            assert_eq!(o, [0, 4, 0xa00][self.n]);
            let v = self.values[self.n];
            self.n += 1;
            Ok(v)
        }
    }
    #[test]
    fn register_order_and_rejection() {
        let mut m = Mock {
            values: [u32::MAX, 0, u32::MAX],
            n: 0,
        };
        assert_eq!(
            bounded_register_gate(&mut m, &[true; 113]),
            Err(RegisterGateError::FallenOffBus)
        );
        let mut m = Mock {
            values: [0, 0, 0],
            n: 0,
        };
        assert_eq!(
            bounded_register_gate(&mut m, &[false; 113]),
            Err(RegisterGateError::UnsupportedTuple)
        );
    }
    #[test]
    fn tu102_quadro_products_and_names() {
        // Quadro RTX 6000 (10de:1e30) as in the TU102 VFIO guest: subsystem 10de:12ba has no
        // specific row and falls back to the generic product; the 8000 rows match subsystem
        // 0x129e; TITAN RTX (1e02) is the third TU102 workstation/consumer product.
        let rtx6000 = product(0x1e30, 0x10de, 0x12ba).expect("Quadro RTX 6000");
        assert_eq!(rtx6000.name, "Quadro RTX 6000");
        assert_eq!(rtx6000.route, Route::BothGsp);
        assert!(pci_admitted(3, 0, 0x10de, 0x1e30, 0x10de, 0x12ba));
        let rtx8000 = product(0x1e30, 0x10de, 0x129e).expect("Quadro RTX 8000");
        assert_eq!(rtx8000.name, "Quadro RTX 8000");
        assert_eq!(rtx8000.route, Route::BothGsp);
        let rtx6000_1e36 = product(0x1e36, 0x10de, 0).expect("Quadro RTX 6000 (1e36)");
        assert_eq!(rtx6000_1e36.name, "Quadro RTX 6000");
        let titan = product(0x1e02, 0x10de, 0).expect("TITAN RTX");
        assert_eq!(titan.name, "NVIDIA TITAN RTX");
        assert_eq!(titan.route, Route::BothGsp);

        // RM procfs names from the stock device_names table for the same boards.
        assert_eq!(device_name(0x1e30, 0x10de, 0x12ba), "Quadro RTX 6000");
        assert_eq!(device_name(0x1e30, 0x10de, 0x129e), "Quadro RTX 8000");
        assert_eq!(device_name(0x1e02, 0x10de, 0), "NVIDIA TITAN RTX");

        // TU102 is a real discrete chip tuple (architecture 0x16, implementation 2).
        assert!(CHIPS
            .iter()
            .any(|c| c.architecture == 0x16 && c.implementation == 2 && c.soc == 0));
    }

    #[test]
    fn tesla_t10_pci_id_admitted() {
        // 10de:1e37 TU102GL Tesla T10 16GB: not in the pinned product matrix or legacy blacklist.
        for subdevice in [0x1304u16, 0x1370, 0] {
            let card = product(0x1e37, 0x10de, subdevice).expect("Tesla T10 product entry");
            assert_eq!(card.name, "NVIDIA Tesla T10 16GB");
            assert_eq!(card.route, Route::BothGsp);
            assert!(pci_admitted(3, 2, 0x10de, 0x1e37, 0x10de, subdevice));
        }
        assert!(!PRODUCTS.iter().any(|p| p.device == 0x1e37));
        assert!(!LEGACY.iter().any(|r| r.device == 0x1e37));
        assert_eq!(
            CMP_UNLOCK_PRODUCTS
                .iter()
                .filter(|p| p.device == 0x1e37)
                .count(),
            1
        );
    }

    #[test]
    fn matrix_specificity_and_scope() {
        assert_eq!(PRODUCTS.len(), 11);
        for p in &PRODUCTS {
            assert!(TU102_DEVICE_IDS.contains(&p.device));
            let got =
                product(p.device, p.subvendor.unwrap_or(0), p.subdevice.unwrap_or(0)).unwrap();
            if p.subvendor.is_some() && p.subdevice.is_some() {
                assert_eq!(got.name, p.name)
            }
        }
        let rtx8000 = product(0x1e30, 0x10de, 0x129e).unwrap();
        assert_eq!(rtx8000.name, "Quadro RTX 8000");
        assert_eq!(rtx8000.route, Route::BothGsp);
        assert_eq!(product(0x1e30, 0, 0).unwrap().name, "Quadro RTX 6000");
        assert!(product(0x1db5, 0x10de, 0x1249).is_none());
        assert!(product(0xffff, 0, 0).is_none());
    }
    #[test]
    fn blacklist_and_class() {
        assert!(!pci_admitted(3, 2, 0x10de, 0x20, 0, 0));
        assert!(!pci_admitted(2, 0, 0x10de, 0x1e30, 0, 0));
        assert!(!pci_admitted(3, 1, 0x10de, 0x1e30, 0, 0));
        assert!(!pci_admitted(3, 0, 1, 0x1e30, 0, 0));
        // TU102 boards are admitted as VGA (subclass 0) and 3D controller (subclass 2).
        for (subclass, device) in [(0u32, 0x1e30u16), (2, 0x1e30), (0, 0x1e04), (0, 0x1e78)] {
            assert!(pci_admitted(3, subclass, 0x10de, device, 0x10de, 0x129e));
        }
        // Every other chip is refused, including TU104's first ID.
        for device in [0x1db5u16, 0x15f8, 0x1e80, 0x1e81, 0x2204, 0x2684, 0x2b85] {
            assert!(
                !pci_admitted(3, 2, 0x10de, device, 0x10de, 0),
                "{device:#x}"
            );
        }
    }
    #[test]
    fn cmp_50hx_admitted_and_named() {
        assert!(pci_admitted(3, 2, 0x10de, 0x1e09, 0x10de, 0));
        assert!(product(0x1e09, 0, 0).is_some());
    }
}
