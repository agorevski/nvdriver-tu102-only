# Milestones for Targets

Issue #998 asks for a forward direction: which targets are in progress, what counts as done, and where a new
contribution fits. This page defines that. It does not replace [docs/PARITY_AND_UNLOCKS.md](PARITY_AND_UNLOCKS.md)
(per-device verification status) or [docs/PARITY_LEDGER.md](PARITY_LEDGER.md) (operation-level parity inventory);
each milestone names the evidence document that decides when it is met.

## How a milestone is defined

- One milestone per **target**, not per subsystem. A subsystem PR belongs to the milestone of the architecture it
  unblocks; a change that unblocks several targets carries the label of each.
- A milestone is **met** only with the evidence named in its exit criteria, recorded in the linked document.
  Offline oracles are `[A]`/`[D]` evidence and never close a silicon gap on their own (AGENTS.md §1.3).
- GitHub milestones carry the same names, so an issue or PR can be assigned without ambiguity.

## M2 - TU102 GSP parity

**Target.** GSP-RM boot, unload, CUDA, UVM and hwmon on the Quadro RTX 8000 (TU102) match stock 580 byte-for-byte
on the documented workloads.

**Exit criteria.** For each named workload (GSP-RM boot, unload, CUDA, UVM, hwmon), a stock-comparison run is
recorded with field-for-field matching digests (a subset match or a digest computed from different fields does not
count) and no unexplained field difference; a workload that was never compared does not count; the Turing row of
`docs/PARITY_AND_UNLOCKS.md` loses its remaining caveats.

## M5 - Display/desktop daily driver

**Target.** `nvidia_rs_modeset` + `nvidia_rs_drm` drive a consumer card as a daily desktop: KMS modes, vblank,
PRIME, fbcon handover, suspend/resume, without Xid.

**Exit criteria.** The display column of the field reports shows KMS modes, vblank, PRIME, fbcon handover and
suspend/resume, plus a full session (compositor + game/video) with no Xid, on the TU102, with no
stock-driver fallback. The evidence is recorded in the field-report issue (captures and kernel lines) and the
corresponding rows of `docs/PARITY_AND_UNLOCKS.md` are updated from the report.

## M6 - Validation and release hygiene

**Target.** The validation gate (every step of `tools/validate_all.sh`), the kernel-object gate and the VM tests are the only release gate; no merge lands
without an automated review on the head.

**Exit criteria.** `tools/validate_all.sh` runs green on CI-equivalent hardware for every release candidate, not
just once in the milestone; the AGENTS.md §3 merge gate is followed for every merge in a milestone, including
documentation-only merges (an automated review on the head, findings resolved). The only SKIP a release candidate may
carry is the stock-binary parity ledger when the closed binaries are absent; a VM step is not skipped for a release
(the harness is built with `tools/vm/build_guest_test.sh` and the step runs), and the kernel-object gate is never
skipped. The kernel-object gate runs its IBT case with `NV_RS_KERNEL_IBT=1` and the release record quotes that
evidence: a green run where IBT was not enforced is a skipped rule, not a pass. The release record names the SKIP and
its reason; "green" means no FAIL on any step that ran, with every
SKIP accounted for in the record.

## Current status

Status is the support matrix in [docs/PARITY_AND_UNLOCKS.md](PARITY_AND_UNLOCKS.md),
not this page. This page is
the index: pick the milestone row that matches the target, read the named evidence document, and only then claim
progress.
