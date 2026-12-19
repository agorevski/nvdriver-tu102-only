#!/bin/sh
# Check that each of this host's NVIDIA GPUs (the Quadro RTX 8000 / TU102) is bound to
# nvidia_rs. Reads PCI sysfs only. Pass full PCI addresses to check only those GPUs.
cd "$(dirname "$0")" || exit 2
exec ./install.sh --verify "$@"
