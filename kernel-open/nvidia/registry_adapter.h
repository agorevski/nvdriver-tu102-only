/* SPDX-License-Identifier: MIT */
#ifndef NV_RS_REGISTRY_ADAPTER_H
#define NV_RS_REGISTRY_ADAPTER_H
#include <linux/types.h>
/* Borrow module-owned read-only load parameters during a live driver call. */
u32 nv_rs_registry_msi_options(const char **global, const char **per_device);
#endif
