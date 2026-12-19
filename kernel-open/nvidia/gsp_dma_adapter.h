/* SPDX-License-Identifier: MIT */
#ifndef NV_RS_GSP_DMA_ADAPTER_H
#define NV_RS_GSP_DMA_ADAPTER_H

#include <linux/types.h>

struct nv_rs_pci;

int nv_rs_gsp_radix3_alloc(struct nv_rs_pci *pci, const u8 *fw_bytes,
			   size_t fw_len, u64 *out_lvl0_dma, void **out_handle);
void nv_rs_gsp_radix3_free(void *handle);
void nv_rs_gsp_radix3_abandon_pci(void *handle);

#endif
