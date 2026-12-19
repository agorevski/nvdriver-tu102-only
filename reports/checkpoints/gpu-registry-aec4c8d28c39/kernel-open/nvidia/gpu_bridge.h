/* SPDX-License-Identifier: GPL-2.0 */
#ifndef NV_RS_GPU_BRIDGE_H
#define NV_RS_GPU_BRIDGE_H
#include <linux/types.h>
struct nv_rs_probe_info {
    u16 vendor, device, subvendor, subdevice;
    u32 boot0, boot1, boot42;
};
struct nv_rs_pci;
struct nv_rs_gpu_key { u32 index,reserved; u64 generation; };
/* Internal prepared-instance key; neither a CUDA GPU_ID nor readiness. Driver
 * base remains owned until retire has unpublished it before final release. */
int nv_rs_gpu_registry_publish(void *storage,struct nv_rs_pci *,struct nv_rs_gpu_key *);
int nv_rs_gpu_registry_retire(void *storage,const struct nv_rs_gpu_key *);
unsigned long nv_rs_gpu_registry_lock(void);
void nv_rs_gpu_registry_unlock(unsigned long flags);
size_t nv_rs_gpu_state_size(void);
size_t nv_rs_gpu_state_align(void);
int nv_rs_gpu_prepare(struct nv_rs_pci *, const struct nv_rs_probe_info *, void *storage);
/* Lock/unlock must both be provided or both NULL. NULL makes locked register
 * acquisition unsupported. Callback/context lifetime covers every GPU lease. */
int nv_rs_gpu_prepare_owned(struct nv_rs_pci *, const struct nv_rs_probe_info *,
        void *storage, void *owner, void (*destroy)(void *), void (*retry)(void *),
        int (*lock)(void *), void (*unlock)(void *));
int nv_rs_gpu_close(void *storage);
int nv_rs_gpu_set_cleanup(void *storage, void *owner,
        void (*destroy)(void *), void (*retry)(void *));
void nv_rs_gpu_mark_removed(void *storage);
void nv_rs_gpu_release_driver(void *storage);
void nv_rs_gpu_retry_cleanup(void *storage);
#endif
