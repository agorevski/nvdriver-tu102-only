//! Offline cross-check of RM controls the stock 580.178.04 driver served against our tables:
//! the command must be a known export and the parameter size the stock userspace sent must equal
//! our table size.
use nv_rs_core::rmapi::server::{control_info, control_size_matches};

#[test]
fn ga107m_rtx3050_580_additional_controls_match_sizes() {
    // Observed status=0 controls from stock 580.178.04 on GA107M (RTX 3050 Mobile, 10de:25a2)
    // across nvidia-smi -L, nvidia-smi, and cuda_basic.py.
    for (cmd, size) in [
        (0x0000_0101u32, 40u32),
        (0x2080_0102, 564),
        (0x2080_0110, 132),
        (0x2080_018e, 14408),
        (0x2080_121b, 9240),
        (0x2080_1802, 16),
        (0x2080_3002, 13344),
        (0x2080_852e, 528),
        (0x2080_a612, 11680),
        (0x2080_a618, 8620),
        (0x2081_0108, 992),
    ] {
        assert!(
            control_size_matches(cmd, size),
            "GA107M 580.178.04 control {cmd:#010x} (size {size}) missing or mismatched: {:?}",
            control_info(cmd)
        );
    }
}
