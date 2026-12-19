extern crate std;

use super::*;

const GPU: u32 = 0x0100;
const OTHER: u32 = 0x0200;

#[test]
fn parameter_blocks_match_the_580_headers() {
    let p = init_params(true, 0x1_2345_6000);
    assert_eq!(p[0], 1);
    assert_eq!(&p[1..8], &[0; 7]);
    assert_eq!(
        u64::from_le_bytes(p[8..16].try_into().unwrap()),
        0x1_2345_6000
    );
    assert_eq!(init_params(false, 0), [0; 16]);
    let p = set_data_poll_params(PollRequest {
        mask: 0x8000_0000_0000_0003,
        interval_ms: 250,
    });
    assert_eq!(
        u64::from_le_bytes(p[0..8].try_into().unwrap()),
        0x8000_0000_0000_0003
    );
    assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 250);
    assert_eq!(&p[12..16], &[0; 4]);
    assert_eq!(buffer_pages(), 1);
}

#[test]
fn the_default_interval_follows_the_tesla_branding() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 1, false).unwrap();
    t.add_buffer(OTHER, 2, true).unwrap();
    assert_eq!(t.buffer(GPU).map(|b| b.default_interval_ms), Some(500));
    assert_eq!(t.buffer(OTHER).map(|b| b.default_interval_ms), Some(100));
    assert_eq!(t.add_buffer(GPU, 3, false), Err(status::INVALID_STATE));
    assert!(t.is_buffer(GPU, 1) && !t.is_buffer(GPU, 2) && !t.is_buffer(OTHER, 1));
}

#[test]
fn a_retired_buffer_stays_out_of_every_release_path() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 0x1000, false).unwrap();
    let b = t.take_buffer(GPU).unwrap();
    // taken: no longer the GPU's buffer, so the last object mapping it may release it (GSP-RM stopped)
    assert!(!t.is_buffer(GPU, b.pages));
    // GSP-RM may still write it: retired, still seen as the buffer, while the GPU has none
    assert!(t.retire(GPU, b.pages));
    assert!(t.is_buffer(GPU, b.pages));
    assert!(!t.is_buffer(OTHER, b.pages));
    assert_eq!(t.buffer(GPU), None);
    // a new buffer of the same GPU is a separate one
    t.add_buffer(GPU, 0x2000, false).unwrap();
    assert!(t.is_buffer(GPU, 0x2000) && t.is_buffer(GPU, b.pages));
}

#[test]
fn a_buffer_retired_while_gsp_runs_is_never_unprotected() {
    let mut t: Table = Table::new();
    t.add_buffer(GPU, 0x1000, false).unwrap();
    assert!(t.retire_buffer(GPU));
    assert_eq!(t.buffer(GPU), None);
    assert!(t.is_buffer(GPU, 0x1000));
    // nothing left to retire (the host allocator never runs out, so the no-room path is not reached here)
    assert!(!t.retire_buffer(GPU));
    assert!(t.is_buffer(GPU, 0x1000));
}
