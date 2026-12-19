#!/bin/sh
# Runs inside the VFIO guest started by tools/vm/llama_vfio_ab.sh.
#   llama_vfio_guest.sh <llama.cpp bin dir> <model file> <split modes> [extra llama-bench args...]
# Prints llama-bench JSON between PERF-JSON-BEGIN/END and a P-state/clock histogram between
# PERF-SMI-BEGIN/END so the host can read the results from serial.log.
B=$1; M=$2; SM=$3; shift 3
CUDA_LIB=$(dirname "$(readlink -f /usr/local/cuda/lib64/libcudart.so.13 2>/dev/null || echo /usr/local/cuda/lib64/x)")
export LD_LIBRARY_PATH="$CUDA_LIB:$B"
echo "PERF: srcversion=$(cat /sys/module/nvidia_rs/srcversion 2>/dev/null) split=$SM"
timeout 60 nvidia-smi topo -m
( while :; do
    timeout 10 nvidia-smi --query-gpu=index,pstate,clocks.sm,clocks.mem,temperature.gpu,fan.speed,power.draw,clocks_event_reasons.active \
        --format=csv,noheader >> /tmp/smi.csv 2>&1
    sleep 3
  done ) &
SMI=$!
cd /tmp || exit 2
timeout 2400 "$B/llama-bench" -m "$M" -ngl 99 -sm "$SM" -fa 1 -b 4096 -ub 2048 -p 8192 -n 256 -r 3 -o json "$@" \
    > /tmp/lb.json 2> /tmp/lb.err
rc=$?
kill "$SMI" 2>/dev/null
echo "PERF-LB-RC $rc"
tail -5 /tmp/lb.err
echo "PERF-JSON-BEGIN"; cat /tmp/lb.json; echo "PERF-JSON-END"
echo "PERF-SMI-BEGIN"; awk -F', ' '{print $1, $2, $4, $8}' /tmp/smi.csv | sort | uniq -c | sort -rn | head -12; echo "PERF-SMI-END"
exit $rc
