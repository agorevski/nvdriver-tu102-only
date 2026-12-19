// SPDX-License-Identifier: MIT
#include <linux/ktime.h>
#include "clock_adapter.h"
u64 nv_rs_clock_monotonic_ns(void)
{
    return ktime_get_ns();
}
