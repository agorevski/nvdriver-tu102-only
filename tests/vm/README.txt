Isolated kernel validation of OS adapters

Run make test-vm-adapters on this workstation. It builds a guest-only test
module from the production PCI, DMA and IRQ C sources, creates a minimal
BusyBox initramfs and boots the installed Linux kernel in QEMU/KVM. The test
module is admitted only to QEMU's EDU device (1234:11e8). No host GPU or PCI
device is passed through. The production build's NVIDIA admission predicate
is not replaced: NV_RS_PCI_TEST_EDU exists only in this guest test build.

On a host without KVM, set NV_RS_VM_ACCEL=tcg to use QEMU's emulated CPU.
The EDU and desktop DRM runners default to KVM.

The guest verifies BAR MMIO, coherent allocation and a 64-byte DMA round trip,
MSI and shared INTx delivery, interrupt acknowledgement and clean unload.
A second boot enables an emulated Intel IOMMU and requires a DMA-translating
Linux domain for both IRQ tests. Interrupt remapping is disabled in that
scenario, so it is not covered. MSI-X is covered by mocked adapter tests only;
the EDU device does not provide the production GPU's MSI-X layout.

Definitions: https://www.qemu.org/docs/master/specs/edu.html
The installed QEMU version and its -device help are authoritative for local
configuration. Guest sources check actual results; kernel panic or absence
of success/unload markers is a failed run. The runner also checks QEMU's exit
status and records hashes of the kernel, initramfs and module inputs.

Results are reports/vm-adapter-validation.json and
reports/vm-adapter-iommu-validation.json, with complete serial logs.
The guest also runs the actual Rust GPU lifetime and SystemMemory preparation
paths. Synthetic TU102 metadata (10de:1e30, PMC_BOOT_0 0x162000a1) admits the
EDU-backed lifetime fixture; no NVIDIA register access, GSP-RM boot or engine
initialization is exercised. The first open of the diagnostic node reaches the
GSP-RM gate, which refuses it in this guest build (EOPNOTSUPP). Prepared GPU
state continues to reject SystemMemory allocation as unready.

Removal is tested with an outstanding external GPU lease and SystemMemory
owner. After owners drain, an injected one-time DMA-context close failure
must retain the final cleanup reference and schedule a delayed retry.
Queue destruction begins before waiting for that retry, exercising the
production teardown wait and clean module unload. This finite fault does
not establish recovery from permanent failure or physical GPU removal.

The runner requires exactly120 distinct assertions per IRQ mode,
at least11 register-owner checks, 22 operation-mutex checks,
one cleanup retry, the expected DMA domain, both IRQ modes and clean unload.
It also requires16 prepared-GPU registry checks and1 separate cleanup retry
for a failed duplicate probe. The duplicate caller holds its own PCI reference;
that reference remains usable after failure. Registry retirement rejects stale
keys before releasing the driver base, while existing leases remain valid for
cleanup. Publication alone does not establish hardware readiness.
Every DMA-status polling read is still checked, but the variable iteration
count is reported separately as dma_poll_reads (minimum2). Earlier raw check
counts included repeated polling and therefore were scheduling-dependent.
tests/vm/test_result_gate.py mutates saved observations to ensure missing
retry, incomplete checks, a false parity claim or missing unload fails.

The owned Rust register backend writes/reads only EDU's documented inversion
register. GPU removal rejects its reads/writes even before the C PCI removal
mark. It then retains GPU/PCI/module lifetime after other owners drop, and
the final register-owner drop triggers the deliberately failed cleanup/retry.
This uses synthetic TU102 admission metadata, not physical NVIDIA registers.

The operation-mutex fixture holds LockedGpuRegisters on the probe task while
a kthread begins removal. It requires an observed mutex waiter and incomplete
removal, verifies GPU removal rejects new and existing Rust access while C PCI
access remains live, then drops the guard on its acquiring task. The worker
finishes PCI removal and is joined before its stack context is released.
An acquisition with IRQs disabled must fail before attempting the held mutex.
A separate acquisition task is queued first while the holder is active; the
fixture observes one waiter before starting removal and two afterwards. When
the holder unlocks, that pre-existing acquisition must reject removed state
after its lock wait. Both tasks receive references before wakeup and are joined
before the fixture releases their stack contexts. Guards remain task-local.
This proves this bounded lock/drain sequence, not the original RM lock hierarchy
or hardware engine quiescence. Nonblocking context diagnostics do not replace
the caller's sleepable-context and lock-order obligations.

These tests establish emulated OS-adapter and Rust ownership behavior, not
NVIDIA register, engine, firmware, CUDA, or full hardware parity.

The fault shared-word fixture runs45 separate predicates per guest mode. EDU
writes a32-byte packet into real coherent DMA memory: payload first, then the
valid header word in a separate completed DMA command. The actual production
read-word API observes invalid/valid, then reads every word after dma_rmb. The
write-word API clears every packet word before dma_wmb, and EDU reads the entire
cleared packet back into a separate range for comparison. Alignment, bounds,
overflow and stale mapping identities reject access. Logical PCI removal then
rejects word accesses while explicit unmap/free/close succeeds. Retained memory
has no active producer before removal. These are actual Linux primitives and
emulated device DMA, not a physical NVIDIA producer. The GA10x/TU102 GSP path
uses the same read-word, write-word and CPU-pointer adapter calls.

The registry predicates also compare captured Linux PCI domain/bus/slot/function
and VF status to the actual guest PCI device, and check the original32-bit GPU
ID encoding. This identifier is separate from private keys and RM instances.

RM API userspace test (tests/vm/rmapi_user_test.c)
After the adapter checks pass, the module registers the EDU function with the
RM API nodes under the TU102 PMC_BOOT_0 and runs443 userspace assertions per
module load (445 when the page-batch module parameter is present): version and
system escapes, clients, the control entry checks, device/subdevice objects,
OS events, system memory objects and their mappings, and close paths. There is
no GSP-RM behind the EDU function, so controls and classes that need the GPU's
chip or engine state (class and engine lists, graphics/floorsweeping info,
channel construction) are not checked; its register reader refuses every read.
