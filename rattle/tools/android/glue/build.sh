#!/bin/bash
# Copyright 2026 Anthropic PBC
# SPDX-License-Identifier: Apache-2.0

# build.sh FOLDER: builds ABI/libmain.so and ABI/libscreen.so there for Android's two 64-bit ABIs, with Clang
# and LLD and without the NDK. The second is an executable. It is named like a library because Android only
# unpacks files from an app that are.
#
# Android's libraries are only named here. The linker needs files with their symbols, so this makes empty
# ones, from the declarations in android.h that the C files use.

set -euo pipefail
output=$(realpath -m "${1:?no folder is given}")
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT

build() {
  "${CLANG:-clang}" --target=$machine-linux-android24 -fuse-ld=lld -nostdlib -fPIC -O2 \
    -fvisibility=hidden -ffreestanding -Wall -Wextra -Werror -Wno-incompatible-library-redeclaration "$@"
}

# stub LIBRARY PATTERN: a library with the functions of android.h whose names match.
stub() {
  grep -oE "\b($2)\(" android.h | tr -d '(' | sort -u |
    sed 's/.*/__attribute__((visibility("default"))) void &(void) {}/' > "$work/$1.c"
  [ "$1" != c ] || echo '__attribute__((visibility("default"))) char **environ;' >> "$work/$1.c"
  build -shared -w -Wl,-soname,lib$1.so -o "$work/lib$1.so" "$work/$1.c"
}

for abi in arm64-v8a x86_64; do
  if [ $abi = x86_64 ]; then machine=x86_64; else machine=aarch64; fi
  mkdir -p "$output/$abi"
  stub android 'A[A-Z][A-Za-z]*_[A-Za-z]+'
  stub log '__android_log_write'
  stub dl 'dl(addr|open|sym|error)'
  stub c 'pthread_[a-z_]+|pipe2|dup2|close|fork|execve|kill|waitpid|prctl|chdir|fcntl|access|open|ioctl|poll|set[a-z]+|getuid|signal|atoi|strcmp|calloc|__libc_init|_exit|read|write|malloc|free|mem[a-z]+|strlen|snprintf'

  # 16 KiB pages also work on a device with 4 KiB ones.
  link() {
    build -Wl,-z,max-page-size=16384 -Wl,--no-undefined -Wl,-s -Wl,--hash-style=both "$@" -L"$work" -landroid -llog -ldl -lc
  }
  link -shared -Wl,-soname,libmain.so -o "$output/$abi/libmain.so" glue.c
  link -pie -Wl,-dynamic-linker,/system/bin/linker64 -o "$output/$abi/libscreen.so" screen.c
done
