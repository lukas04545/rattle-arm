#!/bin/bash
# Copyright 2026 Anthropic PBC
# SPDX-License-Identifier: Apache-2.0

# build.sh FOLDER: builds ABI/libmain.so and ABI/libscreen.so there for Android's two 64-bit ABIs. The second is an
# executable. It is named like a library because Android only unpacks files from an app that are.
#
# Stage 0 compiles the Rattle program in src/, which is the same in both files. Clang assembles start-*.S, and LLD joins
# the two. ANTT is an antt, and WORK a folder to keep stage 0's steps in, for an interrupted build to go on from. It
# has to be a new one after a change to the source. LLVM optimizes the program for AArch64 alone, which needs cargo and rustc. The NDK isn't needed: Android's libraries are only named here.

set -euo pipefail
output=$(realpath -m "${1:?no folder is given}")
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
steps=$(realpath -m "${WORK:-$work/steps}")
ANTT=$(realpath "${ANTT:?has to name an antt}")
export ANTT
cd "$(dirname "$0")"

cat > "$work/crates" <<END
core $PWD/../../../library/core/src/lib.rt
os $PWD/../../../bootstrap/arm64/system/src/lib.rt
glue $PWD/src/main.rt os
END
echo '{ global: ANativeActivity_onCreate; local: *; };' > "$work/exports"

build() {
  "${CLANG:-clang}" --target=$machine-linux-android24 -nostdlib -fPIC -Wno-unused-command-line-argument -fuse-ld=lld "$@"
}

# stub LIBRARY FUNCTION...: a library with these functions, for the linker. The rest is found by name later.
stub() {
  local library=$1 name
  shift
  for name; do printf '.globl %s\n.type %s, %%function\n%s: .byte 0\n' "$name" "$name" "$name"; done > "$work/$library.s"
  build -shared -Wl,-soname,lib$library.so -o "$work/lib$library.so" "$work/$library.s"
}

# number LINE COLUMN: a field of the program's three segments
number() { echo $(($(readelf -lW "$work/program" | awk -v line="$1" -v column="$2" '$1 == "LOAD" && ++n == line { print $column }'))); }

for abi in arm64-v8a x86_64; do
  if [ $abi = x86_64 ]; then machine=x86_64 optimize=; else machine=aarch64 optimize=--optimize; fi
  mkdir -p "$output/$abi"
  WORK=$steps ../../../reference/stage0/stage0.sh --unproved --target $machine-linux $optimize "$work/crates" "$work/program"

  code=$(number 2 3) data=$(number 3 3) size=$(number 3 5) all=$(number 3 6)
  # The parts are taken from the file by their addresses.
  for line in 1 2 3; do
    [ "$(number $line 2)" = "$(number $line 3)" ] || { echo "error: the program isn't laid out as its file" >&2; exit 1; }
  done
  entry=$(($(readelf -hW "$work/program" | awk '/Entry point/ { print $4 }')))
  cat > "$work/image.s" <<END
  .section .rattle.constants, "a"
  .incbin "$work/program", 0, $(($(number 1 3) + $(number 1 5)))
  .section .rattle.code, "ax"
  .incbin "$work/program", $code, $(number 2 5)
  .section .rattle.data, "aw"
  .incbin "$work/program", $data, $size
  .section .rattle.zeros, "aw", %nobits
  .zero $((all - size))
END
  stub android ANativeActivity_finish
  stub log __android_log_write
  stub dl dlsym
  stub c calloc pipe2 read write pthread_attr_init pthread_attr_setstacksize pthread_attr_setdetachstate pthread_create \
    __libc_init

  # 16 KiB pages also work on a device with 4 KiB ones.
  link() {
    local is_library=$1
    shift
    build -DIS_LIBRARY=$is_library -DRATTLE_ENTRY=$entry -c -o "$work/start.o" start-$machine.S
    build -Wl,-z,max-page-size=16384 -Wl,-z,norelro -Wl,--no-undefined -Wl,--no-as-needed -Wl,-s -Wl,--hash-style=both \
      -Wl,--defsym,RATTLE_CODE=$code -Wl,--defsym,RATTLE_DATA=$data -Wl,-T,image.ld "$@" "$work/start.o" "$work/image.s" \
      -L"$work" -landroid -llog -ldl -lc
  }
  link 1 -shared -Wl,-soname,libmain.so "-Wl,--version-script,$work/exports" -o "$output/$abi/libmain.so"
  link 0 -pie -Wl,-dynamic-linker,/system/bin/linker64 -o "$output/$abi/libscreen.so"
done
