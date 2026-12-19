# nvdriver: Quadro RTX 8000 (TU102)

> **Platform:** This is the **Linux** driver repository. For Windows, see **[`nvdriver/nvdriver-windows`](https://github.com/nvdriver/nvdriver-windows)**.

`nvdriver` (`nvidia_rs.ko`) is a clean-room, open-source `#![no_std]` Rust Linux kernel driver for NVIDIA GPUs. This repository supports **one GPU: the Quadro RTX 8000** (TU102, Turing, PCI `10de:1e30`). The driver boots NVIDIA's GSP-RM 580 firmware on the card and works with unmodified NVIDIA userspace (`libcuda.so`, CUDA applications, `llama.cpp`) at the matching version, 580.196.07.

The Rust core is linked into a thin Linux C shim; the kernel does not need `CONFIG_RUST`. The same build also produces standalone companion modules (`nvidia_rs_modeset.ko`, `nvidia_rs_drm.ko`, `nvidia_rs_peermem.ko`) and `CONFIG_MODVERSIONS` bridges for stock `nvidia-uvm.ko` and `nvidia-modeset.ko`. It builds for `x86_64` and `arm64` (`ARCH=arm64`).

---

## Status

Verified on two Quadro RTX 8000s passed through to one QEMU/KVM guest (VFIO), NVIDIA userspace 580.196.07, module options `driver_version=580.196.07`. Details, the exact binary tested and the limits of each result are in the [field report](docs/FIELD_REPORT-rtx-8000-tu102-vfio.md).

| Check | Result |
| --- | --- |
| GSP-RM boot, CUDA context creation | Passed on both cards (with on-demand BAR1 mapping of VRAM) |
| Native `sm_75` kernel, vector add, byte-checked H2D/D2H/D2D | Passed on both cards |
| llama.cpp, Qwen4-35B-A3B UD-Q4_K_M split across both cards | Ran; 64 generated token IDs matched stock NVIDIA 580.196.07 on one prompt |
| Module unload, host devices left on VFIO | Clean |
| NVLink 2.2 (opt-in `tu102_nvlink=1`), host with four cards / two bridged pairs | Both pairs trained to NV2 (2 links each); CUDA peer copies 47.05 GB/s one-way, 93.4 GB/s bidirectional, matching stock 580.196.07 in the same VFIO guest. llama.cpp two-GPU tensor split runs over NVLink ([results](docs/LLAMA_TURING_2GPU_RESULTS.md)) |
| Upstream port (nvdriver/nvdriver through `16895dc2`), host, four cards | Managed memory after `cudaMemPrefetchAsync(CPU)` no longer faults the GPU (Xid 31 before); live `gpc_clk_max_mhz` holds the SM clock at the set ceiling under load and releases it; `hwmon` `temp2` hotspot reported; `NVreg_RegistryDwords` forwarded to GSP-RM; NVLink and llama.cpp numbers unchanged |

**Not verified:** display output, graphics, `nvidia-smi` beyond topology and NVLink status, NVLink on any host but `algore-8000`, PCIe Relaxed Ordering, live `gpc_clk_offset_mhz` / `mem_clk_offset_mhz` writes and the `NVreg_DeviceFile*` options on this card. Known open issue: a CPU read of a managed page that a later GPU kernel wrote atomically can segfault (the installed upstream build behaves the same). The throughput numbers in the field report come from one invocation per driver and do not establish a speedup.

---

## Supported GPU

| GPU | Chip | PCI ID | Firmware path | Driver version |
| --- | --- | --- | --- | --- |
| Quadro RTX 8000 | TU102 (Turing) | `10de:1e30` | GSP-RM, `src/nvidia/kernel/ga10x_gsp.rs` (`ga10x_gsp=1`, `ga10x_events=1`) | 580.196.07 userspace and GSP firmware |

No other GPU is supported by this repository.

---

## Quick Start

Follow [docs/INSTALL_UBUNTU_RTX8000.md](docs/INSTALL_UBUNTU_RTX8000.md): it covers confirming the card, NVIDIA userspace 580.196.07, the `gsp_tu10x.bin` GSP firmware, installing and verifying the module, and rollback.

### Prerequisites

- Linux `x86_64` (or `arm64`) with kernel headers (`/lib/modules/$(uname -r)/build`)
- Rust toolchain with the `x86_64-unknown-none` (or `aarch64-unknown-none`) target; `rust-toolchain.toml` pins it
- NVIDIA userspace 580.196.07 (`libcuda.so.580.196.07`) and the matching `gsp_tu10x.bin`

### Build & Validate

```sh
make modules                    # build nvidia_rs.ko and the companion modules, then the kernel-object gate
make check                      # fmt + clippy -D warnings + generated-table checks
make test                       # cargo test --workspace
sh tools/validate_all.sh        # full gate (its last step, `live`, loads nvidia_rs.ko without binding a GPU)

ARCH=arm64 make modules         # aarch64 build

make uvm-bridge && python3 tools/check_uvm_symbol_conformance.py
make modeset-bridge && python3 tools/check_modeset_symbol_conformance.py
```

### Install & Module Options

The tested options are:

```sh
LOAD_DESKTOP_KMS=0 MODPROBE_ARGS="runtime_engines=1 pci_target=* driver_version=580.196.07" \
  ./install.sh --boot-only
```

`MODPROBE_ARGS` replaces the default options and is saved to `/etc/modprobe.d/nvdriver.conf`, so keep `runtime_engines=1 pci_target=*` in it. `./install.sh --verify <bdf>` checks the loaded driver; `./uninstall.sh` removes what the installer wrote. Or set the options directly:

```text
options nvidia_rs pci_target=* runtime_engines=1 driver_version=580.196.07
```

Optional parameters (all off by default):

- `tu102_nvlink=1`: NVLink 2.2 bring-up for bridged pairs.
- `gpc_clk_offset_mhz`, `mem_clk_offset_mhz`, `gpc_clk_max_mhz` and the per-BDF maps `gpc_clk_offset_map`, `mem_clk_offset_map`, `gpc_clk_max_map` (`0000:67:00.0=-100,...`): VBIOS-clamped GSP-RM clock offsets and a GPC frequency ceiling, writable at runtime under `/sys/module/nvidia_rs/parameters/`.
- `NVreg_RegistryDwords` / `NVreg_RegistryDwordsPerDevice`: registry DWORDs forwarded to GSP-RM (`disable_ecc=1` wins over a user `RMEnableEcc`).
- `NVreg_EnablePCIERelaxedOrderingMode=1|2`: PCIe Relaxed Ordering (not tested on this card).
- `NVreg_DeviceFileUID` / `NVreg_DeviceFileGID` / `NVreg_DeviceFileMode`: device-node ownership and mode.

### Safe Live Testing in a Disposable VFIO VM

```sh
sudo python3 tools/vm/run_vfio_guest.py --bdf <bdf> --driver rust    # nvidia_rs.ko in the guest
sudo python3 tools/vm/run_vfio_guest.py --bdf <bdf> --driver stock   # stock NVIDIA reference
```

A driver bug then costs a VM restart instead of a host reboot. Read the safety rules in [AGENTS.md](AGENTS.md) §2 before any hardware work.

---

## Inference Performance Work (Qwen4-35B-A3B)

A driver-side sweep aimed at llama.cpp prefill and decode of Qwen4-35B-A3B (UD-Q4_K_M) on the RTX 8000s.
**The gains are minimal.** Once a model is loaded, llama.cpp barely calls the kernel driver: launches go
through libcuda's usermode pushbuffer and doorbell, and waits spin in userspace. The driver only
matters through clocks, page tables, mapping types and the NVLink path, and those were already at or
near stock.

| Branch | PR | Change | Measured effect |
|---|---|---|---|
| [`perf/pstate-p2`](https://github.com/agorevski/nvdriver-tu102-only/tree/perf/pstate-p2) | [#4](https://github.com/agorevski/nvdriver-tu102-only/pull/4) | Documents that CUDA's P2 cap (memory at 6500 MHz) is stock behaviour and that the existing opt-in `disable_cuda_p2=1` gives P0 / 7000 MHz; results in `HANDOFF.md`; A/B and fan tools | decode **+2.9%** (87.7 → 90.2 tok/s), prefill within noise |
| [`perf/gmmu-pagesize`](https://github.com/agorevski/nvdriver-tu102-only/tree/perf/gmmu-pagesize) | [#2](https://github.com/agorevski/nvdriver-tu102-only/pull/2) | 64 KiB VRAM PTEs where stock uses them | within noise |
| [`perf/nvlink-peer`](https://github.com/agorevski/nvdriver-tu102-only/tree/perf/nvlink-peer) | [#3](https://github.com/agorevski/nvdriver-tu102-only/pull/3) | Peer PTE cache bit and kind as stock; `peer_bench` SM peer tests | within noise |
| [`perf/thermal-fan`](https://github.com/agorevski/nvdriver-tu102-only/tree/perf/thermal-fan) | [#1](https://github.com/agorevski/nvdriver-tu102-only/pull/1) | Stop reporting GV100 thermal limits when GSP-RM refuses a query | none (reporting only) |

Measured in a VFIO guest on one NVLink pair with `llama-bench -ngl 99 -sm layer -fa 1 -b 4096 -ub 2048 -p 8192 -n 256 -r 3`.
Also tried with no gain: `unlock_tensor_fp32_acc=1` (PLM-locked on this SKU), `gpc_clk_offset_mhz=150`
(prefill is power-capped at 260 W), single-GPU instead of layer split (slower). CPU mapping cache types
were audited and already match stock. Prefill on the host is also limited by heat (SW thermal slowdown
at 84–87 °C).

Tools: `tools/vm/llama_vfio_ab.sh` runs one A/B leg of any build in a disposable VFIO guest;
`tools/gpu_fan_offset.py` keeps one GPU's fan a fixed number of points above the others (NVML, opened per
cycle, resets to the VBIOS curve on exit).

## Provenance

This tree was cut from [`nvdriver/nvdriver`](https://github.com/nvdriver/nvdriver) at **`09d1606a`** (#1874, 2026-12-18), by way of the pre-rebase `tu102-nvlink` branch of [`agorevski/nvdriver`](https://github.com/agorevski/nvdriver) (`874ee0c3`), and stripped to TU102. Since then:

- **`agorevski/nvdriver` fork commits:** ported through **`f92349ca`**. `605b6267`, `67f264bf` and `431d0ea1` were already in the initial check-in; `cec13b1a`, `2b06aff8`, `7f21d8cb`, `afc9712f` and `f92349ca` were ported.
- **`nvdriver/nvdriver` upstream:** reviewed through **`16895dc2`** (#2018, 2026-12-19). Ported: `880a52be`, `cf32ce4b` (#2003), `d63f4999` (#1912), the `NVreg_RegistryDwords` forwarding series (`5cc51e9d`..`7f0f1a49`), the PCIe Relaxed Ordering series (`d3fd27c3`..`18dedf61`), the `hwmon` hotspot/VRAM series (`64f6b262`..`faaea0db`), the live clock-offset series (`c8dbafa3`, `831e437e`..`6e1e575e`) and `aa4ab868` (#1969). Not ported because they apply to other hardware or releases: the laptop NVPCF/TGP series (`7eaa5df0`..`9aca7060`), the 12V-2x6/PMGR pin-guard series (`497bb9d3`..`f2e8a48b`), #1988, #1980, #1976, #1975, #1952 and #1978; the DRM ioctl decoder (`abdb46f0`) and docs-only `4f2fd11b`, `16895dc2` were left out.

The next upstream review starts at `git log 16895dc2..upstream/master`.

---

## Documentation

- [docs/INSTALL_UBUNTU_RTX8000.md](docs/INSTALL_UBUNTU_RTX8000.md): Ubuntu setup for the Quadro RTX 8000.
- [docs/FIELD_REPORT-rtx-8000-tu102-vfio.md](docs/FIELD_REPORT-rtx-8000-tu102-vfio.md): what has run on the card, and on which binary.
- [docs/PARITY_AND_UNLOCKS.md](docs/PARITY_AND_UNLOCKS.md): parity status against stock 580; read before claiming parity.
- [docs/KERNEL_COMPAT.md](docs/KERNEL_COMPAT.md): kernel-version compatibility guards.
- [docs/RUNTIME_KTHREAD_STATES.md](docs/RUNTIME_KTHREAD_STATES.md): what the driver's runtime threads look like in `ps`.
- [AGENTS.md](AGENTS.md): development rules (REA-first parity loop, machine safety, review gate, no duplicate code).
- [CONTRIBUTING.md](CONTRIBUTING.md) & [SECURITY.md](SECURITY.md): contribution workflow and private vulnerability reporting.
- [HANDOFF.md](HANDOFF.md): engineering log.

---

## Repository Layout

```text
.
├── src/
│   ├── common/abi/           # Stable C/Rust ABI definitions (nv_rs_abi)
│   └── nvidia/
│       ├── src/              # Core #![no_std] Rust driver (nv_rs_core): gpu, mmu, fifo, rmapi, uvm
│       └── kernel/           # Linux kernel FFI & live GSP-RM bring-up (nv_rs_kernel)
├── kernel-open/
│   ├── nvidia/               # Linux PCI/chardev/DMA/IRQ/hwmon/dma-buf C shim -> nvidia_rs.ko
│   ├── nvidia-modeset/       # Standalone modeset module -> nvidia_rs_modeset.ko
│   ├── nvidia-drm/           # Standalone DRM module -> nvidia_rs_drm.ko
│   ├── nvidia-peermem/       # GPUDirect RDMA peermem bridge -> nvidia_rs_peermem.ko
│   ├── uvm_bridge/           # Bridge for stock nvidia-uvm.ko -> nvidia_rs_uvm_bridge.ko
│   └── modeset_bridge/       # Bridge for stock nvidia-modeset.ko -> nvidia_rs_modeset_bridge.ko
├── docs/                     # Install guide, field report, parity status
├── tools/                    # Validation gate, VFIO VM harness, checks and generators
├── install.sh                # Installer with Secure Boot MOK signing support
└── uninstall.sh              # Reverses install.sh
```

---

## Maintainers

- **Eric Hartford (QuixiAI)** — founder
- **Chris Or**
- **Joshua Dorst**
- **Mike Biggerstaff**
- **Alexandre N**
- **LIghtJUNction**
- **Dino Vitale**

---

## Credits & Acknowledgments

- **[Cinderella-Man/geforce-dynbar1-p2p](https://github.com/Cinderella-Man/geforce-dynbar1-p2p)** & **[tinygrad/open-gpu-kernel-modules](https://github.com/tinygrad/open-gpu-kernel-modules)**: Dynamic BAR1 P2P (`RMDynBar1P2PEnable`) & P2P unlock research.
- **[us4us/nvidia-open-gpu-kernel-modules](https://github.com/us4us/nvidia-open-gpu-kernel-modules)** & **[scottjg/nvidia-armsbc](https://github.com/scottjg/nvidia-armsbc)**: Mainline Linux `dma-buf` / P2PDMA export and non-coherent ARM64 PCIe support inspiration.

---

## Star History

<a href="https://www.star-history.com/#nvdriver/nvdriver&Date">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=nvdriver/nvdriver&type=Date&theme=dark" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=nvdriver/nvdriver&type=Date" />
   <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=nvdriver/nvdriver&type=Date" />
 </picture>
</a>
