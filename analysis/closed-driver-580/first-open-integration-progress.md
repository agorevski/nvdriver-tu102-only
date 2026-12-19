# First-open integration, steps 2 and 3 (core and emulation only): progress log

Interruptible work log. Newest entry last. Each entry: done / in flight / exact next action.

## 2026-11-19 23:20 UTC
- done: read CLAUDE.md, HANDOFF.md (to "Where to resume" + approved steps), BRIEF.md, the plan, engine_set.rs, engine_bodies.rs, the dispatch harness, step-1 validation.
- in flight: reading engine_set_tests.rs / engine_bodies_tests.rs and the per-body State structs; nothing edited yet.
- next: design `gpu/engine_construct.rs` (construction-time state of OBJMC, KernelMc, Intr, OBJTMR, OBJBUS) and a NEW harness tools/check_gpu_engine_construct_binary.py that dumps the constructed objects' fields from the oracle GPU.

## 2026-11-20 00:25 UTC
- done: NEW harness tools/check_gpu_engine_live_binary.py (imports the dispatch harness unchanged). It writes target/gpu-stage/original-engine-live.txt: `construct` lines (construction-time fields of OBJMC, KernelMc, Intr, OBJTMR, OBJBUS and the GPU bytes their bodies take) and one `live` block per callback run as original code inside the original passes (18: the 15 plugged bodies + OBJTMR Load, KernelFifo Load, OBJDPAUX Load). All 18 run to status 0 on the constructed GPU. Nothing in src/ edited yet.
- findings so far: transcript windows equal for OBJMC Load, KernelMc Load, OBJBUS InitLocked (fuse words via GPU+598; the segment map attributes them to KernelGmmu); OBJBUS Load differs only in 0x1140 first write (0x8c0001f0 vs physical 0x8c0001fe: the pre-stage engine reset ran _nv018640rm physically); OBJTMR Load makes no access in emulation but 10 physically (an alarm is already scheduled by an earlier callback without a body).
- in flight: oracle format details (6 call args, out values for _nv031094rm/_nv019282rm/_nv019141rm).
- next: Rust NEW files src/nvidia/src/gpu/engine_construct.rs (construction-time States) and engine_bodies_more.rs (OBJTMR Load on empty lists, KernelFifo Load, OBJDPAUX Load) + replay test against the live oracle; then a per-callback survey mode for the ranking.

## 2026-11-20 01:35 UTC
- done (tree compiles, `cargo check -p nv-rs-core --all-targets` clean):
  - NEW src/nvidia/src/gpu/engine_construct.rs (+ engine_construct_tests.rs): `gv100()` builds the construction-time States of OBJMC/KernelMc/Intr/OBJTMR/OBJBUS, `GV100_GPU` argument bytes, `child_present`, `Constructed::{timer_selection, mc_load_inputs}`. Ignored test `every_field_equals_the_object_the_original_constructs` passes against the `construct` lines (4,500+ bytes, 10 child pointers).
  - NEW src/nvidia/src/gpu/engine_bodies_more.rs (+ _tests.rs): `MoreEngines` = FirstEngines + OBJTMR Load (`timer::load::state_load` over empty lists), KernelFifo Load, OBJDPAUX Load; `CONNECTED` (18).
  - NEW test-only src/nvidia/src/gpu/engine_live_support.rs (oracle parser, state byte image).
  - EDITED engine_set_tests.rs (World generic over the provider, `Journal`, `pub(in crate::gpu)`), engine_set.rs (`pub(in crate::gpu) mod tests`), gpu.rs (3 mod lines).
  - Ignored test `the_connected_bodies_do_what_the_original_does_inside_the_passes` passes: 18 callbacks replayed (register accesses, callees, state bytes, status, lock, order of all 189 callbacks). Mutation checks (write value, state byte, construct byte, status, removed callee) each fail as expected.
  - REA [A] readings: _nv040425rm, _nv026431rm (xor eax,eax; ret), _nv059665rm (heads +250/+258), _nv059479rm (returns a global).
- run the tests with: NV_RS_ENGINE_LIVE_ORACLE=$PWD/target/gpu-stage/original-engine-live.txt NV_RS_ENGINE_DISPATCH_ORACLE=$PWD/target/gpu-stage/original-engine-dispatch.txt cargo test -p nv-rs-core --lib gpu::engine_ -- --include-ignored
- next: (a) survey mode in the live harness: every one of the 189 callbacks run alone as original code, to classify the "no body" ones (trivial / register footprint / fails) for the ranking; (b) name the blocking dependency of each verified-but-unconnected body (OBJFIFO Load, Graphics Load, OBJACR InitLocked/Load, Pmu Load, OBJSEC2 Load and the "part" rows); (c) coverage table, ranking, reports/first-open-integration-step2-validation.json, Makefile check lines, plan section.

## 2026-11-20 02:25 UTC
- done: survey mode (`tools/check_gpu_engine_live_binary.py SURVEY`, about 6 minutes, 8 processes) wrote reports/gv100-engine-callback-survey.json: 146 class-slots, 119 complete on the constructed state. Five more callbacks connected after REA [A] readings: OBJTMR PreInitLocked `_nv059666rm` (0 when OBJTMR+24e clear; other branch refused), OBJTMR InitUnlocked `_nv059664rm` (one callee `_nv006684rm`, new trait `TimerServices`), constants OBJHSHUBMANAGER InitLocked `_nv035792rm`, VirtMemAllocator PostLoad `_nv026119rm`, OBJSEC2 PostLoad `_nv055934rm`. `CONNECTED` is now 23; the live oracle runs 23 callbacks; replay test passes; clippy on nv-rs-core clean; `cargo fmt --all -- --check` clean.
- Makefile `check:` now runs tools/check_gpu_engine_live_binary.py and passes NV_RS_ENGINE_LIVE_ORACLE to the gpu::engine_ test line (without it the new ignored tests would fail under that line).
- next: tools/first_open_coverage.py (coverage table of the 192 callbacks + ranked blocking list from the survey, call trees, symbol sizes, transcript segments) -> reports/first-open-coverage.json; then reports/first-open-integration-step2-validation.json, dated plan section, final clippy/test of the workspace.

## 2026-11-20 02:50 UTC
- done: NEW tools/first_open_coverage.py -> reports/first-open-coverage.json (192 callbacks: 23 connected, 6 verified but blocked with named producers, 8 part, 155 no body; 61 ranked missing bodies of the compute path with symbol, sizes, register footprint, transcript lines, survey outcome). Makefile `check:` has the `--check` line after the live harness.
- in flight: workspace clippy and tests; then reports/first-open-integration-step2-validation.json and the dated section in first-open-integration-plan.md.
- next if interrupted: run `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, the three Makefile lines (live harness, coverage --check, gpu::engine_ tests with both oracle variables), then write the validation JSON and the plan section from reports/first-open-coverage.json (`python3 tools/first_open_coverage.py --markdown`).

## 2026-11-20 03:10 UTC — complete
- done: reports/first-open-integration-step2-validation.json written; section 6 appended to first-open-integration-plan.md; workspace clippy clean; `cargo test --workspace` 713 passed; `cargo fmt --all -- --check` clean; gpu::engine_ with both oracle variables 17 passed; dispatch oracle sha unchanged (052ef95a...); live oracle regenerated identically twice (561e733f...); kernel-open/nvidia_rs.ko sha still 16bb434b...
- NOT run, on purpose: tools/validate_all.sh (main session, after the level 8/9 hardware runs).
- nothing in flight. Next work is in section 6.4/6.5 of the plan and reports/first-open-coverage.json.
