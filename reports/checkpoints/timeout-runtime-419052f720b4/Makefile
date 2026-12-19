ROOT := $(abspath $(dir $(lastword $(MAKEFILE_LIST))))
include $(ROOT)/version.mk
include $(ROOT)/utils.mk
.PHONY: all modules modules_install clean help
all: modules
modules:
	@test "$(NV_KERNEL_MODULES)" = "" -o "$(NV_KERNEL_MODULES)" = "nvidia_rs" || { echo "Only diagnostic nvidia_rs is implemented; NVIDIA GPU/UVM/DRM modules unsupported"; exit 2; }
	$(MAKE) -C $(ROOT)/src/nvidia all
	$(MAKE) -C $(KERNEL_OUTPUT) M=$(ROOT)/kernel-open modules
	cd $(ROOT) && python3 tools/check_kernel_module.py
# Staging is mandatory: this project must never replace the working driver.
modules_install: modules
	@test -n "$(INSTALL_MOD_PATH)" -a "$(INSTALL_MOD_PATH)" != "/" || { echo "Set INSTALL_MOD_PATH to a staging directory"; exit 2; }
	$(MAKE) -C $(KERNEL_OUTPUT) M=$(ROOT)/kernel-open INSTALL_MOD_PATH=$(abspath $(INSTALL_MOD_PATH)) DEPMOD=true modules_install
clean:
	$(MAKE) -C $(KERNEL_OUTPUT) M=$(ROOT)/kernel-open clean
	$(MAKE) -C $(ROOT)/src/nvidia clean
help:
	@echo "make modules: build nvidia_rs diagnostic module (no GPU/CUDA support)"
	@echo "make modules_install INSTALL_MOD_PATH=/absolute/staging: stage only"
	@echo "make clean; override KERNEL_UNAME/KERNEL_SOURCES/KERNEL_OUTPUT as needed"

CARGO ?= $(HOME)/.cargo/bin/cargo
REA_PYTHON ?= $(HOME)/.local/opt/rea-python/bin/python
.PHONY: test check
# Run from repository root so rustup selects the pinned toolchain.
test:
	cd $(ROOT) && $(CARGO) test --workspace
.PHONY: native-hello test-native-hello
native-hello: $(ROOT)/target/hardware-hello/native-hello $(ROOT)/target/hardware-hello/native_hello.sm70.cubin
$(ROOT)/target/hardware-hello/native-hello: $(ROOT)/tests/hardware/native_hello.rs
	@mkdir -p $(dir $@)
	cd $(ROOT) && $(RUSTC) --edition 2021 -D warnings $< -o $@
$(ROOT)/target/hardware-hello/native_hello.sm70.cubin: $(ROOT)/tests/hardware/native_hello.cu
	@mkdir -p $(dir $@)
	nvcc --cubin -arch=sm_70 $< -o $@
test-native-hello: native-hello
	@test -n "$(PCI_BDF)" -a -n "$(EXPECT_PCI_DRIVER)" -a -n "$(EVIDENCE_LABEL)" || { echo "Set PCI_BDF, EXPECT_PCI_DRIVER and EVIDENCE_LABEL"; exit 2; }
	cd $(ROOT) && python3 tools/run_native_hello.py --pci "$(PCI_BDF)" --expect-pci-driver "$(EXPECT_PCI_DRIVER)" --label "$(EVIDENCE_LABEL)"
