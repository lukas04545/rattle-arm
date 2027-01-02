/* Copyright 2026 Anthropic PBC
   SPDX-License-Identifier: Apache-2.0

   The image as the runtime expects it: a list of pointers to fill in, and the locals of a thread at the end, which only
   take addresses. LocalsAlign is as far from the start as they are aligned. */

ENTRY(rattle_RStart)
PHDRS {
  constants PT_LOAD FLAGS(4);
  code PT_LOAD FLAGS(5);
  data PT_LOAD FLAGS(6);
  dynamic PT_DYNAMIC FLAGS(6);
  stack PT_GNU_STACK FLAGS(6);
}
SECTIONS {
  . = 0;
  rattle_LoadAddress = .;
  rattle_LocalsAlign = . + 4096;
  . = SIZEOF_HEADERS;
  .dynsym : { *(.dynsym) } :constants
  .gnu.hash : { *(.gnu.hash) } :constants
  .hash : { *(.hash) } :constants
  .dynstr : { *(.dynstr) } :constants
  .rela.dyn : { rattle_PointersStart = .; *(.rela.dyn) rattle_PointersEnd = .; } :constants
  .rodata : { *(.rodata .rodata.*) } :constants
  . = ALIGN(16384);
  .text : { *(.text.hot .text.hot.*) *(.text .text.*) } :code
  . = ALIGN(16384);
  .data : { *(.data.rel.ro .data.rel.ro.*) *(.data .data.*) *(.got .got.*) } :data
  .dynamic : { *(.dynamic) } :data :dynamic
  .bss : { *(.bss .bss.*) } :data
  . = ALIGN(16384);
  .locals (NOLOAD) : { rattle_LocalsStart = .; rattle_FirstLocal = .; *(.locals .locals.*) . = ALIGN(16); rattle_LocalsEnd = .; } :data
  /DISCARD/ : { *(.comment) *(.note .note.*) *(.eh_frame) *(.ARM.*) }
}
