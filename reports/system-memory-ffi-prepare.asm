
kernel-open/nvidia/nv-rust.o_binary:     file format elf64-x86-64


Disassembly of section .text._RINvXs9_NtNtNtCsjPmCv1BfRTS_4core4iter8adapters4fuseINtB6_4FuseINtNtNtBc_5slice4iter4IterINtNtBc_6option6OptionNtNtCs4wok82BDgti_10nv_rs_core2rm6ObjectEEEINtB6_8FuseImplBZ_E8try_folduNCINvNtB8_7flatten15try_flatten_oneRB1p_uINtNtNtBc_3ops12control_flow11ControlFlowuENCINvNvNtNtNtBa_6traits8iterator8Iterator3any5checkRB1L_NCNvMs3_B1N_INtB1N_9PerFileRmKj40_E14allocate_inner0E0E0B3A_ECsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text._RNvMs0_NtCs4wok82BDgti_10nv_rs_core3dmaINtB5_7ManagerNtNtCsasxyZCYDw83_12nv_rs_kernel3dma8LinuxDmaKj1_E4freeBT_:

Disassembly of section .text._RNvMs3_NtCs4wok82BDgti_10nv_rs_core2rmINtB5_9PerFileRmKj40_E11next_objectCsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text._RNvMs3_NtCs4wok82BDgti_10nv_rs_core2rmINtB5_9PerFileRmKj40_E9free_treeCsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text._RNvXs4_NtCs4wok82BDgti_10nv_rs_core2rmINtB5_9PerFileRmKj40_ENtNtB7_9transport9RmBackend7controlCsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text._RNvXs4_NtCs4wok82BDgti_10nv_rs_core2rmINtB5_9PerFileRmKj40_ENtNtB7_9transport9RmBackend8allocateCsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text._RNvXsB_NtNtCsjPmCv1BfRTS_4core5slice3cmpmNtB5_13SliceContains14slice_contains:

Disassembly of section .text.nv_rs_device_init:

Disassembly of section .text.nv_rs_device_size:

Disassembly of section .text.nv_rs_event_selftest:

Disassembly of section .text.nv_rs_file_close:

Disassembly of section .text.nv_rs_file_open:

Disassembly of section .text.nv_rs_file_size:

Disassembly of section .text.nv_rs_gpu_capabilities:

Disassembly of section .text.nv_rs_ioctl:

Disassembly of section .text.nv_rs_nested_copy_error:

Disassembly of section .text.nv_rs_nested_plan:

Disassembly of section .text.nv_rs_pci_admitted:

Disassembly of section .text.nv_rs_protocol_version:

Disassembly of section .text.nv_rs_rm_ioctl:

Disassembly of section .text.nv_rs_rm_preflight:

Disassembly of section .text.unlikely._RNvNtCsjPmCv1BfRTS_4core9panicking9panic_fmt:

Disassembly of section .text.unlikely._RNvNtNtCsjPmCv1BfRTS_4core5slice5index16slice_index_fail:

Disassembly of section .text.unlikely._RNvNtCsjPmCv1BfRTS_4core9panicking18panic_bounds_check:

Disassembly of section .text.unlikely._RNvNtCsjPmCv1BfRTS_4core6result13unwrap_failed:

Disassembly of section .text.unlikely._RNvNtNtCsjPmCv1BfRTS_4core9panicking11panic_const24panic_const_add_overflow:

Disassembly of section .text._RNvNtCs4wok82BDgti_10nv_rs_core9transport12decode_alloc:

Disassembly of section .text._RINvNtCs4wok82BDgti_10nv_rs_core9transport8dispatchINtNtB4_2rm9PerFileRmKj40_EECsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text._RNvMs2_NtCs4wok82BDgti_10nv_rs_core6eventsINtB5_10EventTableKj2_Kj1_E10close_fileCsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text._RNvMs2_NtCs4wok82BDgti_10nv_rs_core6eventsINtB5_10EventTableKj2_Kj1_E11event_stateCsasxyZCYDw83_12nv_rs_kernel:

