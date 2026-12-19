nvdriver (nvidia_rs.ko) — Clean-Room MIT #![no_std] Rust Linux Kernel Driver for the Quadro RTX 8000

This repository supports one GPU: the Quadro RTX 8000 (TU102, Turing, PCI 10de:1e30) running
NVIDIA GSP-RM 580 with NVIDIA userspace 580.196.07. See README.md for status and the quick start,
docs/INSTALL_UBUNTU_RTX8000.md for setup and module options, and
docs/FIELD_REPORT-rtx-8000-tu102-vfio.md for what has run on the card.

Build & verify:
  make test                     # Rust workspace unit/oracle tests
  make check                    # Portable host fmt + clippy + unit + kernel-module-gate checks
  make modules                  # Build nvidia_rs.ko + kernel ABI/hardening gate
  sh tools/validate_all.sh      # Full validation suite (last step loads nvidia_rs.ko)
  ./install.sh                  # Build, sign (optional MOK), install, and configure udev/systemd

For maintainer binary/header oracles (requires 580.178.04 analysis tree):
  NV_RS_ANALYSIS_ROOT=/path/to/analysis-580.178.04 make check-maintainer
