/* Puts a Rattle executable into a library or an executable for Android, whole and with its own layout, since its
   code finds everything by distance. build.sh gives the places of its parts. */
SECTIONS {
  . = SIZEOF_HEADERS;
  .interp : { *(.interp) }
  .note : { *(.note*) }
  .dynsym : { *(.dynsym) }
  .gnu.version : { *(.gnu.version) }
  .gnu.version_r : { *(.gnu.version_r) }
  .gnu.hash : { *(.gnu.hash) }
  .hash : { *(.hash) }
  .dynstr : { *(.dynstr) }
  .rela.dyn : { *(.rela.dyn) }
  .rela.plt : { *(.rela.plt) }

  . = ALIGN(0x4000);
  HIDDEN(rattle_image = .);
  .rattle.constants : { *(.rattle.constants) }
  . = rattle_image + RATTLE_CODE;
  .rattle.code : { *(.rattle.code) }
  . = rattle_image + RATTLE_DATA;
  .rattle.data : { *(.rattle.data) }
  .rattle.zeros (NOLOAD) : { *(.rattle.zeros) }

  . = ALIGN(0x4000);
  .text : { *(.text) }
  .plt : { *(.plt) }
  . = ALIGN(0x4000);
  .data.rel.ro : { *(.data.rel.ro) }
  .dynamic : { *(.dynamic) }
  .got : { *(.got) }
  .got.plt : { *(.got.plt) }
}