Disassembly of section .text.nv_rs_gpu_close:

Disassembly of section .text.nv_rs_gpu_mark_removed:

Disassembly of section .text.nv_rs_gpu_prepare:

Disassembly of section .text._RNvMs0_NtCsasxyZCYDw83_12nv_rs_kernel3gpuNtB5_9KernelGpu7prepare:

Disassembly of section .text.nv_rs_gpu_prepare_owned:

Disassembly of section .text.nv_rs_gpu_release_driver:

Disassembly of section .text.nv_rs_gpu_retry_cleanup:

Disassembly of section .text.nv_rs_gpu_set_cleanup:

Disassembly of section .text.nv_rs_gpu_state_align:

Disassembly of section .text.nv_rs_gpu_state_size:

Disassembly of section .text.nv_rs_sysmem_allocate:

Disassembly of section .text.nv_rs_sysmem_close:

Disassembly of section .text.nv_rs_sysmem_info:

Disassembly of section .text.nv_rs_sysmem_pin:

Disassembly of section .text.nv_rs_sysmem_pin_size:

Disassembly of section .text.nv_rs_sysmem_prepare:

0000000000000000 <nv_rs_sysmem_prepare>:
   0:	b8 ea ff ff ff       	mov    $0xffffffea,%eax
   5:	41 f6 c0 03          	test   $0x3,%r8b
   9:	0f 85 c2 01 00 00    	jne    1d1 <nv_rs_sysmem_prepare+0x1d1>
   f:	4d 85 c0             	test   %r8,%r8
  12:	0f 84 b9 01 00 00    	je     1d1 <nv_rs_sysmem_prepare+0x1d1>
  18:	41 89 c9             	mov    %ecx,%r9d
  1b:	41 83 e1 07          	and    $0x7,%r9d
  1f:	0f 85 ac 01 00 00    	jne    1d1 <nv_rs_sysmem_prepare+0x1d1>
  25:	48 85 c9             	test   %rcx,%rcx
  28:	0f 84 a3 01 00 00    	je     1d1 <nv_rs_sysmem_prepare+0x1d1>
  2e:	48 85 d2             	test   %rdx,%rdx
  31:	0f 84 9a 01 00 00    	je     1d1 <nv_rs_sysmem_prepare+0x1d1>
  37:	41 89 d1             	mov    %edx,%r9d
  3a:	41 83 e1 07          	and    $0x7,%r9d
  3e:	0f 85 8d 01 00 00    	jne    1d1 <nv_rs_sysmem_prepare+0x1d1>
  44:	55                   	push   %rbp
  45:	48 89 e5             	mov    %rsp,%rbp
  48:	41 57                	push   %r15
  4a:	41 56                	push   %r14
  4c:	41 55                	push   %r13
  4e:	41 54                	push   %r12
  50:	53                   	push   %rbx
  51:	48 81 ec 88 01 00 00 	sub    $0x188,%rsp
  58:	41 c7 00 00 00 00 00 	movl   $0x0,(%r8)
  5f:	44 8b 7a 38          	mov    0x38(%rdx),%r15d
  63:	41 83 ff 10          	cmp    $0x10,%r15d
  67:	41 0f 92 c1          	setb   %r9b
  6b:	83 7a 3c 00          	cmpl   $0x0,0x3c(%rdx)
  6f:	44 8b 72 0c          	mov    0xc(%rdx),%r14d
  73:	41 0f 94 c2          	sete   %r10b
  77:	45 8d 5e e0          	lea    -0x20(%r14),%r11d
  7b:	41 83 fb 21          	cmp    $0x21,%r11d
  7f:	41 0f 92 c3          	setb   %r11b
  83:	45 20 ca             	and    %r9b,%r10b
  86:	45 20 da             	and    %r11b,%r10b
  89:	41 80 fa 01          	cmp    $0x1,%r10b
  8d:	0f 85 2d 01 00 00    	jne    1c0 <nv_rs_sysmem_prepare+0x1c0>
  93:	48 85 f6             	test   %rsi,%rsi
  96:	41 0f 94 c1          	sete   %r9b
  9a:	40 f6 c6 07          	test   $0x7,%sil
  9e:	41 0f 95 c2          	setne  %r10b
  a2:	45 08 ca             	or     %r9b,%r10b
  a5:	0f 85 15 01 00 00    	jne    1c0 <nv_rs_sysmem_prepare+0x1c0>
  ab:	8b 02                	mov    (%rdx),%eax
  ad:	89 45 cc             	mov    %eax,-0x34(%rbp)
  b0:	8b 42 04             	mov    0x4(%rdx),%eax
  b3:	89 45 d0             	mov    %eax,-0x30(%rbp)
  b6:	8b 42 08             	mov    0x8(%rdx),%eax
  b9:	89 45 d4             	mov    %eax,-0x2c(%rbp)
  bc:	4c 8b 6a 10          	mov    0x10(%rdx),%r13
  c0:	4c 8b 4a 18          	mov    0x18(%rdx),%r9
  c4:	48 8b 5a 20          	mov    0x20(%rdx),%rbx
  c8:	4c 8b 52 28          	mov    0x28(%rdx),%r10
  cc:	44 8b 5a 30          	mov    0x30(%rdx),%r11d
  d0:	8b 52 34             	mov    0x34(%rdx),%edx
  d3:	8b 46 30             	mov    0x30(%rsi),%eax
  d6:	66 2e 0f 1f 84 00 00 	cs nopw 0x0(%rax,%rax,1)
  dd:	00 00 00 
  e0:	3d ff ff ff 3f       	cmp    $0x3fffffff,%eax
  e5:	0f 87 b7 00 00 00    	ja     1a2 <nv_rs_sysmem_prepare+0x1a2>
  eb:	85 c0                	test   %eax,%eax
  ed:	0f 84 af 00 00 00    	je     1a2 <nv_rs_sysmem_prepare+0x1a2>
  f3:	3d ff ff ff 3f       	cmp    $0x3fffffff,%eax
  f8:	0f 84 a4 00 00 00    	je     1a2 <nv_rs_sysmem_prepare+0x1a2>
  fe:	44 8d 60 01          	lea    0x1(%rax),%r12d
 102:	f0 44 0f b1 66 30    	lock cmpxchg %r12d,0x30(%rsi)
 108:	75 d6                	jne    e0 <nv_rs_sysmem_prepare+0xe0>
 10a:	48 83 7e 18 00       	cmpq   $0x0,0x18(%rsi)
 10f:	0f 84 bd 00 00 00    	je     1d2 <nv_rs_sysmem_prepare+0x1d2>
 115:	48 39 7e 10          	cmp    %rdi,0x10(%rsi)
 119:	0f 84 3c 01 00 00    	je     25b <nv_rs_sysmem_prepare+0x25b>
 11f:	b8 ff ff ff ff       	mov    $0xffffffff,%eax
 124:	f0 0f c1 46 30       	lock xadd %eax,0x30(%rsi)
 129:	25 ff ff ff 7f       	and    $0x7fffffff,%eax
 12e:	3d 01 00 00 40       	cmp    $0x40000001,%eax
 133:	0f 85 04 02 00 00    	jne    33d <nv_rs_sysmem_prepare+0x33d>
 139:	b9 00 00 00 c0       	mov    $0xc0000000,%ecx
 13e:	b8 00 00 00 40       	mov    $0x40000000,%eax
 143:	f0 0f b1 4e 30       	lock cmpxchg %ecx,0x30(%rsi)
 148:	0f 85 ef 01 00 00    	jne    33d <nv_rs_sysmem_prepare+0x33d>
 14e:	8b 06                	mov    (%rsi),%eax
 150:	48 8b 7e 08          	mov    0x8(%rsi),%rdi
 154:	48 c7 06 00 00 00 00 	movq   $0x0,(%rsi)
 15b:	83 f8 01             	cmp    $0x1,%eax
 15e:	75 1f                	jne    17f <nv_rs_sysmem_prepare+0x17f>
 160:	48 85 ff             	test   %rdi,%rdi
 163:	74 13                	je     178 <nv_rs_sysmem_prepare+0x178>
 165:	48 89 f3             	mov    %rsi,%rbx
 168:	e8 00 00 00 00       	call   16d <nv_rs_sysmem_prepare+0x16d>
			169: R_X86_64_PLT32	nv_rs_dma_context_close-0x4
 16d:	48 89 de             	mov    %rbx,%rsi
 170:	85 c0                	test   %eax,%eax
 172:	0f 84 b3 01 00 00    	je     32b <nv_rs_sysmem_prepare+0x32b>
 178:	48 c7 06 01 00 00 00 	movq   $0x1,(%rsi)
 17f:	48 8b 46 20          	mov    0x20(%rsi),%rax
 183:	48 8b 7e 28          	mov    0x28(%rsi),%rdi
 187:	48 83 7e 18 00       	cmpq   $0x0,0x18(%rsi)
 18c:	c7 46 30 01 00 00 40 	movl   $0x40000001,0x30(%rsi)
 193:	0f 84 a4 01 00 00    	je     33d <nv_rs_sysmem_prepare+0x33d>
 199:	ff d0                	call   *%rax
 19b:	b8 ea ff ff ff       	mov    $0xffffffea,%eax
 1a0:	eb 1e                	jmp    1c0 <nv_rs_sysmem_prepare+0x1c0>
 1a2:	a9 ff ff ff 3f       	test   $0x3fffffff,%eax
 1a7:	b9 ed ff ff ff       	mov    $0xffffffed,%ecx
 1ac:	48 89 c2             	mov    %rax,%rdx
 1af:	b8 b5 ff ff ff       	mov    $0xffffffb5,%eax
 1b4:	0f 44 c1             	cmove  %ecx,%eax
 1b7:	81 fa 00 00 00 40    	cmp    $0x40000000,%edx
 1bd:	0f 43 c1             	cmovae %ecx,%eax
 1c0:	48 81 c4 88 01 00 00 	add    $0x188,%rsp
 1c7:	5b                   	pop    %rbx
 1c8:	41 5c                	pop    %r12
 1ca:	41 5d                	pop    %r13
 1cc:	41 5e                	pop    %r14
 1ce:	41 5f                	pop    %r15
 1d0:	5d                   	pop    %rbp
 1d1:	c3                   	ret    
 1d2:	b9 ff ff ff ff       	mov    $0xffffffff,%ecx
 1d7:	f0 0f c1 4e 30       	lock xadd %ecx,0x30(%rsi)
 1dc:	81 e1 ff ff ff 7f    	and    $0x7fffffff,%ecx
 1e2:	b8 a1 ff ff ff       	mov    $0xffffffa1,%eax
 1e7:	81 f9 01 00 00 40    	cmp    $0x40000001,%ecx
 1ed:	75 d1                	jne    1c0 <nv_rs_sysmem_prepare+0x1c0>
 1ef:	b9 00 00 00 c0       	mov    $0xc0000000,%ecx
 1f4:	b8 00 00 00 40       	mov    $0x40000000,%eax
 1f9:	f0 0f b1 4e 30       	lock cmpxchg %ecx,0x30(%rsi)
 1fe:	0f 85 55 01 00 00    	jne    359 <nv_rs_sysmem_prepare+0x359>
 204:	8b 06                	mov    (%rsi),%eax
 206:	48 8b 7e 08          	mov    0x8(%rsi),%rdi
 20a:	48 c7 06 00 00 00 00 	movq   $0x0,(%rsi)
 211:	83 f8 01             	cmp    $0x1,%eax
 214:	75 1f                	jne    235 <nv_rs_sysmem_prepare+0x235>
 216:	48 85 ff             	test   %rdi,%rdi
 219:	74 13                	je     22e <nv_rs_sysmem_prepare+0x22e>
 21b:	48 89 f3             	mov    %rsi,%rbx
 21e:	e8 00 00 00 00       	call   223 <nv_rs_sysmem_prepare+0x223>
			21f: R_X86_64_PLT32	nv_rs_dma_context_close-0x4
 223:	48 89 de             	mov    %rbx,%rsi
 226:	85 c0                	test   %eax,%eax
 228:	0f 84 19 01 00 00    	je     347 <nv_rs_sysmem_prepare+0x347>
 22e:	48 c7 06 01 00 00 00 	movq   $0x1,(%rsi)
 235:	48 8b 46 20          	mov    0x20(%rsi),%rax
 239:	48 8b 7e 28          	mov    0x28(%rsi),%rdi
 23d:	48 83 7e 18 00       	cmpq   $0x0,0x18(%rsi)
 242:	c7 46 30 01 00 00 40 	movl   $0x40000001,0x30(%rsi)
 249:	0f 84 0a 01 00 00    	je     359 <nv_rs_sysmem_prepare+0x359>
 24f:	ff d0                	call   *%rax
 251:	b8 a1 ff ff ff       	mov    $0xffffffa1,%eax
 256:	e9 65 ff ff ff       	jmp    1c0 <nv_rs_sysmem_prepare+0x1c0>
 25b:	48 89 4d c0          	mov    %rcx,-0x40(%rbp)
 25f:	4c 89 45 98          	mov    %r8,-0x68(%rbp)
 263:	44 89 f8             	mov    %r15d,%eax
 266:	24 01                	and    $0x1,%al
 268:	44 89 f9             	mov    %r15d,%ecx
 26b:	d0 e9                	shr    %cl
 26d:	80 e1 01             	and    $0x1,%cl
 270:	45 89 f8             	mov    %r15d,%r8d
 273:	41 c0 e8 02          	shr    $0x2,%r8b
 277:	41 80 e0 01          	and    $0x1,%r8b
 27b:	41 83 ff 08          	cmp    $0x8,%r15d
 27f:	c6 45 b8 00          	movb   $0x0,-0x48(%rbp)
 283:	44 89 5d b0          	mov    %r11d,-0x50(%rbp)
 287:	88 45 b9             	mov    %al,-0x47(%rbp)
 28a:	48 89 5d a0          	mov    %rbx,-0x60(%rbp)
 28e:	4c 89 55 a8          	mov    %r10,-0x58(%rbp)
 292:	88 4d ba             	mov    %cl,-0x46(%rbp)
 295:	44 88 45 bb          	mov    %r8b,-0x45(%rbp)
 299:	89 55 b4             	mov    %edx,-0x4c(%rbp)
 29c:	0f 93 45 bc          	setae  -0x44(%rbp)
 2a0:	44 88 75 90          	mov    %r14b,-0x70(%rbp)
 2a4:	4c 89 6d 80          	mov    %r13,-0x80(%rbp)
 2a8:	4c 89 4d 88          	mov    %r9,-0x78(%rbp)
 2ac:	4c 8d 55 80          	lea    -0x80(%rbp),%r10
 2b0:	4c 8d 5d a0          	lea    -0x60(%rbp),%r11
 2b4:	48 8d 85 58 fe ff ff 	lea    -0x1a8(%rbp),%rax
 2bb:	48 89 f9             	mov    %rdi,%rcx
 2be:	48 89 c7             	mov    %rax,%rdi
 2c1:	48 89 f2             	mov    %rsi,%rdx
 2c4:	48 89 ce             	mov    %rcx,%rsi
 2c7:	8b 4d cc             	mov    -0x34(%rbp),%ecx
 2ca:	44 8b 45 d0          	mov    -0x30(%rbp),%r8d
 2ce:	44 8b 4d d4          	mov    -0x2c(%rbp),%r9d
 2d2:	41 52                	push   %r10
 2d4:	41 53                	push   %r11
 2d6:	e8 00 00 00 00       	call   2db <nv_rs_sysmem_prepare+0x2db>
			2d7: R_X86_64_PLT32	.text._RNvMNtCsasxyZCYDw83_12nv_rs_kernel13system_memoryINtB2_18KernelSystemMemoryINtNtCsjPmCv1BfRTS_4core6option6OptionNtNtB4_3gpu8GpuLeaseEE7prepareB4_-0x4
 2db:	48 83 c4 10          	add    $0x10,%rsp
 2df:	83 bd 58 fe ff ff 02 	cmpl   $0x2,-0x1a8(%rbp)
 2e6:	75 19                	jne    301 <nv_rs_sysmem_prepare+0x301>
 2e8:	48 8d b5 60 fe ff ff 	lea    -0x1a0(%rbp),%rsi
 2ef:	ba 20 01 00 00       	mov    $0x120,%edx
 2f4:	48 8b 7d c0          	mov    -0x40(%rbp),%rdi
 2f8:	e8 00 00 00 00       	call   2fd <nv_rs_sysmem_prepare+0x2fd>
			2f9: R_X86_64_PLT32	nv_rs_copy_owned-0x4
 2fd:	31 c0                	xor    %eax,%eax
 2ff:	eb 1b                	jmp    31c <nv_rs_sysmem_prepare+0x31c>
 301:	48 8d b5 58 fe ff ff 	lea    -0x1a8(%rbp),%rsi
 308:	ba 20 01 00 00       	mov    $0x120,%edx
 30d:	48 8b 7d c0          	mov    -0x40(%rbp),%rdi
 311:	e8 00 00 00 00       	call   316 <nv_rs_sysmem_prepare+0x316>
			312: R_X86_64_PLT32	nv_rs_copy_owned-0x4
 316:	8b 85 78 ff ff ff    	mov    -0x88(%rbp),%eax
 31c:	48 8b 4d 98          	mov    -0x68(%rbp),%rcx
 320:	c7 01 01 00 00 00    	movl   $0x1,(%rcx)
 326:	e9 95 fe ff ff       	jmp    1c0 <nv_rs_sysmem_prepare+0x1c0>
 32b:	48 8b 46 18          	mov    0x18(%rsi),%rax
 32f:	48 85 c0             	test   %rax,%rax
 332:	74 09                	je     33d <nv_rs_sysmem_prepare+0x33d>
 334:	48 8b 7e 28          	mov    0x28(%rsi),%rdi
 338:	e9 5c fe ff ff       	jmp    199 <nv_rs_sysmem_prepare+0x199>
 33d:	b8 ea ff ff ff       	mov    $0xffffffea,%eax
 342:	e9 79 fe ff ff       	jmp    1c0 <nv_rs_sysmem_prepare+0x1c0>
 347:	48 8b 46 18          	mov    0x18(%rsi),%rax
 34b:	48 85 c0             	test   %rax,%rax
 34e:	74 09                	je     359 <nv_rs_sysmem_prepare+0x359>
 350:	48 8b 7e 28          	mov    0x28(%rsi),%rdi
 354:	e9 f6 fe ff ff       	jmp    24f <nv_rs_sysmem_prepare+0x24f>
 359:	b8 a1 ff ff ff       	mov    $0xffffffa1,%eax
 35e:	e9 5d fe ff ff       	jmp    1c0 <nv_rs_sysmem_prepare+0x1c0>

Disassembly of section .text.nv_rs_sysmem_state_size:

Disassembly of section .text.nv_rs_sysmem_sync:

Disassembly of section .text.nv_rs_sysmem_unpin:

Disassembly of section .text._RNvMNtCsasxyZCYDw83_12nv_rs_kernel13system_memoryINtB2_18KernelSystemMemoryINtNtCsjPmCv1BfRTS_4core6option6OptionNtNtB4_3gpu8GpuLeaseEE7prepareB4_:

Disassembly of section .text._RNvMNtCsasxyZCYDw83_12nv_rs_kernel8protocolNtB2_6Device8rm_ioctl:
