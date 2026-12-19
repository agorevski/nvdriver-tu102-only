#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
OUT="$ROOT/target/vm-module"
mkdir -p "$OUT"
for source in pci_adapter dma_adapter irq_adapter clock_adapter nano_timer_adapter rom_buffer scheduling_adapter thread_adapter thread_state_adapter rom_fw_adapter gpu_owner memory_copy clock_store_adapter; do
 cp "$ROOT/kernel-open/nvidia/$source.c" "$ROOT/kernel-open/nvidia/$source.h" "$OUT/"
done
cp "$ROOT/kernel-open/nvidia/gpu_bridge.h" "$ROOT/kernel-open/nvidia/system_memory_bridge.h" "$ROOT/tests/vm/gpu_close_fault.c" "$OUT/"
cp "$ROOT/tests/vm/edu_adapter_test.c" "$ROOT/tests/vm/rom_fw_test.c" "$ROOT/tests/vm/rom_fw_test.h" "$OUT/"
cp "$ROOT/tests/vm/rom_cpu_test.c" "$ROOT/tests/vm/fault_word_test.c" "$ROOT/tests/vm/fault_word_test.h" "$OUT/"
cp "$ROOT/tests/dma-mock/page_table_oracle.c" "$ROOT/abi/mmu/volta_dev_mmu.h" "$ROOT/abi/mmu/gp100_dev_ram.h" "$ROOT/abi/mmu/gv100_dev_ram.h" "$OUT/"
cd "$ROOT"
RUSTC=${RUSTC:-$HOME/.cargo/bin/rustc}
RUSTFLAGS="--edition=2021 --target=x86_64-unknown-none -C opt-level=2 -C panic=abort -C relocation-model=static -C code-model=kernel -C llvm-args=--max-store-memcpy=4096 -C llvm-args=--max-store-memset=4096 -C no-redzone=yes -C force-frame-pointers=yes -C overflow-checks=yes -C embed-bitcode=yes"
"$RUSTC" $RUSTFLAGS --crate-name nv_rs_abi --crate-type=rlib src/common/abi/src/lib.rs -o "$OUT/libnv_rs_abi.rlib"
"$RUSTC" $RUSTFLAGS --crate-name nv_rs_core --crate-type=rlib src/nvidia/src/lib.rs --extern nv_rs_abi="$OUT/libnv_rs_abi.rlib" -o "$OUT/libnv_rs_core.rlib"
"$RUSTC" $RUSTFLAGS --crate-name vm_rust_backing --crate-type=staticlib -C lto=fat tests/vm/rust_backing.rs --extern nv_rs_abi="$OUT/libnv_rs_abi.rlib" --extern nv_rs_core="$OUT/libnv_rs_core.rlib" -L dependency="$OUT" -o "$OUT/libvm_rust_backing.a"
ld -r --gc-sections --whole-archive "$OUT/libvm_rust_backing.a" --no-whole-archive -u vm_rust_backing -u vm_rust_backing_size -u vm_rust_backing_align -u vm_gpu_lease_size -u vm_gpu_lease_acquire -u vm_gpu_lease_ready -u vm_gpu_lease_drop -u vm_gpu_registers_size -u vm_gpu_registers_acquire -u vm_gpu_registers_read -u vm_gpu_registers_write -u vm_gpu_registers_drop -u vm_gpu_locked_size -u vm_gpu_locked_acquire -u vm_gpu_locked_read -u vm_gpu_locked_write -u vm_gpu_locked_drop -u vm_gpu_waited_acquire -u vm_native_memory -u vm_gpu_registry_probe -u vm_gpu_registry_removed -u vm_nano_timer -u vm_nano_size -u vm_nano_hold -u vm_nano_removed -u vm_host_services -u vm_host_irq_services -u vm_thread_state -u nv_rs_gpu_state_size -u nv_rs_gpu_state_align -u nv_rs_gpu_prepare_owned -u nv_rs_gpu_set_probe_identity -u nv_rs_gpu_registry_publish -u nv_rs_gpu_registry_retire -u nv_rs_gpu_mark_removed -u nv_rs_gpu_release_driver -u nv_rs_gpu_retry_cleanup -u nv_rs_gpu_close -u nv_rs_sysmem_state_size -u nv_rs_sysmem_state_align -u nv_rs_sysmem_prepare -u nv_rs_sysmem_allocate -u nv_rs_sysmem_close -o "$OUT/rust_backing.o_binary"
objcopy --remove-section=.llvmbc --remove-section=.llvmcmd --remove-section=.eh_frame --remove-section=.eh_frame_hdr --remove-section=.gcc_except_table "$OUT/rust_backing.o_binary"
cat > "$OUT/Makefile" <<'MAKEFILE'
obj-m += nv_rs_edu_test.o
nv_rs_edu_test-y := edu_adapter_test.o pci_adapter.o dma_adapter.o irq_adapter.o clock_adapter.o nano_timer_adapter.o rom_buffer.o rom_cpu_test.o scheduling_adapter.o thread_adapter.o thread_state_adapter.o rom_fw_adapter.o rom_fw_test.o fault_word_test.o gpu_owner.o gpu_close_fault.o memory_copy.o clock_store_adapter.o rust_backing.o page_table_oracle.o
ccflags-y += -DNV_RS_PCI_TEST_EDU -DNV_RS_ROM_FW_VM_FIXTURE -Dnv_rs_dma_context_close=nv_rs_dma_context_close_inner
quiet_cmd_rustcopy = RUSTOBJ $@
      cmd_rustcopy = cp $< $@
targets += rust_backing.o
$(obj)/rust_backing.o: $(src)/rust_backing.o_binary FORCE
	$(call if_changed,rustcopy)
MAKEFILE
make -C "/lib/modules/$(uname -r)/build" M="$OUT" modules
python3 "$ROOT/tools/vm/verify_rust_guest.py"
