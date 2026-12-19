ROOT := $(abspath ../..)
include $(ROOT)/utils.mk
RUST_COMMON := $(filter-out --crate-type=lib --emit=obj,$(RUST_KERNEL_FLAGS)) -C embed-bitcode=yes
OUT := $(ROOT)/kernel-open/nvidia
ABI_SRC := $(ROOT)/src/common/abi/src/lib.rs
CORE_SRC := $(shell find src -name '*.rs')
.PHONY: all clean
all: $(OUT)/nv-rust.o_binary
$(OUT)/libnv_rs_abi.rlib: $(ABI_SRC) Makefile $(ROOT)/utils.mk
	$(RUSTC) $(RUST_COMMON) --crate-name nv_rs_abi --crate-type=rlib $< -o $@
$(OUT)/libnv_rs_core.rlib: src/lib.rs $(CORE_SRC) $(OUT)/libnv_rs_abi.rlib Makefile
	$(RUSTC) $(RUST_COMMON) --crate-name nv_rs_core --crate-type=rlib $< --extern nv_rs_abi=$(OUT)/libnv_rs_abi.rlib -o $@
$(OUT)/libnv_rs_kernel.a: kernel/lib.rs kernel/protocol.rs kernel/pci.rs kernel/dma.rs kernel/fault_ring.rs kernel/fault_owner.rs kernel/fault_bar2.rs kernel/fault_thread.rs kernel/irq.rs kernel/page_tables.rs kernel/instance.rs kernel/gpu.rs kernel/gpu_registry.rs kernel/pf_software.rs kernel/gpu_arch.rs kernel/system_os.rs kernel/system_platform.rs kernel/mmu_init.rs kernel/registry.rs kernel/firmware.rs kernel/small_vm.rs kernel/vram.rs kernel/native_program.rs kernel/fifo.rs kernel/fifo_memory.rs kernel/fifo_ids.rs kernel/fifo_ramfc.rs kernel/fifo_methods.rs kernel/fifo_init.rs kernel/fifo_reset.rs kernel/bar2_tables.rs kernel/shared_bar2.rs kernel/lsf_image.rs kernel/native_channel.rs kernel/wpr_shadow.rs kernel/rm_devices.rs kernel/rm_device_controls.rs kernel/rom.rs kernel/rom_cache.rs kernel/rom_fw.rs kernel/rom_source.rs kernel/rom_acquire.rs kernel/clock.rs kernel/clock_store.rs kernel/clock_store_transport.rs kernel/nano_timer.rs kernel/timer.rs kernel/timer_event.rs kernel/scheduling.rs kernel/thread.rs kernel/thread_state.rs kernel/timeout_runtime.rs kernel/hypervisor.rs kernel/system_memory.rs kernel/system_memory_ffi.rs $(OUT)/libnv_rs_core.rlib $(OUT)/libnv_rs_abi.rlib $(ROOT)/rust-toolchain.toml
	$(RUSTC) $(RUST_COMMON) --crate-type=staticlib -C lto=fat --crate-name nv_rs_kernel $< --extern nv_rs_abi=$(OUT)/libnv_rs_abi.rlib --extern nv_rs_core=$(OUT)/libnv_rs_core.rlib -L dependency=$(OUT) -o $@
$(OUT)/nv-rust.o_binary: $(OUT)/libnv_rs_kernel.a
	$(LD) -r --gc-sections --whole-archive $< --no-whole-archive $(foreach name,protocol_version gpu_capabilities device_size file_size state_align device_init file_open file_close ioctl nested_plan nested_copy_error rm_preflight rm_ioctl event_selftest pci_admitted gpu_state_size gpu_state_align gpu_prepare gpu_prepare_owned gpu_set_probe_identity gpu_registry_publish gpu_registry_retire gpu_close gpu_set_cleanup gpu_mark_removed gpu_release_driver gpu_retry_cleanup sysmem_state_size sysmem_state_align sysmem_pin_size sysmem_pin_align sysmem_prepare sysmem_allocate sysmem_info sysmem_pin sysmem_unpin sysmem_sync sysmem_close,-u nv_rs_$(name)) -o $@
	$(OBJCOPY) --remove-section=.llvmbc --remove-section=.llvmcmd --remove-section=.eh_frame --remove-section=.eh_frame_hdr --remove-section=.gcc_except_table $@
