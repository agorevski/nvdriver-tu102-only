#!/usr/bin/env python3
"""Inspect actual generated Rust machine code; never load a module."""
import hashlib
import json
import pathlib
import re
import subprocess

root = pathlib.Path(__file__).resolve().parents[3]
obj = root / 'kernel-open/nvidia/nv-rust.o_binary'
module = root / 'kernel-open/nvidia_rs.ko'
def run(*args):
    return subprocess.check_output(args, text=True)
assembly = run('objdump', '-dr', str(obj))
sections = run('readelf', '-SW', str(obj))
undefined = run('nm', '-u', str(obj)).strip()
exports = run('nm', '--defined-only', str(obj))
undefined_symbols = {line.split()[-1] for line in undefined.splitlines()}
# Private C adapters are resolved inside this module, never by another driver.
# Keep this explicit: accepting an arbitrary nv_rs_* name would hide missing code.
private_adapters = {'nv_rs_dma_context_create', 'nv_rs_dma_context_close',
                    'nv_rs_dma_allocate', 'nv_rs_dma_map', 'nv_rs_dma_unmap', 'nv_rs_dma_release',
                    'nv_rs_copy_owned', 'nv_rs_gpu_module_get', 'nv_rs_gpu_module_put',
                    'nv_rs_gpu_registry_lock', 'nv_rs_gpu_registry_unlock'}
kernel_memory = {'memcpy', 'memset', 'memmove', 'memcmp', 'bcmp'}
nano_adapters = {'nv_rs_nano_payload_alloc', 'nv_rs_nano_payload_free',
                 'nv_rs_nano_create', 'nv_rs_nano_start',
                 'nv_rs_nano_cancel', 'nv_rs_nano_destroy'}
private_adapters |= nano_adapters
module_definitions = {line.split()[-1] for line in run('nm', '--defined-only', str(module)).splitlines() if line.split()}
referenced_adapters = undefined_symbols & private_adapters
checks = {
    'no_unresolved_rust_or_userspace_symbols': undefined_symbols <= kernel_memory | private_adapters,
    'private_adapters_resolved_in_module': referenced_adapters <= module_definitions,
    'nano_timer_adapters_present': nano_adapters <= module_definitions,
    'prepared_gpu_registry_entries_present': all(' T nv_rs_gpu_registry_' + name in exports
        for name in ('publish', 'retire')),
    'prepared_gpu_registry_lock_adapters_present':
        {'nv_rs_gpu_registry_lock', 'nv_rs_gpu_registry_unlock'} <= module_definitions,
    'no_simd_or_x87_registers': not re.search(r'%(?:[xyz]mm\d+|mm\d+|st(?:\(|\b))', assembly),
    'no_kernel_unsupported_got_relocations': 'GOT' not in run('readelf', '-rW', str(module)),
    'no_unwind_sections': not re.search(r'\.eh_frame|\.gcc_except_table', sections),
    'no_stack_reservation_above_1024_bytes': all(int(v,16)<=1024 for v in re.findall(r'sub\s+\$0x([0-9a-f]+),%rsp', assembly)),
    'no_rsp_redzone_references': not re.search(r'-0x[0-9a-f]+\(%rsp\)', assembly),
    'rust_protocol_entry_present': ' T nv_rs_protocol_version' in exports,
    'rust_event_selftest_present': ' T nv_rs_event_selftest' in exports,
    'rust_capabilities_entry_present': ' T nv_rs_gpu_capabilities' in exports,
    'rust_system_memory_entries_present': all(' T nv_rs_sysmem_' + name in exports
        for name in ('state_size', 'state_align', 'pin_size', 'pin_align', 'prepare',
                     'allocate', 'info', 'pin', 'unpin', 'sync', 'close')),
    'distinct_module_name': run('modinfo', '-F', 'name', str(module)).strip() == 'nvidia_rs',
    'no_pci_aliases': not run('modinfo', '-F', 'alias', str(module)).strip(),
}
report = {'checks': checks, 'rust_object_undefined_symbols': sorted(undefined_symbols),
          'private_adapters_resolved_in_module': sorted(referenced_adapters & module_definitions),
          'kernel_vermagic': run('modinfo', '-F', 'vermagic', str(module)).strip(),
          'sha256': {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest() for p in (obj, module)},
          'limits': ['Machine-code checks cover this build only.', 'This static check does not prove live execution; see the build-matched live-control-session.json.',
                     'Opt-in PCI bridge is present; empty pci_target binds no GPUs. Physical PCI/DMA/GPU behavior remains unvalidated.']}
print(json.dumps(report, indent=2))
raise SystemExit(0 if all(checks.values()) else 1)
