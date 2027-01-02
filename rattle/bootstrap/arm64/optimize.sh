#!/bin/bash
# Copyright 2026 Anthropic PBC
# SPDX-License-Identifier: Apache-2.0

# optimize.sh OUTPUT: compiles the MIR in this folder's module Whole, as ../assemble.sh does, but by way of LLVM.
#
# AnTT specializes each item and prints it as tokens, which the tool in llvm/ turns into LLVM's IR. LLVM does the rest. It
# needs cargo, rustc and clang, or what CLANG names. CPU is a processor to compile for, as `cortex-a76`.

set -euo pipefail
shopt -s inherit_errexit

here=$(dirname "$(realpath "$0")") output=$(realpath "$1")
export imports=$here/imports
source "$here/../modules.sh"
rm -f "$output"

cargo build --quiet --release --manifest-path "$here/llvm/Cargo.toml" --target-dir "$here/../../build/arm64/llvm"
lld=$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')/bin/rust-lld
[ -x "$lld" ] || { echo "error: there is no $lld" >&2; exit 2; }
tool=$here/../../build/arm64/llvm/release/rattle-llvm

rm -f _* Flow* seen new src/StepFlow*
sed -Ei '/^pub mod (Step)?Flow/d' src/Lib.antt
flow_batch() { echo "flow Whole [ $(paste -sd, "$1") ]" | evaluate "Flow$1" 'List String' Whole; }
export -f flow_batch

echo "routines" | evaluate FlowRoutines 'List String'
echo "first_need Whole" | evaluate FlowMain 'List String' Whole
: > seen
sed -En 's/^"needs ([^;]*);".*/\1/p' FlowMain > new
for ((round = 1000; ; round++)); do
  [ -s new ] || break
  count=$(wc -l < new)
  echo "items: $count" >&2
  sort -o seen seen new
  lines=$(((count + JOBS - 1) / JOBS))
  split --lines=$((lines < 40 ? 40 : lines > ${BATCH:=300} ? BATCH : lines)) new "_${round}_"
  printf '%s\n' "_${round}_"* | each flow_batch
  # The runtime has the static with the program's arguments.
  grep -ohE '"(function|descriptor|table|static|local)_item [^"]*"' $(printf 'Flow%s ' "_${round}_"*) | tr -d '"' |
    grep -vx 'static_item 2001' | LC_ALL=C sort -u | comm -23 - seen > new || :
done

# The tool lists the functions that aren't compiled, which trap if they are called.
cat Flow_* > flow
"$tool" flow FlowRoutines "$(sed -En 's/^"needs ([^;]*);".*/\1/p' FlowMain)" program.ll routines.s stubs
echo "$(wc -l < stubs) functions aren't compiled, and trap if they are called; $PWD/stubs lists them" >&2
echo "no theorem covers the code" >&2

target() { "${CLANG:-clang}" --target=aarch64-linux-gnu -Wno-override-module -Wno-unused-command-line-argument "$@"; }
target -c routines.s -o routines.o
target -c "$here/llvm/support.S" -o support.o
# This only adds what the target's types look like. LLD has the optimizer, in the version that rustc has.
target -O3 -fPIE -Xclang -disable-llvm-passes -emit-llvm -c program.ll -o program.bc
"$lld" -flavor gnu -pie --no-dynamic-linker -z text -z norelro -z max-page-size=16384 --pack-dyn-relocs=none \
  --gc-sections --strip-all --lto-O3 --lto-CGO3 "--lto-newpm-passes=default<O3>" ${CPU:+--plugin-opt=mcpu=$CPU} \
  -T "$here/llvm/image.ld" program.bc routines.o support.o -o executable
mv executable "$output"
