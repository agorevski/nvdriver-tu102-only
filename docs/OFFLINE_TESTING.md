# Offline testing

Host-only tests that need no GPU and no loaded module. They run as part of `cargo test --workspace`.

## GMCAPI queue library and GMCAPI/NVKV exchange

The GA10x runtime's GMCAPI-generation queue library and GMCAPI/NVKV exchange are checked in two steps:

- *Generated reference vectors.* The oracle tools (`tools/oracle_gmc_*.py`, `tools/gmc_facts.py`) compile
  NVIDIA's sources of a release (`msgq.c`, the GMCAPI dispatch, the NVKV and static-info code, the HS-binary
  loader) and record their behaviour as `src/nvidia/src/profile/v<release>/vectors/*.rs`.
  `tools/driver_profile.py add` generates them for each profile's release (`docs/DRIVER_PROFILES.md`). They
  are data only: generating them for a release tests nothing by itself.
- *Rust test coverage* (`cargo test -p nv-rs-core gmc`, `cargo test -p nv-rs-core nvkv`):
  - every profile (615.71.09, 620.85.02, 621.73.03, through `profile::with_profiles!`): the GMCAPI event and
    drain steps of `vectors/gmcapi.rs` (`gmcapi_events_and_drains_match_every_profile`) and the system-info
    calls of `vectors/sysinfo.rs` (the `gsp_gmc` tests), each replayed under its own profile;
  - **615.71.09** only (`profile/v615_71_09/vectors/`, included by path): the GMCAPI request steps
    (`gmcapi_matches_reference_trace`; 620.85.02 changed `gpuSendGmcRpc_KERNEL`, not ported yet) and the
    `msgq_gmc` and `nvkv` vectors.

## Fuzz / property tests

`src/nvidia/src/rmapi/fuzz_tests.rs` (seeded xorshift, no extra dependencies):

```sh
cd src/nvidia && cargo test -p nv-rs-core --lib fuzz_
NV_RS_FUZZ_ITERS=30 cargo test -p nv-rs-core --lib fuzz_   # random payloads per case (default 2); scales the codec rounds too
```

- **Control sweep**: every exported method of `control_table::METHODS` (plus unknown, null and
  deprecated-converter commands) goes through `ControlNode::prepare` + `execute` as
  `NV_ESC_RM_CONTROL`, on a client, device, subdevice and BinaryApi object of a modelled GV100.
  Sizes: declared, 0, declared±1, `MAX_PARAMS+1`; payloads zero / 0xff / random; random flags.
  Asserts: no panic, status defined (`< 0x80`, a `NV_WARN_*` in `0x1xxxx`, or `0xffff`),
  copy plan `<= MAX_PARAMS`, and an identical transcript hash for the same seed.
- Other tests: `execute` with a block of the wrong length is refused (no panic, a defined
  status other than OK), repeated calls do not regain OK after a refusal, oversized plans are
  capped.
- **Codec properties**: PTE encode/decode round trip and canonical decode (all architectures
  and page sizes), PDE/leaf-plan never panic, RM control/alloc header round trips, and random-byte
  decoders that must not panic (CrashCat packets, the GA10x `GspStaticConfigInfo` parser
  `ga10x_gsp::parse_static_info`, the GMCAPI NVKV walker `nvkv::decode` and
  `gsp_gmc::decode_static_info`).
