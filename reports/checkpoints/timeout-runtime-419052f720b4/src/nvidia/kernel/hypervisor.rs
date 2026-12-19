//! Closed580 `hypervisorIsVgxHyper` is an immutable build-product fact.
//!
//! `_nv036619rm` tail-calls Linux `os_is_vgx_hyper`, whose NV_VGX_HYPER
//! conditional is the OR of three conftest product defines. Xen support,
//! CPUID, PCI VF status and runtime guest presence do not supply these facts.

/// The build omitted the deterministic product configuration resolver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnresolvedBuildProduct;

/// Immutable, resolved build receipt; callers cannot manufacture a native role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildProduct {
    dom0: bool,
    kvm: bool,
    device_vm: bool,
}

impl BuildProduct {
    /// Resolve only compiler configuration emitted by the build-product tool.
    pub const fn current() -> Result<Self, UnresolvedBuildProduct> {
        if !cfg!(nv_rs_build_product_resolved) {
            return Err(UnresolvedBuildProduct);
        }
        Ok(Self {
            dom0: cfg!(nv_rs_vgx_dom0),
            kvm: cfg!(nv_rs_vgx_kvm),
            device_vm: cfg!(nv_rs_vgx_device_vm),
        })
    }

    /// The actual `os_is_vgx_hyper` predicate, independent of GPU state.
    pub const fn is_vgx_hyper(self) -> bool {
        self.dom0 || self.kvm || self.device_vm
    }

    /// Resolved NV_DOM0_KERNEL_PRESENT, NV_VGPU_KVM_BUILD, NV_DEVICE_VM_BUILD.
    pub const fn roles(self) -> [bool; 3] {
        [self.dom0, self.kvm, self.device_vm]
    }
}
