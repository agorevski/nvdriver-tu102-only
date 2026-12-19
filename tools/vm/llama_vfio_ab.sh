#!/bin/sh
# One llama-bench A/B leg in a disposable VFIO guest (tools/vm/run_vfio_guest.py), so any nvidia_rs
# build can be compared without reloading the host driver.
#
#   tools/vm/llama_vfio_ab.sh <checkout> <label> [extra nvidia_rs module parameters...]
#
# <checkout> is the tree whose kernel-open/nvidia_rs.ko the guest loads (run `make modules` there
# first). Results: $OUT_ROOT/run-<label>-<time>/serial.log, summary printed at the end.
#
# Environment (defaults in brackets):
#   AB_BDFS         GPUs to pass through, comma separated [0000:19:00.0,0000:1a:00.0]
#   MODEL_IMG       ext4 image holding the GGUF shards [/var/tmp/perfvm/qwen4-model.img]; build it with
#                   sudo truncate -s 36G IMG && sudo mke2fs -q -t ext4 -d <shard dir> IMG
#   MODEL_FILE      first shard inside the image [Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf]
#   LLAMA_BIN       llama.cpp sm_75 build bin dir [$HOME/GIT/llama.cpp-latest/build-sm75/bin]
#   HOME_MOUNT      read-only 9p share holding LLAMA_BIN and this script [$HOME]
#   SPLIT           llama-bench -sm value(s), e.g. layer,tensor [layer]
#   VM_RAM_MB       guest RAM [49152]
#   OUT_ROOT        [/var/tmp/perfvm]
#
# Runs one guest at a time (run_vfio_guest.py takes its own lock). The passed GPUs stay on vfio-pci
# afterwards; return them to the host driver by hand. Follows AGENTS.md section 2: refuses on an
# oops taint or a D-state nvidia thread.
set -u
[ $# -ge 2 ] || { sed -n 2,22p "$0"; exit 2; }
CO=$(readlink -f "$1"); L=$2; shift 2
HERE=$(dirname "$(readlink -f "$0")")
AB_BDFS=${AB_BDFS:-0000:19:00.0,0000:1a:00.0}
MODEL_IMG=${MODEL_IMG:-/var/tmp/perfvm/qwen4-model.img}
MODEL_FILE=${MODEL_FILE:-Qwen4-35B-A3B-UD-Q4_K_M-00001-of-00002.gguf}
LLAMA_BIN=${LLAMA_BIN:-$HOME/GIT/llama.cpp-latest/build-sm75/bin}
HOME_MOUNT=${HOME_MOUNT:-$HOME}
SPLIT=${SPLIT:-layer}
VM_RAM_MB=${VM_RAM_MB:-49152}
OUT_ROOT=${OUT_ROOT:-/var/tmp/perfvm}

t=$(cat /proc/sys/kernel/tainted); [ $((t & 128)) -eq 0 ] || { echo "refusing: oops taint bit set ($t)"; exit 1; }
ps -eLo stat,comm | grep -E '^D.*(nv_open_q|nvidia)' && { echo "refusing: D-state nvidia thread"; exit 1; }
[ -f "$CO/kernel-open/nvidia_rs.ko" ] || { echo "missing $CO/kernel-open/nvidia_rs.ko (make modules)"; exit 2; }
case "$HERE/" in "$HOME_MOUNT"/*) ;; *) echo "this script must be under HOME_MOUNT ($HOME_MOUNT)"; exit 2 ;; esac
case "$LLAMA_BIN/" in "$HOME_MOUNT"/*) ;; *) echo "LLAMA_BIN must be under HOME_MOUNT ($HOME_MOUNT)"; exit 2 ;; esac

BDF_ARGS=""
for b in $(echo "$AB_BDFS" | tr ',' ' '); do BDF_ARGS="$BDF_ARGS --bdf $b"; done
sudo mkdir -p "$OUT_ROOT"
OUT=$OUT_ROOT/run-$L-$(date +%H%M%S)
# shellcheck disable=SC2086
(cd "$CO" && sudo -n env NV_RS_VM_RAM_MB="$VM_RAM_MB" timeout 4000 python3 tools/vm/run_vfio_guest.py $BDF_ARGS --driver rust \
    --with-companions --rombar-off --timeout 3600 --home-mount "$HOME_MOUNT" --extra-blk "$MODEL_IMG" \
    --modparams "driver_version=580.196.07 tu102_nvlink=1 $*" --out-dir "$OUT" \
    --cmd "sh $HERE/llama_vfio_guest.sh $LLAMA_BIN /mnt/extra0/$MODEL_FILE $SPLIT")
echo "runner rc=$?"
sudo grep -E '^PERF|"split_mode"|"n_prompt"|"n_gen"|"avg_ts"|"stddev_ts"' "$OUT/serial.log"
sudo sed -n '/PERF-SMI-BEGIN/,/PERF-SMI-END/p' "$OUT/serial.log"
echo "out=$OUT taint=$(cat /proc/sys/kernel/tainted)"
