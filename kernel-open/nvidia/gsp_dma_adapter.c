// SPDX-License-Identifier: MIT
#include <linux/device.h>
#include <linux/dma-mapping.h>
#include <linux/errno.h>
#include <linux/mm.h>
#include <linux/pci.h>
#include <linux/slab.h>
#include <linux/string.h>
#include <linux/vmalloc.h>
#include <asm/barrier.h>
#include "gsp_dma_adapter.h"
#include "pci_adapter.h"

/* GSP Radix3 firmware tables always use 4 KiB entries,
 * independent of the host kernel PAGE_SIZE (4 KiB / 16 KiB / 64 KiB). */
#define NV_GSP_PAGE_SHIFT 12U
#define NV_GSP_PAGE_SIZE  (1UL << NV_GSP_PAGE_SHIFT)

struct nv_rs_gsp_radix3 {
	struct nv_rs_pci *pci;
	struct device *dev;
	struct page **data_pages;
	dma_addr_t *data_dmas;
	size_t num_data;
	void **lvl2_cpu;
	dma_addr_t *lvl2_dmas;
	size_t num_lvl2;
	void **lvl1_cpu;
	dma_addr_t *lvl1_dmas;
	size_t num_lvl1;
	void *lvl0_cpu;
	dma_addr_t lvl0_dma;
};

void nv_rs_gsp_radix3_free(void *handle)
{
	struct nv_rs_gsp_radix3 *r = handle;
	size_t i;

	if (!r)
		return;
	if (r->lvl0_cpu)
		dma_free_coherent(r->dev, NV_GSP_PAGE_SIZE, r->lvl0_cpu, r->lvl0_dma);
	/* Each count covers only the contiguous prefix of successful
	 * allocations (and mappings for data pages). No unused entries
	 * need inspecting, even after a failure on a large image. */
	for (i = 0; i < r->num_lvl1; ++i)
		dma_free_coherent(r->dev, NV_GSP_PAGE_SIZE,
				  r->lvl1_cpu[i], r->lvl1_dmas[i]);
	for (i = 0; i < r->num_lvl2; ++i)
		dma_free_coherent(r->dev, NV_GSP_PAGE_SIZE,
				  r->lvl2_cpu[i], r->lvl2_dmas[i]);
	for (i = 0; i < r->num_data; ++i) {
		dma_unmap_page(r->dev, r->data_dmas[i], PAGE_SIZE, DMA_TO_DEVICE);
		__free_page(r->data_pages[i]);
	}
	kvfree(r->lvl1_cpu);
	kvfree(r->lvl1_dmas);
	kvfree(r->lvl2_cpu);
	kvfree(r->lvl2_dmas);
	kvfree(r->data_pages);
	kvfree(r->data_dmas);
	if (r->pci)
		nv_rs_pci_put(r->pci);
	kfree(r);
}

/*
 * Drop the PCI lease of a radix3 image whose device can no longer be reset or
 * waited for. The pages, their DMA mappings and the table pages stay: firmware
 * may still read them, so this is a deliberate leak, like
 * nv_rs_dma_context_abandon_pci(). The caller verifies PCIe DMA quiescence
 * before calling; a handle that already lost its lease is left alone.
 */
void nv_rs_gsp_radix3_abandon_pci(void *handle)
{
	struct nv_rs_gsp_radix3 *r = handle;

	if (!r)
		return;
	if (r->pci) {
		nv_rs_pci_put(r->pci);
		r->pci = NULL;
	}
}