clean:
	$(RM) $(OUT)/libnv_rs_kernel.a $(OUT)/nv-rust.o_binary $(OUT)/libnv_rs_abi.rlib $(OUT)/libnv_rs_core.rlib

.PHONY: audit-codegen
audit-codegen: $(OUT)/libnv_rs_core.rlib $(OUT)/libnv_rs_abi.rlib
	@mkdir -p $(ROOT)/target/codegen
	$(RUSTC) $(RUST_COMMON) --cfg 'feature="codegen_audit"' --crate-type=staticlib -C lto=fat --crate-name nv_rs_codegen_audit kernel/lib.rs --extern nv_rs_abi=$(OUT)/libnv_rs_abi.rlib --extern nv_rs_core=$(OUT)/libnv_rs_core.rlib -L dependency=$(OUT) -o $(ROOT)/target/codegen/audit.a
	$(LD) -r --gc-sections --whole-archive $(ROOT)/target/codegen/audit.a --no-whole-archive $(foreach name,SMALL_VM_PREPARE SMALL_VM_FREEZE SMALL_VM_CLOSE NATIVE_POPULATE VRAM_PREPARE VRAM_CLOSE VRAM_CREATE VRAM_ALLOCATE VRAM_MAP VRAM_COPY VRAM_UNMAP VRAM_RELEASE VRAM_READ VRAM_READ_LOCKED VRAM_COPY_LOCKED FIRMWARE_UNPACK FIRMWARE_CLOSE NATIVE_WPR_POLICY_READ NATIVE_WPR_POLICY_CLOSE NATIVE_WPR_GATHER LSF_IMAGE_PREPARE LSF_IMAGE_CLOSE LSF_ENTRY_HEADERS LSF_BOOT_DESCRIPTOR SHARED_BAR2_PREPARE SHARED_BAR2_CLOSE SHARED_BAR2_FREEZE SHARED_BAR2_BIND SHARED_BAR2_RETIRE SHARED_BAR2_REFERENCE SHARED_BAR2_INSERT SHARED_BAR2_REMOVE FAULT_PREPARE_DEFAULT FAULT_CLOSE FAULT_RETIRE TIMEOUT_FIELDS TIMEOUT_COMMIT TIMEOUT_INTERNAL_COMMIT REGISTRY_DWORD_BASE REGISTRY_DWORD_COMPLETE QMD CONSTANTS PUSHBUFFER,-u NV_RS_AUDIT_$(name)) -o $(ROOT)/target/codegen/audit.o
	$(OBJCOPY) --remove-section=.llvmbc --remove-section=.llvmcmd --remove-section=.eh_frame --remove-section=.eh_frame_hdr --remove-section=.gcc_except_table $(ROOT)/target/codegen/audit.o

# Compile the exact OS-event exercise under production flags, independently of
# the legacy guest image's memcpy/memset lowering overrides. Never load this object.
.PHONY: audit-os-event
audit-os-event: $(OUT)/libnv_rs_core.rlib $(OUT)/libnv_rs_abi.rlib
	@mkdir -p $(ROOT)/target/codegen
	$(RUSTC) $(RUST_COMMON) --crate-type=staticlib -C lto=fat --crate-name nv_rs_os_event_audit $(ROOT)/tests/vm/rust_backing.rs --extern nv_rs_abi=$(OUT)/libnv_rs_abi.rlib --extern nv_rs_core=$(OUT)/libnv_rs_core.rlib -L dependency=$(OUT) -o $(ROOT)/target/codegen/os-event-production.a
	$(LD) -r --gc-sections --whole-archive $(ROOT)/target/codegen/os-event-production.a --no-whole-archive -u vm_os_event -o $(ROOT)/target/codegen/os-event-production.o
	$(OBJCOPY) --remove-section=.llvmbc --remove-section=.llvmcmd --remove-section=.eh_frame --remove-section=.eh_frame_hdr --remove-section=.gcc_except_table $(ROOT)/target/codegen/os-event-production.o
	cd $(ROOT) && python3 tools/check_native_codegen.py --object target/codegen/os-event-production.o --report reports/timer-os-event-production-codegen.json --entrypoint vm_os_event --scope 'Compile-only real Linux OS-event wrapper exercise with the QEMU one-event test dispatch under unchanged utils.mk production flags; no guest memcpy/memset lowering overrides. This tests one concrete OS-only callback type, not an RM list/dispatch provider or GPU readiness. Per-function stack is not a call-chain bound. Object never loaded.'
