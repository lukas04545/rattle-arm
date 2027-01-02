// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

// start-aarch64.S for x86-64, for emulators. That file has the comments.

  .text
  .intel_syntax noprefix

// rattle_call(function, arguments, float)
  .p2align 4
rattle_call:
  push rbp
  mov rbp, rsp
  push rdx
  and rsp, -16
  mov r11, rdi
  mov r10, rsi
  .irp offset, 88, 80, 72, 64, 56, 48
  push qword ptr [r10 + \offset]
  .endr
  mov rdi, [r10]
  mov rsi, [r10 + 8]
  mov rdx, [r10 + 16]
  mov rcx, [r10 + 24]
  mov r8, [r10 + 32]
  mov r9, [r10 + 40]
  xor eax, eax
  call r11
  mov rdx, [rbp - 8]
  movsd qword ptr [rdx], xmm0
  leave
  ret

// rbx is the block.
fill:
  lea rax, [rip + rattle_call]
  mov [rbx + 64], rax
  mov [rbx + 72], rax
  mov rax, [rip + dlsym@GOTPCREL]
  mov [rbx + 16], rax
  mov qword ptr [rbx + 24], 0
  ret

// rdi is the block.
enter:
  sub rsp, 88
  mov qword ptr [rsp], 2
  lea rax, [rsp + 56]
  mov [rsp + 8], rax
  lea rax, [rsp + 64]
  mov [rsp + 16], rax
  xor eax, eax
  .irp offset, 24, 32, 40, 48, 64, 72
  mov [rsp + \offset], rax
  .endr
  mov [rsp + 56], rdi
  jmp rattle_image + RATTLE_ENTRY

#if IS_LIBRARY

  .globl ANativeActivity_onCreate
  .type ANativeActivity_onCreate, @function
ANativeActivity_onCreate:
  push rbx
  push r12
  sub rsp, 88
  mov r12, rdi
  mov edi, 1
  mov esi, 80
  call calloc@PLT
  test rax, rax
  jz 9f
  mov rbx, rax
  mov [r12 + 56], rbx
  call fill
  mov qword ptr [rbx], 1
  mov [rbx + 32], r12
  lea rax, [rip + callbacks]
  mov [rbx + 56], rax
  lea rdi, [rbx + 40]
  mov esi, 0x80000
  call pipe2@PLT
  lea rdi, [rbx + 48]
  mov esi, 0x80000
  call pipe2@PLT
  lea rdi, [rsp + 8]
  call pthread_attr_init@PLT
  lea rdi, [rsp + 8]
  mov esi, 0x1000000
  call pthread_attr_setstacksize@PLT
  lea rdi, [rsp + 8]
  mov esi, 1
  call pthread_attr_setdetachstate@PLT
  mov rdi, rsp
  lea rsi, [rsp + 8]
  lea rdx, [rip + enter]
  mov rcx, rbx
  call pthread_create@PLT
  test eax, eax
  jnz 9f
  mov rdi, rbx
  call wait
9:
  add rsp, 88
  pop r12
  pop rbx
  ret

// rdi is the block.
wait:
  push rbx
  sub rsp, 16
  mov rbx, rdi
0:
  mov edi, [rbx + 48]
  mov rsi, rsp
  mov edx, 1
  call read@PLT
  test rax, rax
  js 0b
  add rsp, 16
  pop rbx
  ret

  .p2align 4
callbacks:
  .irp number, 1, 2, 3, 4, 5, 6, 7
  .p2align 4
  mov edx, \number
  jmp tell
  .endr

tell:
  push rbx
  sub rsp, 16
  mov rbx, [rdi + 56]
  mov [rsp], rdx
  mov [rsp + 8], rsi
  mov edi, [rbx + 44]
  mov rsi, rsp
  mov edx, 16
  call write@PLT
  mov rdi, rbx
  add rsp, 16
  pop rbx
  jmp wait

#else

  .globl _start
_start:
  xor ebp, ebp
  mov rdi, rsp
  and rsp, -16
  xor esi, esi
  lea rdx, [rip + main]
  lea rcx, [rip + no_functions]
  call __libc_init@PLT

main:
  sub rsp, 88
  mov rbx, rsp
  movsxd rdi, edi
  mov [rbx + 32], rdi
  mov [rbx + 40], rsi
  call fill
  mov qword ptr [rbx], 2
  mov rdi, rbx
  jmp enter

  .section .data.rel.ro, "aw"
  .p2align 3
no_functions:
  .zero 32

#endif

  .section .note.GNU-stack, "", @progbits
