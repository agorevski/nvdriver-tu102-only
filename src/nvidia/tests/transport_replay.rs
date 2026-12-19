//! Recorded-only backend: validates transport mechanics, never emulates live GPU success.
use nv_rs_abi::{
    NvStatus, RmAlloc, RmControl, RmFree, Wire, RM_ALLOC_IOCTL, RM_CONTROL_IOCTL, RM_FREE_IOCTL,
};
use nv_rs_core::transport::{self, RmBackend, TransportError};
struct Recorded<'a> {
    top_after: &'a [u8],
    params_after: &'a [u8],
    calls: usize,
}
impl RmBackend for Recorded<'_> {
    fn allocate(&mut self, args: &mut RmAlloc, params: &mut [u8]) -> NvStatus {
        self.calls += 1;
        *args = RmAlloc::decode(self.top_after).unwrap();
        assert_eq!(params.len(), self.params_after.len());
        params.copy_from_slice(self.params_after);
        NvStatus(args.status)
    }
    fn control(&mut self, args: &mut RmControl, params: &mut [u8]) -> NvStatus {
        self.calls += 1;
        *args = RmControl::decode(self.top_after).unwrap();
        assert_eq!(params.len(), self.params_after.len());
        params.copy_from_slice(self.params_after);
        NvStatus(args.status)
    }
    fn free(&mut self, args: &mut RmFree) -> NvStatus {
        self.calls += 1;
        *args = RmFree::decode(self.top_after).unwrap();
        NvStatus(args.status)
    }
}
fn take<'a>(input: &mut &'a [u8], n: usize) -> &'a [u8] {
    let (a, b) = input.split_at_checked(n).expect("complete fixture record");
    *input = b;
    a
}
fn word(input: &mut &[u8]) -> u32 {
    u32::from_le_bytes(take(input, 4).try_into().unwrap())
}
#[test]
fn all_recorded_buffers_with_recorded_backend() {
    let mut input: &[u8] = include_bytes!("fixtures/transport-trace.bin");
    let (mut total, mut implemented, mut unsupported) = (0, 0, 0);
    while !input.is_empty() {
        let request = word(&mut input);
        let n = word(&mut input) as usize;
        let pn = word(&mut input) as usize;
        let before = take(&mut input, n);
        let after = take(&mut input, n);
        let pb = take(&mut input, pn);
        let pa = take(&mut input, pn);
        let mut top = before.to_vec();
        let mut nested = pb.to_vec();
        let mut backend = Recorded {
            top_after: after,
            params_after: pa,
            calls: 0,
        };
        let result = transport::dispatch(
            request,
            &mut top,
            if pn == 0 { None } else { Some(&mut nested) },
            &mut backend,
        );
        if matches!(request, RM_ALLOC_IOCTL | RM_CONTROL_IOCTL | RM_FREE_IOCTL) {
            assert!(
                result.is_ok(),
                "request {request:x} record {total}: {result:?}"
            );
            assert_eq!(top, after, "top record {total}");
            assert_eq!(nested, pa);
            assert_eq!(backend.calls, 1);
            implemented += 1;
        } else {
            assert_eq!(result, Err(TransportError::UnsupportedRequest));
            assert_eq!(top, before);
            assert_eq!(backend.calls, 0);
            unsupported += 1;
        }
        total += 1;
    }
    assert_eq!((total, implemented, unsupported), (1474, 1121, 353));
}
