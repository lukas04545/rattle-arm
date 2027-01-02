#!/bin/bash
# Copyright 2026 Anthropic PBC
# SPDX-License-Identifier: Apache-2.0

# check.sh: compiles src/main.rt for AArch64 with stage 0 and for this x86-64 machine with rustc, which can
# since it is in the Rust dialect, and fails unless the two print the same.
#
# OPTIONS are more for stage 0, as `--optimize`. RUN is what runs a program for AArch64, by default QEMU. ANTT is an antt, and WORK a folder to go on from.

set -euo pipefail
: "${OPTIONS=}"
cd "$(dirname "$0")/../../.."
work=$(realpath -m "${WORK:-build/arm64/tests}")
mkdir -p "$work"
printf '%s\n' "core $PWD/library/core/src/lib.rt" "os $PWD/bootstrap/arm64/system/src/lib.rt" \
  "tests $PWD/bootstrap/arm64/tests/src/main.rt os" > "$work/crates"

# rustc has no `dialect` attribute, no `u8` as main's result, and needs an edition.
rustc --edition 2024 --crate-type rlib --crate-name os -o "$work/libos.rlib" bootstrap/arm64/tests/os.rs
sed -E 's/^#!\[dialect\(Rust\)\]$//; s/^fn main\(\) -> u8 \{/fn main() -> std::process::ExitCode { status().into() }\nfn status() -> u8 {/' \
  bootstrap/arm64/tests/src/main.rt > "$work/main.rs"
rustc --edition 2024 -A warnings --extern os="$work/libos.rlib" -o "$work/with-rustc" "$work/main.rs"

WORK=$work/steps reference/stage0/stage0.sh --unproved --target aarch64-linux $OPTIONS "$work/crates" "$work/with-antt"

expect_status() { local status=0; "$@" || status=$?; [ $status = 42 ] || { echo "error: status $status" >&2; exit 1; }; }
expect_status "$work/with-rustc" > "$work/expected"
expect_status ${RUN:-qemu-aarch64-static} "$work/with-antt" > "$work/actual"
diff "$work/expected" "$work/actual"
echo "$(wc -l < "$work/actual") groups agree"
