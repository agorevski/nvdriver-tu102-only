#!/bin/sh
# Check that each of this host's GPUs is bound to nvidia_rs. Reads PCI sysfs only.
# Pass full PCI addresses to check other GPUs instead.
cd "$(dirname "$0")" || exit 2
if [ "$#" -eq 0 ]; then
    set -- 0000:19:00.0 0000:1a:00.0 0000:67:00.0 0000:68:00.0
fi
exec ./install.sh --verify "$@"
