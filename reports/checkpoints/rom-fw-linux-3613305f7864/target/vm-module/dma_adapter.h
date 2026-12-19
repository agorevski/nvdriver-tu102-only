/* SPDX-License-Identifier: GPL-2.0 */
#ifndef NV_RS_DMA_ADAPTER_H
#define NV_RS_DMA_ADAPTER_H
#include <linux/types.h>
struct nv_rs_pci;
struct nv_rs_dma_context;
struct nv_rs_dma_backing {
    u64 token, cpu_token, bytes, alignment;
    u32 coherent, reserved;
};
struct nv_rs_dma_mapping { u64 token, address, bytes; };
/* Caller must own/enabled device and negotiate its DMA masks before creation.
 * Context holds a PCI lease; close succeeds only after every allocation
 * has been explicitly unmapped and freed. Never call on a foreign-owned GPU.
 * The owner serializes close against every context operation; the internal
 * mutex serializes slot operations, not raw-pointer context lifetime.
 * PCI references do not pin module text; the enclosing GPU/driver owner must
 * keep code loaded until the context is closed. */
int nv_rs_dma_context_create(struct nv_rs_pci *, unsigned int dma_bits,
                            struct nv_rs_dma_context **);
int nv_rs_dma_context_close(struct nv_rs_dma_context *);
int nv_rs_dma_allocate(struct nv_rs_dma_context *, u64 bytes, u64 alignment,
                       struct nv_rs_dma_backing *);
int nv_rs_dma_map(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *,
                  struct nv_rs_dma_mapping *);
int nv_rs_dma_sync_device(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *,
                          const struct nv_rs_dma_mapping *, u64 offset, u64 bytes);
int nv_rs_dma_sync_cpu(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *,
                       const struct nv_rs_dma_mapping *, u64 offset, u64 bytes);
int nv_rs_dma_unmap(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *,
                    const struct nv_rs_dma_mapping *);
int nv_rs_dma_release(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *);
/* CPU access to coherent backing. Buffers are validated kernel memory, never
 * user pointers. Caller proves GPU quiescence/ownership for the copied range. */
int nv_rs_dma_read(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *,
                    u64 offset, void *destination, u64 bytes);
int nv_rs_dma_write(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *,
                     u64 offset, const void *source, u64 bytes);
/* Full system-memory publication fence; not a GPU cache/TLB invalidation. */
int nv_rs_dma_flush_sysmem(struct nv_rs_dma_context *, const struct nv_rs_dma_backing *);
#endif
