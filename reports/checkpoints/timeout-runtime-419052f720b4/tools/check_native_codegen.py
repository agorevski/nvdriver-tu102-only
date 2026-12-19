#!/usr/bin/env python3
"""Inspect retained real constructors under production flags. Never load code."""
import hashlib
import argparse
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--object',type=Path,default=ROOT/'target/codegen/audit.o')
parser.add_argument('--report',type=Path,default=ROOT/'reports/native-path-codegen-validation.json')
parser.add_argument('--entrypoint',action='append',help='Explicit alternative retained entrypoint; defaults retain every production audit root')
parser.add_argument('--scope')
options = parser.parse_args()
obj = options.object
def run(*args): return subprocess.check_output(args, text=True)
assembly = run('objdump', '-drC', str(obj))
relocations = run('readelf', '-rW', str(obj))
sections = run('readelf', '-SW', str(obj))
symbols = run('nm', '--defined-only', str(obj))
fn = ''
frames = {}
for line in assembly.splitlines():
    match = re.search(r'^[0-9a-f]+ <(.+)>:$', line)
    if match: fn = match[1]
    match = re.search(r'\bsub\s+\$0x([0-9a-f]+),%rsp', line)
    if match: frames[fn] = frames.get(fn, 0) + int(match[1], 16)
    if re.search(r'\bpush\s', line): frames[fn] = frames.get(fn, 0) + 8
required = ['SMALL_VM_PREPARE', 'SMALL_VM_FREEZE', 'SMALL_VM_CLOSE', 'NATIVE_POPULATE', 'VRAM_PREPARE', 'VRAM_CLOSE', 'VRAM_CREATE', 'VRAM_ALLOCATE', 'VRAM_MAP', 'VRAM_COPY', 'VRAM_UNMAP', 'VRAM_RELEASE', 'VRAM_READ', 'VRAM_READ_LOCKED', 'VRAM_COPY_LOCKED', 'FIRMWARE_UNPACK', 'FIRMWARE_CLOSE', 'NATIVE_WPR_POLICY_READ', 'NATIVE_WPR_POLICY_CLOSE', 'NATIVE_WPR_GATHER', 'LSF_IMAGE_PREPARE', 'LSF_IMAGE_CLOSE', 'LSF_ENTRY_HEADERS', 'LSF_BOOT_DESCRIPTOR', 'SHARED_BAR2_PREPARE', 'SHARED_BAR2_CLOSE', 'SHARED_BAR2_FREEZE', 'SHARED_BAR2_BIND', 'SHARED_BAR2_RETIRE', 'SHARED_BAR2_REFERENCE', 'SHARED_BAR2_INSERT', 'SHARED_BAR2_REMOVE', 'TIMEOUT_FIELDS', 'TIMEOUT_COMMIT', 'TIMEOUT_INTERNAL_COMMIT', 'REGISTRY_DWORD_BASE', 'REGISTRY_DWORD_COMPLETE', 'FAULT_PREPARE_DEFAULT', 'FAULT_CLOSE', 'FAULT_RETIRE', 'QMD', 'CONSTANTS', 'PUSHBUFFER']
checks = {
    'actual_constructor_and_payload_roots_present': all(name in {line.split()[-1] for line in symbols.splitlines()} for name in (options.entrypoint or ['NV_RS_AUDIT_' + n for n in required])),
    'no_unsupported_GOT_relocations': 'GOT' not in relocations,
    'no_SIMD_x87_registers': not re.search(r'%(?:[xyz]mm\d+|mm\d+|st(?:\(|\b))', assembly),
    'bounded_fixed_function_stack': max(frames.values(), default=0) <= 1024,
    'no_dynamic_RSP_subtraction': not re.search(r'\bsub\s+%[^,]+,%rsp', assembly),
    'no_unwind_sections': not re.search(r'\.eh_frame|\.gcc_except_table', sections),
}
report = {'passed': all(checks.values()), 'checks': checks,
          'largest_conservative_function_stack_bytes': max(frames.values(), default=0),
          'largest_functions': sorted(frames.items(), key=lambda item: item[1], reverse=True)[:20],
          'object_sha256': hashlib.sha256(obj.read_bytes()).hexdigest(),
          'undefined_symbols': run('nm', '-u', str(obj)).splitlines(),
          'scope': 'Compile-only retained production SmallVm prepare/freeze/close and native payload composition/writers plus VRAM owner methods firmware unpack/close, and native WPR policy/gather and selected LSF image construction/headers/boot descriptors and concrete shared BAR2 prepare/close/freeze/bind/retire/reference/insert/remove and its actual fault prepare/default/close/retire, and actual canonical timeout field reads/commits and named DWORD base/complete registry composition, with utils.mk production flags and no guest memcpy/memset threshold overrides. Conservative per-function frame accounting is not a complete call-chain stack proof. This object must never be loaded or executed.'}
if options.scope: report['scope'] = options.scope
report['required_entrypoints'] = options.entrypoint or ['NV_RS_AUDIT_' + n for n in required]
options.report.write_text(json.dumps(report, indent=2) + '\n')
print(json.dumps({'passed': report['passed'], 'checks': checks, 'largest_functions': report['largest_functions'][:4]}))
raise SystemExit(0 if report['passed'] else 1)
