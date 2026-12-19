// SPDX-License-Identifier: MIT
#include <linux/delay.h>
#include "scheduling_adapter.h"
void nv_rs_os_busy_us(u32 us) { udelay(us); }
