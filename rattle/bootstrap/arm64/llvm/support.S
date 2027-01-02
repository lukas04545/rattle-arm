// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

// What joins compiled code and the runtime's routines, and the functions that LLVM takes for granted.
//
// The routines are code for the plain build's registers, which ../README.md lists. Their stack pointer is x13, and a
// function there keeps its return address where that points. Compiled code follows AArch64's usual rules.

  .macro function name
  .section .text.\name, "ax"
  .balign 16
  .hidden \name
  .globl \name
\name:
  .endm

// The routine is in x16, and up to six arguments in x0 to x5.
function rattle_call
  stp x29, x30, [sp, #-144]!
  mov x29, sp
  stp x19, x20, [sp, #16]
  stp x21, x22, [sp, #32]
  stp x23, x24, [sp, #48]
  stp x25, x26, [sp, #64]
  stp x27, x28, [sp, #80]
  mov x19, x0
  mov x15, x1
  mov x11, x2
  mov x10, x3
  mov x20, x4
  mov x21, x5
  // A routine may use 16 bytes below its stack pointer.
  add x13, sp, #128
  adrp x17, rattle_RSpawn
  add x17, x17, :lo12:rattle_RSpawn
  cmp x16, x17
  b.ne 1f
  // A small stack gets room for the page that ends it. The default is 0.
  sub x17, x11, #1
  cmp x17, #256, lsl #12
  b.hs 1f
  add x11, x11, #8, lsl #12
1:
  blr x16
  mov x0, x9
  ldp x19, x20, [sp, #16]
  ldp x21, x22, [sp, #32]
  ldp x23, x24, [sp, #48]
  ldp x25, x26, [sp, #64]
  ldp x27, x28, [sp, #80]
  ldp x29, x30, [sp], #144
  ret

// The runtime calls this as the program's main function.
function rattle_enter_main
  str x30, [x13]
  and x17, x13, #-16
  mov sp, x17
  str x13, [sp, #-16]!
  mov x29, xzr
  bl rattle_main
  and x9, x0, #255
  ldr x13, [sp], #16
  ldr x30, [x13], #8
  ret

// The runtime calls this in a new thread, with what the thread runs in x22 and its argument in x19. The stack and the
// thread's locals start at x12. Nothing else would stop a stack that is full, so its last page gets no access.
function rattle_enter_thread
  str x30, [x13]
  and x17, x13, #-16
  mov sp, x17
  stp x12, x13, [sp, #-16]!
  add x0, x12, #4, lsl #12
  sub x0, x0, #1
  and x0, x0, #-16384
  mov x1, #16384
  mov x2, #0
  mov x8, #226
  svc #0
  mov x29, xzr
  ldr x8, [x22, #-16]
  mov x0, x19
  blr x8
  ldp x12, x13, [sp], #16
  ldr x30, [x13], #8
  ret

// ---- Memory. Small copies read both ends before they write, so they may overlap.

function memcpy
  b memmove

function memmove
  cmp x2, #16
  b.lo 3f
  cmp x2, #32
  b.ls 2f
  cmp x2, #64
  b.ls 1f
  sub x3, x0, x1
  cmp x3, x2
  b.lo 6f
  // Upward: the first 16 bytes and the last 64 go by themselves.
  add x4, x1, x2
  add x5, x0, x2
  ldp q4, q5, [x4, #-64]
  ldp q6, q7, [x4, #-32]
  mov x6, x0
  sub x2, x2, #64
0:
  ldp q0, q1, [x1], #32
  ldp q2, q3, [x1], #32
  stp q0, q1, [x6], #32
  stp q2, q3, [x6], #32
  subs x2, x2, #64
  b.hi 0b
  stp q4, q5, [x5, #-64]
  stp q6, q7, [x5, #-32]
  ret
1:
  add x4, x1, x2
  add x5, x0, x2
  ldp q0, q1, [x1]
  ldp q2, q3, [x4, #-32]
  stp q0, q1, [x0]
  stp q2, q3, [x5, #-32]
  ret
2:
  add x4, x1, x2
  add x5, x0, x2
  ldr q0, [x1]
  ldr q1, [x4, #-16]
  str q0, [x0]
  str q1, [x5, #-16]
  ret
3:
  tbz x2, #3, 4f
  add x4, x1, x2
  add x5, x0, x2
  ldr x6, [x1]
  ldr x7, [x4, #-8]
  str x6, [x0]
  str x7, [x5, #-8]
  ret
4:
  tbz x2, #2, 5f
  add x4, x1, x2
  add x5, x0, x2
  ldr w6, [x1]
  ldr w7, [x4, #-4]
  str w6, [x0]
  str w7, [x5, #-4]
  ret
5:
  cbz x2, 9f
  lsr x3, x2, #1
  add x4, x1, x2
  add x5, x0, x2
  ldrb w6, [x1]
  ldrb w7, [x1, x3]
  ldrb w8, [x4, #-1]
  strb w6, [x0]
  strb w7, [x0, x3]
  strb w8, [x5, #-1]
9:
  ret
6:
  // Downward, since the target starts inside the source.
  cbz x3, 9b
  ldp q4, q5, [x1]
  ldp q6, q7, [x1, #32]
  add x4, x1, x2
  add x5, x0, x2
  sub x2, x2, #64
7:
  ldp q0, q1, [x4, #-32]
  ldp q2, q3, [x4, #-64]!
  stp q0, q1, [x5, #-32]
  stp q2, q3, [x5, #-64]!
  subs x2, x2, #64
  b.hi 7b
  stp q4, q5, [x0]
  stp q6, q7, [x0, #32]
  ret

function memset
  dup v0.16b, w1
  add x3, x0, x2
  cmp x2, #16
  b.lo 2f
  str q0, [x3, #-16]
  mov x4, x0
  subs x2, x2, #64
  b.lo 1f
0:
  stp q0, q0, [x4], #32
  stp q0, q0, [x4], #32
  subs x2, x2, #64
  b.hs 0b
1:
  // Fewer than 64 are left, and the last 16 are done.
  adds x2, x2, #48
  b.mi 9f
  str q0, [x4], #16
  subs x2, x2, #16
  b.mi 9f
  str q0, [x4], #16
  subs x2, x2, #16
  b.mi 9f
  str q0, [x4]
9:
  ret
2:
  cbz x2, 9b
  strb w1, [x3, #-1]
  cmp x2, #8
  b.lo 3f
  str d0, [x0]
  str d0, [x3, #-8]
  ret
3:
  strb w1, [x0], #1
  cmp x0, x3
  b.lo 3b
  ret

function bcmp
  b memcmp

function memcmp
  subs x2, x2, #8
  b.lo 2f
0:
  ldr x3, [x0], #8
  ldr x4, [x1], #8
  cmp x3, x4
  b.ne 1f
  subs x2, x2, #8
  b.hs 0b
  b 2f
1:
  rev x3, x3
  rev x4, x4
  cmp x3, x4
  cset w0, hi
  csinv w0, w0, wzr, hs
  ret
2:
  adds x2, x2, #8
  b.eq 4f
3:
  ldrb w3, [x0], #1
  ldrb w4, [x1], #1
  subs w3, w3, w4
  b.ne 5f
  subs x2, x2, #1
  b.ne 3b
4:
  mov w0, wzr
  ret
5:
  mov w0, w3
  ret

// ---- Division of 128 bits: x0 and x1 by x2 and x3. The remainder is also in x4 and x5.

function __umodti3
  stp x29, x30, [sp, #-16]!
  bl __udivti3
  mov x0, x4
  mov x1, x5
  ldp x29, x30, [sp], #16
  ret

function __udivti3
  orr x6, x1, x3
  cbnz x6, 0f
  udiv x6, x0, x2
  msub x4, x6, x2, x0
  mov x5, xzr
  mov x0, x6
  ret
0:
  // The remainder in x4 and x5, and the quotient that comes in at the low end of x0 and x1
  mov x4, xzr
  mov x5, xzr
  mov w6, #128
  cbnz x1, 1f
  mov x1, x0
  mov x0, xzr
  mov w6, #64
1:
  adds x0, x0, x0
  adcs x1, x1, x1
  adcs x4, x4, x4
  adcs x5, x5, x5
  cset w9, cs
  subs x7, x4, x2
  sbcs x8, x5, x3
  cset w10, cs
  orr w9, w9, w10
  cmp w9, #0
  csel x4, x7, x4, ne
  csel x5, x8, x5, ne
  add x0, x0, x9
  subs w6, w6, #1
  b.ne 1b
  ret
