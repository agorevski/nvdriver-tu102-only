/* SPDX-License-Identifier: MIT */
#ifndef NV_RS_REGISTRY_ADAPTER_H
#define NV_RS_REGISTRY_ADAPTER_H
#ifdef NV_RS_REGISTRY_FIXTURE
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
typedef uint32_t u32;
#else
#include <linux/types.h>
#endif
struct nv_rs_registry;
#ifndef NV_RS_REGISTRY_FIXTURE
/* Borrow module-owned read-only load parameters during a live driver call. */
u32 nv_rs_registry_msi_options(const char **global, const char **per_device);
#endif
/* CPU-only immutable module-option snapshot. Caller serializes writes/close
 * against reads, holds owning GPU/system lifetime, and uses process context. */
int nv_rs_registry_open(struct nv_rs_registry **out);
int nv_rs_registry_close(struct nv_rs_registry *context);
/* NV status is separate from unavailable Linux execution. Value is unchanged
 * for any executed nonzero NV status, matching RmReadRegistryDword. */
int nv_rs_registry_read(struct nv_rs_registry *context, const char *key,
                        u32 *nv_status, u32 *value);
/* Internal registry writes: per_gpu=false selects the global configuration.
 * Type1 DWORD requires four bytes; type2 binary and type3 STRING own raw bytes.
 * String storage preserves supplied length/NUL bytes; no implicit defaults. */
/* Caller provides at least one writable buffer byte even for requested size0,
 * matching original output clearing. Missing/short leaves length0 and byte0. */
int nv_rs_registry_read_string(struct nv_rs_registry *,const char *key,
                               u32 *nv_status,void *buffer,u32 *bytes);
int nv_rs_registry_write(struct nv_rs_registry *context, bool per_gpu,
                         const char *key, u32 type, const void *data, size_t bytes);
#endif