int nv_rs_gsp_radix3_alloc(struct nv_rs_pci *pci, const u8 *fw_bytes,
			   size_t fw_len, u64 *out_lvl0_dma, void **out_handle)
{
	struct nv_rs_gsp_radix3 *r;
	size_t num_gsp_pages, num_host_pages, last, num_lvl1, num_lvl2, i;

	BUILD_BUG_ON(PAGE_SIZE < NV_GSP_PAGE_SIZE ||
		     (PAGE_SIZE & (NV_GSP_PAGE_SIZE - 1)));

	if (!pci || !fw_bytes || fw_len == 0 || !out_lvl0_dma || !out_handle)
		return -EINVAL;
	if (fw_len > SIZE_MAX - PAGE_SIZE)
		return -EFBIG;
	*out_lvl0_dma = 0;
	*out_handle = NULL;
	if (!nv_rs_pci_get(pci))
		return -ENODEV;
	if (nv_rs_pci_is_removed(pci)) {
		nv_rs_pci_put(pci);
		return -ENODEV;
	}

	num_gsp_pages = (fw_len + NV_GSP_PAGE_SIZE - 1) >> NV_GSP_PAGE_SHIFT;
	num_host_pages = (fw_len + PAGE_SIZE - 1) >> PAGE_SHIFT;
	last = num_gsp_pages - 1;
	if (((last >> 27) + 1) != 1) {
		nv_rs_pci_put(pci);
		return -EFBIG;
	}
	num_lvl1 = (last >> 18) + 1;
	num_lvl2 = (last >> 9) + 1;

	r = kzalloc(sizeof(*r), GFP_KERNEL);
	if (!r) {
		nv_rs_pci_put(pci);
		return -ENOMEM;
	}
	r->pci = pci;
	r->dev = nv_rs_pci_device(pci);

	r->data_pages = kvcalloc(num_host_pages, sizeof(*r->data_pages), GFP_KERNEL);
	r->data_dmas = kvcalloc(num_host_pages, sizeof(*r->data_dmas), GFP_KERNEL);
	r->lvl2_cpu = kvcalloc(num_lvl2, sizeof(*r->lvl2_cpu), GFP_KERNEL);
	r->lvl2_dmas = kvcalloc(num_lvl2, sizeof(*r->lvl2_dmas), GFP_KERNEL);
	r->lvl1_cpu = kvcalloc(num_lvl1, sizeof(*r->lvl1_cpu), GFP_KERNEL);
	r->lvl1_dmas = kvcalloc(num_lvl1, sizeof(*r->lvl1_dmas), GFP_KERNEL);
	if (!r->data_pages || !r->data_dmas || !r->lvl2_cpu || !r->lvl2_dmas ||
	    !r->lvl1_cpu || !r->lvl1_dmas) {
		nv_rs_gsp_radix3_free(r);
		return -ENOMEM;
	}

	for (i = 0; i < num_host_pages; ++i) {
		size_t off = i << PAGE_SHIFT;
		size_t chunk = min_t(size_t, PAGE_SIZE, fw_len - off);
		/* Full pages are overwritten before mapping; only the last
		 * partial page needs allocation-time zero padding. */
		struct page *pg = alloc_page(GFP_KERNEL |
					     (chunk < PAGE_SIZE ? __GFP_ZERO : 0));
		dma_addr_t dma;
		if (!pg) {
			nv_rs_gsp_radix3_free(r);
			return -ENOMEM;
		}
		/* Private normal memory until dma_map_page publishes it. The
		 * zeroed allocation also preserves padding on the final page. */
		memcpy(page_address(pg), fw_bytes + off, chunk);
		dma = dma_map_page(r->dev, pg, 0, PAGE_SIZE, DMA_TO_DEVICE);
		if (dma_mapping_error(r->dev, dma)) {
			__free_page(pg);
			nv_rs_gsp_radix3_free(r);
			return -EIO;
		}
		r->data_pages[i] = pg;
		r->data_dmas[i] = dma;
		++r->num_data;
	}

	for (i = 0; i < num_lvl2; ++i) {
		u64 *pt;
		size_t j, base = i * 512;

		r->lvl2_cpu[i] = dma_alloc_coherent(r->dev, NV_GSP_PAGE_SIZE,
						    &r->lvl2_dmas[i],
						    GFP_KERNEL);
		if (!r->lvl2_cpu[i]) {
			nv_rs_gsp_radix3_free(r);
			return -ENOMEM;
		}
		++r->num_lvl2;
		pt = r->lvl2_cpu[i];
		for (j = 0; j < 512 && base + j < num_gsp_pages; ++j) {
			size_t gsp_off = (base + j) << NV_GSP_PAGE_SHIFT;
			size_t hp = gsp_off >> PAGE_SHIFT;
			size_t page_off = gsp_off & (PAGE_SIZE - 1);

			pt[j] = (u64)r->data_dmas[hp] + (u64)page_off;
		}
	}

	for (i = 0; i < num_lvl1; ++i) {
		u64 *pt;
		size_t j, base = i * 512;

		r->lvl1_cpu[i] = dma_alloc_coherent(r->dev, NV_GSP_PAGE_SIZE,
						    &r->lvl1_dmas[i],
						    GFP_KERNEL);
		if (!r->lvl1_cpu[i]) {
			nv_rs_gsp_radix3_free(r);
			return -ENOMEM;
		}
		++r->num_lvl1;
		pt = r->lvl1_cpu[i];
		for (j = 0; j < 512 && base + j < num_lvl2; ++j)
			pt[j] = (u64)r->lvl2_dmas[base + j];
	}

	r->lvl0_cpu = dma_alloc_coherent(r->dev, NV_GSP_PAGE_SIZE, &r->lvl0_dma,
					 GFP_KERNEL);
	if (!r->lvl0_cpu) {
		nv_rs_gsp_radix3_free(r);
		return -ENOMEM;
	}
	for (i = 0; i < num_lvl1; ++i)
		((u64 *)r->lvl0_cpu)[i] = (u64)r->lvl1_dmas[i];

	dma_wmb();
	*out_lvl0_dma = (u64)r->lvl0_dma;
	*out_handle = r;
	return 0;
}
