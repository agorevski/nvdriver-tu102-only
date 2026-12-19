#!/usr/bin/env bash
# Build target/llama_turing_2gpu/bin/{llama_kv_harness,peer_bench}.
#
# Env:
#   LLAMA_CPP_DIR      llama.cpp checkout (default ~/GIT/llama.cpp-latest)
#   LLAMA_BUILD_DIR    its CMake build dir (default $LLAMA_CPP_DIR/build-sm75)
#   LLAMA_INSTALL_DIR  install prefix used for find_package(llama) (default $LLAMA_CPP_DIR/install)
#   CUDA_HOME          CUDA toolkit (default /usr/local/cuda)
#   HOST_CC / HOST_CXX host compilers (default /usr/bin/gcc, /usr/bin/g++). CC/CXX are
#                      deliberately ignored: a conda environment exports its own toolchain there.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
LLAMA_CPP_DIR="${LLAMA_CPP_DIR:-$HOME/GIT/llama.cpp-latest}"
LLAMA_BUILD_DIR="${LLAMA_BUILD_DIR:-$LLAMA_CPP_DIR/build-sm75}"
LLAMA_INSTALL_DIR="${LLAMA_INSTALL_DIR:-$LLAMA_CPP_DIR/install}"
CUDA_HOME="${CUDA_HOME:-/usr/local/cuda}"
CC="${HOST_CC:-/usr/bin/gcc}"
CXX="${HOST_CXX:-/usr/bin/g++}"
export CC CXX CUDAHOSTCXX="$CXX"
# Keep a conda environment's compiler/linker flags and prefixes out of the build.
unset CFLAGS CXXFLAGS CPPFLAGS LDFLAGS CMAKE_PREFIX_PATH
ignore_prefix="${CONDA_PREFIX:-}"
export CUDAToolkit_ROOT="$CUDA_HOME"
NVCC="$CUDA_HOME/bin/nvcc"
out="$repo/target/llama_turing_2gpu"
bin="$out/bin"

die() { echo "build.sh: $*" >&2; exit 1; }

[ -f "$LLAMA_CPP_DIR/include/llama.h" ] || die "no llama.cpp checkout at $LLAMA_CPP_DIR"
[ -f "$LLAMA_BUILD_DIR/CMakeCache.txt" ] || die "no llama.cpp build at $LLAMA_BUILD_DIR"
if pgrep -f "cmake --build $(basename "$LLAMA_BUILD_DIR")" >/dev/null; then
    die "a build of $LLAMA_BUILD_DIR is still running; wait for it to finish"
fi
[ -x "$CXX" ] || die "C++ compiler not found: $CXX"
mkdir -p "$bin"

cache_get() { sed -n "s/^$1:[A-Z]*=//p" "$LLAMA_BUILD_DIR/CMakeCache.txt" | head -n1; }

commit="$(git -C "$LLAMA_CPP_DIR" rev-parse HEAD)"
build_number="$(sed -n 's/^set(LLAMA_BUILD_NUMBER \([0-9]*\))/\1/p' "$LLAMA_BUILD_DIR/llama-config.cmake" 2>/dev/null || true)"
build_tag="b${build_number:-unknown}-${commit:0:9}"

extra_libs=""
if [ "$(cache_get GGML_CUDA_NCCL)" = "ON" ]; then
    extra_libs="$(cache_get NCCL_LIBRARY)"
    [ -n "$extra_libs" ] && [ -e "$extra_libs" ] || die "llama.cpp built with NCCL but NCCL_LIBRARY not found"
fi

echo "build.sh: installing $LLAMA_BUILD_DIR -> $LLAMA_INSTALL_DIR" >&2
if ! cmake --install "$LLAMA_BUILD_DIR" --prefix "$LLAMA_INSTALL_DIR" >"$out/llama-install.log" 2>&1; then
    # A partial build (only some tool targets built) cannot run the full install.
    # Install just the libraries, headers and package config: the top-level
    # script without the examples/pocs/tools/app subdirectories.
    echo "build.sh: full install failed (partial build); installing libraries only" >&2
    sed -E '/include\(".*\/(examples|pocs|tools|app)\/cmake_install\.cmake"\)/d' \
        "$LLAMA_BUILD_DIR/cmake_install.cmake" >"$out/llama-lib-install.cmake"
    cmake -DCMAKE_INSTALL_PREFIX="$LLAMA_INSTALL_DIR" -P "$out/llama-lib-install.cmake" \
        >>"$out/llama-install.log" 2>&1 \
        || die "library install failed; see $out/llama-install.log"
fi

rm -rf "$out/build"
cmake -S "$here" -B "$out/build" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_C_COMPILER="$CC" -DCMAKE_CXX_COMPILER="$CXX" \
    -DCUDAToolkit_ROOT="$CUDA_HOME" \
    -DCMAKE_PREFIX_PATH="$LLAMA_INSTALL_DIR" \
    -DCMAKE_IGNORE_PREFIX_PATH="$ignore_prefix" \
    -DLLAMA_CPP_COMMIT="$commit" -DLLAMA_CPP_BUILD="$build_tag" \
    -DLLAMA_EXTRA_LINK_LIBS="$extra_libs"
cmake --build "$out/build" -j "$(nproc)"
install -m 0755 "$out/build/llama_kv_harness" "$bin/llama_kv_harness"
echo "build.sh: built $bin/llama_kv_harness (llama.cpp $build_tag)" >&2

if [ -f "$here/peer_bench.cu" ]; then
    [ -x "$NVCC" ] || die "nvcc not found: $NVCC"
    "$NVCC" -O2 -std=c++17 -arch=sm_75 -ccbin "$CXX" -o "$bin/peer_bench" "$here/peer_bench.cu"
    echo "build.sh: built $bin/peer_bench" >&2
else
    echo "build.sh: $here/peer_bench.cu absent; skipping peer_bench" >&2
fi