check:
	cd $(ROOT) && $(CARGO) fmt --all -- --check
	cd $(ROOT) && $(CARGO) clippy --workspace --all-targets -- -D warnings
	cd $(ROOT) && python3 tools/generate_hardware.py --check
	cd $(ROOT) && python3 tools/generate_gpfifo_oracle.py --check
	cd $(ROOT) && python3 tools/generate_native_gpfifo_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_native_method_size_oracle.py --check
	cd $(ROOT) && python3 tools/generate_timeout_oracle.py --check
	cd $(ROOT) && python3 tools/generate_thread_timeout_oracle.py --check
	cd $(ROOT) && tools/generate_pf_board_ids.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_timer_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_timer_low_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_timer_delay_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_timer_bindings_binary.py
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_generate_aspm_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_generate_register_policy_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_check_lpwr108.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_generate_clock_pool_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_generate_clock_objects_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_generate_clock_object_metadata.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_generate_owned_clock_templates.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_clock_factory_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_clock_registry_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_vram_size_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_vram_pramin_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_vram_pramin_read_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_bar2_root_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_bar2_bind_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_bar2_tlb_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_clock_preinit_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_instances_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_native_shader.py
	cd $(ROOT) && $(REA_PYTHON) tools/generate_gr_load_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_gr_netlist_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_fecs_mailbox_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_nbsi_prefix_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_acpi_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_acpi_history_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/gpu_generate_clock_level_program.py --check
	cd $(ROOT) && python3 tools/gpu_generate_clock_owned_oracle.py --check
	cd $(ROOT) && python3 tools/gpu_generate_clock_factory_oracle.py --check
	cd $(ROOT) && python3 tools/gpu_generate_clock_cache_data.py --check
	cd $(ROOT) && python3 tools/gpu_generate_clock_cache_oracle.py --check
	cd $(ROOT) && python3 tools/gpu_generate_clock_inputs_oracle.py --check
	cd $(ROOT) && python3 tools/generate_host_time_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_host_time_bindings.py
	cd $(ROOT) && $(REA_PYTHON) tools/check_thread_registration_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_timer_init_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_gpu_timer_interrupt_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/timer-state-load-oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/timer-alarm-oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/timer-alarm-vectors.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_bar2_timeout_policy_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_timeout_config_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_timeout_registry_binary.py --check
	cd $(ROOT) && python3 tools/check_system_time_source.py
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_fwcopy_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_tail_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_source_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_supplied_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_cached_source_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/generate_pf_rom_prom_oracle.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_pf_rom_linux_leaves_binary.py
	cd $(ROOT) && $(REA_PYTHON) tools/check_fault_backing_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_fault_default_size_binary.py --check
	cd $(ROOT) && $(REA_PYTHON) tools/check_channel_bindings_binary.py

.PHONY: test-host-adapters test-vm-adapters
test-host-adapters:
	cd $(ROOT) && CARGO="$(CARGO)" $(REA_PYTHON) tools/test_gpu_firmware_unpack.py
	cd $(ROOT) && bash tools/test_gpu_firmware_owner.sh
	cd $(ROOT) && bash tools/test_lsf_image_owner.sh
	cd $(ROOT) && sh tools/test_file_cleanup.sh
	cd $(ROOT) && sh tools/test_native_compute.sh
	cd $(ROOT) && src/nvidia/kernel/run-host-fixtures.sh
	cd $(ROOT) && tools/test_dma_bridge.sh
	cd $(ROOT) && tools/test_system_memory_bridge.sh
	cd $(ROOT) && sh tools/test_rom_capture_bridge.sh
	cd $(ROOT) && sh tools/test_thread_state_bridge.sh
	cd $(ROOT) && sh tools/test_gpu_registry.sh
	cd $(ROOT) && sh tools/test_clock_store.sh
	cd $(ROOT) && sh tools/test_timer_init_bridge.sh
	cd $(ROOT) && sh tools/test_rom_fw_bridge.sh
	cd $(ROOT) && tools/check_irq_mock.sh
	cd $(ROOT) && tools/test_pci_bridge.sh
	cd $(ROOT) && mkdir -p target
	cd $(ROOT) && $(CC) -std=c11 -Wall -Wextra -Werror -I src/nvidia/kernel src/nvidia/kernel/pci-fixtures.c -o target/pci-fixtures
	cd $(ROOT) && target/pci-fixtures
# Requires QEMU/KVM and sudo access for reading the host kernel and /dev/kvm.
# No host device is passed through to the guest.
test-vm-adapters:
	cd $(ROOT) && tools/vm/build_guest_test.sh
	cd $(ROOT) && tools/vm/build_initramfs.sh
	cd $(ROOT) && python3 tools/vm/run_guest.py
	cd $(ROOT) && python3 tools/vm/run_guest.py --iommu
	cd $(ROOT) && python3 tests/vm/test_result_gate.py
