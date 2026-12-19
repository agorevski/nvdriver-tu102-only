// SPDX-License-Identifier: GPL-2.0
/* Linux ownership/access adapter. GPU algorithms and ordering live in Rust. */
#ifdef NV_RS_PCI_HOST_FIXTURE
#include "pci_mock.h"
#else
#include <linux/pci.h>
#include <linux/string.h>
#include <linux/io.h>
#include <linux/slab.h>
#include <linux/mutex.h>
#include <linux/kref.h>
#include <linux/dma-mapping.h>
#endif
#include "pci_adapter.h"
struct nv_rs_pci {
    struct pci_dev *pdev;
    void __iomem *bar0;
    resource_size_t length;
    struct mutex access;
    struct kref refs;
    bool removed;
    unsigned int dma_bits;
    unsigned int dma_users;
};
static void nv_rs_pci_release(struct kref *ref)
{
    struct nv_rs_pci *p = container_of(ref, struct nv_rs_pci, refs);
    pci_clear_master(p->pdev);
    pci_iounmap(p->pdev, p->bar0);
    pci_release_region(p->pdev, 0);
    pci_disable_device(p->pdev);
    pci_dev_put(p->pdev);
    kfree(p);
}
bool nv_rs_pci_get(struct nv_rs_pci *p)
{
    return p && kref_get_unless_zero(&p->refs);
}
void nv_rs_pci_put(struct nv_rs_pci *p)
{
    if (p) kref_put(&p->refs, nv_rs_pci_release);
}
struct device *nv_rs_pci_device(struct nv_rs_pci *p)
{
    return p ? &p->pdev->dev : NULL;
}
bool nv_rs_pci_is_removed(struct nv_rs_pci *p)
{
    return !p || READ_ONCE(p->removed) || pci_dev_is_disconnected(p->pdev);
}
void nv_rs_pci_mark_removed(struct nv_rs_pci *p)
{
    if (!p) return;
    mutex_lock(&p->access);
    WRITE_ONCE(p->removed, true);
    mutex_unlock(&p->access);
}
int nv_rs_pci_open(struct pci_dev *pdev, struct nv_rs_pci **out)
{
    struct nv_rs_pci *p;
    int error;
    if (!out) return -EINVAL;
    *out = NULL;
    /* Refuse to steal hardware from another driver or open unclaimed BARs. */
    if (!pdev || !pdev->driver || strcmp(pdev->driver->name, "nvidia_rs"))
        return -EPERM;
#ifdef NV_RS_PCI_TEST_EDU
    /* Guest-test build only. Production never admits this emulated device. */
    if (pdev->vendor != 0x1234 || pdev->device != 0x11e8) return -ENODEV;
#else
    if (pdev->vendor != 0x10de || (pdev->class >> 16) != PCI_BASE_CLASS_DISPLAY ||
        (((pdev->class >> 8) & 0xff) != 0 && ((pdev->class >> 8) & 0xff) != 2))
        return -ENODEV;
#endif
    if (!(pci_resource_flags(pdev, 0) & IORESOURCE_MEM) ||
        !pci_resource_start(pdev, 0) || pci_resource_len(pdev, 0) < 0xa04)
        return -ENXIO;
    p = kzalloc(sizeof(*p), GFP_KERNEL);
    if (!p) return -ENOMEM;
    p->pdev = pci_dev_get(pdev);
    error = pci_enable_device_mem(pdev);
    if (error) goto fail_reference;
    error = pci_request_region(pdev, 0, "nvidia_rs");
    if (error) goto fail_enable;
    p->length = pci_resource_len(pdev, 0);
    p->bar0 = pci_iomap(pdev, 0, 0);
    if (!p->bar0) { error = -ENOMEM; goto fail_region; }
    /* Matches original probe's conservative initial addressability. A chip/HAL
     * must request a proven wider mask before wider DMA addresses are used. */
    error = dma_set_mask_and_coherent(&pdev->dev, DMA_BIT_MASK(32));
    if (error) goto fail_mapping;
    p->dma_bits = 32;
    mutex_init(&p->access);
    kref_init(&p->refs);
    *out = p;
    return 0;
fail_mapping:
    pci_iounmap(pdev, p->bar0);
fail_region:
    pci_release_region(pdev, 0);
fail_enable:
    pci_disable_device(pdev);
fail_reference:
    pci_dev_put(p->pdev);
    kfree(p);
    return error;
}
int nv_rs_pci_negotiate_dma(struct nv_rs_pci *p, unsigned int bits)
{
    int error;
    if (!p || bits < 32 || bits > 64) return -EINVAL;
    mutex_lock(&p->access);
    if (nv_rs_pci_is_removed(p)) error = -ENODEV;
    else if (p->dma_users && bits != p->dma_bits) error = -EBUSY;
    else {
        error = dma_set_mask_and_coherent(&p->pdev->dev, DMA_BIT_MASK(bits));
        if (!error) p->dma_bits = bits;
    }
    mutex_unlock(&p->access);
    return error;
}
int nv_rs_pci_dma_acquire(struct nv_rs_pci *p, unsigned int bits)
{
    int error = 0;
    if (!p || bits < 32 || bits > 64) return -EINVAL;
    mutex_lock(&p->access);
    if (nv_rs_pci_is_removed(p)) error = -ENODEV;
    else if (p->dma_users == UINT_MAX) error = -EOVERFLOW;
    else if (p->dma_users && p->dma_bits != bits) error = -EBUSY;
    else {
        if (p->dma_bits != bits)
            error = dma_set_mask_and_coherent(&p->pdev->dev, DMA_BIT_MASK(bits));
        if (!error) { p->dma_bits = bits; p->dma_users++; }
    }
    mutex_unlock(&p->access);
    return error;
}
void nv_rs_pci_dma_release(struct nv_rs_pci *p)
{
    if (!p) return;
    mutex_lock(&p->access);
    if (!WARN_ON_ONCE(!p->dma_users)) p->dma_users--;
    mutex_unlock(&p->access);
}
int nv_rs_pci_bus_master(struct nv_rs_pci *p, bool enable)
{
    int error = 0;
    if (!p) return -EINVAL;
    mutex_lock(&p->access);
    if (nv_rs_pci_is_removed(p)) error = -ENODEV;
    else if (enable) pci_set_master(p->pdev);
    else pci_clear_master(p->pdev);
    mutex_unlock(&p->access);
    return error;
}
int nv_rs_pci_function_present(struct nv_rs_pci *p, u32 domain, u32 bus,
                               u32 slot, u32 function, bool *present)
{
    struct pci_dev *target;
    int error = 0;
    if (!present) return -EINVAL;
    *present = false;
    /* Linux takes a signed int domain, an 8-bit bus and PCI_DEVFN(slot,fn).
     * Validate before casts/macros: malformed addresses must never alias a BDF. */
    if (!p || domain > INT_MAX || bus > 255 || slot > 31 || function > 7)
        return -EINVAL;
    mutex_lock(&p->access);
    if (nv_rs_pci_is_removed(p)) error = -ENODEV;
    else {
        target = pci_get_domain_bus_and_slot((int)domain, bus,
                                             PCI_DEVFN(slot, function));
        if (target) {
            *present = !pci_dev_is_disconnected(target);
            pci_dev_put(target);
        }
    }
    mutex_unlock(&p->access);
    return error;
}
int nv_rs_pci_read_config32(struct nv_rs_pci *p, u32 domain, u32 bus,
                           u32 slot, u32 function, u32 offset, u32 *value)
{
    struct pci_dev *target;
    int error = 0;
    u32 result = 0;
    if (!value) return -EINVAL;
    *value = 0;
    if (!p || domain > INT_MAX || bus > 255 || slot > 31 || function > 7 ||
        (offset & 3)) return -EINVAL;
    if (offset > 0xffc) return -ERANGE;
    mutex_lock(&p->access);
    if (nv_rs_pci_is_removed(p)) { error = -ENODEV; goto unlock; }
    target = pci_get_domain_bus_and_slot((int)domain, bus, PCI_DEVFN(slot, function));
    if (!target) { error = -ENOENT; goto unlock; }
    if (pci_dev_is_disconnected(target)) error = -ENODEV;
    else if (pci_read_config_dword(target, offset, &result) != PCIBIOS_SUCCESSFUL)
        error = -EIO;
    else *value = result;
    pci_dev_put(target);
unlock:
    mutex_unlock(&p->access);
    return error;
}
static int nv_rs_pci_access(struct nv_rs_pci *p, u64 offset, u32 *value, bool write)
{
    int error = 0;
    if (!p || !value || (offset & 3)) return -EINVAL;
    mutex_lock(&p->access);
    if (nv_rs_pci_is_removed(p)) error = -ENODEV;
    else if (p->length < 4 || offset > p->length - 4) error = -ERANGE;
    else if (write) writel(*value, p->bar0 + offset);
    else *value = readl(p->bar0 + offset);
    mutex_unlock(&p->access);
    return error;
}
int nv_rs_pci_read32(struct nv_rs_pci *p, u64 offset, u32 *value)
{
    return nv_rs_pci_access(p, offset, value, false);
}
int nv_rs_pci_write32(struct nv_rs_pci *p, u64 offset, u32 value)
{
    return nv_rs_pci_access(p, offset, &value, true);
}
/* Explicit readback for a caller-selected safe register, never unconditional
 * offset-zero reads after writes: register side effects are chip-specific. */
int nv_rs_pci_flush32(struct nv_rs_pci *p, u64 offset, u32 *value)
{
    return nv_rs_pci_read32(p, offset, value);
}

/* BAR mappings remain alive under the IRQ owner's lease. Lifecycle contract:
 * mask, synchronize and close IRQs before mark_removed/drop. Control register
 * RMWs still require chip-specific locking by the HAL. */
static int nv_rs_pci_irq_access(struct nv_rs_pci *p, u64 offset, u32 *value, bool write)
{
    if (!p || !value || (offset & 3)) return -EINVAL;
    if (nv_rs_pci_is_removed(p)) return -ENODEV;
    if (p->length < 4 || offset > p->length - 4) return -ERANGE;
    if (write) writel(*value, p->bar0 + offset);
    else *value = readl(p->bar0 + offset);
    return 0;
}
int nv_rs_pci_read32_irq(struct nv_rs_pci *p, u64 offset, u32 *value)
{ return nv_rs_pci_irq_access(p, offset, value, false); }
int nv_rs_pci_write32_irq(struct nv_rs_pci *p, u64 offset, u32 value)
{ return nv_rs_pci_irq_access(p, offset, &value, true); }
