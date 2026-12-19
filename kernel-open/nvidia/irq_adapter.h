/* SPDX-License-Identifier: MIT */
#ifndef NV_RS_IRQ_ADAPTER_H
#define NV_RS_IRQ_ADAPTER_H
#ifndef NV_RS_IRQ_HOST_FIXTURE
#include <linux/types.h>
#endif
struct nv_rs_pci;
struct nv_rs_irq;
#define NV_RS_IRQ_MAX_VECTORS 8U
#define NV_RS_IRQ_MSIX 1U
#define NV_RS_IRQ_MSI 2U
#define NV_RS_IRQ_INTX 4U
#define NV_RS_IRQ_NONE 0U
#define NV_RS_IRQ_HANDLED 1U
#define NV_RS_IRQ_WAKE_THREAD 2U
struct nv_rs_irq_ops {
    int (*mask)(void *context);
    int (*unmask)(void *context);
    unsigned int (*top)(void *context, unsigned int vector);
    void (*thread)(void *context, unsigned int vector);
};
/* HAL callbacks own source acknowledgement/masking; no default acknowledgement.
 * context must remain valid until successful close. Mask/unmask run in process
 * context; top runs hardirq and must not sleep. Thread must be non-null. */
int nv_rs_irq_prepare(struct nv_rs_pci *pci, unsigned int allowed,
                     unsigned int max_vectors, const struct nv_rs_irq_ops *ops,
                     void *context, struct nv_rs_irq **out);
int nv_rs_irq_bind(struct nv_rs_irq *, const struct nv_rs_irq_ops *, void *context);
int nv_rs_irq_arm(struct nv_rs_irq *irq);
int nv_rs_irq_quiesce(struct nv_rs_irq *irq);
/* Failed mask retains every handler/vector/PCI/module lease for retry. */
int nv_rs_irq_close(struct nv_rs_irq *irq);
int nv_rs_irq_close_lost(struct nv_rs_irq *irq);
unsigned int nv_rs_irq_vectors(const struct nv_rs_irq *irq);
unsigned int nv_rs_irq_mode(const struct nv_rs_irq *irq);
#endif
