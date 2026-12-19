# Paths may be overridden for an explicit kernel/header tree and staging area.
KERNEL_UNAME ?= $(shell uname -r)
KERNEL_SOURCES ?= $(if $(SYSSRC),$(SYSSRC),/lib/modules/$(KERNEL_UNAME)/build)
KERNEL_OUTPUT ?= $(if $(SYSOUT),$(SYSOUT),$(KERNEL_SOURCES))
OBJCOPY ?= objcopy
RUSTC ?= $(HOME)/.cargo/bin/rustc
RUST_KERNEL_TARGET := x86_64-unknown-none
# Kernel target supplies a soft-float, no-SSE core; explicit flags document ABI.
RUST_KERNEL_FLAGS := --edition=2021 --crate-type=lib --target=$(RUST_KERNEL_TARGET) \
    --emit=obj -C opt-level=2 -C panic=abort -C relocation-model=static \
    -C code-model=kernel -C no-redzone=yes -C force-frame-pointers=yes \
    -C overflow-checks=yes -C debuginfo=1
