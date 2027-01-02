// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

// What Rattle can't say: how Android enters the program in src/, and how that calls C. build.sh puts the
// program's whole executable at rattle_image. src/c.rt has the other side of all this.
//
// The program gets the address of a block of words:
//   0  1 for libmain.so, 2 for libscreen.so
//   1  nothing              2  dlsym           3  1 on AArch64
//   4  the ANativeActivity, or the count of arguments
//   5  a pipe that wakes the program, or the arguments
//   6  a pipe that answers  7  the first of the callbacks, 16 bytes apart
//   8  rattle_call          9  rattle_call
// A function pointer of Rattle's points past its function's address: by 16 bytes here, where LLVM makes the code, and by
// 8 on x86-64. So one that points past the block works for both.

  .text

// rattle_call(function, arguments, float): a Rattle function, which LLVM calls like one of C. The arguments are 12 words
// and what goes in x8. The result in d0 goes to `float`.
  .p2align 4
rattle_call:
  stp x29, x30, [sp, #-32]!
  mov x29, sp
  str x2, [sp, #16]
  mov x16, x0
  mov x9, x1
  ldp q0, q1, [x9, #64]
  stp q0, q1, [sp, #-32]!
  ldr x8, [x9, #96]
  ldp x0, x1, [x9]
  ldp x2, x3, [x9, #16]
  ldp x4, x5, [x9, #32]
  ldp x6, x7, [x9, #48]
  blr x16
  ldr x9, [x29, #16]
  str d0, [x9]
  mov sp, x29
  ldp x29, x30, [sp], #32
  ret

// Fills in what both files have in common. x19 is the block.
fill:
  adr x0, rattle_call
  adrp x1, :got:dlsym
  ldr x1, [x1, :got_lo12:dlsym]
  str x1, [x19, #16]
  stp x0, x0, [x19, #64]
  mov x0, #1
  str x0, [x19, #24]
  ret

// Starts the program with the block x0, on this thread's stack. It begins like a new process, so it finds its
// arguments at `sp`. The first one points to the block's address. Below the last there have to be strings.
enter:
  sub sp, sp, #80
  mov x1, #2
  add x2, sp, #56
  stp x1, x2, [sp]
  add x2, sp, #64
  stp x2, xzr, [sp, #16]
  stp xzr, xzr, [sp, #32]
  stp xzr, x0, [sp, #48]
  stp xzr, xzr, [sp, #64]
  b rattle_image + RATTLE_ENTRY

#if IS_LIBRARY

// ANativeActivity_onCreate(activity, state, size): runs the program on a thread of its own, and returns once
// that has set the activity's callbacks.
  .globl ANativeActivity_onCreate
  .type ANativeActivity_onCreate, %function
ANativeActivity_onCreate:
  stp x29, x30, [sp, #-112]!
  mov x29, sp
  stp x19, x20, [sp, #16]
  mov x20, x0
  mov x0, #1
  mov x1, #80
  bl calloc
  cbz x0, 9f
  mov x19, x0
  str x19, [x20, #56]
  bl fill
  mov x0, #1
  str x0, [x19]
  str x20, [x19, #32]
  adr x0, callbacks
  str x0, [x19, #56]
  mov w1, #0x80000  // O_CLOEXEC
  add x0, x19, #40
  bl pipe2
  mov w1, #0x80000
  add x0, x19, #48
  bl pipe2
  add x0, sp, #40
  bl pthread_attr_init
  add x0, sp, #40
  mov x1, #0x1000000  // more than a process has, which the program takes its stack to be
  bl pthread_attr_setstacksize
  add x0, sp, #40
  mov w1, #1
  bl pthread_attr_setdetachstate
  add x0, sp, #32
  add x1, sp, #40
  adr x2, enter
  mov x3, x19
  bl pthread_create
  cbnz w0, 9f
  mov x0, x19
  bl wait
9:
  ldp x19, x20, [sp, #16]
  ldp x29, x30, [sp], #112
  ret

// Waits for the program's answer to the block x0.
wait:
  stp x29, x30, [sp, #-32]!
  str x19, [sp, #16]
  mov x19, x0
0:
  ldr w0, [x19, #48]
  add x1, sp, #24
  mov x2, #1
  bl read
  tbnz x0, #63, 0b  // a signal
  ldr x19, [sp, #16]
  ldp x29, x30, [sp], #32
  ret

// The activity's callbacks, whose numbers are in src/activity.rt: each tells the program, and waits until it
// is done, since Android takes a window or a queue back when they return.
  .p2align 4
callbacks:
  .irp number, 1, 2, 3, 4, 5, 6, 7
  .p2align 4
  mov w2, #\number
  b tell
  .endr

tell:
  stp x29, x30, [sp, #-48]!
  str x19, [sp, #16]
  ldr x19, [x0, #56]
  stp x2, x1, [sp, #32]
  ldr w0, [x19, #44]
  add x1, sp, #32
  mov x2, #16
  bl write
  mov x0, x19
  ldr x19, [sp, #16]
  ldp x29, x30, [sp], #48
  b wait

#else

  .globl _start
_start:
  mov x29, #0
  mov x0, sp
  mov x1, #0
  adr x2, main
  adrp x3, no_functions
  add x3, x3, :lo12:no_functions
  bl __libc_init

main:
  sub sp, sp, #80
  mov x19, sp
  stp x0, x1, [x19, #32]
  stp xzr, xzr, [x19, #48]
  bl fill
  mov x0, #2
  str x0, [x19]
  mov x0, x19
  b enter

  .section .data.rel.ro, "aw"
  .p2align 3
no_functions:
  .zero 32

#endif

  .section .note.GNU-stack, "", %progbits
