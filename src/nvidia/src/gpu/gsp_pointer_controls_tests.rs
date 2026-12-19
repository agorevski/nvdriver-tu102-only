extern crate std;
use super::*;
use crate::rmapi::control_table::METHODS;
use std::collections::BTreeSet;

/// `holds_user_pointer` binary-searches the `NvP64` list, so it is sorted and unique; the second
/// list holds only what the first does not.
#[test]
fn pointer_lists_are_sorted_unique_and_disjoint() {
    assert!(NVP64_CONTROLS_580.windows(2).all(|w| w[0] < w[1]));
    let others: BTreeSet<u32> = POINTER_CONTROLS.iter().copied().collect();
    assert_eq!(others.len(), POINTER_CONTROLS.len());
    for &cmd in POINTER_CONTROLS.iter() {
        assert!(NVP64_CONTROLS_580.binary_search(&cmd).is_err(), "{cmd:#x}");
    }
}

/// No control on the lists goes to GSP-RM flat. Without the check,
/// `gsp_bringup::forward_escape` would forward NV2080_CTRL_CMD_GPU_EXEC_REG_OPS (0x20800122,
/// NvP64 regOps, ctrl2080gpu.h:743) and NV2080_CTRL_CMD_FB_GET_BAR1_OFFSET
/// (0x20801310) flat whenever `Node::escape_target_gpu_id` finds the object in `Node::classes`.
#[test]
fn no_pointer_control_is_forwarded_flat() {
    {
        for &cmd in NVP64_CONTROLS_580.iter().chain(POINTER_CONTROLS.iter()) {
            assert!(holds_user_pointer(cmd), "{cmd:#x}");
        }
        for cmd in [
            0x2080_0122, // GPU_EXEC_REG_OPS
            0x2080_1310, // FB_GET_BAR1_OFFSET
            0x2080_110b, // FIFO_DISABLE_CHANNELS
            0x83de_0315, // DEBUG_READ_MEMORY
            0x83de_0316, // DEBUG_WRITE_MEMORY
            0x2080_2204, // RC_READ_VIRTUAL_MEM
        ] {
            assert!(holds_user_pointer(cmd), "{cmd:#x}");
        }
        // the V2 forms carry their lists inline and still go
        for cmd in [
            0x2080_0102, // GPU_GET_INFO_V2
            0x2080_0110, // GPU_GET_NAME_STRING
            0x2080_1303, // FB_GET_INFO_V2
            0x2080_1823, // BUS_GET_INFO_V2
            0x0080_0292, // GPU_GET_CLASSLIST_V2
        ] {
            assert!(!holds_user_pointer(cmd), "{cmd:#x}");
        }
    }
}

/// The three exported controls flagged ROUTE_TO_PHYSICAL that FINN does not serialize in
/// 580.178.04: DEFERRED_API, DEFERRED_API_INTERNAL and MIGRATE_ENGINE_CTX_DATA.
const STOCK_FLAT: [u32; 3] = [0x5080_0101, 0x5080_0104, 0xb06f_010d];

/// Stock forwards these three to GSP-RM as they are: `serverSerializeCtrlDown` returns with the
/// block unchanged (rmapi_finn.c:86-88) and `rmresControl_Prologue_IMPL`
/// sends `NV_RM_RPC_CONTROL` (resource.c:289). So they hold an `NvP64` but are on no list, and
/// they go to GSP-RM flat. The original 580.178.04 method table
/// (`control_table::METHODS`) flags each of them ROUTE_TO_PHYSICAL (0x40) as well.
#[test]
fn route_to_physical_controls_stock_forwards_flat_still_go() {
    const ROUTE_TO_PHYSICAL: u32 = 0x40;
    for cmd in STOCK_FLAT {
        let mut entries = METHODS.iter().filter(|m| m.id == cmd).peekable();
        assert!(entries.peek().is_some(), "{cmd:#x} not exported");
        for m in entries {
            assert_ne!(
                m.flags & ROUTE_TO_PHYSICAL,
                0,
                "{cmd:#x} flags {:#x}",
                m.flags
            );
        }
        assert!(!POINTER_CONTROLS.contains(&cmd), "{cmd:#x}");
        assert!(NVP64_CONTROLS_580.binary_search(&cmd).is_err(), "{cmd:#x}");
        assert!(!holds_user_pointer(cmd), "{cmd:#x}");
    }
}

/// Every control the RM API node copies a nested buffer for keeps the user's pointer in its flat
/// block, so none of them goes to GSP-RM flat. Probed over the control table and
/// stock's deprecated converter table (rmapi_deprecated_control.c:78-88), which is not exported.
#[test]
fn nested_buffer_controls_never_go_flat() {
    type Node = crate::rmapi::node::ControlNode<4, 16>;
    let deprecated = [
        0x0000_0101,
        0x2080_0802,
        0x2080_1802,
        0x0080_1c01,
        0x2080_0101,
        0x0073_136a,
        0x0080_1b01,
        0x2080_1301,
    ];
    let mut planned = BTreeSet::new();
    for cmd in METHODS.iter().map(|m| m.id).chain(deprecated) {
        let mut top = [0u8; 0x20];
        top[8..12].copy_from_slice(&cmd.to_le_bytes());
        // a count of 1 in either of the first two words, a user pointer in each of the next two
        let mut params = [0u8; 32];
        params[0] = 1;
        params[4] = 1;
        params[8..16].copy_from_slice(&0x7fff_0000_1000u64.to_le_bytes());
        params[16..24].copy_from_slice(&0x7fff_0000_2000u64.to_le_bytes());
        for len in [16usize, 24, 32] {
            if Node::nested_plan(&top, &params[..len]).is_some() {
                planned.insert(cmd);
                assert!(holds_user_pointer(cmd), "{cmd:#x}");
            }
        }
    }
    assert!(
        planned.len() >= 15,
        "the nested-buffer plans moved: {planned:x?}"
    );
}

#[test]
fn ga10x_route_refuses_v1_caps_controls_without_a_nested_buffer() {
    for cmd in [
        0x0080_1102,
        0x0080_1301,
        0x0080_1401,
        0x0080_1701,
        0x0080_1801,
        0x2080_2a01,
    ] {
        assert!(!ga10x_route_forwards_flat(cmd, true), "{cmd:#x}");
    }
}

/// The GA10x route (`gsp_route::pre`) never forwards a pointer control flat, whether or not
/// the caller's block came with a nested buffer: every `NvP64` control and every
/// POINTER_CONTROLS entry. The examples from the finding are named. The three ROUTE_TO_PHYSICAL
/// controls stock forwards flat, and ordinary inline controls, still go.
#[test]
fn ga10x_route_never_forwards_a_pointer_control_flat() {
    for cmd in [
        0x2080_0122,
        0x0080_180f,
        0x2080_016e,
        0x2080_0610,
        0xb06f_010c,
    ] {
        assert!(!ga10x_route_forwards_flat(cmd, true), "{cmd:#x}");
    }
    let all = NVP64_CONTROLS_580.iter().chain(POINTER_CONTROLS.iter());
    for &cmd in all {
        assert!(!ga10x_route_forwards_flat(cmd, true), "{cmd:#x}");
        assert!(!ga10x_route_forwards_flat(cmd, false), "{cmd:#x}");
    }
    for cmd in STOCK_FLAT
        .into_iter()
        .chain([0x2080_0102, 0x2080_1303, 0x0080_1307, 0x2080_0170])
    {
        assert!(ga10x_route_forwards_flat(cmd, true), "{cmd:#x}");
        assert!(!ga10x_route_forwards_flat(cmd, false), "{cmd:#x} nested");
    }
}
