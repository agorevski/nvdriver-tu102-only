// SPDX-License-Identifier: GPL-2.0
/* Linux IRQ lifetime adapter. Actual GPU interrupt semantics are HAL callbacks. */
#ifdef NV_RS_IRQ_HOST_FIXTURE
#include "irq_mock.h"
#else
#include <linux/pci.h>
#include <linux/interrupt.h>
#include <linux/slab.h>
#include <linux/mutex.h>
#include <linux/module.h>
#endif
#include "pci_adapter.h"
#include "irq_adapter.h"
struct nv_rs_irq_vector { struct nv_rs_irq *owner; unsigned int index; int linux_irq; bool requested; };
struct nv_rs_irq {
    struct nv_rs_pci *pci;
    struct pci_dev *pdev;
    struct mutex transition;
    struct nv_rs_irq_ops ops;
    void *context;
    unsigned int count, mode;
    bool armed, lines_enabled;
    struct nv_rs_irq_vector vectors[];
};
static irqreturn_t nv_rs_irq_top(int number, void *cookie)
{
    struct nv_rs_irq_vector *v = cookie;
    struct nv_rs_irq *owner = v->owner;
    unsigned int result;
    (void)number;
    if (!READ_ONCE(owner->armed) || nv_rs_pci_is_removed(owner->pci))
        return IRQ_NONE;
    result = owner->ops.top(owner->context, v->index);
    if (result == NV_RS_IRQ_HANDLED) return IRQ_HANDLED;
    if (result == NV_RS_IRQ_WAKE_THREAD) return IRQ_WAKE_THREAD;
    return IRQ_NONE;
}
static irqreturn_t nv_rs_irq_thread(int number, void *cookie)
{
    struct nv_rs_irq_vector *v = cookie;
    struct nv_rs_irq *owner = v->owner;
    (void)number;
    if (!READ_ONCE(owner->armed) || nv_rs_pci_is_removed(owner->pci)) return IRQ_NONE;
    owner->ops.thread(owner->context, v->index);
    return IRQ_HANDLED;
}
static void nv_rs_irq_free_handlers(struct nv_rs_irq *owner)
{
    unsigned int i;
    for (i = 0; i < owner->count; i++) {
        struct nv_rs_irq_vector *v = &owner->vectors[i];
        if (v->requested) {
            synchronize_irq(v->linux_irq);
            free_irq(v->linux_irq, v);
            v->requested = false;
        }
    }
}
int nv_rs_irq_prepare(struct nv_rs_pci *pci, unsigned int allowed,
                     unsigned int max_vectors, const struct nv_rs_irq_ops *ops,
                     void *context, struct nv_rs_irq **out)
{
    struct nv_rs_irq *owner;
    unsigned int i, flags = 0;
    int error;
    if (!out) return -EINVAL;
    *out = NULL;
    if (!pci || !ops || !ops->mask || !ops->unmask || !ops->top || !ops->thread ||
        !context || !max_vectors || max_vectors > NV_RS_IRQ_MAX_VECTORS || !allowed || (allowed & ~7U)) return -EINVAL;
    if (!nv_rs_pci_get(pci)) return -ENODEV;
    if (nv_rs_pci_is_removed(pci)) { error = -ENODEV; goto fail_lease; }
    if (!try_module_get(THIS_MODULE)) { error = -ENODEV; goto fail_lease; }
    owner = kzalloc(sizeof(*owner) + max_vectors * sizeof(owner->vectors[0]), GFP_KERNEL);
    if (!owner) { error = -ENOMEM; goto fail_module; }
    owner->pci = pci;
    owner->pdev = to_pci_dev(nv_rs_pci_device(pci));
    owner->ops = *ops;
    owner->context = context;
    mutex_init(&owner->transition);
    error = ops->mask(context);
    if (error) goto fail_owner;
    if (allowed & NV_RS_IRQ_MSIX) flags |= PCI_IRQ_MSIX;
    if (allowed & NV_RS_IRQ_MSI) flags |= PCI_IRQ_MSI;
    if (allowed & NV_RS_IRQ_INTX) flags |= PCI_IRQ_LEGACY;
    error = pci_alloc_irq_vectors(owner->pdev, 1, max_vectors, flags);
    if (error < 0) goto fail_owner;
    owner->count = error;
    owner->mode = owner->pdev->msix_enabled ? NV_RS_IRQ_MSIX : owner->pdev->msi_enabled ? NV_RS_IRQ_MSI : NV_RS_IRQ_INTX;
    if (owner->mode == NV_RS_IRQ_INTX && owner->count != 1) { error = -EINVAL; goto fail_vectors; }
    for (i = 0; i < owner->count; i++) {
        struct nv_rs_irq_vector *v = &owner->vectors[i];
        unsigned long irqflags = owner->mode == NV_RS_IRQ_INTX ? IRQF_SHARED : IRQF_NO_AUTOEN;
        v->owner = owner; v->index = i;
        v->linux_irq = pci_irq_vector(owner->pdev, i);
        if (v->linux_irq < 0) { error = v->linux_irq; goto fail_handlers; }
        error = request_threaded_irq(v->linux_irq, nv_rs_irq_top, nv_rs_irq_thread,
                                     irqflags, "nvidia_rs", v);
        if (error) goto fail_handlers;
        v->requested = true;
    }
    if (nv_rs_pci_is_removed(pci)) { error = -ENODEV; goto fail_handlers; }
    *out = owner;
    return 0;
fail_handlers:
    nv_rs_irq_free_handlers(owner);
fail_vectors:
    pci_free_irq_vectors(owner->pdev);
fail_owner:
    kfree(owner);
fail_module:
    module_put(THIS_MODULE);
fail_lease:
    nv_rs_pci_put(pci);
    return error;
}
int nv_rs_irq_arm(struct nv_rs_irq *owner)
{
    unsigned int i;
    int error = 0;
    if (!owner) return -EINVAL;
    mutex_lock(&owner->transition);
    if (owner->armed) { error = -EBUSY; goto done; }
    if (nv_rs_pci_is_removed(owner->pci)) { error = -ENODEV; goto done; }
    if (owner->mode != NV_RS_IRQ_INTX) {
        for (i = 0; i < owner->count; i++) enable_irq(owner->vectors[i].linux_irq);
        owner->lines_enabled = true;
    }
    /* IRQ handlers must be armed before a source can interrupt on unmask. */
    WRITE_ONCE(owner->armed, true);
    error = owner->ops.unmask(owner->context);
    if (error) {
        int mask_error = owner->ops.mask(owner->context);
        if (mask_error && !nv_rs_pci_is_removed(owner->pci)) {
            /* Hardware may still interrupt: retain enabled live handlers. */
            error = mask_error; goto done;
        }
        WRITE_ONCE(owner->armed, false);
        if (owner->lines_enabled) {
            for (i = 0; i < owner->count; i++) disable_irq(owner->vectors[i].linux_irq);
            owner->lines_enabled = false;
        }
    }
done:
    mutex_unlock(&owner->transition);
    return error;
}
int nv_rs_irq_quiesce(struct nv_rs_irq *owner)
{
    unsigned int i;
    int error = 0;
    if (!owner) return -EINVAL;
    mutex_lock(&owner->transition);
    if (owner->armed && !nv_rs_pci_is_removed(owner->pci)) {
        error = owner->ops.mask(owner->context);
        if (error) goto done;
    }
    WRITE_ONCE(owner->armed, false);
    if (owner->lines_enabled) {
        for (i = 0; i < owner->count; i++) disable_irq(owner->vectors[i].linux_irq);
        owner->lines_enabled = false;
    }
    for (i = 0; i < owner->count; i++) synchronize_irq(owner->vectors[i].linux_irq);
done:
    mutex_unlock(&owner->transition);
    return error;
}
int nv_rs_irq_close(struct nv_rs_irq *owner)
{
    int error;
    if (!owner) return -EINVAL;
    error = nv_rs_irq_quiesce(owner);
    if (error) return error;
    nv_rs_irq_free_handlers(owner);
    pci_free_irq_vectors(owner->pdev);
    nv_rs_pci_put(owner->pci);
    kfree(owner);
    module_put(THIS_MODULE);
    return 0;
}
unsigned int nv_rs_irq_vectors(const struct nv_rs_irq *owner) { return owner ? owner->count : 0; }
unsigned int nv_rs_irq_mode(const struct nv_rs_irq *owner) { return owner ? owner->mode : 0; }
