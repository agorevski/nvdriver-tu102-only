// SPDX-License-Identifier: MIT
/* Module-owned registry load parameters, read by the cold interrupt policy
 * and reported through /proc/driver/nvidia/params. */
#include "registry_adapter.h"
#include <linux/module.h>
#include <linux/moduleparam.h>
static char *registry_dwords;
static char *registry_dwords_per_device;
static unsigned int enable_msi = 1;
module_param_named(registry_dwords,registry_dwords,charp,0400);
MODULE_PARM_DESC(registry_dwords,"Global registry DWORD configuration key=value;key=value");
module_param_named(NVreg_RegistryDwords,registry_dwords,charp,0400);
module_param_named(NVreg_RegistryDwordsPerDevice,registry_dwords_per_device,charp,0400);
MODULE_PARM_DESC(NVreg_RegistryDwordsPerDevice,
                 "Per-PCI-function registry DWORD configuration (pci=DDDD:BB:DD.F;key=value;...) forwarded to GSP-RM");
module_param_named(NVreg_EnableMSI,enable_msi,uint,0400);
MODULE_PARM_DESC(NVreg_EnableMSI,"Default cold interrupt policy (1 enables MSI/MSI-X selection)");

u32 nv_rs_registry_msi_options(const char **global, const char **per_device)
{
    if (global) *global = registry_dwords;
    if (per_device) *per_device = registry_dwords_per_device;
    return enable_msi;
}
