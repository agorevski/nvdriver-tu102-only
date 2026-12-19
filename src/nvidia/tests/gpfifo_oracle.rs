use nv_rs_core::channels::{GpEntry, HostFormat};
#[test]
fn shipped_c_header_oracle() {
    let cases: [(u8, u64, u32, bool, u64); 120] =
        include!("../../../tests/oracles/gpfifo-vectors.rs");
    for (format, addr, bytes, wait, expected) in cases {
        let format = match format {
            0 => HostFormat::MaxwellKernel,
            1 => HostFormat::Turing,
            _ => HostFormat::Hopper {
                segment_base: addr & !((1u64 << 40) - 1),
            },
        };
        assert_eq!(
            GpEntry::encode(format, addr, bytes, wait).unwrap().0,
            expected,
            "{format:?} address={addr:#x} bytes={bytes}"
        );
    }
}
